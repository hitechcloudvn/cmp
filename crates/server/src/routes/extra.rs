//! Tích hợp do khách tự cấu hình: webhook, giám sát, Telegram. Kèm danh sách việc cài đặt và trang pháp lý.
use super::*;
use crate::{auth::{self, Client, Staff}, crypto, events, net};
use axum::extract::Path;
use sqlx::Row;
use super::public::feature;
type A = State<App>;
type J = Json<Value>;

pub fn client(a: Api) -> Api {
    a.get("/webhooks", "Webhook của tôi", hooks).post("/webhooks", "Thêm webhook; khoá ký chỉ trả một lần", hook_add).put("/webhooks/{id}", "Sửa webhook", hook_put).del("/webhooks/{id}", "Xoá webhook", hook_del)
        .post("/webhooks/{id}/test", "Gửi thử sự kiện ping", hook_test).get("/webhooks/{id}/deliveries", "50 lượt gửi gần nhất", hook_log).post("/webhook-deliveries/{id}/retry", "Gửi lại một lượt", hook_retry)
        .get("/monitors", "Giám sát của tôi", monitors).post("/monitors", "Thêm giám sát", mon_add).get("/monitors/{id}", "Lịch sử giám sát", mon).put("/monitors/{id}", "Sửa giám sát", mon_put).del("/monitors/{id}", "Xoá giám sát", mon_del)
        .get("/telegram", "Trạng thái nhận tin Telegram", tg).post("/telegram", "Lấy liên kết nối Telegram", tg_link).del("/telegram", "Ngừng nhận tin Telegram", tg_off)
}
// ---- Webhook ----
async fn hooks(State(app): A, c: Client) -> Res {
    c.need("account")?;
    Ok(Json(json!({"items": rows!(&app.db, "SELECT w.id,w.name,w.url,w.events,w.enabled,w.created_at,(SELECT status FROM webhook_deliveries d WHERE d.webhook_id=w.id ORDER BY id DESC LIMIT 1) last_status FROM webhooks w WHERE client_id=$1 ORDER BY id", c.id), "events": events::client_events()})))
}
async fn hook_input(b: &Value) -> Res<(String, String, Vec<String>)> {
    let url = need(b, "url")?;
    if !url.starts_with("https://") || url.len() > 500 { return Err(bad("địa chỉ webhook phải bắt đầu bằng https://")); }
    net::client(&url).await?;
    let ev: Vec<String> = b["events"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let known = events::client_events();
    if let Some(x) = ev.iter().find(|e| !known.contains(&e.as_str())) { return Err(bad(format!("không có sự kiện `{x}`"))); }
    Ok((s(b, "name").chars().take(100).collect(), url, ev))
}
async fn hook_add(State(app): A, c: Client, Json(b): J) -> Res {
    c.need("account")?;
    if c.impersonator.is_some() { return Err(forbidden("chỉ khách tự thêm được webhook")); }
    let (n, u, e) = hook_input(&b).await?;
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM webhooks WHERE client_id=$1").bind(c.id).fetch_one(&app.db).await? >= 10 { return Err(bad("mỗi tài khoản có tối đa 10 webhook")); }
    let sec = crypto::token("whsec_");
    let id: i64 = sqlx::query_scalar("INSERT INTO webhooks(client_id,name,url,events,secret_enc) VALUES($1,$2,$3,$4,$5) RETURNING id").bind(c.id).bind(n).bind(&u).bind(e).bind(app.vault.seal(&sec)).fetch_one(&app.db).await?;
    let (k, a) = c.actor();
    app.audit(k, a, "webhook.create", &u, &c.ip, json!({})).await;
    Ok(Json(json!({"id": id, "secret": sec})))
}
async fn hook_put(State(app): A, c: Client, Path(id): Path<i64>, Json(b): J) -> Res {
    c.need("account")?;
    let mut old = row!(&app.db, "SELECT name,url,events,enabled FROM webhooks WHERE id=$1 AND client_id=$2", id, c.id);
    htc_modules::merge(&mut old, &b);
    let (n, u, e) = hook_input(&old).await?;
    exec!(&app.db, "UPDATE webhooks SET name=$3,url=$4,events=$5,enabled=$6 WHERE id=$1 AND client_id=$2", id, c.id, n, u, e, old["enabled"] != json!(false));
    ok()
}
async fn hook_del(State(app): A, c: Client, Path(id): Path<i64>) -> Res { c.need("account")?; if exec!(&app.db, "DELETE FROM webhooks WHERE id=$1 AND client_id=$2", id, c.id) == 0 { return Err(not_found("không tìm thấy webhook")); } ok() }
async fn hook_test(State(app): A, c: Client, Path(id): Path<i64>) -> Res {
    c.need("account")?;
    auth::throttle(&app, &format!("hooktest:{}", c.id), 20, 60).await?;
    if exec!(&app.db, "INSERT INTO webhook_deliveries(webhook_id,event,payload) SELECT id,'ping',jsonb_build_object('event','ping','client_id',client_id,'created_at',now(),'data',jsonb_build_object('message','Xin chào từ HiTechCloud CMP')) FROM webhooks WHERE id=$1 AND client_id=$2", id, c.id) == 0 { return Err(not_found("không tìm thấy webhook")); }
    ok()
}
async fn hook_log(State(app): A, c: Client, Path(id): Path<i64>) -> Res { c.need("account")?; Ok(Json(rows!(&app.db, "SELECT d.id,d.event,d.status,d.attempts,d.response,d.payload,d.created_at FROM webhook_deliveries d JOIN webhooks w ON w.id=d.webhook_id WHERE w.id=$1 AND w.client_id=$2 ORDER BY d.id DESC LIMIT 50", id, c.id))) }
async fn hook_retry(State(app): A, c: Client, Path(id): Path<i64>) -> Res {
    c.need("account")?;
    auth::throttle(&app, &format!("hooktest:{}", c.id), 20, 60).await?;
    if exec!(&app.db, "UPDATE webhook_deliveries d SET status='queued',attempts=0,run_at=now() FROM webhooks w WHERE w.id=d.webhook_id AND d.id=$1 AND w.client_id=$2 AND d.status<>'queued'", id, c.id) == 0 { return Err(not_found("không tìm thấy lượt gửi đã xong")); }
    ok()
}
// ---- Giám sát ----
async fn monitors(State(app): A, c: Client) -> Res {
    c.need("services")?;
    Ok(Json(rows!(&app.db, "SELECT m.id,m.name,m.kind,m.target,m.keyword,m.interval_min,m.enabled,m.status,m.latency_ms,m.note,m.changed_at,m.last_check_at,(SELECT round(100.0*count(*) FILTER (WHERE ok)/nullif(count(*),0),2) FROM monitor_checks k WHERE k.monitor_id=m.id AND at>now()-interval '30 days') uptime FROM monitors m WHERE client_id=$1 ORDER BY name,id", c.id)))
}
fn mon_input(b: &Value) -> Res<(String, String, String, String, i32)> {
    let (kind, target) = (need(b, "kind")?, need(b, "target")?);
    if target.len() > 500 { return Err(bad("địa chỉ quá dài")); }
    match kind.as_str() {
        "http" => { let u = url::Url::parse(&target).map_err(|_| bad("địa chỉ không hợp lệ"))?; if !matches!(u.scheme(), "http" | "https") { return Err(bad("địa chỉ phải bắt đầu bằng http:// hoặc https://")); } }
        "tcp" => { net::split(&target)?; }
        _ => return Err(bad("loại giám sát phải là http hoặc tcp")),
    }
    let iv: i32 = s(b, "interval_min").parse().unwrap_or(5);
    if !(1..=1440).contains(&iv) { return Err(bad("chu kỳ kiểm tra từ 1 đến 1440 phút")); }
    let name: String = s(b, "name").chars().take(100).collect();
    Ok((if name.is_empty() { target.chars().take(100).collect() } else { name }, kind, target, s(b, "keyword").chars().take(200).collect(), iv))
}
async fn mon_add(State(app): A, c: Client, Json(b): J) -> Res {
    c.need("services")?;
    feature(&app, "monitors").await?;
    let (n, k, t, w, iv) = mon_input(&b)?;
    let max = app.setting("limits").await?["monitors"].as_i64().unwrap_or(10);
    let mut tx = app.db.begin().await?;
    exec!(&mut *tx, "SELECT 1 FROM clients WHERE id=$1 FOR UPDATE", c.id);
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM monitors WHERE client_id=$1").bind(c.id).fetch_one(&mut *tx).await? >= max { return Err(bad(format!("mỗi tài khoản có tối đa {max} giám sát"))); }
    let id: i64 = sqlx::query_scalar("INSERT INTO monitors(client_id,name,kind,target,keyword,interval_min) VALUES($1,$2,$3,$4,$5,$6) RETURNING id").bind(c.id).bind(n).bind(k).bind(t).bind(w).bind(iv).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"id": id})))
}
async fn mon_put(State(app): A, c: Client, Path(id): Path<i64>, Json(b): J) -> Res {
    c.need("services")?;
    let mut old = row!(&app.db, "SELECT name,kind,target,keyword,interval_min,enabled FROM monitors WHERE id=$1 AND client_id=$2", id, c.id);
    htc_modules::merge(&mut old, &b);
    let (n, k, t, w, iv) = mon_input(&old)?;
    exec!(&app.db, "UPDATE monitors SET status=CASE WHEN target=$5 AND kind=$4 THEN status ELSE 'pending' END,fails=0,name=$3,kind=$4,target=$5,keyword=$6,interval_min=$7,enabled=$8,next_check_at=now() WHERE id=$1 AND client_id=$2", id, c.id, n, k, t, w, iv, old["enabled"] != json!(false));
    ok()
}
async fn mon_del(State(app): A, c: Client, Path(id): Path<i64>) -> Res { c.need("services")?; if exec!(&app.db, "DELETE FROM monitors WHERE id=$1 AND client_id=$2", id, c.id) == 0 { return Err(not_found("không tìm thấy giám sát")); } ok() }
async fn mon(State(app): A, c: Client, Path(id): Path<i64>) -> Res {
    c.need("services")?;
    let mut v = row!(&app.db, "SELECT id,name,kind,target,keyword,interval_min,enabled,status,latency_ms,note,changed_at,last_check_at FROM monitors WHERE id=$1 AND client_id=$2", id, c.id);
    v["day"] = rows!(&app.db, "SELECT date_bin('15 minutes',at,'2000-01-01') t,round(avg(latency_ms) FILTER (WHERE ok)) ms,count(*) FILTER (WHERE NOT ok) bad FROM monitor_checks WHERE monitor_id=$1 AND at>now()-interval '24 hours' GROUP BY 1 ORDER BY 1", id);
    v["days"] = rows!(&app.db, "SELECT to_char(at AT TIME ZONE 'Asia/Ho_Chi_Minh','YYYY-MM-DD') \"day\",round(100.0*count(*) FILTER (WHERE ok)/count(*),2) uptime FROM monitor_checks WHERE monitor_id=$1 AND at>now()-interval '30 days' GROUP BY 1 ORDER BY 1", id);
    Ok(Json(v))
}
/// Kiểm tra các mục tới hạn. Báo hỏng sau hai lần liền để tránh báo nhầm khi mạng chập chờn.
pub async fn sweep(app: &App) -> Res<()> {
    use futures_util::StreamExt;
    if feature(app, "monitors").await.is_err() { return Ok(()); }
    let l = sqlx::query("UPDATE monitors SET next_check_at=now()+make_interval(mins=>interval_min) WHERE id IN (SELECT m.id FROM monitors m JOIN clients c ON c.id=m.client_id WHERE m.enabled AND m.next_check_at<=now() AND c.status='active' ORDER BY m.next_check_at LIMIT 500 FOR UPDATE OF m SKIP LOCKED) RETURNING id,kind,target,keyword").fetch_all(&app.db).await?;
    futures_util::stream::iter(l).for_each_concurrent(25, |r| async move {
        let (kind, target, word): (String, String, String) = (r.get("kind"), r.get("target"), r.get("keyword"));
        let t0 = std::time::Instant::now();
        let x = if kind == "tcp" { net::tcp(&target).await.map(|_| "kết nối được".to_string()) } else {
            match net::page(&target).await { Ok((st, _)) if st >= 400 => Err(bad(format!("HTTP {st}"))), Ok((_, b)) if !word.is_empty() && !b.contains(&word) => Err(bad("không thấy từ khoá trên trang")), Ok((st, _)) => Ok(format!("HTTP {st}")), Err(e) => Err(e) }
        };
        let (ok, note) = match x { Ok(n) => (true, n), Err(e) => (false, e.message) };
        if let Err(e) = record(app, r.get("id"), ok, t0.elapsed().as_millis() as i32, &note).await { tracing::error!("giám sát: {e}"); }
    }).await;
    Ok(())
}
pub async fn record(app: &App, id: i64, ok: bool, ms: i32, note: &str) -> Res<()> {
    let mut tx = app.db.begin().await?;
    let Some(m) = sqlx::query("SELECT client_id,name,target,status,fails FROM monitors WHERE id=$1 FOR UPDATE").bind(id).fetch_optional(&mut *tx).await? else { return Ok(()) };
    exec!(&mut *tx, "INSERT INTO monitor_checks(monitor_id,at,ok,latency_ms) VALUES($1,clock_timestamp(),$2,$3)", id, ok, ok.then_some(ms));
    let old: String = m.get("status");
    let fails = if ok { 0 } else { m.get::<i32, _>("fails") + 1 };
    let new = if ok { "up" } else if fails >= 2 { "down" } else { old.as_str() };
    exec!(&mut *tx, "UPDATE monitors SET status=$2,fails=$3,latency_ms=$4,note=$5,last_check_at=now(),changed_at=CASE WHEN status<>$2 THEN now() ELSE changed_at END WHERE id=$1", id, new, fails, ok.then_some(ms), note);
    if !ok && fails == 1 { exec!(&mut *tx, "UPDATE monitors SET next_check_at=least(next_check_at,now()+interval '1 minute') WHERE id=$1", id); }
    if new != old && !(new == "up" && old == "pending") {
        events::emit(&mut tx, if ok { "monitor.up" } else { "monitor.down" }, Some(m.get("client_id")), json!({"monitor_id": id, "monitor": m.get::<String, _>("name"), "target": m.get::<String, _>("target"), "detail": note})).await?;
    }
    tx.commit().await?;
    Ok(())
}
// ---- Telegram của khách ----
async fn bot(app: &App) -> Res<(String, Value)> {
    let s = app.setting("telegram").await?;
    let t = app.vault.open_opt(s["token_enc"].as_str())?;
    if t.is_empty() { return Err(bad("nhà cung cấp chưa bật Telegram")); }
    Ok((t, s))
}
async fn tg_call(app: &App, method: &str, b: Value) -> Res<Value> {
    let (t, s) = bot(app).await?;
    let r: Value = app.http.post(format!("{}/bot{t}/{method}", events::tg_base(&s))).timeout(std::time::Duration::from_secs(20)).json(&b).send().await.map_err(|e| anyhow::Error::from(e.without_url()))?.json().await.map_err(|e| anyhow::Error::from(e.without_url()))?;
    if r["ok"] != json!(true) { return Err(bad(format!("Telegram: {}", r["description"].as_str().unwrap_or("lỗi")))); }
    Ok(r["result"].clone())
}
async fn tg(State(app): A, c: Client) -> Res {
    c.need("account")?;
    Ok(Json(json!({"available": bot(&app).await.is_ok(), "linked": sqlx::query_scalar::<_, bool>("SELECT telegram_chat_id IS NOT NULL FROM clients WHERE id=$1").bind(c.id).fetch_one(&app.db).await?})))
}
async fn tg_link(State(app): A, c: Client) -> Res {
    c.owner_only()?;
    auth::throttle(&app, &format!("tg:{}", c.id), 10, 60).await?;
    let u = tg_call(&app, "getMe", json!({})).await?["username"].as_str().unwrap_or("").to_string();
    let code = crypto::token("");
    exec!(&app.db, "INSERT INTO one_time_tokens(token_hash,purpose,subject_id,expires_at) VALUES($1,'telegram',$2,now()+interval '15 minutes')", crypto::sha(&code), c.id);
    Ok(Json(json!({"url": format!("https://t.me/{u}?start={code}"), "minutes": 15})))
}
async fn tg_off(State(app): A, c: Client) -> Res { c.need("account")?; exec!(&app.db, "UPDATE clients SET telegram_chat_id=NULL WHERE id=$1", c.id); ok() }
/// Đọc tin `/start <mã>` gửi cho bot. Chỉ hỏi Telegram khi có khách đang chờ nối.
pub async fn tg_poll(app: &App) -> Res<()> {
    if bot(app).await.is_err() || !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM one_time_tokens WHERE purpose='telegram' AND expires_at>now())").fetch_one(&app.db).await? { return Ok(()); }
    let off = app.setting("telegram_state").await?["offset"].as_i64().unwrap_or(0);
    let l = tg_call(app, "getUpdates", json!({"offset": off, "timeout": 0, "allowed_updates": ["message"]})).await?;
    let mut next = off;
    for u in l.as_array().into_iter().flatten() {
        next = next.max(u["update_id"].as_i64().unwrap_or(0) + 1);
        let m = &u["message"];
        let (Some(code), Some(chat)) = (m["text"].as_str().and_then(|t| t.strip_prefix("/start ")), m["chat"]["id"].as_i64()) else { continue };
        if m["chat"]["type"] != "private" { continue; }
        let cid: Option<i64> = sqlx::query_scalar("DELETE FROM one_time_tokens WHERE token_hash=$1 AND purpose='telegram' AND expires_at>now() RETURNING subject_id").bind(crypto::sha(code.trim())).fetch_optional(&app.db).await?;
        let text = if let Some(id) = cid { exec!(&app.db, "UPDATE clients SET telegram_chat_id=$2 WHERE id=$1", id, chat.to_string()); app.audit("client", Some(id), "telegram.link", &chat.to_string(), "", json!({})).await; "Đã nối tài khoản. Bạn sẽ nhận thông báo hoá đơn, dịch vụ và giám sát tại đây." } else { "Mã đã hết hạn. Hãy lấy liên kết mới trong trang Tài khoản." };
        let _ = tg_call(app, "sendMessage", json!({"chat_id": chat, "text": text})).await;
    }
    if next != off { app.set_setting("telegram_state", &json!({"offset": next})).await?; }
    Ok(())
}
// ---- Trang pháp lý ----
pub async fn page(State(app): A, h: axum::http::HeaderMap, Path(slug): Path<String>) -> Res {
    if !["terms", "privacy", "refund", "sla"].contains(&slug.as_str()) || super::public::reseller(&app, &h).await?.is_some() { return Err(not_found("không có trang này")); }
    let v = app.setting("pages").await?;
    match v[&slug].as_str().filter(|x| !x.trim().is_empty()) { Some(b) => Ok(Json(json!({"slug": slug, "body": b}))), None => Err(not_found("chưa có nội dung")) }
}
// ---- Danh sách việc cài đặt ----
pub async fn setup(State(app): A, u: Staff) -> Res {
    u.need("settings.read")?;
    let r = row!(&app.db, "SELECT (SELECT coalesce(value->>'name','')<>'' AND coalesce(value->>'email','')<>'' FROM settings WHERE key='company') company,(SELECT coalesce(value->>'host','')<>'' FROM settings WHERE key='smtp') smtp,EXISTS(SELECT 1 FROM gateways WHERE enabled) gateway,EXISTS(SELECT 1 FROM servers WHERE enabled AND status='online') server,EXISTS(SELECT 1 FROM products WHERE NOT archived AND NOT hidden AND pricing<>'{}') product,EXISTS(SELECT 1 FROM products WHERE server_group_id IS NOT NULL) grouped,EXISTS(SELECT 1 FROM taxes WHERE enabled) tax,EXISTS(SELECT 1 FROM settings WHERE key='pages' AND coalesce(value->>'terms','')<>'') OR EXISTS(SELECT 1 FROM settings WHERE key='company' AND coalesce(value->>'terms_url','')<>'') terms,(SELECT totp_enabled FROM (SELECT totp_secret_enc IS NOT NULL AND totp_enabled totp_enabled FROM staff WHERE id=$1) x) totp,EXISTS(SELECT 1 FROM settings WHERE key='scheduler' AND (value->>'last_tick')::timestamptz>now()-interval '5 minutes') scheduler", u.id);
    let l = [("company", "Điền tên và email công ty", "/settings/company"), ("scheduler", "Bộ lập lịch đang chạy", "/scheduler"), ("smtp", "Cấu hình gửi email", "/settings/smtp"), ("gateway", "Bật ít nhất một cổng thanh toán", "/r/gateways"), ("server", "Nối một máy chủ và kiểm tra thành công", "/r/servers"), ("grouped", "Gán nhóm máy chủ cho sản phẩm", "/r/products"), ("product", "Có sản phẩm đang bán", "/r/products"), ("tax", "Khai báo thuế", "/r/taxes"), ("terms", "Viết điều khoản sử dụng", "/settings/pages"), ("totp", "Bật xác thực hai lớp cho bạn", "/account/security")];
    Ok(Json(json!(l.iter().map(|(k, t, to)| json!({"key": k, "title": t, "link": to, "done": r[k] == json!(true)})).collect::<Vec<_>>())))
}
