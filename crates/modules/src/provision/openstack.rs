use super::{vm_fields, VM_OPS};
use crate::*;

/// OpenStack và Virtuozzo Hybrid Infrastructure (VHI dùng cùng API Keystone/Nova/Neutron/Cinder).
pub struct OpenStack { pub virtuozzo: bool }
struct Sess { cl: reqwest::Client, token: String, nova: String, neutron: String, glance: String }
impl Sess {
    async fn open(c: &Ctx) -> Result<Self> {
        let cl = c.http()?;
        let d = |k: &str, x: &str| Some(c.srv(k)).filter(|s| !s.is_empty()).unwrap_or(x.into());
        let base = c.base_url(5000);
        let base = if base.ends_with("/v3") { base } else { format!("{base}/v3") };
        let dom = d("domain", "Default");
        let r = http::send(cl.post(format!("{base}/auth/tokens")).json(&json!({"auth": {"identity": {"methods": ["password"], "password": {"user": {"name": c.server.username, "domain": {"name": dom}, "password": c.server.secret}}}, "scope": {"project": {"name": d("project", "admin"), "domain": {"name": dom}}}}}))).await?;
        let st = r.status();
        let token = r.headers().get("x-subject-token").and_then(|h| h.to_str().ok()).unwrap_or("").to_string();
        let v: Value = r.json().await.map_err(http::net)?;
        if !st.is_success() { return Err(remote(val_str(path(&v, "error.message")))); }
        let region = c.srv("region");
        let ep = |t: &str| path(&v, "token.catalog").as_array().and_then(|a| a.iter().find(|s| s["type"] == t)).and_then(|s| s["endpoints"].as_array()).and_then(|e| e.iter().find(|e| e["interface"] == "public" && (region.is_empty() || e["region"] == json!(region)))).map(|e| val_str(&e["url"]).trim_end_matches('/').to_string()).unwrap_or_default();
        let s = Sess { cl, token, nova: ep("compute"), neutron: ep("network"), glance: ep("image") };
        if s.nova.is_empty() { return Err(cfg_err("catalog không có dịch vụ compute")); }
        Ok(s)
    }
    async fn go(&self, m: &str, url: String, body: Value) -> Result<Value> {
        let mut rb = self.cl.request(reqwest::Method::from_bytes(m.as_bytes()).unwrap(), url).header("X-Auth-Token", &self.token).header("OpenStack-API-Version", "compute 2.67");
        if !body.is_null() { rb = rb.json(&body); }
        http::json(rb).await
    }
    fn net(&self, p: &str) -> String { let b = self.neutron.trim_end_matches("/v2.0"); format!("{b}/v2.0/{p}") }
    async fn server(&self, id: &str) -> Result<Value> { Ok(self.go("GET", format!("{}/servers/{id}", self.nova), Value::Null).await?["server"].take()) }
    async fn action(&self, id: &str, b: Value) -> Result<Value> { self.go("POST", format!("{}/servers/{id}/action", self.nova), b).await }
    async fn wait(&self, id: &str, want: &[&str]) -> Result<Value> {
        http::poll(900, 3000, || async {
            let s = self.server(id).await?;
            let st = val_str(&s["status"]);
            if st == "ERROR" { return Err(remote(format!("máy ảo lỗi: {}", val_str(path(&s, "fault.message"))))); }
            Ok(want.contains(&st.as_str()).then_some(s))
        }).await
    }
}
fn ips(s: &Value) -> Vec<String> {
    let mut v: Vec<(bool, String)> = s["addresses"].as_object().map(|o| o.values().flat_map(|a| a.as_array().cloned().unwrap_or_default()).map(|a| (a["OS-EXT-IPS:type"] != "floating", val_str(&a["addr"]))).collect()).unwrap_or_default();
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}
#[async_trait]
impl Module for OpenStack {
    fn meta(&self) -> Meta {
        let (id, n, d) = if self.virtuozzo { ("virtuozzo", "Virtuozzo Hybrid Infrastructure", "Máy ảo trên Virtuozzo Hybrid Infrastructure qua API tương thích OpenStack.") } else { ("openstack", "OpenStack", "Máy ảo Nova với mạng Neutron, ổ gốc Cinder.") };
        Meta::new(id, n, "vm").desc(d).server(vec![f("project", "Project").req().def("admin"), f("domain", "Domain").def("Default"), f("region", "Region"), f("external_network", "Mạng ngoài (floating IP)")])
            .product(vm_fields(vec![f("flavor_id", "Flavor ID").req(), f("network_id", "Network ID").req(), f("security_group", "Security group").def("default"), f("volume_type", "Loại ổ (volume type)"), f("floating_ip", "Gán floating IP").kind("bool")]))
            .ops(&[VM_OPS, &["inventory", "templates", "plans"]].concat(), &["start", "stop", "reboot", "rescue", "unrescue", "console", "reinstall", "snapshot_create", "snapshot_restore", "snapshot_delete"])
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        let s = Sess::open(c).await?;
        let id = c.data("remote_id");
        if !matches!(op, "test" | "create" | "inventory" | "templates" | "plans") { c.remote_id()?; }
        Ok(match op {
            "test" => Outcome::view(s.go("GET", format!("{}/limits", s.nova), Value::Null).await?),
            "plans" => Outcome::view(s.go("GET", format!("{}/flavors/detail", s.nova), Value::Null).await?["flavors"].take()),
            "templates" => { let g = s.glance.trim_end_matches("/v2"); Outcome::view(s.go("GET", format!("{g}/v2/images?status=active&limit=200"), Value::Null).await?["images"].take()) }
            "inventory" => { let v = s.go("GET", format!("{}/servers/detail?all_tenants=1", s.nova), Value::Null).await?; Outcome::view(json!(v["servers"].as_array().unwrap_or(&vec![]).iter().map(|x| json!({"remote_id": x["id"], "name": x["name"], "status": x["status"], "ip": ips(x).first()})).collect::<Vec<_>>())) }
            "create" => {
                let mut data = c.service.data.clone();
                let sid = if id.is_empty() {
                    let mut ud = format!("#cloud-config\nssh_pwauth: true\nchpasswd:\n  expire: false\n  list: |\n    root:{}\ndisable_root: false\n", c.service.password);
                    if !c.service.ssh_keys.is_empty() { ud += "users:\n  - name: root\n    ssh_authorized_keys:\n"; for k in &c.service.ssh_keys { ud += &format!("      - {}\n", json!(k)); } }
                    use base64::Engine;
                    let mut bdm = json!({"boot_index": 0, "uuid": c.cfg("template"), "source_type": "image", "destination_type": "volume", "volume_size": c.cfg_i64("disk_gb", 20), "delete_on_termination": true});
                    if !c.cfg("volume_type").is_empty() { bdm["volume_type"] = json!(c.cfg("volume_type")); }
                    let v = s.go("POST", format!("{}/servers", s.nova), json!({"server": {"name": c.hostname(), "flavorRef": c.cfg("flavor_id"), "networks": [{"uuid": c.cfg("network_id")}], "security_groups": [{"name": c.cfg_or("security_group", "default")}], "block_device_mapping_v2": [bdm], "user_data": base64::engine::general_purpose::STANDARD.encode(ud), "config_drive": true, "metadata": {"cmp_service": c.service.id.to_string()}}})).await?;
                    merge(&mut data, &json!({"remote_id": path(&v, "server.id")}));
                    val_str(path(&v, "server.id"))
                } else { id };
                let part = |e: ModError, d: &Value| ModError::Partial { data: d.clone(), message: e.to_string() };
                let srv = s.wait(&sid, &["ACTIVE"]).await.map_err(|e| part(e, &data))?;
                let mut list = ips(&srv);
                if c.cfg("floating_ip") == "true" && val_str(&data["floating_id"]).is_empty() {
                    let go = async {
                        let ports = s.go("GET", s.net(&format!("ports?device_id={sid}")), Value::Null).await?;
                        s.go("POST", s.net("floatingips"), json!({"floatingip": {"floating_network_id": c.srv("external_network"), "port_id": path(&ports, "ports.0.id")}})).await
                    };
                    let v = go.await.map_err(|e| part(e, &data))?;
                    merge(&mut data, &json!({"floating_id": path(&v, "floatingip.id")}));
                    list.insert(0, val_str(path(&v, "floatingip.floating_ip_address")));
                }
                Outcome { data, username: Some("root".into()), ips: list, power: Some("running".into()), ..Default::default() }
            }
            "start" | "unsuspend" => { s.action(&id, json!({"os-start": null})).await?; s.wait(&id, &["ACTIVE"]).await?; Outcome::power("running") }
            "stop" | "suspend" => { if s.server(&id).await?["status"] != "SHUTOFF" { s.action(&id, json!({"os-stop": null})).await?; s.wait(&id, &["SHUTOFF"]).await?; } Outcome::power("stopped") }
            "reboot" => { s.action(&id, json!({"reboot": {"type": if a["hard"] == json!(true) { "HARD" } else { "SOFT" }}})).await?; s.wait(&id, &["ACTIVE"]).await?; Outcome::power("running") }
            "rescue" => { let v = s.action(&id, json!({"rescue": {}})).await?; Outcome { view: json!({"password": v["adminPass"]}), power: Some("rescue".into()), ..Default::default() } }
            "unrescue" => { s.action(&id, json!({"unrescue": null})).await?; Outcome::power("running") }
            "terminate" => {
                let fl = c.data("floating_id");
                if !fl.is_empty() { match s.go("DELETE", s.net(&format!("floatingips/{fl}")), Value::Null).await { Err(ModError::NotFound(_)) | Ok(_) => {} Err(e) => return Err(e) } }
                match s.go("DELETE", format!("{}/servers/{id}", s.nova), Value::Null).await { Ok(_) | Err(ModError::NotFound(_)) => Outcome::ok(), Err(e) => return Err(e) }
            }
            "change_package" => { s.action(&id, json!({"resize": {"flavorRef": c.cfg("flavor_id")}})).await?; s.wait(&id, &["VERIFY_RESIZE"]).await?; s.action(&id, json!({"confirmResize": null})).await?; Outcome::power("running") }
            "reinstall" => { s.action(&id, json!({"rebuild": {"imageRef": c.cfg("template")}})).await?; s.wait(&id, &["ACTIVE"]).await?; Outcome::power("running") }
            "console" => { let v = s.go("POST", format!("{}/servers/{id}/remote-consoles", s.nova), json!({"remote_console": {"protocol": "vnc", "type": "novnc"}})).await?; Outcome::view(json!({"type": "url", "url": path(&v, "remote_console.url")})) }
            "status" => { let v = s.server(&id).await?; let p = match val_str(&v["status"]).as_str() { "ACTIVE" => "running".into(), "SHUTOFF" => "stopped".into(), o => o.to_lowercase() }; Outcome { power: Some(p), ips: ips(&v), ..Default::default() } }
            "usage" => { let v = s.go("GET", format!("{}/servers/{id}/diagnostics", s.nova), Value::Null).await?; let t: f64 = v["nic_details"].as_array().map(|n| n.iter().map(|x| x["rx_octets"].as_f64().unwrap_or(0.0) + x["tx_octets"].as_f64().unwrap_or(0.0)).sum()).unwrap_or(0.0); Outcome { usage: vec![Usage { metric: "net_total_gb".into(), value: t / 1e9, gauge: true }], ..Default::default() } }
            "snapshot_create" => { let v = s.action(&id, json!({"createImage": {"name": format!("cmp-{}-{}", c.service.id, chrono::Utc::now().timestamp())}})).await?; Outcome::view(json!({"remote_id": v["image_id"]})) }
            "snapshot_restore" => { s.action(&id, json!({"rebuild": {"imageRef": a["remote_id"]}})).await?; s.wait(&id, &["ACTIVE"]).await?; Outcome::power("running") }
            "snapshot_delete" => { let g = s.glance.trim_end_matches("/v2"); s.go("DELETE", format!("{g}/v2/images/{}", val_str(&a["remote_id"])), Value::Null).await?; Outcome::ok() }
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}
