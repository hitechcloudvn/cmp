use crate::*;
use hmac::{Hmac, Mac};

/// Dịch vụ do nhân viên bàn giao: colocation, tư vấn, bản quyền mua ngoài...
pub struct Manual;
#[async_trait]
impl Module for Manual {
    fn meta(&self) -> Meta {
        Meta::new("manual", "Bàn giao thủ công", "saas").desc("Không gọi hệ thống nào; nhân viên bàn giao rồi kích hoạt.").ops(&["create", "suspend", "unsuspend", "terminate", "change_package", "renew"], &[])
    }
    async fn call(&self, _: &Ctx, op: &str, _: &Value) -> Result<Outcome> {
        if self.meta().supports(op) { Ok(Outcome::ok()) } else { Err(ModError::Unsupported(op.into())) }
    }
}

/// Đẩy mọi thao tác sang dịch vụ nội bộ bất kỳ (IDP, eKYC, WAF, CDN, camera, SMS...) bằng một POST có chữ ký.
pub struct Webhook;
#[async_trait]
impl Module for Webhook {
    fn meta(&self) -> Meta {
        Meta::new("webhook", "Dịch vụ nội bộ qua webhook có chữ ký", "saas")
            .desc("POST JSON {op, service, client, config, data, args} tới địa chỉ của bạn, ký HMAC-SHA256 trong X-CMP-Signature. Phản hồi {ok, data, username, password, ips, usage, view}.")
            .server(vec![f("path", "Đường dẫn").def("/cmp/v1/provision")])
            .product(vec![f("plan", "Mã gói"), f("params", "Tham số thêm (JSON)").kind("textarea")])
            .ops(&["test", "create", "suspend", "unsuspend", "terminate", "change_package", "change_password", "renew", "usage", "status"], &["sso"])
    }
    async fn call(&self, c: &Ctx, op: &str, args: &Value) -> Result<Outcome> {
        let s = &c.service;
        let p = c.srv("path");
        let url = format!("{}{}", c.base_url(443), if p.is_empty() { "/cmp/v1/provision".into() } else { p });
        let ts = chrono::Utc::now().timestamp().to_string();
        // Cùng dịch vụ + thao tác + tham số thì cùng khoá: phía nhận dùng để chống xử lý trùng.
        let body = json!({"op": op, "service": {"id": s.id, "domain": s.domain, "username": s.username, "password": s.password}, "client": s.client, "config": s.config, "data": s.data, "args": args}).to_string();
        let mut m = Hmac::<sha2::Sha256>::new_from_slice(c.server.secret.as_bytes()).unwrap();
        m.update(format!("{ts}.{body}").as_bytes());
        let v = http::json(c.http()?.post(url).header("content-type", "application/json").header("X-CMP-Timestamp", &ts).header("X-CMP-Signature", hex::encode(m.finalize().into_bytes())).header("Idempotency-Key", format!("{}-{op}", s.id)).body(body)).await?;
        if v["ok"] != json!(true) {
            return Err(remote(val_str(&v["message"])));
        }
        let opt = |k: &str| Some(val_str(&v[k])).filter(|s| !s.is_empty());
        Ok(Outcome {
            data: v["data"].clone(), username: opt("username"), password: opt("password"), power: opt("power"), view: v["view"].clone(),
            ips: v["ips"].as_array().map(|a| a.iter().map(val_str).collect()).unwrap_or_default(),
            usage: serde_json::from_value(v["usage"].clone()).unwrap_or_default(),
        })
    }
}

/// Gói token AI: không gọi hệ thống nào, AI Gateway tự đọc cấu hình gói khi khách gọi mô hình.
pub struct AiPlan;
#[async_trait]
impl Module for AiPlan {
    fn meta(&self) -> Meta {
        Meta::new("ai_plan", "Gói token AI", "ai").desc("Bán token trả trước theo ngày, tháng hoặc gói một lần; hết gói thì trừ ví theo lượng dùng nếu bạn cho phép.")
            .product(vec![
                f("tokens", "Số token mỗi kỳ").kind("number").req().def("1000000"),
                f("period", "Đặt lại mỗi").opts(&["month", "day", "total"]).def("month").help("total: gói một lần, dùng hết thì thôi"),
                f("models", "Mô hình được dùng").kind("textarea").help("Mỗi dòng một tên bán, chấp nhận `tên*`. Để trống: mọi mô hình"),
                f("overage", "Hết gói thì trừ ví").kind("bool").def("true"),
                f("window_hours", "Giới hạn thêm trong mỗi (giờ)").kind("number").help("Ví dụ 5: chống dồn dùng một lúc"),
                f("window_tokens", "Số token tối đa trong khoảng đó").kind("number"),
            ])
            .ops(&["create", "suspend", "unsuspend", "terminate", "change_package", "renew"], &[])
    }
    async fn call(&self, _: &Ctx, op: &str, _: &Value) -> Result<Outcome> {
        if self.meta().supports(op) { Ok(Outcome::ok()) } else { Err(ModError::Unsupported(op.into())) }
    }
}
