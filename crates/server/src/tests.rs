//! Kiểm thử tích hợp: Postgres thật (biến `DATABASE_URL`), hạ tầng và mô hình AI giả lập.
use crate::{auth, billing::{cycle, ledger}, crypto, jobs, routes, scheduler, seed, state::{App, Config}};
use axum::{body::Body, extract::State as Ax, http::{HeaderMap, Request}, routing::post, Json, Router};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

const PW: &str = "Matkhau@12345";
type Log = Arc<Mutex<Vec<Value>>>;
struct T { app: App, r: Router, log: Log }
impl T {
    async fn new(db: PgPool) -> T {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let log: Log = Default::default();
        let cfg = Config { database_url: String::new(), master_key: "k".repeat(40), bind: String::new(), api_url: "http://api.test".into(), portal_url: "http://portal.test".into(), admin_url: "http://admin.test".into(), connectors: concat!(env!("CARGO_MANIFEST_DIR"), "/../../connectors").into(), trusted_proxies: 0, no_worker: true };
        let app = App::with_db(cfg, db).unwrap();
        assert!(app.reg.errors.is_empty(), "{:?}", app.reg.errors);
        let r = routes::router(app.clone());
        T { app, r, log }
    }
    /// Dịch vụ nội bộ và nhà cung cấp AI giả.
    async fn mock(&self) -> u16 {
        async fn prov(Ax(l): Ax<Log>, h: HeaderMap, body: String) -> Json<Value> {
            assert!(h.contains_key("x-cmp-signature"));
            let v: Value = serde_json::from_str(&body).unwrap();
            l.lock().unwrap().push(v.clone());
            if v["config"]["plan"] == "fail" { return Json(json!({"ok": false, "message": "gói không tồn tại"})); }
            Json(json!({"ok": true, "username": "u1", "password": "P@ss-w0rd", "ips": ["198.51.100.7"], "data": {"remote_id": "r-1"}, "view": {"url": "https://sso.test/x"}}))
        }
        async fn ai(Json(b): Json<Value>) -> Json<Value> {
            let last = b["messages"].as_array().unwrap().last().unwrap().clone();
            let m = if b["tools"].is_array() && last["role"] == "user" { json!({"role": "assistant", "content": "", "tool_calls": [{"id": "c1", "type": "function", "function": {"name": if last["content"].as_str().unwrap().contains("tắt") { "service_action" } else { "list_services" }, "arguments": "{\"id\":1,\"action\":\"stop\"}"}}]}) } else { json!({"role": "assistant", "content": format!("xong: {}", last["content"].as_str().unwrap_or(""))}) };
            Json(json!({"model": b["model"], "choices": [{"message": m}], "usage": {"prompt_tokens": 1000, "completion_tokens": 500}}))
        }
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let p = l.local_addr().unwrap().port();
        let r = Router::new().route("/cmp/v1/provision", post(prov)).route("/v1/chat/completions", post(ai)).with_state(self.log.clone());
        tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
        p
    }
    async fn call(&self, m: &str, p: &str, tok: &str, b: Value) -> (u16, Value) {
        let mut q = Request::builder().method(m).uri(p).header("content-type", "application/json");
        if !tok.is_empty() { q = q.header("authorization", format!("Bearer {tok}")); }
        let mut q = q.body(Body::from(if b.is_null() { String::new() } else { b.to_string() })).unwrap();
        q.extensions_mut().insert(axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 1))));
        let r = self.r.clone().oneshot(q).await.unwrap();
        let st = r.status().as_u16();
        let x = axum::body::to_bytes(r.into_body(), 32 << 20).await.unwrap();
        (st, serde_json::from_slice(&x).unwrap_or(json!(String::from_utf8_lossy(&x))))
    }
    async fn ok(&self, m: &str, p: &str, tok: &str, b: Value) -> Value { let (s, v) = self.call(m, p, tok, b).await; assert_eq!(s, 200, "{m} {p}: {v}"); v }
    async fn staff(&self, email: &str, role: &str) -> String {
        sqlx::query("INSERT INTO staff(email,name,password_hash,role_id) SELECT $1,'NV',$2,id FROM roles WHERE name=$3").bind(email).bind(crypto::hash_password(PW.into()).await.unwrap()).bind(role).execute(&self.app.db).await.unwrap();
        self.ok("POST", "/api/auth/staff/login", "", json!({"email": email, "password": PW})).await["token"].as_str().unwrap().into()
    }
    async fn client(&self, email: &str) -> (i64, String) {
        let id = routes::account::create_client(&self.app, &json!({"email": email, "first_name": "A"}), None, Some(PW.into())).await.unwrap();
        (id, self.login(email).await)
    }
    async fn login(&self, email: &str) -> String { self.ok("POST", "/api/auth/login", "", json!({"email": email, "password": PW})).await["token"].as_str().unwrap().into() }
    async fn money(&self, admin: &str, client: i64, amt: i64) { self.ok("POST", &format!("/api/admin/clients/{client}/wallet"), admin, json!({"amount": amt, "reason": "test", "idempotency_key": uuid::Uuid::new_v4().to_string()})).await; }
    async fn bal(&self, c: i64) -> Decimal { let mut d = self.app.db.acquire().await.unwrap(); ledger::balance(&mut d, c, "VND").await.unwrap() }
    async fn work(&self) { sqlx::query("UPDATE jobs SET run_at=now() WHERE status='queued'").execute(&self.app.db).await.unwrap(); for _ in 0..50 { if !jobs::run_one(&self.app).await.unwrap() { return; } } panic!("hàng đợi không cạn"); }
    async fn one(&self, sql: &str) -> Value { sqlx::query_scalar(&format!("SELECT row_to_json(x)::jsonb FROM ({sql}) x")).fetch_one(&self.app.db).await.unwrap() }
    /// Sản phẩm dùng module webhook trỏ về máy giả.
    async fn product(&self, admin: &str, port: u16, slug: &str, plan: &str, price: i64) -> i64 {
        let g: i64 = sqlx::query_scalar("INSERT INTO product_groups(name,slug) VALUES('G','g') ON CONFLICT(slug) DO UPDATE SET name='G' RETURNING id").fetch_one(&self.app.db).await.unwrap();
        if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM servers").fetch_one(&self.app.db).await.unwrap() == 0 { self.ok("POST", "/api/admin/r/servers", admin, json!({"name": "S1", "module": "webhook", "hostname": format!("http://127.0.0.1:{port}"), "secret": "abc"})).await; }
        self.ok("POST", "/api/admin/r/products", admin, json!({"name": slug, "slug": slug, "group_id": g, "module": "webhook", "module_config": {"plan": plan}, "pricing": {"VND": {"monthly": {"price": price}, "hourly": {"price": "100"}}}})).await["id"].as_i64().unwrap()
    }
    /// Tổng mọi bút toán theo tiền tệ luôn bằng 0.
    async fn balanced(&self) { let x: i64 = sqlx::query_scalar("SELECT count(*) FROM (SELECT txn FROM ledger_entries GROUP BY txn,currency HAVING sum(amount)<>0) x").fetch_one(&self.app.db).await.unwrap(); assert_eq!(x, 0, "sổ cái lệch"); }
}
fn d(x: i64) -> Decimal { Decimal::from(x) }

#[sqlx::test(migrations = "../../migrations")]
async fn every_read_route_works(db: PgPool) {
    let t = T::new(db).await;
    seed::catalog(&t.app).await.unwrap();
    seed::catalog(&t.app).await.unwrap();
    seed::demo(&t.app).await.unwrap();
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    let c = t.ok("POST", "/api/auth/login", "", json!({"email": "demo@example.com", "password": "Demo@123456"})).await["token"].as_str().unwrap().to_string();
    // Mọi sản phẩm mẫu có giá đều phải báo giá được bằng đúng lựa chọn mà trang bán hàng đưa ra.
    let cat = t.ok("GET", "/api/public/catalog", "", Value::Null).await;
    let mut priced = 0;
    for p in cat["groups"].as_array().unwrap().iter().flat_map(|g| g["products"].as_array().unwrap()) {
        for cy in p["pricing"]["VND"].as_object().into_iter().flatten().map(|x| x.0) {
            let tpl = p["options"].as_array().into_iter().flatten().find(|o| o["type"] == "os").map(|o| o["choices"][0]["value"].clone());
            let mut it = json!({"product_id": p["id"], "cycle": cy, "domain": "shop.example.com"});
            if let Some(x) = tpl { it["options"] = json!({"template": x}); }
            let q = t.ok("POST", "/api/public/quote", "", json!({"items": [it]})).await;
            assert!(q["lines"][0]["unit_price"].as_str().is_some_and(|a| a != "0"), "{} {cy}: {q}", p["name"]);
            priced += 1;
        }
    }
    assert!(priced > 100, "chỉ có {priced} mức giá");
    let docs = t.ok("GET", "/api/openapi.json", "", Value::Null).await;
    let mut bad = vec![];
    let mut n = 0;
    for (p, ms) in docs["paths"].as_object().unwrap() {
        if ms.get("get").is_none() || p.contains("social") { continue; }
        let tok = if p.starts_with("/api/admin") { &a } else { &c };
        let mut urls = vec![];
        if p.contains("/r/{name}") || p.contains("/lookup/{name}") { for r in crate::crud::resources() { urls.push(p.replace("{name}", r.name).replace("{id}", "1")); if p.ends_with("{name}") { urls.push(format!("{}?q=a", p.replace("{name}", r.name))); } } }
        else if p.contains("/reports/") { for r in ["revenue", "products", "clients", "aging", "gateways", "support", "wallets", "ips", "resellers", "ledger"] { urls.push(p.replace("{name}", r)); } }
        else { urls.push(p.replace("{id}", "1").replace("{slug}", "ket-noi-ssh").replace("{code}", "X")); }
        for u in urls { let (s, v) = t.call("GET", &u, tok, Value::Null).await; n += 1; if !matches!(s, 200 | 403 | 404 | 400) || (s == 400 && !v.to_string().contains("thiếu") && !u.ends_with("/check")) { bad.push(format!("{u} -> {s} {v}")); } }
    }
    assert!(bad.is_empty(), "{n} đường dẫn, lỗi:\n{}", bad.join("\n"));
    assert!(n > 150, "{n}");
    // Khách không vào được khu quản trị và ngược lại.
    assert_eq!(t.call("GET", "/api/admin/dashboard", &c, Value::Null).await.0, 401);
    assert_eq!(t.call("GET", "/api/client/services", "", Value::Null).await.0, 401);
    for (name, _) in scheduler::TASKS.iter().map(|x| (x.0, 0)) { if let Err(e) = scheduler::run(&t.app, name).await { bad.push(format!("tác vụ {name}: {e}")); } }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // Xuất rồi nhập lại chính nó phải không đổi gì.
    let doc = routes::portable::dump(&t.app).await.unwrap();
    let y: Value = serde_yaml::from_str(&serde_yaml::to_string(&doc).unwrap()).unwrap();
    let r = routes::portable::apply(&t.app, &y, true).await.unwrap();
    assert_eq!(r["changes"], json!([]), "xuất/nhập không khớp");
    assert!(!doc.to_string().contains("_enc"));
    t.balanced().await;
}

#[sqlx::test(migrations = "../../migrations")]
async fn buy_to_terminate(db: PgPool) {
    let t = T::new(db).await;
    let port = t.mock().await;
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    let (cid, c) = t.client("a@x.vn").await;
    let (_, other) = t.client("b@x.vn").await;
    let p = t.product(&a, port, "goi-1", "p1", 100_000).await;
    let p2 = t.product(&a, port, "goi-2", "p2", 200_000).await;
    t.ok("PUT", &format!("/api/admin/r/products/{p}"), &a, json!({"upgrade_to": [p2]})).await;
    let o = t.ok("POST", "/api/client/orders", &c, json!({"items": [{"product_id": p, "cycle": "monthly"}]})).await;
    let (inv, sid) = (o["invoice_id"].as_i64().unwrap(), o["services"][0].as_i64().unwrap());
    let v = t.ok("GET", &format!("/api/client/invoices/{inv}"), &c, Value::Null).await;
    assert_eq!(v["total"].as_f64().unwrap(), 110_000.0, "gồm VAT 10%");
    assert_eq!(t.call("GET", &format!("/api/client/invoices/{inv}"), &other, Value::Null).await.0, 404);
    t.work().await;
    assert!(t.log.lock().unwrap().is_empty(), "chưa trả tiền thì chưa khởi tạo");
    assert_eq!(t.call("POST", &format!("/api/client/invoices/{inv}/pay-wallet"), &c, json!({})).await.0, 402);
    t.money(&a, cid, 1_000_000).await;
    t.ok("POST", &format!("/api/client/invoices/{inv}/pay-wallet"), &c, json!({})).await;
    assert_eq!(t.bal(cid).await, d(890_000));
    t.work().await;
    let s = t.ok("GET", &format!("/api/client/services/{sid}"), &c, Value::Null).await;
    assert_eq!((s["status"].as_str(), s["ips"][0].as_str()), (Some("active"), Some("198.51.100.7")), "{s}");
    assert_eq!(t.ok("GET", &format!("/api/client/services/{sid}/credentials"), &c, Value::Null).await["password"], "P@ss-w0rd");
    for m in ["", "/credentials", "/metrics"] { assert_eq!(t.call("GET", &format!("/api/client/services/{sid}{m}"), &other, Value::Null).await.0, 404); }
    assert_eq!(t.call("POST", &format!("/api/client/services/{sid}/op/terminate"), &c, json!({})).await.0, 400, "khách không tự xoá qua op");
    assert_eq!(t.ok("POST", &format!("/api/client/services/{sid}/op/sso"), &c, json!({})).await["url"], "https://sso.test/x");
    // Nâng gói trả phần chênh lệch của kỳ còn lại.
    let q = t.ok("POST", &format!("/api/client/services/{sid}/upgrade"), &c, json!({"product_id": p2, "quote": true})).await;
    assert!(q.get("wholesale").is_none());
    let u = t.ok("POST", &format!("/api/client/services/{sid}/upgrade"), &c, json!({"product_id": p2})).await;
    if let Some(i) = u["invoice_id"].as_i64() { let (st, _) = t.call("POST", &format!("/api/client/invoices/{i}/pay-wallet"), &c, json!({})).await; assert!(st == 200 || st == 409 || st == 400, "{st}"); }
    t.work().await;
    assert!(t.log.lock().unwrap().iter().any(|x| x["op"] == "change_package" && x["config"]["plan"] == "p2"), "{:?}", t.log.lock().unwrap());
    // Gia hạn: ra hoá đơn một lần dù chạy hai lần, quá hạn thì tạm ngưng, trả tiền thì mở lại.
    sqlx::query("UPDATE services SET next_due_at=now()-interval '5 days' WHERE id=$1").bind(sid).execute(&t.app.db).await.unwrap();
    let left = t.bal(cid).await;
    t.money(&a, cid, -(left.to_string().parse::<f64>().unwrap() as i64)).await;
    cycle::renewals(&t.app).await.unwrap();
    cycle::renewals(&t.app).await.unwrap();
    let r = t.one(&format!("SELECT count(*) n,max(v.id) id FROM invoices v JOIN invoice_items i ON i.invoice_id=v.id WHERE i.service_id={sid} AND i.kind='renewal'")).await;
    assert_eq!(r["n"], 1);
    let ri = r["id"].as_i64().unwrap();
    sqlx::query("UPDATE invoices SET due_at=now()-interval '5 days' WHERE id=$1").bind(ri).execute(&t.app.db).await.unwrap();
    cycle::dunning(&t.app).await.unwrap();
    t.work().await;
    assert_eq!(t.one(&format!("SELECT status FROM services WHERE id={sid}")).await["status"], "suspended");
    assert_eq!(t.call("POST", &format!("/api/client/services/{sid}/op/sso"), &c, json!({})).await.0, 409);
    t.ok("POST", &format!("/api/admin/invoices/{ri}/payment"), &a, json!({"amount": 220_000, "reference": "CK1"})).await;
    assert_eq!(t.call("POST", &format!("/api/admin/invoices/{ri}/payment"), &a, json!({"amount": 220_000, "reference": "CK1"})).await.0, 409, "trùng mã giao dịch");
    t.work().await;
    assert_eq!(t.one(&format!("SELECT status FROM services WHERE id={sid}")).await["status"], "active");
    // Hoàn tiền không vượt số đã trả.
    assert_ne!(t.call("POST", &format!("/api/admin/invoices/{ri}/refund"), &a, json!({"amount": 999_999, "reason": "x"})).await.0, 200);
    let b0 = t.bal(cid).await;
    t.ok("POST", &format!("/api/admin/invoices/{ri}/refund"), &a, json!({"amount": 50_000, "reason": "bù"})).await;
    assert_eq!(t.bal(cid).await - b0, d(50_000));
    t.ok("POST", &format!("/api/client/services/{sid}/cancel"), &c, json!({"type": "immediate"})).await;
    t.ok("POST", &format!("/api/admin/services/{sid}/op/terminate"), &a, json!({})).await;
    t.work().await;
    assert_eq!(t.one(&format!("SELECT status FROM services WHERE id={sid}")).await["status"], "terminated");
    // Khởi tạo lỗi thì dừng và báo người, không tự thử lại lệnh tạo.
    let pf = t.product(&a, port, "goi-loi", "fail", 1000).await;
    t.money(&a, cid, 10_000).await;
    let o = t.ok("POST", "/api/client/orders", &c, json!({"items": [{"product_id": pf}]})).await;
    t.ok("POST", &format!("/api/client/invoices/{}/pay-wallet", o["invoice_id"]), &c, json!({})).await;
    t.log.lock().unwrap().clear();
    t.work().await;
    t.work().await;
    assert_eq!(t.log.lock().unwrap().len(), 1);
    assert_eq!(t.one("SELECT status FROM jobs ORDER BY id DESC LIMIT 1").await["status"], "failed");
    t.balanced().await;
}

#[sqlx::test(migrations = "../../migrations")]
async fn hourly_never_double_charges(db: PgPool) {
    let t = T::new(db).await;
    let port = t.mock().await;
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    let (cid, c) = t.client("a@x.vn").await;
    let p = t.product(&a, port, "gio", "p", 0).await;
    let item = json!({"items": [{"product_id": p, "cycle": "hourly"}]});
    assert_eq!(t.call("POST", "/api/client/orders", &c, item.clone()).await.0, 402, "ví rỗng không được mở máy theo giờ");
    t.money(&a, cid, 10_000).await;
    let sid = t.ok("POST", "/api/client/orders", &c, item).await["services"][0].as_i64().unwrap();
    t.work().await;
    assert_eq!(t.one(&format!("SELECT status FROM services WHERE id={sid}")).await["status"], "active");
    let b0 = t.bal(cid).await;
    sqlx::query("UPDATE services SET last_charged_at=now()-interval '3 hours 1 minute' WHERE id=$1").bind(sid).execute(&t.app.db).await.unwrap();
    let (x, y) = tokio::join!(cycle::hourly(&t.app), cycle::hourly(&t.app));
    x.unwrap();
    y.unwrap();
    cycle::hourly(&t.app).await.unwrap();
    let paid = b0 - t.bal(cid).await;
    assert!(paid >= d(300) && paid <= d(330), "3 giờ × 100 (± thuế), thực thu {paid}");
    t.balanced().await;
}

#[sqlx::test(migrations = "../../migrations")]
async fn permissions_and_reseller(db: PgPool) {
    let t = T::new(db).await;
    let port = t.mock().await;
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    let sup = t.staff("sup@x.vn", "Hỗ trợ").await;
    let (cid, c) = t.client("rs@x.vn").await;
    assert_eq!(t.call("POST", &format!("/api/admin/clients/{cid}/wallet"), &sup, json!({"amount": 1, "reason": "x", "idempotency_key": "1"})).await.0, 403);
    assert_eq!(t.call("GET", "/api/admin/settings", &sup, Value::Null).await.0, 403);
    assert_eq!(t.call("PUT", "/api/admin/r/products/1", &sup, json!({"name": "x"})).await.0, 403);
    // Người có quyền nhân viên không tự nâng mình lên quản trị.
    let r: i64 = sqlx::query_scalar("INSERT INTO roles(name,permissions) VALUES('HR','{staff.*}') RETURNING id").fetch_one(&t.app.db).await.unwrap();
    let hr = t.staff("hr@x.vn", "HR").await;
    assert_eq!(t.call("POST", "/api/admin/staff", &hr, json!({"email": "z@x.vn", "name": "z", "password": PW, "role_id": 1})).await.0, 403);
    assert_eq!(t.call("PUT", &format!("/api/admin/r/roles/{r}"), &hr, json!({"permissions": ["*"]})).await.0, 403);
    assert_eq!(t.call("POST", "/api/admin/staff/1/password", &hr, json!({"password": PW})).await.0, 403);
    // Đại lý: giá sàn, tách khách, thu lãi.
    let p = t.product(&a, port, "rs", "p", 100_000).await;
    t.ok("POST", "/api/admin/r/resellers", &a, json!({"client_id": cid, "name": "Đại lý A", "domain": "cloud.dl.vn", "discount_percent": 20})).await;
    assert_eq!(t.call("PUT", &format!("/api/client/reseller/prices/{p}"), &c, json!({"pricing": {"VND": {"monthly": {"price": 70_000}}}})).await.0, 400, "dưới giá sỉ");
    t.ok("PUT", &format!("/api/client/reseller/prices/{p}"), &c, json!({"pricing": {"VND": {"monthly": {"price": 150_000}}}})).await;
    let sub = t.ok("POST", "/api/client/reseller/clients", &c, json!({"email": "khach@x.vn", "first_name": "K", "password": PW})).await["id"].as_i64().unwrap();
    let one = t.ok("POST", &format!("/api/client/reseller/clients/{sub}/login"), &c, json!({})).await["token"].as_str().unwrap().to_string();
    let k = t.ok("POST", "/api/auth/exchange", "", json!({"token": one})).await["token"].as_str().unwrap().to_string();
    assert_ne!(t.call("POST", "/api/auth/exchange", "", json!({"token": one})).await.0, 200, "mã một lần");
    let (_, z) = t.client("nguoi-la@x.vn").await;
    assert_eq!(t.call("GET", "/api/client/reseller", &z, Value::Null).await.0, 403);
    assert_eq!(t.call("POST", "/api/client/reseller/clients/1/login", &c, json!({})).await.0, 404, "không vào được tài khoản không thuộc mình");
    t.money(&a, sub, 500_000).await;
    let o = t.ok("POST", "/api/client/orders", &k, json!({"items": [{"product_id": p}]})).await;
    assert_eq!(o["total"].to_string().trim_matches('"').parse::<f64>().unwrap(), 165_000.0);
    t.ok("POST", &format!("/api/client/invoices/{}/pay-wallet", o["invoice_id"]), &k, json!({})).await;
    assert_eq!(t.bal(cid).await, d(70_000), "lãi 150k − 80k");
    // Liên hệ phụ chỉ có quyền phiếu hỗ trợ; khoá API theo phạm vi.
    t.ok("POST", "/api/client/contacts", &c, json!({"name": "KT", "email": "kt@x.vn", "password": PW, "permissions": ["tickets"]})).await;
    let kt = t.login("kt@x.vn").await;
    t.ok("GET", "/api/client/tickets", &kt, Value::Null).await;
    for u in ["services", "invoices", "contacts", "api-keys"] { assert_eq!(t.call("GET", &format!("/api/client/{u}"), &kt, Value::Null).await.0, 403, "{u}"); }
    let key = t.ok("POST", "/api/client/api-keys", &c, json!({"name": "k", "scopes": ["services"]})).await["key"].as_str().unwrap().to_string();
    t.ok("GET", "/api/client/services", &key, Value::Null).await;
    assert_eq!(t.call("GET", "/api/client/wallet", &key, Value::Null).await.0, 403);
    assert_eq!(t.call("GET", "/api/client/api-keys", &key, Value::Null).await.0, 403);
    // Sai mật khẩu nhiều lần thì bị chặn.
    let mut last = 0;
    for _ in 0..30 { last = t.call("POST", "/api/auth/login", "", json!({"email": "rs@x.vn", "password": "sai"})).await.0; if last == 429 { break; } }
    assert_eq!(last, 429);
    t.balanced().await;
}

#[sqlx::test(migrations = "../../migrations")]
async fn ai_gateway_chat_and_mcp(db: PgPool) {
    let t = T::new(db).await;
    let port = t.mock().await;
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    let (cid, c) = t.client("a@x.vn").await;
    let pv = t.ok("POST", "/api/admin/r/ai_providers", &a, json!({"name": "giả", "base_url": format!("http://127.0.0.1:{port}/v1"), "secret": "sk"})).await["id"].as_i64().unwrap();
    t.ok("POST", "/api/admin/r/ai_models", &a, json!({"name": "htc-mini", "provider_id": pv, "upstream": "goc", "currency": "VND", "price_in": 10_000, "price_out": 40_000, "max_output": 1000})).await;
    let key = t.ok("POST", "/api/client/ai-keys", &c, json!({"name": "k", "monthly_limit": 50})).await["key"].as_str().unwrap().to_string();
    let req = json!({"model": "htc-mini", "messages": [{"role": "user", "content": "chào"}]});
    assert_eq!(t.call("POST", "/v1/chat/completions", "sai", req.clone()).await.0, 401);
    assert_eq!(t.call("POST", "/v1/chat/completions", &key, req.clone()).await.0, 402, "ví rỗng");
    t.money(&a, cid, 100_000).await;
    let v = t.ok("POST", "/v1/chat/completions", &key, req.clone()).await;
    assert_eq!(v["model"], "htc-mini", "không lộ tên gốc");
    assert_eq!(t.bal(cid).await, d(99_970), "1000×10k/1M + 500×40k/1M = 30đ");
    t.ok("POST", "/v1/chat/completions", &key, req.clone()).await;
    assert_eq!(t.call("POST", "/v1/chat/completions", &key, req).await.0, 429, "hạn mức tháng của khoá");
    assert_eq!(t.one("SELECT count(*) n FROM ai_holds").await["n"], 0);
    // Trợ lý: công cụ đọc chạy ngay, công cụ ghi phải chờ duyệt.
    t.ok("PUT", "/api/admin/settings/ai", &a, json!({"model": "htc-mini"})).await;
    assert_eq!(t.call("POST", "/api/ai/chat", &c, json!({"message": "x"})).await.0, 403, "tính năng đang tắt");
    t.ok("PUT", "/api/admin/settings/features", &a, json!({"ai_chat": true})).await;
    let r = t.ok("POST", "/api/ai/chat", &c, json!({"message": "tôi có dịch vụ gì"})).await;
    assert!(r["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().starts_with("xong"), "{r}");
    let r = t.ok("POST", "/api/ai/chat", &c, json!({"message": "tắt máy 1"})).await;
    let act = r["pending"][0]["id"].as_str().unwrap().to_string();
    let (_, z) = t.client("b@x.vn").await;
    assert_eq!(t.call("POST", &format!("/api/ai/actions/{act}/approve"), &z, json!({})).await.0, 409, "người khác không duyệt hộ");
    t.ok("POST", &format!("/api/ai/actions/{act}/reject"), &c, json!({})).await;
    assert_eq!(t.call("POST", &format!("/api/ai/actions/{act}/approve"), &c, json!({})).await.0, 409);
    t.ok("POST", &format!("/api/ai/conversations/{}/human", r["id"]), &c, json!({})).await;
    // MCP
    let m = |x: &str, p: Value| json!({"jsonrpc": "2.0", "id": 1, "method": x, "params": p});
    assert_eq!(t.call("POST", "/mcp", "", m("tools/list", json!({}))).await.0, 401);
    assert!(t.ok("POST", "/mcp", &c, m("tools/list", json!({}))).await["result"]["tools"].as_array().unwrap().iter().all(|x| x["name"] != "search_clients"));
    let v = t.ok("POST", "/mcp", &a, m("tools/call", json!({"name": "search_clients", "arguments": {"query": "a@x"}}))).await;
    assert!(v["result"]["content"][0]["text"].as_str().unwrap().contains("a@x.vn"));
    let v = t.ok("POST", "/mcp", &c, m("tools/call", json!({"name": "search_clients", "arguments": {"query": "a@x"}}))).await;
    assert_eq!(v["result"]["isError"], true);
    t.balanced().await;
}

#[sqlx::test(migrations = "../../migrations")]
async fn import_from_whmcs_is_repeatable(db: PgPool) {
    let t = T::new(db).await;
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    seed::catalog(&t.app).await.unwrap();
    let b = |dry: bool| json!({"dry_run": dry, "product_map": {"7": "v-hosting-pro"}, "data": {"clients": [{"id": 5, "email": "Old@x.vn", "firstname": "Cũ", "credit": "120000.00"}], "services": [{"id": 9, "userid": 5, "packageid": 7, "billingcycle": "Annually", "domainstatus": "Active", "amount": "990000", "nextduedate": "2027-03-01", "domain": "x.vn"}, {"id": 10, "userid": 5, "packageid": 99}], "domains": [{"userid": 5, "domain": "x.vn", "status": "Active", "expirydate": "2027-05-01"}]}});
    let v = t.ok("POST", "/api/admin/import/whmcs", &a, b(true)).await;
    assert_eq!((v["created"]["services"].as_i64(), v["warnings"].as_array().unwrap().len()), (Some(1), 1), "{v}");
    assert_eq!(t.one("SELECT count(*) n FROM clients").await["n"], 0, "chạy thử không ghi");
    t.ok("POST", "/api/admin/import/whmcs", &a, b(false)).await;
    let v = t.ok("POST", "/api/admin/import/whmcs", &a, b(false)).await;
    assert_eq!(v["created"], json!({"clients": 0, "services": 0, "domains": 0, "balances": 0}));
    assert_eq!(t.one("SELECT sum(amount) n FROM ledger_entries WHERE account='wallet'").await["n"].as_f64().unwrap(), 120_000.0);
    let _ = auth::allowed(&[], "x");
}
