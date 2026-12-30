//! Sự kiện nghiệp vụ: gửi thư, thông báo trong cổng, tin nhắn cho nhân viên và webhook của bên thứ ba.
use crate::{error::*, state::App};
use chrono::Utc;
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};

/// (mã, tiêu đề, nội dung). Quản trị viên ghi đè bằng bảng `email_templates`.
pub const TEMPLATES: &[(&str, &str, &str)] = &[
    ("client.verify", "Xác minh email tại {{company}}", "Chào {{name}},\n\nBấm vào liên kết sau để xác minh email (hiệu lực 48 giờ):\n{{link}}"),
    ("client.reset", "Đặt lại mật khẩu {{company}}", "Chào {{name}},\n\nLiên kết đặt lại mật khẩu, hiệu lực 60 phút:\n{{link}}\n\nNếu bạn không yêu cầu, hãy bỏ qua thư này."),
    ("order.created", "Đã nhận đơn hàng {{number}}", "Chào {{name}},\n\n{{company}} đã nhận đơn {{number}}, tổng {{total}} {{currency}}.\nXem tại {{portal}}/orders"),
    ("order.review", "Đơn {{number}} đang được xem xét", "Chào {{name}},\n\nĐơn {{number}} cần nhân viên kiểm tra trước khi kích hoạt. Chúng tôi sẽ phản hồi sớm."),
    ("invoice.created", "Hoá đơn {{number}}", "Chào {{name}},\n\nHoá đơn {{number}} trị giá {{total}} {{currency}}, hạn thanh toán {{due_at}}.\nThanh toán tại {{portal}}/invoices/{{invoice_id}}"),
    ("invoice.reminder", "Nhắc thanh toán hoá đơn {{number}}", "Chào {{name}},\n\nHoá đơn {{number}} còn {{due}} {{currency}}, hạn {{due_at}}.\nThanh toán tại {{portal}}/invoices/{{invoice_id}} để dịch vụ không bị gián đoạn."),
    ("invoice.paid", "Đã thanh toán hoá đơn {{number}}", "Chào {{name}},\n\nCảm ơn bạn. Hoá đơn {{number}} ({{total}} {{currency}}) đã được thanh toán."),
    ("invoice.refunded", "Đã hoàn tiền hoá đơn {{number}}", "Chào {{name}},\n\n{{amount}} {{currency}} đã được hoàn vào ví của bạn."),
    ("service.active", "Dịch vụ {{service}} đã sẵn sàng", "Chào {{name}},\n\nDịch vụ {{service}} ({{domain}}) đã hoạt động. Xem thông tin truy cập tại {{portal}}/services/{{service_id}}"),
    ("service.suspended", "Dịch vụ {{service}} bị tạm ngưng", "Chào {{name}},\n\nDịch vụ {{service}} ({{domain}}) đã tạm ngưng. Lý do: {{reason}}.\nXem tại {{portal}}/services/{{service_id}}"),
    ("service.unsuspended", "Dịch vụ {{service}} đã mở lại", "Chào {{name}},\n\nDịch vụ {{service}} ({{domain}}) đã hoạt động trở lại."),
    ("service.terminated", "Dịch vụ {{service}} đã chấm dứt", "Chào {{name}},\n\nDịch vụ {{service}} ({{domain}}) đã chấm dứt và dữ liệu đã bị xoá."),
    ("wallet.low", "Ví sắp hết tiền", "Chào {{name}},\n\nVí còn {{balance}} {{currency}}, đủ cho khoảng {{hours}} giờ dịch vụ. Nạp thêm tại {{portal}}/wallet"),
    ("domain.active", "Tên miền {{domain}} đã hoạt động", "Chào {{name}},\n\nTên miền {{domain}} đã đăng ký xong, hết hạn {{expires_at}}."),
    ("domain.renewed", "Đã gia hạn {{domain}}", "Chào {{name}},\n\nTên miền {{domain}} đã gia hạn đến {{expires_at}}."),
    ("domain.expiring", "Tên miền {{domain}} sắp hết hạn", "Chào {{name}},\n\nTên miền {{domain}} hết hạn ngày {{expires_at}}. Gia hạn tại {{portal}}/domains"),
    ("ticket.reply", "[#{{number}}] {{subject}}", "{{body}}\n\nTrả lời tại {{portal}}/tickets/{{ticket_id}}"),
    ("quote.sent", "Báo giá {{number}}: {{subject}}", "Chào {{name}},\n\nBáo giá {{number}} đã sẵn sàng. Xem và chấp nhận tại {{portal}}/quotes"),
    ("monitor.down", "{{monitor}} không truy cập được", "Chào {{name}},\n\nGiám sát {{monitor}} ({{target}}) báo lỗi: {{detail}}.\nXem tại {{portal}}/monitors"),
    ("monitor.up", "{{monitor}} đã hoạt động lại", "Chào {{name}},\n\nGiám sát {{monitor}} ({{target}}) đã truy cập được trở lại."),
    ("server.incident", "{{title}}", "Chào {{name}},\n\n{{body}}"),
];
/// Sự kiện nhân viên cần biết ngay.
const STAFF: &[(&str, &str)] = &[
    ("order.created", "Đơn mới {{number}} — {{total}} {{currency}}"), ("order.review", "Đơn {{number}} cần duyệt (điểm rủi ro {{fraud_score}})"), ("payment.received", "Đã nhận {{amount}} {{currency}} qua {{gateway}} cho {{number}}"),
    ("payment.unmatched", "Tiền về không khớp hoá đơn: {{amount}} {{currency}} ({{gateway}} {{reference}})"), ("service.manual_setup", "Dịch vụ #{{service_id}} chờ kích hoạt thủ công"), ("job.failed", "Tác vụ {{kind}} #{{job_id}} lỗi: {{error}}"),
    ("ticket.created", "Phiếu mới #{{number}}: {{subject}}"), ("ticket.customer_reply", "Khách trả lời phiếu #{{number}}"), ("server.down", "Máy chủ {{server}} KHÔNG phản hồi: {{error}}"), ("server.up", "Máy chủ {{server}} đã trở lại"), ("ha.restarted", "HA: đã chuyển dịch vụ #{{service_id}} sang {{server}}"), ("domain.manual", "Tên miền {{domain}} cần xử lý thủ công ({{op}})"), ("cancellation.requested", "Khách yêu cầu huỷ dịch vụ #{{service_id}}"),
];
/// Sự kiện khách được nhận qua webhook của họ (không gồm thư chứa liên kết bí mật).
pub fn client_events() -> Vec<&'static str> { TEMPLATES.iter().map(|t| t.0).filter(|c| !c.starts_with("client.")).collect() }
pub fn render(t: &str, v: &Value) -> String {
    let (mut out, mut rest) = (String::new(), t);
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        rest = &rest[i + 2..];
        let Some(j) = rest.find("}}") else { out.push_str("{{"); break };
        out.push_str(&human(rest[..j].trim(), &v[rest[..j].trim()]));
        rest = &rest[j + 2..];
    }
    out + rest
}
fn human(key: &str, v: &Value) -> String {
    let s = htc_modules::val_str(v);
    if key.ends_with("_at") { if let Ok(t) = chrono::DateTime::parse_from_rfc3339(&s) { return t.with_timezone(&chrono::FixedOffset::east_opt(7 * 3600).unwrap()).format("%d/%m/%Y").to_string(); } }
    if matches!(key, "total" | "amount" | "due" | "balance") { if let Ok(d) = s.parse::<rust_decimal::Decimal>() { return crate::billing::price::Cur { code: String::new(), rate: 1.into(), decimals: if d.fract().is_zero() { 0 } else { 2 }, prefix: String::new(), suffix: String::new() }.fmt(d); } }
    s
}
async fn context(c: &mut PgConnection, client: Option<i64>, data: &Value) -> Res<(Value, Option<(String, String)>)> {
    let set: Value = sqlx::query_scalar("SELECT coalesce((SELECT value FROM settings WHERE key='company'),'{}') || jsonb_build_object('portal',(SELECT value->>'portal_url' FROM settings WHERE key='runtime'))").fetch_one(&mut *c).await?;
    let mut v = json!({"company": set["name"], "portal": set["portal"]});
    let mut to = None;
    if let Some(id) = client {
        if let Some(r) = sqlx::query("SELECT c.email,trim(c.last_name||' '||c.first_name),c.language,r.name,r.domain FROM clients c LEFT JOIN resellers r ON r.id=c.reseller_id WHERE c.id=$1").bind(id).fetch_optional(c).await? {
            v["name"] = json!(r.get::<String, _>(1));
            // Khách của đại lý chỉ thấy thương hiệu đại lý.
            if let Some(n) = r.get::<Option<String>, _>(3) { v["company"] = json!(n); }
            if let Some(d) = r.get::<Option<String>, _>(4) { v["portal"] = json!(format!("https://{d}")); }
            to = Some((r.get(0), r.get(2)));
        }
    }
    htc_modules::merge(&mut v, data);
    Ok((v, to))
}
async fn template(c: &mut PgConnection, code: &str, lang: &str) -> Res<Option<(String, String)>> {
    if let Some(r) = sqlx::query("SELECT subject,body,enabled FROM email_templates WHERE code=$1 AND language IN ($2,'vi') ORDER BY (language=$2) DESC LIMIT 1").bind(code).bind(lang).fetch_optional(c).await? {
        return Ok(r.get::<bool, _>(2).then(|| (r.get(0), r.get(1))));
    }
    Ok(TEMPLATES.iter().find(|t| t.0 == code).map(|t| (t.1.into(), t.2.into())))
}
/// Gửi riêng một thư cho khách (liên kết xác minh, đặt lại mật khẩu). Không đi qua webhook.
pub async fn mail(c: &mut PgConnection, code: &str, client: i64, to: Option<&str>, data: Value) -> Res<()> {
    let (v, addr) = context(c, Some(client), &data).await?;
    let Some((email, lang)) = addr else { return Ok(()) };
    if let Some((s, b)) = template(c, code, &lang).await? {
        sqlx::query("INSERT INTO outbox(channel,recipient,client_id,subject,body,sensitive) VALUES('email',$1,$2,$3,$4,true)").bind(to.unwrap_or(&email)).bind(client).bind(render(&s, &v)).bind(render(&b, &v)).execute(c).await?;
    }
    Ok(())
}
pub async fn emit(c: &mut PgConnection, event: &str, client: Option<i64>, data: Value) -> Res<()> {
    let mut payload = json!({"event": event, "client_id": client, "created_at": Utc::now()});
    payload["data"] = data.clone();
    sqlx::query("INSERT INTO webhook_deliveries(webhook_id,event,payload) SELECT id,$1,$2 FROM webhooks WHERE enabled AND client_id IS NULL AND (cardinality(events)=0 OR $1=ANY(events))").bind(event).bind(&payload).execute(&mut *c).await?;
    if client.is_some() && client_events().contains(&event) {
        // Khách không thấy điểm rủi ro và lý do nội bộ.
        if let Some(o) = payload["data"].as_object_mut() { for k in ["fraud_score", "reasons"] { o.remove(k); } }
        sqlx::query("INSERT INTO webhook_deliveries(webhook_id,event,payload) SELECT id,$1,$2 FROM webhooks WHERE enabled AND client_id=$3 AND (cardinality(events)=0 OR $1=ANY(events))").bind(event).bind(&payload).bind(client).execute(&mut *c).await?;
    }
    if client.is_some() {
        let (v, to) = context(c, client, &data).await?;
        if let Some((email, lang)) = to {
            if let Some((s, b)) = template(c, event, &lang).await? {
                let subj = render(&s, &v);
                sqlx::query("INSERT INTO outbox(channel,recipient,client_id,subject,body) VALUES('email',$1,$2,$3,$4)").bind(email).bind(client).bind(&subj).bind(render(&b, &v)).execute(&mut *c).await?;
                sqlx::query("INSERT INTO outbox(channel,recipient,client_id,subject,body) SELECT 'telegram',telegram_chat_id,id,$2,$2 FROM clients WHERE id=$1 AND telegram_chat_id IS NOT NULL").bind(client).bind(&subj).execute(&mut *c).await?;
                sqlx::query("INSERT INTO notifications(client_id,title) VALUES($1,$2)").bind(client).bind(subj).execute(&mut *c).await?;
            }
        }
    }
    if let Some((_, t)) = STAFF.iter().find(|s| s.0 == event) {
        let text = render(t, &data);
        sqlx::query("INSERT INTO outbox(channel,recipient,subject,body) SELECT k,'staff',$1,$1 FROM (SELECT 'telegram' k FROM settings WHERE key='telegram' AND value->>'enabled'='true' UNION ALL SELECT 'slack' FROM settings WHERE key='slack' AND value->>'enabled'='true') x").bind(&text).execute(&mut *c).await?;
        sqlx::query("INSERT INTO notifications(title,link) VALUES($1,$2)").bind(text).bind(event).execute(c).await?;
    }
    Ok(())
}
/// Lưu địa chỉ cổng để nội dung thư dùng được trong giao dịch SQL.
pub async fn sync_runtime(app: &App) -> Res<()> {
    app.set_setting("runtime", &json!({"portal_url": app.cfg.portal_url.trim_end_matches('/')})).await?;
    Ok(())
}
/// Gửi thư và tin nhắn đang chờ. Trả số lượng đã xử lý.
pub async fn flush(app: &App) -> Res<usize> {
    let rows = sqlx::query("UPDATE outbox SET attempts=attempts+1,run_at=now()+interval '5 minutes' WHERE id IN (SELECT id FROM outbox WHERE status='queued' AND run_at<=now() ORDER BY id LIMIT 20 FOR UPDATE SKIP LOCKED) RETURNING id,channel,recipient,subject,body,attempts").fetch_all(&app.db).await?;
    let n = rows.len();
    for r in rows {
        let ch: String = r.get("channel");
        let res = match ch.as_str() { "email" => email(app, r.get("recipient"), r.get("subject"), r.get("body")).await, "telegram" => telegram(app, r.get("recipient"), r.get("body")).await, "slack" => slack(app, r.get("body")).await, _ => Err(anyhow::anyhow!("kênh lạ")) };
        let (st, err) = match res { Ok(true) => ("sent", None), Ok(false) => ("skipped", Some("chưa cấu hình kênh này".to_string())), Err(e) => (if r.get::<i32, _>("attempts") >= 5 { "failed" } else { "queued" }, Some(e.to_string())) };
        sqlx::query("UPDATE outbox SET status=$2,error=$3,sent_at=CASE WHEN $2='sent' THEN now() END,body=CASE WHEN sensitive AND $2<>'queued' THEN '(đã ẩn)' ELSE body END WHERE id=$1").bind(r.get::<i64, _>("id")).bind(st).bind(err).execute(&app.db).await?;
    }
    Ok(n)
}
async fn email(app: &App, to: String, subject: String, body: String) -> anyhow::Result<bool> {
    use lettre::{message::Mailbox, transport::smtp::authentication::Credentials, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
    let s = app.setting("smtp").await?;
    let g = |k: &str| htc_modules::val_str(&s[k]);
    if g("host").is_empty() || s["enabled"] == json!(false) { return Ok(false); }
    let from: Mailbox = format!("{} <{}>", app.setting("company").await?["name"].as_str().unwrap_or("CMP").replace(['<', '>', ',', '"'], " "), g("from")).parse()?;
    let m = Message::builder().from(from).to(to.parse()?).subject(subject).body(body)?;
    let port: u16 = g("port").parse().unwrap_or(587);
    let mut b = match g("security").as_str() { "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&g("host"))?, "none" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(g("host")), _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&g("host"))? }.port(port);
    if !g("username").is_empty() { b = b.credentials(Credentials::new(g("username"), app.vault.open_opt(s["password_enc"].as_str())?)); }
    b.timeout(Some(std::time::Duration::from_secs(20))).build().send(m).await?;
    Ok(true)
}
/// Máy chủ Bot API; đổi được khi tự chạy telegram-bot-api.
pub fn tg_base(s: &Value) -> String { s["api_url"].as_str().filter(|u| u.starts_with("http")).unwrap_or("https://api.telegram.org").trim_end_matches('/').into() }
async fn telegram(app: &App, to: String, text: String) -> anyhow::Result<bool> {
    let s = app.setting("telegram").await?;
    let t = app.vault.open_opt(s["token_enc"].as_str())?;
    if t.is_empty() { return Ok(false); }
    let r = app.http.post(format!("{}/bot{t}/sendMessage", tg_base(&s))).json(&json!({"chat_id": if to == "staff" { s["chat_id"].clone() } else { json!(to) }, "text": text})).send().await.map_err(|e| e.without_url())?;
    if !r.status().is_success() { anyhow::bail!("Telegram trả HTTP {}", r.status()); }
    Ok(true)
}
async fn slack(app: &App, text: String) -> anyhow::Result<bool> {
    let u = app.vault.open_opt(app.setting("slack").await?["url_enc"].as_str())?;
    if u.is_empty() { return Ok(false); }
    let r = app.http.post(u).json(&json!({"text": text})).send().await.map_err(|e| e.without_url())?;
    if !r.status().is_success() { anyhow::bail!("Slack trả HTTP {}", r.status()); }
    Ok(true)
}
pub async fn flush_webhooks(app: &App) -> Res<usize> {
    let rows = sqlx::query("UPDATE webhook_deliveries d SET attempts=attempts+1,run_at=now()+(interval '1 minute' * power(2,attempts)) FROM webhooks w WHERE w.id=d.webhook_id AND d.id IN (SELECT id FROM webhook_deliveries WHERE status='queued' AND run_at<=now() ORDER BY id LIMIT 20 FOR UPDATE SKIP LOCKED) RETURNING d.id,d.payload,d.attempts,w.url,w.secret_enc,w.client_id").fetch_all(&app.db).await?;
    let n = rows.len();
    for r in rows {
        let (id, body) = (r.get::<i64, _>(0), r.get::<Value, _>(1).to_string());
        let ts = Utc::now().timestamp();
        let sec = app.vault.open_opt(r.get::<Option<&str>, _>(4))?;
        let url: String = r.get(3);
        // Địa chỉ do khách nhập chỉ được trỏ ra Internet.
        let http = if r.get::<Option<i64>, _>(5).is_some() { crate::net::client(&url).await.map(|x| x.0) } else { Ok(app.http.clone()) };
        let http = match http { Ok(h) => h, Err(e) => { sqlx::query("UPDATE webhook_deliveries SET status='failed',response=$2 WHERE id=$1").bind(id).bind(e.message).execute(&app.db).await?; continue } };
        let res = http.post(url).timeout(std::time::Duration::from_secs(15)).header("content-type", "application/json").header("X-CMP-Delivery", id.to_string()).header("X-CMP-Timestamp", ts.to_string()).header("X-CMP-Signature", crate::crypto::hmac256(&sec, &format!("{ts}.{body}"))).body(body).send().await;
        let (ok, note) = match res { Ok(x) => (x.status().is_success(), format!("HTTP {}", x.status().as_u16())), Err(e) => (false, e.without_url().to_string()) };
        let st = if ok { "sent" } else if r.get::<i32, _>(2) >= 8 { "failed" } else { "queued" };
        sqlx::query("UPDATE webhook_deliveries SET status=$2,response=$3 WHERE id=$1").bind(id).bind(st).bind(note).execute(&app.db).await?;
    }
    Ok(n)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_render() {
        assert_eq!(render("A {{x}} {{total}} {{due_at}} {{thieu}}{{", &json!({"x": "b", "total": "1500000", "due_at": "2026-12-31T18:00:00Z"})), "A b 1.500.000 01/01/2027 {{");
        for (c, s, b) in TEMPLATES { assert_eq!(s.matches("{{").count(), s.matches("}}").count(), "{c}"); assert_eq!(b.matches("{{").count(), b.matches("}}").count(), "{c}"); }
    }
}
