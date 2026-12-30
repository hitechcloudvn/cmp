//! Cấu hình dưới dạng mã (YAML) và nhập dữ liệu từ WHMCS/HostBill.
use super::*;
use crate::{auth::Staff, billing::price};
use axum::extract::Path;
use sqlx::Row;
use std::collections::HashMap;

/// (bảng, cột khoá tự nhiên, các cột, các cột tham chiếu: cột -> bảng). Không bao giờ xuất bí mật.
type Spec = (&'static str, &'static str, &'static [&'static str], &'static [(&'static str, &'static str)]);
const SPECS: &[Spec] = &[
    ("currencies", "code", &["name", "rate", "decimals", "prefix", "suffix", "enabled"], &[]),
    ("client_groups", "name", &["discount_percent", "tax_exempt", "no_suspend", "color"], &[]),
    ("server_groups", "name", &["strategy"], &[]),
    ("servers", "name", &["module", "hostname", "port", "username", "verify_tls", "ca_pem", "config", "location", "max_accounts", "nameservers", "enabled"], &[("group_id", "server_groups")]),
    ("product_groups", "slug", &["name", "description", "icon", "sort", "hidden"], &[]),
    ("products", "slug", &["name", "type", "description", "features", "module", "module_config", "pricing", "options", "metered", "stock", "hidden", "archived", "auto_setup", "requires_domain", "taxable", "max_per_client", "quota", "reseller_visible", "sort"], &[("group_id", "product_groups"), ("server_group_id", "server_groups")]),
    ("registrars", "name", &["module", "username", "hostname", "config", "enabled"], &[]),
    ("tlds", "tld", &["pricing", "min_years", "max_years", "category", "featured", "enabled", "sort"], &[("registrar_id", "registrars")]),
    ("os_templates", "name", &["family", "version", "arch", "image_url", "sha256", "min_disk_gb", "refs", "enabled"], &[]),
    ("departments", "name", &["email", "description", "sla_minutes", "hidden", "sort"], &[]),
    ("canned_responses", "title", &["body"], &[]),
    ("kb_articles", "slug", &["title", "category", "body", "published"], &[]),
    ("taxes", "name", &["country", "state", "rate", "enabled"], &[]),
];
const SETS: &[&str] = &["company", "billing", "orders", "features", "affiliate", "automation", "quotas", "limits"];
fn key_of(t: &str) -> &'static str { SPECS.iter().find(|s| s.0 == t).map(|s| s.1).unwrap_or("name") }
pub async fn dump(app: &App) -> Res<Value> {
    let mut out = json!({"version": 1});
    for (t, k, cols, refs) in SPECS {
        let mut sel: Vec<String> = std::iter::once(*k).chain(cols.iter().copied()).map(|c| format!("'{c}',t.\"{c}\"")).collect();
        for (c, rt) in *refs { sel.push(format!("'{}',(SELECT x.{} FROM {rt} x WHERE x.id=t.{c})", c.trim_end_matches("_id"), key_of(rt))); }
        if *t == "products" { sel.push("'upgrade_to',(SELECT coalesce(jsonb_agg(x.slug ORDER BY x.slug),'[]') FROM products x WHERE x.id=ANY(t.upgrade_to))".into()); }
        out[t] = crate::crud::mask(sqlx::query_scalar(&format!("SELECT coalesce(jsonb_agg(jsonb_strip_nulls(jsonb_build_object({})) ORDER BY t.\"{k}\"),'[]') FROM {t} t", sel.join(","))).fetch_one(&app.db).await?);
    }
    for s in SETS { let v = app.setting(s).await?; if v != json!({}) { out["settings"][s] = v; } }
    Ok(out)
}
pub async fn export(State(app): State<App>, u: Staff) -> Result<impl axum::response::IntoResponse, AppError> {
    u.need("settings.read")?;
    let y = serde_yaml::to_string(&dump(&app).await?).map_err(|e| bad(e.to_string()))?;
    Ok(([("content-type", "application/yaml; charset=utf-8"), ("content-disposition", "attachment; filename=cmp-config.yaml")], y))
}
/// So với cơ sở dữ liệu rồi tạo/cập nhật. Không bao giờ xoá bản ghi vắng mặt trong tệp.
pub async fn apply(app: &App, doc: &Value, dry: bool) -> Res<Value> {
    if doc["version"] != json!(1) { return Err(bad("tệp cấu hình cần `version: 1`")); }
    let mut tx = app.db.begin().await?;
    let mut changes = vec![];
    for (t, k, cols, refs) in SPECS {
        for it in doc[*t].as_array().unwrap_or(&vec![]) {
            let key = s(it, k);
            if key.is_empty() { return Err(bad(format!("{t}: có mục thiếu `{k}`"))); }
            if !it["pricing"].is_null() && *t == "products" { price::validate(&it["pricing"]).map_err(|e| bad(format!("{t} {key}: {e}")))?; }
            let mut row = serde_json::Map::new();
            for c in *cols { if let Some(v) = it.get(*c) { if v.to_string().contains("••••") { continue; } row.insert(c.to_string(), v.clone()); } }
            for (c, rt) in *refs {
                let n = c.trim_end_matches("_id");
                if let Some(v) = it.get(n).filter(|v| !v.is_null()) {
                    let id: Option<i64> = sqlx::query_scalar(&format!("SELECT id FROM {rt} WHERE \"{}\"=$1", key_of(rt))).bind(htc_modules::val_str(v)).fetch_optional(&mut *tx).await?;
                    row.insert(c.to_string(), json!(id.ok_or_else(|| bad(format!("{t} {key}: không có {rt} `{}`", htc_modules::val_str(v))))?));
                }
            }
            if row.is_empty() { continue; }
            let names: Vec<String> = row.keys().map(|c| format!("\"{c}\"")).collect();
            let old: Option<Value> = sqlx::query_scalar(&format!("SELECT to_jsonb(t.*) FROM {t} t WHERE \"{k}\"=$1")).bind(&key).fetch_optional(&mut *tx).await?;
            match old {
                Some(_) => {
                    let set = names.iter().map(|c| format!("{c}=p.{c}")).collect::<Vec<_>>().join(",");
                    let diff = names.iter().map(|c| format!("t.{c} IS DISTINCT FROM p.{c}")).collect::<Vec<_>>().join(" OR ");
                    if sqlx::query(&format!("UPDATE {t} t SET {set} FROM jsonb_populate_record(NULL::{t},$1) p WHERE t.\"{k}\"=$2 AND ({diff})")).bind(Value::Object(row)).bind(&key).execute(&mut *tx).await?.rows_affected() > 0 { changes.push(json!({"action": "update", "table": t, "key": key})); }
                }
                None => {
                    row.insert(k.to_string(), json!(key));
                    let cols = row.keys().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(",");
                    sqlx::query(&format!("INSERT INTO {t}({cols}) SELECT {cols} FROM jsonb_populate_record(NULL::{t},$1)")).bind(Value::Object(row)).execute(&mut *tx).await?;
                    changes.push(json!({"action": "create", "table": t, "key": key}));
                }
            }
        }
    }
    for p in doc["products"].as_array().unwrap_or(&vec![]) {
        if let Some(a) = p["upgrade_to"].as_array() { exec!(&mut *tx, "UPDATE products SET upgrade_to=(SELECT coalesce(array_agg(id ORDER BY id),'{}') FROM products WHERE slug=ANY($2)) WHERE slug=$1", s(p, "slug"), a.iter().map(htc_modules::val_str).collect::<Vec<_>>()); }
    }
    for (kk, v) in doc["settings"].as_object().into_iter().flatten() {
        if !SETS.contains(&kk.as_str()) { return Err(bad(format!("không nhập được cài đặt `{kk}`"))); }
        if exec!(&mut *tx, "INSERT INTO settings(key,value) VALUES($1,$2) ON CONFLICT(key) DO UPDATE SET value=settings.value||$2,updated_at=now() WHERE NOT settings.value @> $2", kk, v) > 0 { changes.push(json!({"action": "update", "table": "settings", "key": kk})); }
    }
    if dry { tx.rollback().await?; } else { tx.commit().await?; }
    Ok(json!({"dry_run": dry, "changes": changes}))
}
pub async fn import(State(app): State<App>, u: Staff, Json(b): Json<Value>) -> Res {
    u.need("settings.write")?;
    for p in ["catalog.write", "infra.write"] { u.need(p)?; }
    let doc: Value = serde_yaml::from_str(&need(&b, "yaml")?).map_err(|e| bad(format!("YAML sai: {e}")))?;
    let dry = b["dry_run"] != json!(false);
    let r = apply(&app, &doc, dry).await?;
    if !dry { app.audit("staff", Some(u.id), "config.import", "", &u.ip, r.clone()).await; }
    Ok(Json(r))
}
/// Nhận dữ liệu JSON trích từ WHMCS hoặc HostBill (tên cột gốc) và đưa vào CMP.
/// Chạy lại nhiều lần không tạo trùng: mã cũ lưu trong `custom.legacy_id` / `data.legacy_id`.
pub async fn migrate(State(app): State<App>, u: Staff, Path(sys): Path<String>, Json(b): Json<Value>) -> Res {
    u.need("settings.write")?;
    if !["whmcs", "hostbill"].contains(&sys.as_str()) { return Err(bad("hỗ trợ whmcs hoặc hostbill")); }
    let dry = b["dry_run"] != json!(false);
    let d = &b["data"];
    let f = |v: &Value, ks: &[&str]| ks.iter().map(|k| s(v, k)).find(|x| !x.is_empty()).unwrap_or_default();
    let date = |x: &str| htc_modules::registrar::parse_time(x).filter(|t| t.timestamp() > 0);
    let map: HashMap<String, String> = b["product_map"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), htc_modules::val_str(v))).collect()).unwrap_or_default();
    let mut tx = app.db.begin().await?;
    let (mut n, mut warn) = (json!({"clients": 0, "services": 0, "domains": 0, "balances": 0}), vec![]);
    let mut ids: HashMap<String, i64> = HashMap::new();
    let bump = |n: &mut Value, k: &str| n[k] = json!(n[k].as_i64().unwrap_or(0) + 1);
    for c in d["clients"].as_array().unwrap_or(&vec![]) {
        let (old, email) = (f(c, &["id", "client_id"]), f(c, &["email"]).to_lowercase());
        if old.is_empty() || !email.contains('@') { warn.push(format!("bỏ qua khách `{old}`: thiếu mã hoặc email")); continue; }
        let r: (i64, bool) = sqlx::query_as("INSERT INTO clients(email,password_hash,first_name,last_name,company,phone,address,city,state,postcode,country,tax_id,status,created_at,custom) VALUES($1,'!',$2,$3,nullif($4,''),nullif($5,''),nullif($6,''),nullif($7,''),nullif($8,''),nullif($9,''),coalesce(nullif($10,''),'VN'),nullif($11,''),$12,coalesce($13,now()),jsonb_build_object('legacy_id',$14::text,'legacy_system',$15::text)) ON CONFLICT (coalesce(reseller_id,0),lower(email)) DO UPDATE SET custom=clients.custom||excluded.custom RETURNING id,(xmax=0)")
            .bind(&email).bind(f(c, &["firstname", "first_name"])).bind(f(c, &["lastname", "last_name"])).bind(f(c, &["companyname", "company"])).bind(f(c, &["phonenumber", "phone"])).bind(f(c, &["address1", "address"])).bind(f(c, &["city"])).bind(f(c, &["state"])).bind(f(c, &["postcode", "zip"])).bind(f(c, &["country"])).bind(f(c, &["tax_id", "vatnumber"])).bind(if f(c, &["status"]).eq_ignore_ascii_case("closed") { "closed" } else { "active" }).bind(date(&f(c, &["datecreated", "created_at"]))).bind(&old).bind(&sys).fetch_one(&mut *tx).await?;
        ids.insert(old.clone(), r.0);
        if r.1 { bump(&mut n, "clients"); }
        let bal = price::num(&json!(f(c, &["credit"])));
        if bal > rust_decimal::Decimal::ZERO {
            let cur: String = sqlx::query_scalar("SELECT currency FROM clients WHERE id=$1").bind(r.0).fetch_one(&mut *tx).await?;
            if crate::billing::ledger::post(&mut tx, &format!("migrate:{sys}:{old}"), &cur, &format!("Số dư chuyển từ {sys}"), None, &[crate::billing::ledger::e("wallet", Some(r.0), bal), crate::billing::ledger::e("migration", None, -bal)]).await? { bump(&mut n, "balances"); }
        }
    }
    for v in d["services"].as_array().unwrap_or(&vec![]) {
        let (old, cid) = (f(v, &["id", "service_id"]), ids.get(&f(v, &["userid", "client_id"])).copied());
        let Some(cid) = cid else { warn.push(format!("dịch vụ {old}: không thấy khách")); continue };
        let pk = f(v, &["packageid", "product_id"]);
        let Some(p) = sqlx::query("SELECT id,name FROM products WHERE slug=$1").bind(map.get(&pk).cloned().unwrap_or_default()).fetch_optional(&mut *tx).await? else { warn.push(format!("dịch vụ {old}: chưa ánh xạ sản phẩm `{pk}` trong product_map")); continue };
        if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM services WHERE data->>'legacy_id'=$1)").bind(format!("{sys}:{old}")).fetch_one(&mut *tx).await? { continue; }
        let cy = match f(v, &["billingcycle"]).to_lowercase().replace(['-', ' '], "").as_str() { "monthly" => "monthly", "quarterly" => "quarterly", "semiannually" => "semiannually", "annually" => "annually", "biennially" => "biennially", "triennially" => "triennially", "onetime" => "onetime", _ => "free" };
        let st = match f(v, &["domainstatus", "status"]).to_lowercase().as_str() { "active" => "active", "suspended" => "suspended", "terminated" => "terminated", "cancelled" | "canceled" => "cancelled", _ => "pending" };
        let due = date(&f(v, &["nextduedate", "next_due"]));
        if due.is_none() && !matches!(cy, "free" | "onetime") && st == "active" { warn.push(format!("dịch vụ {old}: thiếu ngày đến hạn, bỏ qua")); continue; }
        let sv: Option<i64> = sqlx::query_scalar("SELECT id FROM servers WHERE name=$1").bind(f(v, &["server", "server_name"])).fetch_optional(&mut *tx).await?;
        exec!(&mut *tx, "INSERT INTO services(client_id,product_id,server_id,name,domain,username,status,suspend_reason,cycle,currency,recurring_amount,next_due_at,ips,data,created_at,activated_at) SELECT $1,$2,$3,$4,nullif($5,''),nullif($6,''),$7,CASE WHEN $7='suspended' THEN 'staff' END,$8,currency,$9,$10,CASE WHEN $11='' THEN '{}' ELSE ARRAY[$11] END,jsonb_strip_nulls(jsonb_build_object('legacy_id',$12::text,'remote_id',nullif($13,''))),coalesce($14,now()),$14 FROM clients WHERE id=$1", cid, p.get::<i64, _>(0), sv, p.get::<String, _>(1), f(v, &["domain"]), f(v, &["username"]), st, cy, price::num(&json!(f(v, &["amount", "total"]))), due, f(v, &["dedicatedip", "ip"]).parse::<std::net::IpAddr>().map(|i| i.to_string()).unwrap_or_default(), format!("{sys}:{old}"), f(v, &["remote_id", "vmid"]), date(&f(v, &["regdate", "date_created"])));
        bump(&mut n, "services");
    }
    for v in d["domains"].as_array().unwrap_or(&vec![]) {
        let name = f(v, &["domain", "name"]).to_lowercase();
        let Some(cid) = ids.get(&f(v, &["userid", "client_id"])).copied() else { warn.push(format!("{name}: không thấy khách")); continue };
        if !htc_modules::registrar::valid_domain(&name) { warn.push(format!("{name}: tên miền không hợp lệ")); continue; }
        let exp = date(&f(v, &["expirydate", "expires"]));
        let live = f(v, &["status"]).eq_ignore_ascii_case("active");
        if exec!(&mut *tx, "INSERT INTO domains(client_id,name,tld,registrar_id,status,currency,recurring_amount,registered_at,expires_at) SELECT $1,$2,$3,(SELECT registrar_id FROM tlds WHERE tld=$3),$4,currency,$5,$6,$7 FROM clients WHERE id=$1 AND NOT EXISTS(SELECT 1 FROM domains WHERE name=$2)", cid, &name, htc_modules::registrar::split_domain(&name).1, if live { "active" } else { "expired" }, price::num(&json!(f(v, &["recurringamount", "recurring_amount"]))), date(&f(v, &["registrationdate", "date_created"])), exp) > 0 { bump(&mut n, "domains"); }
    }
    if dry { tx.rollback().await?; } else { tx.commit().await?; app.audit("staff", Some(u.id), "import", &sys, &u.ip, n.clone()).await; }
    Ok(Json(json!({"dry_run": dry, "created": n, "warnings": warn})))
}
