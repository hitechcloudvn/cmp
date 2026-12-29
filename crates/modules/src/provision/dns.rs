//! DNS: đồng bộ cả vùng một lượt, bản ghi trong CMP là nguồn chuẩn.
use crate::*;
fn fqdn(name: &str, zone: &str) -> String {
    let n = name.trim_end_matches('.');
    if n.is_empty() || n == "@" { zone.into() } else if n == zone || n.ends_with(&format!(".{zone}")) { n.into() } else { format!("{n}.{zone}") }
}
pub struct PowerDns;
impl PowerDns {
    fn req(c: &Ctx, m: reqwest::Method, p: &str) -> Result<reqwest::RequestBuilder> {
        Ok(c.http()?.request(m, format!("{}/api/v1/servers/{}/zones{p}", c.base_url(8081), Some(c.srv("server_id")).filter(|s| !s.is_empty()).unwrap_or("localhost".into()))).header("X-API-Key", &c.server.secret))
    }
}
#[async_trait]
impl Module for PowerDns {
    fn meta(&self) -> Meta {
        Meta::new("powerdns", "PowerDNS", "dns").server(vec![f("server_id", "Server ID").def("localhost"), f("zone_kind", "Kiểu vùng").opts(&["Native", "Master"]).def("Native")]).ops(&["test", "zone_create", "zone_delete", "zone_sync"], &[])
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        use reqwest::Method as M;
        let z = val_str(&a["zone"]);
        let ns: Vec<String> = a["nameservers"].as_array().map(|n| n.iter().map(|x| format!("{}.", val_str(x).trim_end_matches('.'))).collect()).unwrap_or_default();
        match op {
            "test" => return Ok(Outcome::view(http::json(Self::req(c, M::GET, "")?).await?)),
            "zone_create" => match http::json(Self::req(c, M::GET, &format!("/{z}."))?).await {
                Ok(_) => {}
                Err(_) => { http::json(Self::req(c, M::POST, "")?.json(&json!({"name": format!("{z}."), "kind": Some(c.srv("zone_kind")).filter(|s| !s.is_empty()).unwrap_or("Native".into()), "nameservers": ns}))).await?; }
            },
            "zone_delete" => match http::text(Self::req(c, M::DELETE, &format!("/{z}."))?).await { Ok(_) | Err(ModError::NotFound(_)) => {} Err(e) => return Err(e) },
            "zone_sync" => {
                let cur = http::json(Self::req(c, M::GET, &format!("/{z}."))?).await?;
                let mut sets: BTreeMap<(String, String), (i64, Vec<Value>)> = BTreeMap::new();
                for r in a["records"].as_array().unwrap_or(&vec![]) {
                    let t = val_str(&r["type"]).to_uppercase();
                    let mut v = val_str(&r["content"]);
                    if matches!(t.as_str(), "CNAME" | "NS" | "MX" | "SRV" | "PTR" | "ALIAS") && !v.ends_with('.') { v.push('.'); }
                    if t == "TXT" && !v.starts_with('"') { v = format!("\"{}\"", v.replace('"', "\\\"")); }
                    if matches!(t.as_str(), "MX" | "SRV") { v = format!("{} {v}", r["prio"].as_i64().unwrap_or(10)); }
                    let e = sets.entry((format!("{}.", fqdn(&val_str(&r["name"]), &z)), t)).or_insert((r["ttl"].as_i64().unwrap_or(3600), vec![]));
                    e.1.push(json!({"content": v, "disabled": false}));
                }
                let mut rr: Vec<Value> = sets.iter().map(|((n, t), (ttl, r))| json!({"name": n, "type": t, "ttl": ttl, "changetype": "REPLACE", "records": r})).collect();
                for s in cur["rrsets"].as_array().unwrap_or(&vec![]) {
                    let (n, t) = (val_str(&s["name"]), val_str(&s["type"]));
                    let apex_ns = t == "NS" && n == format!("{z}.");
                    if t != "SOA" && !apex_ns && !sets.contains_key(&(n.clone(), t.clone())) { rr.push(json!({"name": n, "type": t, "changetype": "DELETE"})); }
                }
                if !rr.is_empty() { http::text(Self::req(c, M::PATCH, &format!("/{z}."))?.json(&json!({"rrsets": rr}))).await?; }
            }
            o => return Err(ModError::Unsupported(o.into())),
        }
        Ok(Outcome::ok())
    }
}
pub struct Cloudflare;
impl Cloudflare {
    async fn api(c: &Ctx, m: &str, p: &str, body: Value) -> Result<Value> {
        let base = if c.server.hostname.is_empty() { "https://api.cloudflare.com/client/v4".to_string() } else { c.base_url(443) };
        let mut rb = c.http()?.request(reqwest::Method::from_bytes(m.as_bytes()).unwrap(), format!("{base}{p}")).bearer_auth(&c.server.secret);
        if !body.is_null() { rb = rb.json(&body); }
        http::json(rb).await
    }
    async fn zone(c: &Ctx, z: &str) -> Result<Option<String>> {
        Ok(Some(val_str(path(&Self::api(c, "GET", &format!("/zones?name={z}"), Value::Null).await?, "result.0.id"))).filter(|s| !s.is_empty()))
    }
}
#[async_trait]
impl Module for Cloudflare {
    fn meta(&self) -> Meta {
        Meta::new("cloudflare", "Cloudflare DNS", "dns").desc("API token có quyền Zone:Edit và DNS:Edit.").server(vec![f("account_id", "Account ID").req()]).ops(&["test", "zone_create", "zone_delete", "zone_sync"], &[])
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        let z = val_str(&a["zone"]);
        if op == "test" { return Ok(Outcome::view(Self::api(c, "GET", "/user/tokens/verify", Value::Null).await?["result"].take())); }
        let id = Self::zone(c, &z).await?;
        match op {
            "zone_create" => {
                if id.is_none() {
                    let v = Self::api(c, "POST", "/zones", json!({"name": z, "account": {"id": c.srv("account_id")}, "type": "full"})).await?;
                    return Ok(Outcome::view(json!({"nameservers": path(&v, "result.name_servers")})));
                }
            }
            "zone_delete" => if let Some(id) = id { Self::api(c, "DELETE", &format!("/zones/{id}"), Value::Null).await?; },
            "zone_sync" => {
                let id = id.ok_or_else(|| ModError::NotFound(z.clone()))?;
                let mut old: Vec<Value> = vec![];
                for page in 1..50 {
                    let v = Self::api(c, "GET", &format!("/zones/{id}/dns_records?per_page=100&page={page}"), Value::Null).await?;
                    old.extend(v["result"].as_array().cloned().unwrap_or_default());
                    if page >= path(&v, "result_info.total_pages").as_i64().unwrap_or(1) { break; }
                }
                let key = |n: &str, t: &str, c: &str, p: &Value, ttl: &Value| format!("{n}|{t}|{}|{}|{}", c.trim_end_matches('.'), val_str(p), val_str(ttl));
                let mut have: BTreeMap<String, String> = old.iter().filter(|r| r["type"] != "NS" || r["name"] != json!(z)).map(|r| (key(&val_str(&r["name"]), &val_str(&r["type"]), &val_str(&r["content"]), &r["priority"], &r["ttl"]), val_str(&r["id"]))).collect();
                let mut add = vec![];
                for r in a["records"].as_array().unwrap_or(&vec![]) {
                    let (n, t) = (fqdn(&val_str(&r["name"]), &z), val_str(&r["type"]).to_uppercase());
                    let prio = if t == "MX" { json!(r["prio"].as_i64().unwrap_or(10)) } else { Value::Null };
                    if have.remove(&key(&n, &t, &val_str(&r["content"]), &prio, &r["ttl"])).is_none() {
                        let mut b = json!({"name": n, "type": t, "content": r["content"], "ttl": r["ttl"], "proxied": false});
                        if !prio.is_null() { b["priority"] = prio; }
                        add.push(b);
                    }
                }
                for rid in have.values() { Self::api(c, "DELETE", &format!("/zones/{id}/dns_records/{rid}"), Value::Null).await?; }
                for b in add { Self::api(c, "POST", &format!("/zones/{id}/dns_records"), b).await?; }
            }
            o => return Err(ModError::Unsupported(o.into())),
        }
        Ok(Outcome::ok())
    }
}
use std::collections::BTreeMap;
