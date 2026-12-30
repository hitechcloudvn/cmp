pub mod account;
pub mod admin;
pub mod ai;
pub mod client;
pub mod console;
pub mod extra;
pub mod aigw;
pub mod pay;
pub mod portable;
pub mod public;
pub mod social;
use crate::{error::*, state::App};
use axum::{extract::State, handler::Handler, http::{header, HeaderName, HeaderValue, Method}, routing::{on, MethodFilter}, Json, Router};
use serde_json::{json, Value};
use std::sync::OnceLock;

pub fn s(v: &Value, k: &str) -> String { htc_modules::val_str(&v[k]).trim().to_string() }
pub fn need(v: &Value, k: &str) -> Res<String> { let x = s(v, k); if x.is_empty() { Err(bad(format!("thiếu `{k}`"))) } else { Ok(x) } }
pub fn ok() -> Res { Ok(Json(json!({"ok": true}))) }

/// Router kèm mô tả từng tuyến, để tài liệu OpenAPI luôn khớp với mã đang chạy.
pub struct Api { pub router: Router<App>, pub docs: Vec<(&'static str, String, &'static str)> }
impl Api {
    pub fn new() -> Self { Api { router: Router::new(), docs: vec![] } }
    fn add<H: Handler<T, App>, T: 'static>(mut self, m: MethodFilter, name: &'static str, p: &str, d: &'static str, h: H) -> Self {
        self.docs.push((name, p.into(), d));
        self.router = self.router.route(p, on(m, h));
        self
    }
    pub fn get<H: Handler<T, App>, T: 'static>(self, p: &str, d: &'static str, h: H) -> Self { self.add(MethodFilter::GET, "get", p, d, h) }
    pub fn post<H: Handler<T, App>, T: 'static>(self, p: &str, d: &'static str, h: H) -> Self { self.add(MethodFilter::POST, "post", p, d, h) }
    pub fn put<H: Handler<T, App>, T: 'static>(self, p: &str, d: &'static str, h: H) -> Self { self.add(MethodFilter::PUT, "put", p, d, h) }
    pub fn del<H: Handler<T, App>, T: 'static>(self, p: &str, d: &'static str, h: H) -> Self { self.add(MethodFilter::DELETE, "delete", p, d, h) }
    pub fn nest(mut self, prefix: &str, o: Api) -> Self {
        self.docs.extend(o.docs.into_iter().map(|(m, p, d)| (m, format!("{prefix}{p}"), d)));
        self.router = self.router.nest(prefix, o.router);
        self
    }
}
/// Giao diện chạy trong ứng dụng máy tính và điện thoại (Tauri).
const APP_ORIGINS: &[&str] = &["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost"];
static DOCS: OnceLock<Value> = OnceLock::new();
fn openapi(docs: &[(&'static str, String, &'static str)]) -> Value {
    let mut paths = json!({});
    let ex: Value = serde_json::from_str(include_str!("../api_docs.json")).expect("api_docs.json");
    for (m, p, d) in docs {
        let tag = p.split('/').nth(2).unwrap_or("khác");
        let params: Vec<Value> = p.split('/').filter_map(|x| x.strip_prefix('{')?.strip_suffix('}')).map(|n| json!({"name": n.trim_start_matches('*'), "in": "path", "required": true, "schema": {"type": "string"}})).collect();
        let e = &ex[format!("{m} {p}")];
        let mut o = json!({"operationId": format!("{m}{}", p.replace("/api/", "_").replace(['/', '-'], "_").replace(['{', '}', '*'], "")), "summary": d, "tags": [tag], "parameters": params, "responses": {"200": {"description": "Thành công"}, "default": {"description": "Lỗi", "content": {"application/json": {"schema": {"$ref": "#/components/schemas/Error"}}}}}});
        if matches!(*m, "post" | "put") { o["requestBody"] = json!({"content": {"application/json": {"schema": {"type": "object"}, "example": if e["body"].is_object() { e["body"].clone() } else { json!({}) }}}}); }
        if let Some(n) = e["note"].as_str() { o["description"] = json!(n); }
        if !e["reply"].is_null() { o["responses"]["200"]["content"] = json!({"application/json": {"example": e["reply"]}}); }
        let ps = o["parameters"].as_array_mut().unwrap();
        for (k, d) in e["query"].as_object().into_iter().flatten() { ps.push(json!({"name": k, "in": "query", "description": d, "schema": {"type": "string"}})); }
        if p.starts_with("/api/admin/r/{name}") { if let Some(x) = ps.iter_mut().find(|x| x["name"] == "name") { x["schema"]["enum"] = json!(crate::crud::resources().iter().map(|r| r.name).collect::<Vec<_>>()); } }
        if *m == "post" && matches!(tag, "client" | "admin" | "ai") { ps.push(json!({"name": "Idempotency-Key", "in": "header", "description": "Gửi lại cùng khoá trong 24 giờ thì nhận đúng kết quả lần đầu", "schema": {"type": "string", "maxLength": 200}})); }
        if !matches!(tag, "public" | "webhooks") { o["security"] = json!([{"bearer": []}]); }
        paths[p][*m] = o;
    }
    json!({"openapi": "3.1.0", "info": {"title": "HiTechCloud CMP API", "version": env!("CARGO_PKG_VERSION"), "description": "Xác thực bằng `Authorization: Bearer <phiên hoặc khoá API cmpk_…>`. Mỗi khoá gọi tối đa theo tiêu đề `ratelimit-limit` trong một phút; quá mức nhận 429 kèm `retry-after`."}, "paths": paths,
        "components": {"securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}}, "schemas": {"Error": {"type": "object", "properties": {"error": {"type": "object", "properties": {"code": {"type": "string"}, "message": {"type": "string"}}}}}}}})
}
async fn docs() -> Json<Value> { Json(DOCS.get().cloned().unwrap_or(Value::Null)) }
async fn health(State(app): State<App>) -> Res {
    sqlx::query("SELECT 1").execute(&app.db).await?;
    Ok(Json(json!({"ok": true, "version": env!("CARGO_PKG_VERSION"), "leader": crate::scheduler::LEADER.load(std::sync::atomic::Ordering::Relaxed)})))
}
pub fn router(app: App) -> Router {
    use tower_http::{catch_panic::CatchPanicLayer, cors::{AllowOrigin, CorsLayer}, limit::RequestBodyLimitLayer, set_header::SetResponseHeaderLayer, trace::TraceLayer};
    let api = Api::new().nest("/api/public", public::api()).nest("/api/auth", account::api()).nest("/api/client", extra::client(client::api())).nest("/api/admin", admin::api()).nest("/api/webhooks", pay::hooks()).nest("/api/ai", ai::api()).get("/api/health", "Tình trạng máy chủ", health);
    let _ = DOCS.set(openapi(&api.docs));
    let fixed: Vec<String> = [&app.cfg.portal_url, &app.cfg.admin_url].iter().map(|u| u.trim_end_matches('/').to_string()).collect();
    // Mọi yêu cầu xác thực bằng tiêu đề Bearer, không dùng cookie, nên cổng đại lý ở tên miền riêng cũng gọi được an toàn.
    let cors = CorsLayer::new().allow_origin(AllowOrigin::predicate(move |o, p| { let o = o.to_str().unwrap_or(""); fixed.iter().any(|f| f == o) || APP_ORIGINS.contains(&o) || (o.starts_with("https://") && !p.uri.path().starts_with("/api/admin")) })).allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE]).allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, HeaderName::from_static("idempotency-key")]).expose_headers(["ratelimit-limit", "ratelimit-remaining", "ratelimit-reset", "retry-after", "idempotent-replayed"].map(HeaderName::from_static)).max_age(std::time::Duration::from_secs(600));
    api.router.route("/api/openapi.json", axum::routing::get(docs)).route("/api/console/ws", axum::routing::get(console::ws)).route("/mcp", axum::routing::post(ai::mcp)).merge(aigw::openai()).fallback(|| async { not_found("không có đường dẫn này") })
        .layer(axum::middleware::from_fn_with_state(app.clone(), crate::guard::layer)).layer(RequestBodyLimitLayer::new(20 << 20)).layer(cors)
        .layer(SetResponseHeaderLayer::if_not_present(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"))).layer(SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
        .layer(CatchPanicLayer::new()).layer(TraceLayer::new_for_http()).with_state(app)
}
