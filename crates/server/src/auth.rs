//! Phiên đăng nhập, khoá API, phân quyền và giới hạn thử mật khẩu.
use crate::{crypto, error::*, state::App};
use axum::{extract::{ConnectInfo, FromRequestParts}, http::{request::Parts, HeaderMap}};
use chrono::{Duration, Utc};
use sqlx::Row;
use std::net::SocketAddr;

#[derive(Debug, Clone)]
pub struct Staff { pub id: i64, pub name: String, pub email: String, pub perms: Vec<String>, pub reseller_id: Option<i64>, pub ip: String, pub api_key: bool }
#[derive(Debug, Clone)]
pub struct Client { pub id: i64, pub contact_id: Option<i64>, pub perms: Vec<String>, pub impersonator: Option<i64>, pub ip: String, pub api_key: bool }

pub fn allowed(perms: &[String], need: &str) -> bool {
    perms.iter().any(|p| p == "*" || p == need || p.strip_suffix(".*").is_some_and(|x| need.split('.').next() == Some(x)))
}
impl Staff {
    pub fn need(&self, p: &str) -> Res<()> {
        if self.reseller_id.is_some() { return Err(forbidden("tài khoản đại lý không dùng được chức năng này")); }
        if allowed(&self.perms, p) { Ok(()) } else { Err(forbidden(format!("thiếu quyền {p}"))) }
    }
}
impl Client {
    /// Chủ tài khoản có mọi quyền; liên hệ phụ và khoá API chỉ có quyền được cấp.
    pub fn need(&self, p: &str) -> Res<()> {
        if p == "orders" { self.own_money()?; }
        if (self.contact_id.is_none() && !self.api_key) || allowed(&self.perms, p) { Ok(()) } else { Err(forbidden(format!("thiếu quyền {p}"))) }
    }
    /// Thao tác nhạy cảm: không cho nhân viên đang đăng nhập hộ hoặc khoá API làm thay.
    pub fn owner_only(&self) -> Res<()> {
        if self.impersonator.is_some() || self.api_key || self.contact_id.is_some() { Err(forbidden("chỉ chủ tài khoản tự đăng nhập mới làm được")) } else { Ok(()) }
    }
    /// Đại lý vào tài khoản khách để hỗ trợ: không được mua, trả tiền, gia hạn hay huỷ thay khách.
    pub fn own_money(&self) -> Res<()> { if self.impersonator == Some(0) { Err(forbidden("đại lý đang xem tài khoản khách thì không được mua, trả tiền hay huỷ dịch vụ")) } else { Ok(()) } }
    pub fn actor(&self) -> (&'static str, Option<i64>) {
        match self.impersonator { Some(0) => ("reseller_as_client", Some(self.id)), Some(s) => ("staff_as_client", Some(s)), None => ("client", Some(self.id)) }
    }
}
pub fn client_ip(h: &HeaderMap, peer: Option<SocketAddr>, trusted: usize) -> String {
    if trusted > 0 {
        let l: Vec<&str> = h.get_all("x-forwarded-for").iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(',')).map(|s| s.trim()).collect();
        // Lấy phần tử do proxy tin cậy ngoài cùng ghi, không tin phần khách tự đặt.
        if let Some(ip) = l.len().checked_sub(trusted).and_then(|i| l.get(i)) { if ip.parse::<std::net::IpAddr>().is_ok() { return ip.to_string(); } }
    }
    peer.map(|p| p.ip().to_string()).unwrap_or_default()
}
pub struct Ip(pub String);
impl FromRequestParts<App> for Ip {
    type Rejection = AppError;
    async fn from_request_parts(p: &mut Parts, app: &App) -> Result<Self, AppError> {
        Ok(Ip(client_ip(&p.headers, p.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0), app.cfg.trusted_proxies)))
    }
}
pub fn bearer(h: &HeaderMap) -> Option<String> {
    h.get("authorization")?.to_str().ok()?.strip_prefix("Bearer ").map(|s| s.trim().to_string())
}
struct Found { id: i64, contact: Option<i64>, imp: Option<i64>, scopes: Option<Vec<String>> }
async fn lookup(app: &App, tok: &str, kind: &str, ip: &str) -> Res<Found> {
    let h = crypto::sha(tok);
    if tok.starts_with("cmpk_") {
        let r = sqlx::query("UPDATE api_keys SET last_used_at=now() WHERE key_hash=$1 AND kind=$2 AND (expires_at IS NULL OR expires_at>now()) RETURNING subject_id,scopes,ip_allow").bind(&h).bind(kind).fetch_optional(&app.db).await?.ok_or_else(|| unauth("khoá API không hợp lệ hoặc đã hết hạn"))?;
        let allow: Vec<String> = r.get("ip_allow");
        if !allow.is_empty() && !allow.iter().any(|a| a == ip) { return Err(forbidden("IP không được phép dùng khoá này")); }
        return Ok(Found { id: r.get("subject_id"), contact: None, imp: None, scopes: Some(r.get("scopes")) });
    }
    let r = sqlx::query("SELECT subject_id,contact_id,impersonator_id FROM sessions WHERE token_hash=$1 AND kind=$2 AND expires_at>now()").bind(&h).bind(kind).fetch_optional(&app.db).await?.ok_or_else(|| unauth("phiên đăng nhập đã hết hạn"))?;
    Ok(Found { id: r.get(0), contact: r.get(1), imp: r.get(2), scopes: None })
}
impl FromRequestParts<App> for Staff {
    type Rejection = AppError;
    async fn from_request_parts(p: &mut Parts, app: &App) -> Result<Self, AppError> {
        let ip = Ip::from_request_parts(p, app).await?.0;
        let f = lookup(app, &bearer(&p.headers).ok_or_else(|| unauth("cần đăng nhập"))?, "staff", &ip).await?;
        staff_by_id(app, f.id, f.scopes, ip).await
    }
}
pub async fn staff_by_id(app: &App, id: i64, scopes: Option<Vec<String>>, ip: String) -> Res<Staff> {
    let r = sqlx::query("SELECT s.id,s.name,s.email,s.reseller_id,r.permissions FROM staff s JOIN roles r ON r.id=s.role_id WHERE s.id=$1 AND s.active").bind(id).fetch_optional(&app.db).await?.ok_or_else(|| unauth("tài khoản đã bị khoá"))?;
    let role: Vec<String> = r.get("permissions");
    let api_key = scopes.is_some();
    // Khoá API không bao giờ rộng hơn vai trò hiện tại của người tạo.
    let perms = match scopes { Some(s) => s.into_iter().filter(|x| allowed(&role, x)).collect(), None => role };
    Ok(Staff { id: r.get("id"), name: r.get("name"), email: r.get("email"), perms, reseller_id: r.get("reseller_id"), ip, api_key })
}
impl FromRequestParts<App> for Client {
    type Rejection = AppError;
    async fn from_request_parts(p: &mut Parts, app: &App) -> Result<Self, AppError> {
        let ip = Ip::from_request_parts(p, app).await?.0;
        let f = lookup(app, &bearer(&p.headers).ok_or_else(|| unauth("cần đăng nhập"))?, "client", &ip).await?;
        let st: Option<String> = sqlx::query_scalar("SELECT status FROM clients WHERE id=$1").bind(f.id).fetch_optional(&app.db).await?;
        if st.as_deref() != Some("active") { return Err(unauth("tài khoản không hoạt động")); }
        let mut perms = f.scopes.clone().unwrap_or_default();
        if let Some(c) = f.contact {
            perms = sqlx::query_scalar("SELECT permissions FROM client_contacts WHERE id=$1 AND client_id=$2 AND active").bind(c).bind(f.id).fetch_optional(&app.db).await?.ok_or_else(|| unauth("liên hệ đã bị khoá"))?;
        }
        Ok(Client { id: f.id, contact_id: f.contact, perms, impersonator: f.imp, ip, api_key: f.scopes.is_some() })
    }
}
pub async fn new_session(app: &App, kind: &str, id: i64, contact: Option<i64>, imp: Option<i64>, ip: &str, ua: &str) -> Res<String> {
    let t = crypto::token("cmps_");
    let ttl = if imp.is_some() { Duration::hours(1) } else if kind == "staff" { Duration::hours(12) } else { Duration::days(14) };
    sqlx::query("INSERT INTO sessions(token_hash,kind,subject_id,contact_id,impersonator_id,ip,user_agent,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)").bind(crypto::sha(&t)).bind(kind).bind(id).bind(contact).bind(imp).bind(ip).bind(ua.chars().take(300).collect::<String>()).bind(Utc::now() + ttl).execute(&app.db).await?;
    Ok(t)
}
/// Giới hạn theo khoá: tối đa `max` lần trong `mins` phút. Ghi nhận luôn lần này.
pub async fn throttle(app: &App, key: &str, max: i64, mins: i32) -> Res<()> {
    let n: i64 = sqlx::query_scalar("WITH i AS (INSERT INTO login_attempts(key) VALUES($1)) SELECT count(*) FROM login_attempts WHERE key=$1 AND created_at > now() - make_interval(mins => $2)").bind(key).bind(mins).fetch_one(&app.db).await?;
    if n >= max { Err(too_many("thử quá nhiều lần, hãy đợi ít phút")) } else { Ok(()) }
}
pub fn check_new_password(p: &str) -> Res<()> {
    let n = p.chars().count();
    if !(10..=200).contains(&n) || !p.chars().any(|c| c.is_alphabetic()) || !p.chars().any(|c| !c.is_alphabetic()) { return Err(bad("mật khẩu cần ít nhất 10 ký tự, gồm chữ và số hoặc ký hiệu")); }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn perms_and_ip() {
        let p = vec!["billing.*".to_string(), "clients.read".into()];
        assert!(allowed(&p, "billing.refund") && allowed(&p, "clients.read") && !allowed(&p, "clients.write"));
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", "6.6.6.6, 1.2.3.4".parse().unwrap());
        let peer = Some("10.0.0.1:1".parse().unwrap());
        assert_eq!(client_ip(&h, peer, 0), "10.0.0.1");
        assert_eq!(client_ip(&h, peer, 1), "1.2.3.4");
    }
}
