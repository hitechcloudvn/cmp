//! Lớp bọc REST API: giới hạn tốc độ theo khoá, chống gửi trùng bằng Idempotency-Key, và chế độ demo chỉ xem.
use crate::{auth, crypto, error::*, state::App};
use axum::{body::{to_bytes, Body}, extract::{Request, State}, http::{HeaderValue, Method, StatusCode}, middleware::Next, response::{IntoResponse, Response}};
use sqlx::Row;
use std::{collections::HashMap, sync::{LazyLock, Mutex}, time::Instant};

static HITS: LazyLock<Mutex<HashMap<String, (Instant, u64)>>> = LazyLock::new(Default::default);
/// Đếm trong cửa sổ 60 giây, tính riêng trên từng tiến trình. Trả (còn lại, giây tới lúc mở lại, vượt?).
pub fn hit(key: &str, max: u64) -> (u64, u64, bool) {
    let mut m = HITS.lock().unwrap();
    if m.len() > 20_000 { m.retain(|_, v| v.0.elapsed().as_secs() < 60); }
    let e = m.entry(key.into()).or_insert((Instant::now(), 0));
    if e.0.elapsed().as_secs() >= 60 { *e = (Instant::now(), 0); }
    e.1 += 1;
    (max.saturating_sub(e.1), 60 - e.0.elapsed().as_secs().min(59), e.1 > max)
}
/// Demo công khai: xem được mọi thứ, chỉ cho đăng nhập, tính giá và đăng xuất.
fn demo_ok(m: &Method, p: &str) -> bool {
    matches!(*m, Method::GET | Method::HEAD | Method::OPTIONS) || matches!(p, "/api/auth/login" | "/api/auth/staff/login" | "/api/auth/logout" | "/api/public/quote" | "/api/client/notifications/read")
}
pub async fn layer(State(app): State<App>, req: Request, next: Next) -> Response {
    let (m, p) = (req.method().clone(), req.uri().path().to_string());
    if app.cfg.demo && !demo_ok(&m, &p) { return forbidden("bản demo chỉ để xem, không lưu thay đổi").into_response(); }
    let tok = auth::bearer(req.headers()).filter(|_| p.starts_with("/api/client") || p.starts_with("/api/admin") || p.starts_with("/api/ai"));
    let Some(tok) = tok else { return next.run(req).await };
    let id = crypto::sha(&tok);
    let max = app.cfg.rate_per_minute;
    let (left, reset, over) = hit(&id, max);
    let mut r = if over { too_many("gọi API quá nhanh, hãy chậm lại").into_response() } else {
        match req.headers().get("idempotency-key").and_then(|v| v.to_str().ok()).map(str::to_string) {
            Some(k) if m == Method::POST => once(&app, &id, &k, &p, req, next).await.unwrap_or_else(|e| e.into_response()),
            _ => next.run(req).await,
        }
    };
    let h = r.headers_mut();
    for (k, v) in [("ratelimit-limit", max), ("ratelimit-remaining", left), ("ratelimit-reset", reset)] { h.insert(k, HeaderValue::from(v)); }
    if over { h.insert("retry-after", HeaderValue::from(reset)); }
    r
}
/// Gửi lại cùng khoá và cùng nội dung thì nhận đúng kết quả lần đầu; không chạy lại thao tác.
async fn once(app: &App, who: &str, key: &str, path: &str, req: Request, next: Next) -> Res<Response> {
    if key.len() > 200 || key.is_empty() { return Err(bad("Idempotency-Key cần từ 1 đến 200 ký tự")); }
    let (parts, body) = req.into_parts();
    let b = to_bytes(body, 20 << 20).await.map_err(|_| bad("nội dung quá lớn"))?;
    let (k, bh) = (crypto::sha(&format!("{who}\n{path}\n{key}")), crypto::sha(&hex::encode(&b)));
    let new = sqlx::query("INSERT INTO idempotency(key,body_hash) VALUES($1,$2) ON CONFLICT(key) DO UPDATE SET body_hash=$2,status=NULL,response_enc=NULL,created_at=now() WHERE idempotency.created_at<now()-interval '24 hours'").bind(&k).bind(&bh).execute(&app.db).await?.rows_affected() == 1;
    if !new {
        let r = sqlx::query("SELECT body_hash,status,response_enc FROM idempotency WHERE key=$1").bind(&k).fetch_one(&app.db).await?;
        if r.get::<String, _>(0) != bh { return Err(AppError { status: StatusCode::UNPROCESSABLE_ENTITY, code: "idempotency_mismatch", message: "Idempotency-Key này đã dùng cho nội dung khác".into() }); }
        let Some(st) = r.get::<Option<i32>, _>(1) else { return Err(AppError { status: StatusCode::CONFLICT, code: "in_progress", message: "yêu cầu với khoá này đang được xử lý".into() }) };
        let text = app.vault.open_opt(r.get::<Option<&str>, _>(2))?;
        return Ok((StatusCode::from_u16(st as u16).unwrap_or(StatusCode::OK), [("content-type", "application/json"), ("idempotent-replayed", "true")], text).into_response());
    }
    // Chạy tách khỏi kết nối: khách ngắt giữa chừng thì kết quả vẫn được ghi lại.
    let a = app.clone();
    tokio::spawn(async move {
        let r = next.run(Request::from_parts(parts, Body::from(b))).await;
        let (p, body) = r.into_parts();
        let out = to_bytes(body, 32 << 20).await.map_err(anyhow::Error::from)?;
        // Xác thực hỏng hoặc bị giới hạn thì thao tác chưa chạy, cho phép thử lại. Lỗi 5xx giữ lại: có thể đã chạy một phần.
        if matches!(p.status.as_u16(), 401 | 403 | 429) { sqlx::query("DELETE FROM idempotency WHERE key=$1").bind(&k).execute(&a.db).await?; }
        else { sqlx::query("UPDATE idempotency SET status=$2,response_enc=$3 WHERE key=$1").bind(&k).bind(p.status.as_u16() as i32).bind(a.vault.seal(&String::from_utf8_lossy(&out))).execute(&a.db).await?; }
        Ok::<_, AppError>(Response::from_parts(p, Body::from(out)))
    }).await.map_err(anyhow::Error::from)?
}
#[cfg(test)]
mod tests {
    #[test]
    fn counts() {
        for i in 0..3 { let (l, _, o) = super::hit("t-count", 3); assert_eq!((l, o), (2 - i, false)); }
        assert!(super::hit("t-count", 3).2);
    }
}
