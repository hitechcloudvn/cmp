//! Hosting: cPanel/WHM, DirectAdmin, Plesk.
use crate::*;

fn hosting_ops(m: Meta) -> Meta {
    m.ops(&["test", "create", "suspend", "unsuspend", "terminate", "change_package", "usage", "inventory", "plans"], &["sso", "change_password"])
}
fn creds(c: &Ctx) -> (String, String) {
    let s = &c.service;
    (
        if s.username.is_empty() { gen_username(&s.domain, s.id) } else { s.username.clone() },
        if s.password.is_empty() { gen_password(16) } else { s.password.clone() },
    )
}
fn need_domain(c: &Ctx) -> Result<&str> {
    if registrar::valid_domain(&c.service.domain) { Ok(&c.service.domain) } else { Err(cfg_err("dịch vụ hosting cần tên miền hợp lệ")) }
}

pub struct Cpanel;
impl Cpanel {
    async fn api(c: &Ctx, func: &str, p: &[(&str, &str)]) -> Result<Value> {
        let v = http::json(c.http()?.post(format!("{}/json-api/{func}", c.base_url(2087))).query(&[("api.version", "1")]).header("Authorization", format!("whm {}:{}", c.server.username, c.server.secret)).form(p)).await?;
        if val_str(path(&v, "metadata.result")) == "1" { Ok(v["data"].clone()) } else { Err(remote(val_str(path(&v, "metadata.reason")))) }
    }
}
#[async_trait]
impl Module for Cpanel {
    fn meta(&self) -> Meta {
        hosting_ops(Meta::new("cpanel", "cPanel / WHM", "hosting").desc("WHM API 1 bằng API token.").product(vec![f("plan", "Gói WHM (package)").req(), f("ip_dedicated", "Cấp IP riêng").kind("bool"), f("reseller", "Cấp quyền đại lý (WHM)").kind("bool")]))
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        let user = c.service.username.as_str();
        Ok(match op {
            "test" => Outcome::view(Self::api(c, "version", &[]).await?),
            "create" => {
                let dom = need_domain(c)?;
                let (u, p) = creds(c);
                // Tài khoản trùng tên và trùng miền là do lần chạy trước tạo ra.
                if let Ok(d) = Self::api(c, "accountsummary", &[("user", &u)]).await {
                    if val_str(path(&d, "acct.0.domain")) == dom {
                        Self::api(c, "passwd", &[("user", &u), ("password", &p)]).await?;
                        return Ok(Outcome { username: Some(u), password: Some(p), ips: vec![val_str(path(&d, "acct.0.ip"))], data: json!({"remote_id": dom}), ..Default::default() });
                    }
                }
                let v = Self::api(c, "createacct", &[("username", &u), ("domain", dom), ("password", &p), ("plan", &c.cfg("plan")), ("contactemail", &c.service.client.email), ("ip", if c.cfg("ip_dedicated") == "true" { "y" } else { "n" }), ("reseller", if c.cfg("reseller") == "true" { "1" } else { "0" })]).await?;
                Outcome { username: Some(u), password: Some(p), ips: vec![val_str(&v["ip"])], data: json!({"remote_id": dom, "nameservers": [v["nameserver"], v["nameserver2"]], "package": v["package"]}), ..Default::default() }
            }
            "suspend" => Self::api(c, "suspendacct", &[("user", user), ("reason", &val_str(&a["reason"]))]).await.map(|_| Outcome::ok())?,
            "unsuspend" => Self::api(c, "unsuspendacct", &[("user", user)]).await.map(|_| Outcome::ok())?,
            "terminate" => Self::api(c, "removeacct", &[("username", user), ("keepdns", "0")]).await.map(|_| Outcome::ok())?,
            "change_package" => Self::api(c, "changepackage", &[("user", user), ("pkg", &c.cfg("plan"))]).await.map(|_| Outcome::ok())?,
            "change_password" => {
                let p = val_str(&a["password"]);
                Self::api(c, "passwd", &[("user", user), ("password", &p)]).await?;
                Outcome { password: Some(p), ..Default::default() }
            }
            "sso" => {
                let svc = if a["target"] == "webmail" { "webmaild" } else if c.cfg("reseller") == "true" { "whostmgrd" } else { "cpaneld" };
                let v = Self::api(c, "create_user_session", &[("user", user), ("service", svc)]).await?;
                Outcome::view(json!({"url": v["url"]}))
            }
            "usage" => {
                let d = Self::api(c, "accountsummary", &[("user", user)]).await?;
                let b = Self::api(c, "showbw", &[("search", user), ("searchtype", "user")]).await?;
                let mb = |s: String| s.trim_end_matches(['M', 'm']).parse::<f64>().unwrap_or(0.0);
                Outcome {
                    usage: vec![Usage { metric: "disk_gb".into(), value: mb(val_str(path(&d, "acct.0.diskused"))) / 1024.0, gauge: true }, Usage { metric: "bandwidth_gb".into(), value: val_str(path(&b, "acct.0.totalbytes")).parse::<f64>().unwrap_or(0.0) / 1e9, gauge: true }],
                    view: path(&d, "acct.0").clone(), ..Default::default()
                }
            }
            "inventory" => {
                let d = Self::api(c, "listaccts", &[]).await?;
                Outcome::view(json!(d["acct"].as_array().unwrap_or(&vec![]).iter().map(|x| json!({"remote_id": x["domain"], "username": x["user"], "domain": x["domain"], "email": x["email"], "plan": x["plan"], "suspended": val_str(&x["suspended"]) == "1", "ip": x["ip"]})).collect::<Vec<_>>()))
            }
            "plans" => Outcome::view(json!(Self::api(c, "listpkgs", &[]).await?["pkg"].as_array().unwrap_or(&vec![]).iter().map(|p| p["name"].clone()).collect::<Vec<_>>())),
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}

pub struct DirectAdmin;
impl DirectAdmin {
    async fn api(c: &Ctx, cmd: &str, p: &[(&str, &str)], get: bool) -> Result<Value> {
        let cl = c.http()?;
        let url = format!("{}/{cmd}", c.base_url(2222));
        let rb = if get { cl.get(url).query(p).query(&[("json", "yes")]) } else { cl.post(url).query(&[("json", "yes")]).form(p) };
        let (st, body) = http::text_any(rb.basic_auth(&c.server.username, Some(&c.server.secret))).await?;
        // Bản cũ trả query-string thay vì JSON.
        let v: Value = serde_json::from_str(&body).unwrap_or_else(|_| Value::Object(url::form_urlencoded::parse(body.as_bytes()).map(|(k, v)| (k.to_string(), json!(v))).collect()));
        let err = val_str(&v["error"]);
        if !st.is_success() || (!err.is_empty() && err != "0") {
            let m = [val_str(&v["result"]), val_str(&v["details"]), val_str(&v["text"]), err].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" — ");
            return Err(remote(if m.is_empty() { format!("HTTP {st}") } else { http::clip(&m) }));
        }
        Ok(v)
    }
}
#[async_trait]
impl Module for DirectAdmin {
    fn meta(&self) -> Meta {
        hosting_ops(Meta::new("directadmin", "DirectAdmin", "hosting").desc("API DirectAdmin bằng tài khoản admin/reseller và login key.").product(vec![f("plan", "Gói (package)").req(), f("ip", "IP dùng chung").help("Bỏ trống để lấy IP của máy chủ")]))
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        let user = c.service.username.as_str();
        Ok(match op {
            "test" => Outcome::view(Self::api(c, "CMD_API_SHOW_USER_CONFIG", &[("user", &c.server.username)], true).await?),
            "create" => {
                let dom = need_domain(c)?;
                let (u, p) = creds(c);
                if let Ok(d) = Self::api(c, "CMD_API_SHOW_USER_CONFIG", &[("user", &u)], true).await {
                    if val_str(&d["domain"]) == dom {
                        Self::api(c, "CMD_API_USER_PASSWD", &[("username", &u), ("passwd", &p), ("passwd2", &p)], false).await?;
                        return Ok(Outcome { username: Some(u), password: Some(p), ips: vec![val_str(&d["ip"])], data: json!({"remote_id": dom}), ..Default::default() });
                    }
                }
                let mut ip = c.cfg("ip");
                if ip.is_empty() {
                    ip = val_str(&Self::api(c, "CMD_API_SHOW_USER_CONFIG", &[("user", &c.server.username)], true).await?["ip"]);
                }
                Self::api(c, "CMD_API_ACCOUNT_USER", &[("action", "create"), ("add", "Submit"), ("username", &u), ("email", &c.service.client.email), ("passwd", &p), ("passwd2", &p), ("domain", dom), ("package", &c.cfg("plan")), ("ip", &ip), ("notify", "no")], false).await?;
                Outcome { username: Some(u), password: Some(p), ips: vec![ip], data: json!({"remote_id": dom}), ..Default::default() }
            }
            "suspend" | "unsuspend" => {
                let k = if op == "suspend" { "dosuspend" } else { "dounsuspend" };
                Self::api(c, "CMD_API_SELECT_USERS", &[("location", "CMD_SELECT_USERS"), (k, "yes"), ("select0", user)], false).await?;
                Outcome::ok()
            }
            "terminate" => Self::api(c, "CMD_API_SELECT_USERS", &[("confirmed", "Confirm"), ("delete", "yes"), ("select0", user)], false).await.map(|_| Outcome::ok())?,
            "change_package" => Self::api(c, "CMD_API_MODIFY_USER", &[("action", "package"), ("user", user), ("package", &c.cfg("plan"))], false).await.map(|_| Outcome::ok())?,
            "change_password" => {
                let p = val_str(&a["password"]);
                Self::api(c, "CMD_API_USER_PASSWD", &[("username", user), ("passwd", &p), ("passwd2", &p)], false).await?;
                Outcome { password: Some(p), ..Default::default() }
            }
            "sso" => {
                // Đăng nhập thay người dùng: `admin|user` tạo URL đăng nhập một lần.
                let v = http::json(c.http()?.post(format!("{}/api/login-keys/urls", c.base_url(2222))).basic_auth(format!("{}|{user}", c.server.username), Some(&c.server.secret)).json(&json!({"redirectURL": "/", "expiry": "5m"}))).await?;
                Outcome::view(json!({"url": v["url"]}))
            }
            "usage" => {
                let v = Self::api(c, "CMD_API_SHOW_USER_USAGE", &[("user", user)], true).await?;
                let n = |k: &str| val_str(&v[k]).parse::<f64>().unwrap_or(0.0) / 1024.0;
                Outcome { usage: vec![Usage { metric: "disk_gb".into(), value: n("quota"), gauge: true }, Usage { metric: "bandwidth_gb".into(), value: n("bandwidth"), gauge: true }], view: v.clone(), ..Default::default() }
            }
            "inventory" => {
                let v = Self::api(c, "CMD_API_SHOW_ALL_USERS", &[], true).await?;
                let users = v["list"].as_array().or(v.as_array()).cloned().or_else(|| v.as_object().map(|o| o.values().cloned().collect())).unwrap_or_default();
                let mut out = vec![];
                for u in users.iter().map(val_str).filter(|u| !u.is_empty()) {
                    let d = Self::api(c, "CMD_API_SHOW_USER_CONFIG", &[("user", &u)], true).await?;
                    out.push(json!({"remote_id": d["domain"], "username": u, "domain": d["domain"], "email": d["email"], "plan": d["package"], "suspended": val_str(&d["suspended"]) == "yes", "ip": d["ip"]}));
                }
                Outcome::view(json!(out))
            }
            "plans" => {
                let v = Self::api(c, "CMD_API_PACKAGES_USER", &[], true).await?;
                Outcome::view(v["list"].as_array().map(|a| json!(a)).unwrap_or(v))
            }
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}

pub struct Plesk;
impl Plesk {
    fn req(c: &Ctx, m: reqwest::Method, p: &str) -> Result<reqwest::RequestBuilder> {
        let rb = c.http()?.request(m, format!("{}/api/v2/{p}", c.base_url(8443)));
        Ok(if c.server.username.is_empty() { rb.header("X-API-Key", &c.server.secret) } else { rb.basic_auth(&c.server.username, Some(&c.server.secret)) })
    }
    async fn cli(c: &Ctx, cmd: &str, params: &[&str]) -> Result<Value> {
        let v = http::json(Self::req(c, reqwest::Method::POST, &format!("cli/{cmd}/call"))?.json(&json!({"params": params}))).await?;
        if val_str(&v["code"]) == "0" { Ok(v) } else { Err(remote(http::clip(&(val_str(&v["stderr"]) + &val_str(&v["stdout"]))))) }
    }
}
#[async_trait]
impl Module for Plesk {
    fn meta(&self) -> Meta {
        hosting_ops(Meta::new("plesk", "Plesk Obsidian", "hosting").desc("Plesk REST API v2 và XML API. Để trống tên đăng nhập nếu dùng API key.").product(vec![f("plan", "Service plan").req()]))
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        use reqwest::Method as M;
        let user = c.service.username.as_str();
        let cid = c.data("client_id");
        Ok(match op {
            "test" => Outcome::view(http::json(Self::req(c, M::GET, "server")?).await?),
            "create" => {
                let dom = need_domain(c)?;
                let (u, p) = creds(c);
                let mut data = c.service.data.clone();
                let id = if cid.is_empty() {
                    let v = http::json(Self::req(c, M::POST, "clients")?.json(&json!({"name": if c.service.client.name.is_empty() { u.clone() } else { c.service.client.name.clone() }, "login": u, "password": p, "email": c.service.client.email, "type": "customer", "external_id": format!("cmp-{}", c.service.id)}))).await?;
                    merge(&mut data, &json!({"client_id": v["id"], "username": u, "password_set": true}));
                    v["id"].clone()
                } else {
                    c.service.data["client_id"].clone()
                };
                let r = http::json(Self::req(c, M::POST, "domains")?.json(&json!({"name": dom, "hosting_type": "virtual", "hosting_settings": {"ftp_login": u, "ftp_password": p}, "owner_client": {"id": id}, "plan": {"name": c.cfg("plan")}}))).await;
                match r {
                    Ok(v) => {
                        merge(&mut data, &json!({"remote_id": v["id"]}));
                        Outcome { username: Some(u), password: Some(p), data, ..Default::default() }
                    }
                    Err(ModError::Ambiguous(e)) => return Err(ModError::Ambiguous(e)),
                    Err(e) => return Err(ModError::Partial { data, message: e.to_string() }),
                }
            }
            "suspend" => http::json(Self::req(c, M::PUT, &format!("clients/{cid}/suspend"))?).await.map(|_| Outcome::ok())?,
            "unsuspend" => http::json(Self::req(c, M::PUT, &format!("clients/{cid}/activate"))?).await.map(|_| Outcome::ok())?,
            "terminate" => http::json(Self::req(c, M::DELETE, &format!("clients/{cid}"))?).await.map(|_| Outcome::ok())?,
            "change_package" => Self::cli(c, "subscription", &["--switch-subscription", &c.service.domain, "-service-plan", &c.cfg("plan")]).await.map(|_| Outcome::ok())?,
            "change_password" => {
                let p = val_str(&a["password"]);
                http::json(Self::req(c, M::PUT, &format!("clients/{cid}"))?.json(&json!({"password": p}))).await?;
                Outcome { password: Some(p), ..Default::default() }
            }
            "sso" => {
                use base64::Engine;
                let ip = base64::engine::general_purpose::STANDARD.encode(val_str(&a["ip"]));
                let x = format!("<packet><server><create_session><login>{}</login><data><user_ip>{ip}</user_ip><source_server></source_server></data></create_session></server></packet>", xml::esc(user));
                let mut rb = c.http()?.post(format!("{}/enterprise/control/agent.php", c.base_url(8443))).header("Content-Type", "text/xml").body(x);
                rb = if c.server.username.is_empty() { rb.header("KEY", &c.server.secret) } else { rb.header("HTTP_AUTH_LOGIN", &c.server.username).header("HTTP_AUTH_PASSWD", &c.server.secret) };
                let v = xml::parse(&http::text(rb).await?).map_err(remote)?;
                let r = path(&v, "packet.server.create_session.result");
                if val_str(&r["status"]) != "ok" {
                    return Err(remote(val_str(&r["errtext"])));
                }
                Outcome::view(json!({"url": format!("{}/enterprise/rsession_init.php?PLESKSESSID={}", c.base_url(8443), val_str(&r["id"]))}))
            }
            "usage" => {
                let v = http::json(Self::req(c, M::GET, &format!("clients/{cid}/statistics"))?).await?;
                let n = |k: &str| val_str(&v[k]).parse::<f64>().unwrap_or(0.0) / 1e9;
                Outcome { usage: vec![Usage { metric: "disk_gb".into(), value: n("disk_space"), gauge: true }, Usage { metric: "bandwidth_gb".into(), value: n("traffic"), gauge: true }], view: v.clone(), ..Default::default() }
            }
            "inventory" => {
                let ds = http::json(Self::req(c, M::GET, "domains")?).await?;
                Outcome::view(json!(ds.as_array().unwrap_or(&vec![]).iter().map(|d| json!({"remote_id": d["id"], "username": d["ftp_login"], "domain": d["name"], "plan": path(d, "plan.name"), "suspended": val_str(&d["status"]) != "active" && !d["status"].is_null()})).collect::<Vec<_>>()))
            }
            "plans" => {
                let v = Self::cli(c, "service_plan", &["--list"]).await?;
                Outcome::view(json!(val_str(&v["stdout"]).lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>()))
            }
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}
