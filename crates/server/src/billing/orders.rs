use super::{invoice::{self, Item}, ledger, price::{self, num}};
use crate::{error::*, events, jobs, state::App};
use chrono::{Duration, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};

/// Chấm điểm rủi ro 0–100 từ dữ liệu có sẵn trong hệ thống.
async fn fraud(c: &mut PgConnection, client: i64, ip: &str, total: Decimal) -> Res<(i32, Vec<String>)> {
    let (mut s, mut why) = (0, vec![]);
    let mut add = |n: i32, w: &str| { s += n; why.push(w.to_string()); };
    let r = sqlx::query("SELECT email,created_at,email_verified_at IS NOT NULL AS v,coalesce(phone,'')='' AS nophone,(SELECT count(*) FROM invoices i WHERE i.client_id=c.id AND i.status='paid' AND i.total>0) AS paid,(SELECT count(*) FROM orders o WHERE o.client_id=c.id AND o.created_at>now()-interval '1 hour') AS recent,(SELECT count(DISTINCT o.client_id) FROM orders o WHERE o.ip=$2 AND $2<>'' AND o.client_id<>c.id AND o.created_at>now()-interval '30 days') AS shared,(SELECT count(*) FROM orders o JOIN clients x ON x.id=o.client_id WHERE o.ip=$2 AND $2<>'' AND (x.status='fraud' OR o.status='fraud')) AS bad FROM clients c WHERE id=$1").bind(client).bind(ip).fetch_one(c).await?;
    if r.get::<i64, _>("paid") == 0 {
        add(10, "khách chưa từng thanh toán");
        if !r.get::<bool, _>("v") { add(15, "email chưa xác minh"); }
        if r.get::<bool, _>("nophone") { add(5, "không có số điện thoại"); }
        if total > Decimal::from(20_000_000) { add(15, "đơn đầu tiên giá trị lớn"); }
    }
    if r.get::<i64, _>("recent") >= 5 { add(20, "đặt nhiều đơn trong một giờ"); }
    if r.get::<i64, _>("shared") >= 3 { add(20, "nhiều tài khoản dùng chung IP"); }
    if r.get::<i64, _>("bad") > 0 { add(60, "IP từng có đơn gian lận"); }
    let mail: String = r.get("email");
    if ["mailinator.com", "guerrillamail.com", "10minutemail.com", "yopmail.com", "tempmail.com", "sharklasers.com"].iter().any(|d| mail.to_lowercase().ends_with(d)) { add(40, "email dùng một lần"); }
    Ok((s.min(100), why))
}
/// Hạn mức tài nguyên tăng theo số tiền thật đã nạp: `settings.quotas = {"VND":[{"deposited":"0","vcpu":4,...}]}`.
async fn quota(app: &App, c: &mut PgConnection, client: i64, cur: &str, adds: &[i64]) -> Res<()> {
    let q = app.setting("quotas").await?;
    let Some(t) = q[cur].as_array() else { return Ok(()) };
    let dep = ledger::deposited(c, client, cur).await?;
    let own: Value = sqlx::query_scalar("SELECT quotas FROM clients WHERE id=$1").bind(client).fetch_one(&mut *c).await?;
    let Some(tier) = t.iter().filter(|x| num(&x["deposited"]) <= dep).max_by_key(|x| num(&x["deposited"])) else { return Ok(()) };
    for (k, lim) in tier.as_object().unwrap().iter().filter(|(k, _)| *k != "deposited") {
        let lim = if own[k].is_null() { num(lim) } else { num(&own[k]) };
        let used: Decimal = sqlx::query_scalar("SELECT coalesce(sum((p.quota->>$2)::numeric),0) FROM services s JOIN products p ON p.id=s.product_id WHERE s.client_id=$1 AND s.addon_id IS NULL AND s.status NOT IN ('terminated','cancelled')").bind(client).bind(k).fetch_one(&mut *c).await?;
        let mut more = Decimal::ZERO;
        for a in adds { more += sqlx::query_scalar::<_, Decimal>("SELECT coalesce((quota->>$2)::numeric,0) FROM products WHERE id=$1").bind(a).bind(k).fetch_one(&mut *c).await?; }
        if !more.is_zero() && used + more > lim { return Err(forbidden(format!("vượt hạn mức {k}: đang dùng {used}, thêm {more}, tối đa {lim}. Nạp thêm tiền để tăng hạn mức."))); }
    }
    Ok(())
}
pub struct Checkout<'a> { pub client_id: i64, pub items: &'a [Value], pub promo: Option<&'a str>, pub ip: &'a str, pub notes: Option<&'a str>, pub staff: bool }

pub async fn checkout(app: &App, o: Checkout<'_>) -> Res<Value> {
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, o.client_id).await?;
    let b = price::buyer(&mut tx, Some(o.client_id), None, None).await?;
    let q = price::quote(app, &mut tx, &b, o.items, o.promo).await?;
    let cur = b.currency.clone();
    let set = app.setting("orders").await?;
    if set["require_email_verified"] == json!(true) && !o.staff && !sqlx::query_scalar::<_, bool>("SELECT email_verified_at IS NOT NULL FROM clients WHERE id=$1").bind(o.client_id).fetch_one(&mut *tx).await? { return Err(forbidden("hãy xác minh email trước khi đặt hàng")); }
    let pids: Vec<i64> = q.lines.iter().filter(|l| l.kind == "service").filter_map(|l| l.meta["product_id"].as_i64()).collect();
    if !o.staff { quota(app, &mut tx, o.client_id, &cur.code, &pids).await?; }
    if q.wallet_required > Decimal::ZERO {
        let have = ledger::balance(&mut tx, o.client_id, &cur.code).await?;
        if have < q.wallet_required + q.total { return Err(payment(format!("dịch vụ theo giờ cần ví có ít nhất {}, hiện có {}", cur.fmt(q.wallet_required + q.total), cur.fmt(have)))); }
    }
    let (score, why) = if set["fraud_check"] == json!(false) || o.staff { (0, vec![]) } else { fraud(&mut tx, o.client_id, o.ip, q.total).await? };
    let held = score as i64 >= set["fraud_review_score"].as_i64().unwrap_or(60);
    let n: i64 = sqlx::query_scalar("SELECT nextval('order_number_seq')").fetch_one(&mut *tx).await?;
    let oid: i64 = sqlx::query_scalar("INSERT INTO orders(number,client_id,status,currency,total,promo_id,ip,fraud_score,fraud_reasons,notes) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id")
        .bind(format!("DH-{n}")).bind(o.client_id).bind(if held { "fraud" } else { "pending" }).bind(&cur.code).bind(q.total).bind(q.promo_id).bind(o.ip).bind(score).bind(&why).bind(o.notes).fetch_one(&mut *tx).await?;
    if let Some(p) = q.promo_id {
        // Kiểm lại trong giao dịch để hai đơn cùng lúc không vượt số lượt.
        if sqlx::query("UPDATE promotions SET uses=uses+1 WHERE id=$1 AND (max_uses IS NULL OR uses<max_uses)").bind(p).execute(&mut *tx).await?.rows_affected() == 0 { return Err(conflict("mã giảm giá vừa hết lượt")); }
    }
    let now = Utc::now();
    let mut items: Vec<Item> = vec![];
    let mut made: Vec<i64> = vec![];
    let mut parent = std::collections::HashMap::new();
    for l in &q.lines {
        let m = &l.meta;
        let mut it = Item::new(&l.kind, &l.description, l.amount);
        it.taxable = l.taxable;
        if l.kind == "domain" {
            let name = m["domain"].as_str().unwrap_or("");
            let epp = m["epp"].as_str().filter(|s| !s.is_empty()).map(|s| app.vault.seal(s));
            let did: i64 = sqlx::query_scalar("INSERT INTO domains(client_id,order_id,name,tld,registrar_id,action,years,currency,recurring_amount,privacy,epp_enc,contacts,nameservers) SELECT $1,$2,$3,$4,(SELECT registrar_id FROM tlds WHERE tld=$4),$5,$6,$7,$8,$9,$10,$11,$12 RETURNING id")
                .bind(o.client_id).bind(oid).bind(name).bind(m["tld"].as_str()).bind(m["action"].as_str()).bind(m["years"].as_i64().unwrap_or(1) as i32).bind(&cur.code).bind(l.recurring).bind(m["privacy"] == json!(true)).bind(epp).bind(contact(&mut tx, o.client_id).await?)
                .bind(app.setting("company").await?["nameservers"].as_array().map(|a| a.iter().map(htc_modules::val_str).collect::<Vec<_>>()).unwrap_or_default()).fetch_one(&mut *tx).await.map_err(|e| if matches!(&e, sqlx::Error::Database(d) if d.code().as_deref() == Some("23505")) { conflict(format!("{name} đã có trong hệ thống")) } else { e.into() })?;
            it.domain_id = Some(did);
            it.meta = json!({"years": m["years"]});
            items.push(it);
            continue;
        }
        let pid = m["product_id"].as_i64().unwrap();
        let cycle = m["cycle"].as_str().unwrap();
        if l.kind == "service" && sqlx::query("UPDATE products SET stock=stock-1 WHERE id=$1 AND (stock IS NULL OR stock>0)").bind(pid).execute(&mut *tx).await?.rows_affected() == 0 { return Err(conflict("sản phẩm vừa hết hàng")); }
        let idx = m["index"].as_i64();
        let par: Option<i64> = if l.kind == "addon" { parent.get(&idx).copied() } else { None };
        let mut host = m["domain"].as_str().filter(|s| !s.is_empty()).map(String::from);
        if host.is_none() { host = m["hostname"].as_str().map(|h| h.trim().to_lowercase()).filter(|h| !h.is_empty()); }
        if host.as_ref().is_some_and(|h| h.len() > 100 || !h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')) { return Err(bad("hostname chỉ gồm chữ, số, dấu gạch và dấu chấm")); }
        let next = price::next_due(now, cycle);
        let keys: Vec<i64> = m["ssh_key_ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
        let sid: i64 = sqlx::query_scalar("INSERT INTO services(client_id,order_id,product_id,addon_id,parent_id,name,domain,cycle,currency,recurring_amount,setup_fee,wholesale_amount,next_due_at,options,data) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15) RETURNING id")
            .bind(o.client_id).bind(oid).bind(pid).bind(m["addon_id"].as_i64()).bind(par).bind(m["name"].as_str()).bind(host).bind(cycle).bind(&cur.code).bind(if matches!(cycle, "onetime" | "free") { Decimal::ZERO } else { l.recurring }).bind(l.setup).bind(num(&m["wholesale"])).bind(next)
            .bind(if m["options"].is_object() { m["options"].clone() } else { json!({}) }).bind(json!({"ssh_key_ids": keys})).fetch_one(&mut *tx).await?;
        if l.kind == "service" { parent.insert(idx, sid); }
        made.push(sid);
        it.service_id = Some(sid);
        it.kind = "service".into();
        it.period = next.map(|n| (now, n));
        if !m["wholesale"].is_null() { it.meta = json!({"wholesale": m["wholesale"]}); }
        if cycle != "hourly" || !l.amount.is_zero() { items.push(it); }
    }
    let mut inv = None;
    if !items.is_empty() {
        let id = invoice::create(app, &mut tx, o.client_id, &cur, "invoice", now + Duration::days(3), &items, None).await?;
        sqlx::query("UPDATE orders SET invoice_id=$2 WHERE id=$1").bind(oid).bind(id).execute(&mut *tx).await?;
        inv = Some(id);
    }
    events::emit(&mut tx, if held { "order.review" } else { "order.created" }, Some(o.client_id), json!({"order_id": oid, "number": format!("DH-{n}"), "total": q.total, "currency": cur.code, "fraud_score": score, "reasons": why})).await?;
    let mut paid = false;
    if !held {
        for s in &made {
            let cy: String = sqlx::query_scalar("SELECT cycle FROM services WHERE id=$1").bind(s).fetch_one(&mut *tx).await?;
            invoice::activate(app, &mut tx, *s, if cy == "hourly" { "payment" } else { "order" }).await?;
        }
        if let Some(id) = inv {
            // Đơn 0 đồng, hoặc ví đủ tiền cho dịch vụ theo giờ: trả ngay.
            if q.total.is_zero() || q.wallet_required > Decimal::ZERO { paid = invoice::pay_from_wallet(app, &mut tx, id, false).await?; }
        } else {
            sqlx::query("UPDATE orders SET status='active' WHERE id=$1").bind(oid).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(json!({"order_id": oid, "number": format!("DH-{n}"), "invoice_id": inv, "paid": paid, "status": if held { "review" } else { "ok" }, "services": made, "total": q.total, "currency": cur.code}))
}
pub async fn contact(c: &mut PgConnection, client: i64) -> Res<Value> {
    Ok(sqlx::query_scalar("SELECT jsonb_build_object('first_name',first_name,'last_name',last_name,'company',coalesce(company,''),'email',email,'phone',coalesce(phone,''),'address',coalesce(address,''),'city',coalesce(city,''),'state',coalesce(state,''),'postcode',coalesce(postcode,''),'country',country,'id_number',coalesce(custom->>'id_number',tax_id,''),'birthday',coalesce(custom->>'birthday','')) FROM clients WHERE id=$1").bind(client).fetch_one(c).await?)
}
/// Duyệt đơn bị giữ hoặc kích hoạt thủ công.
pub async fn accept(app: &App, oid: i64) -> Res<()> {
    let mut tx = app.db.begin().await?;
    let r = sqlx::query("UPDATE orders SET status='pending' WHERE id=$1 AND status IN ('fraud','pending') RETURNING invoice_id").bind(oid).fetch_optional(&mut *tx).await?.ok_or_else(|| bad("đơn không ở trạng thái chờ"))?;
    let paid = match r.get::<Option<i64>, _>(0) { None => true, Some(i) => sqlx::query_scalar::<_, String>("SELECT status FROM invoices WHERE id=$1").bind(i).fetch_one(&mut *tx).await? == "paid" };
    for s in sqlx::query_scalar::<_, i64>("SELECT id FROM services WHERE order_id=$1 AND status='pending'").bind(oid).fetch_all(&mut *tx).await? { invoice::activate(app, &mut tx, s, if paid { "staff" } else { "order" }).await?; }
    if paid {
        sqlx::query("UPDATE orders SET status='active' WHERE id=$1").bind(oid).execute(&mut *tx).await?;
        for d in sqlx::query_scalar::<_, i64>("SELECT id FROM domains WHERE order_id=$1 AND status='pending' AND NOT EXISTS(SELECT 1 FROM jobs j WHERE j.domain_id=domains.id AND j.status IN ('queued','running'))").bind(oid).fetch_all(&mut *tx).await? { jobs::enqueue(&mut tx, "domain_order", None, Some(d), json!({}), "staff").await?; }
    }
    tx.commit().await?;
    Ok(())
}
pub async fn cancel(app: &App, oid: i64, status: &str) -> Res<()> {
    let mut tx = app.db.begin().await?;
    let r = sqlx::query("SELECT invoice_id,promo_id FROM orders WHERE id=$1 AND status IN ('pending','fraud') FOR UPDATE").bind(oid).fetch_optional(&mut *tx).await?.ok_or_else(|| bad("chỉ huỷ được đơn đang chờ"))?;
    if let Some(i) = r.get::<Option<i64>, _>(0) {
        let v = sqlx::query("SELECT status,paid,total,refunded,client_id,currency FROM invoices WHERE id=$1 FOR UPDATE").bind(i).fetch_one(&mut *tx).await?;
        match v.get::<String, _>("status").as_str() {
            "paid" if v.get::<Decimal, _>("total") > v.get("refunded") => { invoice::refund(app, &mut tx, i, v.get::<Decimal, _>("total") - v.get::<Decimal, _>("refunded"), "huỷ đơn hàng").await?; }
            "unpaid" | "draft" => release(&mut tx, i).await?,
            _ => {}
        }
    }
    sqlx::query("UPDATE products p SET stock=stock+x.n FROM (SELECT product_id,count(*)::int n FROM services WHERE order_id=$1 AND addon_id IS NULL AND status='pending' GROUP BY 1) x WHERE p.id=x.product_id AND p.stock IS NOT NULL").bind(oid).execute(&mut *tx).await?;
    sqlx::query("UPDATE services SET status='cancelled' WHERE order_id=$1 AND status='pending'").bind(oid).execute(&mut *tx).await?;
    sqlx::query("UPDATE domains SET status='cancelled' WHERE order_id=$1 AND status='pending'").bind(oid).execute(&mut *tx).await?;
    sqlx::query("UPDATE promotions SET uses=greatest(uses-1,0) WHERE id=$1").bind(r.get::<Option<i64>, _>(1)).execute(&mut *tx).await?;
    sqlx::query("UPDATE orders SET status=$2 WHERE id=$1").bind(oid).bind(status).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}
/// Huỷ hoá đơn chưa trả đủ; phần đã trừ ví được trả lại.
pub async fn release(c: &mut PgConnection, inv: i64) -> Res<()> {
    let v = sqlx::query("UPDATE invoices SET status='cancelled' WHERE id=$1 AND status IN ('unpaid','draft') RETURNING client_id,currency,paid,number,kind,tax,total").bind(inv).fetch_optional(&mut *c).await?.ok_or_else(|| bad("hoá đơn không thể huỷ"))?;
    let paid: Decimal = v.get("paid");
    if !paid.is_zero() && v.get::<String, _>("kind") != "topup" {
        let cid: i64 = v.get("client_id");
        let tax = (v.get::<Decimal, _>("tax") * paid / v.get::<Decimal, _>("total")).round_dp(6);
        ledger::post(c, &format!("release:{inv}"), &v.get::<String, _>("currency"), &format!("Trả lại ví do huỷ hoá đơn {}", v.get::<String, _>("number")), Some(("invoice", inv)), &[ledger::e("wallet", Some(cid), paid), ledger::e("revenue", Some(cid), tax - paid), ledger::e("tax", Some(cid), -tax)]).await?;
    }
    // Giải phóng kỳ gia hạn để lần sau lập lại được.
    sqlx::query("UPDATE invoice_items SET kind='renewal_void' WHERE invoice_id=$1 AND kind='renewal'").bind(inv).execute(c).await?;
    Ok(())
}
/// Đổi gói: tính phần chênh theo thời gian còn lại của kỳ. Âm thì cộng ví.
pub async fn upgrade_quote(app: &App, c: &mut PgConnection, sid: i64, new_pid: i64, opts: &Value) -> Res<Value> {
    let s = sqlx::query("SELECT s.*,p.upgrade_to,p.id AS pid FROM services s JOIN products p ON p.id=s.product_id WHERE s.id=$1 AND s.status='active' AND s.addon_id IS NULL").bind(sid).fetch_optional(&mut *c).await?.ok_or_else(|| bad("chỉ đổi gói được dịch vụ đang chạy"))?;
    if new_pid != s.get::<i64, _>("pid") && !s.get::<Vec<i64>, _>("upgrade_to").contains(&new_pid) { return Err(bad("không thể chuyển sang gói này")); }
    let b = price::buyer(c, Some(s.get("client_id")), None, None).await?;
    let p = sqlx::query("SELECT name,pricing,options FROM products WHERE id=$1 AND NOT archived").bind(new_pid).fetch_one(&mut *c).await?;
    let cycle: String = s.get("cycle");
    let (price_, _, floor) = price::product_price(c, &b, new_pid, &p.get("pricing"), &cycle).await?.ok_or_else(|| bad("gói mới không bán theo chu kỳ hiện tại"))?;
    let mut o: Value = s.get("options");
    htc_modules::merge(&mut o, opts);
    let (extra, clean, _) = price::options(c, &p.get("options"), &o, &b.currency, &cycle).await?;
    let hourly = cycle == "hourly";
    let gross = price_ + extra;
    let mut rec = gross - price::pct(gross, b.group_discount);
    rec = if hourly { rec.round_dp(6) } else { b.currency.round(rec) };
    // Giảm giá riêng của dịch vụ áp dụng cho cả gói cũ lẫn gói mới khi tính phần chênh lệch.
    let off = if s.get::<Option<chrono::DateTime<Utc>>, _>("discount_until").is_none_or(|t| t > Utc::now()) { s.get::<Decimal, _>("discount_percent") } else { Decimal::ZERO };
    let old: Decimal = s.get("recurring_amount");
    let mut diff = Decimal::ZERO;
    if let (Some(due), Some(m)) = (s.get::<Option<chrono::DateTime<Utc>>, _>("next_due_at"), price::months(&cycle)) {
        let start = due.checked_sub_months(chrono::Months::new(m)).unwrap_or(due);
        let (left, all) = ((due - Utc::now()).num_seconds().max(0), (due - start).num_seconds().max(1));
        diff = b.currency.round(((rec - old) - price::pct(rec - old, off)) * Decimal::from(left) / Decimal::from(all));
    }
    let _ = app;
    Ok(json!({"product_id": new_pid, "name": p.get::<String, _>("name"), "options": clean, "recurring": rec, "old_recurring": old, "charge": diff, "currency": b.currency.code, "cycle": cycle, "wholesale": floor.map(|f| f + extra)}))
}
pub async fn upgrade(app: &App, sid: i64, pid: i64, opts: &Value, staff: bool) -> Res<Value> {
    let mut tx = app.db.begin().await?;
    let cid: i64 = sqlx::query_scalar("SELECT client_id FROM services WHERE id=$1").bind(sid).fetch_one(&mut *tx).await?;
    ledger::lock(&mut tx, cid).await?;
    if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM invoice_items i JOIN invoices v ON v.id=i.invoice_id WHERE i.service_id=$1 AND i.kind='upgrade' AND v.status='unpaid')").bind(sid).fetch_one(&mut *tx).await? { return Err(conflict("đang có yêu cầu đổi gói chờ thanh toán")); }
    let q = upgrade_quote(app, &mut tx, sid, pid, opts).await?;
    if !staff { let old: i64 = sqlx::query_scalar("SELECT product_id FROM services WHERE id=$1").bind(sid).fetch_one(&mut *tx).await?; if old != pid { quota(app, &mut tx, cid, q["currency"].as_str().unwrap(), &[pid]).await?; } }
    let diff = num(&q["charge"]);
    let cur = price::currency(&mut tx, q["currency"].as_str().unwrap()).await?;
    let mut it = Item::new("upgrade", format!("Đổi gói sang {} (dịch vụ #{sid})", q["name"].as_str().unwrap_or("")), diff.max(Decimal::ZERO));
    it.service_id = Some(sid);
    it.meta = json!({"product_id": pid, "options": q["options"], "recurring": q["recurring"], "wholesale": if q["wholesale"].is_null() { json!(diff.max(Decimal::ZERO)) } else { q["wholesale"].clone() }});
    let inv = invoice::create(app, &mut tx, cid, &cur, "invoice", Utc::now() + Duration::days(3), &[it], None).await?;
    let paid = invoice::pay_from_wallet(app, &mut tx, inv, false).await?;
    if diff < Decimal::ZERO { ledger::post(&mut tx, &format!("downgrade:{inv}"), &cur.code, &format!("Trả lại phần chưa dùng khi hạ gói #{sid}"), Some(("service", sid)), &[ledger::e("wallet", Some(cid), -diff), ledger::e("revenue", Some(cid), diff)]).await?; }
    tx.commit().await?;
    Ok(json!({"invoice_id": inv, "paid": paid, "quote": q}))
}
