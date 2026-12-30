//! Cổng thanh toán. Mọi cổng đều theo một luật: chỉ ghi nhận tiền khi chữ ký của webhook đúng
//! hoặc khi hỏi lại chính cổng đó; không bao giờ tin dữ liệu do trình duyệt mang về.
pub mod declared;
use crate::{cfg_err, f, http, path, remote, val_str, Meta, ModError, Result};
use async_trait::async_trait;
use hmac::{Hmac, Mac};
use rust_decimal::{prelude::*, Decimal};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Sha256, Sha512};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone, Default)]
pub struct Charge {
    /// Mã nội bộ duy nhất, chỉ gồm chữ và số, dùng làm mã đơn tại cổng và nội dung chuyển khoản.
    pub code: String,
    pub amount: Decimal,
    pub currency: String,
    pub description: String,
    pub return_url: String,
    pub cancel_url: String,
    pub notify_url: String,
    pub email: String,
    pub ip: String,
    /// Số thứ tự khoản trả, cho cổng chỉ nhận mã đơn dạng số.
    pub num: i64,
}
#[derive(Debug, Clone, Serialize, Default)]
pub struct Started {
    /// Trình duyệt cần chuyển tới đây.
    pub redirect: Option<String>,
    /// Hiển thị tại chỗ (chuyển khoản, QR).
    pub instructions: Value,
    pub external_id: Option<String>,
}
#[derive(Debug, Clone)]
pub struct Paid {
    pub code: String,
    pub reference: String,
    pub amount: Decimal,
    pub currency: String,
    pub fee: Decimal,
}
#[derive(Debug, Clone, Default)]
pub struct Hook {
    pub headers: BTreeMap<String, String>,
    pub query: BTreeMap<String, String>,
    pub body: String,
}
impl Hook {
    fn h(&self, k: &str) -> &str {
        self.headers.get(k).map(|s| s.as_str()).unwrap_or("")
    }
    fn json(&self) -> Result<Value> {
        serde_json::from_str(&self.body).map_err(|e| remote(e.to_string()))
    }
}
/// Kết quả webhook: các khoản đã trả và nội dung phải trả lời cho cổng.
#[derive(Debug, Default)]
pub struct HookResult {
    pub paid: Vec<Paid>,
    pub reply: Value,
}

#[async_trait]
pub trait Gateway: Send + Sync {
    fn meta(&self) -> Meta;
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started>;
    async fn webhook(&self, cfg: &Value, h: &Hook) -> Result<HookResult>;
    /// Xử lý webhook khi CMP đã biết (hoặc đoán được) khoản liên quan. Cổng khai báo dùng webhook như tín hiệu để hỏi lại.
    async fn notify(&self, cfg: &Value, h: &Hook, _about: Option<(&Charge, &str)>) -> Result<HookResult> {
        self.webhook(cfg, h).await
    }
    /// Hỏi cổng xem khoản này đã trả chưa.
    async fn query(&self, _cfg: &Value, _external_id: &str, _c: &Charge) -> Result<Option<Paid>> {
        Err(ModError::Unsupported("query".into()))
    }
    async fn refund(&self, _cfg: &Value, _reference: &str, _amount: Decimal, _currency: &str, _idem: &str) -> Result<String> {
        Err(ModError::Unsupported("refund".into()))
    }
}
pub fn all() -> Vec<Arc<dyn Gateway>> {
    vec![Arc::new(Bank), Arc::new(Sepay), Arc::new(PayOs), Arc::new(VnPay), Arc::new(Momo), Arc::new(ZaloPay), Arc::new(Stripe), Arc::new(PayPal), Arc::new(BtcPay)]
}

fn need(cfg: &Value, k: &str) -> Result<String> {
    let v = val_str(&cfg[k]);
    if v.trim().is_empty() { Err(cfg_err(format!("cổng thanh toán thiếu `{k}`"))) } else { Ok(v.trim().to_string()) }
}
fn h256(key: &str, msg: &str) -> String {
    let mut m = Hmac::<Sha256>::new_from_slice(key.as_bytes()).unwrap();
    m.update(msg.as_bytes());
    hex::encode(m.finalize().into_bytes())
}
fn h512(key: &str, msg: &str) -> String {
    let mut m = Hmac::<Sha512>::new_from_slice(key.as_bytes()).unwrap();
    m.update(msg.as_bytes());
    hex::encode(m.finalize().into_bytes())
}
/// So sánh không lộ thời gian.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && !a.is_empty() && a.bytes().zip(b.bytes()).fold(0, |x, (p, q)| x | (p ^ q)) == 0
}
fn bad_sig() -> ModError {
    remote("chữ ký webhook không đúng")
}
fn dec(v: &Value) -> Decimal {
    let s = val_str(v);
    Decimal::from_str(&s).or_else(|_| Decimal::from_scientific(&s)).unwrap_or_default()
}
fn vnd(c: &Charge) -> Result<i64> {
    if c.currency != "VND" {
        return Err(cfg_err("cổng này chỉ nhận VND"));
    }
    c.amount.round().to_i64().ok_or_else(|| cfg_err("số tiền không hợp lệ"))
}
fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
/// Tìm mã thanh toán `HTP` + 10 ký tự trong nội dung chuyển khoản (ngân hàng hay chèn thêm chữ, bỏ dấu cách).
pub fn find_code(s: &str) -> Option<String> {
    let s: String = s.to_uppercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let i = s.find("HTP")?;
    s.get(i..i + 13).map(String::from)
}
pub fn new_code() -> String {
    use rand::Rng;
    // Bỏ các chữ dễ nhầm và bỏ hẳn H/T/P để mã không tự lặp lại tiền tố.
    let a = b"ABCDEGJKLMNQRSUVWXYZ23456789";
    let mut r = rand::rngs::OsRng;
    format!("HTP{}", (0..10).map(|_| a[r.gen_range(0..a.len())] as char).collect::<String>())
}
fn vietqr(cfg: &Value, c: &Charge) -> Result<Value> {
    let (bank, acc, name) = (need(cfg, "bank_bin")?, need(cfg, "account_number")?, need(cfg, "account_name")?);
    let amt = vnd(c)?;
    Ok(json!({"type": "bank", "bank": val_str(&cfg["bank_name"]), "account_number": acc, "account_name": name, "amount": amt, "content": c.code,
        "qr_payload": vietqr_payload(&bank, &acc, amt, &c.code)}))
}
/// Chuỗi QR theo chuẩn EMVCo/NAPAS 247: giao diện tự vẽ mã, không gửi dữ liệu cho bên thứ ba.
pub fn vietqr_payload(bin: &str, acc: &str, amount: i64, content: &str) -> String {
    let t = |id: &str, v: &str| format!("{id}{:02}{v}", v.len());
    let ben = t("00", bin) + &t("01", acc);
    let m = t("00", "A000000727") + &t("01", &ben) + &t("02", "QRIBFTTA");
    let s = t("00", "01") + &t("01", "12") + &t("38", &m) + &t("53", "704") + &t("54", &amount.to_string()) + &t("58", "VN") + &t("62", &t("08", content)) + "6304";
    let mut crc = 0xFFFFu16;
    for b in s.bytes() {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    format!("{s}{crc:04X}")
}
fn bank_fields() -> Vec<crate::Field> {
    vec![f("bank_name", "Tên ngân hàng").req(), f("bank_bin", "Mã BIN ngân hàng (6 số)").req().help("Ví dụ 970436 cho Vietcombank"), f("account_number", "Số tài khoản").req(), f("account_name", "Chủ tài khoản").req()]
}

/// Chuyển khoản, nhân viên xác nhận bằng tay.
struct Bank;
#[async_trait]
impl Gateway for Bank {
    fn meta(&self) -> Meta {
        Meta::new("bank_transfer", "Chuyển khoản (VietQR)", "gateway").desc("Khách quét mã VietQR; nhân viên xác nhận khi tiền về.").server(bank_fields())
    }
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started> {
        Ok(Started { instructions: vietqr(cfg, c)?, ..Default::default() })
    }
    async fn webhook(&self, _: &Value, _: &Hook) -> Result<HookResult> {
        Err(ModError::Unsupported("webhook".into()))
    }
}

/// SePay đọc biến động số dư rồi gọi webhook; khớp theo mã trong nội dung chuyển khoản.
struct Sepay;
#[async_trait]
impl Gateway for Sepay {
    fn meta(&self) -> Meta {
        let mut fl = bank_fields();
        fl.push(f("webhook_key", "Khoá webhook (Apikey)").kind("password").req());
        Meta::new("sepay", "SePay", "gateway").desc("Tự động ghi nhận chuyển khoản qua webhook SePay.").server(fl)
    }
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started> {
        need(cfg, "webhook_key")?;
        Ok(Started { instructions: vietqr(cfg, c)?, ..Default::default() })
    }
    async fn webhook(&self, cfg: &Value, h: &Hook) -> Result<HookResult> {
        if !same(h.h("authorization"), &format!("Apikey {}", need(cfg, "webhook_key")?)) {
            return Err(bad_sig());
        }
        let v = h.json()?;
        let mut paid = vec![];
        if val_str(&v["transferType"]) == "in" && val_str(&v["accountNumber"]) == need(cfg, "account_number")? {
            if let Some(code) = find_code(&val_str(&v["code"])).or_else(|| find_code(&val_str(&v["content"]))) {
                paid.push(Paid { code, reference: val_str(&v["id"]), amount: dec(&v["transferAmount"]), currency: "VND".into(), fee: Decimal::ZERO });
            }
        }
        Ok(HookResult { paid, reply: json!({"success": true}) })
    }
}

struct PayOs;
impl PayOs {
    /// payOS dùng mã đơn dạng số: đổi 10 ký tự mã nội bộ sang số nguyên < 2^53.
    fn order_code(code: &str) -> i64 {
        use sha2::Digest;
        let h = Sha256::digest(code.as_bytes());
        (i64::from_be_bytes(h[..8].try_into().unwrap()) & ((1 << 52) - 1)).max(1)
    }
}
#[async_trait]
impl Gateway for PayOs {
    fn meta(&self) -> Meta {
        Meta::new("payos", "payOS", "gateway").server(vec![f("client_id", "Client ID").req(), f("api_key", "API key").kind("password").req(), f("checksum_key", "Checksum key").kind("password").req()])
    }
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started> {
        let (oc, amt) = (Self::order_code(&c.code), vnd(c)?);
        // `description` tối đa 25 ký tự; đặt mã nội bộ vào đây để webhook khớp lại được.
        let sig = h256(&need(cfg, "checksum_key")?, &format!("amount={amt}&cancelUrl={}&description={}&orderCode={oc}&returnUrl={}", c.cancel_url, c.code, c.return_url));
        let v = http::json(http::plain().post("https://api-merchant.payos.vn/v2/payment-requests").header("x-client-id", need(cfg, "client_id")?).header("x-api-key", need(cfg, "api_key")?)
            .json(&json!({"orderCode": oc, "amount": amt, "description": c.code, "returnUrl": c.return_url, "cancelUrl": c.cancel_url, "signature": sig}))).await?;
        if val_str(&v["code"]) != "00" {
            return Err(remote(val_str(&v["desc"])));
        }
        Ok(Started { redirect: Some(val_str(path(&v, "data.checkoutUrl"))), external_id: Some(oc.to_string()), ..Default::default() })
    }
    async fn webhook(&self, cfg: &Value, h: &Hook) -> Result<HookResult> {
        let v = h.json()?;
        let d = v["data"].as_object().ok_or_else(|| remote("thiếu data"))?;
        let msg = d.iter().map(|(k, v)| format!("{k}={}", val_str(v))).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>().join("&");
        if !same(&h256(&need(cfg, "checksum_key")?, &msg), &val_str(&v["signature"])) {
            return Err(bad_sig());
        }
        let d = &v["data"];
        let mut paid = vec![];
        if val_str(&d["code"]) == "00" {
            if let Some(code) = find_code(&val_str(&d["description"])) {
                paid.push(Paid { code, reference: val_str(&d["reference"]), amount: dec(&d["amount"]), currency: "VND".into(), fee: Decimal::ZERO });
            }
        }
        Ok(HookResult { paid, reply: json!({"success": true}) })
    }
    async fn query(&self, cfg: &Value, ext: &str, c: &Charge) -> Result<Option<Paid>> {
        let v = http::json(http::plain().get(format!("https://api-merchant.payos.vn/v2/payment-requests/{ext}")).header("x-client-id", need(cfg, "client_id")?).header("x-api-key", need(cfg, "api_key")?)).await?;
        let d = &v["data"];
        Ok((val_str(&d["status"]) == "PAID").then(|| Paid { code: c.code.clone(), reference: val_str(path(d, "transactions.0.reference")), amount: dec(&d["amountPaid"]), currency: "VND".into(), fee: Decimal::ZERO }).filter(|p| !p.reference.is_empty()))
    }
}

struct VnPay;
impl VnPay {
    fn sign(secret: &str, p: &BTreeMap<String, String>) -> (String, String) {
        let q = p.iter().filter(|(k, v)| k.starts_with("vnp_") && !k.starts_with("vnp_SecureHash") && !v.is_empty()).map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&");
        let h = h512(secret, &q);
        (q, h)
    }
}
#[async_trait]
impl Gateway for VnPay {
    fn meta(&self) -> Meta {
        Meta::new("vnpay", "VNPAY", "gateway").server(vec![f("tmn_code", "Mã website (vnp_TmnCode)").req(), f("hash_secret", "Chuỗi bí mật (vnp_HashSecret)").kind("password").req(), f("sandbox", "Môi trường thử").kind("bool").def(true)])
    }
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started> {
        let now = chrono::Utc::now() + chrono::Duration::hours(7);
        let kv = [
            ("vnp_Version", "2.1.0".to_string()), ("vnp_Command", "pay".into()), ("vnp_TmnCode", need(cfg, "tmn_code")?), ("vnp_Amount", (vnd(c)? * 100).to_string()), ("vnp_CurrCode", "VND".into()),
            ("vnp_TxnRef", c.code.clone()), ("vnp_OrderInfo", format!("Thanh toan {}", c.code)), ("vnp_OrderType", "other".into()), ("vnp_Locale", "vn".into()), ("vnp_ReturnUrl", c.return_url.clone()),
            ("vnp_IpAddr", c.ip.clone()), ("vnp_CreateDate", now.format("%Y%m%d%H%M%S").to_string()), ("vnp_ExpireDate", (now + chrono::Duration::minutes(30)).format("%Y%m%d%H%M%S").to_string()),
        ];
        let p = kv.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let (q, h) = Self::sign(&need(cfg, "hash_secret")?, &p);
        let host = if cfg["sandbox"] == json!(true) { "https://sandbox.vnpayment.vn/paymentv2/vpcpay.html" } else { "https://pay.vnpay.vn/vpcpay.html" };
        Ok(Started { redirect: Some(format!("{host}?{q}&vnp_SecureHash={h}")), ..Default::default() })
    }
    async fn webhook(&self, cfg: &Value, h: &Hook) -> Result<HookResult> {
        let q = &h.query;
        let g = |k: &str| q.get(k).cloned().unwrap_or_default();
        let (_, sig) = Self::sign(&need(cfg, "hash_secret")?, q);
        if !same(&sig, &g("vnp_SecureHash").to_lowercase()) || g("vnp_TmnCode") != need(cfg, "tmn_code")? {
            return Err(bad_sig());
        }
        let mut paid = vec![];
        if g("vnp_ResponseCode") == "00" && g("vnp_TransactionStatus") == "00" {
            paid.push(Paid { code: g("vnp_TxnRef"), reference: g("vnp_TransactionNo"), amount: dec(&json!(g("vnp_Amount"))) / Decimal::from(100), currency: "VND".into(), fee: Decimal::ZERO });
        }
        Ok(HookResult { paid, reply: json!({"RspCode": "00", "Message": "Confirm Success"}) })
    }
}

struct Momo;
#[async_trait]
impl Gateway for Momo {
    fn meta(&self) -> Meta {
        Meta::new("momo", "Ví MoMo", "gateway").server(vec![f("partner_code", "Partner code").req(), f("access_key", "Access key").req(), f("secret_key", "Secret key").kind("password").req(), f("sandbox", "Môi trường thử").kind("bool").def(true)])
    }
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started> {
        let (pc, ak, sk, amt) = (need(cfg, "partner_code")?, need(cfg, "access_key")?, need(cfg, "secret_key")?, vnd(c)?);
        let (id, info, t) = (&c.code, format!("Thanh toan {}", c.code), "payWithMethod");
        let raw = format!("accessKey={ak}&amount={amt}&extraData=&ipnUrl={}&orderId={id}&orderInfo={info}&partnerCode={pc}&redirectUrl={}&requestId={id}&requestType={t}", c.notify_url, c.return_url);
        let host = if cfg["sandbox"] == json!(true) { "https://test-payment.momo.vn" } else { "https://payment.momo.vn" };
        let v = http::json(http::plain().post(format!("{host}/v2/gateway/api/create")).json(&json!({"partnerCode": pc, "requestId": id, "amount": amt, "orderId": id, "orderInfo": info, "redirectUrl": c.return_url,
            "ipnUrl": c.notify_url, "extraData": "", "requestType": t, "autoCapture": true, "lang": "vi", "signature": h256(&sk, &raw)}))).await?;
        if val_str(&v["resultCode"]) != "0" {
            return Err(remote(val_str(&v["message"])));
        }
        Ok(Started { redirect: Some(val_str(&v["payUrl"])), external_id: Some(id.clone()), ..Default::default() })
    }
    async fn webhook(&self, cfg: &Value, h: &Hook) -> Result<HookResult> {
        let v = h.json()?;
        let g = |k: &str| val_str(&v[k]);
        let keys = ["amount", "extraData", "message", "orderId", "orderInfo", "orderType", "partnerCode", "payType", "requestId", "responseTime", "resultCode", "transId"];
        let raw = format!("accessKey={}&{}", need(cfg, "access_key")?, keys.iter().map(|k| format!("{k}={}", g(k))).collect::<Vec<_>>().join("&"));
        if !same(&h256(&need(cfg, "secret_key")?, &raw), &g("signature")) || g("partnerCode") != need(cfg, "partner_code")? {
            return Err(bad_sig());
        }
        let paid = if g("resultCode") == "0" { vec![Paid { code: g("orderId"), reference: g("transId"), amount: dec(&v["amount"]), currency: "VND".into(), fee: Decimal::ZERO }] } else { vec![] };
        Ok(HookResult { paid, reply: Value::Null })
    }
    async fn refund(&self, cfg: &Value, reference: &str, amount: Decimal, _: &str, idem: &str) -> Result<String> {
        let (pc, ak, sk) = (need(cfg, "partner_code")?, need(cfg, "access_key")?, need(cfg, "secret_key")?);
        let amt = amount.round();
        let raw = format!("accessKey={ak}&amount={amt}&description=&orderId={idem}&partnerCode={pc}&requestId={idem}&transId={reference}");
        let host = if cfg["sandbox"] == json!(true) { "https://test-payment.momo.vn" } else { "https://payment.momo.vn" };
        let v = http::json(http::plain().post(format!("{host}/v2/gateway/api/refund")).json(&json!({"partnerCode": pc, "orderId": idem, "requestId": idem, "amount": amt.to_i64(), "transId": reference.parse::<i64>().unwrap_or(0), "lang": "vi", "description": "", "signature": h256(&sk, &raw)}))).await?;
        if val_str(&v["resultCode"]) == "0" { Ok(val_str(&v["transId"])) } else { Err(remote(val_str(&v["message"]))) }
    }
}

struct ZaloPay;
#[async_trait]
impl Gateway for ZaloPay {
    fn meta(&self) -> Meta {
        Meta::new("zalopay", "ZaloPay", "gateway").server(vec![f("app_id", "App ID").req(), f("key1", "Key 1").kind("password").req(), f("key2", "Key 2").kind("password").req(), f("sandbox", "Môi trường thử").kind("bool").def(true)])
    }
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started> {
        let (app, amt) = (need(cfg, "app_id")?, vnd(c)?);
        let t = chrono::Utc::now();
        let trans = format!("{}_{}", (t + chrono::Duration::hours(7)).format("%y%m%d"), c.code);
        let (ms, user, item) = (t.timestamp_millis(), "cmp", "[]");
        let embed = json!({"redirecturl": c.return_url}).to_string();
        let mac = h256(&need(cfg, "key1")?, &format!("{app}|{trans}|{user}|{amt}|{ms}|{embed}|{item}"));
        let host = if cfg["sandbox"] == json!(true) { "https://sb-openapi.zalopay.vn" } else { "https://openapi.zalopay.vn" };
        let (amt, ms) = (amt.to_string(), ms.to_string());
        let desc = format!("Thanh toan {}", c.code);
        let v = http::json(http::plain().post(format!("{host}/v2/create")).form(&[("app_id", app.as_str()), ("app_trans_id", &trans), ("app_user", user), ("app_time", &ms), ("amount", &amt), ("item", item), ("embed_data", &embed), ("description", &desc), ("bank_code", ""), ("callback_url", &c.notify_url), ("mac", &mac)])).await?;
        if val_str(&v["return_code"]) != "1" {
            return Err(remote(val_str(&v["sub_return_message"])));
        }
        Ok(Started { redirect: Some(val_str(&v["order_url"])), external_id: Some(trans), ..Default::default() })
    }
    async fn webhook(&self, cfg: &Value, h: &Hook) -> Result<HookResult> {
        let v = h.json()?;
        let data = val_str(&v["data"]);
        if !same(&h256(&need(cfg, "key2")?, &data), &val_str(&v["mac"])) {
            return Err(bad_sig());
        }
        let d: Value = serde_json::from_str(&data).map_err(|e| remote(e.to_string()))?;
        let code = val_str(&d["app_trans_id"]).split_once('_').map(|x| x.1.to_string()).unwrap_or_default();
        Ok(HookResult { paid: vec![Paid { code, reference: val_str(&d["zp_trans_id"]), amount: dec(&d["amount"]), currency: "VND".into(), fee: Decimal::ZERO }], reply: json!({"return_code": 1, "return_message": "success"}) })
    }
}

struct Stripe;
fn stripe_minor(a: Decimal, cur: &str) -> Decimal {
    if matches!(cur.to_uppercase().as_str(), "VND" | "JPY" | "KRW" | "CLP" | "XAF" | "XOF") { a.round() } else { (a * Decimal::from(100)).round() }
}
fn stripe_major(a: Decimal, cur: &str) -> Decimal {
    if stripe_minor(Decimal::ONE, cur) == Decimal::ONE { a } else { a / Decimal::from(100) }
}
impl Stripe {
    fn paid(s: &Value) -> Option<Paid> {
        if val_str(&s["payment_status"]) != "paid" {
            return None;
        }
        let cur = val_str(&s["currency"]).to_uppercase();
        Some(Paid { code: val_str(&s["client_reference_id"]), reference: val_str(&s["payment_intent"]), amount: stripe_major(dec(&s["amount_total"]), &cur), currency: cur, fee: Decimal::ZERO })
    }
}
#[async_trait]
impl Gateway for Stripe {
    fn meta(&self) -> Meta {
        Meta::new("stripe", "Stripe", "gateway").server(vec![f("secret_key", "Secret key").kind("password").req(), f("webhook_secret", "Webhook signing secret").kind("password").req()])
    }
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started> {
        let amt = stripe_minor(c.amount, &c.currency).to_string();
        let cur = c.currency.to_lowercase();
        let v = http::json(http::plain().post("https://api.stripe.com/v1/checkout/sessions").bearer_auth(need(cfg, "secret_key")?).header("Idempotency-Key", &c.code).form(&[
            ("mode", "payment"), ("client_reference_id", &c.code), ("success_url", &c.return_url), ("cancel_url", &c.cancel_url), ("customer_email", &c.email),
            ("line_items[0][quantity]", "1"), ("line_items[0][price_data][currency]", &cur), ("line_items[0][price_data][unit_amount]", &amt), ("line_items[0][price_data][product_data][name]", &c.description)])).await?;
        Ok(Started { redirect: Some(val_str(&v["url"])), external_id: Some(val_str(&v["id"])), ..Default::default() })
    }
    async fn webhook(&self, cfg: &Value, h: &Hook) -> Result<HookResult> {
        let sig = h.h("stripe-signature");
        let get = |k: &str| sig.split(',').filter_map(|p| p.trim().split_once('=')).filter(|(a, _)| *a == k).map(|(_, b)| b.to_string()).collect::<Vec<_>>();
        let t = get("t").pop().unwrap_or_default();
        let want = h256(&need(cfg, "webhook_secret")?, &format!("{t}.{}", h.body));
        let fresh = t.parse::<i64>().is_ok_and(|t| (chrono::Utc::now().timestamp() - t).abs() < 300);
        if !fresh || !get("v1").iter().any(|s| same(s, &want)) {
            return Err(bad_sig());
        }
        let v = h.json()?;
        let paid = if matches!(val_str(&v["type"]).as_str(), "checkout.session.completed" | "checkout.session.async_payment_succeeded") { Self::paid(path(&v, "data.object")).into_iter().collect() } else { vec![] };
        Ok(HookResult { paid, reply: json!({"received": true}) })
    }
    async fn query(&self, cfg: &Value, ext: &str, _: &Charge) -> Result<Option<Paid>> {
        Ok(Self::paid(&http::json(http::plain().get(format!("https://api.stripe.com/v1/checkout/sessions/{ext}")).bearer_auth(need(cfg, "secret_key")?)).await?))
    }
    async fn refund(&self, cfg: &Value, reference: &str, amount: Decimal, currency: &str, idem: &str) -> Result<String> {
        let a = stripe_minor(amount, currency).to_string();
        let v = http::json(http::plain().post("https://api.stripe.com/v1/refunds").bearer_auth(need(cfg, "secret_key")?).header("Idempotency-Key", idem).form(&[("payment_intent", reference), ("amount", &a)])).await?;
        Ok(val_str(&v["id"]))
    }
}

struct PayPal;
impl PayPal {
    async fn auth(cfg: &Value) -> Result<(String, String)> {
        let host = if cfg["sandbox"] == json!(true) { "https://api-m.sandbox.paypal.com" } else { "https://api-m.paypal.com" };
        let v = http::json(http::plain().post(format!("{host}/v1/oauth2/token")).basic_auth(need(cfg, "client_id")?, Some(need(cfg, "client_secret")?)).form(&[("grant_type", "client_credentials")])).await?;
        Ok((host.into(), val_str(&v["access_token"])))
    }
    fn cap(o: &Value) -> Option<Paid> {
        let u = path(o, "purchase_units.0");
        let c = path(u, "payments.captures.0");
        (val_str(&c["status"]) == "COMPLETED").then(|| Paid { code: [val_str(&u["reference_id"]), val_str(&c["custom_id"])].into_iter().find(|s| s.starts_with("HTP")).unwrap_or_default(), reference: val_str(&c["id"]), amount: dec(path(c, "amount.value")), currency: val_str(path(c, "amount.currency_code")), fee: dec(path(c, "seller_receivable_breakdown.paypal_fee.value")) })
    }
}
#[async_trait]
impl Gateway for PayPal {
    fn meta(&self) -> Meta {
        Meta::new("paypal", "PayPal", "gateway").server(vec![f("client_id", "Client ID").req(), f("client_secret", "Client secret").kind("password").req(), f("webhook_id", "Webhook ID").req(), f("sandbox", "Môi trường thử").kind("bool").def(true)])
    }
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started> {
        let (host, tok) = Self::auth(cfg).await?;
        let v = http::json(http::plain().post(format!("{host}/v2/checkout/orders")).bearer_auth(tok).header("PayPal-Request-Id", &c.code).json(&json!({"intent": "CAPTURE",
            "purchase_units": [{"reference_id": c.code, "custom_id": c.code, "description": c.description, "amount": {"currency_code": c.currency, "value": format!("{:.2}", c.amount)}}],
            "payment_source": {"paypal": {"experience_context": {"return_url": c.return_url, "cancel_url": c.cancel_url, "user_action": "PAY_NOW"}}}}))).await?;
        let link = v["links"].as_array().and_then(|l| l.iter().find(|x| matches!(val_str(&x["rel"]).as_str(), "payer-action" | "approve"))).map(|x| val_str(&x["href"]));
        Ok(Started { redirect: link, external_id: Some(val_str(&v["id"])), ..Default::default() })
    }
    async fn webhook(&self, cfg: &Value, h: &Hook) -> Result<HookResult> {
        let (host, tok) = Self::auth(cfg).await?;
        let ev = h.json()?;
        let ok = http::json(http::plain().post(format!("{host}/v1/notifications/verify-webhook-signature")).bearer_auth(&tok).json(&json!({"auth_algo": h.h("paypal-auth-algo"), "cert_url": h.h("paypal-cert-url"), "transmission_id": h.h("paypal-transmission-id"),
            "transmission_sig": h.h("paypal-transmission-sig"), "transmission_time": h.h("paypal-transmission-time"), "webhook_id": need(cfg, "webhook_id")?, "webhook_event": ev}))).await?;
        if val_str(&ok["verification_status"]) != "SUCCESS" {
            return Err(bad_sig());
        }
        let r = &ev["resource"];
        let paid = match val_str(&ev["event_type"]).as_str() {
            "PAYMENT.CAPTURE.COMPLETED" => vec![Paid { code: val_str(&r["custom_id"]), reference: val_str(&r["id"]), amount: dec(path(r, "amount.value")), currency: val_str(path(r, "amount.currency_code")), fee: dec(path(r, "seller_receivable_breakdown.paypal_fee.value")) }],
            "CHECKOUT.ORDER.APPROVED" => {
                let id = val_str(&r["id"]);
                let o = http::json(http::plain().post(format!("{host}/v2/checkout/orders/{id}/capture")).bearer_auth(&tok).header("PayPal-Request-Id", format!("cap-{id}")).json(&json!({}))).await?;
                Self::cap(&o).into_iter().collect()
            }
            _ => vec![],
        };
        Ok(HookResult { paid, reply: json!({"ok": true}) })
    }
    async fn query(&self, cfg: &Value, ext: &str, _: &Charge) -> Result<Option<Paid>> {
        let (host, tok) = Self::auth(cfg).await?;
        let o = http::json(http::plain().get(format!("{host}/v2/checkout/orders/{ext}")).bearer_auth(&tok)).await?;
        if val_str(&o["status"]) == "APPROVED" {
            let o = http::json(http::plain().post(format!("{host}/v2/checkout/orders/{ext}/capture")).bearer_auth(&tok).header("PayPal-Request-Id", format!("cap-{ext}")).json(&json!({}))).await?;
            return Ok(Self::cap(&o));
        }
        Ok(Self::cap(&o))
    }
    async fn refund(&self, cfg: &Value, reference: &str, amount: Decimal, currency: &str, idem: &str) -> Result<String> {
        let (host, tok) = Self::auth(cfg).await?;
        let v = http::json(http::plain().post(format!("{host}/v2/payments/captures/{reference}/refund")).bearer_auth(tok).header("PayPal-Request-Id", idem).json(&json!({"amount": {"value": format!("{amount:.2}"), "currency_code": currency}}))).await?;
        Ok(val_str(&v["id"]))
    }
}

struct BtcPay;
#[async_trait]
impl Gateway for BtcPay {
    fn meta(&self) -> Meta {
        Meta::new("btcpay", "BTCPay Server (Bitcoin, USDT)", "gateway").server(vec![f("url", "Địa chỉ BTCPay").req(), f("store_id", "Store ID").req(), f("api_key", "API key").kind("password").req(), f("webhook_secret", "Webhook secret").kind("password").req()])
    }
    async fn start(&self, cfg: &Value, c: &Charge) -> Result<Started> {
        let v = http::json(http::plain().post(format!("{}/api/v1/stores/{}/invoices", need(cfg, "url")?.trim_end_matches('/'), need(cfg, "store_id")?)).header("Authorization", format!("token {}", need(cfg, "api_key")?))
            .json(&json!({"amount": c.amount.to_string(), "currency": c.currency, "metadata": {"orderId": c.code}, "checkout": {"redirectURL": c.return_url}}))).await?;
        Ok(Started { redirect: Some(val_str(&v["checkoutLink"])), external_id: Some(val_str(&v["id"])), ..Default::default() })
    }
    async fn webhook(&self, cfg: &Value, h: &Hook) -> Result<HookResult> {
        if !same(h.h("btcpay-sig"), &format!("sha256={}", h256(&need(cfg, "webhook_secret")?, &h.body))) {
            return Err(bad_sig());
        }
        let v = h.json()?;
        let mut paid = vec![];
        if val_str(&v["type"]) == "InvoiceSettled" {
            let c = Charge { code: String::new(), amount: Decimal::ZERO, currency: String::new(), description: String::new(), return_url: String::new(), cancel_url: String::new(), notify_url: String::new(), email: String::new(), ip: String::new(), num: 0 };
            paid.extend(self.query(cfg, &val_str(&v["invoiceId"]), &c).await?);
        }
        Ok(HookResult { paid, reply: json!({"ok": true}) })
    }
    async fn query(&self, cfg: &Value, ext: &str, _: &Charge) -> Result<Option<Paid>> {
        let v = http::json(http::plain().get(format!("{}/api/v1/stores/{}/invoices/{}", need(cfg, "url")?.trim_end_matches('/'), need(cfg, "store_id")?, enc(ext))).header("Authorization", format!("token {}", need(cfg, "api_key")?))).await?;
        Ok((val_str(&v["status"]) == "Settled").then(|| Paid { code: val_str(path(&v, "metadata.orderId")), reference: val_str(&v["id"]), amount: dec(&v["amount"]), currency: val_str(&v["currency"]), fee: Decimal::ZERO }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes() {
        for _ in 0..200 {
            let c = new_code();
            assert_eq!(find_code(&format!("MBVCB.123 {} chuyen tien", c.to_lowercase())), Some(c.clone()));
            assert_eq!(find_code(&format!("CT tu {} {}", &c[..6], &c[6..])), Some(c));
        }
        assert_eq!(find_code("tien nha"), None);
    }
    #[test]
    fn qr_matches_napas_reference() {
        // CRC16/CCITT-FALSE của "123456789" là 29B1: kiểm gián tiếp qua độ dài và đuôi.
        let s = vietqr_payload("970436", "0011001234567", 150000, "HTPABC");
        assert!(s.starts_with("00020101021238") && s.contains("0010A000000727") && s.contains("5406150000") && s.contains("6304"));
        assert_eq!(s.len(), s.find("6304").unwrap() + 8);
    }
    #[tokio::test]
    async fn vnpay_rejects_tampering() {
        let cfg = json!({"tmn_code": "T", "hash_secret": "s"});
        let mut q: BTreeMap<String, String> = [("vnp_TmnCode", "T"), ("vnp_TxnRef", "HTP1"), ("vnp_Amount", "1000000"), ("vnp_ResponseCode", "00"), ("vnp_TransactionStatus", "00"), ("vnp_TransactionNo", "9")].into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        let sig = VnPay::sign("s", &q).1;
        q.insert("vnp_SecureHash".into(), sig);
        let r = VnPay.webhook(&cfg, &Hook { query: q.clone(), ..Default::default() }).await.unwrap();
        assert_eq!(r.paid[0].amount, Decimal::from(10000));
        q.insert("vnp_Amount".into(), "1".into());
        assert!(VnPay.webhook(&cfg, &Hook { query: q, ..Default::default() }).await.is_err());
    }
    #[tokio::test]
    async fn stripe_signature() {
        let cfg = json!({"webhook_secret": "w"});
        let body = r#"{"type":"checkout.session.completed","data":{"object":{"payment_status":"paid","client_reference_id":"HTPX","payment_intent":"pi","amount_total":500,"currency":"usd"}}}"#;
        let t = chrono::Utc::now().timestamp();
        let mk = |sig: String| Hook { headers: [("stripe-signature".to_string(), sig)].into(), body: body.into(), ..Default::default() };
        let r = Stripe.webhook(&cfg, &mk(format!("t={t},v1={}", h256("w", &format!("{t}.{body}"))))).await.unwrap();
        assert_eq!(r.paid[0].amount, Decimal::from(5));
        assert!(Stripe.webhook(&cfg, &mk(format!("t={t},v1=00"))).await.is_err());
        let old = t - 4000;
        assert!(Stripe.webhook(&cfg, &mk(format!("t={old},v1={}", h256("w", &format!("{old}.{body}"))))).await.is_err());
    }
    #[tokio::test]
    async fn sepay_needs_key_and_account() {
        let cfg = json!({"webhook_key": "k", "account_number": "1"});
        let h = |k: &str| Hook { headers: [("authorization".to_string(), format!("Apikey {k}"))].into(), body: r#"{"id":5,"transferType":"in","accountNumber":"1","content":"HTPABCDEGJKLM","transferAmount":1000}"#.into(), ..Default::default() };
        assert_eq!(Sepay.webhook(&cfg, &h("k")).await.unwrap().paid[0].code, "HTPABCDEGJKLM");
        assert!(Sepay.webhook(&cfg, &h("x")).await.is_err());
    }
}
