use axum::{http::StatusCode, response::{IntoResponse, Response}, Json};
use serde_json::json;

#[derive(Debug)]
pub struct AppError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}
pub type Res<T = Json<serde_json::Value>> = Result<T, AppError>;
fn mk(status: StatusCode, code: &'static str, m: impl Into<String>) -> AppError {
    AppError { status, code, message: m.into() }
}
pub fn bad(m: impl Into<String>) -> AppError { mk(StatusCode::BAD_REQUEST, "bad_request", m) }
pub fn not_found(m: impl Into<String>) -> AppError { mk(StatusCode::NOT_FOUND, "not_found", m) }
pub fn forbidden(m: impl Into<String>) -> AppError { mk(StatusCode::FORBIDDEN, "forbidden", m) }
pub fn unauth(m: impl Into<String>) -> AppError { mk(StatusCode::UNAUTHORIZED, "unauthorized", m) }
pub fn conflict(m: impl Into<String>) -> AppError { mk(StatusCode::CONFLICT, "conflict", m) }
pub fn too_many(m: impl Into<String>) -> AppError { mk(StatusCode::TOO_MANY_REQUESTS, "too_many_requests", m) }
pub fn payment(m: impl Into<String>) -> AppError { mk(StatusCode::PAYMENT_REQUIRED, "insufficient_funds", m) }

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"error": {"code": self.code, "message": self.message}}))).into_response()
    }
}
impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.message) }
}
impl std::error::Error for AppError {}
impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::RowNotFound = e { return not_found("không tìm thấy"); }
        if let sqlx::Error::Database(d) = &e {
            match d.code().as_deref() {
                Some("23505") => return conflict("dữ liệu bị trùng với bản ghi đã có"),
                Some("23503") => return conflict("bản ghi đang được dùng ở nơi khác hoặc tham chiếu không tồn tại"),
                Some("23514") => return bad(format!("giá trị không hợp lệ ({})", d.constraint().unwrap_or(""))),
                Some("23502") => return bad("thiếu trường bắt buộc"),
                Some(c) if c.starts_with("22") => return bad(format!("dữ liệu sai định dạng: {}", d.message())),
                _ => {}
            }
        }
        tracing::error!("db: {e}");
        mk(StatusCode::INTERNAL_SERVER_ERROR, "internal", "lỗi hệ thống")
    }
}
impl From<anyhow::Error> for AppError {
    fn from(e: anyhow::Error) -> Self {
        match e.downcast::<AppError>() {
            Ok(a) => a,
            Err(e) => match e.downcast::<sqlx::Error>() {
                Ok(s) => s.into(),
                Err(e) => { tracing::error!("{e:#}"); mk(StatusCode::INTERNAL_SERVER_ERROR, "internal", "lỗi hệ thống") }
            },
        }
    }
}
impl From<htc_modules::ModError> for AppError {
    fn from(e: htc_modules::ModError) -> Self {
        use htc_modules::ModError::*;
        match e {
            Unsupported(_) | Config(_) => bad(e.to_string()),
            NotFound(_) => not_found(e.to_string()),
            _ => mk(StatusCode::BAD_GATEWAY, "upstream", e.to_string()),
        }
    }
}
