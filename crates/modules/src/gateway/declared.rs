//! Cổng thanh toán khai báo bằng JSON (`connectors/gateways/*.json`). Xem docs/gateway-sdk.md.
//! Hai cách duy nhất để ghi nhận tiền: `query` hỏi lại cổng bằng khoá của ta, hoặc `callback` có chữ ký đúng.
use super::*;
use crate::declarative::{prune, render, render_value, render_with, urlenc};
use crate::{merge, Field};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub sdk: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub docs: String,
    /// Trống = cổng nhận nhiều loại tiền, tự cổng kiểm tra.
    #[serde(default)]
    pub currencies: Vec<String>,
    pub fields: Vec<Field>,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub sandbox_base: String,
    /// Tên miền trang thanh toán khi khác `base`, dùng qua `{{page}}`.
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub sandbox_page: String,
    /// Tính sau `start`, trước khi dựng `redirect`/`post`/`qr`.
    #[serde(default)]
    pub sign: Vec<Sign>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub basic: Option<String>,
    /// Ép số chữ số thập phân khi đổi sang đơn vị nhỏ nhất (vài cổng luôn nhân 100).
    #[serde(default)]
    pub exponent: Option<u32>,
    #[serde(default)]
    pub start: Vec<Step>,
    #[serde(default)]
    pub redirect: Option<String>,
    /// Trình duyệt gửi biểu mẫu POST tới cổng.
    #[serde(default)]
    pub post: Option<Post>,
    /// Chuỗi QR hiện tại chỗ.
    #[serde(default)]
    pub qr: Option<String>,
    #[serde(default)]
    pub external_id: Option<String>,
    #[serde(default)]
    pub query: Vec<Step>,
    #[serde(default)]
    pub paid: Option<PaidMap>,
    #[serde(default)]
    pub callback: Option<Callback>,
    #[serde(default)]
    pub refund: Vec<Step>,
    #[serde(default)]
    pub refund_id: Option<String>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Post {
    pub action: String,
    pub fields: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(default)]
    pub method: String,
    /// Đường dẫn nối vào `base`, hoặc địa chỉ https đầy đủ.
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
    /// Tính trước khi dựng thân, kết quả vào `vars.*`.
    #[serde(default)]
    pub sign: Vec<Sign>,
    /// Tính sau khi dựng thân (`{{body}}`), dùng cho header.
    #[serde(default)]
    pub sign_body: Vec<Sign>,
    #[serde(default)]
    pub capture: BTreeMap<String, String>,
    /// json (mặc định) | form | text
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub ignore_errors: bool,
    #[serde(default)]
    pub when: Vec<Cond>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sign {
    #[serde(rename = "as")]
    pub name: String,
    pub alg: String,
    #[serde(default)]
    pub key: String,
    /// base64 | hex: khoá đang ở dạng mã hoá này.
    #[serde(default)]
    pub key_enc: String,
    #[serde(default)]
    pub data: String,
    /// hex (mặc định) | HEX | base64 | hexb64
    #[serde(default)]
    pub enc: String,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cond {
    pub value: String,
    /// Một trong các giá trị (cũng là khuôn mẫu).
    #[serde(default, rename = "in")]
    pub one_of: Vec<String>,
    #[serde(default)]
    pub not_in: Vec<String>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaidMap {
    pub when: Vec<Cond>,
    pub amount: String,
    /// Số tiền ở đơn vị nhỏ nhất (xu).
    #[serde(default)]
    pub minor: bool,
    pub currency: String,
    pub reference: String,
    /// Mã đơn cổng trả về; nếu khai báo thì phải khớp mã của ta.
    #[serde(default)]
    pub code: Option<String>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Callback {
    /// Trường chứa dữ liệu gói: `{"from": "{{hook.any.data}}", "as": "json64|form64|ccav"}`, mở ra vào `hook.data`.
    #[serde(default)]
    pub unpack: Option<Unpack>,
    #[serde(default)]
    pub sign: Vec<Sign>,
    /// Chữ ký tính được phải bằng giá trị cổng gửi.
    pub equals: String,
    pub expect: String,
    pub paid: PaidMap,
    #[serde(default)]
    pub reply: Option<String>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unpack {
    pub from: String,
    #[serde(rename = "as")]
    pub kind: String,
    #[serde(default)]
    pub key: String,
}

pub struct Declared {
    pub m: Manifest,
}
fn exponent(cur: &str) -> u32 {
    match cur {
        "VND" | "JPY" | "KRW" | "CLP" | "UGX" | "XAF" | "XOF" | "XPF" | "PYG" | "RWF" | "KMF" | "GNF" | "DJF" | "BIF" | "VUV" => 0,
        "KWD" | "BHD" | "OMR" | "JOD" | "TND" | "IQD" | "LYD" => 3,
        _ => 2,
    }
}
fn hmac_with(alg: &str, key: &[u8], d: &[u8]) -> Option<Vec<u8>> {
    macro_rules! h { ($t:ty) => {{ let mut m = Hmac::<$t>::new_from_slice(key).ok()?; m.update(d); m.finalize().into_bytes().to_vec() }}; }
    Some(match alg {
        "hmac-md5" => h!(md5::Md5),
        "hmac-sha1" => h!(sha1::Sha1),
        "hmac-sha256" => h!(Sha256),
        "hmac-sha384" => h!(sha2::Sha384),
        "hmac-sha512" => h!(Sha512),
        _ => return None,
    })
}
fn rsa_sign(pem: &str, d: &[u8]) -> Result<Vec<u8>> {
    let b: String = pem.lines().filter(|l| !l.contains("-----")).collect::<String>().split_whitespace().collect();
    let der = B64.decode(b).map_err(|_| cfg_err("khoá riêng RSA không đọc được"))?;
    let k = ring::signature::RsaKeyPair::from_pkcs8(&der).or_else(|_| ring::signature::RsaKeyPair::from_der(&der)).map_err(|e| cfg_err(format!("khoá riêng RSA: {e}")))?;
    let mut o = vec![0; k.public().modulus_len()];
    k.sign(&ring::signature::RSA_PKCS1_SHA256, &ring::rand::SystemRandom::new(), d, &mut o).map_err(|_| cfg_err("không ký được bằng khoá RSA"))?;
    Ok(o)
}
const CCAV_IV: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
/// CCAvenue: AES-128-CBC, khoá là MD5 của working key.
fn ccav(key: &str, d: &[u8], enc: bool) -> Result<Vec<u8>> {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
    use md5::Digest;
    let k = md5::Md5::digest(key.as_bytes());
    if enc { Ok(cbc::Encryptor::<aes::Aes128>::new(&k, &CCAV_IV.into()).encrypt_padded_vec_mut::<Pkcs7>(d)) } else { cbc::Decryptor::<aes::Aes128>::new(&k, &CCAV_IV.into()).decrypt_padded_vec_mut::<Pkcs7>(d).map_err(|_| bad_sig()) }
}
/// Paytm: AES-128-CBC của sha256(dữ liệu|muối)+muối. Muối cố định theo nội dung để ký lại ra cùng kết quả.
fn paytm(key: &str, d: &str) -> Result<Vec<u8>> {
    use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
    let salt = &hex::encode(hmac_with("hmac-sha256", key.as_bytes(), d.as_bytes()).unwrap())[..4];
    let t = format!("{}{salt}", hex::encode(<Sha256 as md5::Digest>::digest(format!("{d}|{salt}"))));
    Ok(cbc::Encryptor::<aes::Aes128>::new_from_slices(key.as_bytes(), b"@@@@&&&&####$$$$").map_err(|_| cfg_err("merchant key phải dài 16 ký tự"))?.encrypt_padded_vec_mut::<Pkcs7>(t.as_bytes()))
}
/// Redsys HMAC_SHA256_V1: khoá phái sinh bằng 3DES-CBC của mã đơn. `key` = "<khoá base64>|<mã đơn>".
fn redsys(key: &str, d: &[u8]) -> Result<Vec<u8>> {
    use des::cipher::{block_padding::NoPadding, BlockEncryptMut, KeyIvInit};
    let (k, order) = key.rsplit_once('|').ok_or_else(|| cfg_err("redsys: thiếu mã đơn"))?;
    let k = B64.decode(k).map_err(|_| cfg_err("khoá Redsys phải là base64"))?;
    let mut o = order.as_bytes().to_vec();
    o.resize(o.len().div_ceil(8) * 8, 0);
    let dk = cbc::Encryptor::<des::TdesEde3>::new_from_slices(&k, &[0u8; 8]).map_err(|_| cfg_err("khoá Redsys sai độ dài"))?.encrypt_padded_vec_mut::<NoPadding>(&o);
    Ok(hmac_with("hmac-sha256", &dk, d).unwrap())
}
fn sign(s: &Sign, scope: &Value) -> Result<String> {
    use md5::Digest;
    let (key, data) = (render(&s.key, scope)?, render(&s.data, scope)?);
    let d = data.as_bytes();
    if s.alg == "plain" { return Ok(data); }
    if s.alg != "plain" && s.alg.contains('-') && key.is_empty() { return Err(cfg_err("thiếu khoá ký")); }
    let kb = match s.key_enc.as_str() { "base64" => B64.decode(&key).map_err(|_| cfg_err("khoá phải là base64"))?, "hex" => hex::decode(&key).map_err(|_| cfg_err("khoá phải là hex"))?, _ => key.clone().into_bytes() };
    let out = match s.alg.as_str() {
        "md5" => md5::Md5::digest(d).to_vec(),
        "sha1" => sha1::Sha1::digest(d).to_vec(),
        "sha256" => Sha256::digest(d).to_vec(),
        "sha384" => sha2::Sha384::digest(d).to_vec(),
        "sha512" => Sha512::digest(d).to_vec(),
        "rsa-sha256" => rsa_sign(&key, d)?,
        "ccav-aes" => ccav(&key, d, true)?,
        "paytm" => paytm(&key, &data)?,
        "redsys-v1" => redsys(&key, d)?,
        a => hmac_with(a, &kb, d).ok_or_else(|| cfg_err(format!("không có thuật toán `{a}`")))?,
    };
    Ok(match s.enc.as_str() { "" => hex::encode(out), "HEX" => hex::encode_upper(out), "base64" => B64.encode(out), "hexb64" => B64.encode(hex::encode(out)), e => return Err(cfg_err(format!("không có kiểu mã `{e}`"))) })
}
impl Cond {
    fn ok(&self, scope: &Value) -> Result<bool> { 
        let v = render(&self.value, scope)?;
        let has = |l: &[String]| -> Result<bool> { for x in l { if render(x, scope)? == v { return Ok(true); } } Ok(false) };
        Ok((self.one_of.is_empty() || has(&self.one_of)?) && !has(&self.not_in)?)
    }
}
fn form_json(s: &str) -> Value { Value::Object(url::form_urlencoded::parse(s.as_bytes()).into_owned().map(|(k, v)| (k, json!(v))).collect()) }

impl Declared {
    pub fn parse(s: &str) -> std::result::Result<Self, String> {
        let m: Manifest = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if m.sdk != 1 { return Err(format!("sdk {} chưa được hỗ trợ", m.sdk)); }
        if m.paid.is_some() == m.query.is_empty() { return Err("`query` và `paid` phải đi cùng nhau".into()); }
        if m.paid.is_none() && m.callback.is_none() { return Err("cần `query` hoặc `callback` để xác nhận tiền".into()); }
        if m.paid.iter().chain(m.callback.iter().map(|c| &c.paid)).any(|p| p.when.is_empty() || p.when.iter().any(|w| w.one_of.is_empty() && w.not_in.is_empty())) { return Err("`paid.when` không được trống".into()); }
        if m.callback.as_ref().is_some_and(|c| c.sign.is_empty() || c.paid.code.is_none()) { return Err("`callback` cần `sign` và `paid.code`".into()); }
        if [&m.redirect, &m.qr].iter().filter(|x| x.is_some()).count() + m.post.is_some() as usize != 1 { return Err("cần đúng một trong `redirect`, `post`, `qr`".into()); }
        Ok(Declared { m })
    }
    fn scope(&self, cfg: &Value, c: Option<&Charge>, ext: &str) -> Value {
        let mut cfg = cfg.clone();
        for f in &self.m.fields { if !f.default.is_null() && val_str(&cfg[&f.key]).is_empty() { cfg[&f.key] = f.default.clone(); } }
        let ch = c.map(|c| {
            let e = self.m.exponent.unwrap_or(exponent(&c.currency));
            let mut fixed = c.amount;
            fixed.rescale(2);
            json!({"code": c.code, "num": c.num, "amount": c.amount.normalize().to_string(), "fixed": fixed.to_string(), "minor": (c.amount * Decimal::from(10u64.pow(e))).round().to_i64(), "currency": c.currency, "description": c.description, "return_url": c.return_url, "cancel_url": c.cancel_url, "notify_url": c.notify_url, "back_url": format!("{}&back=1", c.notify_url), "order": format!("{:010}", c.num), "email": c.email, "ip": if c.ip.is_empty() { "127.0.0.1" } else { &c.ip }})
        });
        let now = chrono::Utc::now();
        let sb = cfg["sandbox"] == json!(true);
        let pick = |live: &str, test: &str| if sb && !test.is_empty() { test.to_string() } else { live.to_string() };
        let base = render(&pick(&self.m.base, &self.m.sandbox_base), &json!({"cfg": cfg})).unwrap_or_default();
        json!({"base": base.trim_end_matches('/'), "page": pick(&self.m.page, &self.m.sandbox_page), "expires": now.timestamp() + 86400, "cfg": cfg, "charge": ch, "external_id": ext, "vars": {}, "nonce": uuid::Uuid::new_v4().to_string(), "ts": now.timestamp(), "ms": now.timestamp_millis(), "utc": now.format("%Y-%m-%d %H:%M:%S").to_string(), "iso": now.format("%Y-%m-%dT%H:%M:%SZ").to_string(), "stamp": now.format("%Y%m%d%H%M%S").to_string(), "cn": (now + chrono::Duration::hours(8)).format("%Y-%m-%d %H:%M:%S").to_string()})
    }
    fn hook_scope(scope: &mut Value, h: &Hook) {
        let q = json!(h.query);
        let j = h.json().unwrap_or(Value::Null);
        let f = if j.is_null() { form_json(&h.body) } else { Value::Null };
        let mut any = q.clone();
        merge(&mut any, &f);
        merge(&mut any, &j);
        let flat: serde_json::Map<String, Value> = any.as_object().into_iter().flatten().map(|(k, v)| (k.replace('.', "_"), v.clone())).collect();
        scope["hook"] = json!({"flat": flat, "headers": h.headers, "query": q, "form": f, "json": j, "any": any, "body": h.body});
    }
    async fn steps(&self, steps: &[Step], scope: &mut Value) -> Result<()> {
        static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        // Không tự đi theo chuyển hướng: khoá không bị gửi sang tên miền khác và vài cổng trả dữ liệu ngay ở mã 302.
        let cl = C.get_or_init(|| reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(std::time::Duration::from_secs(30)).build().unwrap());
        let base = val_str(&scope["base"]);
        for st in steps {
            if !st.when.iter().map(|c| c.ok(scope)).collect::<Result<Vec<_>>>()?.iter().all(|x| *x) { continue; }
            for s in &st.sign { scope["vars"][&s.name] = json!(sign(s, scope)?); }
            let p = render_with(&st.path, scope, &|s| if s.starts_with("https://") { s.to_string() } else { urlenc(s) })?;
            let url = if p.starts_with("https://") { p.clone() } else { format!("{}{p}", base.trim_end_matches('/')) };
            if !url.starts_with("https://") { return Err(cfg_err("địa chỉ cổng phải là https")); }
            let kv = |m: &BTreeMap<String, String>| -> Result<Vec<(String, String)>> { m.iter().map(|(k, v)| Ok((k.clone(), render(v, scope)?))).filter(|r| !matches!(r, Ok((_, v)) if v.is_empty())).collect() };
            let (body, ct) = if !st.json.is_null() { (prune(render_value(&st.json, scope)?).to_string(), "application/json") } else if let Some(b) = &st.body { (render(b, scope)?, "application/x-www-form-urlencoded") } else if !st.form.is_empty() { (url::form_urlencoded::Serializer::new(String::new()).extend_pairs(kv(&st.form)?).finish(), "application/x-www-form-urlencoded") } else { (String::new(), "") };
            scope["body"] = json!(body);
            scope["url"] = json!(url);
            for s in &st.sign_body { scope["vars"][&s.name] = json!(sign(s, scope)?); }
            let kv = |m: &BTreeMap<String, String>| -> Result<Vec<(String, String)>> { m.iter().map(|(k, v)| Ok((k.clone(), render(v, scope)?))).filter(|r| !matches!(r, Ok((_, v)) if v.is_empty())).collect() };
            let mt = reqwest::Method::from_bytes(if st.method.is_empty() { b"GET" } else { st.method.as_bytes() }).map_err(|e| cfg_err(e.to_string()))?;
            let mut hs: BTreeMap<String, String> = kv(&self.m.headers)?.into_iter().collect();
            hs.extend(kv(&st.headers)?);
            #[cfg(test)]
            let url = { let u = url::Url::parse(&url).unwrap(); format!("{}{}", val_str(&scope["cfg"]["_mock"]), &u[url::Position::BeforePath..]) };
            let mut rb = cl.request(mt, &url).query(&kv(&st.query)?).header("accept", hs.remove("accept").unwrap_or("application/json".into())).header("user-agent", "HiTechCloud-CMP");
            if !ct.is_empty() { rb = rb.header("content-type", hs.remove("content-type").unwrap_or(ct.into())).body(body); }
            for (k, v) in hs { rb = rb.header(k, v); }
            if let Some(b) = &self.m.basic { let b = render(b, scope)?; let (u, p) = b.split_once(':').unwrap_or((&b, "")); rb = rb.basic_auth(u, Some(p)); }
            let res = http::text_any(rb).await;
            let (code, t) = match res { Ok(x) => x, Err(_) if st.ignore_errors => continue, Err(e) => return Err(e) };
            let t = t.trim_start_matches('\u{feff}');
            if !(code.is_success() || code.is_redirection()) {
                if st.ignore_errors { continue; }
                return Err(http::http_err(code, &http::clip(t), &Value::Null));
            }
            scope["response"] = match st.format.as_deref().unwrap_or("json") { "form" => form_json(t),
                // CCAvenue trả `status=0&enc_response=<hex>`, giải mã ra JSON.
                "ccav" => { let f = form_json(t); serde_json::from_slice(&ccav(&val_str(&scope["cfg"]["working_key"]), &hex::decode(val_str(&f["enc_response"]).trim()).map_err(|_| remote("CCAvenue: phản hồi lạ"))?, false)?).map_err(|_| remote("CCAvenue: phản hồi lạ"))? } "text" => json!(t.trim()), _ => serde_json::from_str(t).map_err(|_| remote(format!("cổng trả dữ liệu lạ: {}", http::clip(t))))? };
            for (k, p) in &st.capture { let v = render_value(&json!(p), scope)?; scope["vars"][k] = v; }
        }
        Ok(())
    }
    fn paid(&self, m: &PaidMap, scope: &Value, c: Option<&Charge>) -> Result<Option<Paid>> {
        for w in &m.when { if !w.ok(scope)? { return Ok(None); } }
        let cur = render(&m.currency, scope)?.to_uppercase();
        let mut amount = dec(&json!(render(&m.amount, scope)?));
        if m.minor { amount /= Decimal::from(10u64.pow(self.m.exponent.unwrap_or(exponent(&cur)))); }
        let reference = render(&m.reference, scope)?;
        if amount <= Decimal::ZERO || cur.len() != 3 || reference.is_empty() { return Err(remote("cổng báo đã trả nhưng thiếu số tiền, tiền tệ hoặc mã giao dịch")); }
        let code = match (&m.code, c) {
            (Some(t), Some(c)) => { let v = render(t, scope)?; if v != c.code && v != format!("num:{}", c.num) { return Err(remote("mã đơn cổng trả về không khớp")); } c.code.clone() }
            (Some(t), None) => render(t, scope)?,
            (None, Some(c)) => c.code.clone(),
            (None, None) => return Err(remote("không xác định được khoản trả")),
        };
        Ok(Some(Paid { code, reference, amount, currency: cur, fee: Decimal::ZERO }))
    }
}
#[async_trait]
impl Gateway for Declared {
    fn meta(&self) -> Meta {
        let mut m = Meta::new(&self.m.id, &self.m.name, "gateway").desc(&self.m.description).server(self.m.fields.clone());
        m.source = "declarative".into();
        m
    }
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started> {
        if !self.m.currencies.is_empty() && !self.m.currencies.contains(&c.currency) { return Err(cfg_err(format!("{} chỉ nhận {}", self.m.name, self.m.currencies.join(", ")))); }
        for f in self.m.fields.iter().filter(|f| f.required) { need(cfg, &f.key)?; }
        let mut s = self.scope(cfg, Some(c), "");
        self.steps(&self.m.start, &mut s).await?;
        for x in &self.m.sign { s["vars"][&x.name] = json!(sign(x, &s)?); }
        let ext = match &self.m.external_id { Some(t) => render(t, &s)?, None => c.code.clone() };
        if ext.is_empty() { return Err(remote("cổng không trả mã giao dịch")); }
        s["external_id"] = json!(ext);
        let https = |u: String| if u.starts_with("https://") { Ok(u) } else { Err(remote("cổng không trả trang thanh toán hợp lệ")) };
        let mut o = Started { external_id: Some(ext), ..Default::default() };
        if let Some(r) = &self.m.redirect { o.redirect = Some(https(render(r, &s)?)?); }
        if let Some(q) = &self.m.qr { let q = render(q, &s)?; if q.is_empty() { return Err(remote("cổng không trả mã QR")); } o.instructions = json!({"type": "qr", "payload": q, "amount": c.amount, "currency": c.currency}); }
        if let Some(p) = &self.m.post { o.instructions = json!({"type": "form", "action": https(render(&p.action, &s)?)?, "fields": render_value(&json!(p.fields), &s)?}); }
        Ok(o)
    }
    async fn webhook(&self, cfg: &Value, h: &Hook) -> Result<HookResult> { self.notify(cfg, h, None).await }
    async fn notify(&self, cfg: &Value, h: &Hook, about: Option<(&Charge, &str)>) -> Result<HookResult> {
        let mut s = self.scope(cfg, about.map(|a| a.0), about.map(|a| a.1).unwrap_or(""));
        Self::hook_scope(&mut s, h);
        let Some(cb) = &self.m.callback else {
            // Webhook không ký: chỉ là lời nhắc đi hỏi lại cổng.
            let (c, _) = about.ok_or_else(|| remote("webhook không cho biết khoản trả nào"))?;
            self.steps(&self.m.query, &mut s).await?;
            return Ok(HookResult { paid: self.paid(self.m.paid.as_ref().unwrap(), &s, Some(c))?.into_iter().collect(), reply: Value::Null });
        };
        if let Some(u) = &cb.unpack {
            let raw = render(&u.from, &s)?;
            let un = |t: &str| B64.decode(t.replace('-', "+").replace('_', "/")).ok().and_then(|b| String::from_utf8(b).ok()).ok_or_else(bad_sig);
            s["hook"]["data"] = match u.kind.as_str() {
                "json64" => serde_json::from_str(&un(&raw)?).map_err(|_| bad_sig())?,
                "form64" => form_json(&un(&raw)?),
                "ccav" => form_json(&String::from_utf8_lossy(&ccav(&render(&u.key, &s)?, &hex::decode(&raw).map_err(|_| bad_sig())?, false)?)),
                k => return Err(cfg_err(format!("không có kiểu gói `{k}`"))),
            };
        }
        for x in &cb.sign { s["vars"][&x.name] = json!(sign(x, &s)?); }
        if !same(&render(&cb.expect, &s)?, &render(&cb.equals, &s)?) { return Err(bad_sig()); }
        let paid = self.paid(&cb.paid, &s, about.map(|a| a.0))?;
        Ok(HookResult { paid: paid.into_iter().collect(), reply: cb.reply.as_ref().map(|r| render(r, &s)).transpose()?.map(Value::String).unwrap_or(Value::Null) })
    }
    async fn query(&self, cfg: &Value, ext: &str, c: &Charge) -> Result<Option<Paid>> {
        let Some(m) = &self.m.paid else { return Err(ModError::Unsupported("query".into())) };
        let mut s = self.scope(cfg, Some(c), ext);
        self.steps(&self.m.query, &mut s).await?;
        self.paid(m, &s, Some(c))
    }
    async fn refund(&self, cfg: &Value, reference: &str, amount: Decimal, currency: &str, idem: &str) -> Result<String> {
        if self.m.refund.is_empty() { return Err(ModError::Unsupported("refund".into())); }
        let mut s = self.scope(cfg, Some(&Charge { code: idem.into(), amount, currency: currency.into(), ..Default::default() }), "");
        s["reference"] = json!(reference);
        self.steps(&self.m.refund, &mut s).await?;
        Ok(self.m.refund_id.as_ref().map(|t| render(t, &s)).transpose()?.filter(|x| !x.is_empty()).unwrap_or(idem.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn load(id: &str) -> Declared {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../connectors/gateways/{id}.json"));
        Declared::parse(&std::fs::read_to_string(p).unwrap()).unwrap_or_else(|e| panic!("{id}: {e}"))
    }
    fn ids() -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../connectors/gateways")).unwrap().map(|e| e.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }
    fn charge(cur: &str) -> Charge {
        Charge { code: "HTPABCDEG2345".into(), num: 42, amount: Decimal::new(12500, 2), currency: cur.into(), description: "Thanh toan HD-1".into(), return_url: "https://p.example/invoices/1?paid=HTPABCDEG2345".into(), cancel_url: "https://p.example/invoices/1".into(), notify_url: "https://api.example/api/webhooks/pay/x?cmp=HTPABCDEG2345".into(), email: "a@example.com".into(), ip: "203.0.113.5".into() }
    }
    /// Khoá RSA chỉ dùng trong kiểm thử, sinh tại chỗ bằng openssl.
    fn rsa() -> String {
        static K: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        K.get_or_init(|| String::from_utf8(std::process::Command::new("openssl").args(["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048"]).output().unwrap().stdout).unwrap()).clone()
    }
    fn cfg(d: &Declared, mock: &str) -> Value {
        let mut c = json!({"_mock": mock});
        for f in &d.m.fields {
            c[&f.key] = match (f.key.as_str(), f.kind.as_str()) {
                (_, "bool") => json!(false),
                ("private_key", _) if matches!(d.m.id.as_str(), "alipay" | "wechat_pay") => json!(rsa()),
                ("key", _) if d.m.id == "redsys" => json!("sq7HjrUOBfKmC576ILgskD5srU870gJ7"),
                ("merchant_key", _) if d.m.id == "paytm" => json!("0123456789abcdef"),
                ("merchant_id" | "pos_id", _) if d.m.id == "przelewy24" => json!("1234"),
                _ if !f.default.is_null() => f.default.clone(),
                (k, _) => json!(format!("test-{k}")),
            };
        }
        c
    }
    async fn mock(body: Value) -> (String, std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>) {
        let log = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let l = log.clone();
        let app = axum::Router::new().fallback(move |r: axum::extract::Request| {
            let (l, b) = (l.clone(), body.clone());
            async move {
                let u = format!("{} {}", r.method(), r.uri());
                let t = String::from_utf8_lossy(&axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap()).into_owned();
                l.lock().unwrap().push((u, t));
                axum::Json(b)
            }
        });
        let s = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = format!("http://{}", s.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(s, app).await.unwrap() });
        (a, log)
    }
    fn run_sign(alg: &str, key: &str, data: &str, enc: &str) -> String {
        sign(&Sign { name: "x".into(), alg: alg.into(), key: key.into(), key_enc: String::new(), data: data.into(), enc: enc.into() }, &json!({})).unwrap()
    }
    /// Véc-tơ mẫu lấy từ tài liệu của chính từng cổng.
    #[test]
    fn published_vectors() {
        assert_eq!(run_sign("hmac-sha256", "secret_wordbuylink", "3USD1018934560002108Software117digital", ""), "c2225743f22e3b698b2f31052e35ec7602b787c804eaac1e0cd127a9a06b5762", "2Checkout");
        // Chuỗi hex in trong tài liệu Peach (311ed8e1…) không khớp đoạn mã Python đặt ngay cạnh nó; giá trị dưới đây là kết quả chạy đoạn mã đó.
        assert_eq!(run_sign("hmac-sha256", "3fcd7cf22f55119eadbe02d14de18c0c", "amount2authentication.entityId8ac7a4ca68c22c4d0168c2caab2e0025currencyZARdefaultPaymentMethodCARDmerchantTransactionIdTest1234nonceJHGJSGHDSKJHGJDHGJHpaymentTypeDBshopperResultUrlhttps://example.com/example-webhook", ""), "fc1273384a7806c00a6e0512e902be4ed2181af8b72030653310dfc385d1eab4", "Peach");
        let d = load("paynow_pl");
        let s = json!({"cfg": {"api_key": "97a55694-5478-43b5-b406-fb49ebfdd2b5", "signature_key": "b305b996-bca5-4404-a0b7-2ccea3d2b64b"}, "vars": {"k": "d243fdb3-c287-484a-bb9c-58536f2794c1"}, "body": ""});
        assert_eq!(sign(&d.m.query[0].sign_body[0], &s).unwrap(), "fXwLZRwo0WiGll90PPl5oULX9VKA0gpFA/3+E+NRp5E=", "Paynow");
    }
    /// Mọi manifest chạy được từ đầu tới cuối mà không vướng khuôn mẫu, bộ lọc hay khoá sai, và không bao giờ báo đã trả khi cổng trả rỗng.
    #[tokio::test]
    async fn every_gateway_renders() {
        let (url, log) = mock(json!({})).await;
        for id in ids() {
            let d = load(&id);
            assert_eq!(d.m.id, id);
            assert!(d.m.docs.starts_with("https://"), "{id}: thiếu tài liệu");
            let c = cfg(&d, &url);
            let ch = charge(d.m.currencies.first().map(String::as_str).unwrap_or("EUR"));
            let hook = Hook { headers: BTreeMap::new(), query: [("cmp".to_string(), ch.code.clone())].into(), body: "a=1".into() };
            for r in [d.start(&c, &ch).await.map(|_| ()), d.query(&c, "EXT1", &ch).await.map(|p| assert!(p.is_none(), "{id}")), d.notify(&c, &hook, Some((&ch, "EXT1"))).await.map(|r| assert!(r.paid.is_empty(), "{id}")), d.refund(&c, "REF1", ch.amount, &ch.currency, "idem1").await.map(|_| ())] {
                if let Err(ModError::Config(e)) = r { panic!("{id}: {e}"); }
            }
        }
        for (u, b) in log.lock().unwrap().iter() { assert!(!u.contains("{{") && !b.contains("{{"), "{u} {b}"); }
        assert!(ids().len() >= 70);
    }
    #[tokio::test]
    async fn forged_callbacks_are_refused() {
        for id in ids() {
            let d = load(&id);
            let Some(cb) = &d.m.callback else { continue };
            let c = cfg(&d, "http://127.0.0.1:1");
            let ch = charge("EUR");
            for sig in ["", "x", "0000"] {
                let hook = Hook { headers: BTreeMap::new(), query: [("sig".to_string(), sig.to_string()), ("ss1".into(), sig.into())].into(), body: format!("signature={sig}&md5sig={sig}&V2_HASH={sig}&SHA1HASH={sig}&Signature={sig}&LMI_HASH={sig}&SignatureValue={sig}&data=e30%3D&Ds_MerchantParameters=e30%3D&Ds_Signature={sig}&signed_field_names=") };
                assert!(d.notify(&c, &hook, Some((&ch, "E"))).await.is_err(), "{id} nhận chữ ký giả `{sig}` ({})", cb.equals);
            }
        }
    }
    #[tokio::test]
    async fn query_checks_code_and_amount() {
        let d = load("mollie");
        let ch = charge("EUR");
        let ok = json!({"id": "tr_1", "status": "paid", "amount": {"value": "125.00", "currency": "EUR"}, "metadata": {"code": ch.code}, "_links": {"checkout": {"href": "https://pay.example/x"}}});
        let (u, log) = mock(ok.clone()).await;
        let st = d.start(&cfg(&d, &u), &ch).await.unwrap();
        assert_eq!((st.redirect.as_deref(), st.external_id.as_deref()), (Some("https://pay.example/x"), Some("tr_1")));
        let sent: Value = serde_json::from_str(&log.lock().unwrap()[0].1).unwrap();
        assert_eq!(sent["amount"], json!({"currency": "EUR", "value": "125.00"}));
        let p = d.query(&cfg(&d, &u), "tr_1", &ch).await.unwrap().unwrap();
        assert_eq!((p.code.as_str(), p.amount, p.reference.as_str()), (ch.code.as_str(), Decimal::from(125), "tr_1"));
        let mut other = ok;
        other["metadata"]["code"] = json!("HTPZZZZZ22222");
        let (u, _) = mock(other).await;
        assert!(d.query(&cfg(&d, &u), "tr_1", &ch).await.is_err());
        // Đơn vị nhỏ nhất: JPY không nhân 100.
        let mut j = charge("JPY");
        j.amount = Decimal::from(500);
        let d = load("razorpay");
        let (u, log) = mock(json!({"id": "pl", "short_url": "https://r.example", "status": "paid", "amount_paid": 500, "currency": "JPY", "payments": [{"payment_id": "pay_1"}], "reference_id": j.code})).await;
        d.start(&cfg(&d, &u), &j).await.unwrap();
        assert!(log.lock().unwrap()[0].1.contains("\"amount\":500"));
        assert_eq!(d.query(&cfg(&d, &u), "pl", &j).await.unwrap().unwrap().amount, Decimal::from(500));
    }
    #[tokio::test]
    async fn signed_callbacks_are_accepted() {
        let ch = charge("EUR");
        // Redsys: tiền theo xu, tiền tệ dạng số ISO, mã đơn là số thứ tự khoản trả.
        let d = load("redsys");
        let c = cfg(&d, "");
        let data = B64.encode(json!({"Ds_Order": "0000000042", "Ds_Amount": "12500", "Ds_Currency": "978", "Ds_Response": "0000", "Ds_MerchantCode": "test-fuc", "Ds_AuthorisationCode": "99"}).to_string());
        let s = run_sign("redsys-v1", "sq7HjrUOBfKmC576ILgskD5srU870gJ7|0000000042", &data, "base64").replace('+', "-").replace('/', "_");
        let body = url::form_urlencoded::Serializer::new(String::new()).append_pair("Ds_MerchantParameters", &data).append_pair("Ds_Signature", &s).finish();
        let h = Hook { headers: BTreeMap::new(), query: BTreeMap::new(), body };
        let p = d.notify(&c, &h, Some((&ch, ""))).await.unwrap().paid.remove(0);
        assert_eq!((p.amount, p.currency.as_str(), p.code.as_str()), (Decimal::from(125), "EUR", ch.code.as_str()));
        assert_eq!(d.notify(&c, &h, None).await.unwrap().paid[0].code, "num:42");
        // PayFast: chữ ký phủ toàn bộ thân.
        let d = load("payfast");
        let c = cfg(&d, "");
        let base = "m_payment_id=HTPABCDEG2345&pf_payment_id=77&payment_status=COMPLETE&amount_gross=125.00&merchant_id=test-merchant_id";
        let sig = run_sign("md5", "", &format!("{base}&passphrase=test-passphrase"), "");
        let z = charge("ZAR");
        let hk = |b: &str| Hook { headers: BTreeMap::new(), query: BTreeMap::new(), body: format!("{b}&signature={sig}") };
        assert_eq!(d.notify(&c, &hk(base), Some((&z, ""))).await.unwrap().paid[0].amount, Decimal::from(125));
        assert!(d.notify(&c, &hk(&base.replace("125.00", "1.00")), Some((&z, ""))).await.is_err());
        // CyberSource: trường quan trọng không nằm trong danh sách ký thì không được tin.
        let d = load("cybersource");
        let c = cfg(&d, "");
        let run = |names: &str| {
            let f: BTreeMap<&str, &str> = [("signed_field_names", names), ("decision", "ACCEPT"), ("req_reference_number", "HTPABCDEG2345"), ("auth_amount", "125.00"), ("req_currency", "EUR"), ("transaction_id", "9")].into();
            let plain = names.split(',').map(|n| format!("{n}={}", f[n])).collect::<Vec<_>>().join(",");
            let s = run_sign("hmac-sha256", "test-secret_key", &plain, "base64");
            Hook { headers: BTreeMap::new(), query: BTreeMap::new(), body: url::form_urlencoded::Serializer::new(String::new()).extend_pairs(&f).append_pair("signature", &s).finish() }
        };
        assert_eq!(d.notify(&c, &run("signed_field_names,decision,req_reference_number,auth_amount,req_currency,transaction_id"), Some((&ch, ""))).await.unwrap().paid.len(), 1);
        assert!(d.notify(&c, &run("signed_field_names,decision"), Some((&ch, ""))).await.is_err());
    }
    #[test]
    fn ciphers_roundtrip() {
        let e = ccav("key", b"order_id=1&amount=2", true).unwrap();
        assert_eq!(ccav("key", &e, false).unwrap(), b"order_id=1&amount=2");
        assert!(ccav("other", &e, false).is_err());
        use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
        let p = cbc::Decryptor::<aes::Aes128>::new_from_slices(b"0123456789abcdef", b"@@@@&&&&####$$$$").unwrap().decrypt_padded_vec_mut::<Pkcs7>(&paytm("0123456789abcdef", "{}").unwrap()).unwrap();
        let (h, salt) = p.split_at(64);
        assert_eq!(hex::encode(<Sha256 as md5::Digest>::digest(format!("{{}}|{}", String::from_utf8_lossy(salt)))).as_bytes(), h);
    }
}
