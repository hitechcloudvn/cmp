use super::{vm_fields, VM_OPS};
use crate::*;
use base64::Engine;
use hmac::{Hmac, Mac};

pub struct CloudStack;
pub(crate) fn signed_query(p: &mut Vec<(String, String)>, secret: &str) -> String {
    p.sort_by_key(|x| x.0.to_lowercase());
    let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20").replace("%2A", "*");
    let q = p.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&");
    let mut m = Hmac::<sha1::Sha1>::new_from_slice(secret.as_bytes()).unwrap();
    m.update(q.to_lowercase().as_bytes());
    format!("{q}&signature={}", enc(&base64::engine::general_purpose::STANDARD.encode(m.finalize().into_bytes())))
}
impl CloudStack {
    async fn api(c: &Ctx, cmd: &str, p: &[(&str, &str)]) -> Result<Value> {
        let mut q: Vec<(String, String)> = p.iter().filter(|x| !x.1.is_empty()).map(|(a, b)| (a.to_string(), b.to_string())).collect();
        q.extend([("command", cmd), ("response", "json"), ("apiKey", &c.server.username)].map(|(a, b)| (a.to_string(), b.to_string())));
        let body = signed_query(&mut q, &c.server.secret);
        let base = c.base_url(8080);
        let url = if base.contains("/api") { base } else { format!("{base}/client/api") };
        let v = http::json(c.http()?.post(url).header("content-type", "application/x-www-form-urlencoded").body(body)).await?;
        Ok(v.as_object().and_then(|o| o.values().next().cloned()).unwrap_or(Value::Null))
    }
    async fn job(c: &Ctx, cmd: &str, p: &[(&str, &str)], partial: Option<&str>) -> Result<Value> {
        let r = Self::api(c, cmd, p).await?;
        let id = val_str(&r["jobid"]);
        let data = partial.map(|k| json!({(k): r["id"]}));
        let res = http::poll(1200, 2500, || async {
            let j = Self::api(c, "queryAsyncJobResult", &[("jobid", &id)]).await?;
            match val_str(&j["jobstatus"]).as_str() {
                "1" => Ok(Some(j["jobresult"].clone())),
                "2" => Err(remote(val_str(path(&j, "jobresult.errortext")))),
                _ => Ok(None),
            }
        }).await;
        match (res, data) {
            (Err(e), Some(data)) => Err(ModError::Partial { data, message: e.to_string() }),
            (r, _) => r,
        }
    }
    async fn vm(c: &Ctx) -> Result<Value> {
        let v = Self::api(c, "listVirtualMachines", &[("id", &c.remote_id()?), ("listall", "true")]).await?;
        v["virtualmachine"].get(0).cloned().ok_or_else(|| ModError::NotFound("máy ảo CloudStack".into()))
    }
    async fn k8s(&self, c: &Ctx, op: &str) -> Result<Outcome> {
        Ok(match op {
            "create" => {
                let v = Self::job(c, "createKubernetesCluster", &[("name", &c.hostname()), ("description", "CMP"), ("zoneid", &c.cfg("zone_id")), ("kubernetesversionid", &c.cfg("template")), ("serviceofferingid", &c.cfg("offering_id")), ("size", &c.cfg_or("nodes", "1")), ("controlnodes", &c.cfg_or("control_nodes", "1")), ("noderootdisksize", &c.cfg("disk_gb"))], Some("remote_id")).await?;
                let k = &v["kubernetescluster"];
                Outcome { data: json!({"remote_id": k["id"], "endpoint": k["endpoint"]}), power: Some("running".into()), ..Default::default() }
            }
            "console" | "kubeconfig" => Outcome::view(json!({"type": "file", "name": "kubeconfig.yaml", "content": path(&Self::api(c, "getKubernetesClusterConfig", &[("id", &c.remote_id()?)]).await?, "clusterconfig.configdata")})),
            "terminate" => { Self::job(c, "deleteKubernetesCluster", &[("id", &c.remote_id()?)], None).await?; Outcome::ok() }
            "suspend" | "stop" => { Self::job(c, "stopKubernetesCluster", &[("id", &c.remote_id()?)], None).await?; Outcome::power("stopped") }
            "unsuspend" | "start" => { Self::job(c, "startKubernetesCluster", &[("id", &c.remote_id()?)], None).await?; Outcome::power("running") }
            "change_package" => { Self::job(c, "scaleKubernetesCluster", &[("id", &c.remote_id()?), ("size", &c.cfg_or("nodes", "1"))], None).await?; Outcome::ok() }
            "status" => { let v = Self::api(c, "listKubernetesClusters", &[("id", &c.remote_id()?)]).await?; let k = path(&v, "kubernetescluster.0"); Outcome { power: Some(val_str(&k["state"]).to_lowercase()), view: k.clone(), ..Default::default() } }
            o => return Err(ModError::Unsupported(format!("{o} cho Kubernetes"))),
        })
    }
}
#[async_trait]
impl Module for CloudStack {
    fn meta(&self) -> Meta {
        Meta::new("cloudstack", "Apache CloudStack", "vm").desc("Máy ảo và cụm Kubernetes (CKS) trên CloudStack. Tên đăng nhập là API key, mật khẩu là secret key.")
            .product(vm_fields(vec![f("kind", "Loại").opts(&["vm", "kubernetes"]).def("vm"), f("zone_id", "Zone ID").req(), f("offering_id", "Service offering ID").req(), f("network_id", "Network ID"), f("disk_offering_id", "Disk offering ID"), f("nodes", "Số node (Kubernetes)").kind("number"), f("control_nodes", "Số control node").kind("number")]))
            .ops(&[VM_OPS, &["inventory", "templates", "plans", "zones"]].concat(), &["start", "stop", "reboot", "console", "kubeconfig", "reinstall", "change_password", "snapshot_create", "snapshot_restore", "snapshot_delete"])
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        if c.cfg("kind") == "kubernetes" && op != "test" { return self.k8s(c, op).await; }
        let id = c.data("remote_id");
        let base = |v: &Value| Outcome { data: json!({"remote_id": v["id"]}), password: Some(val_str(&v["password"])).filter(|s| !s.is_empty()), username: Some("root".into()), ips: vec![[val_str(&v["publicip"]), val_str(path(v, "nic.0.ipaddress"))].into_iter().find(|s| !s.is_empty()).unwrap_or_default()], power: Some("running".into()), ..Default::default() };
        Ok(match op {
            "test" => Outcome::view(Self::api(c, "listCapabilities", &[]).await?),
            "zones" => Outcome::view(Self::api(c, "listZones", &[]).await?["zone"].take()),
            "plans" => Outcome::view(Self::api(c, "listServiceOfferings", &[]).await?["serviceoffering"].take()),
            "templates" => Outcome::view(Self::api(c, "listTemplates", &[("templatefilter", "executable")]).await?["template"].take()),
            "inventory" => { let v = Self::api(c, "listVirtualMachines", &[("listall", "true"), ("pagesize", "500"), ("page", "1")]).await?; Outcome::view(json!(v["virtualmachine"].as_array().unwrap_or(&vec![]).iter().map(|x| json!({"remote_id": x["id"], "name": x["name"], "status": x["state"], "cpu": x["cpunumber"], "ram_mb": x["memory"], "ip": path(x, "nic.0.ipaddress")})).collect::<Vec<_>>())) }
            "create" => {
                if !id.is_empty() { let v = Self::vm(c).await?; if val_str(&v["state"]) == "Running" { return Ok(base(&v)); } return Err(remote(format!("máy ảo đang ở trạng thái {}", val_str(&v["state"])))); }
                let key = if let Some(k) = c.service.ssh_keys.first() { let n = format!("cmp-{}", c.service.id); Self::api(c, "registerSSHKeyPair", &[("name", &n), ("publickey", k)]).await.ok(); n } else { String::new() };
                let v = Self::job(c, "deployVirtualMachine", &[("name", &format!("htc-{}", c.service.id)), ("displayname", &c.hostname()), ("zoneid", &c.cfg("zone_id")), ("serviceofferingid", &c.cfg("offering_id")), ("templateid", &c.cfg("template")), ("networkids", &c.cfg("network_id")), ("diskofferingid", &c.cfg("disk_offering_id")), ("rootdisksize", &c.cfg("disk_gb")), ("keypair", &key)], Some("remote_id")).await?;
                base(&v["virtualmachine"])
            }
            "start" | "unsuspend" => { Self::job(c, "startVirtualMachine", &[("id", &id)], None).await?; Outcome::power("running") }
            "stop" | "suspend" => { Self::job(c, "stopVirtualMachine", &[("id", &id), ("forced", if op == "suspend" { "true" } else { "false" })], None).await?; Outcome::power("stopped") }
            "reboot" => { Self::job(c, "rebootVirtualMachine", &[("id", &id)], None).await?; Outcome::power("running") }
            "terminate" => match Self::vm(c).await { Err(ModError::NotFound(_)) => Outcome::ok(), Err(e) => return Err(e), Ok(_) => { Self::job(c, "destroyVirtualMachine", &[("id", &id), ("expunge", "true")], None).await?; Outcome::ok() } },
            "change_package" => { Self::job(c, "stopVirtualMachine", &[("id", &id)], None).await?; let r = Self::job(c, "scaleVirtualMachine", &[("id", &id), ("serviceofferingid", &c.cfg("offering_id"))], None).await; Self::job(c, "startVirtualMachine", &[("id", &id)], None).await?; r?; Outcome::power("running") }
            "reinstall" => { let v = Self::job(c, "restoreVirtualMachine", &[("virtualmachineid", &id), ("templateid", &c.cfg("template"))], None).await?; base(&v["virtualmachine"]) }
            "change_password" => { Self::job(c, "stopVirtualMachine", &[("id", &id)], None).await?; let r = Self::job(c, "resetPasswordForVirtualMachine", &[("id", &id)], None).await; Self::job(c, "startVirtualMachine", &[("id", &id)], None).await?; Outcome { password: Some(val_str(path(&r?, "virtualmachine.password"))), ..Default::default() } }
            "console" => Outcome::view(json!({"type": "url", "url": path(&Self::api(c, "createConsoleEndpoint", &[("virtualmachineid", &id)]).await?, "consoleendpoint.url")})),
            "status" => { let v = Self::vm(c).await?; Outcome { power: Some(val_str(&v["state"]).to_lowercase()), view: json!({"cpu": val_str(&v["cpuused"]).trim_end_matches('%').replace(',', ".").parse::<f64>().unwrap_or(0.0), "ram": 100.0 * v["memoryintfreekbs"].as_f64().map(|f| 1.0 - f / (v["memory"].as_f64().unwrap_or(1.0) * 1024.0)).unwrap_or(0.0), "net_in": v["networkkbsread"].as_i64().unwrap_or(0) * 1024, "net_out": v["networkkbswrite"].as_i64().unwrap_or(0) * 1024}), ..Default::default() } }
            "usage" => { let v = Self::vm(c).await?; Outcome { usage: vec![Usage { metric: "net_total_gb".into(), value: (v["networkkbsread"].as_f64().unwrap_or(0.0) + v["networkkbswrite"].as_f64().unwrap_or(0.0)) * 1024.0 / 1e9, gauge: true }], ..Default::default() } }
            "snapshot_create" => { let v = Self::job(c, "createVMSnapshot", &[("virtualmachineid", &id), ("snapshotmemory", "false"), ("name", &format!("cmp{}", chrono::Utc::now().timestamp()))], None).await?; Outcome::view(json!({"remote_id": path(&v, "vmsnapshot.id")})) }
            "snapshot_restore" => { Self::job(c, "revertToVMSnapshot", &[("vmsnapshotid", &val_str(&a["remote_id"]))], None).await?; Self::job(c, "startVirtualMachine", &[("id", &id)], None).await.ok(); Outcome::power("running") }
            "snapshot_delete" => { Self::job(c, "deleteVMSnapshot", &[("vmsnapshotid", &val_str(&a["remote_id"]))], None).await?; Outcome::ok() }
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn signature_is_sorted_and_lowercased() {
        let mut p = vec![("zoneid".to_string(), "A b".to_string()), ("apiKey".into(), "K".into())];
        let q = super::signed_query(&mut p, "s");
        assert!(q.starts_with("apiKey=K&zoneid=A%20b&signature="));
    }
}
