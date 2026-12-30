//! Container và máy ảo Incus.
use super::*;
fn dom(r: &Req) -> String { format!("htc-{}", r.id) }
async fn i(a: &[&str]) -> Result<String> { sh("incus", a).await }
async fn info(n: &str) -> Result<Value> { Ok(serde_json::from_str(&i(&["query", &format!("/1.0/instances/{n}")]).await.map_err(|e| if e.to_string().to_lowercase().contains("not found") { Gone(format!("không có {n} trên node")).into() } else { e })?)?) }
pub async fn call(_a: &A, op: &str, r: &Req) -> Result<Outcome> {
    let n = dom(r);
    let running = |v: &Value| v["status"] == "Running";
    let done = |r: &Req| Outcome { data: json!({"remote_id": dom(r)}), username: Some("root".into()), power: Some("running".into()), ips: r.ips.iter().map(|x| x.address.clone()).collect(), ..Default::default() };
    let limits = [format!("limits.cpu={}", r.num("cpu", 1)), format!("limits.memory={}MiB", r.num("ram_mb", 1024))];
    Ok(match op {
        "test" => Outcome::view(serde_json::from_str::<Value>(&i(&["query", "/1.0"]).await?)?["environment"]["server_version"].clone()),
        "inventory" => { let v: Value = serde_json::from_str(&i(&["list", "--format", "json"]).await?)?; Outcome::view(json!(v.as_array().unwrap_or(&vec![]).iter().map(|x| json!({"remote_id": x["name"], "name": x["name"], "status": x["status"], "cpu": x["expanded_config"]["limits.cpu"], "ram": x["expanded_config"]["limits.memory"]})).collect::<Vec<_>>())) }
        "templates" => { let v: Value = serde_json::from_str(&i(&["image", "list", "--format", "json"]).await?)?; Outcome::view(json!(v.as_array().unwrap_or(&vec![]).iter().map(|x| json!({"id": x["aliases"][0]["name"].as_str().or(x["fingerprint"].as_str()), "name": x["properties"]["description"]})).collect::<Vec<_>>())) }
        "create" | "reinstall" => {
            let have = match info(&n).await { Ok(_) => true, Err(e) if e.is::<Gone>() => false, Err(e) => return Err(e) };
            let t = r.cfg("template", "");
            word(t.strip_prefix("images:").unwrap_or(&t).replace('/', "-").as_str())?;
            if t.is_empty() { bail!("chưa chọn image"); }
            if op == "reinstall" && have { let _ = i(&["stop", &n, "--force"]).await; i(&["rebuild", &t, &n]).await?; }
            if !have {
                let (st, disk) = (word(&r.cfg("storage", "default"))?, format!("root,size={}GiB", r.num("disk_gb", 10)));
                let mut v = vec!["init", t.as_str(), n.as_str(), "-s", st.as_str(), "-d", disk.as_str(), "-c", limits[0].as_str(), "-c", limits[1].as_str(), "-c", "boot.autostart=true"];
                if r.cfg("vtype", "container") == "vm" { v.push("--vm"); }
                i(&v).await?;
                let br = r.ips.iter().map(|x| x.bridge.clone()).find(|b| !b.is_empty()).unwrap_or(word(&r.cfg("bridge", "br0"))?);
                let (parent, hw) = (format!("parent={br}"), format!("hwaddr=00:16:3e:{:02x}:{:02x}:{:02x}", (r.id >> 16) & 255, (r.id >> 8) & 255, r.id & 255));
                let _ = i(&["config", "device", "remove", &n, "eth0"]).await;
                let lim = format!("limits.max={}Mbit", r.num("net_mbps", 0));
                let mut v = vec!["config", "device", "add", n.as_str(), "eth0", "nic", "nictype=bridged", parent.as_str(), hw.as_str(), "name=eth0", "security.mac_filtering=true"];
                if r.num("net_mbps", 0) > 0 { v.push(&lim); }
                i(&v).await?;
            }
            let m = format!("00:16:3e:{:02x}:{:02x}:{:02x}", (r.id >> 16) & 255, (r.id >> 8) & 255, r.id & 255);
            let (u, _, net) = kvm::cloud_init(r, &m);
            sh_in("incus", &["config", "set", &n, "cloud-init.user-data", "-"], Some(&u)).await?;
            sh_in("incus", &["config", "set", &n, "cloud-init.network-config", "-"], Some(&net)).await?;
            if !running(&info(&n).await?) { i(&["start", &n]).await?; }
            done(r)
        }
        "start" | "unsuspend" => { if !running(&info(&n).await?) { i(&["start", &n]).await?; } if op == "unsuspend" { i(&["config", "set", &n, "boot.autostart=true"]).await?; } Outcome::power("running") }
        "stop" | "shutdown" | "suspend" => { if running(&info(&n).await?) { if op == "stop" { i(&["stop", &n, "--force"]).await?; } else if i(&["stop", &n, "--timeout", "90"]).await.is_err() { i(&["stop", &n, "--force"]).await?; } } if op == "suspend" { i(&["config", "set", &n, "boot.autostart=false"]).await?; } Outcome::power("stopped") }
        "reboot" => { i(&["restart", &n]).await?; Outcome::power("running") }
        "terminate" => { match info(&n).await { Ok(_) => { i(&["delete", &n, "--force"]).await?; } Err(e) if e.is::<Gone>() => {} Err(e) => return Err(e) } Outcome::power("stopped") }
        "change_package" => { i(&["config", "set", &n, &limits[0], &limits[1]]).await?; if r.num("disk_gb", 0) > 0 { let s = format!("size={}GiB", r.num("disk_gb", 0)); if i(&["config", "device", "set", &n, "root", &s]).await.is_err() { i(&["config", "device", "override", &n, "root", &s]).await?; } } Outcome::ok() }
        "change_password" => { let pw = r.arg("password"); if pw.contains(['\n', ':']) { bail!("mật khẩu không hợp lệ"); } sh_in("incus", &["exec", &n, "--", "chpasswd"], Some(&format!("root:{pw}\n"))).await?; Outcome { password: Some(pw), ..Default::default() } }
        "snapshot_create" => { let s = name_arg(r, "name")?; i(&["snapshot", "create", &n, &s]).await?; Outcome::view(json!({"remote_id": s})) }
        "snapshot_restore" => { i(&["snapshot", "restore", &n, &name_arg(r, "remote_id")?]).await?; Outcome::ok() }
        "snapshot_delete" => { i(&["snapshot", "delete", &n, &name_arg(r, "remote_id")?]).await?; Outcome::ok() }
        "status" => {
            let v: Value = serde_json::from_str(&i(&["query", &format!("/1.0/instances/{n}/state")]).await.map_err(|e| if e.to_string().to_lowercase().contains("not found") { Gone(format!("không có {n}")).into() } else { e })?)?;
            let g = |x: &Value| x.as_f64().unwrap_or(0.0);
            let on = running(&v);
            let (t, at) = (g(&v["cpu"]["usage"]), Instant::now());
            let cpu = match _a.cpu.lock().await.insert(n, (t, at)) { Some((o, w)) if t >= o && w.elapsed() > Duration::from_secs(1) => Some(((t - o) / 1e7 / w.elapsed().as_secs_f64() / r.num("cpu", 1).max(1) as f64).min(100.0)), _ => None };
            Outcome { power: Some(if on { "running" } else { "stopped" }.into()), view: json!({"cpu": if on { cpu } else { None }, "ram": 100.0 * g(&v["memory"]["usage"]) / g(&v["memory"]["total"]).max(1.0), "disk": 100.0 * g(&v["disk"]["root"]["usage"]) / g(&v["disk"]["root"]["total"]).max(1.0), "net_in": v["network"]["eth0"]["counters"]["bytes_received"], "net_out": v["network"]["eth0"]["counters"]["bytes_sent"]}), ..Default::default() }
        }
        _ => bail!("Incus không hỗ trợ {op}"),
    })
}
