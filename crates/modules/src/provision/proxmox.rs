use super::{vm_fields, VM_OPS};
use crate::*;

pub struct Proxmox;
struct Vm { node: String, kind: &'static str, id: String }
impl Vm {
    fn p(&self, s: &str) -> String {
        format!("nodes/{}/{}/{}{s}", self.node, self.kind, self.id)
    }
}
impl Proxmox {
    async fn api(c: &Ctx, m: &str, p: &str, form: &[(&str, String)]) -> Result<Value> {
        let m = reqwest::Method::from_bytes(m.as_bytes()).unwrap();
        let mut rb = c.http()?.request(m.clone(), format!("{}/api2/json/{p}", c.base_url(8006))).header("Authorization", format!("PVEAPIToken={}={}", c.server.username, c.server.secret));
        if m == reqwest::Method::GET || m == reqwest::Method::DELETE { rb = rb.query(form) } else { rb = rb.form(form) }
        let (st, body) = http::text_any(rb).await?;
        if !st.is_success() {
            // Proxmox để lý do trong dòng trạng thái và `errors`.
            let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let msg = if body.contains("does not exist") { return Err(ModError::NotFound(http::clip(&body))) } else { [val_str(&v["message"]), val_str(&v["errors"])].join(" ") };
            return Err(remote(format!("HTTP {} {}", st.as_u16(), msg.trim())));
        }
        Ok(serde_json::from_str::<Value>(&body).map_err(|e| remote(e.to_string()))?["data"].take())
    }
    async fn wait(c: &Ctx, node: &str, upid: &Value) -> Result<()> {
        let Some(u) = upid.as_str().filter(|u| u.starts_with("UPID:")) else { return Ok(()) };
        let p = format!("nodes/{node}/tasks/{}/status", u.replace(':', "%3A").replace('@', "%40").replace('!', "%21"));
        http::poll(900, 1500, || async {
            let v = Self::api(c, "GET", &p, &[]).await?;
            if val_str(&v["status"]) != "stopped" {
                return Ok(None);
            }
            let e = val_str(&v["exitstatus"]);
            if e == "OK" || e.starts_with("WARNINGS") { Ok(Some(())) } else { Err(remote(format!("tác vụ Proxmox lỗi: {e}"))) }
        }).await
    }
    async fn vm(c: &Ctx) -> Result<Vm> {
        let id = c.remote_id()?;
        // Máy có thể đã chuyển node (HA, live migration): luôn hỏi lại cluster.
        let all = Self::api(c, "GET", "cluster/resources", &[("type", "vm".into())]).await?;
        let r = all.as_array().and_then(|a| a.iter().find(|x| val_str(&x["vmid"]) == id)).ok_or_else(|| ModError::NotFound(format!("VM {id}")))?;
        Ok(Vm { node: val_str(&r["node"]), kind: if r["type"] == "lxc" { "lxc" } else { "qemu" }, id })
    }
    async fn power(c: &Ctx, v: &Vm, a: &str) -> Result<()> {
        let r = Self::api(c, "POST", &v.p(&format!("/status/{a}")), &[]).await?;
        Self::wait(c, &v.node, &r).await
    }
    async fn pick_node(c: &Ctx) -> Result<String> {
        let nodes = Self::api(c, "GET", "nodes", &[]).await?;
        let want: Vec<String> = c.srv("nodes").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        let empty = vec![];
        let mut l: Vec<(f64, String)> = nodes.as_array().unwrap_or(&empty).iter().filter(|n| n["status"] == "online").map(|n| (n["mem"].as_f64().unwrap_or(0.0) / n["maxmem"].as_f64().unwrap_or(1.0), val_str(&n["node"]))).filter(|n| want.is_empty() || want.contains(&n.1)).collect();
        l.sort_by(|a, b| a.0.total_cmp(&b.0));
        l.first().map(|n| n.1.clone()).ok_or_else(|| remote("không có node Proxmox nào đang chạy"))
    }
    async fn configure(c: &Ctx, v: &Vm, first: bool) -> Result<()> {
        let mut p = vec![("cores", c.cfg_or("cpu", "1")), ("memory", c.cfg_or("ram_mb", "1024"))];
        let s = &c.service;
        if first && v.kind == "qemu" {
            let rate = c.cfg("net_mbps").parse::<f64>().unwrap_or(0.0);
            let mut net = format!("virtio,bridge={},firewall=1", s.ips.first().map(|i| i.bridge.clone()).filter(|b| !b.is_empty()).unwrap_or(c.cfg_or("bridge", "vmbr0")));
            if let Some(t) = s.ips.first().and_then(|i| i.vlan) { net += &format!(",tag={t}"); }
            if rate > 0.0 { net += &format!(",rate={}", rate / 8.0); }
            p.push(("net0", net));
            p.push(("ciuser", c.cfg_or("ciuser", "root")));
            p.push(("cipassword", s.password.clone()));
            p.push(("ipconfig0", ipconfig(&s.ips)));
            let ns = s.ips.iter().flat_map(|i| i.dns.clone()).collect::<Vec<_>>().join(" ");
            if !ns.is_empty() { p.push(("nameserver", ns)); }
            if !s.ssh_keys.is_empty() {
                let k: String = url::form_urlencoded::byte_serialize(s.ssh_keys.join("\n").as_bytes()).collect();
                p.push(("sshkeys", k.replace('+', "%20")));
            }
            p.push(("onboot", "1".into()));
        }
        let r = Self::api(c, if v.kind == "qemu" { "POST" } else { "PUT" }, &v.p("/config"), &p).await?;
        Self::wait(c, &v.node, &r).await?;
        let conf = Self::api(c, "GET", &v.p("/config"), &[]).await?;
        let disk = if v.kind == "lxc" { "rootfs".to_string() } else { ["scsi0", "virtio0", "sata0", "ide0"].iter().find(|d| conf[**d].is_string()).map(|s| s.to_string()).ok_or_else(|| remote("mẫu không có ổ đĩa hệ điều hành"))? };
        let cur = size_gb(&val_str(&conf[&disk]));
        let want = c.cfg_i64("disk_gb", 0);
        if want > cur {
            let r = Self::api(c, "PUT", &v.p("/resize"), &[("disk", disk), ("size", format!("{want}G"))]).await?;
            Self::wait(c, &v.node, &r).await?;
        }
        Ok(())
    }
    async fn build(c: &Ctx, id: String, node_hint: Option<String>) -> Result<Outcome> {
        let tpl = c.cfg("template");
        if tpl.is_empty() { return Err(cfg_err("chưa chọn mẫu hệ điều hành")); }
        let all = Self::api(c, "GET", "cluster/resources", &[("type", "vm".into())]).await?;
        let empty = vec![];
        let list = all.as_array().unwrap_or(&empty);
        let target = match node_hint { Some(n) => n, None => Self::pick_node(c).await? };
        let name = c.hostname();
        let (kind, src) = if tpl.contains(":vztmpl/") {
            ("lxc", target.clone())
        } else {
            let t = list.iter().find(|x| val_str(&x["vmid"]) == tpl || val_str(&x["name"]) == tpl).ok_or_else(|| ModError::NotFound(format!("mẫu {tpl}")))?;
            ("qemu", val_str(&t["node"]))
        };
        let v = Vm { node: target.clone(), kind, id: id.clone() };
        let found = list.iter().find(|x| val_str(&x["vmid"]) == id);
        // Không bao giờ đụng vào máy do người khác tạo tình cờ trùng VMID.
        if found.is_some_and(|x| val_str(&x["name"]) != name && c.data("remote_id").is_empty()) {
            return Err(cfg_err(format!("VMID {id} đã có máy khác dùng; đổi `Mốc VMID` của cụm")));
        }
        let exists = found.is_some();
        if !exists {
            let r = if kind == "lxc" {
                let s = &c.service;
                let net = format!("name=eth0,bridge={},{}", c.cfg_or("bridge", "vmbr0"), ipconfig(&s.ips));
                let mut p = vec![("vmid", id.clone()), ("ostemplate", tpl), ("hostname", name), ("password", s.password.clone()), ("cores", c.cfg_or("cpu", "1")), ("memory", c.cfg_or("ram_mb", "1024")), ("swap", "0".into()), ("rootfs", format!("{}:{}", c.cfg_or("storage", "local-lvm"), c.cfg_or("disk_gb", "10"))), ("net0", net), ("unprivileged", "1".into()), ("onboot", "1".into()), ("tags", format!("cmp-{}", s.id))];
                if !s.ssh_keys.is_empty() { p.push(("ssh-public-keys", s.ssh_keys.join("\n"))); }
                Self::api(c, "POST", &format!("nodes/{target}/lxc"), &p).await?
            } else {
                let t = list.iter().find(|x| val_str(&x["vmid"]) == tpl || val_str(&x["name"]) == tpl).unwrap();
                let mut p = vec![("newid", id.clone()), ("name", name), ("full", "1".into()), ("target", target.clone())];
                let st = c.cfg("storage");
                if !st.is_empty() { p.push(("storage", st)); }
                let pool = c.srv("pool");
                if !pool.is_empty() { p.push(("pool", pool)); }
                Self::api(c, "POST", &format!("nodes/{src}/qemu/{}/clone", val_str(&t["vmid"])), &p).await?
            };
            let data = json!({"remote_id": id, "node": target, "kind": kind, "building": true});
            Self::wait(c, if kind == "lxc" { &target } else { &src }, &r).await.map_err(|e| ModError::Partial { data, message: e.to_string() })?;
        }
        let data = json!({"remote_id": id, "node": target, "kind": kind, "building": true});
        let go = async {
            if kind == "qemu" { Self::configure(c, &v, true).await?; }
            Self::power(c, &v, "start").await
        };
        go.await.map_err(|e| ModError::Partial { data: data.clone(), message: e.to_string() })?;
        Ok(Outcome { data: json!({"remote_id": id, "node": target, "kind": kind, "building": false}), username: Some(c.cfg_or("ciuser", "root")), power: Some("running".into()), ips: c.service.ips.iter().map(|i| i.address.clone()).collect(), ..Default::default() })
    }
}
fn ipconfig(ips: &[IpLease]) -> String {
    let mut out = vec![];
    for (fam, v4) in [("ip", true), ("ip6", false)] {
        match ips.iter().find(|i| i.address.contains(':') != v4) {
            Some(i) => { out.push(format!("{fam}={}/{}", i.address, i.prefix)); if !i.gateway.is_empty() { out.push(format!("gw{}={}", if v4 { "" } else { "6" }, i.gateway)); } }
            None if v4 => out.push("ip=dhcp".into()),
            None => {}
        }
    }
    out.join(",")
}
fn size_gb(conf: &str) -> i64 {
    conf.split(',').find_map(|p| p.strip_prefix("size=")).map(|s| { let n: f64 = s.trim_end_matches(char::is_alphabetic).parse().unwrap_or(0.0); (match s.chars().last() { Some('T') => n * 1024.0, Some('M') => n / 1024.0, _ => n }).ceil() as i64 }).unwrap_or(0)
}

#[async_trait]
impl Module for Proxmox {
    fn meta(&self) -> Meta {
        Meta::new("proxmox", "Proxmox VE", "vm").desc("Máy ảo KVM và container LXC trên cụm Proxmox VE bằng API token (`user@pam!ten`).")
            .server(vec![f("vmid_base", "Mốc VMID").kind("number").def(100000).help("VMID = mốc + mã dịch vụ"), f("nodes", "Chỉ dùng các node").help("Cách nhau bằng dấu phẩy; bỏ trống để tự chọn node nhẹ tải nhất"), f("pool", "Resource pool"), f("backup_storage", "Kho sao lưu").def("local"), f("ha_group", "Nhóm HA")])
            .product(vm_fields(vec![f("storage", "Kho ổ đĩa").def("local-lvm"), f("bridge", "Bridge").def("vmbr0"), f("net_mbps", "Băng thông (Mbps)").kind("number"), f("ciuser", "Người dùng cloud-init").def("root"), f("ip_count", "Số IPv4").kind("number").def(1)]))
            .ops(&[VM_OPS, &["ha_set", "migrate", "inventory", "templates", "nodes"]].concat(), &["start", "stop", "shutdown", "reboot", "console", "reinstall", "change_password", "snapshot_create", "snapshot_restore", "snapshot_delete", "backup_create", "backup_restore", "backup_delete", "firewall_sync"])
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        match op {
            "test" => return Ok(Outcome::view(Self::api(c, "GET", "version", &[]).await?)),
            "nodes" => return Ok(Outcome::view(Self::api(c, "GET", "nodes", &[]).await?)),
            "inventory" | "templates" => {
                let v = Self::api(c, "GET", "cluster/resources", &[("type", "vm".into())]).await?;
                let want = if op == "templates" { 1 } else { 0 };
                return Ok(Outcome::view(json!(v.as_array().unwrap_or(&vec![]).iter().filter(|x| x["template"].as_i64().unwrap_or(0) == want).map(|x| json!({"remote_id": x["vmid"], "name": x["name"], "node": x["node"], "status": x["status"], "cpu": x["maxcpu"], "ram_mb": x["maxmem"].as_i64().unwrap_or(0) >> 20, "disk_gb": x["maxdisk"].as_i64().unwrap_or(0) >> 30})).collect::<Vec<_>>())));
            }
            "create" => {
                if c.service.data["building"] == json!(false) { return Ok(Outcome::ok()); }
                let known = c.data("remote_id");
                // Mã VM cố định theo dịch vụ: chạy lại không bao giờ sinh máy thứ hai.
                let id = if known.is_empty() { (c.srv("vmid_base").parse::<i64>().unwrap_or(100_000) + c.service.id).to_string() } else { known };
                return Self::build(c, id, Some(c.data("node")).filter(|n| !n.is_empty())).await;
            }
            _ => {}
        }
        let v = match Self::vm(c).await {
            Err(ModError::NotFound(_)) if op == "terminate" => return Ok(Outcome::ok()),
            r => r?,
        };
        Ok(match op {
            "start" | "stop" | "shutdown" | "reboot" => {
                Self::power(c, &v, op).await?;
                Outcome::power(if op == "stop" || op == "shutdown" { "stopped" } else { "running" })
            }
            "suspend" => { Self::power(c, &v, "stop").await?; Self::api(c, "PUT", &v.p("/config"), &[("onboot", "0".into())]).await?; Outcome::power("stopped") }
            "unsuspend" => { Self::api(c, "PUT", &v.p("/config"), &[("onboot", "1".into())]).await?; Self::power(c, &v, "start").await?; Outcome::power("running") }
            "terminate" => {
                if Self::api(c, "GET", &v.p("/status/current"), &[]).await?["status"] == "running" { Self::power(c, &v, "stop").await?; }
                let r = Self::api(c, "DELETE", &v.p(""), &[("purge", "1".into()), ("destroy-unreferenced-disks", "1".into())]).await?;
                Self::wait(c, &v.node, &r).await?;
                Outcome::ok()
            }
            "change_package" => {
                Self::configure(c, &v, false).await?;
                let cur = Self::api(c, "GET", &v.p("/status/current"), &[]).await?;
                if cur["status"] == "running" && v.kind == "qemu" { Self::power(c, &v, "reboot").await?; }
                Outcome::ok()
            }
            "change_password" => {
                let p = val_str(&a["password"]);
                if v.kind != "qemu" { return Err(ModError::Unsupported("change_password cho LXC".into())); }
                Self::api(c, "POST", &v.p("/agent/set-user-password"), &[("username", c.cfg_or("ciuser", "root")), ("password", p.clone())]).await?;
                Self::api(c, "PUT", &v.p("/config"), &[("cipassword", p.clone())]).await?;
                Outcome { password: Some(p), ..Default::default() }
            }
            "reinstall" => {
                if Self::api(c, "GET", &v.p("/status/current"), &[]).await?["status"] == "running" { Self::power(c, &v, "stop").await?; }
                let r = Self::api(c, "DELETE", &v.p(""), &[("purge", "1".into())]).await?;
                Self::wait(c, &v.node, &r).await?;
                Self::build(c, v.id.clone(), Some(v.node.clone())).await?
            }
            "status" => {
                let s = Self::api(c, "GET", &v.p("/status/current"), &[]).await?;
                let n = |k: &str| s[k].as_f64().unwrap_or(0.0);
                Outcome { power: Some(val_str(&s["status"])), data: json!({"node": v.node}), view: json!({"cpu": n("cpu") * 100.0, "ram": 100.0 * n("mem") / n("maxmem").max(1.0), "disk": 100.0 * n("disk") / n("maxdisk").max(1.0), "net_in": n("netin") as i64, "net_out": n("netout") as i64, "uptime": n("uptime") as i64, "node": v.node}), ..Default::default() }
            }
            "usage" => {
                let s = Self::api(c, "GET", &v.p("/status/current"), &[]).await?;
                Outcome { usage: vec![Usage { metric: "net_total_gb".into(), value: (s["netin"].as_f64().unwrap_or(0.0) + s["netout"].as_f64().unwrap_or(0.0)) / 1e9, gauge: true }], ..Default::default() }
            }
            "console" => {
                let r = Self::api(c, "POST", &v.p("/vncproxy"), &[("websocket", "1".into())]).await?;
                let enc: String = url::form_urlencoded::byte_serialize(val_str(&r["ticket"]).as_bytes()).collect();
                Outcome::view(json!({"type": "vnc", "password": r["ticket"], "upstream": format!("{}/api2/json/{}?port={}&vncticket={enc}", c.base_url(8006).replacen("http", "ws", 1), v.p("/vncwebsocket"), val_str(&r["port"])), "auth": format!("PVEAPIToken={}={}", c.server.username, c.server.secret)}))
            }
            "snapshot_create" => {
                let name = format!("cmp{}", chrono::Utc::now().timestamp());
                let r = Self::api(c, "POST", &v.p("/snapshot"), &[("snapname", name.clone()), ("description", val_str(&a["name"]))]).await?;
                Self::wait(c, &v.node, &r).await?;
                Outcome::view(json!({"remote_id": name}))
            }
            "snapshot_restore" => {
                let r = Self::api(c, "POST", &v.p(&format!("/snapshot/{}/rollback", safe(&a["remote_id"])?)), &[]).await?;
                Self::wait(c, &v.node, &r).await?;
                Self::power(c, &v, "start").await.ok();
                Outcome::power("running")
            }
            "snapshot_delete" => { let r = Self::api(c, "DELETE", &v.p(&format!("/snapshot/{}", safe(&a["remote_id"])?)), &[]).await?; Self::wait(c, &v.node, &r).await?; Outcome::ok() }
            "backup_create" => {
                let st = Some(c.srv("backup_storage")).filter(|s| !s.is_empty()).unwrap_or("local".into());
                let r = Self::api(c, "POST", &format!("nodes/{}/vzdump", v.node), &[("vmid", v.id.clone()), ("storage", st.clone()), ("mode", "snapshot".into()), ("compress", "zstd".into())]).await?;
                Self::wait(c, &v.node, &r).await?;
                let l = Self::api(c, "GET", &format!("nodes/{}/storage/{st}/content", v.node), &[("content", "backup".into()), ("vmid", v.id.clone())]).await?;
                let b = l.as_array().and_then(|a| a.iter().max_by_key(|b| b["ctime"].as_i64())).ok_or_else(|| remote("không thấy bản sao lưu vừa tạo"))?;
                Outcome::view(json!({"remote_id": b["volid"], "size_gb": b["size"].as_f64().unwrap_or(0.0) / 1e9}))
            }
            "backup_restore" => {
                let vol = val_str(&a["remote_id"]);
                if !vol.contains(&format!("-{}-", v.id)) && !vol.contains(&format!("/{}/", v.id)) { return Err(cfg_err("bản sao lưu không thuộc máy này")); }
                if Self::api(c, "GET", &v.p("/status/current"), &[]).await?["status"] == "running" { Self::power(c, &v, "stop").await?; }
                let key = if v.kind == "qemu" { "archive" } else { "ostemplate" };
                let mut p = vec![("vmid", v.id.clone()), (key, vol), ("force", "1".into())];
                if v.kind == "lxc" { p.push(("restore", "1".into())); }
                let r = Self::api(c, "POST", &format!("nodes/{}/{}", v.node, v.kind), &p).await?;
                Self::wait(c, &v.node, &r).await?;
                Self::power(c, &v, "start").await?;
                Outcome::power("running")
            }
            "backup_delete" => {
                let vol = val_str(&a["remote_id"]);
                let st = vol.split(':').next().unwrap_or("").to_string();
                let e: String = url::form_urlencoded::byte_serialize(vol.as_bytes()).collect();
                Self::api(c, "DELETE", &format!("nodes/{}/storage/{st}/content/{e}", v.node), &[]).await?;
                Outcome::ok()
            }
            "firewall_sync" => {
                let old = Self::api(c, "GET", &v.p("/firewall/rules"), &[]).await?;
                for _ in old.as_array().unwrap_or(&vec![]) { Self::api(c, "DELETE", &v.p("/firewall/rules/0"), &[]).await?; }
                for r in a["rules"].as_array().unwrap_or(&vec![]).iter().rev() {
                    let mut p = vec![("type", val_str(&r["direction"])), ("action", if r["action"] == "drop" { "DROP".into() } else { "ACCEPT".to_string() }), ("enable", "1".into()), (if r["direction"] == "in" { "source" } else { "dest" }, val_str(&r["source"]))];
                    let proto = val_str(&r["protocol"]);
                    if proto != "any" { p.push(("proto", proto.clone())); }
                    let (x, y) = (val_str(&r["port_from"]), val_str(&r["port_to"]));
                    if matches!(proto.as_str(), "tcp" | "udp") && !x.is_empty() { p.push(("dport", if y.is_empty() || x == y { x } else { format!("{x}:{y}") })); }
                    Self::api(c, "POST", &v.p("/firewall/rules"), &p).await?;
                }
                let on = !a["rules"].as_array().is_none_or(|r| r.is_empty());
                Self::api(c, "PUT", &v.p("/firewall/options"), &[("enable", (on as i32).to_string()), ("policy_in", if on { "DROP" } else { "ACCEPT" }.into())]).await?;
                Outcome::ok()
            }
            "ha_set" => {
                let sid = format!("{}:{}", if v.kind == "qemu" { "vm" } else { "ct" }, v.id);
                if a["enabled"] == json!(true) {
                    let mut p = vec![("sid", sid), ("state", "started".into())];
                    let g = c.srv("ha_group");
                    if !g.is_empty() { p.push(("group", g)); }
                    Self::api(c, "POST", "cluster/ha/resources", &p).await?;
                } else {
                    Self::api(c, "DELETE", &format!("cluster/ha/resources/{sid}"), &[]).await?;
                }
                Outcome::ok()
            }
            "migrate" => {
                let t = val_str(&a["target"]);
                let r = Self::api(c, "POST", &v.p("/migrate"), &[("target", t.clone()), ("online", "1".into())]).await?;
                Self::wait(c, &v.node, &r).await?;
                Outcome::data(json!({"node": t}))
            }
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}
fn safe(v: &Value) -> Result<String> {
    let s = val_str(v);
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) { Ok(s) } else { Err(cfg_err("mã snapshot không hợp lệ")) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parsing() {
        assert_eq!(size_gb("local-lvm:vm-1-disk-0,size=20G"), 20);
        assert_eq!(size_gb("x,size=2252M"), 3);
        assert_eq!(size_gb("x,size=1T"), 1024);
        assert_eq!(ipconfig(&[]), "ip=dhcp");
        let i = IpLease { address: "10.0.0.5".into(), prefix: 24, gateway: "10.0.0.1".into(), ..Default::default() };
        assert_eq!(ipconfig(&[i]), "ip=10.0.0.5/24,gw=10.0.0.1");
    }
}
