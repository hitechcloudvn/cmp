use crate::*;
/// Không gian Kubernetes riêng cho khách trên cụm dùng chung: namespace, quota, giới hạn mạng, kubeconfig giới hạn quyền.
pub struct Kubernetes;
impl Kubernetes {
    async fn api(c: &Ctx, m: &str, p: &str, b: Value) -> Result<Value> {
        let mut rb = c.http()?.request(reqwest::Method::from_bytes(m.as_bytes()).unwrap(), format!("{}{p}", c.base_url(6443))).bearer_auth(&c.server.secret);
        if m == "PATCH" { rb = rb.header("content-type", "application/apply-patch+yaml").query(&[("fieldManager", "cmp"), ("force", "true")]).body(b.to_string()); } else if !b.is_null() { rb = rb.json(&b); }
        http::json(rb).await
    }
    async fn quota(c: &Ctx, ns: &str, frozen: bool) -> Result<()> {
        let q = |v: String| if frozen { "0".to_string() } else { v };
        Self::api(c, "PATCH", &format!("/api/v1/namespaces/{ns}/resourcequotas/cmp"), json!({"apiVersion": "v1", "kind": "ResourceQuota", "metadata": {"name": "cmp"}, "spec": {"hard": {
            "limits.cpu": q(c.cfg_or("cpu", "2")), "limits.memory": q(format!("{}Mi", c.cfg_or("ram_mb", "4096"))), "requests.storage": format!("{}Gi", c.cfg_or("disk_gb", "20")), "pods": q(c.cfg_or("pods", "50")), "services.loadbalancers": q(c.cfg_or("load_balancers", "1")), "services.nodeports": "0"}}})).await.map(|_| ())
    }
}
#[async_trait]
impl Module for Kubernetes {
    fn meta(&self) -> Meta {
        Meta::new("kubernetes", "Kubernetes (namespace có hạn mức)", "kubernetes").desc("Mật khẩu là token của ServiceAccount quản trị cụm.").server(vec![f("pod_cidr", "Dải IP của pod").req().def("10.0.0.0/8")]).product(vec![f("cpu", "vCPU").kind("number").def(2), f("ram_mb", "RAM (MB)").kind("number").def(4096), f("disk_gb", "Lưu trữ (GB)").kind("number").def(20), f("pods", "Số pod").kind("number").def(50), f("load_balancers", "Số load balancer").kind("number").def(1)])
            .ops(&["test", "create", "suspend", "unsuspend", "terminate", "change_package", "status", "usage"], &["kubeconfig"])
    }
    async fn call(&self, c: &Ctx, op: &str, _: &Value) -> Result<Outcome> {
        let ns = format!("cmp-{}", c.service.id);
        let k = |kind: &str, api: &str, name: &str, rest: Value| { let mut v = json!({"apiVersion": api, "kind": kind, "metadata": {"name": name}}); merge(&mut v, &rest); v };
        Ok(match op {
            "test" => Outcome::view(Self::api(c, "GET", "/version", Value::Null).await?),
            "create" => {
                // Cho truy cập từ ngoài cụm, chặn mọi pod của khách khác.
                let pods = Some(c.srv("pod_cidr")).filter(|s| !s.is_empty()).unwrap_or("10.0.0.0/8".into());
                Self::api(c, "PATCH", &format!("/api/v1/namespaces/{ns}"), json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": ns, "labels": {"cmp.hitechcloud.vn/service": c.service.id.to_string(), "pod-security.kubernetes.io/enforce": "baseline"}}})).await?;
                Self::quota(c, &ns, false).await?;
                Self::api(c, "PATCH", &format!("/api/v1/namespaces/{ns}/limitranges/cmp"), k("LimitRange", "v1", "cmp", json!({"spec": {"limits": [{"type": "Container", "default": {"cpu": "500m", "memory": "512Mi"}, "defaultRequest": {"cpu": "100m", "memory": "128Mi"}}]}}))).await?;
                Self::api(c, "PATCH", &format!("/apis/networking.k8s.io/v1/namespaces/{ns}/networkpolicies/cmp-isolate"), k("NetworkPolicy", "networking.k8s.io/v1", "cmp-isolate", json!({"spec": {"podSelector": {}, "policyTypes": ["Ingress"], "ingress": [{"from": [{"podSelector": {}}]}, {"from": [{"ipBlock": {"cidr": "0.0.0.0/0", "except": [pods]}}]}]}}))).await?;
                Self::api(c, "PATCH", &format!("/api/v1/namespaces/{ns}/serviceaccounts/tenant"), k("ServiceAccount", "v1", "tenant", json!({}))).await?;
                Self::api(c, "PATCH", &format!("/apis/rbac.authorization.k8s.io/v1/namespaces/{ns}/rolebindings/tenant"), k("RoleBinding", "rbac.authorization.k8s.io/v1", "tenant", json!({"roleRef": {"apiGroup": "rbac.authorization.k8s.io", "kind": "ClusterRole", "name": "edit"}, "subjects": [{"kind": "ServiceAccount", "name": "tenant", "namespace": ns}]}))).await?;
                Outcome { data: json!({"remote_id": ns}), power: Some("running".into()), ..Default::default() }
            }
            "change_package" => { Self::quota(c, &ns, false).await?; Outcome::ok() }
            "suspend" | "unsuspend" => {
                let off = op == "suspend";
                Self::quota(c, &ns, off).await?;
                // Thu hồi quyền của khách trong lúc tạm ngưng; pod đang chạy bị xoá và không tạo lại được vì quota bằng 0.
                if off { Self::api(c, "DELETE", &format!("/api/v1/namespaces/{ns}/pods"), Value::Null).await?; }
                Outcome::power(if off { "stopped" } else { "running" })
            }
            "terminate" => match Self::api(c, "DELETE", &format!("/api/v1/namespaces/{ns}"), Value::Null).await { Ok(_) | Err(ModError::NotFound(_)) => Outcome::ok(), Err(e) => return Err(e) },
            "kubeconfig" => {
                let t = Self::api(c, "POST", &format!("/api/v1/namespaces/{ns}/serviceaccounts/tenant/token"), json!({"apiVersion": "authentication.k8s.io/v1", "kind": "TokenRequest", "spec": {"expirationSeconds": 2592000}})).await?;
                let mut cluster = json!({"server": c.base_url(6443)});
                if let Some(ca) = &c.server.ca_pem { use base64::Engine; cluster["certificate-authority-data"] = json!(base64::engine::general_purpose::STANDARD.encode(ca)); }
                // JSON là YAML hợp lệ nên kubectl đọc được trực tiếp.
                let kc = json!({"apiVersion": "v1", "kind": "Config", "current-context": ns, "clusters": [{"name": "cmp", "cluster": cluster}], "users": [{"name": "tenant", "user": {"token": path(&t, "status.token")}}], "contexts": [{"name": ns, "context": {"cluster": "cmp", "user": "tenant", "namespace": ns}}]});
                Outcome::view(json!({"type": "file", "name": "kubeconfig.yaml", "content": serde_json::to_string_pretty(&kc).unwrap()}))
            }
            "status" | "usage" => { let q = Self::api(c, "GET", &format!("/api/v1/namespaces/{ns}/resourcequotas/cmp"), Value::Null).await?; Outcome { view: q["status"].clone(), ..Default::default() } }
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}
