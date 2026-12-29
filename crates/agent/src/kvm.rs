//! KVM qua libvirt: ổ qcow2, cloud-init, VNC, snapshot, sao lưu, tường lửa nftables và mạng riêng.
use super::*;
use std::path::Path;

/// VNC chỉ nhận tối đa 8 ký tự; mật khẩu được thay mới mỗi lần mở màn hình.
fn vnc_pw() -> String { htc_modules::gen_password(24).chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect() }
fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;") }
fn dom(r: &Req) -> String { format!("htc-{}", r.id) }
fn dir(a: &Agent, id: i64) -> PathBuf { a.cfg.data.join("vm").join(id.to_string()) }
/// MAC và tên card suy từ mã dịch vụ nên tạo lại vẫn như cũ. `n` là 0 cho mạng công cộng, >0 cho mạng riêng.
fn mac(id: i64, n: u8) -> String { let b = (id as u32).to_be_bytes(); format!("52:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}", 0x54u8.wrapping_add(n * 4), b[0], b[1], b[2], b[3]) }
fn nic(id: i64) -> String { format!("htcv{id}") }
async fn virsh(a: &[&str]) -> Result<String> { let mut v = vec!["-c", "qemu:///system"]; v.extend(a); sh("virsh", &v).await }
async fn state(d: &str) -> Result<String> { virsh(&["domstate", d]).await.map(|s| s.trim().to_string()).map_err(|e| if e.to_string().contains("failed to get domain") || e.to_string().contains("not found") { Gone(format!("không có máy {d} trên node")).into() } else { e }) }
fn b64(s: &str) -> String { use base64::Engine; base64::engine::general_purpose::STANDARD.encode(s) }

pub fn cloud_init(r: &Req, mac: &str) -> (String, String, String) {
    let mut user = json!({"hostname": r.hostname, "manage_etc_hosts": true, "disable_root": false, "ssh_pwauth": true, "chpasswd": {"expire": false, "users": [{"name": "root", "password": r.password, "type": "text"}]}, "ssh_authorized_keys": r.ssh_keys, "packages": ["qemu-guest-agent"], "runcmd": [["systemctl", "enable", "--now", "qemu-guest-agent"]], "growpart": {"mode": "auto", "devices": ["/"]}});
    user["users"] = json!([{"name": "root", "ssh_authorized_keys": r.ssh_keys, "lock_passwd": false}]);
    let script = val_str(&r.config["user_data"]);
    if !script.is_empty() { user["write_files"] = json!([{"path": "/root/htc-init.sh", "permissions": "0700", "encoding": "b64", "content": b64(&script)}]); user["runcmd"].as_array_mut().unwrap().push(json!(["/bin/bash", "/root/htc-init.sh"])); }
    let mut e = json!({"match": {"macaddress": mac}, "set-name": "eth0", "addresses": r.ips.iter().map(|i| format!("{}/{}", i.address, i.prefix)).collect::<Vec<_>>()});
    if r.ips.is_empty() { e["dhcp4"] = json!(true); }
    let mut seen: Vec<&str> = vec![];
    let routes: Vec<Value> = r.ips.iter().filter(|i| !i.gateway.is_empty()).filter_map(|i| { let to = if i.gateway.contains(':') { "::/0" } else { "0.0.0.0/0" }; if seen.contains(&to) { return None; } seen.push(to); Some(json!({"to": to, "via": i.gateway, "on-link": true})) }).collect();
    if !routes.is_empty() { e["routes"] = json!(routes); }
    let mut dns: Vec<String> = r.ips.iter().flat_map(|i| i.dns.clone()).collect();
    if dns.is_empty() { dns = vec!["1.1.1.1".into(), "8.8.8.8".into()]; }
    dns.dedup();
    e["nameservers"] = json!({"addresses": dns});
    // JSON là tập con của YAML nên không có chỗ cho chèn ký tự.
    (format!("#cloud-config\n{user}\n"), json!({"instance-id": format!("htc-{}-{}", r.id, SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)), "local-hostname": r.hostname}).to_string(), json!({"version": 2, "ethernets": {"id0": e}}).to_string())
}
pub fn xml(r: &Req, dir: &Path, vnc: &str, kvm: bool) -> String {
    let (cpu, ram, mbps) = (r.num("cpu", 1).clamp(1, 256), r.num("ram_mb", 1024).max(128), r.num("net_mbps", 0));
    let br = r.ips.iter().map(|i| i.bridge.clone()).find(|b| !b.is_empty()).unwrap_or_else(|| r.cfg("bridge", "br0"));
    // clean-traffic chặn máy giả mạo IP/MAC của khách khác. Bộ lọc này chỉ hiểu IPv4.
    let v4: Vec<&str> = r.ips.iter().map(|i| i.address.as_str()).filter(|a| a.contains('.')).collect();
    let filter = if v4.is_empty() { "<filterref filter='no-mac-spoofing'/>".into() } else { format!("<filterref filter='{}'>{}</filterref>", if r.ips.len() == v4.len() { "clean-traffic" } else { "no-mac-spoofing" }, v4.iter().map(|a| format!("<parameter name='IP' value='{a}'/>")).collect::<String>()) };
    let bw = if mbps > 0 { let k = mbps * 125; format!("<bandwidth><inbound average='{k}' burst='{k}'/><outbound average='{k}' burst='{k}'/></bandwidth>") } else { String::new() };
    let p = |f: &str| esc(&dir.join(f).to_string_lossy());
    format!("<domain type='{}'><name>htc-{id}</name><title>{}</title><memory unit='MiB'>{ram}</memory><vcpu>{cpu}</vcpu><os><type arch='x86_64' machine='q35'>hvm</type><boot dev='hd'/></os><features><acpi/><apic/></features><cpu mode='{}'/><clock offset='utc'/><on_crash>restart</on_crash><devices>\
<disk type='file' device='disk'><driver name='qemu' type='qcow2' cache='none' io='native' discard='unmap'/><source file='{}'/><target dev='vda' bus='virtio'/></disk>\
<disk type='file' device='cdrom'><driver name='qemu' type='raw'/><source file='{}'/><target dev='sda' bus='sata'/><readonly/></disk>\
<interface type='bridge'><mac address='{}'/><source bridge='{}'/><target dev='{}'/><model type='virtio'/>{filter}{bw}</interface>\
<channel type='unix'><target type='virtio' name='org.qemu.guest_agent.0'/></channel><graphics type='vnc' port='-1' autoport='yes' listen='127.0.0.1' passwd='{}'/><video><model type='virtio'/></video><memballoon model='virtio'><stats period='30'/></memballoon><rng model='virtio'><backend model='random'>/dev/urandom</backend></rng><serial type='pty'/><console type='pty'/></devices></domain>",
        if kvm { "kvm" } else { "qemu" }, esc(&r.hostname), if kvm { "host-passthrough" } else { "maximum" }, p("disk.qcow2"), p("seed.iso"), mac(r.id, 0), esc(&br), nic(r.id), esc(vnc), id = r.id)
}
async fn template(a: &Agent, r: &Req) -> Result<PathBuf> {
    let t = word(&r.cfg("template", ""))?;
    if t.is_empty() { bail!("chưa chọn mẫu hệ điều hành"); }
    let p = a.cfg.data.join("templates").join(format!("{t}.qcow2"));
    if !p.exists() { pull(a, &t, &r.cfg("template_url", ""), &r.cfg("template_sha256", "")).await?; }
    Ok(p)
}
async fn pull(a: &Agent, name: &str, url: &str, sha: &str) -> Result<()> {
    if !url.starts_with("https://") || sha.len() != 64 { bail!("mẫu {name} chưa có trên node; cần địa chỉ https và mã SHA-256 để tải"); }
    let l = a.locks.lock().await.entry(format!("tpl-{name}")).or_default().clone();
    let _g = l.lock().await;
    let p = a.cfg.data.join("templates").join(format!("{name}.qcow2"));
    if p.exists() { return Ok(()); }
    tokio::fs::create_dir_all(p.parent().unwrap()).await?;
    let t = p.with_extension("part");
    let ts = t.to_string_lossy().to_string();
    sh("curl", &["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--max-time", "1500", "-o", &ts, "--", url]).await?;
    let got = sh("sha256sum", &["--", &ts]).await?;
    if got.split_whitespace().next() != Some(&sha.to_lowercase()) { tokio::fs::remove_file(&t).await?; bail!("mẫu {name}: SHA-256 không khớp, đã xoá tệp tải về"); }
    let raw = p.with_extension("conv");
    sh("qemu-img", &["convert", "-O", "qcow2", &ts, &raw.to_string_lossy()]).await?;
    tokio::fs::rename(&raw, &p).await?;
    tokio::fs::remove_file(&t).await?;
    Ok(())
}
async fn disk(a: &Agent, r: &Req, d: &Path) -> Result<()> {
    let t = template(a, r).await?;
    let (tmp, dst) = (d.join("disk.new"), d.join("disk.qcow2"));
    sh("qemu-img", &["convert", "-O", "qcow2", &t.to_string_lossy(), &tmp.to_string_lossy()]).await?;
    grow(&tmp, r.num("disk_gb", 20)).await?;
    tokio::fs::rename(&tmp, &dst).await?;
    let (u, m, n) = cloud_init(r, &mac(r.id, 0));
    let s = d.join("seed");
    for (f, c) in [("user-data", u), ("meta-data", m), ("network-config", n)] { write_private(&s.join(f), &c).await?; }
    sh("xorriso", &["-as", "mkisofs", "-quiet", "-o", &d.join("seed.iso").to_string_lossy(), "-V", "cidata", "-J", "-r", &s.to_string_lossy()]).await?;
    tokio::fs::remove_dir_all(&s).await?;
    Ok(())
}
async fn size_of(p: &Path) -> Result<i64> { Ok(serde_json::from_str::<Value>(&sh("qemu-img", &["info", "-U", "--output=json", &p.to_string_lossy()]).await?)?["virtual-size"].as_i64().unwrap_or(0)) }
/// Chỉ tăng, không bao giờ thu nhỏ ổ.
async fn grow(p: &Path, gb: i64) -> Result<()> { if gb > 0 && gb * (1 << 30) > size_of(p).await? { sh("qemu-img", &["resize", &p.to_string_lossy(), &format!("{gb}G")]).await?; } Ok(()) }
async fn stop(d: &str, soft: bool) -> Result<()> {
    if state(d).await? == "shut off" { return Ok(()); }
    if soft { let _ = virsh(&["shutdown", d]).await; for _ in 0..45 { tokio::time::sleep(Duration::from_secs(2)).await; if state(d).await? == "shut off" { return Ok(()); } } }
    virsh(&["destroy", d]).await?;
    Ok(())
}
async fn start(a: &Agent, r: &Req) -> Result<()> { let d = dom(r); if state(&d).await? != "running" { virsh(&["start", &d]).await?; } apply_fw(a, r.id).await }
fn kv(t: &str) -> HashMap<String, String> { t.lines().filter_map(|l| l.trim().split_once('=')).map(|(k, v)| (k.into(), v.into())).collect() }

/// Luật trong bridge: hướng nào có luật "cho phép" thì phần còn lại của hướng đó bị chặn.
pub fn nft(id: i64, rules: &Value) -> Result<String> {
    let (mut ins, mut outs, mut di, mut dout) = (String::new(), String::new(), "accept", "accept");
    for r in rules.as_array().unwrap_or(&vec![]) {
        let (dir, pr, act) = (val_str(&r["direction"]), val_str(&r["protocol"]), if r["action"] == "drop" { "drop" } else { "accept" });
        let src = val_str(&r["source"]);
        let (ip, len) = src.split_once('/').unwrap_or((&src, "0"));
        let ip: std::net::IpAddr = ip.parse()?;
        let len: u8 = len.parse()?;
        let inn = dir != "out";
        let mut m = String::new();
        if len > 0 { m += &format!("{} {} {ip}/{len} ", if ip.is_ipv4() { "ip" } else { "ip6" }, if inn { "saddr" } else { "daddr" }); }
        match pr.as_str() {
            "tcp" | "udp" => { m += &format!("meta l4proto {pr} "); if let Some(f) = r["port_from"].as_i64() { let t = r["port_to"].as_i64().unwrap_or(f); if !(1..=65535).contains(&f) || t < f || t > 65535 { bail!("cổng không hợp lệ"); } m += &format!("{pr} dport {f}-{t} "); } }
            "icmp" => m += "meta l4proto { icmp, icmpv6 } ",
            "all" | "any" | "" => {}
            _ => bail!("giao thức không hợp lệ"),
        }
        let line = format!("    {m}{act}\n");
        if inn { ins += &line; if act == "accept" { di = "drop"; } } else { outs += &line; if act == "accept" { dout = "drop"; } }
    }
    let base = "    ct state established,related accept\n    ether type arp accept\n    icmpv6 type { nd-neighbor-solicit, nd-neighbor-advert, nd-router-advert, nd-router-solicit } accept\n";
    let n = nic(id);
    Ok(format!("table bridge htc_{id}\ndelete table bridge htc_{id}\ntable bridge htc_{id} {{\n  chain vin {{\n{base}{ins}    {di}\n  }}\n  chain vout {{\n{base}{outs}    {dout}\n  }}\n  chain c_fwd {{\n    type filter hook forward priority 0; policy accept;\n    oifname \"{n}\" jump vin\n    iifname \"{n}\" jump vout\n  }}\n  chain c_in {{\n    type filter hook input priority 0; policy accept;\n    iifname \"{n}\" jump vout\n  }}\n  chain c_out {{\n    type filter hook output priority 0; policy accept;\n    oifname \"{n}\" jump vin\n  }}\n}}\n"))
}
async fn apply_fw(a: &Agent, id: i64) -> Result<()> { if let Ok(t) = tokio::fs::read_to_string(dir(a, id).join("firewall.nft")).await { sh_in("nft", &["-f", "-"], Some(&t)).await?; } Ok(()) }
fn vpc(r: &Req) -> Result<(i64, String)> { let i: i64 = r.arg("vpc_id").parse()?; if i <= 0 { bail!("vpc_id không hợp lệ") } Ok((i, format!("htcp{i}"))) }
async fn bridge(b: &str) -> Result<()> { if sh("ip", &["link", "show", b]).await.is_err() { sh("ip", &["link", "add", b, "type", "bridge"]).await?; } sh("ip", &["link", "set", b, "up"]).await?; Ok(()) }
pub async fn restore(a: &Agent) -> Result<()> {
    // Cần cho `ct state` trong bảng bridge.
    let _ = sh("modprobe", &["nf_conntrack_bridge"]).await;
    if let Some(l) = read_json(&a.cfg.data.join("vpcs.json")).await["ids"].as_array() { for i in l { bridge(&format!("htcp{i}")).await?; } }
    if let Ok(mut d) = tokio::fs::read_dir(a.cfg.data.join("vm")).await { while let Some(e) = d.next_entry().await? { if let Ok(id) = e.file_name().to_string_lossy().parse::<i64>() { if let Err(x) = apply_fw(a, id).await { tracing::warn!(id, "tường lửa: {x:#}"); } } } }
    Ok(())
}
async fn save_vpcs(a: &Agent, f: impl FnOnce(&mut Vec<i64>)) -> Result<()> { let p = a.cfg.data.join("vpcs.json"); let mut l: Vec<i64> = read_json(&p).await["ids"].as_array().map(|x| x.iter().filter_map(|v| v.as_i64()).collect()).unwrap_or_default(); f(&mut l); l.dedup(); write_private(&p, &json!({"ids": l}).to_string()).await }
fn ready(r: &Req) -> Outcome { Outcome { data: json!({"remote_id": dom(r), "node": hostname()}), username: Some("root".into()), power: Some("running".into()), ips: r.ips.iter().map(|i| i.address.clone()).collect(), ..Default::default() } }
fn hostname() -> String { std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default().trim().into() }

pub async fn call(a: &A, op: &str, r: &Req) -> Result<Outcome> {
    let (d, p) = (dom(r), dir(a, r.id));
    Ok(match op {
        "test" => Outcome::view(json!({"version": virsh(&["version", "--daemon"]).await?.lines().last().unwrap_or("").trim(), "kvm": Path::new("/dev/kvm").exists()})),
        "inventory" => {
            let mut v = vec![];
            for n in virsh(&["list", "--all", "--name"]).await?.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) {
                let i: HashMap<String, String> = virsh(&["dominfo", n]).await?.lines().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.into(), v.trim().into())).collect();
                v.push(json!({"remote_id": n, "name": n, "status": i.get("State"), "cpu": i.get("CPU(s)").and_then(|x| x.parse::<i64>().ok()), "ram_mb": i.get("Max memory").and_then(|x| x.split_whitespace().next()?.parse::<i64>().ok()).map(|k| k / 1024)}));
            }
            Outcome::view(json!(v))
        }
        "templates" => { let mut v = vec![]; if let Ok(mut l) = tokio::fs::read_dir(a.cfg.data.join("templates")).await { while let Some(e) = l.next_entry().await? { if let Some(n) = e.file_name().to_string_lossy().strip_suffix(".qcow2") { v.push(json!({"id": n, "name": n, "size_gb": (e.metadata().await?.len() as f64 / 1e8).round() / 10.0})); } } } Outcome::view(json!(v)) }
        "template_pull" => { pull(a, &name_arg(r, "name")?, &r.arg("url"), &r.arg("sha256")).await?; Outcome::ok() }
        "create" => {
            // Máy đã có nghĩa là lần trước đã xong phần tạo; chạy lại không tạo máy thứ hai.
            if state(&d).await.is_err() {
                tokio::fs::create_dir_all(&p).await?;
                disk(a, r, &p).await?;
                let x = xml(r, &p, &vnc_pw(), Path::new("/dev/kvm").exists());
                write_private(&p.join("domain.xml"), &x).await?;
                virsh(&["define", &p.join("domain.xml").to_string_lossy()]).await?;
            }
            virsh(&["autostart", &d]).await?;
            start(a, r).await?;
            ready(r)
        }
        "start" => { start(a, r).await?; Outcome::power("running") }
        "stop" => { stop(&d, false).await?; Outcome::power("stopped") }
        "shutdown" => { stop(&d, true).await?; Outcome::power("stopped") }
        "reboot" => { if state(&d).await? == "running" { if virsh(&["reboot", &d]).await.is_err() { virsh(&["reset", &d]).await?; } } else { start(a, r).await?; } Outcome::power("running") }
        "suspend" => { stop(&d, true).await?; virsh(&["autostart", "--disable", &d]).await?; Outcome::power("stopped") }
        "unsuspend" => { virsh(&["autostart", &d]).await?; start(a, r).await?; Outcome::power("running") }
        "terminate" => {
            if state(&d).await.is_ok() { stop(&d, false).await?; virsh(&["undefine", "--nvram", "--managed-save", "--snapshots-metadata", &d]).await?; }
            if p.join("firewall.nft").exists() { let _ = sh("nft", &["delete", "table", "bridge", &format!("htc_{}", r.id)]).await; }
            if p.exists() { tokio::fs::remove_dir_all(&p).await?; }
            Outcome::power("stopped")
        }
        "change_package" => {
            let on = state(&d).await? != "shut off";
            let (c, m) = (r.num("cpu", 1).to_string(), format!("{}M", r.num("ram_mb", 1024)));
            if on { stop(&d, true).await?; }
            virsh(&["setvcpus", &d, &c, "--config", "--maximum"]).await?;
            virsh(&["setvcpus", &d, &c, "--config"]).await?;
            virsh(&["setmaxmem", &d, &m, "--config"]).await?;
            virsh(&["setmem", &d, &m, "--config"]).await?;
            let g = grow(&p.join("disk.qcow2"), r.num("disk_gb", 0)).await;
            if on { start(a, r).await?; }
            g?;
            Outcome::power(if on { "running" } else { "stopped" })
        }
        "change_password" => {
            let pw = r.arg("password");
            virsh(&["set-user-password", &d, "root", &pw]).await.map_err(|_| anyhow!("không đổi được mật khẩu: máy phải đang chạy và có qemu-guest-agent"))?;
            Outcome { password: Some(pw), ..Default::default() }
        }
        "reinstall" => {
            stop(&d, false).await?;
            // Dựng ổ mới xong mới thay ổ cũ, nên lỗi mẫu không làm mất dữ liệu.
            for s in virsh(&["snapshot-list", &d, "--name"]).await?.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) { virsh(&["snapshot-delete", &d, s, "--metadata"]).await?; }
            disk(a, r, &p).await?;
            start(a, r).await?;
            ready(r)
        }
        "console" => {
            if state(&d).await? != "running" { bail!("máy đang tắt"); }
            let pw = vnc_pw();
            virsh(&["qemu-monitor-command", &d, "--hmp", &format!("set_password vnc {pw}")]).await?;
            virsh(&["qemu-monitor-command", &d, "--hmp", "expire_password vnc +120"]).await?;
            let disp = virsh(&["domdisplay", &d]).await?;
            let n: u16 = disp.trim().rsplit(':').next().and_then(|x| x.parse().ok()).ok_or_else(|| anyhow!("không đọc được cổng VNC: {}", disp.trim()))?;
            Outcome::view(json!({"path": open_console(a, if n < 5900 { 5900 + n } else { n }).await, "password": pw}))
        }
        "snapshot_create" => { let n = name_arg(r, "name")?; virsh(&["snapshot-create-as", &d, &n, "--atomic"]).await?; Outcome::view(json!({"remote_id": n})) }
        "snapshot_restore" => { virsh(&["snapshot-revert", &d, &name_arg(r, "remote_id")?, "--force"]).await?; apply_fw(a, r.id).await?; Outcome::power(if state(&d).await? == "running" { "running" } else { "stopped" }) }
        "snapshot_delete" => { let n = name_arg(r, "remote_id")?; if virsh(&["snapshot-list", &d, "--name"]).await?.lines().any(|l| l.trim() == n) { virsh(&["snapshot-delete", &d, &n]).await?; } Outcome::ok() }
        "backup_create" => {
            let n = name_arg(r, "name")?;
            let bd = a.cfg.backup.join(r.id.to_string());
            tokio::fs::create_dir_all(&bd).await?;
            let (raw, dst) = (bd.join(format!("{n}.part")), bd.join(format!("{n}.qcow2")));
            let _ = tokio::fs::remove_file(&raw).await;
            let src = if state(&d).await? == "running" {
                let x = bd.join(format!("{n}.xml"));
                write_private(&x, &format!("<domainbackup mode='push'><disks><disk name='vda' backup='yes' type='file'><target file='{}'/><driver type='qcow2'/></disk></disks></domainbackup>", esc(&raw.to_string_lossy()))).await?;
                let b = virsh(&["backup-begin", &d, &x.to_string_lossy()]).await;
                tokio::fs::remove_file(&x).await?;
                b?;
                let end = Instant::now() + Duration::from_secs(1500);
                while !virsh(&["domjobinfo", &d]).await?.contains("None") { if Instant::now() > end { let _ = virsh(&["domjobabort", &d]).await; bail!("sao lưu quá 25 phút, đã dừng"); } tokio::time::sleep(Duration::from_secs(2)).await; }
                if !virsh(&["domjobinfo", &d, "--completed"]).await?.contains("Completed") { bail!("libvirt báo sao lưu không hoàn tất"); }
                raw.clone()
            } else { p.join("disk.qcow2") };
            sh("qemu-img", &["convert", "-c", "-O", "qcow2", &src.to_string_lossy(), &dst.with_extension("tmp").to_string_lossy()]).await?;
            tokio::fs::rename(dst.with_extension("tmp"), &dst).await?;
            let _ = tokio::fs::remove_file(&raw).await;
            Outcome::view(json!({"remote_id": n, "size_gb": (tokio::fs::metadata(&dst).await?.len() as f64 / 1e7).round() / 100.0}))
        }
        "backup_restore" => {
            let b = a.cfg.backup.join(r.id.to_string()).join(format!("{}.qcow2", name_arg(r, "remote_id")?));
            if !b.exists() { return Err(Gone("không thấy tệp sao lưu".into()).into()); }
            let t = p.join("disk.restore");
            sh("qemu-img", &["convert", "-O", "qcow2", &b.to_string_lossy(), &t.to_string_lossy()]).await?;
            grow(&t, r.num("disk_gb", 0)).await?;
            stop(&d, true).await?;
            for s in virsh(&["snapshot-list", &d, "--name"]).await?.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) { virsh(&["snapshot-delete", &d, s, "--metadata"]).await?; }
            tokio::fs::rename(&t, p.join("disk.qcow2")).await?;
            start(a, r).await?;
            Outcome::power("running")
        }
        "backup_delete" => { let b = a.cfg.backup.join(r.id.to_string()).join(format!("{}.qcow2", name_arg(r, "remote_id")?)); if b.exists() { tokio::fs::remove_file(b).await?; } Outcome::ok() }
        "firewall_sync" => { let t = nft(r.id, &r.args["rules"])?; sh_in("nft", &["-c", "-f", "-"], Some(&t)).await?; write_private(&p.join("firewall.nft"), &t).await?; apply_fw(a, r.id).await?; Outcome::ok() }
        "status" | "usage" => {
            let st = state(&d).await?;
            if st != "running" { return Ok(Outcome { power: Some("stopped".into()), view: json!({"state": st}), ..Default::default() }); }
            let m = kv(&virsh(&["domstats", &d, "--cpu-total", "--balloon", "--interface", "--block", "--vcpu"]).await?);
            let g = |k: &str| m.get(k).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
            let (rx, tx) = (g("net.0.rx.bytes"), g("net.0.tx.bytes"));
            if op == "usage" {
                let f = p.join("traffic.json");
                let o = read_json(&f).await;
                let (now, old) = (rx + tx, o["last"].as_f64().unwrap_or(0.0));
                write_private(&f, &json!({"last": now}).to_string()).await?;
                // Bộ đếm về 0 mỗi khi máy khởi động lại.
                return Ok(Outcome { usage: vec![htc_modules::Usage { metric: "bandwidth_gb".into(), value: (if now >= old { now - old } else { now }) / 1e9, gauge: false }], ..Default::default() });
            }
            let (t, at) = (g("cpu.time"), Instant::now());
            let prev = a.cpu.lock().await.insert(d.clone(), (t, at));
            let cpu = match prev { Some((o, w)) if t >= o && w.elapsed() > Duration::from_secs(1) => Some(((t - o) / 1e7 / w.elapsed().as_secs_f64() / g("vcpu.current").max(1.0)).min(100.0)), _ => None };
            let ram = if g("balloon.available") > 0.0 { 100.0 * (1.0 - g("balloon.usable").max(g("balloon.unused")) / g("balloon.available")) } else { 0.0 };
            // Theo góc nhìn của máy ảo: gói đi vào card trên host là gói máy gửi ra.
            Outcome { power: Some("running".into()), view: json!({"state": st, "cpu": cpu, "ram": ram, "net_in": rx as i64, "net_out": tx as i64}), ..Default::default() }
        }
        "ha_start" => {
            // CMP chỉ gọi khi đã xác nhận tắt nguồn node cũ; thư mục máy phải nằm trên lưu trữ dùng chung.
            let x = p.join("domain.xml");
            if !x.exists() || !p.join("disk.qcow2").exists() { bail!("không thấy ổ của máy; HA cần HTC_AGENT_DATA nằm trên lưu trữ dùng chung"); }
            if state(&d).await.is_err() { virsh(&["define", &x.to_string_lossy()]).await?; }
            virsh(&["autostart", &d]).await?;
            start(a, r).await?;
            Outcome { data: json!({"node": hostname()}), power: Some("running".into()), ..Default::default() }
        }
        "migrate" => { let t = name_arg(r, "target")?; virsh(&["migrate", "--live", "--persistent", "--undefinesource", "--auto-converge", &d, &format!("qemu+ssh://{t}/system")]).await?; Outcome::data(json!({"node": t})) }
        "vpc_create" => { let (i, b) = vpc(r)?; bridge(&b).await?; save_vpcs(a, |l| if !l.contains(&i) { l.push(i) }).await?; Outcome::ok() }
        "vpc_delete" => { let (i, b) = vpc(r)?; if sh("ip", &["link", "show", &b]).await.is_ok() { sh("ip", &["link", "del", &b]).await?; } save_vpcs(a, |l| l.retain(|x| *x != i)).await?; Outcome::ok() }
        "vpc_attach" | "vpc_detach" => {
            let (i, b) = vpc(r)?;
            let m = mac(r.id, 1 + (i % 40) as u8);
            let mut v = vec![if op == "vpc_attach" { "attach-interface" } else { "detach-interface" }, d.as_str(), "--type", "bridge", "--mac", m.as_str(), "--config"];
            if op == "vpc_attach" { v.extend(["--source", b.as_str(), "--model", "virtio"]); }
            if state(&d).await? == "running" { v.push("--live"); }
            virsh(&v).await?;
            Outcome::view(json!({"mac": m, "note": "Đặt IP trong dải của mạng riêng cho card mới bên trong máy."}))
        }
        _ => bail!("KVM không hỗ trợ {op}"),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{agent, req};
    #[test]
    fn identity_and_xml() {
        assert_eq!(mac(7, 0), "52:54:00:00:00:07");
        assert_ne!(mac(7, 1), mac(7, 0));
        let x = xml(&req(json!({"cpu": "2", "ram_mb": "2048", "net_mbps": "100"})), Path::new("/d"), "a'b", false);
        assert!(x.contains("<vcpu>2</vcpu>") && x.contains("clean-traffic") && x.contains("a&apos;b") && x.contains("listen='127.0.0.1'"), "{x}");
    }
    #[test]
    fn seed_is_valid_and_has_network() {
        let (u, _, n) = cloud_init(&req(json!({"user_data": "#!/bin/bash\necho 'x: y'"})), "52:54:00:00:00:07");
        let v: Value = serde_json::from_str(u.strip_prefix("#cloud-config\n").unwrap()).unwrap();
        assert_eq!(v["chpasswd"]["users"][0]["password"], "Mk-12345678");
        assert_eq!(serde_json::from_str::<Value>(&n).unwrap()["ethernets"]["id0"]["routes"][0]["via"], "203.0.113.1");
    }
    #[tokio::test]
    async fn firewall_text_is_accepted_by_nft() {
        let t = nft(7, &json!([{"direction": "in", "protocol": "tcp", "port_from": 22, "port_to": 22, "source": "203.0.113.0/24", "action": "accept"}, {"direction": "in", "protocol": "icmp", "source": "0.0.0.0/0", "action": "accept"}, {"direction": "out", "protocol": "udp", "port_from": 53, "source": "2001:db8::/32", "action": "drop"}])).unwrap();
        let vin = t.split("chain vin").nth(1).unwrap().split('}').nth(1).unwrap();
        assert!(vin.contains("icmp"));
        assert!(t.contains("    drop\n  }\n  chain vout"), "{t}");
        assert!(nft(7, &json!([{"protocol": "tcp; flush", "source": "0.0.0.0/0"}])).is_err());
        // Nhân trong container kiểm thử có thể thiếu nf_conntrack_bridge; phần còn lại vẫn phải được nft chấp nhận.
        let t = if sh("modprobe", &["nf_conntrack_bridge"]).await.is_ok() { t } else { t.replace("    ct state established,related accept\n", "") };
        match sh_in("nft", &["-c", "-f", "-"], Some(&t)).await { Ok(_) => {}, Err(e) => assert!(e.to_string().contains("Operation not permitted") || e.to_string().contains("không chạy được") || e.to_string().contains("cache initialization"), "{e}") }
    }
    /// Chạy khi có libvirt: `HTC_TEST_KVM=1 cargo test -p htc-agent -- --ignored`.
    #[tokio::test]
    #[ignore = "cần libvirt"]
    async fn real_libvirt_lifecycle() {
        let d = PathBuf::from("/var/lib/htc-agent-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("templates")).unwrap();
        sh("qemu-img", &["create", "-f", "qcow2", d.join("templates/t.qcow2").to_str().unwrap(), "64M"]).await.unwrap();
        let a = agent(&d);
        let mut r = req(json!({"template": "t", "disk_gb": "1", "ram_mb": "256", "bridge": "virbr-t"}));
        r.ips[0].bridge = "virbr-t".into();
        bridge("virbr-t").await.unwrap();
        for op in ["create", "create", "status", "console", "usage"] { let o = call(&a, op, &r).await.unwrap_or_else(|e| panic!("{op}: {e:#}")); if op == "status" { assert_eq!(o.power.as_deref(), Some("running")); } if op == "console" { assert!(o.view["path"].as_str().unwrap().len() > 30); } }
        r.args = json!({"name": "s1", "remote_id": "s1"});
        for op in ["snapshot_create", "snapshot_restore", "snapshot_delete", "backup_create"] { call(&a, op, &r).await.unwrap_or_else(|e| panic!("{op}: {e:#}")); }
        call(&a, "stop", &r).await.unwrap();
        r.config["cpu"] = json!("2");
        r.config["disk_gb"] = json!("2");
        call(&a, "change_package", &r).await.unwrap();
        assert_eq!(size_of(&dir(&a, 7).join("disk.qcow2")).await.unwrap(), 2 << 30);
        for op in ["backup_restore", "backup_delete", "inventory", "terminate", "terminate"] { call(&a, op, &r).await.unwrap_or_else(|e| panic!("{op}: {e:#}")); }
        assert!(call(&a, "status", &r).await.unwrap_err().is::<Gone>());
        assert!(!dir(&a, 7).exists());
        sh("ip", &["link", "del", "virbr-t"]).await.unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }
}
