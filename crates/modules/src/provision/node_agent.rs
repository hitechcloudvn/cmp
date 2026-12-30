//! Máy chủ chạy `htc-agent`: KVM (libvirt), Virtuozzo/OpenVZ (prlctl), Incus/LXC, WireGuard, proxy (3proxy).
use super::{vm_fields, VM_OPS};
use crate::*;
use hmac::{Hmac, Mac};

pub struct Agent(pub &'static str);

/// Chữ ký mà cả CMP và agent cùng tính: `ts.nonce.path.body`.
pub fn sign(secret: &str, ts: &str, nonce: &str, path: &str, body: &str) -> String {
    let mut m = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    m.update(format!("{ts}.{nonce}.{path}.{body}").as_bytes());
    hex::encode(m.finalize().into_bytes())
}

#[async_trait]
impl Module for Agent {
    fn meta(&self) -> Meta {
        let cl = &["start", "stop", "shutdown", "reboot", "reinstall", "snapshot_create", "snapshot_restore", "snapshot_delete", "change_password"];
        let ip = f("ip_count", "Số IPv4").kind("number").def(1);
        let vm = |extra: Vec<Field>| vm_fields([vec![f("bridge", "Bridge").def("br0"), f("net_mbps", "Băng thông (Mbps)").kind("number"), ip.clone()], extra].concat());
        match self.0 {
            "kvm" => Meta::new("kvm", "KVM (HiTechCloud Agent)", "vm").desc("Máy chủ Linux chạy libvirt/QEMU, quản lý qua htc-agent.").product(vm(vec![f("storage", "Pool libvirt").def("default")])).ops(&[VM_OPS, &["inventory", "templates", "template_pull", "host_metrics", "ha_start", "migrate", "vpc_create", "vpc_delete", "vpc_attach", "vpc_detach"]].concat(), &[cl, &["console", "backup_create", "backup_restore", "backup_delete", "firewall_sync"][..]].concat()),
            "virtuozzo" => Meta::new("virtuozzo_server", "Virtuozzo Hybrid Server / OpenVZ", "vm").desc("Container và máy ảo trên Virtuozzo 7/9 hoặc OpenVZ qua prlctl.").product(vm(vec![f("vtype", "Kiểu").opts(&["ct", "vm"]).def("ct")])).ops(&[VM_OPS, &["inventory", "templates", "host_metrics", "migrate"]].concat(), cl),
            "incus" => Meta::new("incus", "Incus / LXC", "vm").desc("Container và máy ảo Incus/LXD trên máy chủ chạy htc-agent.").product(vm(vec![f("vtype", "Kiểu").opts(&["container", "vm"]).def("container"), f("storage", "Storage pool").def("default")])).ops(&[VM_OPS, &["inventory", "templates", "host_metrics"]].concat(), cl),
            "wireguard" => Meta::new("wireguard", "VPN WireGuard", "network").desc("Bán kết nối VPN từ node của bạn; khách tải cấu hình hoặc quét QR.").server(vec![f("endpoint", "Địa chỉ công khai (host:port)").req(), f("subnet", "Dải IP trong hầm").def("10.66.0.0/16"), f("dns", "DNS").def("1.1.1.1")]).product(vec![f("quota_gb", "Lưu lượng (GB/tháng)").kind("number"), f("net_mbps", "Tốc độ (Mbps)").kind("number")]).ops(&["test", "create", "suspend", "unsuspend", "terminate", "change_package", "usage", "status", "host_metrics"], &["config", "rotate"]),
            _ => Meta::new("proxy", "Proxy IPv4/IPv6 (HTTP, SOCKS5)", "network").desc("Bán proxy datacenter/IPv6 từ node 3proxy; mỗi khách một cổng, một IP ra.").server(vec![f("endpoint", "Tên miền/IP công khai").req(), f("port_from", "Cổng đầu").kind("number").def(20000), f("port_to", "Cổng cuối").kind("number").def(29999), f("ipv6_prefix", "Dải IPv6 xoay (vd 2001:db8::/64)")]).product(vec![f("count", "Số proxy").kind("number").def(1), f("proto", "Giao thức").opts(&["both", "http", "socks5"]).def("both"), f("ip_version", "IP ra").opts(&["ipv4", "ipv6"]).def("ipv4"), f("ip_count", "Số IPv4 riêng").kind("number").def(0), f("quota_gb", "Lưu lượng (GB)").kind("number")]).ops(&["test", "create", "suspend", "unsuspend", "terminate", "change_package", "usage", "status", "host_metrics"], &["config", "rotate", "change_password"]),
        }
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        if !self.meta().supports(op) {
            return Err(ModError::Unsupported(op.into()));
        }
        let s = &c.service;
        let path = format!("/v1/{}/{op}", self.0);
        let body = json!({"service": {"id": s.id, "hostname": c.hostname(), "username": s.username, "password": s.password, "ssh_keys": s.ssh_keys, "ips": s.ips, "config": s.config, "data": s.data}, "server": c.server.config, "args": a}).to_string();
        let (ts, nonce) = (chrono::Utc::now().timestamp().to_string(), uuid::Uuid::new_v4().to_string());
        let sig = sign(&c.server.secret, &ts, &nonce, &path, &body);
        let cl = c.http()?;
        let v = http::json(cl.post(format!("{}{path}", c.base_url(9443))).timeout(std::time::Duration::from_secs(1800)).header("content-type", "application/json").header("x-ts", ts).header("x-nonce", nonce).header("x-sig", sig).body(body)).await?;
        if v["ok"] != json!(true) {
            let m = val_str(&v["error"]);
            return Err(if v["not_found"] == json!(true) { ModError::NotFound(m) } else { remote(m) });
        }
        let mut o: Outcome = serde_json::from_value(v["outcome"].clone()).map_err(|e| remote(e.to_string()))?;
        // Agent chỉ biết đường dẫn; địa chỉ công khai của node do CMP giữ.
        if op == "console" { if let Some(p) = o.view["path"].as_str() { o.view["upstream"] = json!(format!("{}{p}", c.base_url(9443).replacen("http", "ws", 1))); } }
        Ok(o)
    }
}
