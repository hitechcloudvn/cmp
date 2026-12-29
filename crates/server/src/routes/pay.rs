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
    let ch = Charge { code: code.clone(), amount: due + fee, currency: cur.code.clone(), description: format!("Thanh toan {}", i.get::<String, _>("number")), return_url: format!("{back}/invoices/{inv}?paid={code}"), cancel_url: format!("{back}/invoices/{inv}"), notify_url: format!("{}/api/webhooks/pay/{g}", app.cfg.api_url.trim_end_matches('/')), email: i.get("email"), ip: c.ip.clone() };
    // Ghi trước khi gọi cổng: tiền về thì chắc chắn tìm được khoản này.
    exec!(&mut *db, "INSERT INTO payments(code,client_id,invoice_id,gateway,amount,currency,data) VALUES($1,$2,$3,$4,$5,$6,$7)", &code, c.id, inv, &g, ch.amount, &cur.code, json!({"fee": fee}));
    drop(db);
    let st = m.start(&cfg, &ch).await?;
    exec!(&app.db, "UPDATE payments SET external_id=$2 WHERE code=$1", &code, &st.external_id);
    Ok(Json(json!({"code": code, "amount": ch.amount, "fee": fee, "currency": cur.code, "redirect": st.redirect, "instructions": st.instructions})))
}
/// Trình duyệt hỏi khoản này đã trả chưa; nếu chưa thì hỏi thẳng cổng.
pub async fn check(State(app): State<App>, c: Client, Path(code): Path<String>) -> Res {
    c.need("billing")?;
    let p = sqlx::query("SELECT p.*,i.status ist FROM payments p JOIN invoices i ON i.id=p.invoice_id WHERE p.code=$1 AND p.client_id=$2").bind(&code).bind(c.id).fetch_one(&app.db).await?;
    if p.get::<String, _>("status") == "pending" && p.get::<String, _>("ist") == "unpaid" {
        crate::auth::throttle(&app, &format!("paycheck:{code}"), 60, 10).await?;
        let (m, cfg, _) = gw(&app, p.get("gateway")).await?;
        let ch = Charge { code: code.clone(), amount: p.get("amount"), currency: p.get("currency"), description: String::new(), return_url: String::new(), cancel_url: String::new(), notify_url: String::new(), email: String::new(), ip: String::new() };
        match m.query(&cfg, p.get::<Option<&str>, _>("external_id").unwrap_or(""), &ch).await {
            Ok(Some(paid)) => { apply(&app, p.get("gateway"), &paid).await?; }
            Err(e) => tracing::debug!("query {code}: {e}"),
            _ => {}
        }
    }
    Ok(Json(row!(&app.db, "SELECT p.status,i.status AS invoice_status,i.id AS invoice_id FROM payments p JOIN invoices i ON i.id=p.invoice_id WHERE p.code=$1 AND p.client_id=$2", &code, c.id)))
}
pub async fn apply(app: &App, gateway: &str, p: &Paid) -> Res<bool> {
    let mut tx = app.db.begin().await?;
    let r = sqlx::query("SELECT invoice_id,amount,currency,data FROM payments WHERE code=$1 AND gateway=$2").bind(&p.code).bind(gateway).fetch_optional(&mut *tx).await?;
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
    if p.amount >= r.get("amount") { exec!(&mut *tx, "UPDATE payments SET status='paid',paid_at=coalesce(paid_at,now()) WHERE code=$1", &p.code); }
    tx.commit().await?;
    Ok(new)
}
async fn hook(State(app): State<App>, Path(code): Path<String>, h: HeaderMap, RawQuery(q): RawQuery, body: axum::body::Bytes) -> Res {
    let (m, cfg, _) = gw(&app, &code).await?;
    let hk = Hook { headers: h.iter().map(|(k, v)| (k.as_str().to_lowercase(), v.to_str().unwrap_or("").to_string())).collect(), query: url::form_urlencoded::parse(q.unwrap_or_default().as_bytes()).into_owned().collect(), body: String::from_utf8_lossy(&body).into_owned() };
    match m.webhook(&cfg, &hk).await {
        Ok(r) => {
            for p in &r.paid { apply(&app, &code, p).await?; exec!(&app.db, "INSERT INTO gateway_log(gateway,ok,detail,raw) VALUES($1,true,$2,$3)", &code, format!("{} {} {}", p.code, p.amount, p.currency), json!({"reference": p.reference})); }
            Ok(Json(if r.reply.is_null() { json!({"success": true}) } else { r.reply }))
        }
        Err(e) => {
            exec!(&app.db, "INSERT INTO gateway_log(gateway,ok,detail,raw) VALUES($1,false,$2,$3)", &code, e.to_string(), json!({"body": hk.body.chars().take(2000).collect::<String>()}));
            Err(bad("webhook không hợp lệ"))
        }
    }
}
