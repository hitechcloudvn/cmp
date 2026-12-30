//! Kết nối khai báo bằng JSON: mỗi thao tác là một chuỗi bước HTTP có khuôn mẫu `{{...}}`.
//! Xem docs/connector-sdk.md.
use crate::{cfg_err, http, merge, path, registrar::*, remote, val_str, Ctx, Meta, ModError, Module, Outcome, Result, Usage};
use async_trait::async_trait;
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub sdk: u32,
    pub meta: Meta,
    pub base_url: String,
    #[serde(default)]
    pub default_port: Option<u16>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Trộn vào query của mọi bước.
    #[serde(default)]
    pub query: BTreeMap<String, String>,
    #[serde(default)]
    pub form: BTreeMap<String, String>,
    #[serde(default)]
    pub success: Vec<Check>,
    /// Đường dẫn tới thông điệp lỗi trong phản hồi.
    #[serde(default)]
    pub error_path: Vec<String>,
    /// json | xml | text
    #[serde(default)]
    pub format: Option<String>,
    pub ops: BTreeMap<String, Vec<Step>>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub path: String,
    #[serde(default)]
    pub equals: Option<Value>,
    #[serde(default)]
    pub not_equals: Option<Value>,
    #[serde(default)]
    pub exists: Option<bool>,
}
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub query: BTreeMap<String, String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub json: Value,
    #[serde(default)]
    pub form: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
    /// Bỏ qua bước khi khuôn mẫu này ra rỗng.
    #[serde(default)]
    pub when: Option<String>,
    #[serde(default)]
    pub success: Option<Vec<Check>>,
    /// Lưu giá trị phản hồi vào biến `vars.*` cho các bước sau.
    #[serde(default)]
    pub capture: BTreeMap<String, String>,
    /// Lặp lại tới khi điều kiện đúng (tối đa 5 phút).
    #[serde(default)]
    pub until: Option<Check>,
    /// Coi 404 là thành công (dùng cho xoá).
    #[serde(default)]
    pub ignore_not_found: bool,
    #[serde(default)]
    pub result: Option<ResultMap>,
}
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ResultMap {
    #[serde(default)]
    pub data: BTreeMap<String, String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub ips: Vec<String>,
    #[serde(default)]
    pub power: Option<String>,
    #[serde(default)]
    pub view: Value,
    #[serde(default)]
    pub usage: Vec<UsageMap>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsageMap {
    pub metric: String,
    pub value: String,
    #[serde(default)]
    pub scale: Option<f64>,
}

pub struct Connector {
    pub manifest: Manifest,
}
impl Connector {
    pub fn parse(s: &str) -> std::result::Result<Self, String> {
        let mut m: Manifest = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if m.sdk != 1 {
            return Err(format!("sdk {} chưa được hỗ trợ", m.sdk));
        }
        m.meta.source = "declarative".into();
        if m.meta.stage.is_empty() {
            m.meta.stage = "beta".into();
        }
        m.meta.ops = m.ops.keys().cloned().collect();
        if let Some(b) = m.meta.client_ops.iter().find(|o| !m.ops.contains_key(*o)) {
            return Err(format!("client_ops có `{b}` nhưng không có trong ops"));
        }
        Ok(Connector { manifest: m })
    }
    pub fn meta(&self) -> &Meta {
        &self.manifest.meta
    }

    async fn run(&self, ctx: &Ctx, op: &str, scope: Value) -> Result<Outcome> {
        let m = &self.manifest;
        let steps = m.ops.get(op).ok_or_else(|| ModError::Unsupported(op.into()))?;
        let mut scope = scope;
        merge(
            &mut scope,
            &json!({
                "server": {"hostname": ctx.server.hostname, "port": ctx.server.port.or(m.default_port), "username": ctx.server.username, "secret": ctx.server.secret, "config": ctx.server.config},
                "service": {"id": ctx.service.id, "name": ctx.service.name, "domain": ctx.service.domain, "hostname": ctx.hostname(), "username": ctx.service.username, "password": ctx.service.password,
                    "ssh_keys": ctx.service.ssh_keys, "ip": ctx.service.ips.first().map(|i| i.address.clone())},
                "config": ctx.service.config, "data": ctx.service.data, "client": ctx.service.client, "vars": {}
            }),
        );
        let cl = ctx.http()?;
        let base = render(&m.base_url, &scope)?;
        let base = base.trim_end_matches('/').to_string();
        let mut out = Outcome::ok();
        let mut did_write = false;
        for st in steps {
            if let Some(w) = &st.when {
                if render(w, &scope)?.is_empty() {
                    continue;
                }
            }
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(300);
            let resp = loop {
                let r = self.step(&cl, &base, st, &scope).await;
                let v = match r {
                    Ok(v) => v,
                    Err(ModError::NotFound(_)) if st.ignore_not_found => Value::Null,
                    // Đã có bước ghi thành công trước đó: báo Partial để không tạo trùng.
                    Err(e) if did_write && !out.data.is_null() => return Err(ModError::Partial { data: out.data, message: e.to_string() }),
                    Err(ModError::Connect(s)) if did_write => return Err(ModError::Ambiguous(s)),
                    Err(e) => return Err(e),
                };
                match &st.until {
                    Some(c) if !c.ok(&v) => {
                        if tokio::time::Instant::now() > deadline {
                            return Err(ModError::Partial { data: out.data, message: "quá 5 phút chưa sẵn sàng".into() });
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                    }
                    _ => break v,
                }
            };
            if !st.method.is_empty() && st.method != "GET" {
                did_write = true;
            }
            scope["response"] = resp;
            for (k, p) in &st.capture {
                scope["vars"][k] = path(&scope["response"], p).clone();
            }
            if let Some(r) = &st.result {
                let mut data = Map::new();
                for (k, t) in &r.data {
                    data.insert(k.clone(), render_value(&Value::String(t.clone()), &scope)?);
                }
                merge(&mut out.data, &Value::Object(data));
                let opt = |t: &Option<String>| -> Result<Option<String>> { Ok(t.as_ref().map(|t| render(t, &scope)).transpose()?.filter(|s| !s.is_empty())) };
                out.username = opt(&r.username)?.or(out.username);
                out.password = opt(&r.password)?.or(out.password);
                out.power = opt(&r.power)?.or(out.power);
                for t in &r.ips {
                    let ip = render(t, &scope)?;
                    if ip.parse::<std::net::IpAddr>().is_ok() && ip != "0.0.0.0" {
                        out.ips.push(ip);
                    }
                }
                if !r.view.is_null() {
                    out.view = render_value(&r.view, &scope)?;
                }
                for u in &r.usage {
                    if let Ok(v) = render(&u.value, &scope)?.parse::<f64>() {
                        out.usage.push(Usage { metric: u.metric.clone(), value: v * u.scale.unwrap_or(1.0), gauge: true });
                    }
                }
            }
        }
        Ok(out)
    }

    async fn step(&self, cl: &reqwest::Client, base: &str, st: &Step, scope: &Value) -> Result<Value> {
        let m = &self.manifest;
        let method = if st.method.is_empty() { "GET" } else { &st.method };
        let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| cfg_err(e.to_string()))?;
        let url = format!("{base}{}", render_with(&st.path, scope, &urlenc)?);
        let all = |a: &BTreeMap<String, String>, b: &BTreeMap<String, String>| -> Result<Vec<(String, String)>> {
            a.iter().chain(b).map(|(k, v)| Ok((k.clone(), render(v, scope)?))).filter(|r| !matches!(r, Ok((_, v)) if v.is_empty())).collect()
        };
        let mut rb = cl.request(method, url).query(&all(&m.query, &st.query)?);
        for (k, v) in all(&m.headers, &st.headers)? {
            rb = rb.header(k, v);
        }
        if !st.json.is_null() {
            rb = rb.json(&prune(render_value(&st.json, scope)?));
        } else if let Some(b) = &st.body {
            rb = rb.body(render_with(b, scope, &crate::xml::esc)?);
        } else if !st.form.is_empty() || !m.form.is_empty() {
            rb = rb.form(&all(&m.form, &st.form)?);
        }
        let (code, body) = http::text_any(rb).await?;
        let v = match m.format.as_deref().unwrap_or("json") {
            "xml" => crate::xml::parse(&body).unwrap_or(Value::Null),
            "text" => Value::String(body.clone()),
            _ => serde_json::from_str(&body).unwrap_or(Value::Null),
        };
        if !code.is_success() {
            return Err(http::http_err(code, &self.message(&v).unwrap_or(body), &Value::Null));
        }
        for c in st.success.as_ref().unwrap_or(&m.success) {
            if !c.ok(&v) {
                return Err(remote(self.message(&v).unwrap_or_else(|| http::clip(&body))));
            }
        }
        Ok(v)
    }
    fn message(&self, v: &Value) -> Option<String> {
        self.manifest.error_path.iter().map(|p| val_str(path(v, p))).find(|s| !s.is_empty()).map(|s| http::clip(&s))
    }
}
impl Check {
    fn ok(&self, v: &Value) -> bool {
        let x = path(v, &self.path);
        let same = |e: &Value| val_str(x) == val_str(e);
        self.equals.as_ref().is_none_or(same) && !self.not_equals.as_ref().is_some_and(same) && self.exists.is_none_or(|e| !x.is_null() == e)
    }
}
pub(crate) fn urlenc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")
}
pub fn render(t: &str, scope: &Value) -> Result<String> {
    render_with(t, scope, &|s| s.to_string())
}
/// `{{a.b|c.d|'mặc định'}}` lấy giá trị đầu tiên khác rỗng. Bộ lọc: `{{a:base64}}`, `md5`, `lower`, `int`, `sld`, `tld`, `join`.
pub(crate) fn render_with(t: &str, scope: &Value, enc: &dyn Fn(&str) -> String) -> Result<String> {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let end = rest[i..].find("}}").ok_or_else(|| cfg_err(format!("khuôn mẫu hở: {t}")))? + i;
        out.push_str(&enc(&val_str(&eval(&rest[i + 2..end], scope)?)));
        rest = &rest[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}
fn eval(e: &str, scope: &Value) -> Result<Value> {
    let (expr, filter) = match e.rsplit_once(':') {
        Some((a, f)) if !f.contains('\'') => (a, f.trim()),
        _ => (e, ""),
    };
    let mut v = Value::Null;
    for alt in expr.split('|') {
        let a = alt.trim();
        v = if a.len() >= 2 && a.starts_with('\'') && a.ends_with('\'') {
            Value::String(a[1..a.len() - 1].into())
        } else if a == "now" {
            json!(chrono::Utc::now().timestamp())
        } else if a == "now_iso" {
            json!(chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string())
        } else {
            path(scope, a).clone()
        };
        if !val_str(&v).is_empty() {
            break;
        }
    }
    let s = val_str(&v);
    Ok(match filter {
        "" => v,
        "base64" => json!(base64::engine::general_purpose::STANDARD.encode(s)),
        "md5" => {
            use md5::Digest;
            json!(hex::encode(md5::Md5::digest(s.as_bytes())))
        }
        "lower" => json!(s.to_lowercase()),
        "upper" => json!(s.to_uppercase()),
        "form" => json!(url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>()),
        "b64url" => json!(base64::engine::general_purpose::STANDARD.encode(s).replace('+', "-").replace('/', "_")),
        "num" => serde_json::from_str::<serde_json::Number>(&s).map(Value::Number).unwrap_or(Value::Null),
        "isonum" => json!(ISO.iter().find(|x| x.0 == s).map(|x| x.1).unwrap_or("")),
        "isoalpha" => json!(ISO.iter().find(|x| x.1.trim_start_matches('0') == s.trim_start_matches('0')).map(|x| x.0).unwrap_or("")),
        "flag" => json!(if matches!(s.as_str(), "true" | "1") { "1" } else { "0" }),
        "json" => json!(serde_json::to_string(&v).unwrap_or_default()),
        "str" => json!(s),
        "nocomma" => json!(s.replace(',', "")),
        "noquery" => json!(s.split('?').next().unwrap_or("")),
        "urlsafe" => json!(s.replace('+', "-").replace('/', "_").trim_end_matches('=')),
        // Ghép mọi trường theo thứ tự tên, bỏ chính trường chữ ký.
        "kv" => json!(pairs(&v, "signature", "")),
        "pw" => json!(pairs(&v, "sig", "=")),
        "alnum" => json!(s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>()),
        // Địa chỉ theo cách Buckaroo ký: bỏ giao thức, mã hoá, chữ thường.
        "bkurl" => json!(urlenc(s.trim_start_matches("https://")).to_lowercase()),
        // CyberSource: chuỗi ký dựng từ `signed_field_names`. Trống nếu thiếu trường bắt buộc, để trường không ký không bao giờ được tin.
        "signed" => {
            let names: Vec<String> = val_str(&v["signed_field_names"]).split(',').map(String::from).collect();
            let must = ["signed_field_names", "decision", "req_reference_number", "auth_amount", "req_currency", "transaction_id"];
            json!(if must.iter().all(|m| names.iter().any(|n| n == m)) { names.iter().map(|n| format!("{n}={}", val_str(&v[n]))).collect::<Vec<_>>().join(",") } else { String::new() })
        }
        // Độ dài đứng trước giá trị (2Checkout).
        "len" => json!(format!("{}{s}", s.len())),
        // Phần thân nằm trước chữ ký (PayFast).
        "unsigned" => json!(s.split("&signature=").next().unwrap_or("")),
        "int" => s.parse::<f64>().ok().map(|n| json!(n as i64)).unwrap_or(Value::Null),
        "bool" => json!(matches!(s.as_str(), "true" | "1" | "yes" | "on")),
        "sld" => json!(split_domain(&s).0),
        "tld" => json!(split_domain(&s).1),
        "join" => json!(v.as_array().map(|a| a.iter().map(val_str).collect::<Vec<_>>().join(",")).unwrap_or(s)),
        x => return Err(cfg_err(format!("không có bộ lọc `{x}`"))),
    })
}
fn pairs(v: &Value, skip: &str, eq: &str) -> String {
    let m: BTreeMap<_, _> = v.as_object().into_iter().flatten().filter(|(k, _)| *k != skip).collect();
    m.iter().map(|(k, x)| format!("{k}{eq}{}", val_str(x))).collect()
}
const ISO: &[(&str, &str)] = &[("AED", "784"), ("ARS", "032"), ("AUD", "036"), ("BGN", "975"), ("BRL", "986"), ("CAD", "124"), ("CHF", "756"), ("CLP", "152"), ("CNY", "156"), ("COP", "170"), ("CZK", "203"), ("DKK", "208"), ("EUR", "978"), ("GBP", "826"), ("HKD", "344"), ("HUF", "348"), ("IDR", "360"), ("ILS", "376"), ("INR", "356"), ("ISK", "352"), ("JPY", "392"), ("KRW", "410"), ("KWD", "414"), ("MAD", "504"), ("MXN", "484"), ("MYR", "458"), ("NOK", "578"), ("NZD", "554"), ("PEN", "604"), ("PHP", "608"), ("PLN", "985"), ("RON", "946"), ("RUB", "643"), ("SAR", "682"), ("SEK", "752"), ("SGD", "702"), ("THB", "764"), ("TRY", "949"), ("TWD", "901"), ("UAH", "980"), ("USD", "840"), ("UYU", "858"), ("VND", "704"), ("ZAR", "710")];
/// Chuỗi chỉ gồm đúng một `{{..}}` giữ nguyên kiểu của giá trị.
pub(crate) fn render_value(v: &Value, scope: &Value) -> Result<Value> {
    Ok(match v {
        Value::String(s) => {
            let t = s.trim();
            if t.starts_with("{{") && t.ends_with("}}") && t.matches("{{").count() == 1 { eval(&t[2..t.len() - 2], scope)? } else { Value::String(render(s, scope)?) }
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| render_value(x, scope)).collect::<Result<_>>()?),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| Ok((k.clone(), render_value(x, scope)?))).collect::<Result<_>>()?),
        o => o.clone(),
    })
}
pub(crate) fn prune(v: Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(o.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k, prune(v))).collect()),
        Value::Array(a) => Value::Array(a.into_iter().filter(|v| !v.is_null()).map(prune).collect()),
        o => o,
    }
}

#[async_trait]
impl Module for Connector {
    fn meta(&self) -> Meta {
        self.manifest.meta.clone()
    }
    async fn call(&self, ctx: &Ctx, op: &str, args: &Value) -> Result<Outcome> {
        if op == "create" && !ctx.data("remote_id").is_empty() {
            return Ok(Outcome::ok()); // đã tạo ở lần chạy trước
        }
        self.run(ctx, op, json!({"args": args})).await
    }
}

#[async_trait]
impl Registrar for Connector {
    fn meta(&self) -> Meta {
        self.manifest.meta.clone()
    }
    async fn call(&self, r: &RegistrarCtx, d: &DomainCtx, op: &str, args: &Value) -> Result<DomainOutcome> {
        let ctx = Ctx {
            server: crate::ServerCtx { hostname: r.hostname.clone(), username: r.username.clone(), secret: r.secret.clone(), verify_tls: true, config: r.config.clone(), ..Default::default() },
            ..Default::default()
        };
        let ns: Map<String, Value> = d.nameservers.iter().enumerate().map(|(i, n)| (format!("ns{}", i + 1), json!(n))).collect();
        let mut dom = json!({"name": d.name, "years": d.years, "privacy": d.privacy, "epp": d.epp, "nameservers": d.nameservers, "data": d.data, "contact": d.contact, "expires_at": d.expires_at.map(|t| t.to_rfc3339())});
        merge(&mut dom, &Value::Object(ns));
        let o = self.run(&ctx, op, json!({"args": args, "domain": dom})).await?;
        let v = &o.view;
        let s = |k: &str| Some(val_str(&v[k])).filter(|s| !s.is_empty());
        Ok(DomainOutcome {
            data: o.data,
            expires_at: s("expires_at").and_then(|s| parse_time(&s)),
            status: s("status"),
            epp: s("epp"),
            nameservers: v["nameservers"].as_array().map(|a| a.iter().map(val_str).filter(|s| !s.is_empty()).collect()),
            locked: s("locked").map(|s| matches!(s.to_lowercase().as_str(), "true" | "1" | "locked")),
            available: s("available").map(|s| matches!(s.to_lowercase().as_str(), "true" | "1" | "available")),
            view: o.view,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates() {
        let s = json!({"a":{"n":5,"d":"shop.com.vn","l":["x","y"]}});
        assert_eq!(render("v={{a.n}} {{a.zz|'df'}}", &s).unwrap(), "v=5 df");
        assert_eq!(render("{{a.d:sld}}/{{a.d:tld}}/{{a.l:join}}", &s).unwrap(), "shop/com.vn/x,y");
        assert_eq!(render_value(&json!("{{a.n}}"), &s).unwrap(), json!(5));
        assert!(render("{{a", &s).is_err());
        assert_eq!(render_with("{{a.p|'a/../b'}}", &s, &urlenc).unwrap(), "a%2F..%2Fb");
    }
}
