//! Bộ máy CRUD cho khu quản trị: mỗi tài nguyên là một khai báo; Postgres lo ép kiểu và ràng buộc.
use crate::{auth::Staff, error::*, state::App};
use axum::{extract::{Path, Query, State}, Json};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

#[derive(Serialize, Clone)]
pub struct Col {
    pub key: &'static str,
    pub label: &'static str,
    /// text | textarea | number | money | bool | select | tags | ids | json | date | secret | ref | pricing | options | module | readonly
    #[serde(rename = "type")]
    pub kind: &'static str,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub options: &'static [&'static str],
    #[serde(skip_serializing_if = "str::is_empty")]
    pub refers: &'static str,
    pub required: bool,
    /// Hiện trong bảng danh sách.
    pub list: bool,
}
const fn c(key: &'static str, label: &'static str, kind: &'static str) -> Col { Col { key, label, kind, options: &[], refers: "", required: false, list: true } }
impl Col {
    const fn req(mut self) -> Self { self.required = true; self }
    const fn hide(mut self) -> Self { self.list = false; self }
    const fn opts(mut self, o: &'static [&'static str]) -> Self { self.options = o; self.kind = "select"; self }
    const fn to(mut self, t: &'static str) -> Self { self.refers = t; self }
}
#[derive(Serialize)]
pub struct Resource {
    pub name: &'static str,
    #[serde(skip)]
    pub table: &'static str,
    pub label: &'static str,
    pub section: &'static str,
    pub cols: Vec<Col>,
    #[serde(skip)]
    pub search: &'static [&'static str],
    #[serde(skip)]
    pub order: &'static str,
    pub create: bool,
    pub update: bool,
    pub delete: bool,
    /// Tiền tố quyền: `<perm>.read` và `<perm>.write`.
    pub perm: &'static str,
}
fn r(name: &'static str, table: &'static str, label: &'static str, section: &'static str, perm: &'static str, search: &'static [&'static str], cols: Vec<Col>) -> Resource {
    Resource { name, table, label, section, cols, search, order: "id DESC", create: true, update: true, delete: true, perm }
}
impl Resource {
    fn ro(mut self) -> Self { self.create = false; self.update = false; self.delete = false; self }
    fn no_create(mut self) -> Self { self.create = false; self }
    fn no_delete(mut self) -> Self { self.delete = false; self }
    fn order(mut self, o: &'static str) -> Self { self.order = o; self }
}
pub fn resources() -> &'static Vec<Resource> {
    static R: std::sync::OnceLock<Vec<Resource>> = std::sync::OnceLock::new();
    R.get_or_init(|| vec![
        r("clients", "clients", "Khách hàng", "clients", "clients", &["email", "first_name", "last_name", "company", "phone", "tax_id"], vec![
            c("email", "Email", "text").req(), c("first_name", "Tên", "text"), c("last_name", "Họ", "text"), c("company", "Công ty", "text"), c("tax_id", "Mã số thuế", "text").hide(), c("phone", "Điện thoại", "text"), c("address", "Địa chỉ", "text").hide(), c("city", "Thành phố", "text").hide(), c("state", "Tỉnh/bang", "text").hide(), c("country", "Quốc gia", "text").hide(), c("postcode", "Mã bưu chính", "text").hide(),
            c("group_id", "Nhóm", "ref").to("client_groups"), c("reseller_id", "Đại lý", "ref").to("resellers").hide(), c("currency", "Tiền tệ", "ref").to("currencies"), c("language", "Ngôn ngữ", "").opts(&["vi", "en"]).hide(), c("status", "Trạng thái", "").opts(&["active", "inactive", "closed", "fraud"]), c("quotas", "Hạn mức", "json").hide(), c("notes", "Ghi chú nội bộ", "textarea").hide(), c("created_at", "Ngày tạo", "readonly")]).no_create().no_delete(),
        r("client_groups", "client_groups", "Nhóm khách hàng", "clients", "clients", &["name"], vec![c("name", "Tên", "text").req(), c("discount_percent", "Giảm giá %", "number"), c("tax_exempt", "Miễn thuế", "bool"), c("no_suspend", "Không tự tạm ngưng", "bool"), c("color", "Màu", "text")]),
        r("contacts", "client_contacts", "Liên hệ phụ", "clients", "clients", &["email", "name"], vec![c("client_id", "Khách hàng", "ref").to("clients").req(), c("name", "Tên", "text").req(), c("email", "Email", "text").req(), c("phone", "Điện thoại", "text"), c("permissions", "Quyền", "tags"), c("active", "Hoạt động", "bool")]).no_create(),
        r("resellers", "resellers", "Đại lý", "clients", "resellers", &["name", "domain"], vec![c("client_id", "Tài khoản khách", "ref").to("clients").req(), c("name", "Tên thương hiệu", "text").req(), c("domain", "Tên miền", "text"), c("logo_url", "Logo (URL)", "text").hide(), c("primary_color", "Màu chính", "text").hide(), c("support_email", "Email hỗ trợ", "text").hide(), c("discount_percent", "Chiết khấu giá sỉ %", "number"), c("allow_negative", "Cho âm ví sỉ", "bool"), c("status", "Trạng thái", "").opts(&["active", "suspended"])]).no_delete(),
        r("reseller_prices", "reseller_prices", "Giá bán của đại lý", "clients", "resellers", &[], vec![c("reseller_id", "Đại lý", "ref").to("resellers").req(), c("product_id", "Sản phẩm", "ref").to("products").req(), c("pricing", "Giá", "pricing").hide(), c("hidden", "Ẩn", "bool")]),
        r("affiliates", "affiliates", "Cộng tác viên", "clients", "clients", &["code"], vec![c("client_id", "Khách hàng", "ref").to("clients").req(), c("code", "Mã giới thiệu", "text").req(), c("percent", "Hoa hồng %", "number"), c("clicks", "Lượt bấm", "readonly"), c("enabled", "Bật", "bool")]),
        r("affiliate_commissions", "affiliate_commissions", "Hoa hồng", "clients", "billing", &[], vec![c("affiliate_id", "Cộng tác viên", "ref").to("affiliates"), c("invoice_id", "Hoá đơn", "ref").to("invoices"), c("amount", "Số tiền", "money"), c("currency", "Tiền tệ", "text"), c("status", "Trạng thái", "text"), c("created_at", "Ngày", "readonly")]).ro(),

        r("product_groups", "product_groups", "Nhóm sản phẩm", "catalog", "catalog", &["name", "slug"], vec![c("name", "Tên", "text").req(), c("slug", "Đường dẫn", "text").req(), c("description", "Mô tả", "textarea").hide(), c("icon", "Biểu tượng", "text").hide(), c("sort", "Thứ tự", "number"), c("hidden", "Ẩn", "bool")]).order("sort, id"),
        r("products", "products", "Sản phẩm", "catalog", "catalog", &["name", "slug", "module"], vec![c("name", "Tên", "text").req(), c("slug", "Đường dẫn", "text").req(), c("group_id", "Nhóm", "ref").to("product_groups").req(), c("type", "Loại", "").opts(&["vm", "vps", "cloud", "hosting", "reseller", "baremetal", "gpu", "kubernetes", "storage", "backup", "network", "vpn", "proxy", "database", "email", "telecom", "ssl", "license", "security", "ai", "saas", "colocation", "service", "other"]), c("description", "Mô tả", "textarea").hide(), c("features", "Điểm nổi bật (JSON)", "json").hide(),
            c("module", "Module", "module"), c("server_group_id", "Nhóm máy chủ", "ref").to("server_groups"), c("module_config", "Cấu hình module", "json").hide(), c("pricing", "Giá", "pricing").hide(), c("options", "Tuỳ chọn khách chọn", "options").hide(), c("metered", "Tính theo mức dùng", "json").hide(), c("stock", "Tồn kho", "number"), c("auto_setup", "Tự kích hoạt", "").opts(&["order", "payment", "manual"]).hide(), c("requires_domain", "Cần tên miền", "bool").hide(), c("taxable", "Chịu thuế", "bool").hide(), c("upgrade_to", "Nâng cấp được lên", "ids").to("products").hide(), c("max_per_client", "Tối đa mỗi khách", "number").hide(), c("quota", "Hạn mức tính", "json").hide(), c("reseller_visible", "Cho đại lý bán", "bool").hide(), c("sort", "Thứ tự", "number").hide(), c("hidden", "Ẩn", "bool"), c("archived", "Ngừng bán", "bool")]).order("sort, id"),
        r("addons", "addons", "Dịch vụ cộng thêm", "catalog", "catalog", &["name"], vec![c("name", "Tên", "text").req(), c("description", "Mô tả", "textarea"), c("pricing", "Giá", "pricing").hide(), c("product_ids", "Áp dụng cho", "ids").to("products"), c("module_config", "Ghi đè cấu hình module", "json").hide(), c("enabled", "Bật", "bool")]),
        r("bundles", "bundles", "Gói combo", "catalog", "catalog", &["name"], vec![c("name", "Tên", "text").req(), c("description", "Mô tả", "textarea"), c("product_ids", "Sản phẩm", "ids").to("products"), c("discount_percent", "Giảm %", "number"), c("enabled", "Bật", "bool")]),
        r("promotions", "promotions", "Mã giảm giá", "catalog", "catalog", &["code"], vec![c("code", "Mã", "text").req(), c("type", "Kiểu", "").opts(&["percent", "fixed"]), c("value", "Giá trị", "number").req(), c("currency", "Tiền tệ (kiểu cố định)", "text"), c("cycles", "Chu kỳ áp dụng", "tags").hide(), c("product_ids", "Sản phẩm", "ids").to("products").hide(), c("recurring", "Giảm cả khi gia hạn", "bool"), c("new_clients_only", "Chỉ khách mới", "bool"), c("max_uses", "Số lượt tối đa", "number"), c("uses", "Đã dùng", "readonly"), c("starts_at", "Bắt đầu", "date"), c("ends_at", "Kết thúc", "date"), c("enabled", "Bật", "bool")]),
        r("vouchers", "vouchers", "Phiếu nạp tiền", "catalog", "billing", &["code"], vec![c("code", "Mã", "text").req(), c("amount", "Số tiền", "money").req(), c("currency", "Tiền tệ", "text").req(), c("expires_at", "Hết hạn", "date"), c("used_by", "Người dùng", "readonly"), c("used_at", "Lúc dùng", "readonly")]),
        r("tlds", "tlds", "Đuôi tên miền", "domains", "catalog", &["tld"], vec![c("tld", "Đuôi (vd: vn)", "text").req(), c("registrar_id", "Nhà đăng ký", "ref").to("registrars"), c("pricing", "Giá", "json"), c("min_years", "Số năm tối thiểu", "number"), c("max_years", "Số năm tối đa", "number"), c("category", "Nhóm", "text"), c("featured", "Nổi bật", "bool"), c("enabled", "Bật", "bool"), c("sort", "Thứ tự", "number")]).order("sort, tld"),
        r("registrars", "registrars", "Nhà đăng ký", "domains", "infra", &["name"], vec![c("name", "Tên", "text").req(), c("module", "Module", "module").req(), c("hostname", "Địa chỉ API", "text"), c("username", "Tên đăng nhập", "text"), c("secret", "Mật khẩu/API key", "secret").hide(), c("config", "Cấu hình", "json").hide(), c("enabled", "Bật", "bool")]),
        r("domains", "domains", "Tên miền", "domains", "domains", &["name"], vec![c("name", "Tên miền", "text"), c("client_id", "Khách hàng", "ref").to("clients"), c("registrar_id", "Nhà đăng ký", "ref").to("registrars"), c("status", "Trạng thái", "").opts(&["pending", "processing", "active", "expired", "transferred_away", "cancelled", "failed"]), c("expires_at", "Hết hạn", "date"), c("recurring_amount", "Giá gia hạn", "money"), c("auto_renew", "Tự gia hạn", "bool"), c("last_sync_at", "Đồng bộ lúc", "readonly")]).no_create().no_delete(),
        r("dns_zones", "dns_zones", "Vùng DNS", "domains", "domains", &["name"], vec![c("name", "Vùng", "readonly"), c("client_id", "Khách hàng", "ref").to("clients"), c("server_id", "Máy chủ DNS", "ref").to("servers"), c("status", "Trạng thái", "readonly"), c("error", "Lỗi", "readonly")]).no_create().no_delete(),

        r("orders", "orders", "Đơn hàng", "billing", "orders", &["number", "ip"], vec![c("number", "Số đơn", "readonly"), c("client_id", "Khách hàng", "ref").to("clients"), c("status", "Trạng thái", "readonly"), c("total", "Tổng", "money"), c("currency", "Tiền tệ", "readonly"), c("fraud_score", "Điểm rủi ro", "readonly"), c("fraud_reasons", "Lý do", "tags"), c("ip", "IP", "readonly"), c("invoice_id", "Hoá đơn", "ref").to("invoices"), c("created_at", "Ngày", "readonly")]).ro(),
        r("invoices", "invoices", "Hoá đơn", "billing", "billing", &["number"], vec![c("number", "Số", "readonly"), c("client_id", "Khách hàng", "ref").to("clients"), c("kind", "Loại", "readonly"), c("status", "Trạng thái", "readonly"), c("total", "Tổng", "money"), c("paid", "Đã trả", "money"), c("currency", "Tiền tệ", "readonly"), c("due_at", "Hạn", "date"), c("created_at", "Ngày", "readonly")]).ro(),
        r("transactions", "transactions", "Giao dịch", "billing", "billing", &["reference", "gateway"], vec![c("client_id", "Khách hàng", "ref").to("clients"), c("invoice_id", "Hoá đơn", "ref").to("invoices"), c("gateway", "Cổng", "text"), c("reference", "Mã giao dịch", "text"), c("kind", "Loại", "text"), c("amount", "Số tiền", "money"), c("fee", "Phí", "money"), c("currency", "Tiền tệ", "text"), c("created_at", "Lúc", "readonly")]).ro(),
        r("ledger", "ledger_entries", "Sổ cái", "billing", "billing", &["account", "description"], vec![c("txn", "Bút toán", "text"), c("account", "Tài khoản", "text"), c("client_id", "Khách hàng", "ref").to("clients"), c("amount", "Số tiền", "money"), c("currency", "Tiền tệ", "text"), c("description", "Diễn giải", "text"), c("created_at", "Lúc", "readonly")]).ro(),
        r("quotes", "quotes", "Báo giá", "billing", "billing", &["number", "subject"], vec![c("number", "Số", "readonly"), c("client_id", "Khách hàng", "ref").to("clients").req(), c("subject", "Tiêu đề", "text").req(), c("currency", "Tiền tệ", "text").req(), c("items", "Dòng [{description,qty,price}]", "json").hide(), c("status", "Trạng thái", "").opts(&["draft", "sent", "accepted", "declined", "expired"]), c("valid_until", "Hiệu lực tới", "date"), c("notes", "Ghi chú", "textarea").hide()]),
        r("gateways", "gateways", "Cổng thanh toán", "billing", "settings", &["name"], vec![c("code", "Mã", "text").req(), c("module", "Module", "module").req(), c("name", "Tên hiển thị", "text").req(), c("config", "Cấu hình", "secret").hide(), c("currencies", "Tiền tệ nhận", "tags"), c("fee_percent", "Phụ phí %", "number"), c("instructions", "Hướng dẫn", "textarea").hide(), c("sort", "Thứ tự", "number"), c("enabled", "Bật", "bool")]).order("sort, id"),
        r("gateway_log", "gateway_log", "Nhật ký cổng thanh toán", "billing", "billing", &["gateway", "detail"], vec![c("gateway", "Cổng", "text"), c("ok", "Hợp lệ", "bool"), c("detail", "Chi tiết", "text"), c("raw", "Dữ liệu", "json"), c("created_at", "Lúc", "readonly")]).ro(),
        r("taxes", "taxes", "Thuế", "billing", "settings", &["name"], vec![c("name", "Tên", "text").req(), c("country", "Quốc gia", "text"), c("state", "Tỉnh/bang", "text"), c("rate", "Thuế suất %", "number").req(), c("enabled", "Bật", "bool")]),
        r("currencies", "currencies", "Tiền tệ", "billing", "settings", &["code", "name"], vec![c("code", "Mã", "text").req(), c("name", "Tên", "text").req(), c("rate", "Tỷ giá so với tiền chính", "number").req(), c("decimals", "Số lẻ", "number"), c("prefix", "Tiền tố", "text"), c("suffix", "Hậu tố", "text"), c("is_default", "Mặc định", "bool"), c("enabled", "Bật", "bool")]).order("is_default DESC, code"),

        r("services", "services", "Dịch vụ", "services", "services", &["name", "domain", "username"], vec![c("name", "Tên", "text"), c("client_id", "Khách hàng", "ref").to("clients"), c("product_id", "Sản phẩm", "ref").to("products"), c("server_id", "Máy chủ", "ref").to("servers"), c("status", "Trạng thái", "readonly"), c("domain", "Tên miền/hostname", "text"), c("ips", "IP", "tags"), c("recurring_amount", "Giá gia hạn", "money"), c("currency", "Tiền tệ", "readonly"), c("cycle", "Chu kỳ", "readonly"), c("next_due_at", "Đến hạn", "date"), c("discount_percent", "Giảm giá riêng (%)", "number").hide(), c("discount_until", "Giảm giá đến (trống: mãi mãi)", "date").hide(), c("auto_renew", "Tự gia hạn", "bool").hide(), c("ha_enabled", "HA", "bool").hide(), c("bandwidth_policy", "Khi vượt băng thông", "").opts(&["notify", "suspend", "charge"]).hide(), c("config", "Ghi đè cấu hình", "json").hide(), c("data", "Dữ liệu module", "json").hide(), c("notes", "Ghi chú", "textarea").hide()]).no_create().no_delete(),
        r("cancellations", "cancellation_requests", "Yêu cầu huỷ", "services", "services", &["reason"], vec![c("service_id", "Dịch vụ", "ref").to("services"), c("type", "Kiểu", "text"), c("reason", "Lý do", "text"), c("status", "Trạng thái", "text"), c("created_at", "Lúc", "readonly")]).ro(),
        r("jobs", "jobs", "Tác vụ", "services", "services", &["kind", "last_error"], vec![c("kind", "Việc", "text"), c("service_id", "Dịch vụ", "ref").to("services"), c("status", "Trạng thái", "text"), c("attempts", "Số lần chạy", "number"), c("last_error", "Lỗi", "text"), c("run_at", "Chạy lúc", "readonly"), c("created_at", "Tạo lúc", "readonly")]).ro(),
        r("autoscale_groups", "autoscale_groups", "Nhóm Auto Scaling", "services", "services", &["name"], vec![c("name", "Tên", "text").req(), c("client_id", "Khách hàng", "ref").to("clients").req(), c("product_id", "Sản phẩm", "ref").to("products").req(), c("options", "Tuỳ chọn", "json").hide(), c("min_size", "Tối thiểu", "number"), c("max_size", "Tối đa", "number"), c("cpu_up", "Thêm máy khi CPU >", "number"), c("cpu_down", "Bớt máy khi CPU <", "number"), c("cooldown_minutes", "Nghỉ giữa hai lần (phút)", "number"), c("enabled", "Bật", "bool")]),

        r("server_groups", "server_groups", "Nhóm máy chủ", "infra", "infra", &["name"], vec![c("name", "Tên", "text").req(), c("strategy", "Cách phân bổ", "").opts(&["least_used", "fill", "round_robin"])]),
        r("servers", "servers", "Máy chủ & kết nối", "infra", "infra", &["name", "hostname", "module"], vec![c("name", "Tên", "text").req(), c("module", "Module", "module").req(), c("group_id", "Nhóm", "ref").to("server_groups"), c("hostname", "Địa chỉ", "text"), c("port", "Cổng", "number").hide(), c("username", "Tên đăng nhập", "text").hide(), c("secret", "Mật khẩu / token", "secret").hide(), c("verify_tls", "Kiểm tra chứng chỉ TLS", "bool").hide(), c("ca_pem", "Chứng chỉ CA (PEM)", "textarea").hide(), c("config", "Cấu hình", "json").hide(), c("location", "Vị trí", "text"), c("max_accounts", "Số dịch vụ tối đa", "number"), c("nameservers", "Nameserver", "tags").hide(), c("enabled", "Bật", "bool"), c("status", "Tình trạng", "readonly"), c("last_check_at", "Kiểm tra lúc", "readonly")]),
        r("ip_pools", "ip_pools", "Dải IP (IPAM)", "infra", "infra", &["name"], vec![c("name", "Tên", "text").req(), c("cidr", "CIDR", "text").req(), c("gateway", "Gateway", "text"), c("vlan", "VLAN", "number"), c("bridge", "Bridge", "text"), c("dns", "DNS", "tags"), c("server_group_id", "Nhóm máy chủ", "ref").to("server_groups"), c("cooldown_hours", "Nghỉ trước khi cấp lại (giờ)", "number")]),
        r("ip_addresses", "ip_addresses", "Địa chỉ IP", "infra", "infra", &["rdns", "mac", "notes"], vec![c("address", "Địa chỉ", "readonly"), c("pool_id", "Dải", "ref").to("ip_pools"), c("status", "Trạng thái", "").opts(&["free", "used", "reserved"]), c("service_id", "Dịch vụ", "ref").to("services"), c("mac", "MAC", "text"), c("rdns", "rDNS", "text"), c("notes", "Ghi chú", "text")]).no_create().order("address"),
        r("racks", "racks", "Tủ rack", "infra", "infra", &["name", "location"], vec![c("name", "Tên", "text").req(), c("location", "Vị trí", "text"), c("units", "Số U", "number"), c("power_kw", "Công suất (kW)", "number"), c("notes", "Ghi chú", "textarea")]),
        r("devices", "devices", "Thiết bị (DCIM)", "infra", "infra", &["name", "serial", "asset_tag", "model"], vec![c("name", "Tên", "text").req(), c("type", "Loại", "").opts(&["server", "switch", "router", "firewall", "pdu", "storage", "other"]), c("rack_id", "Tủ rack", "ref").to("racks"), c("u_position", "Vị trí U", "number"), c("u_size", "Cao (U)", "number"), c("brand", "Hãng", "text"), c("model", "Model", "text"), c("serial", "Serial", "text"), c("asset_tag", "Mã tài sản", "text"), c("server_id", "Kết nối BMC", "ref").to("servers"), c("service_id", "Dịch vụ", "ref").to("services"), c("status", "Trạng thái", "").opts(&["available", "in_use", "maintenance", "retired"]), c("specs", "Cấu hình", "json").hide(), c("notes", "Ghi chú", "textarea").hide()]),
        r("os_templates", "os_templates", "Thư viện hệ điều hành", "infra", "infra", &["name", "family"], vec![c("name", "Tên", "text").req(), c("family", "Họ", "text").req(), c("version", "Phiên bản", "text").req(), c("arch", "Kiến trúc", "text").hide(), c("image_url", "Địa chỉ ảnh", "text").hide(), c("sha256", "SHA-256", "text").hide(), c("min_disk_gb", "Ổ tối thiểu (GB)", "number"), c("refs", "Mã theo module (JSON)", "json"), c("enabled", "Bật", "bool")]),
        r("incidents", "incidents", "Sự cố & bảo trì", "infra", "support", &["title"], vec![c("title", "Tiêu đề", "text").req(), c("body", "Nội dung", "textarea").hide(), c("severity", "Mức", "").opts(&["maintenance", "minor", "major", "critical"]), c("status", "Trạng thái", "").opts(&["scheduled", "investigating", "identified", "monitoring", "resolved"]), c("server_id", "Máy chủ", "ref").to("servers"), c("starts_at", "Bắt đầu", "date"), c("resolved_at", "Xong lúc", "date")]),

        r("departments", "departments", "Phòng ban", "support", "support", &["name"], vec![c("name", "Tên", "text").req(), c("email", "Email", "text"), c("description", "Mô tả", "text"), c("sla_minutes", "SLA phản hồi (phút)", "number"), c("hidden", "Ẩn", "bool"), c("sort", "Thứ tự", "number")]),
        r("canned", "canned_responses", "Câu trả lời mẫu", "support", "support", &["title", "body"], vec![c("title", "Tên", "text").req(), c("body", "Nội dung", "textarea").req()]),
        r("kb", "kb_articles", "Kho kiến thức", "support", "support", &["title", "body"], vec![c("title", "Tiêu đề", "text").req(), c("slug", "Đường dẫn", "text").req(), c("category", "Chuyên mục", "text"), c("body", "Nội dung", "textarea").req().hide(), c("published", "Xuất bản", "bool"), c("views", "Lượt xem", "readonly")]),
        r("announcements", "announcements", "Thông báo", "support", "support", &["title"], vec![c("title", "Tiêu đề", "text").req(), c("body", "Nội dung", "textarea").req().hide(), c("published", "Xuất bản", "bool"), c("published_at", "Ngày đăng", "date")]),
        r("downloads", "downloads", "Tải về", "support", "support", &["title"], vec![c("title", "Tên", "text").req(), c("category", "Chuyên mục", "text"), c("url", "Địa chỉ tệp", "text").req(), c("description", "Mô tả", "textarea"), c("product_ids", "Chỉ khách có sản phẩm", "ids").to("products").hide(), c("clients_only", "Cần đăng nhập", "bool")]),

        r("ai_providers", "ai_providers", "Nhà cung cấp AI", "ai", "settings", &["name"], vec![c("name", "Tên", "text").req(), c("base_url", "Endpoint OpenAI (…/v1)", "text").req(), c("secret", "API key", "secret").hide(), c("formats", "Định dạng (chat, messages, embeddings)", "tags"), c("auth", "Kiểu xác thực", "").opts(&["bearer", "x-api-key"]), c("down_until", "Tạm tránh tới", "readonly"), c("enabled", "Bật", "bool")]),
        r("ai_models", "ai_models", "Mô hình bán ra", "ai", "settings", &["name", "upstream"], vec![c("name", "Tên bán", "text").req(), c("provider_id", "Nhà cung cấp", "ref").to("ai_providers").req(), c("upstream", "Tên gốc", "text").req(), c("label", "Tên hiển thị", "text").hide(), c("description", "Mô tả", "textarea").hide(), c("currency", "Tiền tệ", "text"), c("price_in", "Giá 1M token vào", "money"), c("price_cached", "Giá 1M token đệm", "money").hide(), c("price_out", "Giá 1M token ra", "money"), c("cost_in", "Vốn 1M token vào", "money").hide(), c("cost_cached", "Vốn 1M token đệm", "money").hide(), c("cost_out", "Vốn 1M token ra", "money").hide(), c("weight_in", "Hệ số gói: vào", "number").hide(), c("weight_cached", "Hệ số gói: đệm", "number").hide(), c("weight_out", "Hệ số gói: ra", "number").hide(), c("pay_as_you_go", "Bán theo lượng dùng", "bool"), c("context_tokens", "Ngữ cảnh (token)", "number").hide(), c("sort", "Thứ tự", "number").hide(), c("max_output", "Tối đa token ra", "number"), c("enabled", "Bật", "bool")]),
        r("ai_routes", "ai_routes", "Đường dự phòng AI", "ai", "settings", &["upstream"], vec![c("model_id", "Mô hình", "ref").to("ai_models").req(), c("provider_id", "Nhà cung cấp", "ref").to("ai_providers").req(), c("upstream", "Tên gốc", "text").req(), c("priority", "Thứ tự thử", "number"), c("cost_in", "Vốn 1M token vào", "money"), c("cost_cached", "Vốn 1M token đệm", "money").hide(), c("cost_out", "Vốn 1M token ra", "money"), c("enabled", "Bật", "bool")]),
        r("ai_usage", "ai_usage", "Mức dùng AI", "ai", "billing", &["model"], vec![c("client_id", "Khách hàng", "ref").to("clients"), c("model", "Mô hình", "text"), c("tokens_in", "Token vào", "number"), c("cached", "Token đệm", "number"), c("tokens_out", "Token ra", "number"), c("credits", "Trừ gói", "number"), c("cost", "Khách trả", "money"), c("upstream_cost", "Giá vốn", "money"), c("provider_id", "Nhà cung cấp", "ref").to("ai_providers"), c("status", "HTTP", "number"), c("latency_ms", "Trễ (ms)", "number"), c("currency", "Tiền tệ", "text"), c("created_at", "Lúc", "readonly")]).ro(),

        r("staff", "staff", "Nhân viên", "settings", "staff", &["email", "name"], vec![c("name", "Tên", "text").req(), c("email", "Email", "text").req(), c("role_id", "Vai trò", "ref").to("roles").req(), c("reseller_id", "Thuộc đại lý", "ref").to("resellers"), c("active", "Hoạt động", "bool"), c("totp_enabled", "2FA", "readonly"), c("last_login_at", "Đăng nhập gần nhất", "readonly")]).no_create().no_delete(),
        r("roles", "roles", "Vai trò", "settings", "staff", &["name"], vec![c("name", "Tên", "text").req(), c("permissions", "Quyền", "tags")]),
        r("email_templates", "email_templates", "Mẫu email", "settings", "settings", &["code", "subject"], vec![c("code", "Mã sự kiện", "text").req(), c("language", "Ngôn ngữ", "").opts(&["vi", "en"]), c("subject", "Tiêu đề", "text").req(), c("body", "Nội dung", "textarea").req().hide(), c("enabled", "Bật", "bool")]),
        r("webhooks", "webhooks", "Webhook", "settings", "settings", &["url", "name"], vec![c("name", "Tên", "text"), c("client_id", "Của khách", "ref").to("clients"), c("url", "Địa chỉ", "text").req(), c("secret", "Khoá ký", "secret").hide(), c("events", "Sự kiện (trống là tất cả)", "tags"), c("enabled", "Bật", "bool")]),
        r("webhook_deliveries", "webhook_deliveries", "Lượt gửi webhook", "settings", "settings", &["event"], vec![c("webhook_id", "Webhook", "ref").to("webhooks"), c("event", "Sự kiện", "text"), c("status", "Trạng thái", "text"), c("attempts", "Số lần", "number"), c("response", "Phản hồi", "text"), c("created_at", "Lúc", "readonly")]).ro(),
        r("outbox", "outbox", "Thư đã gửi", "settings", "settings", &["recipient", "subject"], vec![c("channel", "Kênh", "text"), c("recipient", "Người nhận", "text"), c("subject", "Tiêu đề", "text"), c("status", "Trạng thái", "text"), c("error", "Lỗi", "text"), c("created_at", "Lúc", "readonly")]).ro(),
        r("audit", "audit_log", "Nhật ký hệ thống", "settings", "audit", &["action", "target", "ip"], vec![c("actor_kind", "Đối tượng", "text"), c("actor_id", "Mã", "number"), c("action", "Hành động", "text"), c("target", "Trên", "text"), c("ip", "IP", "text"), c("data", "Dữ liệu", "json"), c("created_at", "Lúc", "readonly")]).ro(),
    ])
}
pub fn find(name: &str) -> Res<&'static Resource> {
    resources().iter().find(|r| r.name == name).ok_or_else(|| not_found("không có tài nguyên này"))
}
/// Che bí mật ở mọi tầng trước khi trả về hoặc ghi nhật ký.
pub fn mask(v: Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(o.into_iter().filter_map(|(k, v)| {
            if k.ends_with("_hash") { return None; }
            if let Some(b) = k.strip_suffix("_enc") { return Some((format!("{b}_set"), json!(!v.is_null()))); }
            let kl = k.to_lowercase();
            if v.is_string() && ["password", "secret", "token", "api_key", "private_key", "client_key"].iter().any(|s| kl == *s || kl.ends_with(&format!("_{s}"))) { return Some((k, json!("••••"))); }
            Some((k, mask(v)))
        }).collect()),
        Value::Array(a) => Value::Array(a.into_iter().map(mask).collect()),
        o => o,
    }
}
fn label_expr(t: &str) -> &'static str {
    match t {
        "clients" => "coalesce(nullif(trim(t.last_name||' '||t.first_name),''),t.email)",
        "currencies" => "t.code", "invoices" | "orders" | "quotes" => "t.number", "affiliates" => "t.code", "webhooks" => "t.url",
        _ => "t.name",
    }
}
fn table_of(refname: &str) -> Option<(&'static str, &'static str)> {
    let t = resources().iter().find(|r| r.name == refname)?.table;
    Some((t, if t == "currencies" { "code" } else { "id" }))
}
pub async fn list(app: &App, r: &Resource, q: &HashMap<String, String>, scope: Option<(&str, i64)>) -> Res<Value> {
    let page: i64 = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1).clamp(1, 1_000_000);
    let per: i64 = q.get("per").and_then(|p| p.parse().ok()).unwrap_or(25).clamp(1, 200);
    let mut wh = vec!["true".to_string()];
    let mut args: Vec<String> = vec![];
    if let Some(s) = q.get("q").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        args.push(format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")));
        let mut or: Vec<String> = r.search.iter().map(|c| format!("t.{c} ILIKE $1")).collect();
        if r.table == "ip_addresses" { or.push("host(t.address) ILIKE $1".into()); }
        if r.table != "currencies" { args.push(s.to_string()); or.push("t.id::text = $2".into()); }
        wh.push(format!("({})", or.join(" OR ")));
    }
    // Chỉ nhận cột có trong khai báo nên không thể chèn SQL qua tên cột.
    for (k, v) in q {
        if let Some(c) = k.strip_prefix("f.").and_then(|k| r.cols.iter().map(|c| c.key).chain(["id"]).find(|c| *c == k)) {
            if c != "secret" { args.push(v.clone()); wh.push(format!("t.{c}::text = ${}", args.len())); }
        }
    }
    if let Some((c, id)) = scope { wh.push(format!("t.{c} = {id}")); }
    let refs: String = r.cols.iter().filter(|c| c.kind == "ref").filter_map(|c| { let (t, pk) = table_of(c.refers)?; Some(format!(", '{0}__label', (SELECT {1} FROM {t} t WHERE t.{pk} = x.{0})", c.key, label_expr(t))) }).collect();
    let w = wh.join(" AND ");
    let sql = format!("SELECT coalesce(json_agg(to_jsonb(x) || jsonb_build_object('_', 0{refs}) ORDER BY x.rn),'[]')::jsonb FROM (SELECT t.*, row_number() OVER (ORDER BY {o}) rn FROM {t} t WHERE {w} ORDER BY {o} LIMIT {per} OFFSET {off}) x", t = r.table, o = r.order, off = (page - 1) * per);
    let count = format!("SELECT count(*) FROM {} t WHERE {w}", r.table);
    let (mut a, mut b) = (sqlx::query_scalar::<_, Value>(&sql), sqlx::query_scalar::<_, i64>(&count));
    for x in &args { a = a.bind(x.clone()); b = b.bind(x.clone()); }
    let (items, total) = tokio::try_join!(a.fetch_one(&app.db), b.fetch_one(&app.db))?;
    Ok(json!({"items": mask(items), "total": total, "page": page, "per": per}))
}
/// Giữ đúng cột được phép sửa; bí mật được mã hoá, để trống nghĩa là không đổi.
fn clean(app: &App, r: &Resource, body: Value) -> Res<Map<String, Value>> {
    let Value::Object(o) = body else { return Err(bad("cần một đối tượng JSON")) };
    let mut out = Map::new();
    for (k, v) in o {
        let Some(c) = r.cols.iter().find(|c| c.key == k) else { continue };
        match c.kind {
            "readonly" => {}
            "secret" => {
                let s = if v.is_object() { v.to_string() } else { htc_modules::val_str(&v) };
                if !s.is_empty() && s != "••••" { out.insert(format!("{k}_enc"), json!(app.vault.seal(&s))); }
            }
            "number" | "money" | "date" | "ref" if v == json!("") => { out.insert(k, Value::Null); }
            "json" | "pricing" | "options" if v.is_string() => { out.insert(k, serde_json::from_str(v.as_str().unwrap()).map_err(|e| bad(format!("{}: JSON sai: {e}", c.label)))?); }
            "json" if contains_mask(&v) => return Err(bad(format!("{}: còn giá trị bị che ••••, hãy nhập lại bí mật hoặc xoá trường đó", c.label))),
            _ => { out.insert(k, v); }
        }
    }
    Ok(out)
}
fn contains_mask(v: &Value) -> bool {
    match v { Value::String(s) => s == "••••", Value::Array(a) => a.iter().any(contains_mask), Value::Object(o) => o.values().any(contains_mask), _ => false }
}
pub async fn insert(app: &App, r: &Resource, body: Value) -> Res<Value> {
    let m = clean(app, r, body)?;
    let m: Map<_, _> = m.into_iter().filter(|(_, v)| !v.is_null()).collect();
    for c in r.cols.iter().filter(|c| c.required && c.kind != "readonly") {
        if !m.contains_key(c.key) || m[c.key] == json!("") { return Err(bad(format!("thiếu {}", c.label))); }
    }
    let cols = m.keys().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(",");
    let v: Value = sqlx::query_scalar(&format!("INSERT INTO {0} AS t ({cols}) SELECT {cols} FROM jsonb_populate_record(NULL::{0}, $1) RETURNING to_jsonb(t.*)", r.table)).bind(Value::Object(m)).fetch_one(&app.db).await?;
    Ok(mask(v))
}
/// Giao diện gửi lại `••••` cho bí mật không đổi: điền lại giá trị cũ.
fn unmask(new: &mut Value, old: &Value) {
    match new {
        Value::String(s) if s == "••••" => *new = old.clone(),
        Value::Object(o) => o.iter_mut().for_each(|(k, v)| unmask(v, &old[k.as_str()])),
        Value::Array(a) => a.iter_mut().enumerate().for_each(|(i, v)| unmask(v, &old[i])),
        _ => {}
    }
}
pub async fn update(app: &App, r: &Resource, id: &str, mut body: Value) -> Res<Value> {
    if contains_mask(&body) {
        let pk = if r.table == "currencies" { "code" } else { "id" };
        let old: Value = sqlx::query_scalar(&format!("SELECT to_jsonb(t.*) FROM {} t WHERE {pk}::text=$1", r.table)).bind(id).fetch_one(&app.db).await?;
        for c in r.cols.iter().filter(|c| c.kind == "json") { if let Some(v) = body.get_mut(c.key) { unmask(v, &old[c.key]); } }
    }
    // Cấu hình cổng gửi lên từng phần: trường để trống hoặc `••••` giữ nguyên giá trị đang lưu.
    if r.name == "gateways" && body["config"].is_object() {
        let mut old = gateway_config(app, id).await?;
        for (k, v) in body["config"].as_object().unwrap() { if !v.is_null() && v != &json!("") && v != &json!("••••") { old[k] = v.clone(); } }
        body["config"] = old;
    }
    let m = clean(app, r, body)?;
    if m.is_empty() { return Err(bad("không có gì để sửa")); }
    let set = m.keys().map(|k| format!("\"{k}\" = p.\"{k}\"")).collect::<Vec<_>>().join(",");
    let pk = if r.table == "currencies" { "code" } else { "id" };
    let v: Value = sqlx::query_scalar(&format!("UPDATE {0} t SET {set} FROM jsonb_populate_record(NULL::{0}, $1) p WHERE t.{pk}::text = $2 RETURNING to_jsonb(t.*)", r.table)).bind(Value::Object(m)).bind(id).fetch_one(&app.db).await?;
    Ok(mask(v))
}

async fn gateway_config(app: &App, id: &str) -> Res<Value> {
    let e: Option<String> = sqlx::query_scalar("SELECT config_enc FROM gateways WHERE id::text=$1").bind(id).fetch_one(&app.db).await?;
    let v = app.vault.open_opt(e.as_deref())?;
    Ok(serde_json::from_str(&v).ok().filter(Value::is_object).unwrap_or_else(|| json!({})))
}

type Q = Query<HashMap<String, String>>;
pub async fn h_list(State(app): State<App>, s: Staff, Path(n): Path<String>, Query(q): Q) -> Res {
    let r = find(&n)?;
    s.need(&format!("{}.read", r.perm))?;
    Ok(Json(list(&app, r, &q, None).await?))
}
pub async fn h_get(State(app): State<App>, s: Staff, Path((n, id)): Path<(String, String)>) -> Res {
    let r = find(&n)?;
    s.need(&format!("{}.read", r.perm))?;
    let pk = if r.table == "currencies" { "code" } else { "id" };
    let mut v = mask(sqlx::query_scalar(&format!("SELECT to_jsonb(t.*) FROM {} t WHERE {pk}::text=$1", r.table)).bind(&id).fetch_one(&app.db).await?);
    if r.name == "gateways" {
        // Trả lại phần không bí mật để người quản trị sửa được mà không phải nhập lại từ đầu.
        let mut c = gateway_config(&app, &id).await?;
        let known = app.reg.gateways.get(v["module"].as_str().unwrap_or("")).map(|g| g.meta().server_fields).unwrap_or_default();
        for (k, x) in c.as_object_mut().unwrap() { if known.iter().find(|f| &f.key == k).is_none_or(|f| matches!(f.kind.as_str(), "password" | "secret" | "textarea")) { *x = json!("••••"); } }
        v["config"] = c;
    }
    Ok(Json(v))
}
fn guard(s: &Staff, r: &Resource, m: &Value) -> Res<()> {
    s.need(&format!("{}.write", r.perm))?;
    // Không ai tự nâng quyền: chỉ cấp được quyền mình đang có.
    if r.name == "roles" {
        for p in m["permissions"].as_array().unwrap_or(&vec![]) {
            if !crate::auth::allowed(&s.perms, p.as_str().unwrap_or("*")) { return Err(forbidden("không thể cấp quyền mà bạn không có")); }
        }
    }
    Ok(())
}
async fn guard_db(app: &App, s: &Staff, r: &Resource, id: Option<&str>, m: &Value) -> Res<()> {
    if r.name == "staff" {
        if let Some(role) = m["role_id"].as_i64().or_else(|| m["role_id"].as_str().and_then(|x| x.parse().ok())) {
            let p: Vec<String> = sqlx::query_scalar("SELECT permissions FROM roles WHERE id=$1").bind(role).fetch_one(&app.db).await?;
            if p.iter().any(|x| !crate::auth::allowed(&s.perms, x)) { return Err(forbidden("không thể gán vai trò cao hơn quyền của bạn")); }
        }
        if id == Some(s.id.to_string().as_str()) && (m["active"] == json!(false) || !m["role_id"].is_null()) { return Err(bad("không thể tự khoá hoặc tự đổi vai trò")); }
    }
    if matches!(r.name, "roles" | "staff") {
        if let Some(id) = id {
            let p: Option<Vec<String>> = sqlx::query_scalar(if r.name == "roles" { "SELECT permissions FROM roles WHERE id::text=$1" } else { "SELECT r.permissions FROM staff s JOIN roles r ON r.id=s.role_id WHERE s.id::text=$1" }).bind(id).fetch_optional(&app.db).await?;
            if p.unwrap_or_default().iter().any(|x| !crate::auth::allowed(&s.perms, x)) { return Err(forbidden("bản ghi này có quyền cao hơn bạn")); }
        }
    }
    if r.name == "products" || r.name == "addons" || r.name == "reseller_prices" { if !m["pricing"].is_null() { crate::billing::price::validate(&m["pricing"])?; } }
    Ok(())
}
pub async fn h_create(State(app): State<App>, s: Staff, Path(n): Path<String>, Json(b): Json<Value>) -> Res {
    let r = find(&n)?;
    if !r.create { return Err(bad("không tạo trực tiếp được")); }
    guard(&s, r, &b)?;
    guard_db(&app, &s, r, None, &b).await?;
    let v = insert(&app, r, b.clone()).await?;
    app.audit("staff", Some(s.id), &format!("{n}.create"), &v["id"].to_string(), &s.ip, b).await;
    Ok(Json(v))
}
pub async fn h_update(State(app): State<App>, s: Staff, Path((n, id)): Path<(String, String)>, Json(b): Json<Value>) -> Res {
    let r = find(&n)?;
    if !r.update { return Err(bad("không sửa trực tiếp được")); }
    guard(&s, r, &b)?;
    guard_db(&app, &s, r, Some(&id), &b).await?;
    let v = update(&app, r, &id, b.clone()).await?;
    app.audit("staff", Some(s.id), &format!("{n}.update"), &id, &s.ip, b).await;
    Ok(Json(v))
}
pub async fn h_delete(State(app): State<App>, s: Staff, Path((n, id)): Path<(String, String)>) -> Res {
    let r = find(&n)?;
    if !r.delete { return Err(bad("không xoá được, hãy ngừng sử dụng thay vì xoá")); }
    guard(&s, r, &Value::Null)?;
    guard_db(&app, &s, r, Some(&id), &Value::Null).await?;
    if r.name == "ip_pools" && sqlx::query_scalar::<_, i64>("SELECT count(*) FROM ip_addresses WHERE pool_id::text=$1 AND status='used'").bind(&id).fetch_one(&app.db).await? > 0 { return Err(conflict("dải còn IP đang dùng")); }
    let pk = if r.table == "currencies" { "code" } else { "id" };
    let n2 = sqlx::query(&format!("DELETE FROM {} WHERE {pk}::text=$1", r.table)).bind(&id).execute(&app.db).await?.rows_affected();
    if n2 == 0 { return Err(not_found("không tìm thấy")); }
    app.audit("staff", Some(s.id), &format!("{n}.delete"), &id, &s.ip, Value::Null).await;
    Ok(Json(json!({"ok": true})))
}
/// Danh sách gọn cho ô chọn.
pub async fn h_lookup(State(app): State<App>, s: Staff, Path(n): Path<String>, Query(q): Q) -> Res {
    let r = find(&n)?;
    s.need(&format!("{}.read", r.perm))?;
    if !resources().iter().any(|x| x.cols.iter().any(|c| c.refers == n)) { return Err(not_found("tài nguyên này không dùng để chọn")); }
    let (t, pk) = table_of(&n).unwrap();
    let l = label_expr(t);
    let v: Value = sqlx::query_scalar(&format!("SELECT coalesce(json_agg(x),'[]')::jsonb FROM (SELECT t.{pk} AS id, {l} AS label FROM {t} t WHERE $1='' OR {l} ILIKE '%'||$1||'%' OR t.{pk}::text=$1 ORDER BY 2 LIMIT 50) x")).bind(q.get("q").cloned().unwrap_or_default()).fetch_one(&app.db).await?;
    Ok(Json(v))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masks_secrets_everywhere() {
        let v = mask(json!({"password_hash": "x", "secret_enc": "v1.a", "config": {"api_key": "k", "path": "/"}, "l": [{"token": "t"}]}));
        assert_eq!(v, json!({"secret_set": true, "config": {"api_key": "••••", "path": "/"}, "l": [{"token": "••••"}]}));
    }
}
