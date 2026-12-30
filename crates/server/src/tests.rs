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
        let cfg = Config { database_url: String::new(), master_key: "k".repeat(40), bind: String::new(), api_url: "http://api.test".into(), portal_url: "http://portal.test".into(), admin_url: "http://admin.test".into(), connectors: concat!(env!("CARGO_MANIFEST_DIR"), "/../../connectors").into(), trusted_proxies: 0, no_worker: true, demo: false, rate_per_minute: 100_000 };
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
        for u in urls { let (s, v) = t.call("GET", &u, tok, Value::Null).await; n += 1; if !matches!(s, 200 | 403 | 404 | 400) || (s == 400 && !v.to_string().contains("thiếu") && !v.to_string().contains("không gọi được nhà cung cấp") && !u.ends_with("/check") && !u.contains("/pay-form/")) { bad.push(format!("{u} -> {s} {v}")); } }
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
    assert_eq!(t.call("POST", "/api/client/orders", &k, json!({"items": [{"product_id": p}]})).await.0, 403, "đại lý không mua thay khách");
    t.ok("GET", "/api/client/services", &k, Value::Null).await;
    assert_eq!(t.one("SELECT count(*) n FROM audit_log WHERE action='reseller.login_as'").await["n"], 1);
    let k = auth::new_session(&t.app, "client", sub, None, None, "", "").await.unwrap();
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
    assert_eq!(t.bal(cid).await, d(99_967), "1000×10k/1M + 500×40k/1M = 30đ, cộng VAT 10%");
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

/// Nhà cung cấp mô hình giả: `/hong` luôn lỗi, `/tot` trả lời cả hai định dạng, có luồng.
async fn upstream() -> u16 {
    use axum::response::IntoResponse;
    async fn chat(Json(b): Json<Value>) -> axum::response::Response {
        if b["messages"][0]["content"] == "sai" { return (axum::http::StatusCode::BAD_REQUEST, Json(json!({"error": {"message": "goc-2: tham số sai"}}))).into_response(); }
        assert!(b.get("service_tier").is_none());
        let u = json!({"prompt_tokens": 1000, "prompt_tokens_details": {"cached_tokens": 400}, "completion_tokens": 500});
        if b["stream"] == true {
            assert_eq!(b["stream_options"]["include_usage"], true);
            return ([("content-type", "text/event-stream")], format!("data: {}\n\ndata: {}\n\ndata: [DONE]\n\n", json!({"model": b["model"], "choices": [{"delta": {"content": "chào"}}]}), json!({"model": b["model"], "choices": [], "usage": u}))).into_response();
        }
        Json(json!({"model": b["model"], "echo_max": b["max_tokens"], "choices": [{"message": {"role": "assistant", "content": "ok"}}], "usage": u})).into_response()
    }
    async fn msgs(h: HeaderMap, Json(b): Json<Value>) -> axum::response::Response {
        assert_eq!(h["x-api-key"], "sk2");
        assert!(h.contains_key("anthropic-version"));
        let ev = |v: Value| format!("event: {}\ndata: {v}\n\n", v["type"].as_str().unwrap());
        ([("content-type", "text/event-stream")], ev(json!({"type": "message_start", "message": {"model": b["model"], "usage": {"input_tokens": 100, "cache_read_input_tokens": 0, "output_tokens": 1}}})) + &ev(json!({"type": "message_delta", "delta": {}, "usage": {"output_tokens": 900}}))).into_response()
    }
    async fn list() -> Json<Value> { Json(json!({"data": [{"id": "nha/goc-9", "name": "Gốc 9", "context_length": 128000, "pricing": {"prompt": "0.000001", "completion": "0.000004"}}, {"id": "nha/khac"}]})) }
    let r = Router::new().route("/hong/chat/completions", post(|| async { (axum::http::StatusCode::UNAUTHORIZED, "khoá hỏng") })).route("/tot/chat/completions", post(chat)).route("/tot/messages", post(msgs)).route("/tot/models", axum::routing::get(list));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let p = l.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
    p
}
#[sqlx::test(migrations = "../../migrations")]
async fn ai_token_plans_and_failover(db: PgPool) {
    let t = T::new(db).await;
    let port = upstream().await;
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    let (cid, c) = t.client("a@x.vn").await;
    let prov = |n: &str, p: &str, sk: &str, f: Value, au: &str| json!({"name": n, "base_url": format!("http://127.0.0.1:{port}/{p}"), "secret": sk, "formats": f, "auth": au});
    let id = |v: Value| v["id"].as_i64().unwrap();
    let f = |v: &Value| v.as_str().and_then(|x| x.parse::<f64>().ok());
    let p1 = id(t.ok("POST", "/api/admin/r/ai_providers", &a, prov("hỏng", "hong", "sk1", json!(["chat"]), "bearer")).await);
    let p2 = id(t.ok("POST", "/api/admin/r/ai_providers", &a, prov("tốt", "tot", "sk2", json!(["chat", "messages"]), "x-api-key")).await);
    let m = id(t.ok("POST", "/api/admin/r/ai_models", &a, json!({"name": "htc-pro", "provider_id": p1, "upstream": "goc-1", "currency": "VND", "price_in": 10_000, "price_cached": 1_000, "price_out": 40_000, "cost_in": 1, "weight_in": 1, "weight_cached": 0, "weight_out": 2, "max_output": 1000})).await);
    t.ok("POST", "/api/admin/r/ai_routes", &a, json!({"model_id": m, "provider_id": p2, "upstream": "goc-2", "cost_in": 5_000, "cost_cached": 500, "cost_out": 20_000})).await;
    let grp = id(t.ok("POST", "/api/admin/r/product_groups", &a, json!({"name": "Gói AI", "slug": "goi-ai"})).await);
    let pr = id(t.ok("POST", "/api/admin/r/products", &a, json!({"name": "AI Starter", "slug": "ai-starter", "group_id": grp, "type": "ai", "module": "ai_plan", "module_config": {"tokens": "3000", "period": "month", "models": "htc-*", "overage": true}, "pricing": {"VND": {"monthly": {"price": 100_000}}}, "auto_setup": "payment"})).await);
    t.money(&a, cid, 210_000).await;
    let o = t.ok("POST", "/api/client/orders", &c, json!({"items": [{"product_id": pr, "cycle": "monthly"}]})).await;
    if o["paid"] != true { t.ok("POST", &format!("/api/client/invoices/{}/pay-wallet", o["invoice_id"]), &c, json!({})).await; }
    t.work().await;
    let bal = t.bal(cid).await;
    let pl = t.ok("GET", "/api/client/ai-plans", &c, Value::Null).await;
    assert_eq!((pl[0]["tokens"].as_i64(), f(&pl[0]["remaining"])), (Some(3000), Some(3000.0)), "{pl}");
    let key = t.ok("POST", "/api/client/ai-keys", &c, json!({"name": "k"})).await["key"].as_str().unwrap().to_string();
    let req = |extra: Value| { let mut v = json!({"model": "htc-pro", "service_tier": "priority", "max_tokens": 500, "messages": [{"role": "user", "content": "chào"}]}); htc_modules::merge(&mut v, &extra); v };
    // Nơi thứ nhất hỏng khoá: tự chuyển sang nơi thứ hai, khách không thấy gì.
    let v = t.ok("POST", "/v1/chat/completions", &key, req(json!({}))).await;
    assert_eq!(v["model"], "htc-pro");
    assert_eq!(t.bal(cid).await, bal, "trong gói thì không trừ ví");
    let pl = t.ok("GET", "/api/client/ai-plans", &c, Value::Null).await;
    assert_eq!(f(&pl[0]["used"]), Some(1600.0), "600 vào ×1 + 400 đệm ×0 + 500 ra ×2");
    let log = t.ok("GET", "/api/client/ai-logs", &c, Value::Null).await;
    assert_eq!((log[0]["cached"].as_i64(), log[0]["plan_name"].as_str(), log[0]["status"].as_i64()), (Some(400), Some("AI Starter"), Some(200)));
    // Lỗi do nội dung thì trả đúng 400, giấu tên gốc, không tính tiền.
    let (st, v) = t.call("POST", "/v1/chat/completions", &key, req(json!({"messages": [{"role": "user", "content": "sai"}]}))).await;
    assert_eq!((st, v["error"]["message"].as_str()), (400, Some("htc-pro: tham số sai")));
    // Luồng: 1600 nữa vượt 3000, nên lần sau chuyển sang trừ ví (có VAT).
    let (st, v) = t.call("POST", "/v1/chat/completions", &key, req(json!({"stream": true}))).await;
    assert_eq!(st, 200);
    assert!(v.as_str().unwrap().contains("htc-pro") && !v.as_str().unwrap().contains("goc-2") && v.as_str().unwrap().contains("[DONE]"), "{v}");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(t.ok("GET", "/api/client/ai-plans", &c, Value::Null).await[0]["remaining"].as_str().and_then(|x| x.parse::<f64>().ok()), Some(0.0));
    t.ok("POST", "/v1/chat/completions", &key, req(json!({}))).await;
    assert_eq!(bal - t.bal(cid).await, "29.04".parse().unwrap(), "(600×10k + 400×1k + 500×40k)/1M = 26,4 cộng 10%");
    let only = t.ok("POST", "/api/client/ai-keys", &c, json!({"name": "chỉ gói", "source": "plan"})).await["key"].as_str().unwrap().to_string();
    assert_eq!(t.call("POST", "/v1/chat/completions", &only, req(json!({}))).await.0, 402);
    // Định dạng Anthropic, dùng tiêu đề x-api-key như SDK gốc và khoá trả bằng ví.
    let w = t.ok("POST", "/api/client/ai-keys", &c, json!({"name": "ví", "source": "wallet", "models": ["htc-pro"], "rpm": 2})).await["key"].as_str().unwrap().to_string();
    let b0 = t.bal(cid).await;
    let (st, v) = t.call("POST", "/v1/messages", &w, req(json!({"stream": true}))).await;
    assert_eq!(st, 200, "{v}");
    assert!(v.as_str().unwrap().contains("event: message_start") && !v.as_str().unwrap().contains("goc-2"));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(b0 - t.bal(cid).await, "40.7".parse().unwrap(), "(100×10k + 900×40k)/1M = 37 cộng 10%");
    let (st, v) = t.call("POST", "/v1/messages", &w, req(json!({"model": "khác"}))).await;
    assert_eq!((st, v["type"].as_str()), (403, Some("error")));
    assert_eq!(t.call("POST", "/v1/messages", &w, req(json!({}))).await.0, 429, "quá 2 yêu cầu mỗi phút");
    // Trang chạy thử dùng luôn phiên đăng nhập.
    t.ok("POST", "/v1/chat/completions", &c, req(json!({}))).await;
    assert_eq!(t.call("POST", "/v1/chat/completions", &a, req(json!({}))).await.0, 401, "phiên nhân viên không dùng được");
    assert_eq!(t.one("SELECT count(*) n FROM ai_holds").await["n"], 0);
    let r = t.ok("GET", "/api/admin/ai/profit", &a, Value::Null).await;
    assert_eq!(r["models"][0]["errors"], 1, "{r}");
    assert!(r["models"][0]["cost"].as_f64().unwrap() > 0.0 && r["plans"][0]["revenue"].as_f64() == Some(100_000.0), "{r}");
    // Đồng bộ mô hình: giá vốn USD đổi sang VND, thêm lãi, để tắt cho tới khi quản trị viên duyệt.
    let l = t.ok("GET", &format!("/api/admin/ai/providers/{p2}/models"), &a, Value::Null).await;
    assert_eq!(l.as_array().unwrap().len(), 2);
    assert_eq!(t.ok("POST", &format!("/api/admin/ai/providers/{p2}/models"), &a, json!({"models": ["nha/goc-9"], "markup_percent": 20})).await["added"], 1);
    let x = t.one("SELECT cost_in,price_in,enabled FROM ai_models WHERE name='goc-9'").await;
    assert!((x["price_in"].as_f64().unwrap() / x["cost_in"].as_f64().unwrap() - 1.2).abs() < 1e-6 && x["enabled"] == false && x["cost_in"].as_f64().unwrap() > 20_000.0, "{x}");
    t.balanced().await;
}
/// Webhook không ký chỉ là lời nhắc: phải hỏi lại cổng, và trình duyệt bị cổng trả về bằng POST thì được đưa về trang hoá đơn.
#[sqlx::test(migrations = "../../migrations")]
async fn declared_gateway_pays_invoice(db: PgPool) {
    let t = T::new(db).await;
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    let (_, c) = t.client("a@x.vn").await;
    t.ok("POST", "/api/admin/r/gateways", &a, json!({"code": "rk", "module": "robokassa", "name": "Robokassa", "config": {"login": "shop", "pass1": "p1", "pass2": "p2"}, "enabled": true})).await;
    exec(&t, "INSERT INTO currencies VALUES ('RUB','Rúp',0.0033,2,'','₽',false,true)").await;
    exec(&t, "UPDATE clients SET currency='RUB'").await;
    let inv = t.ok("POST", "/api/client/wallet/topup", &c, json!({"amount": 500})).await["invoice_id"].as_i64().unwrap();
    let p = t.ok("POST", &format!("/api/client/invoices/{inv}/pay"), &c, json!({"gateway": "rk"})).await;
    assert_eq!(p["instructions"]["type"], "form", "{p}");
    let open = p["open_url"].as_str().unwrap(); let open = &open[open.find("/api/public").unwrap()..];
    assert_eq!(t.call("GET", open, "", Value::Null).await.0, 200);
    assert_ne!(t.call("GET", open, "", Value::Null).await.0, 200, "liên kết chỉ dùng một lần");
    let (num, sum) = (p["instructions"]["fields"]["InvId"].clone(), p["instructions"]["fields"]["OutSum"].as_str().unwrap().to_string());
    let sig = |x: &str| { use md5::Digest; hex::encode(md5::Md5::digest(x.as_bytes())) };
    let url = |s: &str, q: &str| format!("/api/webhooks/pay/rk?OutSum={sum}&InvId={num}&SignatureValue={s}{q}");
    assert_eq!(t.call("GET", &url("0000", ""), "", Value::Null).await.0, 400);
    let code = p["code"].as_str().unwrap();
    assert_eq!(t.call("GET", &url("0000", &format!("&cmp={code}&back=1")), "", Value::Null).await.0, 303, "trình duyệt quay về");
    assert_eq!(t.one("SELECT status FROM payments").await["status"], "pending");
    let (st, v) = t.call("GET", &url(&sig(&format!("{sum}:{num}:p2")), ""), "", Value::Null).await;
    assert_eq!((st, v.as_str().map(String::from)), (200, Some(format!("OK{num}"))));
    assert_eq!(t.one(&format!("SELECT status FROM invoices WHERE id={inv}")).await["status"], "paid");
    t.balanced().await;
}
async fn exec(t: &T, q: &str) { sqlx::query(q).execute(&t.app.db).await.unwrap(); }
#[sqlx::test(migrations = "../../migrations")]
async fn api_guards_and_docs(db: PgPool) {
    let t = T::new(db).await;
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    let (cid, _) = t.client("a@x.vn").await;
    // Cùng Idempotency-Key thì chỉ ghi sổ một lần và nhận lại đúng kết quả.
    let send = |k: &'static str, amt: i64| { let (r, a) = (t.r.clone(), a.clone()); async move {
        let q = Request::builder().method("POST").uri(format!("/api/admin/clients/{cid}/wallet")).header("content-type", "application/json").header("authorization", format!("Bearer {a}")).header("idempotency-key", k).body(Body::from(json!({"amount": amt, "reason": "t", "idempotency_key": uuid::Uuid::new_v4().to_string()}).to_string())).unwrap();
        let r = r.oneshot(q).await.unwrap();
        assert!(r.headers().contains_key("ratelimit-remaining"));
        (r.status().as_u16(), r.headers().contains_key("idempotent-replayed"))
    } };
    // Nội dung khác nhau (khoá con khác) với cùng Idempotency-Key bị từ chối.
    assert_eq!(send("k1", 1000).await, (200, false));
    assert_eq!(send("k1", 1000).await.0, 422);
    assert_eq!(t.bal(cid).await, d(1000));
    let same = || { let (r, a) = (t.r.clone(), a.clone()); async move { let r = r.oneshot(Request::builder().method("POST").uri("/api/admin/r/departments").header("content-type", "application/json").header("authorization", format!("Bearer {a}")).header("idempotency-key", "k2").body(Body::from(r#"{"name":"Kho"}"#)).unwrap()).await.unwrap(); let rep = r.headers().contains_key("idempotent-replayed"); (axum::body::to_bytes(r.into_body(), 9999).await.unwrap(), rep) } };
    let (x, y) = (same().await, same().await);
    assert!(x.0 == y.0 && !x.1 && y.1, "{:?}", y.0);
    assert_eq!(t.one("SELECT count(*) n FROM departments WHERE name='Kho'").await["n"], 1);
    // Ví dụ trong tài liệu phải trỏ đúng tuyến có thật.
    let doc = t.ok("GET", "/api/openapi.json", "", Value::Null).await;
    let ex: Value = serde_json::from_str(include_str!("api_docs.json")).unwrap();
    for k in ex.as_object().unwrap().keys() { let (m, p) = k.split_once(' ').unwrap(); assert!(doc["paths"][p][m].is_object(), "không có tuyến {k}"); }
    let mut ids: Vec<&str> = doc["paths"].as_object().unwrap().values().flat_map(|p| p.as_object().unwrap().values()).map(|o| o["operationId"].as_str().unwrap()).collect();
    let n = ids.len(); ids.sort(); ids.dedup(); assert_eq!(n, ids.len(), "operationId bị trùng");
}
#[sqlx::test(migrations = "../../migrations")]
async fn demo_mode_is_read_only(db: PgPool) {
    let t = T::new(db.clone()).await;
    t.client("a@x.vn").await;
    let mut cfg = t.app.cfg.clone(); cfg.demo = true;
    let app = App::with_db(cfg, db).unwrap();
    let t2 = T { r: routes::router(app.clone()), app, log: Default::default() };
    let c = t2.login("a@x.vn").await;
    t2.ok("GET", "/api/client/me", &c, Value::Null).await;
    for (m, p) in [("PUT", "/api/client/me"), ("POST", "/api/client/orders"), ("POST", "/api/auth/register"), ("DELETE", "/api/client/ssh-keys/1"), ("POST", "/api/webhooks/pay/bank"), ("POST", "/mcp")] { assert_eq!(t2.call(m, p, &c, json!({})).await.0, 403, "{p}"); }
}
#[sqlx::test(migrations = "../../migrations")]
async fn client_webhooks_monitors_discount(db: PgPool) {
    let t = T::new(db).await;
    let port = t.mock().await;
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    let (cid, c) = t.client("a@x.vn").await;
    let (oid, o) = t.client("b@x.vn").await;
    for u in ["http://1.1.1.1/", "https://127.0.0.1/x", "https://169.254.169.254/"] { assert_eq!(t.call("POST", "/api/client/webhooks", &c, json!({"url": u})).await.0, 400, "{u}"); }
    let h = t.ok("POST", "/api/client/webhooks", &c, json!({"url": "https://1.1.1.1/hook", "events": ["order.created", "invoice.paid", "monitor.down"]})).await;
    assert!(h["secret"].as_str().unwrap().starts_with("whsec_"));
    assert_eq!(t.call("DELETE", &format!("/api/client/webhooks/{}", h["id"]), &o, Value::Null).await.0, 404);
    sqlx::query("UPDATE clients SET telegram_chat_id='77' WHERE id=$1").bind(cid).execute(&t.app.db).await.unwrap();
    let pid = t.product(&a, port, "w", "p", 100_000).await;
    t.money(&a, cid, 1_000_000).await;
    t.money(&a, oid, 1_000_000).await;
    for x in [&c, &o] { let o = t.ok("POST", "/api/client/orders", x, json!({"items": [{"product_id": pid, "cycle": "monthly"}]})).await; t.ok("POST", &format!("/api/client/invoices/{}/pay-wallet", o["invoice_id"]), x, json!({})).await; }
    t.work().await;
    let l = t.one("SELECT json_agg(payload ORDER BY id) l FROM webhook_deliveries").await["l"].clone();
    let ev: Vec<&str> = l.as_array().unwrap().iter().map(|x| x["event"].as_str().unwrap()).collect();
    assert!(ev.contains(&"order.created") && ev.contains(&"invoice.paid") && l.as_array().unwrap().iter().all(|x| x["client_id"] == cid) && !l.to_string().contains("fraud_score"), "{l}");
    assert!(t.one("SELECT count(*) n FROM outbox WHERE channel='telegram' AND recipient='77'").await["n"].as_i64().unwrap() > 0);
    // Giảm giá riêng của dịch vụ có hiệu lực ở kỳ gia hạn.
    let sid = t.one(&format!("SELECT id FROM services WHERE client_id={cid}")).await["id"].as_i64().unwrap();
    t.ok("PUT", &format!("/api/admin/r/services/{sid}"), &a, json!({"discount_percent": 25})).await;
    sqlx::query("UPDATE services SET next_due_at=now()+interval '1 day'").execute(&t.app.db).await.unwrap();
    cycle::renewals(&t.app).await.unwrap();
    let r = t.one("SELECT (SELECT unit_price::int FROM invoice_items i JOIN invoices v ON v.id=i.invoice_id WHERE i.kind='renewal' AND v.client_id=1) a,(SELECT unit_price::int FROM invoice_items i JOIN invoices v ON v.id=i.invoice_id WHERE i.kind='renewal' AND v.client_id=2) b").await;
    assert_eq!((r["a"].clone(), r["b"].clone()), (json!(75_000), json!(100_000)));
    // Giám sát: báo hỏng sau hai lần liền, báo lại khi hồi phục, địa chỉ nội bộ luôn bị coi là lỗi.
    let m = t.ok("POST", "/api/client/monitors", &c, json!({"kind": "tcp", "target": format!("127.0.0.1:{port}")})).await["id"].as_i64().unwrap();
    for (n, want) in [(1, "pending"), (2, "down")] {
        sqlx::query("UPDATE monitors SET next_check_at=now()").execute(&t.app.db).await.unwrap();
        routes::extra::sweep(&t.app).await.unwrap();
        assert_eq!(t.ok("GET", "/api/client/monitors", &c, Value::Null).await[0]["status"], want, "lần {n}");
    }
    routes::extra::record(&t.app, m, true, 20, "HTTP 200").await.unwrap();
    let v = t.ok("GET", &format!("/api/client/monitors/{m}"), &c, Value::Null).await;
    assert_eq!((v["status"].clone(), v["latency_ms"].clone()), (json!("up"), json!(20)));
    let e = t.one("SELECT count(*) FILTER (WHERE event='monitor.down') d FROM webhook_deliveries").await;
    assert_eq!(e["d"], 1);
    assert_eq!(t.one("SELECT count(*) n FROM notifications WHERE client_id=1 AND title LIKE '%hoạt động lại%'").await["n"], 1);
    t.balanced().await;
}
#[sqlx::test(migrations = "../../migrations")]
async fn telegram_link(db: PgPool) {
    let t = T::new(db).await;
    let code = Arc::new(Mutex::new(String::new()));
    let (k, l) = (code.clone(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap());
    let url = format!("http://{}", l.local_addr().unwrap());
    let r = Router::new().route("/bottok/{m}", post(move |axum::extract::Path(m): axum::extract::Path<String>| { let k = k.clone(); async move { Json(json!({"ok": true, "result": match m.as_str() { "getMe" => json!({"username": "cmpbot"}), "getUpdates" => json!([{"update_id": 5, "message": {"text": format!("/start {}", k.lock().unwrap()), "chat": {"id": 9, "type": "group"}}}, {"update_id": 6, "message": {"text": format!("/start {}", k.lock().unwrap()), "chat": {"id": 42, "type": "private"}}}]), _ => json!({}) }})) } }));
    tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
    let a = t.staff("admin@x.vn", "Quản trị viên").await;
    let (cid, c) = t.client("a@x.vn").await;
    assert_eq!(t.call("POST", "/api/client/telegram", &c, json!({})).await.0, 400);
    t.ok("PUT", "/api/admin/settings/telegram", &a, json!({"token": "tok", "api_url": url})).await;
    let u = t.ok("POST", "/api/client/telegram", &c, json!({})).await["url"].as_str().unwrap().to_string();
    *code.lock().unwrap() = u.strip_prefix("https://t.me/cmpbot?start=").unwrap().into();
    routes::extra::tg_poll(&t.app).await.unwrap();
    assert_eq!(t.one(&format!("SELECT telegram_chat_id FROM clients WHERE id={cid}")).await["telegram_chat_id"], "42");
}

struct SshSrv;
impl russh::server::Handler for SshSrv {
    type Error = russh::Error;
    async fn auth_password(&mut self, u: &str, p: &str) -> Result<russh::server::Auth, Self::Error> { Ok(if u == "root" && p == "dung" { russh::server::Auth::Accept } else { russh::server::Auth::reject() }) }
    async fn channel_open_session(&mut self, _: russh::Channel<russh::server::Msg>, r: russh::server::ChannelOpenHandle, _: &mut russh::server::Session) -> Result<(), Self::Error> { r.accept().await; Ok(()) }
    async fn exec_request(&mut self, c: russh::ChannelId, d: &[u8], s: &mut russh::server::Session) -> Result<(), Self::Error> {
        s.channel_success(c)?; s.data(c, [b"da chay: ", d].concat())?; s.exit_status_request(c, 3)?; s.eof(c)?; s.close(c)
    }
}
#[tokio::test]
async fn ssh_pins_host_key() {
    use crate::routes::ai::ssh_exec;
    let key = russh::keys::PrivateKey::from(russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&rand::random()));
    let mut cfg = russh::server::Config::default();
    (cfg.keys, cfg.auth_rejection_time) = (vec![key], std::time::Duration::ZERO);
    let cfg = std::sync::Arc::new(cfg);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move { while let Ok((s, _)) = l.accept().await { let c = cfg.clone(); tokio::spawn(async move { if let Ok(x) = russh::server::run_stream(c, s, SshSrv).await { let _ = x.await; } }); } });
    let run = |p: &str, k: Option<String>| { let p = p.to_string(); async move { ssh_exec("127.0.0.1", port, "root".into(), p, k, "uptime").await } };
    let (out, fp) = run("dung", None).await.unwrap();
    assert!(out.contains("mã thoát 3") && out.contains("da chay: uptime"), "{out}");
    let fp = fp.unwrap();
    assert!(run("dung", Some(fp.clone())).await.is_ok());
    assert!(run("sai", Some(fp)).await.is_err());
    assert!(run("dung", Some("SHA256:khac".into())).await.is_err(), "khoá máy chủ đổi thì phải từ chối");
}
