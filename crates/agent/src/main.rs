//! HiTechCloud Agent: chạy trên node, nhận lệnh có chữ ký từ CMP và gọi thẳng công cụ của hệ điều hành.
mod incus;
mod kvm;
mod net;
mod vz;
use anyhow::{anyhow, bail, Result};
use axum::{body::Bytes, extract::{ws::{Message, WebSocketUpgrade}, Path, State}, http::HeaderMap, response::{IntoResponse, Response}, routing::{get, post}, Json, Router};
use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use htc_modules::{val_str, IpLease, Outcome};
use serde_json::{json, Value};
use std::{collections::HashMap, path::PathBuf, process::Stdio, sync::Arc, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, sync::Mutex};

#[derive(Parser, Clone)]
#[command(name = "htc-agent", version, about = "Agent chạy trên node của HiTechCloud CMP")]
pub struct Cfg {
    /// Khoá chung với CMP (ô “Mật khẩu/khoá” của máy chủ), ít nhất 32 ký tự
    #[arg(long, env = "HTC_AGENT_SECRET", hide_env_values = true)]
    secret: String,
    #[arg(long, env = "HTC_AGENT_BIND", default_value = "0.0.0.0:9443")]
    bind: std::net::SocketAddr,
    #[arg(long, env = "HTC_AGENT_CERT", default_value = "/etc/htc-agent/cert.pem")]
    cert: PathBuf,
    #[arg(long, env = "HTC_AGENT_KEY", default_value = "/etc/htc-agent/key.pem")]
    key: PathBuf,
    /// Nơi lưu ổ máy ảo. Đặt trên lưu trữ dùng chung nếu muốn HA.
    #[arg(long, env = "HTC_AGENT_DATA", default_value = "/var/lib/htc-agent")]
    pub data: PathBuf,
    #[arg(long, env = "HTC_AGENT_BACKUP", default_value = "/var/lib/htc-agent/backup")]
    pub backup: PathBuf,
    /// Trình điều khiển được bật
    #[arg(long, env = "HTC_AGENT_DRIVERS", default_value = "kvm", value_delimiter = ',')]
    drivers: Vec<String>,
    /// Chạy HTTP thường, chỉ khi đứng sau proxy TLS trên cùng máy
    #[arg(long, env = "HTC_AGENT_INSECURE", default_value_t = false)]
    insecure: bool,
}
pub struct Agent { pub cfg: Cfg, nonces: Mutex<HashMap<String, Instant>>, locks: Mutex<HashMap<String, Arc<Mutex<()>>>>, consoles: Mutex<HashMap<String, (u16, Instant)>>, pub cpu: Mutex<HashMap<String, (f64, Instant)>> }
pub type A = Arc<Agent>;

#[derive(Default, Debug)]
pub struct Req { pub id: i64, pub hostname: String, pub username: String, pub password: String, pub ssh_keys: Vec<String>, pub ips: Vec<IpLease>, pub config: Value, pub data: Value, pub server: Value, pub args: Value }
impl Req {
    fn parse(v: &Value) -> Result<Self> {
        let s = &v["service"];
        let host = val_str(&s["hostname"]);
        if !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') || host.starts_with('-') { bail!("hostname không hợp lệ"); }
        let ips = s["ips"].as_array().unwrap_or(&vec![]).iter().map(|i| {
            let a = val_str(&i["address"]);
            a.parse::<std::net::IpAddr>()?;
            let g = val_str(&i["gateway"]);
            if !g.is_empty() { g.parse::<std::net::IpAddr>()?; }
            Ok(IpLease { address: a, prefix: i["prefix"].as_u64().unwrap_or(32) as u8, gateway: g, vlan: i["vlan"].as_i64().map(|v| v as i32), bridge: word(&val_str(&i["bridge"]))?, dns: i["dns"].as_array().unwrap_or(&vec![]).iter().map(val_str).filter(|d| d.parse::<std::net::IpAddr>().is_ok()).collect() })
        }).collect::<Result<Vec<_>>>()?;
        let keys: Vec<String> = s["ssh_keys"].as_array().unwrap_or(&vec![]).iter().map(val_str).filter(|k| !k.contains(['\n', '\r'])).collect();
        Ok(Req { id: s["id"].as_i64().unwrap_or(0), hostname: host, username: val_str(&s["username"]), password: val_str(&s["password"]), ssh_keys: keys, ips, config: s["config"].clone(), data: s["data"].clone(), server: v["server"].clone(), args: v["args"].clone() })
    }
    pub fn cfg(&self, k: &str, d: &str) -> String { let v = val_str(&self.config[k]); if v.is_empty() { d.into() } else { v } }
    pub fn num(&self, k: &str, d: i64) -> i64 { self.cfg(k, "").parse().unwrap_or(d) }
    pub fn arg(&self, k: &str) -> String { val_str(&self.args[k]) }
}
/// Tên dùng làm tham số lệnh hoặc tên tệp: không dấu gạch chéo, không bắt đầu bằng `-` hay `.`.
pub fn word(s: &str) -> Result<String> {
    if s.len() > 128 || s.starts_with(['-', '.']) || !s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:@+".contains(c)) { bail!("tên không hợp lệ: {s:?}"); }
    Ok(s.into())
}
pub fn name_arg(r: &Req, k: &str) -> Result<String> { let v = word(&r.arg(k))?; if v.is_empty() { bail!("thiếu {k}") } Ok(v) }
/// Chạy một chương trình với danh sách tham số, không bao giờ qua shell.
pub async fn sh(p: &str, a: &[&str]) -> Result<String> { sh_in(p, a, None).await }
pub async fn sh_in(p: &str, a: &[&str], input: Option<&str>) -> Result<String> {
    let mut c = tokio::process::Command::new(p).args(a).env("LC_ALL", "C").stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true).spawn().map_err(|e| anyhow!("không chạy được {p}: {e}"))?;
    if let Some(i) = input { let mut w = c.stdin.take().unwrap(); w.write_all(i.as_bytes()).await?; drop(w); }
    let o = tokio::time::timeout(Duration::from_secs(1700), c.wait_with_output()).await.map_err(|_| anyhow!("{p} chạy quá lâu"))??;
    if !o.status.success() { bail!("{p} {}: {}", a.first().unwrap_or(&""), String::from_utf8_lossy(&o.stderr).trim()); }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}
pub async fn write_private(p: &std::path::Path, d: &str) -> Result<()> {
    if let Some(x) = p.parent() { tokio::fs::create_dir_all(x).await?; }
    let t = p.with_extension("tmp");
    let _ = tokio::fs::remove_file(&t).await;
    let mut f = tokio::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&t).await?;
    f.write_all(d.as_bytes()).await?;
    f.sync_all().await?;
    tokio::fs::rename(&t, p).await?;
    Ok(())
}
pub async fn read_json(p: &std::path::Path) -> Value { tokio::fs::read(p).await.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(json!({})) }
#[derive(Debug)]
pub struct Gone(pub String);
impl std::fmt::Display for Gone { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) } }
impl std::error::Error for Gone {}

async fn verify(a: &Agent, h: &HeaderMap, path: &str, body: &str) -> Result<()> {
    use subtle::ConstantTimeEq;
    let g = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let (ts, n, sig) = (g("x-ts"), g("x-nonce"), g("x-sig"));
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    if (now - ts.parse::<i64>().unwrap_or(0)).abs() > 120 { bail!("lệnh quá hạn; kiểm tra đồng hồ hai máy"); }
    let want = htc_modules::provision::node_agent::sign(&a.cfg.secret, &ts, &n, path, body);
    if !bool::from(want.as_bytes().ct_eq(sig.as_bytes())) { bail!("sai chữ ký"); }
    let mut s = a.nonces.lock().await;
    s.retain(|_, t| t.elapsed() < Duration::from_secs(300));
    if n.len() < 16 || s.insert(n, Instant::now()).is_some() { bail!("lệnh đã được dùng"); }
    Ok(())
}
async fn handle(State(a): State<A>, Path((drv, op)): Path<(String, String)>, h: HeaderMap, body: Bytes) -> Response {
    let Ok(text) = std::str::from_utf8(&body) else { return axum::http::StatusCode::BAD_REQUEST.into_response() };
    if let Err(e) = verify(&a, &h, &format!("/v1/{drv}/{op}"), text).await { tracing::warn!("từ chối: {e}"); return (axum::http::StatusCode::UNAUTHORIZED, Json(json!({"ok": false, "error": e.to_string()}))).into_response(); }
    let r = async {
        let r = Req::parse(&serde_json::from_str(text)?)?;
        if !a.cfg.drivers.contains(&drv) { bail!("node này chưa bật {drv}"); }
        run(&a, &drv, &op, &r).await
    }.await;
    Json(match r {
        Ok(o) => json!({"ok": true, "outcome": o}),
        Err(e) => { tracing::warn!(drv, op, "{e:#}"); json!({"ok": false, "error": format!("{e:#}"), "not_found": e.is::<Gone>()}) }
    }).into_response()
}
const READS: &[&str] = &["test", "status", "inventory", "templates", "host_metrics", "console", "config"];
pub async fn run(a: &A, drv: &str, op: &str, r: &Req) -> Result<Outcome> {
    match op { "host_metrics" => return Ok(Outcome::view(host(a).await?)), _ if r.id <= 0 && !matches!(op, "test" | "inventory" | "templates" | "template_pull" | "vpc_create" | "vpc_delete") => bail!("thiếu mã dịch vụ"), _ => {} }
    // Mỗi dịch vụ một việc tại một thời điểm. Mạng dùng chung một khoá vì ghi chung tệp cấu hình.
    let key = if matches!(drv, "wireguard" | "proxy") { drv.to_string() } else { format!("{drv}-{}", r.id) };
    let l = a.locks.lock().await.entry(key).or_default().clone();
    let _g = if READS.contains(&op) { None } else { Some(l.lock().await) };
    match drv { "kvm" => kvm::call(a, op, r).await, "virtuozzo" => vz::call(a, op, r).await, "incus" => incus::call(a, op, r).await, "wireguard" => net::wireguard(a, op, r).await, "proxy" => net::proxy(a, op, r).await, _ => bail!("không có trình điều khiển {drv}") }
}
async fn host(a: &Agent) -> Result<Value> {
    let mem = tokio::fs::read_to_string("/proc/meminfo").await?;
    let g = |k: &str| mem.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
    let load: f64 = tokio::fs::read_to_string("/proc/loadavg").await?.split_whitespace().next().unwrap_or("0").parse()?;
    let n = std::thread::available_parallelism()?.get() as f64;
    let df = sh("df", &["-P", "-B1", a.cfg.data.to_str().unwrap_or("/")]).await.unwrap_or_default();
    let d: Vec<f64> = df.lines().nth(1).unwrap_or("").split_whitespace().skip(1).take(3).filter_map(|x| x.parse().ok()).collect();
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    Ok(json!({"cpu": r1((load / n * 100.0).min(100.0)), "load": load, "cores": n, "ram": r1(100.0 * (1.0 - g("MemAvailable:") / g("MemTotal:").max(1.0))), "ram_total_gb": r1(g("MemTotal:") / 1048576.0), "disk": if d.len() > 1 { r1(100.0 * d[1] / d[0].max(1.0)) } else { 0.0 }, "disk_total_gb": d.first().map(|x| r1(x / 1e9))}))
}
pub async fn open_console(a: &Agent, port: u16) -> String {
    let t = htc_modules::gen_password(40).chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>();
    let mut c = a.consoles.lock().await;
    c.retain(|_, v| v.1.elapsed() < Duration::from_secs(120));
    c.insert(t.clone(), (port, Instant::now()));
    format!("/v1/console/{t}")
}
/// Vé dùng một lần; chỉ nối tới cổng VNC cục bộ mà chính agent vừa cấp.
async fn console(State(a): State<A>, Path(t): Path<String>, up: WebSocketUpgrade) -> Response {
    let Some((port, at)) = a.consoles.lock().await.remove(&t) else { return axum::http::StatusCode::NOT_FOUND.into_response() };
    if at.elapsed() > Duration::from_secs(120) { return axum::http::StatusCode::GONE.into_response(); }
    up.protocols(["binary"]).on_upgrade(move |ws| async move {
        let Ok(tcp) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await else { return };
        let ((mut r, mut w), (mut tx, mut rx)) = (tcp.into_split(), ws.split());
        let x = async { while let Some(Ok(m)) = rx.next().await { match m { Message::Binary(b) => if w.write_all(&b).await.is_err() { break }, Message::Close(_) => break, _ => {} } } };
        let y = async { let mut b = vec![0u8; 65536]; while let Ok(n) = r.read(&mut b).await { if n == 0 || tx.send(Message::Binary(Bytes::copy_from_slice(&b[..n]))).await.is_err() { break; } } };
        tokio::select! { _ = x => {}, _ = y => {} }
    })
}
pub fn router(a: A) -> Router { Router::new().route("/v1/{driver}/{op}", post(handle)).route("/v1/console/{token}", get(console)).route("/health", get(|| async { "ok" })).with_state(a) }
pub fn new(cfg: Cfg) -> A { Arc::new(Agent { cfg, nonces: Default::default(), locks: Default::default(), consoles: Default::default(), cpu: Default::default() }) }
#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    let cfg = Cfg::parse();
    if cfg.secret.len() < 32 { bail!("HTC_AGENT_SECRET cần ít nhất 32 ký tự"); }
    if cfg.insecure && !cfg.bind.ip().is_loopback() { bail!("--insecure chỉ dùng được với địa chỉ 127.0.0.1"); }
    let a = new(cfg.clone());
    tokio::fs::create_dir_all(&cfg.data).await?;
    // Sau khi node khởi động lại: dựng lại mạng riêng, tường lửa, VPN và proxy.
    if cfg.drivers.iter().any(|d| d == "kvm") { if let Err(e) = kvm::restore(&a).await { tracing::warn!("khôi phục tường lửa: {e:#}"); } }
    let b = a.clone();
    tokio::spawn(async move { loop { for d in ["wireguard", "proxy"] { if b.cfg.drivers.iter().any(|x| x == d) { let l = b.locks.lock().await.entry(d.into()).or_default().clone(); let _g = l.lock().await; if let Err(e) = net::tick(&b, d).await { tracing::warn!("{d}: {e:#}"); } } } tokio::time::sleep(Duration::from_secs(60)).await; } });
    tracing::info!(bind = %cfg.bind, drivers = ?cfg.drivers, "htc-agent sẵn sàng");
    if cfg.insecure { axum::serve(tokio::net::TcpListener::bind(cfg.bind).await?, router(a)).await?; }
    else {
        let _ = rustls::crypto::ring::default_provider().install_default();
        axum_server::bind_rustls(cfg.bind, axum_server::tls_rustls::RustlsConfig::from_pem_file(&cfg.cert, &cfg.key).await?).serve(router(a).into_make_service()).await?;
    }
    Ok(())
}
#[cfg(test)]
pub mod tests {
    use super::*;
    pub fn agent(dir: &std::path::Path) -> A { new(Cfg { secret: "s".repeat(40), bind: "127.0.0.1:0".parse().unwrap(), cert: "".into(), key: "".into(), data: dir.into(), backup: dir.join("backup"), drivers: ["kvm", "virtuozzo", "incus", "wireguard", "proxy"].map(String::from).to_vec(), insecure: true }) }
    pub fn req(cfg: Value) -> Req { Req::parse(&json!({"service": {"id": 7, "hostname": "web.vn", "username": "root", "password": "Mk-12345678", "ssh_keys": ["ssh-ed25519 AAAA a"], "ips": [{"address": "203.0.113.9", "prefix": 24, "gateway": "203.0.113.1", "bridge": "br0", "dns": ["1.1.1.1"]}], "config": cfg, "data": {}}, "server": {}, "args": {}})).unwrap() }
    /// CMP thật gọi agent thật qua HTTP: đúng khoá thì chạy, sai khoá hay phát lại thì bị từ chối.
    #[tokio::test]
    async fn signed_calls_only() {
        use htc_modules::Module;
        let d = std::env::temp_dir().join(format!("htc-a-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let r = router(agent(&d));
        tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
        let ctx = |s: &str| htc_modules::Ctx { server: htc_modules::ServerCtx { hostname: format!("http://127.0.0.1:{port}"), secret: s.into(), ..Default::default() }, ..Default::default() };
        let m = htc_modules::provision::node_agent::Agent("kvm");
        let o = m.call(&ctx(&"s".repeat(40)), "host_metrics", &json!({})).await.unwrap();
        assert!(o.view["ram"].as_f64().unwrap() > 0.0);
        assert!(m.call(&ctx("sai"), "host_metrics", &json!({})).await.is_err());
        let a = agent(&d);
        let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs().to_string();
        let mut h = HeaderMap::new();
        let n = "0123456789abcdef";
        h.insert("x-ts", ts.parse().unwrap());
        h.insert("x-nonce", n.parse().unwrap());
        h.insert("x-sig", htc_modules::provision::node_agent::sign(&a.cfg.secret, &ts, n, "/p", "b").parse().unwrap());
        verify(&a, &h, "/p", "b").await.unwrap();
        assert!(verify(&a, &h, "/p", "b").await.is_err(), "phát lại");
        assert!(verify(&a, &h, "/q", "b").await.is_err(), "đổi đường dẫn");
    }
    #[test]
    fn rejects_injection() {
        assert!(word("../etc").is_err() && word("-rf").is_err() && word("a b").is_err() && word("a;b").is_err());
        assert!(word("ubuntu-24.04").is_ok());
        assert!(Req::parse(&json!({"service": {"hostname": "a;b"}})).is_err());
        assert!(Req::parse(&json!({"service": {"hostname": "a", "ips": [{"address": "x"}]}})).is_err());
    }
}
