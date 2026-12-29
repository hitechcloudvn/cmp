use super::{ledger::{self, e}, price::{self, num, Cur}};
use crate::{error::*, events, jobs, state::App};
use chrono::{DateTime, Datelike, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};

#[derive(Clone)]
pub struct Item { pub kind: String, pub service_id: Option<i64>, pub domain_id: Option<i64>, pub description: String, pub qty: Decimal, pub amount: Decimal, pub taxable: bool, pub period: Option<(DateTime<Utc>, DateTime<Utc>)>, pub meta: Value }
impl Item {
    pub fn new(kind: &str, desc: impl Into<String>, amount: Decimal) -> Self { Item { kind: kind.into(), service_id: None, domain_id: None, description: desc.into(), qty: Decimal::ONE, amount, taxable: true, period: None, meta: json!({}) } }
}
pub async fn number(app: &App, c: &mut PgConnection, kind: &str) -> Res<String> {
    let (seq, p) = if kind == "credit_note" { ("credit_note_seq", "CN-".to_string()) } else { ("invoice_number_seq", app.setting("billing").await?["invoice_prefix"].as_str().unwrap_or("INV-").to_string()) };
    let n: i64 = sqlx::query_scalar(&format!("SELECT nextval('{seq}')")).fetch_one(c).await?;
    Ok(format!("{p}{}-{n:06}", Utc::now().year()))
}
pub async fn create(app: &App, c: &mut PgConnection, client: i64, cur: &Cur, kind: &str, due: DateTime<Utc>, items: &[Item], notes: Option<&str>) -> Res<i64> {
    let (tn, tr) = if kind == "topup" { (String::new(), Decimal::ZERO) } else { price::tax_for(c, Some(client), "VN").await? };
    let incl = app.setting("billing").await?["tax_inclusive"] == json!(true);
    let (sub, tax, total) = price::totals(&items.iter().map(|i| (i.amount, i.taxable)).collect::<Vec<_>>(), tr, incl, cur);
    if total.is_sign_negative() { return Err(bad("tổng hoá đơn không được âm")); }
    let num = number(app, c, kind).await?;
    let id: i64 = sqlx::query_scalar("INSERT INTO invoices(number,client_id,kind,currency,subtotal,tax_name,tax_rate,tax,total,due_at,notes) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) RETURNING id")
        .bind(&num).bind(client).bind(kind).bind(&cur.code).bind(sub).bind(tn).bind(tr).bind(tax).bind(total).bind(due).bind(notes).fetch_one(&mut *c).await?;
    for i in items { add_item(c, id, i).await?; }
    events::emit(c, "invoice.created", Some(client), json!({"invoice_id": id, "number": num, "total": total, "currency": cur.code, "kind": kind, "due_at": due})).await?;
    Ok(id)
}
async fn add_item(c: &mut PgConnection, inv: i64, i: &Item) -> Res<()> {
    let unit = if i.qty.is_zero() { i.amount } else { (i.amount / i.qty).round_dp(6) };
    sqlx::query("INSERT INTO invoice_items(invoice_id,kind,service_id,domain_id,description,qty,unit_price,amount,taxable,period_start,period_end,meta) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)")
        .bind(inv).bind(&i.kind).bind(i.service_id).bind(i.domain_id).bind(&i.description).bind(i.qty).bind(unit).bind(i.amount).bind(i.taxable).bind(i.period.map(|p| p.0)).bind(i.period.map(|p| p.1)).bind(&i.meta).execute(c).await?;
    Ok(())
}
pub async fn add_and_recalc(app: &App, c: &mut PgConnection, inv: i64, items: &[Item]) -> Res<()> {
    for i in items { add_item(c, inv, i).await?; }
    let r = sqlx::query("SELECT currency,tax_rate,paid FROM invoices WHERE id=$1 AND status IN ('draft','unpaid') FOR UPDATE").bind(inv).fetch_optional(&mut *c).await?.ok_or_else(|| bad("chỉ sửa được hoá đơn chưa trả"))?;
    let cur = price::currency(c, r.get(0)).await?;
    let rows: Vec<(Decimal, bool)> = sqlx::query_as("SELECT amount,taxable FROM invoice_items WHERE invoice_id=$1").bind(inv).fetch_all(&mut *c).await?;
    let (s, t, tot) = price::totals(&rows, r.get(1), app.setting("billing").await?["tax_inclusive"] == json!(true), &cur);
    if tot < r.get::<Decimal, _>(2) { return Err(bad("tổng mới thấp hơn số đã trả")); }
    sqlx::query("UPDATE invoices SET subtotal=$2,tax=$3,total=$4 WHERE id=$1").bind(inv).bind(s).bind(t).bind(tot).execute(c).await?;
    Ok(())
}
/// Dùng tiền trong ví trả hoá đơn. `partial` cho phép trả một phần. Trả về `true` khi hoá đơn đã trả đủ.
pub async fn pay_from_wallet(app: &App, c: &mut PgConnection, inv: i64, partial: bool) -> Res<bool> {
    let cid: i64 = sqlx::query_scalar("SELECT client_id FROM invoices WHERE id=$1").bind(inv).fetch_one(&mut *c).await?;
    // Thứ tự khoá cố định khách -> hoá đơn để không khoá chéo nhau.
    ledger::lock(c, cid).await?;
    let r = sqlx::query("SELECT status,currency,total,paid,kind,number,tax FROM invoices WHERE id=$1 FOR UPDATE").bind(inv).fetch_one(&mut *c).await?;
    match r.get::<String, _>("status").as_str() { "paid" => return Ok(true), "unpaid" => {} _ => return Err(bad("hoá đơn không ở trạng thái chờ thanh toán")) }
    if r.get::<String, _>("kind") == "topup" { return Err(bad("không dùng ví để trả hoá đơn nạp ví")); }
    let (cur, total, paid): (String, Decimal, Decimal) = (r.get("currency"), r.get("total"), r.get("paid"));
    let due = total - paid;
    let bal = ledger::balance(c, cid, &cur).await?;
    let use_ = if bal >= due { due } else if partial { bal.max(Decimal::ZERO) } else { return Ok(false) };
    if !use_.is_zero() {
        let n: String = r.get("number");
        let tax: Decimal = if total.is_zero() { Decimal::ZERO } else { (r.get::<Decimal, _>("tax") * use_ / total).round_dp(6) };
        ledger::post(c, &format!("inv:{inv}:{paid}"), &cur, &format!("Thanh toán hoá đơn {n}"), Some(("invoice", inv)), &[e("wallet", Some(cid), -use_), e("revenue", Some(cid), use_ - tax), e("tax", Some(cid), tax)]).await?;
        sqlx::query("UPDATE invoices SET paid=paid+$2 WHERE id=$1").bind(inv).bind(use_).execute(&mut *c).await?;
    }
    if use_ < due { return Ok(false); }
    settle(app, c, inv).await?;
    Ok(true)
}
/// Ghi nhận tiền thật từ cổng: cộng ví rồi trả hoá đơn. Gọi lại với cùng mã giao dịch thì không làm gì.
pub async fn receive(app: &App, c: &mut PgConnection, inv: i64, gateway: &str, reference: &str, amount: Decimal, currency: &str, fee: Decimal, raw: Value) -> Res<bool> {
    if amount <= Decimal::ZERO || reference.trim().is_empty() { return Err(bad("khoản thanh toán không hợp lệ")); }
    let cid: i64 = sqlx::query_scalar("SELECT client_id FROM invoices WHERE id=$1").bind(inv).fetch_one(&mut *c).await?;
    ledger::lock(c, cid).await?;
    let r = sqlx::query("SELECT status,currency,total,paid,kind,number FROM invoices WHERE id=$1 FOR UPDATE").bind(inv).fetch_one(&mut *c).await?;
    if r.get::<String, _>("currency") != currency { return Err(bad(format!("sai tiền tệ: nhận {currency}"))); }
    let new = sqlx::query("INSERT INTO transactions(client_id,invoice_id,gateway,reference,amount,fee,currency,raw) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING").bind(cid).bind(inv).bind(gateway).bind(reference).bind(amount).bind(fee).bind(currency).bind(raw).execute(&mut *c).await?.rows_affected();
    if new == 0 { return Ok(false); }
    let cash = format!("cash:{gateway}");
    ledger::post(c, &format!("pay:{gateway}:{reference}"), currency, &format!("Nhận tiền qua {gateway} ({reference})"), Some(("invoice", inv)), &[e("wallet", Some(cid), amount), e(&cash, Some(cid), -amount)]).await?;
    events::emit(c, "payment.received", Some(cid), json!({"invoice_id": inv, "number": r.get::<String, _>("number"), "gateway": gateway, "reference": reference, "amount": amount, "currency": currency})).await?;
    // Hoá đơn đã trả hoặc đã huỷ: tiền vẫn nằm trong ví của khách, không mất.
    if r.get::<String, _>("status") == "unpaid" {
        if r.get::<String, _>("kind") == "topup" {
            let paid = r.get::<Decimal, _>("paid") + amount;
            sqlx::query("UPDATE invoices SET paid=$2 WHERE id=$1").bind(inv).bind(paid).execute(&mut *c).await?;
            if paid >= r.get("total") { settle(app, c, inv).await?; }
        } else {
            pay_from_wallet(app, c, inv, true).await?;
        }
    }
    Ok(true)
}
/// Hoá đơn đã đủ tiền: chuyển trạng thái và giao hàng, trong cùng giao dịch cơ sở dữ liệu.
async fn settle(app: &App, c: &mut PgConnection, inv: i64) -> Res<()> {
    let r = sqlx::query("UPDATE invoices SET status='paid',paid_at=now() WHERE id=$1 AND status='unpaid' RETURNING client_id,number,total,subtotal,currency,kind").bind(inv).fetch_one(&mut *c).await?;
    let (cid, cur, sub): (i64, String, Decimal) = (r.get("client_id"), r.get("currency"), r.get("subtotal"));
    let kind: String = r.get("kind");
    events::emit(c, "invoice.paid", Some(cid), json!({"invoice_id": inv, "number": r.get::<String, _>("number"), "total": r.get::<Decimal, _>("total"), "currency": cur, "kind": kind})).await?;
    if kind == "topup" { return Ok(()); }
    for i in sqlx::query("SELECT kind,service_id,domain_id,period_end,meta FROM invoice_items WHERE invoice_id=$1 ORDER BY id").bind(inv).fetch_all(&mut *c).await? {
        let (k, sid, did, m): (String, Option<i64>, Option<i64>, Value) = (i.get("kind"), i.get("service_id"), i.get("domain_id"), i.get("meta"));
        match (k.as_str(), sid, did) {
            ("service", Some(s), _) => activate(app, c, s, "payment").await?,
            ("renewal", Some(s), _) => {
                sqlx::query("UPDATE services SET next_due_at=greatest(next_due_at,$2) WHERE id=$1").bind(s).bind(i.get::<Option<DateTime<Utc>>, _>("period_end")).execute(&mut *c).await?;
                if sqlx::query_scalar::<_, Option<String>>("SELECT suspend_reason FROM services WHERE id=$1 AND status='suspended'").bind(s).fetch_optional(&mut *c).await?.flatten().as_deref() == Some("overdue") { jobs::enqueue(c, "unsuspend", Some(s), None, json!({}), "billing").await?; }
                jobs::enqueue(c, "renew", Some(s), None, json!({}), "billing").await?;
            }
            ("upgrade", Some(s), _) => {
                sqlx::query("UPDATE services SET product_id=$2,options=$3,recurring_amount=$4,wholesale_amount=$5 WHERE id=$1").bind(s).bind(m["product_id"].as_i64()).bind(&m["options"]).bind(num(&m["recurring"])).bind(num(&m["wholesale"])).execute(&mut *c).await?;
                jobs::enqueue(c, "change_package", Some(s), None, json!({}), "billing").await?;
            }
            ("domain", _, Some(d)) => { jobs::enqueue(c, "domain_order", None, Some(d), json!({}), "billing").await?; }
            ("domain_renew", _, Some(d)) => { jobs::enqueue(c, "domain_renew", None, Some(d), json!({"years": m["years"], "invoice_id": inv}), "billing").await?; }
            _ => {}
        }
    }
    sqlx::query("UPDATE orders SET status='active' WHERE invoice_id=$1 AND status='pending'").bind(inv).execute(&mut *c).await?;
    // Lãi của đại lý = giá bán - giá sỉ, cộng thẳng vào ví sỉ.
    if let Some(rs) = sqlx::query("SELECT r.client_id,(SELECT coalesce(sum(coalesce((meta->>'wholesale')::numeric,amount)),0) FROM invoice_items WHERE invoice_id=$2) AS cost FROM clients c JOIN resellers r ON r.id=c.reseller_id WHERE c.id=$1").bind(cid).bind(inv).fetch_optional(&mut *c).await? {
        let margin = (sub - rs.get::<Decimal, _>("cost")).round_dp(6);
        if !margin.is_zero() { ledger::post(c, &format!("margin:{inv}"), &cur, &format!("Chênh lệch bán lẻ hoá đơn #{inv}"), Some(("invoice", inv)), &[e("wallet", Some(rs.get("client_id")), margin), e("revenue", None, -margin)]).await?; }
    }
    // Hoa hồng giữ 30 ngày rồi mới cộng ví (xem cycle::commissions).
    sqlx::query("INSERT INTO affiliate_commissions(affiliate_id,invoice_id,amount,currency) SELECT a.id,$2,round($3*a.percent/100,6),$4 FROM clients c JOIN affiliates a ON a.id=c.referred_by AND a.enabled AND a.client_id<>c.id WHERE c.id=$1 AND $3>0 ON CONFLICT DO NOTHING").bind(cid).bind(inv).bind(sub).bind(cur).execute(&mut *c).await?;
    Ok(())
}
/// Kích hoạt dịch vụ mới khi điều kiện `auto_setup` của sản phẩm đã đạt.
pub async fn activate(app: &App, c: &mut PgConnection, sid: i64, trigger: &str) -> Res<()> {
    let r = sqlx::query("SELECT p.auto_setup,s.status,o.status AS ost FROM services s JOIN products p ON p.id=s.product_id LEFT JOIN orders o ON o.id=s.order_id WHERE s.id=$1").bind(sid).fetch_one(&mut *c).await?;
    if r.get::<String, _>("status") != "pending" || r.get::<Option<String>, _>("ost").as_deref() == Some("fraud") { return Ok(()); }
    let mode: String = r.get("auto_setup");
    if app.setting("automation").await?["provision"] == json!(false) || (mode == "manual" && trigger != "staff") || (mode == "payment" && trigger == "order") {
        if mode == "manual" || trigger == "payment" { events::emit(c, "service.manual_setup", None, json!({"service_id": sid})).await?; }
        return Ok(());
    }
    jobs::enqueue(c, "create", Some(sid), None, json!({}), trigger).await?;
    Ok(())
}
/// Hoàn tiền: luôn trả về ví; muốn trả qua cổng thì sau đó rút từ ví ra.
pub async fn refund(app: &App, c: &mut PgConnection, inv: i64, amount: Decimal, reason: &str) -> Res<i64> {
    let r = sqlx::query("SELECT client_id,number,currency,total,tax,paid,refunded,kind,status FROM invoices WHERE id=$1 FOR UPDATE").bind(inv).fetch_one(&mut *c).await?;
    let (cid, cur, total, refunded): (i64, String, Decimal, Decimal) = (r.get("client_id"), r.get("currency"), r.get("total"), r.get("refunded"));
    if r.get::<String, _>("kind") != "invoice" || r.get::<String, _>("status") != "paid" { return Err(bad("chỉ hoàn được hoá đơn đã trả")); }
    if amount <= Decimal::ZERO || amount + refunded > total { return Err(bad("số tiền hoàn vượt quá số đã trả")); }
    let n: String = r.get("number");
    let tax = (r.get::<Decimal, _>("tax") * amount / total).round_dp(6);
    ledger::post(c, &format!("refund:{inv}:{refunded}"), &cur, &format!("Hoàn tiền hoá đơn {n}: {reason}"), Some(("invoice", inv)), &[e("wallet", Some(cid), amount), e("revenue", Some(cid), tax - amount), e("tax", Some(cid), -tax)]).await?;
    sqlx::query("UPDATE invoices SET refunded=refunded+$2,status=CASE WHEN refunded+$2>=total THEN 'refunded' ELSE status END WHERE id=$1").bind(inv).bind(amount).execute(&mut *c).await?;
    sqlx::query("UPDATE affiliate_commissions SET status='void' WHERE invoice_id=$1 AND status='pending'").bind(inv).execute(&mut *c).await?;
    let cn = number(app, c, "credit_note").await?;
    let id: i64 = sqlx::query_scalar("INSERT INTO invoices(number,client_id,kind,status,currency,subtotal,tax,total,paid,due_at,paid_at,notes) VALUES($1,$2,'credit_note','paid',$3,$4,$5,$6,$6,now(),now(),$7) RETURNING id").bind(cn).bind(cid).bind(&cur).bind(amount - tax).bind(tax).bind(amount).bind(format!("Giảm trừ hoá đơn {n}. {reason}")).fetch_one(&mut *c).await?;
    add_item(c, id, &Item::new("custom", format!("Hoàn tiền hoá đơn {n}"), amount - tax)).await?;
    events::emit(c, "invoice.refunded", Some(cid), json!({"invoice_id": inv, "number": n, "amount": amount, "currency": cur})).await?;
    Ok(id)
}
