use super::{vm_fields, VM_OPS};
use crate::*;
/// XCP-ng và XenServer qua XAPI JSON-RPC.
pub struct Xen;
struct S { cl: reqwest::Client, url: String, s: Value }
impl S {
    async fn rpc(cl: &reqwest::Client, url: &str, m: &str, p: Value) -> Result<Value> {
        let v = http::json(cl.post(url).timeout(std::time::Duration::from_secs(900)).json(&json!({"jsonrpc": "2.0", "id": 1, "method": m, "params": p}))).await?;
        if !v["error"].is_null() {
            let e = format!("{} {}", val_str(path(&v, "error.message")), val_str(path(&v, "error.data")));
            return Err(if e.contains("HANDLE_INVALID") || e.contains("UUID_INVALID") { ModError::NotFound(e) } else { remote(http::clip(&e)) });
        }
        Ok(v["result"].clone())
    }
    async fn open(c: &Ctx) -> Result<Self> {
        let (cl, url) = (c.http()?, format!("{}/jsonrpc", c.base_url(443)));
        let s = Self::rpc(&cl, &url, "session.login_with_password", json!([c.server.username, c.server.secret, "1.0", "cmp"])).await?;
        Ok(S { cl, url, s })
    }
    async fn go(&self, m: &str, p: Value) -> Result<Value> {
        let mut a = vec![self.s.clone()];
        a.extend(p.as_array().cloned().unwrap_or_default());
        Self::rpc(&self.cl, &self.url, m, Value::Array(a)).await
    }
    async fn size(&self, c: &Ctx, vm: &Value) -> Result<()> {
        let (cpu, mem) = (c.cfg_or("cpu", "1"), (c.cfg_i64("ram_mb", 1024) << 20).to_string());
        self.go("VM.set_VCPUs_at_startup", json!([vm, "1"])).await.ok();
        self.go("VM.set_VCPUs_max", json!([vm, cpu])).await?;
        self.go("VM.set_VCPUs_at_startup", json!([vm, cpu])).await?;
        self.go("VM.set_memory_limits", json!([vm, mem, mem, mem, mem])).await?;
        for b in self.go("VM.get_VBDs", json!([vm])).await?.as_array().unwrap_or(&vec![]) {
            if self.go("VBD.get_type", json!([b])).await? == "Disk" && val_str(&self.go("VBD.get_userdevice", json!([b])).await?) == "0" {
                let d = self.go("VBD.get_VDI", json!([b])).await?;
                let cur: i64 = val_str(&self.go("VDI.get_virtual_size", json!([d])).await?).parse().unwrap_or(0);
                let want = c.cfg_i64("disk_gb", 0) << 30;
                if want > cur { self.go("VDI.resize", json!([d, want.to_string()])).await?; }
            }
        }
        Ok(())
    }
}
#[async_trait]
impl Module for Xen {
    fn meta(&self) -> Meta {
        Meta::new("xen", "XCP-ng / XenServer", "vm").desc("Nhân bản từ template trên pool XCP-ng/XenServer; nối tới pool master.").product(vm_fields(vec![f("ip_count", "Số IPv4").kind("number").def(1)]))
            .ops(&[VM_OPS, &["inventory", "templates", "migrate"]].concat(), &["start", "stop", "shutdown", "reboot", "snapshot_create", "snapshot_restore", "snapshot_delete"])
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        let s = S::open(c).await?;
        let r = self.run(&s, c, op, a).await;
        s.go("session.logout", json!([])).await.ok();
        r
    }
}
impl Xen {
    async fn run(&self, s: &S, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        match op {
            "test" => return Ok(Outcome::view(json!({"hosts": s.go("host.get_all", json!([])).await?.as_array().map(|h| h.len())}))),
            "inventory" | "templates" => {
                let all = s.go("VM.get_all_records", json!([])).await?;
                let t = op == "templates";
                return Ok(Outcome::view(json!(all.as_object().map(|o| o.values().filter(|v| v["is_a_template"] == json!(t) && v["is_control_domain"] != json!(true) && v["is_a_snapshot"] != json!(true)).map(|v| json!({"remote_id": v["uuid"], "name": v["name_label"], "status": v["power_state"], "cpu": v["VCPUs_max"], "ram_mb": val_str(&v["memory_static_max"]).parse::<i64>().unwrap_or(0) >> 20})).collect::<Vec<_>>()).unwrap_or_default())));
            }
            "create" => {
                let name = format!("htc-{}", c.service.id);
                let have = s.go("VM.get_by_name_label", json!([name])).await?;
                let vm = match have.get(0) {
                    Some(v) => v.clone(),
                    None => {
                        let t = c.cfg("template");
                        let tpl = match s.go("VM.get_by_uuid", json!([t])).await { Ok(v) => v, Err(_) => s.go("VM.get_by_name_label", json!([t])).await?.get(0).cloned().ok_or_else(|| ModError::NotFound(format!("template {t}")))? };
                        s.go("VM.clone", json!([tpl, name])).await?
                    }
                };
                let uuid = s.go("VM.get_uuid", json!([vm])).await?;
                let data = json!({"remote_id": uuid});
                let go = async {
                    if s.go("VM.get_is_a_template", json!([vm])).await? == json!(true) { s.go("VM.provision", json!([vm])).await?; s.go("VM.set_is_a_template", json!([vm, false])).await.ok(); }
                    if val_str(&s.go("VM.get_power_state", json!([vm])).await?) == "Running" { return Ok(()); }
                    s.go("VM.set_name_description", json!([vm, c.hostname()])).await?;
                    // Khoá vm-data để cloud-init/xe-guest đọc IP và mật khẩu.
                    let mut x = json!({"vm-data/hostname": c.hostname(), "vm-data/password": c.service.password, "vm-data/ssh_keys": c.service.ssh_keys.join("\n")});
                    if let Some(i) = c.service.ips.first() { merge(&mut x, &json!({"vm-data/ip": format!("{}/{}", i.address, i.prefix), "vm-data/gateway": i.gateway})); }
                    s.go("VM.set_xenstore_data", json!([vm, x])).await?;
                    s.size(c, &vm).await?;
                    s.go("VM.start", json!([vm, false, false])).await.map(|_| ())
                };
                go.await.map_err(|e| ModError::Partial { data: data.clone(), message: e.to_string() })?;
                return Ok(Outcome { data, username: Some("root".into()), power: Some("running".into()), ips: c.service.ips.iter().map(|i| i.address.clone()).collect(), ..Default::default() });
            }
            _ => {}
        }
        let vm = match s.go("VM.get_by_uuid", json!([c.remote_id()?])).await { Err(ModError::NotFound(_)) if op == "terminate" => return Ok(Outcome::ok()), r => r? };
        let state = val_str(&s.go("VM.get_power_state", json!([vm])).await?);
        let stop = || async { if state != "Halted" { s.go("VM.hard_shutdown", json!([vm])).await?; } Ok::<_, ModError>(()) };
        Ok(match op {
            "start" | "unsuspend" => { if state != "Running" { s.go("VM.start", json!([vm, false, false])).await?; } Outcome::power("running") }
            "stop" | "suspend" => { stop().await?; Outcome::power("stopped") }
            "shutdown" => { s.go("VM.clean_shutdown", json!([vm])).await?; Outcome::power("stopped") }
            "reboot" => { if s.go("VM.clean_reboot", json!([vm])).await.is_err() { s.go("VM.hard_reboot", json!([vm])).await?; } Outcome::power("running") }
            "terminate" => {
                stop().await?;
                for b in s.go("VM.get_VBDs", json!([vm])).await?.as_array().unwrap_or(&vec![]) {
                    if s.go("VBD.get_type", json!([b])).await? == "Disk" { let d = s.go("VBD.get_VDI", json!([b])).await?; s.go("VDI.destroy", json!([d])).await.ok(); }
                }
                s.go("VM.destroy", json!([vm])).await?;
                Outcome::ok()
            }
            "change_package" => { stop().await?; let r = s.size(c, &vm).await; s.go("VM.start", json!([vm, false, false])).await?; r?; Outcome::power("running") }
            "status" => {
                let g = s.go("VM.get_guest_metrics", json!([vm])).await?;
                let nets = s.go("VM_guest_metrics.get_networks", json!([g])).await.unwrap_or_default();
                Outcome { power: Some(if state == "Running" { "running" } else { "stopped" }.into()), ips: nets.as_object().map(|o| o.iter().filter(|(k, _)| k.ends_with("/ip")).map(|(_, v)| val_str(v)).collect()).unwrap_or_default(), ..Default::default() }
            }
            "usage" => Outcome::ok(),
            "snapshot_create" => { let r = s.go("VM.snapshot", json!([vm, format!("cmp-{}", chrono::Utc::now().timestamp())])).await?; Outcome::view(json!({"remote_id": s.go("VM.get_uuid", json!([r])).await?})) }
            "snapshot_restore" => { let r = s.go("VM.get_by_uuid", json!([a["remote_id"]])).await?; s.go("VM.revert", json!([r])).await?; s.go("VM.start", json!([vm, false, false])).await.ok(); Outcome::power("running") }
            "snapshot_delete" => { let r = s.go("VM.get_by_uuid", json!([a["remote_id"]])).await?; if s.go("VM.get_snapshot_of", json!([r])).await? != vm { return Err(cfg_err("snapshot không thuộc máy này")); } s.go("VM.destroy", json!([r])).await?; Outcome::ok() }
            "migrate" => { let h = s.go("host.get_by_name_label", json!([a["target"]])).await?; s.go("VM.pool_migrate", json!([vm, h[0], {"live": "true"}])).await?; Outcome::ok() }
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}
