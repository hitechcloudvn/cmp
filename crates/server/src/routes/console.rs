//! Chuyển tiếp màn hình VNC giữa trình duyệt và hệ thống ảo hoá. Khoá quản trị không bao giờ ra tới trình duyệt.
use super::*;
use axum::{extract::{ws::{Message, WebSocket, WebSocketUpgrade}, Query}, response::Response};
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use tokio_tungstenite::{tungstenite::{self, client::IntoClientRequest}, Connector};

pub async fn ws(State(app): State<App>, Query(q): Query<HashMap<String, String>>, up: WebSocketUpgrade) -> Result<Response, AppError> {
    let (_, d) = super::account::take(&app, "console", q.get("token").map(|s| s.as_str()).unwrap_or("")).await?;
    let v: Value = serde_json::from_str(&app.vault.open(d["enc"].as_str().unwrap_or(""))?).map_err(|_| bad("vé hỏng"))?;
    Ok(up.protocols(["binary"]).max_message_size(4 << 20).on_upgrade(move |w| async move { if let Err(e) = proxy(w, v).await { tracing::warn!("console: {e:#}"); } }))
}
#[derive(Debug)]
struct NoVerify(std::sync::Arc<rustls::crypto::CryptoProvider>);
impl rustls::client::danger::ServerCertVerifier for NoVerify {
    fn verify_server_cert(&self, _: &rustls::pki_types::CertificateDer<'_>, _: &[rustls::pki_types::CertificateDer<'_>], _: &rustls::pki_types::ServerName<'_>, _: &[u8], _: rustls::pki_types::UnixTime) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> { Ok(rustls::client::danger::ServerCertVerified::assertion()) }
    fn verify_tls12_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> { rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms) }
    fn verify_tls13_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> { rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms) }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> { self.0.signature_verification_algorithms.supported_schemes() }
}
fn tls(v: &Value) -> anyhow::Result<Option<Connector>> {
    let p = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let b = rustls::ClientConfig::builder_with_provider(p.clone()).with_safe_default_protocol_versions()?;
    // Chỉ bỏ kiểm tra chứng chỉ khi quản trị viên đã tắt `verify_tls` cho đúng máy chủ đó.
    let c = if v["verify"] == json!(false) { b.dangerous().with_custom_certificate_verifier(std::sync::Arc::new(NoVerify(p))).with_no_client_auth() } else {
        let mut r = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        if let Some(ca) = v["ca"].as_str() { use rustls::pki_types::pem::PemObject; for c in rustls::pki_types::CertificateDer::pem_slice_iter(ca.as_bytes()).flatten() { r.add(c)?; } }
        b.with_root_certificates(r).with_no_client_auth()
    };
    Ok(Some(Connector::Rustls(std::sync::Arc::new(c))))
}
async fn proxy(w: WebSocket, v: Value) -> anyhow::Result<()> {
    let mut req = s(&v, "upstream").into_client_request()?;
    req.headers_mut().insert("Sec-WebSocket-Protocol", "binary".parse()?);
    if let Some(a) = v["auth"].as_str() { req.headers_mut().insert("Authorization", a.parse()?); }
    let (up, _) = tokio::time::timeout(std::time::Duration::from_secs(15), tokio_tungstenite::connect_async_tls_with_config(req, None, true, tls(&v)?)).await??;
    let ((mut btx, mut brx), (mut utx, mut urx)) = (w.split(), up.split());
    let a = async { while let Some(Ok(m)) = brx.next().await { let m = match m { Message::Binary(b) => tungstenite::Message::Binary(b), Message::Text(t) => tungstenite::Message::Text(t.as_str().into()), Message::Close(_) => break, _ => continue }; if utx.send(m).await.is_err() { break; } } };
    let b = async { while let Some(Ok(m)) = urx.next().await { let m = match m { tungstenite::Message::Binary(b) => Message::Binary(b), tungstenite::Message::Text(t) => Message::Text(t.as_str().into()), tungstenite::Message::Close(_) => break, _ => continue }; if btx.send(m).await.is_err() { break; } } };
    tokio::select! { _ = a => {}, _ = b => {}, _ = tokio::time::sleep(std::time::Duration::from_secs(4 * 3600)) => {} }
    Ok(())
}
