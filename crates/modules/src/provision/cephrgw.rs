use crate::*;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
/// Bán lưu trữ S3 trên Ceph RADOS Gateway qua Admin Ops API.
pub struct CephRgw;
fn hm(k: &[u8], m: &str) -> Vec<u8> { let mut h = Hmac::<Sha256>::new_from_slice(k).unwrap(); h.update(m.as_bytes()); h.finalize().into_bytes().to_vec() }
/// AWS SigV4 với thân rỗng, dùng cho Admin Ops.
pub(crate) fn sigv4(ak: &str, sk: &str, region: &str, method: &str, host: &str, uri: &str, query: &mut [(String, String)], t: chrono::DateTime<chrono::Utc>) -> (String, String, String, String) {
    let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20").replace("%7E", "~").replace('*', "%2A");
    query.sort();
    let q = query.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&");
    let (amz, day) = (t.format("%Y%m%dT%H%M%SZ").to_string(), t.format("%Y%m%d").to_string());
    let ph = hex::encode(Sha256::digest(b""));
    let canon = format!("{method}\n{uri}\n{q}\nhost:{host}\nx-amz-content-sha256:{ph}\nx-amz-date:{amz}\n\nhost;x-amz-content-sha256;x-amz-date\n{ph}");
    let scope = format!("{day}/{region}/s3/aws4_request");
    let sts = format!("AWS4-HMAC-SHA256\n{amz}\n{scope}\n{}", hex::encode(Sha256::digest(canon.as_bytes())));
    let k = hm(&hm(&hm(&hm(format!("AWS4{sk}").as_bytes(), &day), region), "s3"), "aws4_request");
    (q, amz, ph, format!("AWS4-HMAC-SHA256 Credential={ak}/{scope}, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature={}", hex::encode(hm(&k, &sts))))
}
impl CephRgw {
    async fn api(c: &Ctx, m: &str, p: &str, q: &[(&str, String)]) -> Result<Value> {
        let base = c.base_url(443);
        let u = url::Url::parse(&base).map_err(|e| cfg_err(e.to_string()))?;
        let host = match u.port() { Some(x) => format!("{}:{x}", u.host_str().unwrap_or("")), None => u.host_str().unwrap_or("").into() };
        let mut q: Vec<_> = q.iter().map(|(a, b)| (a.to_string(), b.clone())).chain([("format".to_string(), "json".to_string())]).collect();
        let uri = format!("/{}/{p}", Some(c.srv("admin_path")).filter(|s| !s.is_empty()).unwrap_or("admin".into()));
        let region = Some(c.srv("region")).filter(|s| !s.is_empty()).unwrap_or("us-east-1".into());
        let (qs, amz, ph, auth) = sigv4(&c.server.username, &c.server.secret, &region, m, &host, &uri, &mut q, chrono::Utc::now());
        http::json(c.http()?.request(reqwest::Method::from_bytes(m.as_bytes()).unwrap(), format!("{base}{uri}?{qs}")).header("x-amz-date", amz).header("x-amz-content-sha256", ph).header("authorization", auth)).await
    }
    async fn quota(c: &Ctx, uid: &str) -> Result<()> {
        let gb = c.cfg_i64("disk_gb", 0);
        if gb > 0 { Self::api(c, "PUT", "user", &[("quota", String::new()), ("uid", uid.into()), ("quota-type", "user".into()), ("enabled", "true".into()), ("max-size-kb", (gb * 1024 * 1024).to_string()), ("max-objects", "-1".into())]).await?; }
        Ok(())
    }
}
#[async_trait]
impl Module for CephRgw {
    fn meta(&self) -> Meta {
        Meta::new("ceph_s3", "Ceph S3 (RADOS Gateway)", "storage").desc("Tên đăng nhập và mật khẩu là access/secret key của người dùng quản trị RGW.").server(vec![f("endpoint", "Endpoint S3 cho khách").req(), f("region", "Region").def("us-east-1"), f("admin_path", "Đường dẫn admin").def("admin")])
            .product(vec![f("disk_gb", "Dung lượng (GB)").kind("number").help("0 là không giới hạn"), f("max_buckets", "Số bucket").kind("number").def(100)]).ops(&["test", "create", "suspend", "unsuspend", "terminate", "change_package", "usage", "status"], &["rotate", "buckets"])
    }
    async fn call(&self, c: &Ctx, op: &str, _: &Value) -> Result<Outcome> {
        let uid = format!("cmp-{}", c.service.id);
        let keys = |v: &Value| Outcome { data: json!({"remote_id": uid, "endpoint": c.srv("endpoint"), "region": c.srv("region")}), username: Some(val_str(path(v, "keys.0.access_key"))), password: Some(val_str(path(v, "keys.0.secret_key"))), ..Default::default() };
        Ok(match op {
            "test" => Outcome::view(Self::api(c, "GET", "info", &[]).await?),
            "create" => {
                let v = match Self::api(c, "GET", "user", &[("uid", uid.clone())]).await {
                    Ok(v) => v,
                    Err(ModError::NotFound(_)) => Self::api(c, "PUT", "user", &[("uid", uid.clone()), ("display-name", format!("{} #{}", c.service.client.name, c.service.id)), ("max-buckets", c.cfg_or("max_buckets", "100"))]).await?,
                    Err(e) => return Err(e),
                };
                Self::quota(c, &uid).await?;
                keys(&v)
            }
            "suspend" | "unsuspend" => { Self::api(c, "POST", "user", &[("uid", uid), ("suspended", if op == "suspend" { "1" } else { "0" }.into())]).await?; Outcome::ok() }
            "change_package" => { Self::api(c, "POST", "user", &[("uid", uid.clone()), ("max-buckets", c.cfg_or("max_buckets", "100"))]).await?; Self::quota(c, &uid).await?; Outcome::ok() }
            "terminate" => match Self::api(c, "DELETE", "user", &[("uid", uid), ("purge-data", "true".into())]).await { Ok(_) | Err(ModError::NotFound(_)) => Outcome::ok(), Err(e) => return Err(e) },
            "rotate" => {
                let v = Self::api(c, "PUT", "user", &[("key", String::new()), ("uid", uid.clone()), ("key-type", "s3".into()), ("generate-key", "true".into())]).await?;
                let new = v.as_array().and_then(|a| a.iter().find(|k| k["access_key"] != json!(c.service.username))).cloned().ok_or_else(|| remote("RGW không trả khoá mới"))?;
                Self::api(c, "DELETE", "user", &[("key", String::new()), ("uid", uid), ("access-key", c.service.username.clone())]).await?;
                Outcome { username: Some(val_str(&new["access_key"])), password: Some(val_str(&new["secret_key"])), ..Default::default() }
            }
            "buckets" => Outcome::view(Self::api(c, "GET", "bucket", &[("uid", uid), ("stats", "true".into())]).await?),
            "usage" | "status" => {
                let b = Self::api(c, "GET", "bucket", &[("uid", uid), ("stats", "true".into())]).await?;
                let kb: f64 = b.as_array().map(|a| a.iter().map(|x| path(x, "usage.rgw.main").get("size_kb_actual").and_then(|v| v.as_f64()).or_else(|| x["usage"]["rgw.main"]["size_kb_actual"].as_f64()).unwrap_or(0.0)).sum()).unwrap_or(0.0);
                Outcome { usage: vec![Usage { metric: "disk_gb".into(), value: kb / 1048576.0, gauge: true }], view: json!({"buckets": b.as_array().map(|a| a.len()), "disk_gb": kb / 1048576.0}), ..Default::default() }
            }
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn aws_reference_vector() {
        // Ví dụ "GET Bucket Lifecycle" trong tài liệu AWS SigV4.
        let t = "2013-05-24T00:00:00Z".parse().unwrap();
        let (_, _, _, a) = super::sigv4("AKIAIOSFODNN7EXAMPLE", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "us-east-1", "GET", "examplebucket.s3.amazonaws.com", "/", &mut [("lifecycle".into(), "".into())], t);
        assert!(a.ends_with("fea454ca298b7da1c68078a5d1bdbfbbe0d65c699e0f91ac7a200a0136783543"), "{a}");
    }
}
