mod cephrgw;
mod cloudstack;
mod dns;
mod hyperv;
mod kubernetes;
pub mod node_agent;
mod openstack;
mod panels;
mod proxmox;
mod redfish;
mod simple;
mod vmware;
mod xen;

use crate::Module;
use std::sync::Arc;

pub fn all() -> Vec<Arc<dyn Module>> {
    vec![
        Arc::new(simple::Manual),
        Arc::new(simple::AiPlan),
        Arc::new(simple::Webhook),
        Arc::new(panels::Cpanel),
        Arc::new(panels::DirectAdmin),
        Arc::new(panels::Plesk),
        Arc::new(proxmox::Proxmox),
        Arc::new(node_agent::Agent("kvm")),
        Arc::new(node_agent::Agent("virtuozzo")),
        Arc::new(node_agent::Agent("incus")),
        Arc::new(node_agent::Agent("wireguard")),
        Arc::new(node_agent::Agent("proxy")),
        Arc::new(cloudstack::CloudStack),
        Arc::new(openstack::OpenStack { virtuozzo: false }),
        Arc::new(openstack::OpenStack { virtuozzo: true }),
        Arc::new(vmware::Vmware),
        Arc::new(hyperv::HyperV),
        Arc::new(xen::Xen),
        Arc::new(redfish::Redfish),
        Arc::new(cephrgw::CephRgw),
        Arc::new(kubernetes::Kubernetes),
        Arc::new(dns::PowerDns),
        Arc::new(dns::Cloudflare),
    ]
}

use crate::{f, Field};
/// Trường cấu hình chung của gói máy ảo.
pub(crate) fn vm_fields(extra: Vec<Field>) -> Vec<Field> {
    let mut v = vec![
        f("cpu", "vCPU").kind("number").req().def(1),
        f("ram_mb", "RAM (MB)").kind("number").req().def(1024),
        f("disk_gb", "Ổ đĩa (GB)").kind("number").req().def(20),
        f("template", "Mẫu hệ điều hành mặc định").help("Khách có thể đổi bằng tuỳ chọn có khoá `template`"),
    ];
    v.extend(extra);
    v
}
pub(crate) const VM_OPS: &[&str] = &["test", "create", "suspend", "unsuspend", "terminate", "change_package", "status", "usage"];
