use crate::*;
/// Máy chủ vật lý qua Redfish: Dell iDRAC 9+, HPE iLO 5+, Supermicro, Lenovo XCC.
pub struct Redfish;
impl Redfish {
    async fn api(c: &Ctx, m: &str, p: &str, b: Value) -> Result<Value> {
        let mut rb = c.http()?.request(reqwest::Method::from_bytes(m.as_bytes()).unwrap(), format!("{}{p}", c.base_url(443))).basic_auth(&c.server.username, Some(&c.server.secret));
        if !b.is_null() { rb = rb.json(&b); }
        http::json(rb).await
    }
    async fn first(c: &Ctx, coll: &str) -> Result<String> {
        let v = Self::api(c, "GET", &format!("/redfish/v1/{coll}"), Value::Null).await?;
        Some(val_str(&v["Members"][0]["@odata.id"])).filter(|s| s.starts_with("/redfish/")).ok_or_else(|| ModError::NotFound(coll.into()))
    }
    async fn reset(c: &Ctx, sys: &str, want: &[&str]) -> Result<()> {
        let v = Self::api(c, "GET", sys, Value::Null).await?;
        let a = &v["Actions"]["#ComputerSystem.Reset"];
        let ok: Vec<String> = a["ResetType@Redfish.AllowableValues"].as_array().map(|x| x.iter().map(val_str).collect()).unwrap_or_default();
        let t = want.iter().find(|w| ok.is_empty() || ok.iter().any(|o| o == *w)).ok_or_else(|| ModError::Unsupported(want.join("/")))?;
        Self::api(c, "POST", &val_str(&a["target"]), json!({"ResetType": t})).await.map(|_| ())
    }
    async fn cd(c: &Ctx) -> Result<Value> {
        for root in [Self::first(c, "Managers").await?, Self::first(c, "Systems").await?] {
            let Ok(l) = Self::api(c, "GET", &format!("{root}/VirtualMedia"), Value::Null).await else { continue };
            for m in l["Members"].as_array().unwrap_or(&vec![]) {
                let v = Self::api(c, "GET", &val_str(&m["@odata.id"]), Value::Null).await?;
                if v["MediaTypes"].as_array().is_some_and(|t| t.iter().any(|x| x == "CD" || x == "DVD")) { return Ok(v); }
            }
        }
        Err(ModError::Unsupported("virtual media".into()))
    }
}
#[async_trait]
impl Module for Redfish {
    fn meta(&self) -> Meta {
        Meta::new("redfish", "Máy chủ vật lý (Redfish: iDRAC, iLO, Supermicro)", "baremetal").desc("Mỗi máy chủ vật lý là một kết nối; nhóm máy chủ là kho hàng.").product(vec![f("iso_url", "ISO cài đặt mặc định (http/https/nfs)"), f("install_on_create", "Khởi động vào ISO khi bàn giao").kind("bool")])
            .ops(&["test", "create", "suspend", "unsuspend", "terminate", "change_package", "status", "usage", "inventory", "eject"], &["start", "stop", "shutdown", "reboot", "reinstall", "console"])
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        if op == "test" { return Ok(Outcome::view(Self::api(c, "GET", "/redfish/v1/", Value::Null).await?)); }
        let sys = Self::first(c, "Systems").await?;
        Ok(match op {
            "create" => {
                if c.cfg("install_on_create") == "true" { self.call(c, "reinstall", a).await?; } else { Self::reset(c, &sys, &["On"]).await.ok(); }
                Outcome { data: json!({"remote_id": sys}), power: Some("running".into()), ips: c.service.ips.iter().map(|i| i.address.clone()).collect(), ..Default::default() }
            }
            "start" | "unsuspend" => { Self::reset(c, &sys, &["On", "ForceOn"]).await?; Outcome::power("running") }
            "stop" | "suspend" | "terminate" => { if Self::api(c, "GET", &sys, Value::Null).await?["PowerState"] != "Off" { Self::reset(c, &sys, &["ForceOff"]).await?; } Outcome::power("stopped") }
            "shutdown" => { Self::reset(c, &sys, &["GracefulShutdown"]).await?; Outcome::power("stopped") }
            "reboot" => { Self::reset(c, &sys, &["GracefulRestart", "ForceRestart", "PowerCycle"]).await?; Outcome::power("running") }
            "change_package" => Outcome::ok(),
            "reinstall" => {
                let iso = [val_str(&a["iso_url"]), c.cfg("template"), c.cfg("iso_url")].into_iter().find(|s| !s.is_empty()).ok_or_else(|| cfg_err("chưa có ISO cài đặt"))?;
                let cd = Self::cd(c).await?;
                if cd["Inserted"] == json!(true) { Self::api(c, "POST", &val_str(&cd["Actions"]["#VirtualMedia.EjectMedia"]["target"]), json!({})).await?; }
                Self::api(c, "POST", &val_str(&cd["Actions"]["#VirtualMedia.InsertMedia"]["target"]), json!({"Image": iso})).await?;
                Self::api(c, "PATCH", &sys, json!({"Boot": {"BootSourceOverrideTarget": "Cd", "BootSourceOverrideEnabled": "Once"}})).await?;
                let on = Self::api(c, "GET", &sys, Value::Null).await?["PowerState"] == "On";
                Self::reset(c, &sys, if on { &["ForceRestart", "PowerCycle"] } else { &["On"] }).await?;
                Outcome::power("running")
            }
            "eject" => { let cd = Self::cd(c).await?; Self::api(c, "POST", &val_str(&cd["Actions"]["#VirtualMedia.EjectMedia"]["target"]), json!({})).await?; Outcome::ok() }
            "inventory" => {
                let s = Self::api(c, "GET", &sys, Value::Null).await?;
                Outcome::view(json!([{"remote_id": sys, "name": s["HostName"], "brand": s["Manufacturer"], "model": s["Model"], "serial": s["SerialNumber"], "sku": s["SKU"], "cpu": path(&s, "ProcessorSummary.Model"), "cpu_count": path(&s, "ProcessorSummary.Count"), "ram_gb": path(&s, "MemorySummary.TotalSystemMemoryGiB"), "bios": s["BiosVersion"], "status": s["PowerState"], "health": path(&s, "Status.Health")}]))
            }
            "status" | "usage" => {
                let s = Self::api(c, "GET", &sys, Value::Null).await?;
                let ch = Self::first(c, "Chassis").await?;
                let th = Self::api(c, "GET", &format!("{ch}/Thermal"), Value::Null).await.unwrap_or_default();
                let pw = Self::api(c, "GET", &format!("{ch}/Power"), Value::Null).await.unwrap_or_default();
                let temps: Vec<f64> = th["Temperatures"].as_array().map(|t| t.iter().filter_map(|x| x["ReadingCelsius"].as_f64()).collect()).unwrap_or_default();
                Outcome { power: Some(if s["PowerState"] == "On" { "running" } else { "stopped" }.into()), view: json!({"health": path(&s, "Status.Health"), "temp_max": temps.iter().cloned().fold(0.0, f64::max), "watts": pw["PowerControl"][0]["PowerConsumedWatts"], "fans": th["Fans"].as_array().map(|f| f.len())}), ..Default::default() }
            }
            "console" => Outcome::view(json!({"type": "message", "text": "Màn hình KVM của BMC dùng giao diện riêng từng hãng; hãy mở phiếu hỗ trợ để được cấp quyền tạm thời."})),
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}
