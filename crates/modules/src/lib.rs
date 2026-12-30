//! Lớp kết nối của HiTechCloud CMP.
//!
//! Crate này không biết gì về cơ sở dữ liệu: nhận ngữ cảnh, gọi hệ thống ngoài, trả kết quả.
//! Có ba họ: [`provision`] (máy chủ/dịch vụ/DNS), [`registrar`] (tên miền) và [`gateway`] (thanh toán).
//! Kết nối viết bằng JSON (thư mục `connectors/`) chạy qua [`declarative`], không cần biên dịch lại.

pub mod declarative;
pub mod gateway;
pub mod http;
pub mod provision;
pub mod registrar;
pub mod xml;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, thiserror::Error)]
pub enum ModError {
    #[error("module không hỗ trợ thao tác `{0}`")]
    Unsupported(String),
    #[error("cấu hình thiếu hoặc sai: {0}")]
    Config(String),
    /// Yêu cầu chắc chắn chưa tới được hệ thống đích: thử lại an toàn.
    #[error("không kết nối được: {0}")]
    Connect(String),
    /// Không rõ hệ thống đích đã xử lý hay chưa: KHÔNG tự thử lại thao tác tạo.
    #[error("mất kết nối giữa chừng, chưa rõ kết quả: {0}")]
    Ambiguous(String),
    #[error("hệ thống đích từ chối: {0}")]
    Remote(String),
    #[error("không tìm thấy trên hệ thống đích: {0}")]
    NotFound(String),
    /// Đã làm được một phần; `data` phải được lưu lại để lần sau làm tiếp.
    #[error("mới làm xong một phần: {message}")]
    Partial { data: Value, message: String },
}
pub type Result<T> = std::result::Result<T, ModError>;

impl ModError {
    /// Có thể tự động chạy lại một thao tác tạo mới hay không.
    pub fn retry_create(&self) -> bool {
        matches!(self, Self::Connect(_) | Self::Partial { .. })
    }
}
pub fn cfg_err(s: impl Into<String>) -> ModError {
    ModError::Config(s.into())
}
pub fn remote(s: impl Into<String>) -> ModError {
    ModError::Remote(s.into())
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Field {
    pub key: String,
    pub label: String,
    /// text | password | number | bool | select | textarea
    #[serde(default = "text", rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub default: Value,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub help: String,
}
fn text() -> String {
    "text".into()
}
pub fn f(key: &str, label: &str) -> Field {
    Field { key: key.into(), label: label.into(), kind: text(), ..Default::default() }
}
impl Field {
    pub fn req(mut self) -> Self {
        self.required = true;
        self
    }
    pub fn kind(mut self, k: &str) -> Self {
        self.kind = k.into();
        self
    }
    pub fn opts(mut self, o: &[&str]) -> Self {
        self.kind = "select".into();
        self.options = o.iter().map(|s| s.to_string()).collect();
        self
    }
    pub fn def(mut self, v: impl Into<Value>) -> Self {
        self.default = v.into();
        self
    }
    pub fn help(mut self, h: &str) -> Self {
        self.help = h.into();
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Meta {
    pub id: String,
    pub name: String,
    /// hosting | vm | baremetal | storage | kubernetes | network | license | saas | dns | registrar | gateway
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub server_fields: Vec<Field>,
    #[serde(default)]
    pub product_fields: Vec<Field>,
    #[serde(default)]
    pub ops: Vec<String>,
    /// Thao tác khách được tự bấm trong cổng khách hàng.
    #[serde(default)]
    pub client_ops: Vec<String>,
    /// native | declarative
    #[serde(default)]
    pub source: String,
    /// `beta`: chưa kiểm chứng với hệ thống thật.
    #[serde(default)]
    pub stage: String,
}
impl Meta {
    pub fn new(id: &str, name: &str, category: &str) -> Self {
        Meta { id: id.into(), name: name.into(), category: category.into(), source: "native".into(), stage: "beta".into(), ..Default::default() }
    }
    pub fn desc(mut self, d: &str) -> Self {
        self.description = d.into();
        self
    }
    pub fn server(mut self, v: Vec<Field>) -> Self {
        self.server_fields = v;
        self
    }
    pub fn product(mut self, v: Vec<Field>) -> Self {
        self.product_fields = v;
        self
    }
    pub fn ops(mut self, all: &[&str], client: &[&str]) -> Self {
        self.ops = all.iter().chain(client).map(|s| s.to_string()).collect();
        self.client_ops = client.iter().map(|s| s.to_string()).collect();
        self
    }
    pub fn supports(&self, op: &str) -> bool {
        self.ops.iter().any(|o| o == op)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ServerCtx {
    pub id: i64,
    pub hostname: String,
    pub port: Option<u16>,
    pub username: String,
    pub secret: String,
    pub verify_tls: bool,
    pub ca_pem: Option<String>,
    pub config: Value,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct ClientCtx {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub company: String,
    pub phone: String,
    pub address: String,
    pub city: String,
    pub country: String,
}
#[derive(Debug, Clone, Default)]
pub struct ServiceCtx {
    pub id: i64,
    pub name: String,
    pub domain: String,
    pub username: String,
    pub password: String,
    /// module_config của sản phẩm, đã trộn với tuỳ chọn khách chọn.
    pub config: Value,
    pub data: Value,
    pub ips: Vec<IpLease>,
    pub ssh_keys: Vec<String>,
    pub client: ClientCtx,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct IpLease {
    pub address: String,
    pub prefix: u8,
    pub gateway: String,
    pub vlan: Option<i32>,
    pub bridge: String,
    pub dns: Vec<String>,
}
#[derive(Debug, Clone, Default)]
pub struct Ctx {
    pub server: ServerCtx,
    pub service: ServiceCtx,
}

impl Ctx {
    pub fn cfg(&self, key: &str) -> String {
        val_str(&self.service.config[key])
    }
    pub fn cfg_or(&self, key: &str, default: &str) -> String {
        let v = self.cfg(key);
        if v.is_empty() { default.into() } else { v }
    }
    pub fn cfg_i64(&self, key: &str, default: i64) -> i64 {
        self.cfg(key).parse().unwrap_or(default)
    }
    pub fn srv(&self, key: &str) -> String {
        val_str(&self.server.config[key])
    }
    pub fn data(&self, key: &str) -> String {
        val_str(&self.service.data[key])
    }
    pub fn remote_id(&self) -> Result<String> {
        let v = self.data("remote_id");
        if v.is_empty() { Err(ModError::NotFound("dịch vụ chưa có mã trên hệ thống đích".into())) } else { Ok(v) }
    }
    pub fn base_url(&self, default_port: u16) -> String {
        let h = self.server.hostname.trim_end_matches('/');
        if h.starts_with("http://") || h.starts_with("https://") {
            return h.into();
        }
        format!("https://{}:{}", h, self.server.port.unwrap_or(default_port))
    }
    /// Tên máy chủ hợp lệ, luôn duy nhất theo mã dịch vụ.
    pub fn hostname(&self) -> String {
        let s: String = self.service.domain.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.').collect();
        let s = s.trim_matches(|c| c == '-' || c == '.').to_string();
        if s.is_empty() { format!("htc-{}", self.service.id) } else { s }
    }
}
pub fn val_str(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        o => o.to_string(),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub metric: String,
    pub value: f64,
    /// `true` khi là số luỹ kế/hiện tại, `false` khi là phần phát sinh thêm.
    pub gauge: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    /// Trộn vào `services.data`.
    pub data: Value,
    pub username: Option<String>,
    pub password: Option<String>,
    pub ips: Vec<String>,
    pub power: Option<String>,
    /// Trả về cho người gọi, không lưu.
    pub view: Value,
    pub usage: Vec<Usage>,
}
impl Outcome {
    pub fn ok() -> Self {
        Self::default()
    }
    pub fn data(v: Value) -> Self {
        Outcome { data: v, ..Default::default() }
    }
    pub fn view(v: Value) -> Self {
        Outcome { view: v, ..Default::default() }
    }
    pub fn power(p: &str) -> Self {
        Outcome { power: Some(p.into()), ..Default::default() }
    }
}

/// Các `op` chuẩn: test, create, suspend, unsuspend, terminate, change_package, change_password, renew, usage, status, sso,
/// start, stop, shutdown, reboot, rescue, reinstall, console, snapshot_create, snapshot_delete, snapshot_restore, snapshot_list,
/// backup_create, backup_restore, backup_delete, firewall_sync, ha_set, migrate, inventory, templates,
/// zone_create, zone_delete, zone_sync (DNS).
#[async_trait]
pub trait Module: Send + Sync {
    fn meta(&self) -> Meta;
    async fn call(&self, ctx: &Ctx, op: &str, args: &Value) -> Result<Outcome>;
}

#[derive(Clone, Default)]
pub struct Registry {
    pub modules: BTreeMap<String, Arc<dyn Module>>,
    pub registrars: BTreeMap<String, Arc<dyn registrar::Registrar>>,
    pub gateways: BTreeMap<String, Arc<dyn gateway::Gateway>>,
    pub errors: Vec<String>,
}
impl Registry {
    /// Nạp module gốc, rồi các manifest JSON trong `dirs`. Manifest không được ghi đè module gốc.
    pub fn load(dirs: &[std::path::PathBuf]) -> Self {
        let mut r = Registry::default();
        for m in provision::all() {
            r.modules.insert(m.meta().id, m);
        }
        for m in registrar::all() {
            r.registrars.insert(m.meta().id, m);
        }
        for g in gateway::all() {
            r.gateways.insert(g.meta().id, g);
        }
        for d in dirs {
            // Cổng thanh toán khai báo nằm trong thư mục con `gateways`.
            let Ok(gs) = std::fs::read_dir(d.join("gateways")) else { continue };
            let mut paths: Vec<_> = gs.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
            paths.sort();
            for p in paths {
                match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| gateway::declared::Declared::parse(&s)) {
                    Ok(g) if !r.gateways.contains_key(&g.m.id) => { r.gateways.insert(g.m.id.clone(), Arc::new(g)); }
                    Ok(g) => r.errors.push(format!("{}: trùng mã `{}`", p.display(), g.m.id)),
                    Err(e) => r.errors.push(format!("{}: {e}", p.display())),
                }
            }
        }
        for d in dirs {
            let Ok(rd) = std::fs::read_dir(d) else { continue };
            let mut paths: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
            paths.sort();
            for p in paths {
                let res = std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| declarative::Connector::parse(&s));
                match res {
                    Ok(c) => {
                        let id = c.meta().id.clone();
                        if r.modules.contains_key(&id) || r.registrars.contains_key(&id) {
                            r.errors.push(format!("{}: trùng mã `{id}`", p.display()));
                        } else if c.manifest.meta.category == "registrar" {
                            r.registrars.insert(id, Arc::new(c));
                        } else {
                            r.modules.insert(id, Arc::new(c));
                        }
                    }
                    Err(e) => r.errors.push(format!("{}: {e}", p.display())),
                }
            }
        }
        r
    }
    pub fn module(&self, id: &str) -> Result<Arc<dyn Module>> {
        self.modules.get(id).cloned().ok_or_else(|| cfg_err(format!("không có module `{id}`")))
    }
}

/// Trộn nông `b` vào `a`.
pub fn merge(a: &mut Value, b: &Value) {
    if !a.is_object() {
        *a = Value::Object(Map::new());
    }
    if let (Some(a), Some(b)) = (a.as_object_mut(), b.as_object()) {
        for (k, v) in b {
            a.insert(k.clone(), v.clone());
        }
    }
}
/// Lấy giá trị theo đường dẫn `a.b.0.c`.
pub fn path<'a>(v: &'a Value, p: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    if p.is_empty() {
        return v;
    }
    let mut cur = v;
    for part in p.split('.') {
        cur = match cur {
            Value::Object(o) => o.get(part).unwrap_or(&NULL),
            Value::Array(a) => match part.split_once('=') {
                // `links.rel=PAY.href`: phần tử đầu tiên có trường khớp.
                Some((k, w)) => a.iter().find(|x| val_str(&x[k]) == w),
                None if part == "last" => a.last(),
                None => part.parse::<usize>().ok().and_then(|i| a.get(i)),
            }
            .unwrap_or(&NULL),
            _ => &NULL,
        };
    }
    cur
}
/// Mật khẩu ngẫu nhiên đủ bốn loại ký tự, an toàn khi đặt trong shell/URL.
pub fn gen_password(len: usize) -> String {
    use rand::{seq::SliceRandom, Rng};
    let sets = ["ABCDEFGHJKLMNPQRSTUVWXYZ", "abcdefghijkmnpqrstuvwxyz", "23456789", "_-+="];
    let mut rng = rand::rngs::OsRng;
    let pick = |s: &str, r: &mut rand::rngs::OsRng| s.as_bytes()[r.gen_range(0..s.len())] as char;
    let mut v: Vec<char> = sets.iter().map(|s| pick(s, &mut rng)).collect();
    while v.len() < len.max(12) {
        let s = sets[rng.gen_range(0..3)];
        v.push(pick(s, &mut rng));
    }
    v[1..].shuffle(&mut rng);
    v.into_iter().collect()
}
/// Tên người dùng kiểu cPanel: chữ thường, bắt đầu bằng chữ, tối đa 8 ký tự, thêm mã dịch vụ để không trùng.
pub fn gen_username(domain: &str, id: i64) -> String {
    let base: String = domain.to_lowercase().chars().filter(|c| c.is_ascii_lowercase()).take(4).collect();
    let base = if base.is_empty() || base.starts_with("test") { "htc".to_string() } else { base };
    let mut n = id.max(0) as u64;
    let mut suffix = String::new();
    loop {
        suffix.insert(0, char::from_digit((n % 36) as u32, 36).unwrap());
        n /= 36;
        if n == 0 {
            break;
        }
    }
    let keep = 8usize.saturating_sub(suffix.len()).max(1);
    format!("{}{suffix}", base.chars().take(keep).collect::<String>())
}
pub fn empty() -> Value {
    json!({})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn helpers() {
        assert_eq!(gen_username("vietnam.vn", 37), "viet11");
        assert!(gen_username("x.vn", 99_999_999).len() <= 8);
        assert_ne!(gen_username("abc.vn", 1), gen_username("abc.vn", 2));
        let p = gen_password(20);
        assert_eq!(p.len(), 20);
        assert_eq!(path(&json!({"a":[{"b":1}]}), "a.0.b"), &json!(1));
    }
    #[test]
    fn registry_loads_every_bundled_connector() {
        let r = Registry::load(&[concat!(env!("CARGO_MANIFEST_DIR"), "/../../connectors").into()]);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        for m in r.modules.values() {
            let m = m.meta();
            assert!(m.supports("test") || matches!(m.id.as_str(), "manual" | "ai_plan"), "{} thiếu test", m.id);
        }
    }
}
