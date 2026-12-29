use crate::{remote, Ctx, ModError, Result, ServerCtx};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde_json::Value;
use std::time::Duration;

pub fn client(s: &ServerCtx) -> Result<Client> {
    let mut b = Client::builder()
        .timeout(Duration::from_secs(90))
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("cmp-connector/1.0");
    if let Some(pem) = s.ca_pem.as_deref().filter(|p| !p.trim().is_empty()) {
        let c = reqwest::Certificate::from_pem(pem.as_bytes()).map_err(|e| ModError::Config(format!("chứng chỉ CA: {e}")))?;
        b = b.add_root_certificate(c);
    } else if !s.verify_tls {
        b = b.danger_accept_invalid_certs(true);
    }
    b.build().map_err(|e| ModError::Config(e.to_string()))
}
pub fn plain() -> Client {
    Client::builder().timeout(Duration::from_secs(40)).connect_timeout(Duration::from_secs(10)).user_agent("cmp-connector/1.0").build().expect("http client")
}
pub fn net(e: reqwest::Error) -> ModError {
    let e = e.without_url(); // URL có thể chứa khoá
    if e.is_connect() || e.is_builder() {
        ModError::Connect(chain(&e))
    } else {
        ModError::Ambiguous(chain(&e))
    }
}
fn chain(e: &dyn std::error::Error) -> String {
    let mut s = e.to_string();
    let mut c = e.source();
    while let Some(x) = c {
        s = format!("{s}: {x}");
        c = x.source();
    }
    s
}
pub async fn send(rb: RequestBuilder) -> Result<Response> {
    rb.send().await.map_err(net)
}
/// Gửi và đọc JSON; mã HTTP lỗi biến thành `ModError` kèm thông điệp của hệ thống đích.
pub async fn json(rb: RequestBuilder) -> Result<Value> {
    let (st, body) = text_any(rb).await?;
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    if !st.is_success() {
        return Err(http_err(st, &body, &v));
    }
    if v.is_null() && !body.trim().is_empty() && body.trim() != "null" {
        return Err(remote(format!("phản hồi không phải JSON: {}", clip(&body))));
    }
    Ok(v)
}
pub async fn text(rb: RequestBuilder) -> Result<String> {
    let (st, body) = text_any(rb).await?;
    if !st.is_success() {
        return Err(http_err(st, &body, &Value::Null));
    }
    Ok(body)
}
pub async fn text_any(rb: RequestBuilder) -> Result<(StatusCode, String)> {
    let r = send(rb).await?;
    let st = r.status();
    Ok((st, r.text().await.map_err(net)?))
}
pub fn http_err(st: StatusCode, body: &str, v: &Value) -> ModError {
    let msg = ["message", "error.message", "error", "errors", "errortext", "reason", "detail", "faultstring"]
        .iter()
        .map(|p| crate::val_str(crate::path(v, p)))
        .find(|s| !s.is_empty() && s != "{}")
        .unwrap_or_else(|| body.to_string());
    let msg = format!("HTTP {} {}", st.as_u16(), clip(&msg));
    if st == StatusCode::NOT_FOUND { ModError::NotFound(msg) } else { remote(msg) }
}
pub fn clip(s: &str) -> String {
    s.trim().chars().take(400).collect()
}
/// Chờ tới khi `check` trả về Some, tối đa `secs`.
pub async fn poll<T, F, Fut>(secs: u64, every_ms: u64, mut check: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<Option<T>>>,
{
    let end = tokio::time::Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(v) = check().await? {
            return Ok(v);
        }
        if tokio::time::Instant::now() > end {
            return Err(ModError::Ambiguous(format!("quá {secs}s chưa xong")));
        }
        tokio::time::sleep(Duration::from_millis(every_ms)).await;
    }
}
impl Ctx {
    pub fn http(&self) -> Result<Client> {
        client(&self.server)
    }
}
