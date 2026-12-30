//! Virtuozzo Hybrid Server và OpenVZ qua `prlctl`.
use super::*;
fn dom(r: &Req) -> String { format!("htc-{}", r.id) }
async fn p(a: &[&str]) -> Result<String> { sh("prlctl", a).await }
async fn info(n: &str) -> Result<Value> {
    let v: Value = serde_json::from_str(&p(&["list", "-i", "-j", n]).await.map_err(|e| if e.to_string().contains("could not be found") || e.to_string().contains("not registered") { Gone(format!("không có {n} trên node")).into() } else { e })?)?;
    v.get(0).cloned().ok_or_else(|| Gone(format!("không có {n} trên node")).into())
}
/// Tham số `prlctl set` theo gói và IP của dịch vụ.
pub fn limits(r: &Req) -> Vec<String> {
    let mut v: Vec<String> = vec!["--cpus".into(), r.num("cpu", 1).to_string(), "--memsize".into(), r.num("ram_mb", 1024).to_string()];
    if r.num("net_mbps", 0) > 0 { v.extend(["--rate".into(), format!("1:{}", r.num("net_mbps", 0) * 1000), "--ratebound".into(), "yes".into()]); }
    v
}
async fn set(n: &str, a: &[String]) -> Result<()> { let mut x = vec!["set", n]; x.extend(a.iter().map(|s| s.as_str())); p(&x).await?; Ok(()) }
async fn setup(r: &Req, n: &str) -> Result<()> {
    set(n, &limits(r)).await?;
    if r.num("disk_gb", 0) > 0 { set(n, &["--device-set".into(), "hdd0".into(), "--size".into(), format!("{}G", r.num("disk_gb", 0))]).await?; }
    set(n, &["--hostname".into(), r.hostname.clone(), "--onboot".into(), "yes".into()]).await?;
    for i in &r.ips { set(n, &["--ipadd".into(), format!("{}/{}", i.address, i.prefix)]).await?; }
    let dns: Vec<String> = r.ips.iter().flat_map(|i| i.dns.clone()).collect();
    set(n, &["--nameserver".into(), if dns.is_empty() { "1.1.1.1".into() } else { dns.join(" ") }]).await
}
async fn passwd(n: &str, pw: &str) -> Result<()> { if pw.contains(':') || pw.contains(char::is_whitespace) { bail!("mật khẩu không được chứa dấu hai chấm hoặc khoảng trắng"); } p(&["set", n, "--userpasswd", &format!("root:{pw}")]).await?; Ok(()) }
pub async fn call(_a: &A, op: &str, r: &Req) -> Result<Outcome> {
    let n = dom(r);
    let done = |r: &Req| Outcome { data: json!({"remote_id": dom(r)}), username: Some("root".into()), power: Some("running".into()), ips: r.ips.iter().map(|i| i.address.clone()).collect(), ..Default::default() };
    Ok(match op {
        "test" => Outcome::view(json!({"version": sh("prlctl", &["--version"]).await?.trim()})),
        "inventory" => { let v: Value = serde_json::from_str(&p(&["list", "-a", "-i", "-j"]).await?)?; Outcome::view(json!(v.as_array().unwrap_or(&vec![]).iter().map(|x| json!({"remote_id": x["Name"], "name": x["Name"], "status": x["State"], "cpu": x["Hardware"]["cpu"]["cpus"], "ram": x["Hardware"]["memory"]["size"]})).collect::<Vec<_>>())) }
        "templates" => Outcome::view(json!(sh("vzpkg", &["list", "-O"]).await?.lines().filter_map(|l| l.split_whitespace().next()).map(|t| json!({"id": t, "name": t})).collect::<Vec<_>>())),
        "create" => {
            if info(&n).await.is_err() {
                let t = word(&r.cfg("template", ""))?;
                if t.is_empty() { bail!("chưa chọn mẫu hệ điều hành"); }
                let vm = r.cfg("vtype", "ct") == "vm";
                if vm { p(&["clone", &t, "--name", &n]).await?; } else { p(&["create", &n, "--vmtype", "ct", "--ostemplate", &t]).await?; }
            }
            setup(r, &n).await?;
            passwd(&n, &r.password).await?;
            if info(&n).await?["State"] != "running" { p(&["start", &n]).await?; }
            keys(&n, r).await?;
            done(r)
        }
        "start" | "unsuspend" => { if info(&n).await?["State"] != "running" { p(&["start", &n]).await?; } if op == "unsuspend" { p(&["set", &n, "--onboot", "yes"]).await?; } Outcome::power("running") }
        "stop" | "shutdown" | "suspend" => { if info(&n).await?["State"] != "stopped" { p(if op == "stop" { vec!["stop", n.as_str(), "--kill"] } else { vec!["stop", n.as_str()] }.as_slice()).await?; } if op == "suspend" { p(&["set", &n, "--onboot", "no"]).await?; } Outcome::power("stopped") }
        "reboot" => { p(&["restart", &n]).await?; Outcome::power("running") }
        "terminate" => { match info(&n).await { Ok(i) => { if i["State"] != "stopped" { p(&["stop", &n, "--kill"]).await?; } p(&["delete", &n]).await?; } Err(e) if e.is::<Gone>() => {} Err(e) => return Err(e) } Outcome::power("stopped") }
        "change_package" => { info(&n).await?; set(&n, &limits(r)).await?; if r.num("disk_gb", 0) > 0 { set(&n, &["--device-set".into(), "hdd0".into(), "--size".into(), format!("{}G", r.num("disk_gb", 0))]).await?; } Outcome::ok() }
        "change_password" => { let pw = r.arg("password"); passwd(&n, &pw).await?; Outcome { password: Some(pw), ..Default::default() } }
        "reinstall" => {
            if r.cfg("vtype", "ct") == "vm" { bail!("máy ảo Virtuozzo cần cài lại bằng cách tạo mới từ mẫu"); }
            let t = word(&r.cfg("template", ""))?;
            if info(&n).await?["State"] != "stopped" { p(&["stop", &n, "--kill"]).await?; }
            p(&["reinstall", &n, "--ostemplate", &t, "--no-backup"]).await?;
            passwd(&n, &r.password).await?;
            p(&["start", &n]).await?;
            keys(&n, r).await?;
            done(r)
        }
        "snapshot_create" => { let o = p(&["snapshot", &n, "-n", &name_arg(r, "name")?]).await?; let id = o.split('{').nth(1).and_then(|x| x.split('}').next()).ok_or_else(|| anyhow!("không đọc được mã snapshot"))?; Outcome::view(json!({"remote_id": id})) }
        "snapshot_restore" => { p(&["snapshot-switch", &n, "-i", &name_arg(r, "remote_id")?]).await?; Outcome::ok() }
        "snapshot_delete" => { p(&["snapshot-delete", &n, "-i", &name_arg(r, "remote_id")?]).await?; Outcome::ok() }
        "status" => { let i = info(&n).await?; Outcome { power: Some(if i["State"] == "running" { "running" } else { "stopped" }.into()), view: json!({"state": i["State"]}), ..Default::default() } }
        "migrate" => { p(&["migrate", &n, &name_arg(r, "target")?]).await?; Outcome::ok() }
        _ => bail!("Virtuozzo không hỗ trợ {op}"),
    })
}
async fn keys(n: &str, r: &Req) -> Result<()> {
    if r.ssh_keys.is_empty() { return Ok(()); }
    sh_in("prlctl", &["exec", n, "sh", "-c", "umask 077; mkdir -p /root/.ssh && cat > /root/.ssh/authorized_keys"], Some(&(r.ssh_keys.join("\n") + "\n"))).await?;
    Ok(())
}
