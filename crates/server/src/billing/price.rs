//! Tính giá: chu kỳ, tuỳ chọn, giảm giá, thuế, giá đại lý. Mọi phép tính dùng số thập phân.
use crate::{error::*, state::App};
use chrono::{DateTime, Months, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};
use std::str::FromStr;

pub const CYCLES: &[(&str, u32)] = &[("free", 0), ("onetime", 0), ("hourly", 0), ("monthly", 1), ("quarterly", 3), ("semiannually", 6), ("annually", 12), ("biennially", 24), ("triennially", 36)];
pub fn months(cycle: &str) -> Option<u32> {
    CYCLES.iter().find(|c| c.0 == cycle).map(|c| c.1).filter(|m| *m > 0)
}
pub fn next_due(from: DateTime<Utc>, cycle: &str) -> Option<DateTime<Utc>> {
    months(cycle).and_then(|m| from.checked_add_months(Months::new(m)))
}
pub fn num(v: &Value) -> Decimal {
    let s = htc_modules::val_str(v);
    Decimal::from_str(s.trim()).unwrap_or_default()
}
#[derive(Clone, Debug)]
pub struct Cur { pub code: String, pub rate: Decimal, pub decimals: u32, pub prefix: String, pub suffix: String }
impl Cur {
    pub fn round(&self, d: Decimal) -> Decimal { d.round_dp_with_strategy(self.decimals, RoundingStrategy::MidpointAwayFromZero) }
    pub fn fmt(&self, d: Decimal) -> String {
        let s = format!("{:.*}", self.decimals as usize, self.round(d).abs());
        let (i, f) = s.split_once('.').map(|(a, b)| (a, format!(",{b}"))).unwrap_or((&s, String::new()));
        let mut o = String::new();
        for (n, c) in i.chars().enumerate() { if n > 0 && (i.len() - n) % 3 == 0 { o.push('.'); } o.push(c); }
        format!("{}{}{o}{f}{}", if d.is_sign_negative() && !d.is_zero() { "-" } else { "" }, self.prefix, self.suffix)
    }
}
pub async fn currency(c: &mut PgConnection, code: &str) -> Res<Cur> {
    let r = sqlx::query("SELECT code,rate,decimals,prefix,suffix FROM currencies WHERE code=$1").bind(code).fetch_optional(c).await?.ok_or_else(|| bad(format!("không hỗ trợ tiền tệ {code}")))?;
    Ok(Cur { code: r.get(0), rate: r.get(1), decimals: r.get::<i32, _>(2) as u32, prefix: r.get(3), suffix: r.get(4) })
}
/// Kiểm cấu trúc `{"VND":{"monthly":{"price":"..","setup":".."}}}`.
pub fn validate(p: &Value) -> Res<()> {
    let o = p.as_object().ok_or_else(|| bad("bảng giá sai định dạng"))?;
    for (cur, cycles) in o {
        for (cy, v) in cycles.as_object().ok_or_else(|| bad(format!("giá {cur} sai định dạng")))? {
            if !CYCLES.iter().any(|c| c.0 == cy) { return Err(bad(format!("không có chu kỳ `{cy}`"))); }
            for k in ["price", "setup"] {
                let s = htc_modules::val_str(&v[k]);
                if !s.is_empty() && !Decimal::from_str(&s).is_ok_and(|d| !d.is_sign_negative()) { return Err(bad(format!("giá {cur}/{cy} không hợp lệ: {s}"))); }
            }
        }
    }
    Ok(())
}
/// Giá theo chu kỳ. Không có giá bằng tiền khách dùng thì quy đổi từ tiền mặc định.
pub async fn lookup(c: &mut PgConnection, pricing: &Value, cur: &Cur, cycle: &str) -> Res<Option<(Decimal, Decimal)>> {
    if cycle == "free" { return Ok(pricing.as_object().is_some_and(|o| o.values().any(|v| v.get("free").is_some())).then_some((Decimal::ZERO, Decimal::ZERO))); }
    if let Some(p) = pricing[&cur.code].get(cycle) { return Ok(Some((num(&p["price"]), num(&p["setup"])))); }
    let def: String = sqlx::query_scalar("SELECT code FROM currencies WHERE is_default").fetch_one(&mut *c).await?;
    if def == cur.code { return Ok(None); }
    // Giá theo giờ rất nhỏ nên giữ 6 số lẻ thay vì làm tròn theo tiền tệ.
    let conv = |d: Decimal| if cycle == "hourly" { (d * cur.rate).round_dp(6) } else { cur.round(d * cur.rate) };
    Ok(pricing[&def].get(cycle).map(|p| (conv(num(&p["price"])), conv(num(&p["setup"])))))
}
#[derive(Debug, Clone, Serialize)]
pub struct Line {
    pub kind: String,
    pub description: String,
    pub qty: Decimal,
    pub unit_price: Decimal,
    pub amount: Decimal,
    pub discount: Decimal,
    pub setup: Decimal,
    /// Phần lặp lại mỗi kỳ sau khi áp giảm giá lâu dài.
    pub recurring: Decimal,
    pub taxable: bool,
    pub meta: Value,
}
#[derive(Debug, Clone, Serialize)]
pub struct Quote {
    pub currency: String,
    pub lines: Vec<Line>,
    pub subtotal: Decimal,
    pub discount: Decimal,
    pub tax_name: String,
    pub tax_rate: Decimal,
    pub tax: Decimal,
    pub total: Decimal,
    pub promo_id: Option<i64>,
    /// Tiền phải có sẵn trong ví cho dịch vụ tính theo giờ.
    pub wallet_required: Decimal,
}
/// Kiểm và tính giá các tuỳ chọn khách gửi lên; trả (tiền cộng thêm, giá trị sạch, mô tả).
pub async fn os_choices(c: &mut PgConnection) -> Res<Vec<Value>> {
    let v: Value = sqlx::query_scalar("SELECT coalesce(json_agg(json_build_object('value',name,'label',initcap(replace(family,'-',' '))||' '||version,'family',family) ORDER BY family,version DESC),'[]')::jsonb FROM os_templates WHERE enabled").fetch_one(c).await?;
    Ok(v.as_array().cloned().unwrap_or_default())
}
pub async fn options(c: &mut PgConnection, defs: &Value, given: &Value, cur: &Cur, cycle: &str) -> Res<(Decimal, Value, Vec<String>)> {
    let mut add = Decimal::ZERO;
    let (mut clean, mut desc) = (json!({}), vec![]);
    for d in defs.as_array().unwrap_or(&vec![]) {
        let key = htc_modules::val_str(&d["key"]);
        let label = htc_modules::val_str(&d["label"]);
        let mut v = htc_modules::val_str(&given[&key]);
        if v.is_empty() { v = htc_modules::val_str(&d["default"]); }
        match d["type"].as_str().unwrap_or("text") {
            "select" | "os" | "region" => {
                let mut own = d["choices"].as_array().cloned().unwrap_or_default();
                // Tuỳ chọn hệ điều hành để trống danh sách nghĩa là lấy từ thư viện hệ điều hành.
                if own.is_empty() && d["type"] == "os" { own = os_choices(c).await?; }
                let ch = &own;
                if v.is_empty() { v = ch.first().map(|x| htc_modules::val_str(&x["value"])).unwrap_or_default(); }
                let x = ch.iter().find(|x| htc_modules::val_str(&x["value"]) == v).ok_or_else(|| bad(format!("{label}: lựa chọn không hợp lệ")))?;
                if !x["pricing"].is_null() { add += Box::pin(lookup(c, &x["pricing"], cur, cycle)).await?.map(|p| p.0).unwrap_or_default(); }
                desc.push(format!("{label}: {}", htc_modules::val_str(&x["label"])));
            }
            "qty" => {
                let n: i64 = if v.is_empty() { d["min"].as_i64().unwrap_or(0) } else { v.parse().map_err(|_| bad(format!("{label}: phải là số nguyên")))? };
                let (lo, hi, step) = (d["min"].as_i64().unwrap_or(0), d["max"].as_i64().unwrap_or(1_000_000), d["step"].as_i64().unwrap_or(1).max(1));
                if n < lo || n > hi || (n - lo) % step != 0 { return Err(bad(format!("{label}: phải từ {lo} đến {hi}, bước {step}"))); }
                let free = d["included"].as_i64().unwrap_or(0);
                if !d["pricing"].is_null() { add += Box::pin(lookup(c, &d["pricing"], cur, cycle)).await?.map(|p| p.0).unwrap_or_default() * Decimal::from((n - free).max(0)); }
                v = n.to_string();
                desc.push(format!("{label}: {n}"));
            }
            _ => {
                if v.len() > 4000 { return Err(bad(format!("{label}: quá dài"))); }
                if v.is_empty() && d["required"] == json!(true) { return Err(bad(format!("thiếu {label}"))); }
            }
        }
        if !v.is_empty() { clean[&key] = json!(v); }
    }
    Ok((add, clean, desc))
}
pub async fn tax_for(c: &mut PgConnection, client_id: Option<i64>, country: &str) -> Res<(String, Decimal)> {
    let (mut country, mut state) = (country.to_string(), String::new());
    if let Some(id) = client_id {
        let r = sqlx::query("SELECT c.country,coalesce(c.state,''),coalesce(g.tax_exempt,false) FROM clients c LEFT JOIN client_groups g ON g.id=c.group_id WHERE c.id=$1").bind(id).fetch_one(&mut *c).await?;
        if r.get::<bool, _>(2) { return Ok((String::new(), Decimal::ZERO)); }
        country = r.get(0);
        state = r.get(1);
    }
    let r = sqlx::query("SELECT name,rate FROM taxes WHERE enabled AND (country IS NULL OR country=$1) AND (state IS NULL OR state=$2) ORDER BY (state IS NOT NULL) DESC,(country IS NOT NULL) DESC LIMIT 1").bind(country).bind(state).fetch_optional(c).await?;
    Ok(r.map(|r| (r.get(0), r.get(1))).unwrap_or_default())
}
pub struct Buyer { pub client_id: Option<i64>, pub reseller_id: Option<i64>, pub currency: Cur, pub group_discount: Decimal }
pub async fn buyer(c: &mut PgConnection, client_id: Option<i64>, reseller_id: Option<i64>, currency: Option<&str>) -> Res<Buyer> {
    if let Some(id) = client_id {
        let r = sqlx::query("SELECT c.currency,c.reseller_id,coalesce(g.discount_percent,0) FROM clients c LEFT JOIN client_groups g ON g.id=c.group_id WHERE c.id=$1").bind(id).fetch_one(&mut *c).await?;
        let cur = currency_of(c, &r.get::<String, _>(0)).await?;
        return Ok(Buyer { client_id, reseller_id: r.get(1), currency: cur, group_discount: r.get(2) });
    }
    let code = match currency { Some(x) => x.to_string(), None => sqlx::query_scalar("SELECT code FROM currencies WHERE is_default").fetch_one(&mut *c).await? };
    Ok(Buyer { client_id, reseller_id, currency: currency_of(c, &code).await?, group_discount: Decimal::ZERO })
}
use currency as currency_of;

/// Giá bán và giá sỉ của một sản phẩm cho người mua này.
pub async fn product_price(c: &mut PgConnection, b: &Buyer, product_id: i64, pricing: &Value, cycle: &str) -> Res<Option<(Decimal, Decimal, Option<Decimal>)>> {
    let Some((base, setup)) = lookup(c, pricing, &b.currency, cycle).await? else { return Ok(None) };
    let Some(rid) = b.reseller_id else { return Ok(Some((base, setup, None))) };
    let r = sqlx::query("SELECT r.discount_percent, p.pricing, coalesce(p.hidden,false) FROM resellers r LEFT JOIN reseller_prices p ON p.reseller_id=r.id AND p.product_id=$2 WHERE r.id=$1 AND r.status='active'").bind(rid).bind(product_id).fetch_optional(&mut *c).await?.ok_or_else(|| bad("đại lý đang tạm ngưng"))?;
    if r.get::<bool, _>(2) { return Ok(None); }
    let floor = base * (Decimal::ONE - r.get::<Decimal, _>(0) / Decimal::from(100));
    let retail = match r.get::<Option<Value>, _>(1) { Some(p) => lookup(c, &p, &b.currency, cycle).await?.map(|x| x.0).unwrap_or(base), None => base };
    // Giá bán lẻ không bao giờ thấp hơn giá sỉ.
    Ok(Some((retail.max(floor), setup, Some(floor))))
}
pub fn pct(a: Decimal, p: Decimal) -> Decimal { a * p / Decimal::from(100) }

pub async fn quote(app: &App, c: &mut PgConnection, b: &Buyer, items: &[Value], promo: Option<&str>) -> Res<Quote> {
    if items.is_empty() || items.len() > 50 { return Err(bad("giỏ hàng trống hoặc quá nhiều dòng")); }
    let cur = &b.currency;
    let bill = app.setting("billing").await?;
    let hours = Decimal::from(bill["hourly_min_hours"].as_i64().unwrap_or(24));
    let promo_row = match promo.map(|p| p.trim()).filter(|p| !p.is_empty()) {
        None => None,
        Some(p) => {
            let r = sqlx::query("SELECT id,type,value,currency,cycles,product_ids,recurring,new_clients_only FROM promotions WHERE upper(code)=upper($1) AND enabled AND (starts_at IS NULL OR starts_at<=now()) AND (ends_at IS NULL OR ends_at>now()) AND (max_uses IS NULL OR uses<max_uses)").bind(p).fetch_optional(&mut *c).await?.ok_or_else(|| bad("mã giảm giá không đúng hoặc đã hết hạn"))?;
            if r.get::<bool, _>("new_clients_only") {
                if let Some(id) = b.client_id { if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM orders WHERE client_id=$1 AND status<>'cancelled'").bind(id).fetch_one(&mut *c).await? > 0 { return Err(bad("mã giảm giá chỉ dành cho khách mới")); } }
            }
            Some(r)
        }
    };
    let ids: Vec<i64> = items.iter().filter_map(|i| i["product_id"].as_i64()).collect();
    let bundles = sqlx::query("SELECT product_ids,discount_percent FROM bundles WHERE enabled AND product_ids <@ $1 AND cardinality(product_ids)>0 ORDER BY discount_percent DESC").bind(&ids).fetch_all(&mut *c).await?;
    let (mut lines, mut wallet): (Vec<Line>, Decimal) = (vec![], Decimal::ZERO);
    let mut fixed_left = promo_row.as_ref().filter(|r| r.get::<String, _>("type") == "fixed").map(|r| r.get::<Decimal, _>("value"));
    if let (Some(r), Some(_)) = (&promo_row, fixed_left) { if r.get::<Option<String>, _>("currency").is_some_and(|x| x != cur.code) { return Err(bad("mã giảm giá không dùng cho tiền tệ này")); } }
    for (idx, it) in items.iter().enumerate() {
        if let Some(name) = it["domain_name"].as_str() {
            let name = name.trim().to_lowercase();
            if !htc_modules::registrar::valid_domain(&name) { return Err(bad(format!("tên miền không hợp lệ: {name}"))); }
            let (_, tld) = htc_modules::registrar::split_domain(&name);
            let action = it["action"].as_str().unwrap_or("register");
            if !matches!(action, "register" | "transfer") { return Err(bad("thao tác tên miền không hợp lệ")); }
            let t = sqlx::query("SELECT pricing,min_years,max_years FROM tlds WHERE tld=$1 AND enabled").bind(&tld).fetch_optional(&mut *c).await?.ok_or_else(|| bad(format!("chưa hỗ trợ đuôi .{tld}")))?;
            let years = if action == "transfer" { 1 } else { it["years"].as_i64().unwrap_or(1) };
            if years < t.get::<i32, _>(1) as i64 || years > t.get::<i32, _>(2) as i64 { return Err(bad(format!("số năm không hợp lệ cho .{tld}"))); }
            let p: Value = t.get(0);
            let first = domain_price(c, &p, cur, action).await?.ok_or_else(|| bad(format!(".{tld} chưa có giá")))?;
            let renew = domain_price(c, &p, cur, "renew").await?.unwrap_or(first);
            let amount = cur.round(first + renew * Decimal::from(years - 1));
            lines.push(Line { kind: "domain".into(), description: format!("{} {name} ({years} năm)", if action == "register" { "Đăng ký" } else { "Chuyển về" }), qty: Decimal::ONE, unit_price: amount, amount, discount: Decimal::ZERO, setup: Decimal::ZERO, recurring: cur.round(renew), taxable: true,
                meta: json!({"index": idx, "domain": name, "tld": tld, "action": action, "years": years, "epp": it["epp"], "privacy": it["privacy"] == json!(true)}) });
            continue;
        }
        let pid = it["product_id"].as_i64().ok_or_else(|| bad("thiếu product_id"))?;
        let p = sqlx::query("SELECT name,pricing,options,taxable,requires_domain,stock,reseller_visible,max_per_client FROM products WHERE id=$1 AND NOT archived").bind(pid).fetch_optional(&mut *c).await?.ok_or_else(|| bad("sản phẩm không còn bán"))?;
        if b.reseller_id.is_some() && !p.get::<bool, _>("reseller_visible") { return Err(bad("sản phẩm không còn bán")); }
        let name: String = p.get("name");
        let same = ids.iter().filter(|x| **x == pid).count() as i32;
        if p.get::<Option<i32>, _>("stock").is_some_and(|s| s < same) { return Err(conflict(format!("{name}: đã hết hàng"))); }
        if let (Some(m), Some(id)) = (p.get::<Option<i32>, _>("max_per_client"), b.client_id) {
            let n: i64 = sqlx::query_scalar("SELECT count(*) FROM services WHERE client_id=$1 AND product_id=$2 AND status NOT IN ('terminated','cancelled')").bind(id).bind(pid).fetch_one(&mut *c).await?;
            if n + same as i64 > m as i64 { return Err(bad(format!("{name}: mỗi khách chỉ mua tối đa {m}"))); }
        }
        let cycle = it["cycle"].as_str().unwrap_or("monthly");
        let domain = it["domain"].as_str().unwrap_or("").trim().to_lowercase();
        if (p.get::<bool, _>("requires_domain") || !domain.is_empty()) && !htc_modules::registrar::valid_domain(&domain) { return Err(bad(format!("{name}: cần tên miền hợp lệ"))); }
        let (price, setup, floor) = product_price(c, b, pid, &p.get("pricing"), cycle).await?.ok_or_else(|| bad(format!("{name}: không bán theo chu kỳ này")))?;
        let (extra, opts, desc) = options(c, &p.get("options"), &it["options"], cur, cycle).await?;
        let hourly = cycle == "hourly";
        let gross = if hourly { (price + extra).round_dp(6) } else { cur.round(price + extra) };
        // Giảm theo nhóm khách và combo áp cho mọi kỳ; mã giảm giá chỉ lặp lại khi được bật.
        let bundle = bundles.iter().filter(|r| r.get::<Vec<i64>, _>(0).contains(&pid)).map(|r| r.get::<Decimal, _>(1)).max().unwrap_or_default();
        let lasting = gross - pct(gross, b.group_discount.max(bundle));
        let mut first = lasting;
        let mut recurring = lasting;
        if let Some(r) = &promo_row {
            let (cy, ps): (Vec<String>, Vec<i64>) = (r.get("cycles"), r.get("product_ids"));
            if (cy.is_empty() || cy.iter().any(|x| x == cycle)) && (ps.is_empty() || ps.contains(&pid)) {
                let off = match fixed_left.as_mut() { Some(l) if !hourly => { let o = (*l).min(first); *l -= o; o } Some(_) => Decimal::ZERO, None => pct(first, r.get("value")).min(first) };
                first -= off;
                if r.get::<bool, _>("recurring") { recurring -= off; }
            }
        }
        let floor_total = floor.map(|f| f + extra);
        if let Some(f) = floor_total { recurring = recurring.max(f); }
        let setup = cur.round(setup);
        let (amount, disc) = if hourly { wallet += recurring.max(Decimal::ZERO) * hours; (setup, Decimal::ZERO) } else { (cur.round(first) + setup, gross - cur.round(first)) };
        let label = if desc.is_empty() { name.clone() } else { format!("{name} — {}", desc.join(", ")) };
        lines.push(Line { kind: "service".into(), description: if domain.is_empty() { label } else { format!("{label} ({domain})") }, qty: Decimal::ONE, unit_price: if hourly { gross } else { gross + setup }, amount, discount: disc, setup, recurring: if hourly { recurring.round_dp(6) } else { cur.round(recurring) }, taxable: p.get("taxable"),
            meta: json!({"index": idx, "product_id": pid, "name": name, "cycle": cycle, "options": opts, "domain": domain, "hostname": it["hostname"], "ssh_key_ids": it["ssh_key_ids"], "wholesale": floor_total}) });
        for aid in it["addons"].as_array().unwrap_or(&vec![]) {
            let a = sqlx::query("SELECT name,pricing FROM addons WHERE id=$1 AND enabled AND $2=ANY(product_ids)").bind(aid.as_i64()).bind(pid).fetch_optional(&mut *c).await?.ok_or_else(|| bad("dịch vụ cộng thêm không hợp lệ"))?;
            let an: String = a.get(0);
            if hourly { return Err(bad(format!("{an}: không bán kèm dịch vụ theo giờ"))); }
            let (ap, aset) = lookup(c, &a.get(1), cur, cycle).await?.ok_or_else(|| bad(format!("{an}: không bán theo chu kỳ này")))?;
            let amount = cur.round(ap) + cur.round(aset);
            lines.push(Line { kind: "addon".into(), description: format!("{an} (kèm {name})"), qty: Decimal::ONE, unit_price: amount, amount, discount: Decimal::ZERO, setup: cur.round(aset), recurring: cur.round(ap), taxable: p.get("taxable"), meta: json!({"index": idx, "product_id": pid, "addon_id": aid, "name": an, "cycle": cycle}) });
        }
    }
    let (tax_name, tax_rate) = tax_for(c, b.client_id, "VN").await?;
    let (subtotal, tax, total) = totals(&lines.iter().map(|l| (l.amount, l.taxable)).collect::<Vec<_>>(), tax_rate, bill["tax_inclusive"] == json!(true), cur);
    Ok(Quote { currency: cur.code.clone(), discount: lines.iter().map(|l| l.discount).sum(), lines, subtotal, tax_name, tax_rate, tax, total, promo_id: promo_row.map(|r| r.get("id")), wallet_required: cur.round(wallet + if bill["tax_inclusive"] == json!(true) { Decimal::ZERO } else { pct(wallet, tax_rate) }) })
}
/// (tạm tính, thuế, tổng). Khi giá đã gồm thuế thì tách thuế ra khỏi tổng.
pub fn totals(items: &[(Decimal, bool)], rate: Decimal, inclusive: bool, cur: &Cur) -> (Decimal, Decimal, Decimal) {
    let sum: Decimal = items.iter().map(|i| i.0).sum();
    let base: Decimal = items.iter().filter(|i| i.1).map(|i| i.0).sum();
    if inclusive {
        let tax = cur.round(base * rate / (Decimal::from(100) + rate));
        (sum - tax, tax, sum)
    } else {
        let tax = cur.round(pct(base, rate));
        (sum, tax, sum + tax)
    }
}
/// `{"VND":{"register":"..","renew":"..","transfer":".."}}`
pub async fn domain_price(c: &mut PgConnection, p: &Value, cur: &Cur, action: &str) -> Res<Option<Decimal>> {
    if let Some(v) = p[&cur.code].get(action) { return Ok(Some(num(v))); }
    let def: String = sqlx::query_scalar("SELECT code FROM currencies WHERE is_default").fetch_one(c).await?;
    Ok(p[&def].get(action).map(|v| cur.round(num(v) * cur.rate)))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn cur(d: u32) -> Cur { Cur { code: "X".into(), rate: Decimal::ONE, decimals: d, prefix: "".into(), suffix: "₫".into() } }
    fn d(s: &str) -> Decimal { s.parse().unwrap() }
    #[test]
    fn money_math() {
        assert_eq!(cur(0).fmt(d("1234567.5")), "1.234.568₫");
        assert_eq!(cur(2).fmt(d("-1234.5")), "-1.234,50₫");
        assert_eq!(totals(&[(d("100000"), true), (d("50000"), false)], d("10"), false, &cur(0)), (d("150000"), d("10000"), d("160000")));
        assert_eq!(totals(&[(d("110000"), true)], d("10"), true, &cur(0)), (d("100000"), d("10000"), d("110000")));
    }
    #[test]
    fn month_end_is_kept_valid() {
        let t: DateTime<Utc> = "2027-01-31T00:00:00Z".parse().unwrap();
        assert_eq!(next_due(t, "monthly").unwrap().to_rfc3339(), "2027-02-28T00:00:00+00:00");
        assert!(next_due(t, "hourly").is_none());
    }
    #[test]
    fn rejects_bad_pricing() {
        assert!(validate(&json!({"VND": {"monthly": {"price": "-1"}}})).is_err());
        assert!(validate(&json!({"VND": {"weekly": {"price": "1"}}})).is_err());
        assert!(validate(&json!({"VND": {"monthly": {"price": "100", "setup": ""}}})).is_ok());
    }
}
