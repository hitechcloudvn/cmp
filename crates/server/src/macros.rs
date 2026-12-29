//! Truy vấn trả JSON và lệnh ghi ngắn gọn.
#[macro_export]
macro_rules! rows { ($db:expr, $sql:expr $(, $b:expr)*) => { sqlx::query_scalar::<_, serde_json::Value>(&format!("SELECT coalesce(json_agg(x),'[]')::jsonb FROM ({}) x", $sql))$(.bind($b))*.fetch_one($db).await? }; }
#[macro_export]
macro_rules! row { ($db:expr, $sql:expr $(, $b:expr)*) => { sqlx::query_scalar::<_, serde_json::Value>(&format!("SELECT row_to_json(x)::jsonb FROM ({}) x", $sql))$(.bind($b))*.fetch_optional($db).await?.ok_or_else(|| $crate::error::not_found("không tìm thấy"))? }; }
#[macro_export]
macro_rules! exec { ($db:expr, $sql:expr $(, $b:expr)*) => { sqlx::query($sql)$(.bind($b))*.execute($db).await?.rows_affected() }; }
