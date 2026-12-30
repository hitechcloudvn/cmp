use super::*;
use crate::{auth::Client, billing::{invoice, price::{self, num}}, events};
use axum::{extract::{Path, RawQuery}, http::HeaderMap};
use htc_modules::gateway::{new_code, Charge, Hook, Paid};
use rust_decimal::Decimal;
use sqlx::Row;

pub fn hooks() -> Api { Api::new().post("/pay/{code}", "Webhook từ cổng thanh toán", hook).get("/pay/{code}", "Webhook dạng GET (VNPAY IPN)", hook) }
pub async fn gateways(app: &App, cur: &str) -> Res<Value> { Ok(rows!(&app.db, "SELECT code,module,name,fee_percent,instructions FROM gateways WHERE enabled AND (cardinality(currencies)=0 OR $1=ANY(currencies)) ORDER BY sort,id", cur)) }
pub async fn gw(app: &App, code: &str) -> Res<(std::sync::Arc<dyn htc_modules::gateway::Gateway>, Value, Decimal)> {
    let r = sqlx::query("SELECT module,config_enc,fee_percent FROM gateways WHERE code=$1 AND enabled").bind(code).fetch_optional(&app.db).await?.ok_or_else(|| not_found("cổng thanh toán không khả dụng"))?;
    let m = app.reg.gateways.get(&r.get::<String, _>(0)).cloned().ok_or_else(|| bad("module cổng không tồn tại"))?;
    Ok((m, serde_json::from_str(&app.vault.open_opt(r.get(1))?).unwrap_or(json!({})), r.get(2)))
}
pub async fn start(State(app): State<App>, c: Client, h: HeaderMap, Path(inv): Path<i64>, Json(b): Json<Value>) -> Res {
    c.need("billing")?;
    let g = need(&b, "gateway")?;
    let mut db = app.db.acquire().await?;
    let i = sqlx::query("SELECT i.number,i.currency,i.total-i.paid AS due,i.status,k.email FROM invoices i JOIN clients k ON k.id=i.client_id WHERE i.id=$1 AND i.client_id=$2").bind(inv).bind(c.id).fetch_one(&mut *db).await?;
    if i.get::<String, _>("status") != "unpaid" { return Err(bad("hoá đơn không còn chờ thanh toán")); }
    let cur = price::currency(&mut db, i.get("currency")).await?;
    if !gateways(&app, &cur.code).await?.as_array().unwrap().iter().any(|x| x["code"] == json!(g)) { return Err(bad("cổng này không nhận tiền tệ của hoá đơn")); }
    let (m, cfg, pct) = gw(&app, &g).await?;
    let due = cur.round(i.get("due"));
    let fee = cur.round(price::pct(due, pct));
    let code = new_code();
    let back = match super::public::reseller(&app, &h).await? { Some(r) => format!("https://{}", s(&r, "domain")), None => app.cfg.portal_url.trim_end_matches('/').into() };
    let mut ch = Charge { code: code.clone(), amount: due + fee, currency: cur.code.clone(), description: format!("Thanh toan {}", i.get::<String, _>("number")), return_url: format!("{back}/invoices/{inv}?paid={code}"), cancel_url: format!("{back}/invoices/{inv}"), notify_url: format!("{}/api/webhooks/pay/{g}?cmp={code}", app.cfg.api_url.trim_end_matches('/')), email: i.get("email"), ip: c.ip.clone(), num: 0 };
    // Ghi trước khi gọi cổng: tiền về thì chắc chắn tìm được khoản này.
    ch.num = sqlx::query_scalar("INSERT INTO payments(code,client_id,invoice_id,gateway,amount,currency,data) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING num").bind(&code).bind(c.id).bind(inv).bind(&g).bind(ch.amount).bind(&cur.code).bind(json!({"fee": fee})).fetch_one(&mut *db).await?;
    drop(db);
    let st = m.start(&cfg, &ch).await?;
    exec!(&app.db, "UPDATE payments SET external_id=$2 WHERE code=$1", &code, &st.external_id);
    // Ứng dụng cài trên máy không gửi biểu mẫu sang trình duyệt ngoài được, nên có thêm liên kết dùng một lần.
    let mut open = Value::Null;
    if st.instructions["type"] == "form" { let mut d = app.db.acquire().await?; let t = super::account::one_time(&mut d, "pay_form", inv, 30, st.instructions.clone()).await?; open = json!(format!("{}/api/public/pay-form/{t}", app.cfg.api_url.trim_end_matches('/'))); }
    Ok(Json(json!({"code": code, "amount": ch.amount, "fee": fee, "currency": cur.code, "redirect": st.redirect, "instructions": st.instructions, "open_url": open})))
}
/// Trang tự gửi biểu mẫu sang cổng thanh toán.
pub async fn form(State(app): State<App>, Path(t): Path<String>) -> Res<axum::response::Response> {
    use axum::response::IntoResponse;
    let (_, v) = super::account::take(&app, "pay_form", &t).await?;
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;");
    let f: String = v["fields"].as_object().into_iter().flatten().map(|(k, x)| format!("<input type=hidden name=\"{}\" value=\"{}\">", esc(k), esc(&x.as_str().map(String::from).unwrap_or_else(|| x.to_string())))).collect();
    let html = format!("<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\"><title>Thanh toán</title><form id=f method=post action=\"{}\">{f}<button>Tiếp tục thanh toán</button></form><script>document.getElementById('f').submit()</script>", esc(v["action"].as_str().unwrap_or("")));
    Ok(([("content-type", "text/html; charset=utf-8"), ("content-security-policy", "default-src 'none'; script-src 'unsafe-inline'; form-action https:; base-uri 'none'; frame-ancestors 'none'"), ("referrer-policy", "origin")], html).into_response())
}
async fn load(app: &App, gateway: &str, by: &str) -> Res<Option<(Charge, String)>> {
    let r = sqlx::query("SELECT p.*,k.email FROM payments p JOIN clients k ON k.id=p.client_id WHERE p.gateway=$1 AND (p.code=$2 OR 'num:'||p.num=$2)").bind(gateway).bind(by).fetch_optional(&app.db).await?;
    Ok(r.map(|p| (Charge { code: p.get("code"), amount: p.get("amount"), currency: p.get("currency"), email: p.get("email"), num: p.get("num"), ..Default::default() }, p.get::<Option<String>, _>("external_id").unwrap_or_default())))
}
/// Hỏi cổng về một khoản đang chờ và ghi nhận nếu đã trả.
async fn recheck(app: &App, gateway: &str, code: &str) -> Res<()> {
    let Some((ch, ext)) = load(app, gateway, code).await? else { return Ok(()) };
    let (m, cfg, _) = gw(app, gateway).await?;
    match m.query(&cfg, &ext, &ch).await {
        Ok(Some(paid)) => { apply(app, gateway, &paid).await?; }
        Err(e) => tracing::debug!("query {code}: {e}"),
        _ => {}
    }
    Ok(())
}
/// Khách trả xong rồi đóng trình duyệt và webhook bị rơi: hỏi lại các khoản còn chờ trong hai ngày gần nhất, thưa dần.
pub async fn sweep(app: &App) -> Res<()> {
    let l = sqlx::query("UPDATE payments SET checked_at=now() WHERE id IN (SELECT p.id FROM payments p JOIN invoices i ON i.id=p.invoice_id WHERE p.status='pending' AND i.status='unpaid' AND p.external_id IS NOT NULL AND p.created_at BETWEEN now()-interval '2 days' AND now()-interval '3 minutes' AND now()-coalesce(p.checked_at,p.created_at) > greatest(interval '4 minutes',(now()-p.created_at)/6) ORDER BY p.checked_at NULLS FIRST LIMIT 25) RETURNING gateway,code").fetch_all(&app.db).await?;
    for r in l { if let Err(e) = recheck(app, r.get(0), r.get(1)).await { tracing::warn!("hỏi lại khoản {}: {}", r.get::<String, _>(1), e.message); } }
    Ok(())
}
/// Trình duyệt hỏi khoản này đã trả chưa; nếu chưa thì hỏi thẳng cổng.
pub async fn check(State(app): State<App>, c: Client, Path(code): Path<String>) -> Res {
    c.need("billing")?;
    let p = sqlx::query("SELECT p.gateway,p.status,i.status ist FROM payments p JOIN invoices i ON i.id=p.invoice_id WHERE p.code=$1 AND p.client_id=$2").bind(&code).bind(c.id).fetch_one(&app.db).await?;
    if p.get::<String, _>("status") == "pending" && p.get::<String, _>("ist") == "unpaid" {
        crate::auth::throttle(&app, &format!("paycheck:{code}"), 60, 10).await?;
        recheck(&app, p.get("gateway"), &code).await?;
    }
    Ok(Json(row!(&app.db, "SELECT p.status,i.status AS invoice_status,i.id AS invoice_id FROM payments p JOIN invoices i ON i.id=p.invoice_id WHERE p.code=$1 AND p.client_id=$2", &code, c.id)))
}
pub async fn apply(app: &App, gateway: &str, p: &Paid) -> Res<bool> {
    let mut tx = app.db.begin().await?;
    let r = sqlx::query("SELECT invoice_id,amount,currency,data FROM payments WHERE (code=$1 OR 'num:'||num=$1) AND gateway=$2").bind(&p.code).bind(gateway).fetch_optional(&mut *tx).await?;
    let Some(r) = r.filter(|r| r.get::<String, _>("currency") == p.currency) else {
        // Tiền thật đã về nhưng không khớp: báo nhân viên một lần để gắn tay.
        if exec!(&mut *tx, "INSERT INTO gateway_log(gateway,ok,detail,raw) SELECT $1,false,$2,$3 WHERE NOT EXISTS(SELECT 1 FROM gateway_log WHERE gateway=$1 AND detail=$2)", gateway, format!("không khớp: {} {}", p.code, p.reference), json!({"code": p.code, "reference": p.reference, "amount": p.amount, "currency": p.currency})) > 0 {
            events::emit(&mut tx, "payment.unmatched", None, json!({"gateway": gateway, "reference": p.reference, "amount": p.amount, "currency": p.currency})).await?;
        }
        tx.commit().await?;
        return Ok(false);
    };
    // Phí khách trả thêm cho cổng không cộng vào hoá đơn; trả thiếu thì toàn bộ số nhận được tính cho hoá đơn.
    let fee = if p.amount >= r.get("amount") { num(&r.get::<Value, _>("data")["fee"]) } else { Decimal::ZERO };
    let new = invoice::receive(app, &mut tx, r.get("invoice_id"), gateway, &p.reference, p.amount - fee, &p.currency, fee.max(p.fee), json!({"code": p.code})).await?;
    if p.amount >= r.get("amount") { exec!(&mut *tx, "UPDATE payments SET status='paid',paid_at=coalesce(paid_at,now()) WHERE code=$1 OR 'num:'||num=$1", &p.code); }
    tx.commit().await?;
    Ok(new)
}
async fn hook(State(app): State<App>, Path(code): Path<String>, h: HeaderMap, RawQuery(q): RawQuery, body: axum::body::Bytes) -> Result<axum::response::Response, AppError> {
    use axum::response::IntoResponse;
    let (m, cfg, _) = gw(&app, &code).await?;
    let hk = Hook { headers: h.iter().map(|(k, v)| (k.as_str().to_lowercase(), v.to_str().unwrap_or("").to_string())).collect(), query: url::form_urlencoded::parse(q.unwrap_or_default().as_bytes()).into_owned().collect(), body: String::from_utf8_lossy(&body).into_owned() };
    // `cmp` do CMP gắn vào địa chỉ nhận; không có thì tìm mã trong thân. Chỉ dùng để biết nên hỏi lại khoản nào.
    let about = match hk.query.get("cmp").cloned().or_else(|| hk.query.values().chain([&hk.body]).find_map(|t| htc_modules::gateway::find_code(t))) { Some(c) => load(&app, &code, &c).await?, None => None };
    let done = m.notify(&cfg, &hk, about.as_ref().map(|(c, e)| (c, e.as_str()))).await;
    let mut ok = None;
    match done {
        Ok(r) => {
            for p in &r.paid { apply(&app, &code, p).await?; exec!(&app.db, "INSERT INTO gateway_log(gateway,ok,detail,raw) VALUES($1,true,$2,$3)", &code, format!("{} {} {}", p.code, p.amount, p.currency), json!({"reference": p.reference})); }
            ok = Some(r.reply);
        }
        Err(e) => {
            exec!(&app.db, "INSERT INTO gateway_log(gateway,ok,detail,raw) VALUES($1,false,$2,$3)", &code, e.to_string(), json!({"body": hk.body.chars().take(2000).collect::<String>()}));
        }
    }
    // Trình duyệt của khách được cổng đưa về bằng POST: chuyển tiếp sang trang hoá đơn.
    if let (true, Some((c, _))) = (hk.query.contains_key("back"), &about) {
        let inv: i64 = sqlx::query_scalar("SELECT invoice_id FROM payments WHERE code=$1").bind(&c.code).fetch_one(&app.db).await?;
        return Ok(axum::response::Redirect::to(&format!("{}/invoices/{inv}?paid={}", app.cfg.portal_url.trim_end_matches('/'), c.code)).into_response());
    }
    Ok(match ok.ok_or_else(|| bad("webhook không hợp lệ"))? { Value::Null => Json(json!({"success": true})).into_response(), Value::String(t) => axum::response::Html(t).into_response(), v => Json(v).into_response() })
}
