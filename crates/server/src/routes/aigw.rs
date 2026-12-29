//! AI Gateway bán lại: tương thích OpenAI (`/v1/chat/completions`, `/v1/embeddings`) và Anthropic (`/v1/messages`).
//! Trả tiền theo hai cách: trừ token trong gói (dịch vụ dùng module `ai_plan`) rồi trừ ví theo lượng dùng.
use super::*;
use crate::{auth::{self, Client, Staff}, billing::{ledger, price::{self, num, Cur}}, crypto};
use axum::{body::Body, extract::{FromRequestParts, Path, Query, Request}, http::StatusCode, response::{IntoResponse, Response}};
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use rust_decimal::{prelude::ToPrimitive, Decimal};
use sqlx::{PgConnection, Row};
use std::collections::HashMap;

type A = State<App>;
type J = Json<Value>;
pub fn openai() -> axum::Router<App> {
    use axum::routing::{get, post};
    axum::Router::new().route("/v1/chat/completions", post(chat)).route("/v1/messages", post(messages)).route("/v1/embeddings", post(embeddings)).route("/v1/models", get(models))
}
#[derive(Clone, Copy, PartialEq)]
enum Fmt { Chat, Messages, Embed }
impl Fmt {
    fn name(self) -> &'static str { match self { Fmt::Chat => "chat", Fmt::Messages => "messages", Fmt::Embed => "embeddings" } }
    fn path(self) -> &'static str { match self { Fmt::Chat => "/chat/completions", Fmt::Messages => "/messages", Fmt::Embed => "/embeddings" } }
    /// Mỗi định dạng có khung lỗi riêng để SDK chính hãng đọc được.
    fn err(self, st: StatusCode, m: impl Into<String>, code: &str) -> Response {
        let m = m.into();
        let b = if self == Fmt::Messages {
            let t = match st.as_u16() { 401 => "authentication_error", 402 => "billing_error", 403 => "permission_error", 404 => "not_found_error", 429 => "rate_limit_error", 400..=499 => "invalid_request_error", _ => "api_error" };
            json!({"type": "error", "error": {"type": t, "message": m}})
        } else { json!({"error": {"message": m, "type": if st.is_server_error() { "server_error" } else { "invalid_request_error" }, "code": code}}) };
        (st, Json(b)).into_response()
    }
    fn app(self, e: AppError) -> Response { self.err(e.status, e.message, e.code) }
}
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Tok { input: i64, cached: i64, out: i64, /** Token vào quy đổi thêm khi ghi bộ đệm (nhà cung cấp tính đắt hơn token thường). */ write_extra: i64 }
impl Tok {
    /// `input` luôn không gồm phần đọc từ bộ đệm.
    fn from(f: Fmt, u: &Value) -> Tok {
        let g = |v: &Value| v.as_i64().unwrap_or(0).max(0);
        if f == Fmt::Messages {
            let w = g(&u["cache_creation_input_tokens"]);
            let h1 = g(&u["cache_creation"]["ephemeral_1h_input_tokens"]).min(w);
            return Tok { input: g(&u["input_tokens"]) + w, cached: g(&u["cache_read_input_tokens"]), out: g(&u["output_tokens"]), write_extra: (w - h1) / 4 + h1 };
        }
        let all = g(&u["prompt_tokens"]);
        let cached = g(&u["prompt_tokens_details"]["cached_tokens"]).min(all);
        Tok { input: all - cached, cached, out: g(&u["completion_tokens"]), write_extra: 0 }
    }
    fn any(&self) -> bool { self.input + self.cached + self.out > 0 }
}
#[derive(Clone, Copy, Default)]
struct Rate { input: Decimal, cached: Decimal, out: Decimal }
impl Rate {
    fn of(&self, t: &Tok) -> Decimal { self.input * Decimal::from(t.input + t.write_extra) + self.cached * Decimal::from(t.cached) + self.out * Decimal::from(t.out) }
    fn scale(self, k: Decimal) -> Rate { Rate { input: self.input * k, cached: self.cached * k, out: self.out * k } }
}
struct Key { id: Option<i64>, client: i64, source: String, models: Vec<String> }
/// Nhận khoá `sk-htc-…`, hoặc phiên đăng nhập/khoá API của khách (dùng cho trang chạy thử).
async fn key(app: &App, req: &mut axum::http::request::Parts) -> Res<Key> {
    let h = &req.headers;
    let t = auth::bearer(h).or_else(|| h.get("x-api-key").and_then(|v| v.to_str().ok()).map(String::from)).unwrap_or_default();
    if app.setting("features").await?["ai_models"] == json!(false) { return Err(forbidden("AI Gateway đang tắt")); }
    if t.starts_with("cmps_") || t.starts_with("cmpk_") {
        let c = Client::from_request_parts(req, app).await?;
        c.need("ai")?;
        return Ok(Key { id: None, client: c.id, source: "auto".into(), models: vec![] });
    }
    let r = sqlx::query("UPDATE ai_keys k SET last_used_at=now() FROM clients c WHERE k.key_hash=$1 AND k.enabled AND (k.expires_at IS NULL OR k.expires_at>now()) AND c.id=k.client_id AND c.status='active' RETURNING k.id,k.client_id,k.source,k.models,k.ip_allow,k.rpm,k.monthly_limit,k.daily_limit,k.monthly_tokens").bind(crypto::sha(&t)).fetch_optional(&app.db).await?.ok_or_else(|| unauth("Khoá API không hợp lệ hoặc đã hết hạn"))?;
    let id: i64 = r.get("id");
    let allow: Vec<String> = r.get("ip_allow");
    if !allow.is_empty() { let ip = auth::Ip::from_request_parts(req, app).await?.0; if !allow.contains(&ip) { return Err(forbidden("IP không được phép dùng khoá này")); } }
    let (m, d, tk): (Option<Decimal>, Option<Decimal>, Option<i64>) = (r.get("monthly_limit"), r.get("daily_limit"), r.get("monthly_tokens"));
    if m.is_some() || d.is_some() || tk.is_some() {
        let u: (Decimal, Decimal, i64) = sqlx::query_as("SELECT coalesce(sum(cost),0),coalesce(sum(cost) FILTER (WHERE created_at>=date_trunc('day',now())),0),coalesce(sum(tokens_in+tokens_out),0)::bigint FROM ai_usage WHERE key_id=$1 AND created_at>=date_trunc('month',now())").bind(id).fetch_one(&app.db).await?;
        if m.is_some_and(|l| u.0 >= l) || tk.is_some_and(|l| u.2 >= l) { return Err(too_many("Khoá đã chạm hạn mức tháng")); }
        if d.is_some_and(|l| u.1 >= l) { return Err(too_many("Khoá đã chạm hạn mức ngày")); }
    }
    if let Some(n) = r.get::<Option<i32>, _>("rpm") { auth::throttle(app, &format!("ai:{id}"), n as i64, 1).await.map_err(|_| too_many(format!("Vượt {n} yêu cầu mỗi phút")))?; }
    Ok(Key { id: Some(id), client: r.get("client_id"), source: r.get("source"), models: r.get("models") })
}
pub struct Route { pub provider: i64, pub url: String, pub secret: String, pub auth: String, pub upstream: String, cost: Rate }
pub struct Model { pub name: String, pub max: i64, cur: String, sell: Rate, weight: Rate, payg: bool, pub routes: Vec<Route> }
/// Mô hình cùng các nhà cung cấp dùng được, theo thứ tự ưu tiên; nơi vừa lỗi bị đẩy xuống cuối.
pub async fn model(app: &App, name: &str, format: &str) -> Res<Model> {
    let m = sqlx::query("SELECT * FROM ai_models WHERE name=$1 AND enabled").bind(name).fetch_optional(&app.db).await?.ok_or_else(|| not_found(format!("không có mô hình `{name}`")))?;
    let rs = sqlx::query("SELECT x.*,p.base_url,p.secret_enc,p.auth FROM (SELECT provider_id,upstream,-1 AS priority,0::bigint AS id,cost_in,cost_cached,cost_out FROM ai_models WHERE id=$1 UNION ALL SELECT provider_id,upstream,priority,id,cost_in,cost_cached,cost_out FROM ai_routes WHERE model_id=$1 AND enabled) x JOIN ai_providers p ON p.id=x.provider_id WHERE p.enabled AND $2=ANY(p.formats) ORDER BY coalesce(p.down_until>now(),false),x.priority,x.id").bind(m.get::<i64, _>("id")).bind(format).fetch_all(&app.db).await?;
    if rs.is_empty() { return Err(bad(format!("mô hình `{name}` không phục vụ định dạng `{format}`"))); }
    let per = Decimal::new(1, 6);
    let opt = |r: &sqlx::postgres::PgRow, k: &str, d: &str| r.get::<Option<Decimal>, _>(k).unwrap_or_else(|| r.get(d));
    let mut routes = vec![];
    for r in &rs {
        routes.push(Route { provider: r.get("provider_id"), url: r.get::<String, _>("base_url").trim_end_matches('/').into(), secret: app.vault.open_opt(r.get::<Option<&str>, _>("secret_enc"))?, auth: r.get("auth"), upstream: r.get("upstream"), cost: Rate { input: r.get("cost_in"), cached: opt(r, "cost_cached", "cost_in"), out: r.get("cost_out") }.scale(per) });
    }
    Ok(Model { name: name.into(), max: m.get::<i32, _>("max_output") as i64, cur: m.get("currency"), sell: Rate { input: m.get("price_in"), cached: opt(&m, "price_cached", "price_in"), out: m.get("price_out") }.scale(per), weight: Rate { input: m.get("weight_in"), cached: m.get("weight_cached"), out: m.get("weight_out") }, payg: m.get("pay_as_you_go"), routes })
}
impl Route {
    pub fn post(&self, app: &App, path: &str) -> reqwest::RequestBuilder {
        let r = app.http.post(format!("{}{path}", self.url)).timeout(std::time::Duration::from_secs(900));
        if self.auth == "x-api-key" { r.header("x-api-key", &self.secret).header("anthropic-version", "2023-06-01") } else { r.bearer_auth(&self.secret) }
    }
}

// ---- Gói token ----
#[derive(serde::Serialize)]
pub struct Plan { pub service_id: i64, pub name: String, pub tokens: i64, pub used: Decimal, pub remaining: Decimal, pub period: String, pub period_start: DateTime<Utc>, pub resets_at: Option<DateTime<Utc>>, pub window_hours: i64, pub window_tokens: i64, pub window_used: Decimal, pub models: Vec<String>, pub overage: bool, pub expires_at: Option<DateTime<Utc>>, #[serde(skip)] held: Decimal }
/// Mốc bắt đầu và kết thúc kỳ hiện tại, tính từ lúc kích hoạt.
fn period(kind: &str, from: DateTime<Utc>, now: DateTime<Utc>) -> (DateTime<Utc>, Option<DateTime<Utc>>) {
    match kind {
        "total" => (from, None),
        "day" => { let s = from + chrono::Duration::days((now - from).num_days()); (s, Some(s + chrono::Duration::days(1))) }
        _ => {
            // Cộng tháng từ mốc gốc để gói mở ngày 31 không bị trôi dần về ngày 28.
            let at = |n: u32| from.checked_add_months(chrono::Months::new(n)).unwrap_or(from);
            let mut n = (((now - from).num_days() / 31) as u32).saturating_sub(1);
            while at(n + 1) <= now { n += 1; }
            (at(n), Some(at(n + 1)))
        }
    }
}
/// Các gói đang chạy của khách, gói sắp đặt lại sớm nhất đứng trước.
pub async fn plans(c: &mut PgConnection, client: i64) -> Res<Vec<Plan>> {
    let l = sqlx::query("SELECT s.id,s.name,s.activated_at,s.next_due_at,s.cycle,s.options,s.config,p.module_config,p.options defs,(SELECT coalesce(json_agg(a.module_config),'[]')::jsonb FROM services x JOIN addons a ON a.id=x.addon_id WHERE x.parent_id=s.id AND x.status='active') adds FROM services s JOIN products p ON p.id=s.product_id WHERE s.client_id=$1 AND s.status='active' AND s.addon_id IS NULL AND p.module='ai_plan' AND s.activated_at IS NOT NULL ORDER BY s.id").bind(client).fetch_all(&mut *c).await?;
    let now = Utc::now();
    let mut out = vec![];
    for r in l {
        let adds: Vec<Value> = r.get::<Value, _>("adds").as_array().cloned().unwrap_or_default();
        let cfg = crate::provision::build_config(&r.get("module_config"), &r.get("defs"), &r.get("options"), &adds, &r.get("config"));
        let n = |k: &str| num(&cfg[k]).to_i64().unwrap_or(0).max(0);
        let kind = match htc_modules::val_str(&cfg["period"]).as_str() { "day" => "day", "total" => "total", _ => "month" };
        let id: i64 = r.get("id");
        let (from, to) = period(kind, r.get("activated_at"), now);
        let wh = n("window_hours").min(720);
        let u: (Decimal, Decimal) = sqlx::query_as("SELECT coalesce(sum(credits) FILTER (WHERE created_at>=$2),0),coalesce(sum(credits) FILTER (WHERE created_at>=now()-make_interval(hours=>$3)),0) FROM ai_usage WHERE service_id=$1 AND created_at>=least($2,now()-make_interval(hours=>$3))").bind(id).bind(from).bind(wh as i32).fetch_one(&mut *c).await?;
        let held: Decimal = sqlx::query_scalar("SELECT coalesce(sum(credits),0) FROM ai_holds WHERE service_id=$1 AND expires_at>now()").bind(id).fetch_one(&mut *c).await?;
        let (tokens, wt) = (n("tokens"), n("window_tokens"));
        let mut left = Decimal::from(tokens) - u.0;
        if wh > 0 && wt > 0 { left = left.min(Decimal::from(wt) - u.1); }
        out.push(Plan { service_id: id, name: r.get("name"), tokens, used: u.0, remaining: left.max(Decimal::ZERO), period: kind.into(), period_start: from, resets_at: to, window_hours: wh, window_tokens: wt, window_used: if wh > 0 { u.1 } else { Decimal::ZERO }, models: htc_modules::val_str(&cfg["models"]).split([',', '\n']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(), overage: !matches!(htc_modules::val_str(&cfg["overage"]).as_str(), "false" | "0" | "no"), expires_at: r.get("next_due_at"), held });
    }
    out.sort_by_key(|p| p.resets_at.or(p.expires_at).unwrap_or(DateTime::<Utc>::MAX_UTC));
    Ok(out)
}
impl Plan { fn covers(&self, m: &str) -> bool { self.models.is_empty() || self.models.iter().any(|x| x == m || x.strip_suffix('*').is_some_and(|p| m.starts_with(p))) } }

// ---- Giữ chỗ và quyết toán ----
struct Hold { id: uuid::Uuid, plan: Option<i64>, sell: Rate, base: Rate, tax: Decimal, incl: bool, cur: Cur, /** Đổi từ tiền của mô hình sang tiền của khách. */ fx: Decimal, owner: Option<i64>, max_out: i64 }
fn gross(net: Decimal, rate: Decimal, incl: bool) -> Decimal { if incl { net } else { net + price::pct(net, rate) } }
/// Giữ trước phần tối đa để nhiều yêu cầu song song không tiêu quá gói hoặc số dư.
async fn hold(app: &App, k: &Key, m: &Model, est: Tok) -> Res<Hold> {
    let incl = app.setting("billing").await?["tax_inclusive"] == json!(true);
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, k.client).await?;
    let c = sqlx::query("SELECT c.currency,r.client_id AS owner,coalesce(r.ai_markup_percent,0) AS markup FROM clients c LEFT JOIN resellers r ON r.id=c.reseller_id WHERE c.id=$1").bind(k.client).fetch_one(&mut *tx).await?;
    let cur = price::currency(&mut tx, c.get("currency")).await?;
    let from = price::currency(&mut tx, &m.cur).await?;
    let fx = cur.rate / from.rate;
    let base = m.sell.scale(fx);
    let sell = base.scale(Decimal::ONE + c.get::<Decimal, _>("markup") / Decimal::from(100));
    let (_, tax) = price::tax_for(&mut tx, Some(k.client), "VN").await?;
    let id = uuid::Uuid::new_v4();
    let mut h = Hold { id, plan: None, sell, base, tax, incl, cur, fx, owner: c.get("owner"), max_out: est.out };
    let (mut had_plan, mut may_overage) = (false, true);
    if k.source != "wallet" {
        for p in plans(&mut tx, k.client).await?.into_iter().filter(|p| p.covers(&m.name)) {
            had_plan = true;
            may_overage &= p.overage;
            let left = p.remaining - p.held;
            let fixed = m.weight.of(&Tok { out: 0, ..est });
            // Gói sắp cạn: rút ngắn câu trả lời cho vừa phần còn lại, miễn là vẫn đủ dùng.
            let room = if m.weight.out.is_zero() { est.out } else { ((left - fixed) / m.weight.out).floor().to_i64().unwrap_or(0) };
            if left > fixed && (room >= est.out || (room >= 512 && (k.source == "plan" || !p.overage))) {
                h.max_out = est.out.min(room);
                h.plan = Some(p.service_id);
                exec!(&mut *tx, "INSERT INTO ai_holds(id,client_id,currency,amount,service_id,credits,expires_at) VALUES($1,$2,$3,0,$4,$5,now()+interval '20 minutes')", id, k.client, &h.cur.code, p.service_id, m.weight.of(&Tok { out: h.max_out, ..est }).round_dp(4));
                tx.commit().await?;
                return Ok(h);
            }
        }
        if k.source == "plan" || (had_plan && !may_overage) { return Err(payment(if had_plan { "Gói token đã hết trong kỳ này" } else { "Chưa có gói token nào dùng được mô hình này" })); }
    }
    if !m.payg { return Err(payment("Mô hình này chỉ bán theo gói token")); }
    let need = gross(sell.of(&est), tax, incl).round_dp(6);
    let bal = ledger::balance(&mut tx, k.client, &h.cur.code).await?;
    let held: Decimal = sqlx::query_scalar("SELECT coalesce(sum(amount),0) FROM ai_holds WHERE client_id=$1 AND currency=$2 AND expires_at>now()").bind(k.client).bind(&h.cur.code).fetch_one(&mut *tx).await?;
    if bal - held < need || bal <= Decimal::ZERO { return Err(payment(format!("Ví không đủ: cần {} {}, còn {}", need.round_dp(2), h.cur.code, (bal - held).round_dp(2)))); }
    exec!(&mut *tx, "INSERT INTO ai_holds(id,client_id,currency,amount,expires_at) VALUES($1,$2,$3,$4,now()+interval '20 minutes')", id, k.client, &h.cur.code, need);
    tx.commit().await?;
    Ok(h)
}
struct Done<'a> { tok: Tok, route: Option<&'a Route>, status: u16, ms: i64, fmt: Fmt }
async fn settle(app: &App, k: &Key, m: &Model, h: &Hold, d: Done<'_>) -> Res<()> {
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, k.client).await?;
    exec!(&mut *tx, "DELETE FROM ai_holds WHERE id=$1", h.id);
    let (mut cost, mut credits) = (Decimal::ZERO, Decimal::ZERO);
    if d.tok.any() {
        if h.plan.is_some() { credits = m.weight.of(&d.tok).round_dp(4); } else {
            let net = h.sell.of(&d.tok);
            let (net, tax) = if h.incl { let t = (net * h.tax / (Decimal::from(100) + h.tax)).round_dp(6); (net.round_dp(6) - t, t) } else { (net.round_dp(6), price::pct(net, h.tax).round_dp(6)) };
            cost = net + tax;
            let desc = format!("AI {}: {} + {} token", m.name, d.tok.input + d.tok.cached, d.tok.out);
            ledger::post(&mut tx, &format!("ai:{}", h.id), &h.cur.code, &desc, k.id.map(|i| ("ai_key", i)), &[ledger::e("wallet", Some(k.client), -cost), ledger::e("revenue", Some(k.client), net), ledger::e("tax", Some(k.client), tax)]).await?;
            if let Some(o) = h.owner {
                let whole = h.base.of(&d.tok);
                let whole = if h.incl { whole * Decimal::from(100) / (Decimal::from(100) + h.tax) } else { whole };
                let mg = (net - whole).round_dp(6);
                ledger::post(&mut tx, &format!("margin:ai:{}", h.id), &h.cur.code, &format!("Chênh lệch bán lẻ AI {}", m.name), None, &[ledger::e("wallet", Some(o), mg), ledger::e("revenue", None, -mg)]).await?;
            }
        }
    }
    let up = d.route.map(|r| r.cost.of(&d.tok) * h.fx).unwrap_or_default().round_dp(6);
    sqlx::query("INSERT INTO ai_usage(client_id,key_id,model,tokens_in,tokens_out,cost,currency,cached,credits,service_id,upstream_cost,provider_id,latency_ms,status,format) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)")
        .bind(k.client).bind(k.id).bind(&m.name).bind(d.tok.input + d.tok.cached).bind(d.tok.out).bind(cost).bind(&h.cur.code).bind(d.tok.cached).bind(credits).bind(h.plan).bind(up).bind(d.route.map(|r| r.provider)).bind(d.ms.clamp(0, i32::MAX as i64) as i32).bind(d.status as i32).bind(d.fmt.name()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

// ---- Chuyển tiếp ----
/// Ước lượng số token của phần đầu vào; ảnh và tệp nhúng tính theo mức cố định thay vì độ dài base64.
fn estimate(v: &Value) -> i64 {
    match v {
        Value::String(s) if s.len() > 2000 && (s.starts_with("data:") || !s.as_bytes()[..2000].contains(&b' ')) => 2000 + s.len() as i64 / 200,
        Value::String(s) => s.len() as i64 / 2 + 1,
        Value::Array(a) => a.iter().map(estimate).sum::<i64>() + 4,
        Value::Object(o) => o.iter().map(|(k, x)| k.len() as i64 / 4 + estimate(x)).sum::<i64>() + 4,
        _ => 1,
    }
}
/// Chỉ cho qua các trường không làm phát sinh chi phí ngoài token (công cụ chạy ở nhà cung cấp, hạng ưu tiên…).
fn clean(f: Fmt, b: &mut Value) -> Result<(), String> {
    let Some(o) = b.as_object_mut() else { return Err("thân yêu cầu phải là JSON object".into()) };
    match f {
        Fmt::Messages => {
            const OK: &[&str] = &["model", "max_tokens", "messages", "system", "stream", "temperature", "top_p", "top_k", "stop_sequences", "tools", "tool_choice", "thinking", "output_config", "cache_control"];
            o.retain(|k, _| OK.contains(&k.as_str()));
            if o.get("tools").and_then(Value::as_array).into_iter().flatten().any(|t| !matches!(t["type"].as_str(), None | Some("custom"))) { return Err("chỉ hỗ trợ công cụ do bạn tự định nghĩa (type `custom`)".into()); }
        }
        _ => {
            for k in ["service_tier", "store", "metadata", "web_search_options", "user", "background"] { o.remove(k); }
            if o.get("tools").and_then(Value::as_array).into_iter().flatten().any(|t| t["type"] != "function") { return Err("chỉ hỗ trợ công cụ kiểu `function`".into()); }
        }
    }
    Ok(())
}
async fn chat(a: A, r: Request) -> Response { serve(a.0, Fmt::Chat, r).await }
async fn messages(a: A, r: Request) -> Response { serve(a.0, Fmt::Messages, r).await }
async fn embeddings(a: A, r: Request) -> Response { serve(a.0, Fmt::Embed, r).await }
async fn serve(app: App, f: Fmt, r: Request) -> Response {
    let (mut parts, body) = r.into_parts();
    let k = match key(&app, &mut parts).await { Ok(k) => k, Err(e) => return f.app(e) };
    let mut b: Value = match axum::body::to_bytes(body, 20 << 20).await.ok().and_then(|x| serde_json::from_slice(&x).ok()) { Some(v) => v, None => return f.err(StatusCode::BAD_REQUEST, "thân yêu cầu không phải JSON", "invalid_json") };
    if let Err(e) = clean(f, &mut b) { return f.err(StatusCode::BAD_REQUEST, e, "unsupported") }
    let name = b["model"].as_str().unwrap_or("").to_string();
    if !k.models.is_empty() && !k.models.contains(&name) { return f.err(StatusCode::FORBIDDEN, "Khoá này không được dùng mô hình đó", "model_not_allowed"); }
    let m = match model(&app, &name, f.name()).await { Ok(m) => m, Err(e) => return f.app(e) };
    let stream = f != Fmt::Embed && b["stream"] == json!(true);
    let mk = if f == Fmt::Chat && !b["max_completion_tokens"].is_null() { "max_completion_tokens" } else { "max_tokens" };
    let n = b["n"].as_i64().unwrap_or(1).max(1);
    if n > 4 { return f.err(StatusCode::BAD_REQUEST, "n tối đa 4", "invalid_n"); }
    let want = if f == Fmt::Embed { 0 } else { b[mk].as_i64().unwrap_or(m.max).clamp(1, m.max) };
    let input = estimate(&b);
    let h = match hold(&app, &k, &m, Tok { input, out: want * n, ..Default::default() }).await { Ok(x) => x, Err(e) => return f.app(e) };
    if f != Fmt::Embed { b[mk] = json!((h.max_out / n).max(1)); }
    if stream && f == Fmt::Chat { b["stream_options"] = json!({"include_usage": true}); }
    let t0 = std::time::Instant::now();
    let mut last = None;
    let mut got = None;
    for (i, rt) in m.routes.iter().enumerate() {
        b["model"] = json!(rt.upstream);
        match rt.post(&app, f.path()).json(&b).send().await {
            Ok(r) if r.status().is_success() => { got = Some((i, r)); break; }
            // Lỗi do nội dung yêu cầu: thử nơi khác cũng vậy, trả cho khách.
            Ok(r) if matches!(r.status().as_u16(), 400 | 413 | 422) => {
                let st = r.status().as_u16();
                let t = r.text().await.unwrap_or_default();
                let msg = serde_json::from_str::<Value>(&t).ok().map(|v| s(&v["error"], "message")).filter(|x| !x.is_empty()).unwrap_or("yêu cầu không hợp lệ".into());
                last = Some((st, msg.replace(&rt.upstream, &m.name)));
                break;
            }
            // Lỗi khoá, hạn mức hay hệ thống của nhà cung cấp: ghi nhật ký, không để lộ, thử nơi kế tiếp.
            other => {
                let why = match other { Ok(r) => format!("HTTP {}", r.status()), Err(e) => e.without_url().to_string() };
                tracing::error!(provider = rt.provider, model = %m.name, "AI upstream: {why}");
                let _ = sqlx::query("UPDATE ai_providers SET down_until=now()+interval '1 minute' WHERE id=$1").bind(rt.provider).execute(&app.db).await;
            }
        }
    }
    let ms = move || t0.elapsed().as_millis() as i64;
    let Some((i, r)) = got else {
        let (st, msg) = last.unwrap_or((502, "Nhà cung cấp mô hình tạm thời không phục vụ được".into()));
        let _ = settle(&app, &k, &m, &h, Done { tok: Tok::default(), route: None, status: st, ms: ms(), fmt: f }).await;
        return f.err(StatusCode::from_u16(st).unwrap(), msg, if st < 500 { "upstream_rejected" } else { "upstream_error" });
    };
    if !stream {
        let v = r.json::<Value>().await.ok();
        let tok = v.as_ref().map(|v| { let t = Tok::from(f, &v["usage"]); if t.any() { t } else { Tok { input: input * 2 / 3, out: v[if f == Fmt::Messages { "content" } else { "choices" }].to_string().len() as i64 / 4, ..Default::default() } } }).unwrap_or(Tok { input: input * 2 / 3, ..Default::default() });
        if let Err(e) = settle(&app, &k, &m, &h, Done { tok, route: m.routes.get(i), status: if v.is_some() { 200 } else { 502 }, ms: ms(), fmt: f }).await { tracing::error!("AI settle: {e}"); }
        return match v { Some(mut v) => { v["model"] = json!(m.name); Json(v).into_response() } None => f.err(StatusCode::BAD_GATEWAY, "phản hồi hỏng", "upstream_error") };
    }
    // Đọc hết luồng ở tác vụ riêng: khách ngắt giữa chừng vẫn tính đúng phần đã sinh ra.
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(64);
    tokio::spawn(async move {
        let (mut st, mut buf, mut usage, mut out, mut seen) = (r.bytes_stream(), Vec::<u8>::new(), json!({}), 0i64, false);
        while let Some(Ok(x)) = st.next().await {
            buf.extend_from_slice(&x);
            let mut send = Vec::with_capacity(x.len());
            while let Some(p) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=p).collect();
                let d = std::str::from_utf8(&line).ok().and_then(|l| l.trim().strip_prefix("data:")).and_then(|d| serde_json::from_str::<Value>(d.trim()).ok());
                let Some(mut d) = d else { send.extend_from_slice(&line); continue };
                for u in [&d["usage"], &d["message"]["usage"]] { if u.is_object() { seen = true; htc_modules::merge(&mut usage, u); } }
                out += d["choices"][0]["delta"].to_string().len() as i64 + d["delta"].to_string().len() as i64;
                // Không để lộ tên gốc của mô hình.
                if d["model"].is_string() { d["model"] = json!(m.name); }
                if d["message"]["model"].is_string() { d["message"]["model"] = json!(m.name); }
                send.extend_from_slice(format!("data: {d}\n").as_bytes());
            }
            let _ = tx.send(Ok(send.into())).await;
        }
        if !buf.is_empty() { let _ = tx.send(Ok(buf.into())).await; }
        let tok = if seen { Tok::from(f, &usage) } else { Tok { input: input * 2 / 3, out: out / 6, ..Default::default() } };
        if let Err(e) = settle(&app, &k, &m, &h, Done { tok, route: m.routes.get(i), status: 200, ms: ms(), fmt: f }).await { tracing::error!("AI settle: {e}"); }
    });
    let body = Body::from_stream(futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|x| (x, rx)) }));
    ([("content-type", "text/event-stream"), ("x-accel-buffering", "no")], body).into_response()
}
async fn models(State(app): A, r: Request) -> Response {
    let mut p = r.into_parts().0;
    let k = match key(&app, &mut p).await { Ok(k) => k, Err(e) => return Fmt::Chat.app(e) };
    match sqlx::query_scalar::<_, Value>("SELECT coalesce(json_agg(json_build_object('id',m.name,'object','model','type','model','display_name',coalesce(m.label,m.name),'context_window',m.context_tokens,'owned_by','hitechcloud') ORDER BY m.sort,m.name),'[]')::jsonb FROM ai_models m JOIN ai_providers p ON p.id=m.provider_id WHERE m.enabled AND p.enabled AND (cardinality($1::text[])=0 OR m.name=ANY($1))").bind(&k.models).fetch_one(&app.db).await { Ok(v) => Json(json!({"object": "list", "data": v})).into_response(), Err(e) => Fmt::Chat.app(e.into()) }
}

// ---- Khách hàng ----
pub async fn my_plans(State(app): A, c: Client) -> Res { c.need("ai")?; let mut db = app.db.acquire().await?; Ok(Json(json!(plans(&mut db, c.id).await?))) }
pub async fn my_keys(State(app): A, c: Client) -> Res {
    c.need("ai")?;
    Ok(Json(rows!(&app.db, "SELECT k.id,k.name,k.prefix,k.source,k.models,k.ip_allow,k.expires_at,k.monthly_limit,k.daily_limit,k.monthly_tokens,k.rpm,k.enabled,k.last_used_at,k.created_at,u.cost month_cost,u.tokens month_tokens FROM ai_keys k,LATERAL (SELECT coalesce(sum(cost),0) cost,coalesce(sum(tokens_in+tokens_out),0) tokens FROM ai_usage u WHERE u.key_id=k.id AND u.created_at>=date_trunc('month',now())) u WHERE client_id=$1 ORDER BY id DESC", c.id)))
}
type Limits = (String, Vec<String>, Vec<String>, Option<DateTime<Utc>>, Option<Decimal>, Option<Decimal>, Option<i64>, Option<i32>);
fn limits(b: &Value) -> Res<Limits> {
    let src = match s(b, "source").as_str() { "" => "auto".into(), x @ ("auto" | "plan" | "wallet") => x.to_string(), _ => return Err(bad("nguồn trả tiền không hợp lệ")) };
    let list = |k: &str| b[k].as_array().into_iter().flatten().map(htc_modules::val_str).filter(|x| !x.is_empty()).take(200).collect::<Vec<_>>();
    let ips = list("ip_allow");
    if ips.iter().any(|i| i.parse::<std::net::IpAddr>().is_err()) { return Err(bad("danh sách IP không hợp lệ")); }
    let exp = match s(b, "expires_at").as_str() { "" => None, x => Some(DateTime::parse_from_rfc3339(x).map(|d| d.with_timezone(&Utc)).map_err(|_| bad("ngày hết hạn không hợp lệ"))?) };
    let pos = |k: &str| Some(num(&b[k])).filter(|d| *d > Decimal::ZERO);
    Ok((src, list("models"), ips, exp, pos("monthly_limit"), pos("daily_limit"), pos("monthly_tokens").and_then(|d| d.to_i64()), pos("rpm").and_then(|d| d.to_i32())))
}
pub async fn key_add(State(app): A, c: Client, Json(b): J) -> Res {
    c.need("ai")?;
    super::public::feature(&app, "ai_models").await?;
    let l = limits(&b)?;
    let t = crypto::token("sk-htc-");
    let id: i64 = sqlx::query_scalar("INSERT INTO ai_keys(client_id,name,prefix,key_hash,source,models,ip_allow,expires_at,monthly_limit,daily_limit,monthly_tokens,rpm) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) RETURNING id").bind(c.id).bind(need(&b, "name")?).bind(&t[..12]).bind(crypto::sha(&t)).bind(l.0).bind(l.1).bind(l.2).bind(l.3).bind(l.4).bind(l.5).bind(l.6).bind(l.7).fetch_one(&app.db).await?;
    Ok(Json(json!({"id": id, "key": t, "base_url": format!("{}/v1", app.cfg.api_url.trim_end_matches('/')), "anthropic_base_url": app.cfg.api_url.trim_end_matches('/')})))
}
pub async fn key_put(State(app): A, c: Client, Path(id): Path<i64>, Json(b): J) -> Res {
    c.need("ai")?;
    let l = limits(&b)?;
    let n = sqlx::query("UPDATE ai_keys SET name=$3,enabled=$4,source=$5,models=$6,ip_allow=$7,expires_at=$8,monthly_limit=$9,daily_limit=$10,monthly_tokens=$11,rpm=$12 WHERE id=$1 AND client_id=$2").bind(id).bind(c.id).bind(need(&b, "name")?).bind(b["enabled"] != json!(false)).bind(l.0).bind(l.1).bind(l.2).bind(l.3).bind(l.4).bind(l.5).bind(l.6).bind(l.7).execute(&app.db).await?.rows_affected();
    if n == 0 { return Err(not_found("không có khoá này")); }
    Ok(Json(json!({"ok": true})))
}
pub async fn my_logs(State(app): A, c: Client, Query(q): Query<HashMap<String, String>>) -> Res {
    c.need("ai")?;
    let before = q.get("before").and_then(|x| x.parse::<i64>().ok()).unwrap_or(i64::MAX);
    Ok(Json(rows!(&app.db, "SELECT u.id,u.model,u.format,u.tokens_in,u.cached,u.tokens_out,u.cost,u.credits,u.currency,u.status,u.latency_ms,u.created_at,k.name key_name,s.name plan_name FROM ai_usage u LEFT JOIN ai_keys k ON k.id=u.key_id LEFT JOIN services s ON s.id=u.service_id WHERE u.client_id=$1 AND u.id<$2 ORDER BY u.id DESC LIMIT 100", c.id, before)))
}

// ---- Quản trị ----
/// Danh sách mô hình nhà cung cấp đang có, kèm giá vốn nếu họ công bố trong API.
async fn remote_models(app: &App, id: i64) -> Res<Vec<Value>> {
    let p = sqlx::query("SELECT base_url,secret_enc,auth FROM ai_providers WHERE id=$1").bind(id).fetch_optional(&app.db).await?.ok_or_else(|| not_found("không có nhà cung cấp này"))?;
    let key = app.vault.open_opt(p.get::<Option<&str>, _>("secret_enc"))?;
    let rb = app.http.get(format!("{}/models?limit=1000", p.get::<String, _>("base_url").trim_end_matches('/'))).timeout(std::time::Duration::from_secs(30));
    let rb = if p.get::<String, _>("auth") == "x-api-key" { rb.header("x-api-key", key).header("anthropic-version", "2023-06-01") } else { rb.bearer_auth(key) };
    let r = rb.send().await.map_err(|e| bad(format!("không gọi được nhà cung cấp: {}", e.without_url())))?;
    if !r.status().is_success() { return Err(bad(format!("nhà cung cấp trả HTTP {}", r.status().as_u16()))); }
    let v: Value = r.json().await.map_err(|_| bad("nhà cung cấp trả dữ liệu lạ"))?;
    let million = Decimal::from(1_000_000);
    Ok(v["data"].as_array().into_iter().flatten().filter_map(|m| {
        let id = m["id"].as_str()?;
        // OpenRouter và các nơi tương tự công bố giá USD cho mỗi token.
        let usd = |k: &str| Some(num(&m["pricing"][k]) * million).filter(|d| *d > Decimal::ZERO);
        Some(json!({"upstream": id, "label": m["display_name"].as_str().or(m["name"].as_str()).unwrap_or(id), "context_tokens": m["context_length"].as_i64().or(m["context_window"].as_i64()).or(m["max_input_tokens"].as_i64()), "max_output": m["max_tokens"].as_i64().or(m["top_provider"]["max_completion_tokens"].as_i64()), "usd_in": usd("prompt"), "usd_cached": usd("input_cache_read"), "usd_out": usd("completion")}))
    }).collect())
}
pub async fn sync_list(State(app): A, u: Staff, Path(id): Path<i64>) -> Res {
    u.need("settings.read")?;
    let have: Vec<String> = sqlx::query_scalar("SELECT upstream FROM ai_models WHERE provider_id=$1 UNION SELECT upstream FROM ai_routes WHERE provider_id=$1").bind(id).fetch_all(&app.db).await?;
    let mut l = remote_models(&app, id).await?;
    for m in &mut l { m["have"] = json!(have.iter().any(|h| m["upstream"] == h.as_str())); }
    Ok(Json(json!(l)))
}
/// Thêm các mô hình đã chọn. Chưa có giá bán thì để tắt, không bao giờ bán giá 0 do quên.
pub async fn sync_import(State(app): A, u: Staff, Path(id): Path<i64>, Json(b): J) -> Res {
    u.need("settings.write")?;
    let want: Vec<String> = b["models"].as_array().into_iter().flatten().map(htc_modules::val_str).collect();
    let k = Decimal::ONE + num(&b["markup_percent"]).max(Decimal::ZERO) / Decimal::from(100);
    let code = s(&b, "currency");
    let mut db = app.db.acquire().await?;
    let cur = price::currency(&mut db, if code.is_empty() { "VND" } else { &code }).await?;
    let usd = price::currency(&mut db, "USD").await?;
    let mut n = 0;
    for m in remote_models(&app, id).await?.into_iter().filter(|m| want.iter().any(|w| m["upstream"] == w.as_str())) {
        let conv = |k: &str| if m[k].is_null() { None } else { Some((num(&m[k]) * cur.rate / usd.rate).round_dp(6)) };
        let (ci, cc, co) = (conv("usd_in"), conv("usd_cached"), conv("usd_out"));
        let up = s(&m, "upstream");
        n += sqlx::query("INSERT INTO ai_models(provider_id,name,upstream,label,context_tokens,max_output,currency,cost_in,cost_cached,cost_out,price_in,price_cached,price_out,enabled) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,false) ON CONFLICT (name) DO NOTHING").bind(id).bind(up.rsplit('/').next().unwrap_or(&up)).bind(&up).bind(s(&m, "label")).bind(m["context_tokens"].as_i64().map(|x| x as i32)).bind(m["max_output"].as_i64().unwrap_or(4096).clamp(1, 1 << 20) as i32).bind(&cur.code)
            .bind(ci.unwrap_or_default()).bind(cc).bind(co.unwrap_or_default()).bind((ci.unwrap_or_default() * k).round_dp(6)).bind(cc.map(|x| (x * k).round_dp(6))).bind((co.unwrap_or_default() * k).round_dp(6)).execute(&mut *db).await?.rows_affected();
    }
    app.audit("staff", Some(u.id), "ai.sync", &id.to_string(), &u.ip, json!({"added": n})).await;
    Ok(Json(json!({"added": n})))
}
/// Doanh thu theo lượng dùng, giá vốn và tiền bán gói, theo tháng.
pub async fn profit(State(app): A, u: Staff, Query(q): Query<HashMap<String, String>>) -> Res {
    u.need("reports.read")?;
    let m = q.get("months").and_then(|m| m.parse::<i32>().ok()).unwrap_or(3).clamp(1, 24);
    Ok(Json(json!({
        "models": rows!(&app.db, "SELECT u.model,u.currency,count(*) calls,count(*) FILTER (WHERE u.status>=400) errors,sum(u.tokens_in) tokens_in,sum(u.cached) cached,sum(u.tokens_out) tokens_out,sum(u.cost) revenue,sum(u.credits) credits,sum(u.upstream_cost) cost,sum(u.upstream_cost) FILTER (WHERE u.service_id IS NOT NULL) plan_cost,round(avg(u.latency_ms) FILTER (WHERE u.status<400)) latency_ms FROM ai_usage u WHERE u.created_at>=date_trunc('month',now())-make_interval(months=>$1-1) GROUP BY 1,2 ORDER BY 8 DESC,3 DESC", m),
        "plans": rows!(&app.db, "SELECT p.name,v.currency,count(DISTINCT s.id) services,sum(i.amount) revenue,(SELECT coalesce(sum(x.upstream_cost),0) FROM ai_usage x JOIN services y ON y.id=x.service_id WHERE y.product_id=p.id AND x.currency=v.currency AND x.created_at>=date_trunc('month',now())-make_interval(months=>$1-1)) cost FROM invoice_items i JOIN invoices v ON v.id=i.invoice_id AND v.status='paid' JOIN services s ON s.id=i.service_id JOIN products p ON p.id=s.product_id WHERE p.module='ai_plan' AND v.paid_at>=date_trunc('month',now())-make_interval(months=>$1-1) GROUP BY p.id,v.currency ORDER BY 4 DESC", m),
        "months": rows!(&app.db, "SELECT to_char(date_trunc('month',created_at),'YYYY-MM') AS month,currency,sum(cost) revenue,sum(upstream_cost) cost FROM ai_usage WHERE created_at>=date_trunc('month',now())-make_interval(months=>$1-1) GROUP BY 1,2 ORDER BY 1", m)
    })))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn periods_do_not_drift() {
        let d = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let (a, b) = period("month", d("2026-01-31T08:00:00Z"), d("2026-04-15T00:00:00Z"));
        assert_eq!((a, b), (d("2026-03-31T08:00:00Z"), Some(d("2026-04-30T08:00:00Z"))));
        assert_eq!(period("month", d("2026-01-31T08:00:00Z"), d("2026-02-28T08:00:00Z")).0, d("2026-02-28T08:00:00Z"));
        assert_eq!(period("month", d("2020-05-10T00:00:00Z"), d("2026-05-09T23:59:59Z")).0, d("2026-04-10T00:00:00Z"));
        assert_eq!(period("day", d("2026-01-01T06:00:00Z"), d("2026-01-03T05:00:00Z")).0, d("2026-01-02T06:00:00Z"));
    }
    #[test]
    fn usage_and_cleaning() {
        let t = Tok::from(Fmt::Chat, &json!({"prompt_tokens": 1000, "prompt_tokens_details": {"cached_tokens": 600}, "completion_tokens": 50}));
        assert_eq!(t, Tok { input: 400, cached: 600, out: 50, write_extra: 0 });
        let t = Tok::from(Fmt::Messages, &json!({"input_tokens": 10, "cache_read_input_tokens": 600, "cache_creation_input_tokens": 400, "cache_creation": {"ephemeral_1h_input_tokens": 200}, "output_tokens": 5}));
        assert_eq!(t, Tok { input: 410, cached: 600, out: 5, write_extra: 250 });
        assert!(clean(Fmt::Messages, &mut json!({"tools": [{"type": "web_search_20250305", "name": "x"}]})).is_err());
        assert!(clean(Fmt::Messages, &mut json!({"tools": [{"name": "x", "input_schema": {}}]})).is_ok());
        assert!(estimate(&json!({"url": format!("data:image/png;base64,{}", "A".repeat(1_000_000))})) < 10_000);
    }
}
