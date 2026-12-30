use super::*;
use crate::{auth::{self, Ip}, billing::price};
use axum::{extract::{Path, Query}, http::HeaderMap};
use sqlx::Row;
use std::collections::HashMap;

pub fn api() -> Api {
    Api::new().get("/config", "Thương hiệu, tính năng, tiền tệ", config).get("/catalog", "Danh mục sản phẩm và giá", catalog).post("/quote", "Tính giá giỏ hàng", quote)
        .get("/domains/check", "Tra tên miền còn trống", check_domain).get("/tlds", "Bảng giá tên miền", tlds).get("/kb", "Kho kiến thức", kb).get("/kb/{slug}", "Một bài viết", article)
        .get("/announcements", "Thông báo", announcements).get("/status", "Tình trạng hệ thống", status).get("/downloads", "Tệp tải về", downloads).get("/ai-models", "Mô hình AI và giá", ai_models)
        .post("/affiliate/{code}", "Ghi nhận lượt giới thiệu", affiliate).get("/pages/{slug}", "Điều khoản, quyền riêng tư, hoàn tiền, SLA", super::extra::page).get("/tls-ask", "Caddy hỏi có được xin chứng chỉ cho tên miền không", tls_ask).get("/pay-form/{token}", "Trang chuyển sang cổng thanh toán", super::pay::form).post("/contact", "Gửi câu hỏi trước bán hàng", contact)
}
/// Đại lý xác định theo tên miền mà trình duyệt đang mở (Origin), không theo tham số khách tự gửi.
pub async fn reseller(app: &App, h: &HeaderMap) -> Res<Option<Value>> {
    let host = h.get("origin").or(h.get("host")).and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("https://").trim_start_matches("http://").split(':').next().unwrap_or("").to_lowercase();
    Ok(sqlx::query_scalar("SELECT row_to_json(x)::jsonb FROM (SELECT id,name,domain,logo_url,primary_color,support_email FROM resellers WHERE lower(domain)=$1 AND status='active') x").bind(host).fetch_optional(&app.db).await?)
}
pub async fn feature(app: &App, k: &str) -> Res<()> { if app.setting("features").await?[k] == json!(false) { Err(forbidden("chức năng này đang tắt")) } else { Ok(()) } }
async fn config(State(app): State<App>, h: HeaderMap) -> Res {
    let c = app.setting("company").await?;
    let mut brand = json!({"name": c["name"], "logo_url": c["logo_url"], "primary_color": c["primary_color"], "email": c["email"], "phone": c["phone"], "address": c["address"], "tax_id": c["tax_id"], "terms_url": c["terms_url"], "privacy_url": c["privacy_url"], "telegram": c["telegram"], "zalo": c["zalo"], "messenger": c["messenger"]});
    let pages = app.setting("pages").await?;
    brand["pages"] = json!(pages.as_object().into_iter().flatten().filter(|(_, v)| v.as_str().is_some_and(|x| !x.trim().is_empty())).map(|(k, _)| k).collect::<Vec<_>>());
    if let Some(r) = reseller(&app, &h).await? { brand = json!({"name": r["name"], "logo_url": r["logo_url"], "primary_color": r["primary_color"], "email": r["support_email"], "reseller": true}); }
    let o = app.setting("oauth").await?;
    Ok(Json(json!({"version": env!("CARGO_PKG_VERSION"), "demo": app.cfg.demo, "brand": brand, "features": app.setting("features").await?, "currencies": rows!(&app.db, "SELECT code,name,rate,decimals,prefix,suffix,is_default FROM currencies WHERE enabled ORDER BY is_default DESC,code"),
        "login": {"google": o["google"]["client_id"].is_string(), "github": o["github"]["client_id"].is_string(), "oidc": if o["oidc"]["client_id"].is_string() { o["oidc"]["name"].clone() } else { Value::Null }}, "tax": rows!(&app.db, "SELECT name,country,state,rate FROM taxes WHERE enabled")})))
}
pub fn fill_os(opts: &mut Value, tpl: &Value) { for o in opts.as_array_mut().into_iter().flatten() { if o["type"] == "os" && !o["choices"].as_array().is_some_and(|a| !a.is_empty()) { o["choices"] = tpl.clone(); } } }
async fn catalog(State(app): State<App>, h: HeaderMap) -> Res {
    let mut c = app.db.acquire().await?;
    let res = reseller(&app, &h).await?;
    let b = price::buyer(&mut c, None, res.as_ref().and_then(|r| r["id"].as_i64()), None).await?;
    let mut out = rows!(&mut *c, "SELECT g.id,g.name,g.slug,g.description,g.icon,(SELECT coalesce(json_agg(p ORDER BY p.sort,p.id),'[]') FROM (SELECT id,name,slug,type,description,features,pricing,options,metered,stock,requires_domain,sort,CASE WHEN module='ai_plan' THEN module_config END ai_plan FROM products WHERE group_id=g.id AND NOT hidden AND NOT archived AND ($1 IS FALSE OR reseller_visible)) p) products FROM product_groups g WHERE NOT hidden ORDER BY sort,id", res.is_some());
    let tpl = json!(price::os_choices(&mut c).await?);
    let adds = rows!(&mut *c, "SELECT id,name,description,pricing,product_ids FROM addons WHERE enabled ORDER BY id");
    for g in out.as_array_mut().unwrap() {
        for p in g["products"].as_array_mut().unwrap() {
            if b.reseller_id.is_some() {
                // Khách của đại lý chỉ thấy giá bán lẻ của đại lý, không thấy giá gốc.
                let src = p["pricing"].clone();
                let mut np = json!({});
                for cy in src[&b.currency.code].as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default() {
                    if let Some((r, st, _)) = price::product_price(&mut c, &b, p["id"].as_i64().unwrap(), &src, &cy).await? { np[&b.currency.code][&cy] = json!({"price": r, "setup": st}); }
                }
                p["pricing"] = np;
            }
            fill_os(&mut p["options"], &tpl);
        }
        if b.reseller_id.is_some() { g["products"].as_array_mut().unwrap().retain(|p| p["pricing"].as_object().is_some_and(|o| !o.is_empty())); }
    }
    Ok(Json(json!({"groups": out, "addons": adds, "bundles": rows!(&mut *c, "SELECT id,name,description,product_ids,discount_percent FROM bundles WHERE enabled")})))
}
async fn quote(State(app): State<App>, h: HeaderMap, Json(b): Json<Value>) -> Res {
    let who = match auth::bearer(&h) { Some(t) => sqlx::query_scalar::<_, i64>("SELECT subject_id FROM sessions WHERE token_hash=$1 AND kind='client' AND expires_at>now()").bind(crate::crypto::sha(&t)).fetch_optional(&app.db).await?, None => None };
    let mut c = app.db.acquire().await?;
    let res = reseller(&app, &h).await?.and_then(|r| r["id"].as_i64());
    let buyer = price::buyer(&mut c, who, res, b["currency"].as_str()).await?;
    let mut q = json!(price::quote(&app, &mut c, &buyer, b["items"].as_array().map(|a| a.as_slice()).unwrap_or(&[]), b["promo"].as_str()).await?);
    for l in q["lines"].as_array_mut().unwrap() { if let Some(m) = l["meta"].as_object_mut() { m.remove("wholesale"); m.remove("epp"); } }
    Ok(Json(q))
}
async fn tlds(State(app): State<App>) -> Res { Ok(Json(rows!(&app.db, "SELECT tld,pricing,min_years,max_years,category,featured FROM tlds WHERE enabled ORDER BY featured DESC,sort,tld"))) }
/// Kiểm tra qua nhà đăng ký; nhà đăng ký không hỗ trợ thì hỏi RDAP công khai.
pub async fn available(app: &App, name: &str) -> Res<Option<bool>> {
    let (_, tld) = htc_modules::registrar::split_domain(name);
    if let Some(r) = sqlx::query("SELECT r.* FROM tlds t JOIN registrars r ON r.id=t.registrar_id WHERE t.tld=$1 AND r.enabled").bind(&tld).fetch_optional(&app.db).await? {
        if let Some(m) = app.reg.registrars.get(&r.get::<String, _>("module")).filter(|m| m.meta().supports("check")) {
            let rc = htc_modules::registrar::RegistrarCtx { hostname: r.get("hostname"), username: r.get("username"), secret: app.vault.open_opt(r.get::<Option<&str>, _>("secret_enc"))?, config: r.get("config") };
            let d = htc_modules::registrar::DomainCtx { name: name.into(), years: 1, ..Default::default() };
            match m.call(&rc, &d, "check", &json!({})).await { Ok(o) if o.available.is_some() => return Ok(o.available), Err(e) => tracing::warn!("check {name}: {e}"), _ => {} }
        }
    }
    Ok(match app.http.get(format!("https://rdap.org/domain/{name}")).timeout(std::time::Duration::from_secs(8)).send().await { Ok(r) if r.status().as_u16() == 404 => Some(true), Ok(r) if r.status().is_success() => Some(false), _ => None })
}
async fn check_domain(State(app): State<App>, Ip(ip): Ip, Query(q): Query<HashMap<String, String>>) -> Res {
    feature(&app, "domains").await?;
    auth::throttle(&app, &format!("domcheck:{ip}"), 60, 5).await?;
    let raw = q.get("q").map(|s| s.trim().to_lowercase().replace(' ', "")).unwrap_or_default();
    let raw = url::Host::parse(&raw).map(|h| h.to_string()).unwrap_or(raw);
    let all: Vec<(String, Value)> = sqlx::query_as("SELECT tld,pricing FROM tlds WHERE enabled ORDER BY featured DESC,sort,tld").fetch_all(&app.db).await?;
    let (sld, tld) = htc_modules::registrar::split_domain(&raw);
    let mut names: Vec<(String, Value)> = vec![];
    if let Some(t) = all.iter().find(|t| t.0 == tld) { names.push((raw.clone(), t.1.clone())); }
    for t in &all { if names.len() < 8 && t.0 != tld { names.push((format!("{sld}.{}", t.0), t.1.clone())); } }
    names.retain(|n| htc_modules::registrar::valid_domain(&n.0));
    if names.is_empty() { return Err(bad("tên miền không hợp lệ")); }
    let res = futures_util::future::join_all(names.iter().map(|(n, _)| available(&app, n))).await;
    let mut out = vec![];
    for ((n, p), a) in names.into_iter().zip(res) { out.push(json!({"name": n, "available": a?, "pricing": p})); }
    Ok(Json(json!(out)))
}
async fn kb(State(app): State<App>, Query(q): Query<HashMap<String, String>>) -> Res {
    Ok(Json(rows!(&app.db, "SELECT title,slug,category,left(body,200) excerpt,views FROM kb_articles WHERE published AND ($1='' OR title ILIKE '%'||$1||'%' OR body ILIKE '%'||$1||'%') ORDER BY category,views DESC LIMIT 200", q.get("q").cloned().unwrap_or_default())))
}
async fn article(State(app): State<App>, Path(slug): Path<String>) -> Res {
    exec!(&app.db, "UPDATE kb_articles SET views=views+1 WHERE slug=$1 AND published", &slug);
    Ok(Json(row!(&app.db, "SELECT title,slug,category,body,views,created_at FROM kb_articles WHERE slug=$1 AND published", &slug)))
}
async fn announcements(State(app): State<App>) -> Res { Ok(Json(rows!(&app.db, "SELECT id,title,body,published_at FROM announcements WHERE published AND published_at<=now() ORDER BY published_at DESC LIMIT 50"))) }
async fn status(State(app): State<App>) -> Res {
    Ok(Json(json!({"incidents": rows!(&app.db, "SELECT i.id,i.title,i.body,i.severity,i.status,i.starts_at,i.resolved_at,s.location FROM incidents i LEFT JOIN servers s ON s.id=i.server_id WHERE i.resolved_at IS NULL OR i.resolved_at>now()-interval '90 days' ORDER BY i.starts_at DESC LIMIT 100"),
        "locations": rows!(&app.db, "SELECT coalesce(location,'Khác') AS name,count(*) total,count(*) FILTER (WHERE status='down') down FROM servers WHERE enabled GROUP BY 1 ORDER BY 1")})))
}
async fn downloads(State(app): State<App>) -> Res { Ok(Json(rows!(&app.db, "SELECT id,title,category,url,description FROM downloads WHERE NOT clients_only AND cardinality(product_ids)=0 ORDER BY category,title"))) }
async fn ai_models(State(app): State<App>) -> Res { Ok(Json(rows!(&app.db, "SELECT m.name,coalesce(m.label,m.name) label,m.description,m.context_tokens,m.currency,m.price_in,coalesce(m.price_cached,m.price_in) price_cached,m.price_out,m.max_output,m.pay_as_you_go,m.weight_in,m.weight_cached,m.weight_out,p.formats FROM ai_models m JOIN ai_providers p ON p.id=m.provider_id WHERE m.enabled AND p.enabled ORDER BY m.sort,m.name"))) }
async fn affiliate(State(app): State<App>, Ip(ip): Ip, Path(code): Path<String>) -> Res {
    auth::throttle(&app, &format!("aff:{code}:{ip}"), 1, 1440).await.ok();
    exec!(&app.db, "UPDATE affiliates SET clicks=clicks+1 WHERE code=$1 AND enabled", code);
    ok()
}
async fn contact(State(app): State<App>, Ip(ip): Ip, Json(b): Json<Value>) -> Res {
    auth::throttle(&app, &format!("contact:{ip}"), 5, 60).await?;
    let (email, subj, body) = (need(&b, "email")?, need(&b, "subject")?, need(&b, "body")?);
    if !email.contains('@') || body.len() > 20_000 || subj.chars().count() > 200 { return Err(bad("nội dung không hợp lệ")); }
    let mut tx = app.db.begin().await?;
    let r = sqlx::query("INSERT INTO tickets(number,email,department_id,subject) SELECT nextval('ticket_number_seq')::text,$1,id,$2 FROM departments WHERE NOT hidden ORDER BY (name='Kinh doanh') DESC,sort LIMIT 1 RETURNING id,number").bind(&email).bind(&subj).fetch_one(&mut *tx).await?;
    exec!(&mut *tx, "INSERT INTO ticket_messages(ticket_id,author_kind,author_name,body) VALUES($1,'guest',$2,$3)", r.get::<i64, _>(0), &email, &body);
    crate::events::emit(&mut tx, "ticket.created", None, json!({"ticket_id": r.get::<i64, _>(0), "number": r.get::<String, _>(1), "subject": subj})).await?;
    tx.commit().await?;
    ok()
}

/// Chỉ cho xin chứng chỉ với tên miền của đại lý đang hoạt động, tránh bị lợi dụng để tiêu hết hạn mức cấp chứng chỉ.
async fn tls_ask(State(app): State<App>, axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Res {
    let d = q.get("domain").map(|x| x.to_lowercase()).unwrap_or_default();
    let ok: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM resellers WHERE lower(domain)=$1)").bind(&d).fetch_one(&app.db).await?;
    if ok { Ok(Json(json!({"ok": true}))) } else { Err(not_found("tên miền chưa được khai báo")) }
}
