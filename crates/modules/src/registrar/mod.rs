//! Module tên miền. Các nhà đăng ký dùng API HTTP đơn giản nằm trong `connectors/*.json`.
mod epp;
use crate::{cfg_err, f, Meta, Result};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct RegistrarCtx {
    pub hostname: String,
    pub username: String,
    pub secret: String,
    pub config: Value,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Contact {
    pub first_name: String,
    pub last_name: String,
    pub company: String,
    pub email: String,
    /// Dạng quốc tế `+84.901234567`.
    pub phone: String,
    pub address: String,
    pub city: String,
    pub state: String,
    pub postcode: String,
    pub country: String,
    /// CCCD hoặc mã số thuế: bắt buộc với tên miền .vn.
    pub id_number: String,
    pub birthday: String,
}
#[derive(Debug, Clone, Default)]
pub struct DomainCtx {
    pub name: String,
    pub years: i32,
    pub privacy: bool,
    pub epp: String,
    pub nameservers: Vec<String>,
    pub contact: Contact,
    pub data: Value,
    pub expires_at: Option<DateTime<Utc>>,
}
#[derive(Debug, Clone, Default)]
pub struct DomainOutcome {
    pub data: Value,
    pub expires_at: Option<DateTime<Utc>>,
    pub status: Option<String>,
    pub epp: Option<String>,
    pub nameservers: Option<Vec<String>>,
    pub locked: Option<bool>,
    pub available: Option<bool>,
    pub view: Value,
}
/// Các `op`: test, check, register, transfer, renew, sync, nameservers, contacts, lock, unlock, privacy, epp.
#[async_trait]
pub trait Registrar: Send + Sync {
    fn meta(&self) -> Meta;
    async fn call(&self, r: &RegistrarCtx, d: &DomainCtx, op: &str, args: &Value) -> Result<DomainOutcome>;
}
pub fn all() -> Vec<Arc<dyn Registrar>> {
    vec![Arc::new(Manual), Arc::new(epp::Epp)]
}

/// Nhân viên tự làm trên trang nhà đăng ký; hệ thống chỉ ghi nhận.
struct Manual;
#[async_trait]
impl Registrar for Manual {
    fn meta(&self) -> Meta {
        Meta::new("manual_registrar", "Xử lý thủ công", "registrar").desc("Báo cho nhân viên xử lý; hạn dùng tính theo số năm.").ops(&["test", "register", "transfer", "renew", "nameservers", "lock", "unlock"], &[])
    }
    async fn call(&self, _: &RegistrarCtx, d: &DomainCtx, op: &str, _: &Value) -> Result<DomainOutcome> {
        let from = if op == "renew" { d.expires_at.unwrap_or_else(Utc::now) } else { Utc::now() };
        Ok(match op {
            "register" | "renew" | "transfer" => DomainOutcome { expires_at: Some(add_years(from, d.years)), view: json!({"manual": true}), ..Default::default() },
            "lock" => DomainOutcome { locked: Some(true), ..Default::default() },
            "unlock" => DomainOutcome { locked: Some(false), ..Default::default() },
            "test" | "nameservers" => DomainOutcome::default(),
            o => return Err(crate::ModError::Unsupported(o.into())),
        })
    }
}
pub fn add_years(t: DateTime<Utc>, y: i32) -> DateTime<Utc> {
    t.checked_add_months(chrono::Months::new(12 * y.max(0) as u32)).unwrap_or(t)
}
/// `shop.com.vn` -> (`shop`, `com.vn`).
pub fn split_domain(d: &str) -> (String, String) {
    d.split_once('.').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((d.to_string(), String::new()))
}
/// Hiểu RFC 3339, `YYYY-MM-DD`, `YYYY-MM-DD HH:MM:SS`, `MM/DD/YYYY` và epoch.
pub fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some(t.to_utc());
    }
    if let Ok(n) = s.parse::<i64>() {
        return DateTime::from_timestamp(if n > 100_000_000_000 { n / 1000 } else { n }, 0);
    }
    if let Ok(t) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return Some(t.and_utc());
    }
    ["%Y-%m-%d", "%m/%d/%Y"].iter().find_map(|p| chrono::NaiveDate::parse_from_str(s.split(['T', ' ']).next()?, p).ok()).and_then(|d| d.and_hms_opt(0, 0, 0)).map(|t| t.and_utc())
}
/// Tên miền ASCII/punycode hợp lệ, có ít nhất hai nhãn.
pub fn valid_domain(d: &str) -> bool {
    d.len() <= 253 && d.contains('.') && d.split('.').all(|l| !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
}
pub(crate) fn epp_fields() -> Vec<crate::Field> {
    vec![
        f("client_cert", "Chứng thư máy khách (PEM)").kind("textarea"),
        f("client_key", "Khoá riêng (PEM)").kind("password"),
        f("ca_pem", "CA của registry (PEM)").kind("textarea"),
        f("contact_prefix", "Tiền tố mã liên hệ").def("HTC"),
    ]
}
pub(crate) fn need(v: &str, what: &str) -> Result<()> {
    if v.is_empty() { Err(cfg_err(format!("thiếu {what}"))) } else { Ok(()) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_and_names() {
        assert!(parse_time("2027-01-02T03:04:05Z").is_some());
        assert_eq!(parse_time("01/31/2028").unwrap().to_rfc3339(), "2028-01-31T00:00:00+00:00");
        assert!(parse_time("1800000000").is_some());
        assert!(valid_domain("xn--abc.com.vn") && !valid_domain("a_b.vn") && !valid_domain("abc") && !valid_domain("-a.vn"));
    }
}
