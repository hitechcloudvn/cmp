use super::{vm_fields, VM_OPS};
use crate::*;
/// VMware vCenter và ESXi độc lập qua vSphere Web Services (SOAP vim25).
/// vCenter: nhân bản từ template. ESXi: chép ổ mẫu bằng VirtualDiskManager rồi tạo máy mới.
pub struct Vmware;
struct V { cl: reqwest::Client, url: String, about: Value, sc: Value }
fn mo(t: &str, id: &str) -> String { format!(r#"type="{t}">{}"#, xml::esc(id)) }
impl V {
    async fn call(&self, m: &str, body: &str) -> Result<Value> {
        let env = format!(r#"<soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/" xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><soapenv:Body><{m} xmlns="urn:vim25">{body}</{m}></soapenv:Body></soapenv:Envelope>"#);
        let (_, t) = http::text_any(self.cl.post(&self.url).header("content-type", "text/xml; charset=utf-8").header("SOAPAction", "urn:vim25/7.0").body(env)).await?;
        let v = xml::parse(&t).map_err(remote)?;
        let b = path(&v, "Envelope.Body");
        if !b["Fault"].is_null() {
            let s = val_str(path(b, "Fault.faultstring"));
            return Err(if b.to_string().contains("ManagedObjectNotFound") { ModError::NotFound(s) } else { remote(s) });
        }
        Ok(b[format!("{m}Response")]["returnval"].clone())
    }
    async fn open(c: &Ctx) -> Result<Self> {
        let mut b = reqwest::Client::builder().cookie_store(true).timeout(std::time::Duration::from_secs(120)).connect_timeout(std::time::Duration::from_secs(10));
        if let Some(p) = c.server.ca_pem.as_deref().filter(|p| !p.trim().is_empty()) { b = b.add_root_certificate(reqwest::Certificate::from_pem(p.as_bytes()).map_err(|e| cfg_err(e.to_string()))?); } else if !c.server.verify_tls { b = b.danger_accept_invalid_certs(true); }
        let mut s = V { cl: b.build().map_err(|e| cfg_err(e.to_string()))?, url: format!("{}/sdk", c.base_url(443)), about: Value::Null, sc: Value::Null };
        s.sc = s.call("RetrieveServiceContent", &format!("<_this {}</_this>", mo("ServiceInstance", "ServiceInstance"))).await?;
        s.about = s.sc["about"].clone();
        s.call("Login", &format!("<_this {}</_this><userName>{}</userName><password>{}</password>", mo("SessionManager", &s.r("sessionManager")), xml::esc(&c.server.username), xml::esc(&c.server.secret))).await?;
        Ok(s)
    }
    fn r(&self, k: &str) -> String { let v = &self.sc[k]; if v.is_object() { val_str(&v["#text"]) } else { val_str(v) } }
    fn vcenter(&self) -> bool { val_str(&self.about["apiType"]) == "VirtualCenter" }
    async fn props(&self, t: &str, id: &str, p: &[&str]) -> Result<Value> {
        let ps: String = p.iter().map(|x| format!("<pathSet>{x}</pathSet>")).collect();
        let v = self.call("RetrievePropertiesEx", &format!("<_this {}</_this><specSet><propSet><type>{t}</type>{ps}</propSet><objectSet><obj {}</obj></objectSet></specSet><options/>", mo("PropertyCollector", &self.r("propertyCollector")), mo(t, id))).await?;
        let mut o = json!({});
        for x in xml::list(path(&v, "objects.propSet")) { o[val_str(&x["name"])] = x["val"].clone(); }
        Ok(o)
    }
    async fn list(&self, t: &str, p: &[&str]) -> Result<Vec<(String, Value)>> {
        let view = self.call("CreateContainerView", &format!("<_this {}</_this><container {}</container><type>{t}</type><recursive>true</recursive>", mo("ViewManager", &self.r("viewManager")), mo("Folder", &self.r("rootFolder")))).await?;
        let ps: String = p.iter().map(|x| format!("<pathSet>{x}</pathSet>")).collect();
        let vid = val_str(&view["#text"]);
        let mut v = self.call("RetrievePropertiesEx", &format!(r#"<_this {}</_this><specSet><propSet><type>{t}</type>{ps}</propSet><objectSet><obj {}</obj><skip>true</skip><selectSet xsi:type="TraversalSpec"><type>ContainerView</type><path>view</path><skip>false</skip></selectSet></objectSet></specSet><options/>"#, mo("PropertyCollector", &self.r("propertyCollector")), mo("ContainerView", &vid))).await?;
        let mut out = vec![];
        loop {
            for x in xml::list(&v["objects"]) {
                let mut o = json!({});
                for p in xml::list(&x["propSet"]) { o[val_str(&p["name"])] = p["val"].clone(); }
                out.push((val_str(path(&x, "obj.#text")), o));
            }
            let tok = val_str(&v["token"]);
            if tok.is_empty() { break; }
            v = self.call("ContinueRetrievePropertiesEx", &format!("<_this {}</_this><token>{tok}</token>", mo("PropertyCollector", &self.r("propertyCollector")))).await?;
        }
        Ok(out)
    }
    async fn find(&self, t: &str, name: &str) -> Result<String> {
        self.list(t, &["name"]).await?.into_iter().find(|(_, o)| txt(&o["name"]) == name).map(|x| x.0).ok_or_else(|| ModError::NotFound(format!("{t} `{name}`")))
    }
    async fn task(&self, m: &str, body: &str) -> Result<Value> {
        let t = val_str(&self.call(m, body).await?["#text"]);
        http::poll(1800, 2000, || async {
            let i = self.props("Task", &t, &["info"]).await?["info"].clone();
            match val_str(&i["state"]).as_str() { "success" => Ok(Some(i["result"].clone())), "error" => Err(remote(val_str(path(&i, "error.localizedMessage")))), _ => Ok(None) }
        }).await
    }
}
fn txt(v: &Value) -> String { if v.is_object() { val_str(&v["#text"]) } else { val_str(v) } }
fn xsi(v: &Value) -> String { val_str(&v["@type"]) }
#[async_trait]
impl Module for Vmware {
    fn meta(&self) -> Meta {
        Meta::new("vmware", "VMware vCenter / ESXi", "vm").desc("vSphere 7/8. ESXi miễn phí chỉ cho đọc API; cần giấy phép có quyền ghi.").server(vec![f("datastore", "Datastore").req(), f("resource_pool", "Resource pool (vCenter)"), f("folder", "Thư mục máy ảo (vCenter)")])
            .product(vm_fields(vec![f("network", "Port group").def("VM Network"), f("guest_id", "Guest ID (ESXi)").def("ubuntu64Guest"), f("ip_count", "Số IPv4").kind("number").def(1)]))
            .ops(&[VM_OPS, &["inventory", "templates", "migrate"]].concat(), &["start", "stop", "shutdown", "reboot", "console", "snapshot_create", "snapshot_restore", "snapshot_delete"])
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        let s = V::open(c).await?;
        let r = self.run(&s, c, op, a).await;
        s.call("Logout", &format!("<_this {}</_this>", mo("SessionManager", &s.r("sessionManager")))).await.ok();
        r
    }
}
impl Vmware {
    /// guestinfo cho cloud-init DataSourceVMware.
    fn guestinfo(c: &Ctx) -> String {
        use base64::Engine;
        let b = |s: String| base64::engine::general_purpose::STANDARD.encode(s);
        let s = &c.service;
        let mut meta = json!({"instance-id": format!("cmp-{}", s.id), "local-hostname": c.hostname()});
        if let Some(i) = s.ips.first() { meta["network"] = json!({"version": 2, "ethernets": {"id0": {"match": {"name": "e*"}, "addresses": [format!("{}/{}", i.address, i.prefix)], "gateway4": i.gateway, "nameservers": {"addresses": i.dns}}}}); }
        let user = format!("#cloud-config\n{}", json!({"ssh_pwauth": true, "disable_root": false, "chpasswd": {"expire": false, "list": format!("root:{}", s.password)}, "users": [{"name": "root", "ssh_authorized_keys": s.ssh_keys}]}));
        [("guestinfo.metadata", b(meta.to_string())), ("guestinfo.metadata.encoding", "base64".into()), ("guestinfo.userdata", b(user)), ("guestinfo.userdata.encoding", "base64".into())].iter().map(|(k, v)| format!(r#"<extraConfig><key>{k}</key><value xsi:type="xsd:string">{v}</value></extraConfig>"#)).collect()
    }
    async fn grow(s: &V, c: &Ctx, vm: &str) -> Result<()> {
        let want = c.cfg_i64("disk_gb", 0) * 1024 * 1024;
        let p = s.props("VirtualMachine", vm, &["config.hardware.device"]).await?;
        let dev = p["config.hardware.device"]["VirtualDevice"].clone();
        let d = xml::list(&dev).into_iter().find(|d| xsi(d) == "VirtualDisk").ok_or_else(|| remote("không thấy ổ đĩa"))?;
        if want > val_str(&d["capacityInKB"]).parse::<i64>().unwrap_or(0) {
            s.task("ReconfigVM_Task", &format!(r#"<_this {}</_this><spec><deviceChange><operation>edit</operation><device xsi:type="VirtualDisk"><key>{}</key><backing xsi:type="{}"><fileName>{}</fileName><diskMode>{}</diskMode></backing><controllerKey>{}</controllerKey><unitNumber>{}</unitNumber><capacityInKB>{want}</capacityInKB></device></deviceChange></spec>"#, mo("VirtualMachine", vm), val_str(&d["key"]), xsi(&d["backing"]), xml::esc(&val_str(path(&d, "backing.fileName"))), val_str(path(&d, "backing.diskMode")), val_str(&d["controllerKey"]), val_str(&d["unitNumber"]))).await?;
        }
        Ok(())
    }
    async fn create(s: &V, c: &Ctx) -> Result<String> {
        let name = format!("htc-{}", c.service.id);
        if let Some((id, _)) = s.list("VirtualMachine", &["name"]).await?.into_iter().find(|(_, o)| txt(&o["name"]) == name) { return Ok(id); }
        let (cpu, ram) = (c.cfg_or("cpu", "1"), c.cfg_or("ram_mb", "1024"));
        let ds = c.srv("datastore");
        let r = if s.vcenter() {
            let tpl = s.find("VirtualMachine", &c.cfg("template")).await?;
            let folder = match c.srv("folder") { x if x.is_empty() => txt(&s.props("VirtualMachine", &tpl, &["parent"]).await?["parent"]), x => s.find("Folder", &x).await? };
            let pool = match c.srv("resource_pool") { x if x.is_empty() => s.list("ResourcePool", &["name"]).await?.first().map(|p| p.0.clone()).ok_or_else(|| ModError::NotFound("resource pool".into()))?, x => s.find("ResourcePool", &x).await? };
            s.task("CloneVM_Task", &format!("<_this {}</_this><folder {}</folder><name>{name}</name><spec><location><datastore {}</datastore><pool {}</pool></location><template>false</template><config><annotation>{}</annotation><numCPUs>{cpu}</numCPUs><memoryMB>{ram}</memoryMB>{}</config><powerOn>false</powerOn></spec>", mo("VirtualMachine", &tpl), mo("Folder", &folder), mo("Datastore", &s.find("Datastore", &ds).await?), mo("ResourcePool", &pool), xml::esc(&c.hostname()), Self::guestinfo(c))).await?
        } else {
            let dc = s.list("Datacenter", &["vmFolder"]).await?.into_iter().next().ok_or_else(|| remote("không có datacenter"))?;
            let pool = s.list("ResourcePool", &["name"]).await?.into_iter().next().ok_or_else(|| remote("không có resource pool"))?.0;
            let dir = format!("[{ds}] {name}");
            let dst = format!("{dir}/{name}.vmdk");
            s.call("MakeDirectory", &format!("<_this {}</_this><name>{}</name><createParentDirectories>true</createParentDirectories>", mo("FileManager", &s.r("fileManager")), xml::esc(&dir))).await.ok();
            s.task("CopyVirtualDisk_Task", &format!(r#"<_this {}</_this><sourceName>{}</sourceName><destName>{}</destName><destSpec xsi:type="VirtualDiskSpec"><diskType>thin</diskType><adapterType>lsiLogic</adapterType></destSpec><force>true</force>"#, mo("VirtualDiskManager", &s.r("virtualDiskManager")), xml::esc(&c.cfg("template")), xml::esc(&dst))).await?;
            s.task("CreateVM_Task", &format!(r#"<_this {}</_this><config><name>{name}</name><annotation>{}</annotation><guestId>{}</guestId><files><vmPathName>[{ds}]</vmPathName></files><numCPUs>{cpu}</numCPUs><memoryMB>{ram}</memoryMB><deviceChange><operation>add</operation><device xsi:type="ParaVirtualSCSIController"><key>1000</key><busNumber>0</busNumber><sharedBus>noSharing</sharedBus></device></deviceChange><deviceChange><operation>add</operation><device xsi:type="VirtualDisk"><key>2000</key><backing xsi:type="VirtualDiskFlatVer2BackingInfo"><fileName>{}</fileName><diskMode>persistent</diskMode></backing><controllerKey>1000</controllerKey><unitNumber>0</unitNumber></device></deviceChange><deviceChange><operation>add</operation><device xsi:type="VirtualVmxnet3"><key>4000</key><backing xsi:type="VirtualEthernetCardNetworkBackingInfo"><deviceName>{}</deviceName></backing><connectable><startConnected>true</startConnected><allowGuestControl>true</allowGuestControl><connected>true</connected></connectable><addressType>generated</addressType></device></deviceChange>{}</config><pool {}</pool>"#, mo("Folder", &txt(&dc.1["vmFolder"])), xml::esc(&c.hostname()), xml::esc(&c.cfg_or("guest_id", "ubuntu64Guest")), xml::esc(&dst), xml::esc(&c.cfg_or("network", "VM Network")), Self::guestinfo(c), mo("ResourcePool", &pool))).await?
        };
        Ok(txt(&r))
    }
    async fn run(&self, s: &V, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        match op {
            "test" => return Ok(Outcome::view(json!({"name": s.about["fullName"], "api": s.about["apiType"]}))),
            "inventory" | "templates" => {
                let t = op == "templates";
                let l = s.list("VirtualMachine", &["name", "summary"]).await?;
                return Ok(Outcome::view(json!(l.iter().filter(|(_, o)| (val_str(path(&o["summary"], "config.template")) == "true") == t).map(|(i, o)| json!({"remote_id": i, "name": txt(&o["name"]), "status": path(&o["summary"], "runtime.powerState"), "cpu": path(&o["summary"], "config.numCpu"), "ram_mb": path(&o["summary"], "config.memorySizeMB"), "ip": path(&o["summary"], "guest.ipAddress")})).collect::<Vec<_>>())));
            }
            "create" => {
                let id = Self::create(s, c).await?;
                let data = json!({"remote_id": id});
                let go = async {
                    if val_str(&s.props("VirtualMachine", &id, &["runtime.powerState"]).await?["runtime.powerState"]["#text"]) == "poweredOn" { return Ok(()); }
                    Self::grow(s, c, &id).await?;
                    s.task("PowerOnVM_Task", &format!("<_this {}</_this>", mo("VirtualMachine", &id))).await.map(|_| ())
                };
                go.await.map_err(|e| ModError::Partial { data: data.clone(), message: e.to_string() })?;
                return Ok(Outcome { data, username: Some("root".into()), power: Some("running".into()), ips: c.service.ips.iter().map(|i| i.address.clone()).collect(), ..Default::default() });
            }
            _ => {}
        }
        let id = c.remote_id()?;
        let this = format!("<_this {}</_this>", mo("VirtualMachine", &id));
        let sum = match s.props("VirtualMachine", &id, &["summary"]).await { Err(ModError::NotFound(_)) if op == "terminate" => return Ok(Outcome::ok()), r => r?["summary"].clone() };
        let on = val_str(path(&sum, "runtime.powerState")) == "poweredOn";
        Ok(match op {
            "start" | "unsuspend" => { if !on { s.task("PowerOnVM_Task", &this).await?; } Outcome::power("running") }
            "stop" | "suspend" => { if on { s.task("PowerOffVM_Task", &this).await?; } Outcome::power("stopped") }
            "shutdown" => { s.call("ShutdownGuest", &this).await?; Outcome::power("stopped") }
            "reboot" => { if s.call("RebootGuest", &this).await.is_err() { s.task("ResetVM_Task", &this).await?; } Outcome::power("running") }
            "terminate" => { if on { s.task("PowerOffVM_Task", &this).await?; } s.task("Destroy_Task", &this).await?; Outcome::ok() }
            "change_package" => {
                if on { s.task("PowerOffVM_Task", &this).await?; }
                let go = async { s.task("ReconfigVM_Task", &format!("{this}<spec><numCPUs>{}</numCPUs><memoryMB>{}</memoryMB></spec>", c.cfg_or("cpu", "1"), c.cfg_or("ram_mb", "1024"))).await?; Self::grow(s, c, &id).await };
                let r = go.await;
                s.task("PowerOnVM_Task", &this).await?;
                r?;
                Outcome::power("running")
            }
            "status" | "usage" => {
                let n = |p: &str| val_str(path(&sum, p)).parse::<f64>().unwrap_or(0.0);
                Outcome { power: Some(if on { "running" } else { "stopped" }.into()), ips: vec![val_str(path(&sum, "guest.ipAddress"))].into_iter().filter(|s| !s.is_empty()).collect(), view: json!({"cpu": 100.0 * n("quickStats.overallCpuUsage") / n("runtime.maxCpuUsage").max(1.0), "ram": 100.0 * n("quickStats.guestMemoryUsage") / n("config.memorySizeMB").max(1.0), "uptime": n("quickStats.uptimeSeconds")}), ..Default::default() }
            }
            "console" => { let t = s.call("AcquireTicket", &format!("{this}<ticketType>webmks</ticketType>")).await?; Outcome::view(json!({"type": "webmks", "url": format!("wss://{}:{}/ticket/{}", Some(val_str(&t["host"])).filter(|h| !h.is_empty()).unwrap_or(c.server.hostname.clone()), val_str(&t["port"]), val_str(&t["ticket"]))})) }
            "snapshot_create" => { let r = s.task("CreateSnapshot_Task", &format!("{this}<name>cmp-{}</name><description>{}</description><memory>false</memory><quiesce>false</quiesce>", chrono::Utc::now().timestamp(), xml::esc(&val_str(&a["name"])))).await?; Outcome::view(json!({"remote_id": txt(&r)})) }
            "snapshot_restore" => { s.task("RevertToSnapshot_Task", &format!("<_this {}</_this>", mo("VirtualMachineSnapshot", &val_str(&a["remote_id"])))).await?; s.task("PowerOnVM_Task", &this).await.ok(); Outcome::power("running") }
            "snapshot_delete" => { s.task("RemoveSnapshot_Task", &format!("<_this {}</_this><removeChildren>false</removeChildren>", mo("VirtualMachineSnapshot", &val_str(&a["remote_id"])))).await?; Outcome::ok() }
            "migrate" => { let h = s.find("HostSystem", &val_str(&a["target"])).await?; s.task("MigrateVM_Task", &format!("{this}<host {}</host><priority>defaultPriority</priority>", mo("HostSystem", &h))).await?; Outcome::ok() }
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}
