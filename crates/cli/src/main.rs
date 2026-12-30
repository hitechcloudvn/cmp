//! `hcmp`: dòng lệnh cho khách hàng và quản trị viên, dùng cùng REST API với giao diện web.
use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::{io::Read, path::PathBuf};

#[derive(Parser)]
#[command(name = "hcmp", version, about = "Dòng lệnh HiTechCloud CMP")]
struct Cli {
    /// Địa chỉ API, ví dụ https://api.example.com
    #[arg(long, env = "HCMP_URL", global = true)]
    url: Option<String>,
    /// Khoá API (nên đặt qua biến môi trường hoặc `hcmp login`)
    #[arg(long, env = "HCMP_KEY", hide_env_values = true, global = true)]
    key: Option<String>,
    /// In JSON thay vì bảng
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}
#[derive(Subcommand)]
enum Cmd {
    /// Lưu địa chỉ và khoá (khoá đọc từ stdin)
    Login { url: String },
    /// Thông tin tài khoản
    Me,
    /// Dịch vụ của tôi
    Services { #[arg(long, default_value = "")] r#type: String },
    /// Chi tiết một dịch vụ
    Service { id: i64 },
    /// Thao tác: start, stop, shutdown, reboot, reinstall, sso, config, kubeconfig…
    Op { id: i64, op: String, /// Tham số dạng khoá=giá trị
        args: Vec<String>, /// Đợi tới khi tác vụ xong
        #[arg(long)] wait: bool },
    /// Đặt mua: hcmp order <mã sản phẩm> --cycle monthly template=ubuntu-24.04
    Order { product: i64, #[arg(long, default_value = "monthly")] cycle: String, #[arg(long)] domain: Option<String>, #[arg(long)] hostname: Option<String>, options: Vec<String> },
    /// Sản phẩm đang bán
    Catalog { #[arg(default_value = "")] search: String },
    Invoices,
    /// Trả hoá đơn bằng ví
    Pay { invoice: i64 },
    Domains,
    /// Xem hoặc thay bản ghi DNS (tệp JSON là mảng bản ghi)
    Dns { zone: Option<i64>, #[arg(long)] file: Option<PathBuf> },
    /// Gọi bất kỳ API nào: hcmp api GET /api/admin/dashboard
    Api { method: String, path: String, /// Thân JSON; dùng - để đọc từ stdin
        body: Option<String> },
    /// Xuất cấu hình hệ thống (nhân viên)
    ConfigExport,
    /// Nhập cấu hình YAML; mặc định chỉ xem trước (nhân viên)
    ConfigImport { file: PathBuf, #[arg(long)] apply: bool },
}
fn store() -> Result<PathBuf> { Ok(std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).context("không xác định được thư mục cấu hình")?.join("hcmp/config.json")) }
fn stdin() -> Result<String> { let mut s = String::new(); std::io::stdin().read_to_string(&mut s)?; Ok(s) }
fn pairs(v: &[String]) -> Result<Value> { let mut o = json!({}); for x in v { let (k, y) = x.split_once('=').with_context(|| format!("`{x}` phải có dạng khoá=giá trị"))?; o[k] = json!(y); } Ok(o) }
struct Api { url: String, key: String, c: reqwest::Client }
impl Api {
    async fn raw(&self, m: &str, p: &str, b: Option<&Value>) -> Result<String> {
        let mut r = self.c.request(m.to_uppercase().parse()?, format!("{}{}", self.url.trim_end_matches('/'), p)).bearer_auth(&self.key);
        if let Some(b) = b { r = r.json(b); }
        let r = r.send().await.context("không kết nối được API")?;
        let (st, t) = (r.status(), r.text().await?);
        if !st.is_success() { let v: Value = serde_json::from_str(&t).unwrap_or_default(); bail!("{} ({})", v["error"]["message"].as_str().unwrap_or(&t), st.as_u16()); }
        Ok(t)
    }
    async fn call(&self, m: &str, p: &str, b: Option<Value>) -> Result<Value> { Ok(serde_json::from_str(&self.raw(m, p, b.as_ref()).await?)?) }
}
fn text(v: &Value) -> String { match v { Value::Null => "—".into(), Value::String(s) => s.split('T').next().filter(|_| s.len() > 19 && s.as_bytes().get(10) == Some(&b'T')).unwrap_or(s).into(), Value::Array(a) => a.iter().map(text).collect::<Vec<_>>().join(", "), o => o.to_string() } }
pub fn table(v: &Value, cols: &[&str]) -> String {
    let rows: Vec<Vec<String>> = v.as_array().map(|a| a.iter().map(|r| cols.iter().map(|c| text(&r[*c])).collect()).collect()).unwrap_or_default();
    if rows.is_empty() { return "(trống)\n".into(); }
    let w: Vec<usize> = cols.iter().enumerate().map(|(i, c)| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0).max(c.len())).collect();
    let line = |r: &[String]| r.iter().enumerate().map(|(i, x)| format!("{x}{}", " ".repeat(w[i] - x.chars().count()))).collect::<Vec<_>>().join("  ").trim_end().to_string() + "\n";
    line(&cols.iter().map(|c| c.to_uppercase()).collect::<Vec<_>>()) + &rows.iter().map(|r| line(r)).collect::<String>()
}
#[tokio::main]
async fn main() -> Result<()> {
    let c = Cli::parse();
    if let Cmd::Login { url } = &c.cmd {
        if !url.starts_with("https://") && !url.starts_with("http://localhost") && !url.starts_with("http://127.") { bail!("địa chỉ phải là https://"); }
        eprintln!("Dán khoá API rồi nhấn Ctrl-D:");
        let p = store()?;
        std::fs::create_dir_all(p.parent().unwrap())?;
        use std::{io::Write, os::unix::fs::{OpenOptionsExt, PermissionsExt}};
        let mut f = std::fs::OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(&p)?;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        f.write_all(json!({"url": url, "key": stdin()?.trim()}).to_string().as_bytes())?;
        println!("Đã lưu vào {}", p.display());
        return Ok(());
    }
    let s: Value = store().ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let get = |a: Option<String>, k: &str| a.or_else(|| s[k].as_str().map(String::from));
    let a = Api { url: get(c.url, "url").context("chưa có địa chỉ API; chạy `hcmp login <địa chỉ>`")?, key: get(c.key, "key").context("chưa có khoá API; chạy `hcmp login <địa chỉ>`")?, c: reqwest::Client::new() };
    let show = |v: Value, cols: &[&str]| if c.json || cols.is_empty() { println!("{}", serde_json::to_string_pretty(&v).unwrap()) } else { print!("{}", table(&v, cols)) };
    match c.cmd {
        Cmd::Login { .. } => unreachable!(),
        Cmd::Me => show(a.call("GET", "/api/client/me", None).await?, &[]),
        Cmd::Services { r#type } => show(a.call("GET", &format!("/api/client/services?type={type}"), None).await?, &["id", "name", "domain", "status", "ips", "cycle", "next_due_at"]),
        Cmd::Service { id } => show(a.call("GET", &format!("/api/client/services/{id}"), None).await?, &[]),
        Cmd::Op { id, op, args, wait } => {
            let v = a.call("POST", &format!("/api/client/services/{id}/op/{op}"), Some(pairs(&args)?)).await?;
            if let Some(t) = v["content"].as_str() { print!("{t}"); return Ok(()); }
            let Some(j) = v["job_id"].as_i64().filter(|_| wait) else { show(v, &[]); return Ok(()) };
            loop {
                let s = a.call("GET", &format!("/api/client/services/{id}"), None).await?;
                match s["jobs"].as_array().and_then(|l| l.iter().find(|x| x["id"] == j)).and_then(|x| x["status"].as_str()) { Some("done") => { println!("Xong."); return Ok(()) } Some("failed" | "cancelled") => bail!("tác vụ {j} không thành công"), _ => tokio::time::sleep(std::time::Duration::from_secs(2)).await }
            }
        }
        Cmd::Order { product, cycle, domain, hostname, options } => show(a.call("POST", "/api/client/orders", Some(json!({"items": [{"product_id": product, "cycle": cycle, "domain": domain, "hostname": hostname, "options": pairs(&options)?}]}))).await?, &[]),
        Cmd::Catalog { search } => {
            let v = a.call("GET", "/api/public/catalog", None).await?;
            let q = search.to_lowercase();
            let l: Vec<Value> = v["groups"].as_array().into_iter().flatten().flat_map(|g| g["products"].as_array().into_iter().flatten().map(|p| json!({"id": p["id"], "group": g["name"], "name": p["name"], "monthly": p["pricing"]["VND"]["monthly"]["price"]}))).filter(|p| p["name"].as_str().unwrap_or("").to_lowercase().contains(&q)).collect();
            show(json!(l), &["id", "group", "name", "monthly"])
        }
        Cmd::Invoices => show(a.call("GET", "/api/client/invoices", None).await?, &["id", "number", "status", "total", "currency", "due_at"]),
        Cmd::Pay { invoice } => { a.call("POST", &format!("/api/client/invoices/{invoice}/pay-wallet"), Some(json!({}))).await?; println!("Đã trả bằng ví."); }
        Cmd::Domains => show(a.call("GET", "/api/client/domains", None).await?, &["id", "name", "status", "expires_at", "auto_renew"]),
        Cmd::Dns { zone: None, .. } => show(a.call("GET", "/api/client/dns", None).await?, &["id", "name", "status", "records"]),
        Cmd::Dns { zone: Some(z), file: None } => show(a.call("GET", &format!("/api/client/dns/{z}"), None).await?["records"].take(), &["name", "type", "ttl", "prio", "content"]),
        Cmd::Dns { zone: Some(z), file: Some(f) } => { a.call("PUT", &format!("/api/client/dns/{z}"), Some(json!({"records": serde_json::from_str::<Value>(&std::fs::read_to_string(f)?)?}))).await?; println!("Đã lưu bản ghi."); }
        Cmd::Api { method, path, body } => { let b = match body.as_deref() { Some("-") => Some(serde_json::from_str(&stdin()?)?), Some(t) => Some(serde_json::from_str(t)?), None => None }; let t = a.raw(&method, &path, b.as_ref()).await?; println!("{}", serde_json::from_str::<Value>(&t).map(|v| serde_json::to_string_pretty(&v).unwrap()).unwrap_or(t)); }
        Cmd::ConfigExport => print!("{}", a.raw("GET", "/api/admin/config/export", None).await?),
        Cmd::ConfigImport { file, apply } => show(a.call("POST", "/api/admin/config/import", Some(json!({"yaml": std::fs::read_to_string(file)?, "dry_run": !apply}))).await?, &[]),
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renders() {
        assert_eq!(table(&json!([{"id": 1, "name": "Máy"}, {"id": 22, "name": null}]), &["id", "name"]), "ID  NAME\n1   Máy\n22  —\n");
        assert_eq!(text(&json!("2026-12-29T10:00:00+00:00")), "2026-12-29");
        assert!(pairs(&["x".into()]).is_err());
    }
}
