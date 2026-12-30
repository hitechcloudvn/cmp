//! Các việc tính cước định kỳ. Mọi hàm chạy lại bao nhiêu lần cũng cho cùng kết quả.
use super::{invoice::{self, Item}, ledger::{self, e}, price::{self, num}};
use crate::{error::*, events, jobs, state::App};
use chrono::{DateTime, Duration, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};

type T = DateTime<Utc>;
fn vn(t: T) -> String { t.with_timezone(&chrono::FixedOffset::east_opt(7 * 3600).unwrap()).format("%d/%m/%Y").to_string() }

/// Cước theo mức dùng thực tế cho tới `to`. Đánh dấu bản ghi đã tính bằng mốc `usage_billed_to`.
async fn metered(c: &mut PgConnection, sid: i64, to: T, cur: &price::Cur) -> Res<Vec<Item>> {
    let r = sqlx::query("SELECT s.usage_billed_to,p.metered,s.name,s.activated_at,s.created_at FROM services s JOIN products p ON p.id=s.product_id WHERE s.id=$1").bind(sid).fetch_one(&mut *c).await?;
    let defs: Value = r.get("metered");
    let from: T = r.get::<Option<T>, _>("usage_billed_to").or(r.get("activated_at")).unwrap_or(r.get("created_at"));
    let mut out = vec![];
    for d in defs.as_array().unwrap_or(&vec![]) {
        let m = htc_modules::val_str(&d["metric"]);
        // `delta`: cộng dồn. `gauge` luỹ kế (đồng hồ đếm): cộng các bước tăng, tự xử lý khi đồng hồ về 0. `peak`: lấy mức cao nhất.
        let used: Decimal = if d["mode"] == "peak" {
            sqlx::query_scalar("SELECT coalesce(max(value),0) FROM usage_records WHERE service_id=$1 AND metric=$2 AND recorded_at>$3 AND recorded_at<=$4").bind(sid).bind(&m).bind(from).bind(to).fetch_one(&mut *c).await?
        } else {
            sqlx::query_scalar("SELECT coalesce(sum(CASE WHEN mode='delta' THEN value WHEN prev IS NULL THEN 0 WHEN value>=prev THEN value-prev ELSE value END),0) FROM (SELECT value,mode,recorded_at,lag(value) OVER (ORDER BY recorded_at,id) prev FROM usage_records WHERE service_id=$1 AND metric=$2 AND recorded_at<=$4) x WHERE recorded_at>$3").bind(sid).bind(&m).bind(from).bind(to).fetch_one(&mut *c).await?
        };
        let over = (used - num(&d["included"])).max(Decimal::ZERO);
        let unit = match d["pricing"].get(&cur.code) { Some(v) => num(v), None => { let def: String = sqlx::query_scalar("SELECT code FROM currencies WHERE is_default").fetch_one(&mut *c).await?; num(&d["pricing"][&def]) * cur.rate } };
        let amount = cur.round(over * unit);
        if amount.is_zero() { continue; }
        let mut i = Item::new("usage", format!("{} — {}: {} {} vượt mức gồm sẵn", r.get::<String, _>("name"), htc_modules::val_str(&d["label"]), over.round_dp(3).normalize(), htc_modules::val_str(&d["unit"])), amount);
        i.qty = over.round_dp(6);
        i.service_id = Some(sid);
        i.period = Some((from, to));
        out.push(i);
    }
    sqlx::query("UPDATE services SET usage_billed_to=$2 WHERE id=$1").bind(sid).bind(to).execute(c).await?;
    Ok(out)
}
/// Lập hoá đơn gia hạn: gộp các dịch vụ của một khách cùng tiền tệ vào một hoá đơn.
pub async fn renewals(app: &App) -> Res<usize> {
    let days = app.setting("billing").await?["invoice_days_before"].as_i64().unwrap_or(14);
    let groups = sqlx::query("SELECT s.client_id,s.currency,array_agg(s.id ORDER BY s.id) ids FROM services s WHERE s.status IN ('active','suspended') AND s.auto_renew AND s.cycle NOT IN ('free','onetime','hourly') AND s.next_due_at<=now()+make_interval(days=>$1) AND NOT EXISTS(SELECT 1 FROM cancellation_requests c WHERE c.service_id=s.id AND c.status='open') AND NOT EXISTS(SELECT 1 FROM invoice_items i WHERE i.service_id=s.id AND i.kind='renewal' AND i.period_start=s.next_due_at) GROUP BY 1,2").bind(days as i32).fetch_all(&app.db).await?;
    let mut n = 0;
    for g in groups {
        let cid: i64 = g.get(0);
        let mut tx = app.db.begin().await?;
        ledger::lock(&mut tx, cid).await?;
        let cur = price::currency(&mut tx, g.get(1)).await?;
        let (mut items, mut due) = (vec![], None::<T>);
        for s in sqlx::query("SELECT s.id,s.name,s.domain,s.cycle,round(s.recurring_amount*(1-CASE WHEN s.discount_until IS NULL OR s.discount_until>s.next_due_at THEN s.discount_percent ELSE 0 END/100),6) recurring_amount,s.wholesale_amount,s.next_due_at,p.taxable FROM services s JOIN products p ON p.id=s.product_id WHERE s.id=ANY($1) AND NOT EXISTS(SELECT 1 FROM invoice_items i WHERE i.service_id=s.id AND i.kind='renewal' AND i.period_start=s.next_due_at) ORDER BY s.id").bind(g.get::<Vec<i64>, _>(2)).fetch_all(&mut *tx).await? {
            let (sid, from): (i64, T) = (s.get("id"), s.get("next_due_at"));
            let Some(to) = price::next_due(from, s.get("cycle")) else { continue };
            let dom: Option<String> = s.get("domain");
            let mut it = Item::new("renewal", format!("Gia hạn {}{} ({} – {})", s.get::<String, _>("name"), dom.filter(|d| !d.is_empty()).map(|d| format!(" ({d})")).unwrap_or_default(), vn(from), vn(to)), cur.round(s.get("recurring_amount")));
            it.service_id = Some(sid);
            it.taxable = s.get("taxable");
            it.period = Some((from, to));
            it.meta = json!({"wholesale": s.get::<Decimal, _>("wholesale_amount")});
            if s.get::<Decimal, _>("wholesale_amount").is_zero() { it.meta = json!({}); }
            items.push(it);
            for mut m in metered(&mut tx, sid, Utc::now(), &cur).await? { m.taxable = s.get("taxable"); items.push(m); }
            due = Some(due.map_or(from, |d: T| d.min(from)));
        }
        if items.is_empty() { continue; }
        let inv = invoice::create(app, &mut tx, cid, &cur, "invoice", due.unwrap().max(Utc::now()), &items, None).await?;
        auto_pay(app, &mut tx, inv).await?;
        tx.commit().await?;
        n += 1;
    }
    Ok(n)
}
async fn auto_pay(app: &App, c: &mut PgConnection, inv: i64) -> Res<()> {
    let zero: bool = sqlx::query_scalar("SELECT total=0 FROM invoices WHERE id=$1").bind(inv).fetch_one(&mut *c).await?;
    if zero || app.setting("billing").await?["auto_apply_wallet"] != json!(false) { invoice::pay_from_wallet(app, c, inv, false).await?; }
    Ok(())
}
pub async fn domain_renewals(app: &App) -> Res<usize> {
    let ds = sqlx::query("SELECT id,client_id,name,currency,recurring_amount,expires_at FROM domains d WHERE status='active' AND auto_renew AND expires_at<=now()+interval '30 days' AND expires_at>now()-interval '30 days' AND NOT EXISTS(SELECT 1 FROM invoice_items i JOIN invoices v ON v.id=i.invoice_id WHERE i.domain_id=d.id AND i.kind='domain_renew' AND i.period_start=d.expires_at AND v.status IN ('unpaid','paid'))").fetch_all(&app.db).await?;
    let n = ds.len();
    for d in ds { let mut tx = app.db.begin().await?; let i = domain_invoice(app, &mut tx, d.get(0), 1).await?; auto_pay(app, &mut tx, i).await?; tx.commit().await?; }
    Ok(n)
}
pub async fn domain_invoice(app: &App, c: &mut PgConnection, did: i64, years: i64) -> Res<i64> {
    let cid: i64 = sqlx::query_scalar("SELECT client_id FROM domains WHERE id=$1").bind(did).fetch_one(&mut *c).await?;
    ledger::lock(c, cid).await?;
    let d = sqlx::query("SELECT d.name,d.currency,d.recurring_amount,d.expires_at,t.pricing,t.max_years FROM domains d LEFT JOIN tlds t ON t.tld=d.tld WHERE d.id=$1 AND d.status IN ('active','expired')").bind(did).fetch_optional(&mut *c).await?.ok_or_else(|| bad("tên miền chưa hoạt động"))?;
    let exp: T = d.get::<Option<T>, _>("expires_at").ok_or_else(|| bad("chưa biết ngày hết hạn, hãy đồng bộ trước"))?;
    if years < 1 || years > d.get::<Option<i32>, _>("max_years").unwrap_or(10) as i64 { return Err(bad("số năm không hợp lệ")); }
    if let Some(i) = sqlx::query_scalar("SELECT v.id FROM invoice_items i JOIN invoices v ON v.id=i.invoice_id WHERE i.domain_id=$1 AND i.kind='domain_renew' AND v.status='unpaid' LIMIT 1").bind(did).fetch_optional(&mut *c).await? { return Ok(i); }
    let cur = price::currency(c, d.get("currency")).await?;
    // Giá hiện hành của đuôi; không có thì dùng giá đã chốt lúc mua.
    let each = match d.get::<Option<Value>, _>("pricing") { Some(p) => price::domain_price(c, &p, &cur, "renew").await?, None => None }.unwrap_or(d.get("recurring_amount"));
    let to = htc_modules::registrar::add_years(exp, years as i32);
    let mut it = Item::new("domain_renew", format!("Gia hạn tên miền {} {years} năm ({} – {})", d.get::<String, _>("name"), vn(exp), vn(to)), cur.round(each * Decimal::from(years)));
    it.domain_id = Some(did);
    it.period = Some((exp, to));
    it.meta = json!({"years": years});
    invoice::create(app, c, cid, &cur, "invoice", exp.max(Utc::now()), &[it], None).await
}
/// Nhắc hạn, phí trễ, tạm ngưng và chấm dứt.
pub async fn dunning(app: &App) -> Res<()> {
    let b = app.setting("billing").await?;
    let auto = app.setting("automation").await?;
    let mut offs: Vec<i64> = b["reminder_days"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
    offs.sort();
    for r in sqlx::query("SELECT id,client_id,number,currency,total-paid AS due,due_at,last_reminder,late_fee_applied FROM invoices WHERE status='unpaid' AND kind='invoice' AND total>paid").fetch_all(&app.db).await? {
        let due: T = r.get("due_at");
        let day = (Utc::now() - due).num_hours().div_euclid(24);
        let (id, last): (i64, Option<i32>) = (r.get("id"), r.get("last_reminder"));
        if let Some(o) = offs.iter().rev().find(|o| **o <= day) {
            if last.is_none_or(|l| (l as i64) < *o) {
                let mut tx = app.db.begin().await?;
                sqlx::query("UPDATE invoices SET last_reminder=$2 WHERE id=$1").bind(id).bind(*o as i32).execute(&mut *tx).await?;
                events::emit(&mut tx, "invoice.reminder", Some(r.get("client_id")), json!({"invoice_id": id, "number": r.get::<String, _>("number"), "due": r.get::<Decimal, _>("due"), "currency": r.get::<String, _>("currency"), "due_at": due})).await?;
                tx.commit().await?;
            }
        }
        let fee = num(&b["late_fee_percent"]);
        if fee > Decimal::ZERO && !r.get::<bool, _>("late_fee_applied") && day >= b["late_fee_after_days"].as_i64().unwrap_or(5) {
            let mut tx = app.db.begin().await?;
            let cur = price::currency(&mut tx, r.get("currency")).await?;
            let mut it = Item::new("late_fee", format!("Phí trễ hạn {fee}%"), cur.round(price::pct(r.get("due"), fee)));
            it.taxable = false;
            invoice::add_and_recalc(app, &mut tx, id, &[it]).await?;
            sqlx::query("UPDATE invoices SET late_fee_applied=true WHERE id=$1").bind(id).execute(&mut *tx).await?;
            tx.commit().await?;
        }
    }
    let mut c = app.db.acquire().await?;
    if auto["suspend"] != json!(false) {
        for s in sqlx::query_scalar::<_, i64>("SELECT DISTINCT s.id FROM services s JOIN invoice_items i ON i.service_id=s.id AND i.kind='renewal' JOIN invoices v ON v.id=i.invoice_id JOIN clients c ON c.id=s.client_id LEFT JOIN client_groups g ON g.id=c.group_id WHERE s.status='active' AND s.addon_id IS NULL AND v.status='unpaid' AND v.due_at<now()-make_interval(days=>$1) AND s.next_due_at<now() AND NOT coalesce(g.no_suspend,false)").bind(b["suspend_after_days"].as_i64().unwrap_or(3) as i32).fetch_all(&mut *c).await? {
            jobs::enqueue(&mut c, "suspend", Some(s), None, json!({"reason": "overdue"}), "automation").await?;
        }
    }
    if auto["terminate"] == json!(true) {
        for s in sqlx::query_scalar::<_, i64>("SELECT id FROM services WHERE status='suspended' AND addon_id IS NULL AND suspend_reason IN ('overdue','balance') AND suspended_at<now()-make_interval(days=>$1)").bind(b["terminate_after_days"].as_i64().unwrap_or(14) as i32).fetch_all(&mut *c).await? {
            jobs::enqueue(&mut c, "terminate", Some(s), None, json!({}), "automation").await?;
        }
    }
    // Huỷ theo yêu cầu khách khi hết kỳ, và dịch vụ tắt tự gia hạn đã hết hạn thì tạm ngưng.
    for s in sqlx::query_scalar::<_, i64>("SELECT s.id FROM services s JOIN cancellation_requests c ON c.service_id=s.id AND c.status='open' WHERE s.status IN ('active','suspended') AND (c.type='immediate' OR s.next_due_at IS NULL OR s.next_due_at<=now())").fetch_all(&mut *c).await? {
        jobs::enqueue(&mut c, "terminate", Some(s), None, json!({}), "cancellation").await?;
    }
    for s in sqlx::query_scalar::<_, i64>("SELECT id FROM services WHERE status='active' AND NOT auto_renew AND addon_id IS NULL AND cycle NOT IN ('free','onetime','hourly') AND next_due_at<now() AND NOT EXISTS(SELECT 1 FROM cancellation_requests c WHERE c.service_id=services.id AND c.status='open')").fetch_all(&mut *c).await? {
        jobs::enqueue(&mut c, "suspend", Some(s), None, json!({"reason": "overdue"}), "automation").await?;
    }
    Ok(())
}
/// Trừ ví cho dịch vụ theo giờ: chỉ tính giờ tròn đã qua.
pub async fn hourly(app: &App) -> Res<usize> {
    let incl = app.setting("billing").await?["tax_inclusive"] == json!(true);
    let rows = sqlx::query("SELECT id,client_id FROM services WHERE status='active' AND cycle='hourly' AND last_charged_at<=now()-interval '1 hour' ORDER BY client_id,id").fetch_all(&app.db).await?;
    let mut n = 0;
    for r in rows {
        let (sid, cid): (i64, i64) = (r.get(0), r.get(1));
        let mut tx = app.db.begin().await?;
        ledger::lock(&mut tx, cid).await?;
        let Some(s) = sqlx::query("SELECT s.name,s.currency,round(s.recurring_amount*(1-CASE WHEN s.discount_until IS NULL OR s.discount_until>s.last_charged_at THEN s.discount_percent ELSE 0 END/100),6) recurring_amount,s.wholesale_amount,s.last_charged_at,p.taxable FROM services s JOIN products p ON p.id=s.product_id WHERE s.id=$1 AND s.status='active' AND s.last_charged_at<=now()-interval '1 hour' FOR UPDATE OF s").bind(sid).fetch_optional(&mut *tx).await? else { continue };
        let last: T = s.get("last_charged_at");
        let hours = (Utc::now() - last).num_hours().min(24 * 31);
        let cur = price::currency(&mut tx, s.get("currency")).await?;
        let (_, rate) = if s.get("taxable") { price::tax_for(&mut tx, Some(cid), "VN").await? } else { Default::default() };
        let base = s.get::<Decimal, _>("recurring_amount") * Decimal::from(hours);
        let h = Decimal::from(100);
        let (net, tax) = if incl { let t = (base * rate / (h + rate)).round_dp(6); (base - t, t) } else { (base, price::pct(base, rate).round_dp(6)) };
        let gross = net + tax;
        let key = format!("hour:{sid}:{}", last.timestamp());
        if !gross.is_zero() && ledger::post(&mut tx, &key, &cur.code, &format!("{} (#{sid}): {hours} giờ", s.get::<String, _>("name")), Some(("service", sid)), &[e("wallet", Some(cid), -gross), e("revenue", Some(cid), net), e("tax", Some(cid), tax)]).await? {
            let whole = s.get::<Decimal, _>("wholesale_amount") * Decimal::from(hours);
            if let Some(owner) = sqlx::query_scalar::<_, i64>("SELECT r.client_id FROM clients c JOIN resellers r ON r.id=c.reseller_id WHERE c.id=$1").bind(cid).fetch_optional(&mut *tx).await? {
                let m = (net - whole).round_dp(6);
                ledger::post(&mut tx, &format!("margin:{key}"), &cur.code, &format!("Chênh lệch bán lẻ dịch vụ #{sid}"), Some(("service", sid)), &[e("wallet", Some(owner), m), e("revenue", None, -m)]).await?;
            }
        }
        sqlx::query("UPDATE services SET last_charged_at=last_charged_at+make_interval(hours=>$2) WHERE id=$1").bind(sid).bind(hours as i32).execute(&mut *tx).await?;
        if ledger::balance(&mut tx, cid, &cur.code).await? <= Decimal::ZERO { jobs::enqueue(&mut tx, "suspend", Some(sid), None, json!({"reason": "balance"}), "automation").await?; }
        tx.commit().await?;
        n += 1;
    }
    Ok(n)
}
/// Cảnh báo ví sắp hết, tự lập hoá đơn nạp ví, mở lại dịch vụ sau khi nạp.
pub async fn wallets(app: &App) -> Res<()> {
    for r in sqlx::query("SELECT x.*,(SELECT coalesce(sum(amount),0) FROM ledger_entries l WHERE l.client_id=x.client_id AND l.account='wallet' AND l.currency=x.currency) bal FROM (SELECT client_id,currency,sum(recurring_amount) burn FROM services WHERE status='active' AND cycle='hourly' GROUP BY 1,2 HAVING sum(recurring_amount)>0) x").fetch_all(&app.db).await? {
        let (cid, burn, bal): (i64, Decimal, Decimal) = (r.get("client_id"), r.get("burn"), r.get("bal"));
        let hours = (bal / burn).floor();
        if hours < Decimal::from(24) && !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM login_attempts WHERE key=$1 AND created_at>now()-interval '24 hours')").bind(format!("walletlow:{cid}")).fetch_one(&app.db).await? {
            let mut tx = app.db.begin().await?;
            sqlx::query("INSERT INTO login_attempts(key) VALUES($1)").bind(format!("walletlow:{cid}")).execute(&mut *tx).await?;
            events::emit(&mut tx, "wallet.low", Some(cid), json!({"balance": bal, "currency": r.get::<String, _>("currency"), "hours": hours})).await?;
            tx.commit().await?;
        }
    }
    for r in sqlx::query("SELECT id,currency,auto_topup FROM clients WHERE status='active' AND auto_topup->>'enabled'='true'").fetch_all(&app.db).await? {
        let (cid, cur, a): (i64, String, Value) = (r.get(0), r.get(1), r.get(2));
        let mut tx = app.db.begin().await?;
        ledger::lock(&mut tx, cid).await?;
        if ledger::balance(&mut tx, cid, &cur).await? < num(&a["threshold"]) && num(&a["amount"]) > Decimal::ZERO && !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM invoices WHERE client_id=$1 AND kind='topup' AND status='unpaid')").bind(cid).fetch_one(&mut *tx).await? {
            topup_invoice(app, &mut tx, cid, num(&a["amount"])).await?;
        }
        tx.commit().await?;
    }
    for r in sqlx::query("SELECT s.id FROM services s WHERE s.status='suspended' AND s.suspend_reason='balance' AND (SELECT coalesce(sum(amount),0) FROM ledger_entries l WHERE l.client_id=s.client_id AND l.account='wallet' AND l.currency=s.currency)>s.recurring_amount").fetch_all(&app.db).await? {
        let mut c = app.db.acquire().await?;
        jobs::enqueue(&mut c, "unsuspend", Some(r.get(0)), None, json!({}), "automation").await?;
    }
    Ok(())
}
pub async fn topup_invoice(app: &App, c: &mut PgConnection, cid: i64, amount: Decimal) -> Res<i64> {
    let code: String = sqlx::query_scalar("SELECT currency FROM clients WHERE id=$1").bind(cid).fetch_one(&mut *c).await?;
    let cur = price::currency(c, &code).await?;
    let amount = cur.round(amount);
    let min = num(&app.setting("billing").await?["min_topup"][&code]);
    if amount < min.max(Decimal::new(1, cur.decimals)) { return Err(bad(format!("nạp tối thiểu {}", cur.fmt(min)))); }
    if amount > Decimal::from(1_000_000_000_000i64) { return Err(bad("số tiền quá lớn")); }
    let mut it = Item::new("topup", "Nạp tiền vào ví", amount);
    it.taxable = false;
    invoice::create(app, c, cid, &cur, "topup", Utc::now() + Duration::days(7), &[it], None).await
}
/// Hoa hồng đủ 30 ngày mà hoá đơn không bị hoàn thì vào ví cộng tác viên.
pub async fn commissions(app: &App) -> Res<()> {
    for r in sqlx::query("SELECT k.id,k.amount,k.currency,a.client_id,k.invoice_id FROM affiliate_commissions k JOIN affiliates a ON a.id=k.affiliate_id JOIN invoices v ON v.id=k.invoice_id WHERE k.status='pending' AND v.status='paid' AND k.created_at<now()-interval '30 days'").fetch_all(&app.db).await? {
        let mut tx = app.db.begin().await?;
        if sqlx::query("UPDATE affiliate_commissions SET status='paid' WHERE id=$1 AND status='pending'").bind(r.get::<i64, _>(0)).execute(&mut *tx).await?.rows_affected() == 1 && r.get::<Decimal, _>(1) > Decimal::ZERO {
            ledger::post(&mut tx, &format!("commission:{}", r.get::<i64, _>(0)), r.get(2), &format!("Hoa hồng hoá đơn #{}", r.get::<i64, _>(4)), Some(("invoice", r.get(4))), &[e("wallet", Some(r.get(3)), r.get(1)), e("expense:affiliate", None, -r.get::<Decimal, _>(1))]).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}
