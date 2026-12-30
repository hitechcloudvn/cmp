//! API cho cổng khách hàng. Mọi truy vấn đều ràng buộc theo `client_id` của người đăng nhập.
use super::{public::feature, *};
use crate::{auth::{self, Client}, billing::{cycle, invoice, ledger, orders, price::{self, num}}, crypto, events, jobs, provision};
use axum::extract::{Path, Query};
use rust_decimal::Decimal;
use sqlx::Row;
use std::collections::HashMap;

type Q = Query<HashMap<String, String>>;
type J = Json<Value>;
type P = Path<i64>;
type A = State<App>;
pub fn api() -> Api {
    Api::new()
        .get("/me", "Hồ sơ của tôi", me).put("/me", "Sửa hồ sơ", me_put).post("/verify-email", "Gửi lại thư xác minh", resend).get("/dashboard", "Tổng quan", dashboard).get("/notifications", "Thông báo", notifications).post("/notifications/read", "Đánh dấu đã đọc", notif_read)
        .post("/orders", "Đặt hàng", order).get("/orders", "Đơn hàng", order_list)
        .get("/services", "Dịch vụ", services).get("/services/{id}", "Chi tiết dịch vụ", service).put("/services/{id}", "Đổi tên, tự gia hạn", service_put).post("/services/{id}/op/{op}", "Thao tác trên dịch vụ (start, stop, reboot, console, sso…)", service_op).get("/services/{id}/credentials", "Xem thông tin đăng nhập", credentials).get("/services/{id}/metrics", "Biểu đồ tài nguyên", metrics).get("/services/{id}/usage", "Mức dùng", usage)
        .post("/services/{id}/snapshots", "Tạo snapshot/bản sao lưu", snap_create).post("/snapshots/{id}/restore", "Khôi phục", snap_restore).del("/snapshots/{id}", "Xoá snapshot", snap_delete).put("/services/{id}/firewall", "Đặt luật tường lửa", firewall).put("/services/{id}/backup-policy", "Lịch sao lưu tự động", backup_policy).put("/services/{id}/autoscale", "Tự nâng gói khi CPU cao", autoscale)
        .post("/services/{id}/upgrade", "Đổi gói (quote=true chỉ báo giá)", upgrade).post("/services/{id}/cancel", "Yêu cầu huỷ", cancel).del("/services/{id}/cancel", "Rút yêu cầu huỷ", uncancel).put("/services/{id}/rdns", "Đặt rDNS", rdns)
        .get("/domains", "Tên miền", domains).get("/domains/{id}", "Chi tiết tên miền", domain).put("/domains/{id}", "Tự gia hạn", domain_put).post("/domains/{id}/op/{op}", "nameservers, lock, unlock, privacy, epp, contacts", domain_op).post("/domains/{id}/renew", "Gia hạn", domain_renew)
        .get("/dns", "Vùng DNS", zones).post("/dns", "Tạo vùng", zone_create).get("/dns/{id}", "Bản ghi", zone).put("/dns/{id}", "Lưu toàn bộ bản ghi", zone_put).del("/dns/{id}", "Xoá vùng", zone_delete)
        .get("/invoices", "Hoá đơn", invoices).get("/invoices/{id}", "Chi tiết hoá đơn", invoice_get).post("/invoices/{id}/pay-wallet", "Trả bằng ví", pay_wallet).post("/invoices/{id}/pay", "Trả qua cổng", pay::start).get("/payments/{code}", "Kiểm tra khoản trả", pay::check)
        .get("/wallet", "Ví và lịch sử", wallet).post("/wallet/topup", "Nạp ví", topup).post("/wallet/voucher", "Dùng phiếu nạp", voucher).put("/wallet/auto-topup", "Tự nạp khi sắp hết", auto_topup)
        .get("/quotes", "Báo giá", quotes).post("/quotes/{id}/{answer}", "Chấp nhận/từ chối báo giá", quote_answer)
        .get("/tickets", "Phiếu hỗ trợ", tickets).post("/tickets", "Mở phiếu", ticket_create).get("/tickets/{id}", "Nội dung phiếu", ticket).post("/tickets/{id}/reply", "Trả lời", ticket_reply).post("/tickets/{id}/close", "Đóng và đánh giá", ticket_close).get("/departments", "Phòng ban", departments)
        .get("/ssh-keys", "Khoá SSH", keys).post("/ssh-keys", "Thêm khoá SSH", key_add).del("/ssh-keys/{id}", "Xoá khoá SSH", key_del).get("/api-keys", "Khoá API", apikeys).post("/api-keys", "Tạo khoá API", apikey_add).del("/api-keys/{id}", "Xoá khoá API", apikey_del)
        .get("/contacts", "Liên hệ phụ", contacts).post("/contacts", "Thêm liên hệ phụ", contact_add).del("/contacts/{id}", "Xoá liên hệ phụ", contact_del)
        .get("/ai-keys", "Khoá AI Gateway", super::aigw::my_keys).post("/ai-keys", "Tạo khoá AI", super::aigw::key_add).put("/ai-keys/{id}", "Sửa hạn mức khoá AI", super::aigw::key_put).get("/ai-plans", "Gói token và phần còn lại", super::aigw::my_plans).get("/ai-logs", "Nhật ký gọi AI", super::aigw::my_logs).del("/ai-keys/{id}", "Thu hồi khoá AI", aikey_del).get("/ai-usage", "Mức dùng AI", ai_usage)
        .get("/affiliate", "Cộng tác viên", affiliate).post("/affiliate", "Tham gia cộng tác viên", affiliate_join).get("/downloads", "Tệp tải về", downloads).get("/activity", "Nhật ký tài khoản", activity)
        .get("/vpcs", "Mạng riêng", vpcs).post("/vpcs", "Tạo mạng riêng", vpc_add).del("/vpcs/{id}", "Xoá mạng riêng", vpc_del).post("/vpcs/{id}/{op}/{sid}", "Gắn/tháo máy (attach, detach)", vpc_op)
        .get("/scaling-groups", "Nhóm Auto Scaling", asgs).post("/scaling-groups", "Tạo nhóm", asg_add).put("/scaling-groups/{id}", "Sửa nhóm", asg_put).del("/scaling-groups/{id}", "Xoá nhóm", asg_del)
        .get("/reseller", "Bảng điều khiển đại lý", rs_home).put("/reseller", "Thương hiệu đại lý", rs_put).get("/reseller/clients", "Khách của đại lý", rs_clients).post("/reseller/clients", "Thêm khách", rs_client_add).post("/reseller/clients/{id}/login", "Vào tài khoản khách", rs_login).get("/reseller/prices", "Bảng giá bán lẻ", rs_prices).put("/reseller/prices/{id}", "Đặt giá bán", rs_price_put)
}
async fn me(State(app): A, c: Client) -> Res {
    let mut v = row!(&app.db, "SELECT c.id,c.email,c.first_name,c.last_name,c.company,c.tax_id,c.phone,c.address,c.city,c.state,c.country,c.postcode,c.currency,c.language,c.email_verified_at,c.totp_enabled,c.auto_topup,c.custom->>'id_number' id_number,c.custom->>'birthday' birthday,c.created_at,EXISTS(SELECT 1 FROM resellers r WHERE r.client_id=c.id AND r.status='active') is_reseller,(SELECT coalesce(sum(amount),0) FROM ledger_entries l WHERE l.client_id=c.id AND account='wallet' AND currency=c.currency) balance FROM clients c WHERE c.id=$1", c.id);
    v["impersonated"] = json!(c.impersonator.is_some());
    v["contact_id"] = json!(c.contact_id);
    v["permissions"] = if c.contact_id.is_some() || c.api_key { json!(c.perms) } else { json!(["*"]) };
    Ok(Json(v))
}
async fn me_put(State(app): A, c: Client, Json(b): J) -> Res {
    c.need("account")?;
    if s(&b, "id_number").len() > 20 || s(&b, "address").len() > 500 { return Err(bad("dữ liệu quá dài")); }
    exec!(&app.db, "UPDATE clients SET first_name=coalesce($2,first_name),last_name=coalesce($3,last_name),company=coalesce($4,company),tax_id=coalesce($5,tax_id),phone=coalesce($6,phone),address=coalesce($7,address),city=coalesce($8,city),state=coalesce($9,state),postcode=coalesce($10,postcode),language=CASE WHEN $11 IN ('vi','en') THEN $11 ELSE language END,custom=custom||jsonb_strip_nulls(jsonb_build_object('id_number',$12::text,'birthday',$13::text)) WHERE id=$1",
        c.id, b["first_name"].as_str(), b["last_name"].as_str(), b["company"].as_str(), b["tax_id"].as_str(), b["phone"].as_str(), b["address"].as_str(), b["city"].as_str(), b["state"].as_str(), b["postcode"].as_str(), b["language"].as_str(), b["id_number"].as_str(), b["birthday"].as_str());
    let (k, a) = c.actor();
    app.audit(k, a, "profile.update", &c.id.to_string(), &c.ip, json!({})).await;
    ok()
}
async fn resend(State(app): A, c: Client) -> Res { auth::throttle(&app, &format!("verify:{}", c.id), 3, 60).await?; let mut d = app.db.acquire().await?; account::send_verify(&mut d, c.id).await?; ok() }
async fn dashboard(State(app): A, c: Client) -> Res {
    Ok(Json(json!({
        "counts": row!(&app.db, "SELECT (SELECT count(*) FROM services WHERE client_id=$1 AND status='active') services,(SELECT count(*) FROM domains WHERE client_id=$1 AND status='active') domains,(SELECT count(*) FROM tickets WHERE client_id=$1 AND status<>'closed') tickets,(SELECT count(*) FROM invoices WHERE client_id=$1 AND status='unpaid') unpaid,(SELECT coalesce(sum(total-paid),0) FROM invoices WHERE client_id=$1 AND status='unpaid' AND kind='invoice') due", c.id),
        "expiring": rows!(&app.db, "SELECT 'service' kind,id,name,next_due_at at FROM services WHERE client_id=$1 AND status='active' AND cycle<>'hourly' AND next_due_at<now()+interval '30 days' UNION ALL SELECT 'domain',id,name,expires_at FROM domains WHERE client_id=$1 AND status='active' AND expires_at<now()+interval '30 days' ORDER BY 4 LIMIT 10", c.id),
        "announcements": rows!(&app.db, "SELECT id,title,published_at FROM announcements WHERE published AND published_at<=now() ORDER BY published_at DESC LIMIT 5"),
        "incidents": rows!(&app.db, "SELECT DISTINCT i.id,i.title,i.severity,i.status,i.starts_at FROM incidents i LEFT JOIN services s ON s.server_id=i.server_id AND s.client_id=$1 WHERE i.status<>'resolved' AND (i.server_id IS NULL OR s.id IS NOT NULL) ORDER BY i.starts_at DESC", c.id),
        "spend": rows!(&app.db, "SELECT to_char(date_trunc('month',created_at),'YYYY-MM') AS month,-sum(amount) amount FROM ledger_entries WHERE client_id=$1 AND account='wallet' AND amount<0 AND created_at>date_trunc('month',now())-interval '11 months' GROUP BY 1 ORDER BY 1", c.id)})))
}
async fn notifications(State(app): A, c: Client) -> Res { Ok(Json(rows!(&app.db, "SELECT id,title,body,link,read_at,created_at FROM notifications WHERE client_id=$1 ORDER BY id DESC LIMIT 50", c.id))) }
async fn notif_read(State(app): A, c: Client) -> Res { exec!(&app.db, "UPDATE notifications SET read_at=now() WHERE client_id=$1 AND read_at IS NULL", c.id); ok() }
async fn order(State(app): A, c: Client, Json(b): J) -> Res {
    c.need("orders")?;
    auth::throttle(&app, &format!("order:{}", c.id), 30, 60).await?;
    let v = orders::checkout(&app, orders::Checkout { client_id: c.id, items: b["items"].as_array().map(|a| a.as_slice()).unwrap_or(&[]), promo: b["promo"].as_str(), ip: &c.ip, notes: b["notes"].as_str(), staff: false }).await?;
    let (k, a) = c.actor();
    app.audit(k, a, "order.create", &v["number"].to_string(), &c.ip, json!({})).await;
    Ok(Json(v))
}
async fn order_list(State(app): A, c: Client) -> Res { Ok(Json(rows!(&app.db, "SELECT o.id,o.number,CASE WHEN o.status='fraud' THEN 'review' ELSE o.status END status,o.total,o.currency,o.invoice_id,i.status invoice_status,o.created_at FROM orders o LEFT JOIN invoices i ON i.id=o.invoice_id WHERE o.client_id=$1 ORDER BY o.id DESC LIMIT 200", c.id))) }
// ---- Dịch vụ ----
async fn services(State(app): A, c: Client, Query(q): Q) -> Res {
    c.need("services")?;
    Ok(Json(rows!(&app.db, "SELECT s.id,s.name,s.domain,s.status,s.cycle,s.currency,s.recurring_amount,s.next_due_at,s.ips,s.power,p.type,p.name product,v.location,s.data->>'asg_id' asg_id FROM services s JOIN products p ON p.id=s.product_id LEFT JOIN servers v ON v.id=s.server_id WHERE s.client_id=$1 AND s.addon_id IS NULL AND ($2='' OR p.type=$2) AND ($3='all' OR s.status NOT IN ('terminated','cancelled')) ORDER BY s.id DESC LIMIT 500", c.id, q.get("type").cloned().unwrap_or_default(), q.get("status").cloned().unwrap_or_default())))
}
async fn own(app: &App, c: &Client, id: i64) -> Res<sqlx::postgres::PgRow> {
    c.need("services")?;
    sqlx::query("SELECT s.*,p.module,p.type FROM services s JOIN products p ON p.id=s.product_id WHERE s.id=$1 AND s.client_id=$2").bind(id).bind(c.id).fetch_optional(&app.db).await?.ok_or_else(|| not_found("không có dịch vụ này"))
}
async fn service(State(app): A, c: Client, Path(id): P) -> Res {
    let r = own(&app, &c, id).await?;
    let mut v = row!(&app.db, "SELECT s.id,s.name,s.domain,s.username,s.status,s.cycle,s.currency,s.recurring_amount,s.next_due_at,s.ips,s.power,s.auto_renew,s.options,s.suspend_reason,s.created_at,s.activated_at,s.product_id,p.name product,p.type,p.description,p.upgrade_to,p.options option_defs,p.metered,v.location,v.name server_name,v.nameservers,s.data->>'asg_id' asg_id FROM services s JOIN products p ON p.id=s.product_id LEFT JOIN servers v ON v.id=s.server_id WHERE s.id=$1", id);
    let meta = app.reg.module(r.get("module")).map(|m| m.meta()).unwrap_or_default();
    super::public::fill_os(&mut v["option_defs"], &json!(price::os_choices(&mut *app.db.acquire().await?).await?));
    v["ops"] = json!(meta.client_ops);
    v["category"] = json!(meta.category);
    v["addons"] = rows!(&app.db, "SELECT id,name,status,recurring_amount,next_due_at FROM services WHERE parent_id=$1 ORDER BY id", id);
    v["snapshots"] = rows!(&app.db, "SELECT id,kind,name,size_gb,status,created_at FROM snapshots WHERE service_id=$1 ORDER BY id DESC", id);
    v["firewall"] = rows!(&app.db, "SELECT direction,protocol,port_from,port_to,source::text,action FROM firewall_rules WHERE service_id=$1 ORDER BY position,id", id);
    v["backup_policy"] = first(rows!(&app.db, "SELECT kind,every_hours,keep,enabled,last_run_at FROM backup_policies WHERE service_id=$1", id));
    v["autoscale"] = first(rows!(&app.db, "SELECT target_product_id,cpu_percent,minutes,enabled FROM autoscale_policies WHERE service_id=$1", id));
    v["jobs"] = rows!(&app.db, "SELECT id,kind,status,created_at,finished_at,CASE WHEN status='failed' THEN 'Có lỗi, kỹ thuật viên đã được báo.' END error FROM jobs WHERE service_id=$1 ORDER BY id DESC LIMIT 10", id);
    v["cancellation"] = first(rows!(&app.db, "SELECT type,created_at FROM cancellation_requests WHERE service_id=$1 AND status='open'", id));
    v["upgrades"] = rows!(&app.db, "SELECT id,name,pricing,features FROM products WHERE id=ANY($1) AND NOT archived ORDER BY sort,id", r_ids(&v["upgrade_to"]));
    v["ip_details"] = rows!(&app.db, "SELECT host(address) address,rdns FROM ip_addresses WHERE service_id=$1 ORDER BY address", id);
    Ok(Json(v))
}
/// Dòng đầu tiên, hoặc null.
fn first(v: Value) -> Value { match v { Value::Array(a) => a.into_iter().next().unwrap_or(Value::Null), o => o } }
fn r_ids(v: &Value) -> Vec<i64> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default() }
async fn service_put(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    own(&app, &c, id).await?;
    exec!(&app.db, "UPDATE services SET name=coalesce(nullif($2,''),name),auto_renew=coalesce($3,auto_renew) WHERE id=$1", id, b["name"].as_str().map(|n| n.chars().take(100).collect::<String>()), b["auto_renew"].as_bool());
    ok()
}
/// Thao tác trả kết quả ngay thay vì xếp hàng.
const INSTANT: &[&str] = &["sso", "console", "config", "kubeconfig"];
pub async fn do_op(app: &App, c: &Client, id: i64, op: &str, b: &Value) -> Res<Value> {
    let r = own(app, c, id).await?;
    let meta = app.reg.module(r.get("module"))?.meta();
    if !meta.client_ops.iter().any(|o| o == op) || matches!(op, "firewall_sync") || op.starts_with("snapshot") || op.starts_with("backup") { return Err(bad("dịch vụ này không hỗ trợ thao tác đó")); }
    if r.get::<String, _>("status") != "active" { return Err(conflict("dịch vụ chưa hoạt động hoặc đang tạm ngưng")); }
    if matches!(op, "reinstall" | "change_password") { c.own_money()?; }
    auth::throttle(app, &format!("svcop:{id}"), 30, 5).await?;
    let (k, a) = c.actor();
    app.audit(k, a, &format!("service.{op}"), &id.to_string(), &c.ip, json!({})).await;
    if INSTANT.contains(&op) {
        let o = provision::run(app, id, op, &json!({"ip": c.ip})).await?;
        return present(app, id, o.view).await;
    }
    let mut args = json!({});
    match op {
        "change_password" => {
            let p = s(b, "password");
            let p = if p.is_empty() { htc_modules::gen_password(16) } else { p };
            if p.len() < 10 || p.len() > 64 || !p.is_ascii() || p.chars().any(|c| c.is_control() || c == '\'' || c == '"' || c == '\\' || c == ' ') { return Err(bad("mật khẩu cần 10–64 ký tự, không có dấu cách, dấu nháy hay gạch chéo ngược")); }
            args["password_enc"] = json!(app.vault.seal(&p));
        }
        "reinstall" => {
            let t = s(b, "template");
            if !t.is_empty() {
                if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM os_templates WHERE enabled AND name=$1)").bind(&t).fetch_one(&app.db).await? { return Err(bad("không có mẫu hệ điều hành này")); }
                args["template"] = json!(t);
            }
        }
        _ => {}
    }
    let mut d = app.db.acquire().await?;
    let j = jobs::enqueue(&mut d, op, Some(id), None, args, "client").await?;
    Ok(json!({"job_id": j}))
}
/// Màn hình VNC: giữ khoá quản trị ở máy chủ, chỉ trả vé dùng một lần.
pub async fn present(app: &App, sid: i64, mut v: Value) -> Res<Value> {
    if let Some(up) = v["upstream"].as_str() {
        let r = sqlx::query("SELECT v.verify_tls,v.ca_pem FROM services s JOIN servers v ON v.id=s.server_id WHERE s.id=$1").bind(sid).fetch_one(&app.db).await?;
        let enc = app.vault.seal(&json!({"upstream": up, "auth": v["auth"], "verify": r.get::<bool, _>(0), "ca": r.get::<Option<String>, _>(1)}).to_string());
        let mut d = app.db.acquire().await?;
        let t = account::one_time(&mut d, "console", sid, 2, json!({"enc": enc})).await?;
        return Ok(json!({"type": "vnc", "password": v["password"], "ws": format!("{}/api/console/ws?token={t}", app.cfg.api_url.trim_end_matches('/').replacen("http", "ws", 1))}));
    }
    if let Some(o) = v.as_object_mut() { o.remove("auth"); }
    Ok(v)
}
async fn service_op(State(app): A, c: Client, Path((id, op)): Path<(i64, String)>, b: Option<J>) -> Res { Ok(Json(do_op(&app, &c, id, &op, &b.map(|b| b.0).unwrap_or(json!({}))).await?)) }
async fn credentials(State(app): A, c: Client, Path(id): P) -> Res {
    let r = own(&app, &c, id).await?;
    let (k, a) = c.actor();
    app.audit(k, a, "service.credentials", &id.to_string(), &c.ip, json!({})).await;
    Ok(Json(json!({"username": r.get::<Option<String>, _>("username"), "password": app.vault.open_opt(r.get("password_enc"))?})))
}
async fn metrics(State(app): A, c: Client, Path(id): P, Query(q): Q) -> Res {
    own(&app, &c, id).await?;
    let h = q.get("hours").and_then(|x| x.parse::<i32>().ok()).unwrap_or(24).clamp(1, 720);
    Ok(Json(metrics_for(&app, id, h).await?))
}
pub async fn metrics_for(app: &App, id: i64, h: i32) -> Res<Value> {
    // Hạ tầng báo tổng byte cộng dồn; đổi sang byte mỗi giây, máy khởi động lại làm bộ đếm về 0 thì bỏ qua điểm đó.
    let step = (h as f64 * 3600.0 / 288.0).max(300.0);
    Ok(rows!(&app.db, "SELECT t,cpu,ram,disk,CASE WHEN i>=lag(i) OVER w THEN round((i-lag(i) OVER w)/extract(epoch FROM t-lag(t) OVER w)) END net_in,CASE WHEN o>=lag(o) OVER w THEN round((o-lag(o) OVER w)/extract(epoch FROM t-lag(t) OVER w)) END net_out FROM (SELECT to_timestamp(floor(extract(epoch FROM ts)/$3)*$3) t,round(avg(cpu)::numeric,1) cpu,round(avg(ram)::numeric,1) ram,round(avg(disk)::numeric,1) disk,max(net_in) i,max(net_out) o FROM metrics WHERE service_id=$1 AND ts>now()-make_interval(hours=>$2) GROUP BY 1) x WINDOW w AS (ORDER BY t) ORDER BY t", id, h, step))
}
async fn usage(State(app): A, c: Client, Path(id): P) -> Res { own(&app, &c, id).await?; Ok(Json(rows!(&app.db, "SELECT metric,mode,date_trunc('day',recorded_at) AS day,max(value) peak,sum(value) FILTER (WHERE mode='delta') total FROM usage_records WHERE service_id=$1 AND recorded_at>now()-interval '60 days' GROUP BY 1,2,3 ORDER BY 3", id))) }
async fn snap_create(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    let r = own(&app, &c, id).await?;
    let kind = if b["kind"] == "backup" { "backup" } else { "snapshot" };
    if !app.reg.module(r.get("module"))?.meta().client_ops.contains(&format!("{kind}_create")) { return Err(bad("dịch vụ này không hỗ trợ")); }
    if r.get::<String, _>("status") != "active" { return Err(conflict("dịch vụ chưa hoạt động")); }
    let lim = app.setting("limits").await?["snapshots"].as_i64().unwrap_or(5);
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM snapshots WHERE service_id=$1 AND kind=$2 AND status<>'failed' AND name NOT LIKE 'tự động %'").bind(id).bind(kind).fetch_one(&app.db).await? >= lim { return Err(bad(format!("tối đa {lim} bản; hãy xoá bản cũ"))); }
    let mut tx = app.db.begin().await?;
    let name = Some(s(&b, "name")).filter(|n| !n.is_empty()).unwrap_or("thủ công".into()).chars().take(60).collect::<String>();
    let sn: i64 = sqlx::query_scalar("INSERT INTO snapshots(service_id,kind,name) VALUES($1,$2,$3) RETURNING id").bind(id).bind(kind).bind(name.trim_start_matches("tự động ")).fetch_one(&mut *tx).await?;
    let j = jobs::enqueue(&mut tx, &format!("{kind}_create"), Some(id), None, json!({"snapshot_id": sn, "name": format!("cmp-{sn}")}), "client").await?;
    tx.commit().await?;
    Ok(Json(json!({"id": sn, "job_id": j})))
}
async fn snap(app: &App, c: &Client, id: i64) -> Res<sqlx::postgres::PgRow> { c.need("services")?; sqlx::query("SELECT n.id,n.service_id,n.kind,n.remote_id,n.status,s.status sst FROM snapshots n JOIN services s ON s.id=n.service_id WHERE n.id=$1 AND s.client_id=$2").bind(id).bind(c.id).fetch_optional(&app.db).await?.ok_or_else(|| not_found("không có bản này")) }
async fn snap_restore(State(app): A, c: Client, Path(id): P) -> Res {
    let r = snap(&app, &c, id).await?;
    if r.get::<String, _>("status") != "ready" || r.get::<String, _>("sst") != "active" { return Err(conflict("bản này chưa dùng được")); }
    let mut d = app.db.acquire().await?;
    let j = jobs::enqueue(&mut d, &format!("{}_restore", r.get::<String, _>("kind")), Some(r.get("service_id")), None, json!({"snapshot_id": id, "remote_id": r.get::<Option<String>, _>("remote_id")}), "client").await?;
    let (k, a) = c.actor();
    app.audit(k, a, "snapshot.restore", &id.to_string(), &c.ip, json!({})).await;
    Ok(Json(json!({"job_id": j})))
}
async fn snap_delete(State(app): A, c: Client, Path(id): P) -> Res {
    let r = snap(&app, &c, id).await?;
    if r.get::<String, _>("status") == "failed" { exec!(&app.db, "DELETE FROM snapshots WHERE id=$1", id); return ok(); }
    if r.get::<String, _>("status") != "ready" { return Err(conflict("đang tạo, hãy đợi")); }
    let mut d = app.db.acquire().await?;
    jobs::enqueue(&mut d, &format!("{}_delete", r.get::<String, _>("kind")), Some(r.get("service_id")), None, json!({"snapshot_id": id, "remote_id": r.get::<Option<String>, _>("remote_id")}), "client").await?;
    ok()
}
async fn firewall(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    let r = own(&app, &c, id).await?;
    if !app.reg.module(r.get("module"))?.meta().client_ops.iter().any(|o| o == "firewall_sync") { return Err(bad("dịch vụ này không có tường lửa")); }
    let rules = b["rules"].as_array().ok_or_else(|| bad("thiếu rules"))?;
    if rules.len() > 100 { return Err(bad("tối đa 100 luật")); }
    let mut tx = app.db.begin().await?;
    exec!(&mut *tx, "DELETE FROM firewall_rules WHERE service_id=$1", id);
    for (i, x) in rules.iter().enumerate() {
        let port = |k: &str| s(x, k).parse::<i32>().ok();
        let (f, t) = (port("port_from"), port("port_to").or(port("port_from")));
        if t < f { return Err(bad(format!("luật {}: dải cổng ngược", i + 1))); }
        exec!(&mut *tx, "INSERT INTO firewall_rules(service_id,direction,protocol,port_from,port_to,source,action,position) VALUES($1,coalesce(nullif($2,''),'in'),coalesce(nullif($3,''),'tcp'),$4,$5,coalesce(nullif($6,''),'0.0.0.0/0')::cidr,coalesce(nullif($7,''),'accept'),$8)", id, s(x, "direction"), s(x, "protocol"), f, t, s(x, "source"), s(x, "action"), i as i32);
    }
    let j = jobs::enqueue(&mut tx, "firewall_sync", Some(id), None, json!({}), "client").await?;
    tx.commit().await?;
    Ok(Json(json!({"job_id": j})))
}
async fn backup_policy(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    let r = own(&app, &c, id).await?;
    let kind = if b["kind"] == "backup" { "backup" } else { "snapshot" };
    if !app.reg.module(r.get("module"))?.meta().client_ops.contains(&format!("{kind}_create")) { return Err(bad("dịch vụ này không hỗ trợ")); }
    let maxk = app.setting("limits").await?["auto_backups"].as_i64().unwrap_or(7);
    let keep = b["keep"].as_i64().unwrap_or(7);
    if keep > maxk { return Err(bad(format!("giữ tối đa {maxk} bản"))); }
    exec!(&app.db, "INSERT INTO backup_policies(service_id,kind,every_hours,keep,enabled) VALUES($1,$2,$3,$4,$5) ON CONFLICT(service_id) DO UPDATE SET kind=$2,every_hours=$3,keep=$4,enabled=$5", id, kind, b["every_hours"].as_i64().unwrap_or(24) as i32, keep as i32, b["enabled"] != json!(false));
    ok()
}
async fn autoscale(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    own(&app, &c, id).await?;
    c.need("billing")?;
    let t = b["target_product_id"].as_i64().ok_or_else(|| bad("chọn gói đích"))?;
    if !sqlx::query_scalar::<_, bool>("SELECT $2=ANY(p.upgrade_to) FROM services s JOIN products p ON p.id=s.product_id WHERE s.id=$1").bind(id).bind(t).fetch_one(&app.db).await? { return Err(bad("không nâng lên được gói này")); }
    exec!(&app.db, "INSERT INTO autoscale_policies(service_id,target_product_id,cpu_percent,minutes,enabled) VALUES($1,$2,$3,$4,$5) ON CONFLICT(service_id) DO UPDATE SET target_product_id=$2,cpu_percent=$3,minutes=$4,enabled=$5,triggered_at=NULL", id, t, b["cpu_percent"].as_i64().unwrap_or(80) as i32, b["minutes"].as_i64().unwrap_or(10) as i32, b["enabled"] != json!(false));
    ok()
}
async fn upgrade(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    let r = own(&app, &c, id).await?;
    let pid = b["product_id"].as_i64().unwrap_or(r.get("product_id"));
    if b["quote"] == json!(true) { let mut d = app.db.acquire().await?; let mut q = orders::upgrade_quote(&app, &mut d, id, pid, &b["options"]).await?; q.as_object_mut().unwrap().remove("wholesale"); return Ok(Json(q)); }
    c.need("orders")?;
    let mut v = orders::upgrade(&app, id, pid, &b["options"], false).await?;
    if let Some(q) = v["quote"].as_object_mut() { q.remove("wholesale"); }
    Ok(Json(v))
}
async fn cancel(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    own(&app, &c, id).await?;
    c.need("orders")?;
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, c.id).await?;
    if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM cancellation_requests WHERE service_id=$1 AND status='open')").bind(id).fetch_one(&mut *tx).await? { return Err(conflict("đã có yêu cầu huỷ")); }
    exec!(&mut *tx, "INSERT INTO cancellation_requests(service_id,type,reason) VALUES($1,$2,$3)", id, if b["type"] == "immediate" { "immediate" } else { "end_of_term" }, s(&b, "reason"));
    events::emit(&mut tx, "cancellation.requested", None, json!({"service_id": id, "client_id": c.id})).await?;
    tx.commit().await?;
    let (k, a) = c.actor();
    app.audit(k, a, "service.cancel", &id.to_string(), &c.ip, b).await;
    ok()
}
async fn uncancel(State(app): A, c: Client, Path(id): P) -> Res { own(&app, &c, id).await?; exec!(&app.db, "UPDATE cancellation_requests SET status='withdrawn' WHERE service_id=$1 AND status='open'", id); ok() }
async fn rdns(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    own(&app, &c, id).await?;
    let n = need(&b, "rdns")?.to_lowercase();
    if !htc_modules::registrar::valid_domain(&n) { return Err(bad("rDNS phải là tên miền hợp lệ")); }
    if exec!(&app.db, "UPDATE ip_addresses SET rdns=$3 WHERE service_id=$1 AND host(address)=$2", id, need(&b, "address")?, n) == 0 { return Err(not_found("IP không thuộc dịch vụ này")); }
    ok()
}
// ---- Tên miền & DNS ----
async fn domains(State(app): A, c: Client) -> Res { c.need("domains")?; Ok(Json(rows!(&app.db, "SELECT id,name,status,expires_at,auto_renew,locked,privacy,recurring_amount,currency FROM domains WHERE client_id=$1 AND status<>'cancelled' ORDER BY name", c.id))) }
async fn dom(app: &App, c: &Client, id: i64) -> Res<Value> { c.need("domains")?; Ok(row!(&app.db, "SELECT d.id,d.name,d.tld,d.status,d.action,d.years,d.registered_at,d.expires_at,d.auto_renew,d.locked,d.privacy,d.nameservers,d.contacts,d.recurring_amount,d.currency,r.module FROM domains d LEFT JOIN registrars r ON r.id=d.registrar_id WHERE d.id=$1 AND d.client_id=$2", id, c.id)) }
async fn domain(State(app): A, c: Client, Path(id): P) -> Res {
    let mut v = dom(&app, &c, id).await?;
    let m = v["module"].take();
    v["ops"] = json!(app.reg.registrars.get(m.as_str().unwrap_or("manual_registrar")).map(|m| m.meta().ops).unwrap_or_default());
    v["jobs"] = rows!(&app.db, "SELECT id,kind,payload->>'op' op,status,created_at FROM jobs WHERE domain_id=$1 AND coalesce(payload->>'op','')<>'sync' ORDER BY id DESC LIMIT 5", id);
    Ok(Json(v))
}
async fn domain_put(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res { dom(&app, &c, id).await?; exec!(&app.db, "UPDATE domains SET auto_renew=coalesce($2,auto_renew) WHERE id=$1", id, b["auto_renew"].as_bool()); ok() }
async fn domain_op(State(app): A, c: Client, Path((id, op)): Path<(i64, String)>, Json(b): J) -> Res {
    let d = dom(&app, &c, id).await?;
    if d["status"] != "active" { return Err(conflict("tên miền chưa hoạt động")); }
    let mut p = json!({"op": op});
    match op.as_str() {
        "nameservers" => {
            let l: Vec<String> = b["nameservers"].as_array().map(|a| a.iter().map(|x| htc_modules::val_str(x).trim().to_lowercase()).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
            if !(2..=13).contains(&l.len()) || l.iter().any(|x| !htc_modules::registrar::valid_domain(x)) { return Err(bad("cần 2–13 nameserver hợp lệ")); }
            p["nameservers"] = json!(l);
        }
        "privacy" => p["privacy"] = json!(b["privacy"] == json!(true)),
        "contacts" => p["contact"] = b["contact"].clone(),
        "lock" | "unlock" => {}
        "epp" => {
            c.owner_only()?;
            app.audit("client", Some(c.id), "domain.epp", &id.to_string(), &c.ip, json!({})).await;
            let d = jobs::load_domain(&app, id).await?;
            let o = d.module.call(&d.reg, &d.ctx, "epp", &json!({})).await?;
            return Ok(Json(json!({"epp": o.epp, "view": o.view})));
        }
        _ => return Err(bad("thao tác không hỗ trợ")),
    }
    let mut db = app.db.acquire().await?;
    let j = jobs::enqueue(&mut db, "domain_op", None, Some(id), p, "client").await?;
    let (k, a) = c.actor();
    app.audit(k, a, &format!("domain.{op}"), &id.to_string(), &c.ip, json!({})).await;
    Ok(Json(json!({"job_id": j})))
}
async fn domain_renew(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    dom(&app, &c, id).await?;
    c.need("orders")?;
    let mut tx = app.db.begin().await?;
    let i = cycle::domain_invoice(&app, &mut tx, id, b["years"].as_i64().unwrap_or(1)).await?;
    tx.commit().await?;
    Ok(Json(json!({"invoice_id": i})))
}
async fn zones(State(app): A, c: Client) -> Res { c.need("domains")?; Ok(Json(rows!(&app.db, "SELECT z.id,z.name,z.status,z.error IS NOT NULL has_error,s.nameservers,(SELECT count(*) FROM dns_records r WHERE r.zone_id=z.id) records FROM dns_zones z LEFT JOIN servers s ON s.id=z.server_id WHERE z.client_id=$1 ORDER BY z.name", c.id))) }
async fn zone_create(State(app): A, c: Client, Json(b): J) -> Res {
    c.need("domains")?;
    feature(&app, "dns").await?;
    let n = need(&b, "name")?.to_lowercase();
    if !htc_modules::registrar::valid_domain(&n) { return Err(bad("tên miền không hợp lệ")); }
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM dns_zones WHERE client_id=$1").bind(c.id).fetch_one(&app.db).await? >= 200 { return Err(bad("tối đa 200 vùng")); }
    // Người khác đang giữ tên miền này trong hệ thống thì không được tạo vùng đè lên.
    if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM domains WHERE client_id<>$1 AND status IN ('active','processing') AND ($2=name OR $2 LIKE '%.'||name))").bind(c.id).bind(&n).fetch_one(&app.db).await? { return Err(forbidden("tên miền thuộc tài khoản khác")); }
    let dns: Vec<String> = app.reg.modules.values().map(|m| m.meta()).filter(|m| m.category == "dns").map(|m| m.id).collect();
    let mut tx = app.db.begin().await?;
    let id: i64 = sqlx::query_scalar("INSERT INTO dns_zones(client_id,server_id,name) SELECT $1,id,$2 FROM servers WHERE module=ANY($3) AND enabled ORDER BY id LIMIT 1 RETURNING id").bind(c.id).bind(&n).bind(dns).fetch_optional(&mut *tx).await?.ok_or_else(|| bad("hệ thống chưa cấu hình máy chủ DNS"))?;
    jobs::enqueue(&mut tx, "zone_sync", None, None, json!({"zone_id": id}), "client").await?;
    tx.commit().await?;
    Ok(Json(json!({"id": id})))
}
async fn zone(State(app): A, c: Client, Path(id): P) -> Res { c.need("domains")?; Ok(Json(row!(&app.db, "SELECT z.id,z.name,z.status,z.error,s.nameservers,(SELECT coalesce(json_agg(r ORDER BY r.type,r.name),'[]') FROM (SELECT name,type,content,ttl,prio FROM dns_records WHERE zone_id=z.id) r) records FROM dns_zones z LEFT JOIN servers s ON s.id=z.server_id WHERE z.id=$1 AND z.client_id=$2", id, c.id))) }
pub fn check_record(r: &Value) -> Res<(String, String, String, i32, Option<i32>)> {
    let (n, t, v) = (s(r, "name").to_lowercase(), s(r, "type").to_uppercase(), s(r, "content"));
    let ttl = s(r, "ttl").parse().unwrap_or(3600);
    let host = |h: &str| htc_modules::registrar::valid_domain(&h.trim_end_matches('.').to_lowercase().replace('_', "x"));
    let good = match t.as_str() {
        "A" => v.parse::<std::net::Ipv4Addr>().is_ok(), "AAAA" => v.parse::<std::net::Ipv6Addr>().is_ok(),
        "CNAME" | "NS" | "MX" | "PTR" | "ALIAS" => host(&v),
        "TXT" => v.len() <= 2048 && !v.contains(['\n', '\r']), "CAA" => v.split_whitespace().count() >= 3,
        "SRV" => { let p: Vec<&str> = v.split_whitespace().collect(); p.len() == 3 && p[0].parse::<u16>().is_ok() && p[1].parse::<u16>().is_ok() && host(p[2]) }
        _ => return Err(bad(format!("không hỗ trợ bản ghi {t}"))),
    };
    if !good { return Err(bad(format!("{t} {n}: giá trị `{v}` không hợp lệ"))); }
    if !(n.is_empty() || n == "@" || n.split('.').all(|l| l == "*" || (!l.is_empty() && l.len() <= 63 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')))) { return Err(bad(format!("tên bản ghi `{n}` không hợp lệ"))); }
    if t == "CNAME" && (n.is_empty() || n == "@") { return Err(bad("không đặt CNAME ở gốc tên miền")); }
    let prio = if matches!(t.as_str(), "MX" | "SRV") { Some(s(r, "prio").parse().unwrap_or(10)) } else { None };
    Ok((if n.is_empty() { "@".into() } else { n }, t, v, ttl, prio))
}
async fn zone_put(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    c.need("domains")?;
    let rs = b["records"].as_array().ok_or_else(|| bad("thiếu records"))?;
    if rs.len() > 1000 { return Err(bad("tối đa 1000 bản ghi")); }
    let recs = rs.iter().map(check_record).collect::<Res<Vec<_>>>()?;
    if let Some(x) = recs.iter().find(|x| x.1 == "CNAME" && recs.iter().filter(|y| y.0 == x.0).count() > 1) { return Err(bad(format!("`{}` có CNAME thì không được có bản ghi khác", x.0))); }
    let mut tx = app.db.begin().await?;
    sqlx::query("SELECT 1 FROM dns_zones WHERE id=$1 AND client_id=$2 FOR UPDATE").bind(id).bind(c.id).fetch_optional(&mut *tx).await?.ok_or_else(|| not_found("không có vùng này"))?;
    exec!(&mut *tx, "DELETE FROM dns_records WHERE zone_id=$1", id);
    for r in recs { exec!(&mut *tx, "INSERT INTO dns_records(zone_id,name,type,content,ttl,prio) VALUES($1,$2,$3,$4,$5,$6)", id, r.0, r.1, r.2, r.3, r.4); }
    let j = jobs::enqueue(&mut tx, "zone_sync", None, None, json!({"zone_id": id}), "client").await?;
    tx.commit().await?;
    Ok(Json(json!({"job_id": j})))
}
async fn zone_delete(State(app): A, c: Client, Path(id): P) -> Res {
    c.need("domains")?;
    let mut tx = app.db.begin().await?;
    if exec!(&mut *tx, "UPDATE dns_zones SET status='deleting' WHERE id=$1 AND client_id=$2", id, c.id) == 0 { return Err(not_found("không có vùng này")); }
    jobs::enqueue(&mut tx, "zone_delete", None, None, json!({"zone_id": id}), "client").await?;
    tx.commit().await?;
    ok()
}
// ---- Tiền ----
async fn invoices(State(app): A, c: Client) -> Res { c.need("billing")?; Ok(Json(rows!(&app.db, "SELECT id,number,kind,status,total,paid,currency,due_at,paid_at,created_at FROM invoices WHERE client_id=$1 AND status<>'draft' ORDER BY id DESC LIMIT 500", c.id))) }
pub async fn invoice_json(app: &App, id: i64, client: Option<i64>) -> Res<Value> {
    let mut v = row!(&app.db, "SELECT i.*,jsonb_build_object('name',trim(c.last_name||' '||c.first_name),'company',c.company,'tax_id',c.tax_id,'email',c.email,'phone',c.phone,'address',c.address,'city',c.city,'country',c.country) client FROM invoices i JOIN clients c ON c.id=i.client_id WHERE i.id=$1 AND ($2::bigint IS NULL OR (i.client_id=$2 AND i.status<>'draft'))", id, client);
    v["items"] = rows!(&app.db, "SELECT id,kind,service_id,domain_id,description,qty,unit_price,amount,taxable FROM invoice_items WHERE invoice_id=$1 ORDER BY id", id);
    v["transactions"] = rows!(&app.db, "SELECT gateway,reference,amount,currency,created_at FROM transactions WHERE invoice_id=$1 ORDER BY id", id);
    let co = app.setting("company").await?;
    v["seller"] = json!({"name": co["name"], "address": co["address"], "tax_id": co["tax_id"], "email": co["email"], "phone": co["phone"]});
    if client.is_some() { v.as_object_mut().unwrap().remove("notes"); }
    Ok(v)
}
async fn invoice_get(State(app): A, c: Client, Path(id): P) -> Res {
    c.need("billing")?;
    let mut v = invoice_json(&app, id, Some(c.id)).await?;
    v["gateways"] = if v["status"] == "unpaid" { pay::gateways(&app, v["currency"].as_str().unwrap_or("")).await? } else { json!([]) };
    Ok(Json(v))
}
async fn pay_wallet(State(app): A, c: Client, Path(id): P) -> Res {
    c.need("billing")?;
    c.own_money()?;
    let mut tx = app.db.begin().await?;
    sqlx::query("SELECT 1 FROM invoices WHERE id=$1 AND client_id=$2").bind(id).bind(c.id).fetch_one(&mut *tx).await?;
    if !invoice::pay_from_wallet(&app, &mut tx, id, false).await? { return Err(payment("ví không đủ tiền, hãy nạp thêm")); }
    tx.commit().await?;
    ok()
}
async fn wallet(State(app): A, c: Client) -> Res {
    c.need("billing")?;
    let mut d = app.db.acquire().await?;
    let cur: String = sqlx::query_scalar("SELECT currency FROM clients WHERE id=$1").bind(c.id).fetch_one(&mut *d).await?;
    Ok(Json(json!({"currency": cur, "balance": ledger::balance(&mut d, c.id, &cur).await?, "min_topup": app.setting("billing").await?["min_topup"][&cur], "hourly_burn": sqlx::query_scalar::<_, Decimal>("SELECT coalesce(sum(recurring_amount),0) FROM services WHERE client_id=$1 AND status='active' AND cycle='hourly'").bind(c.id).fetch_one(&mut *d).await?,
        "entries": rows!(&mut *d, "SELECT id,description,amount,currency,created_at,sum(amount) OVER (PARTITION BY currency ORDER BY id) balance FROM ledger_entries WHERE client_id=$1 AND account='wallet' ORDER BY id DESC LIMIT 300", c.id)})))
}
async fn topup(State(app): A, c: Client, Json(b): J) -> Res { c.need("billing")?; auth::throttle(&app, &format!("topup:{}", c.id), 20, 60).await?; let mut tx = app.db.begin().await?; let i = cycle::topup_invoice(&app, &mut tx, c.id, num(&b["amount"])).await?; tx.commit().await?; Ok(Json(json!({"invoice_id": i}))) }
async fn voucher(State(app): A, c: Client, Json(b): J) -> Res {
    c.need("billing")?;
    auth::throttle(&app, &format!("voucher:{}", c.id), 10, 60).await?;
    let mut tx = app.db.begin().await?;
    let r = sqlx::query("UPDATE vouchers v SET used_by=$2,used_at=now() FROM clients k WHERE v.code=$1 AND v.used_by IS NULL AND (v.expires_at IS NULL OR v.expires_at>now()) AND k.id=$2 AND k.currency=v.currency RETURNING v.id,v.amount,v.currency").bind(need(&b, "code")?).bind(c.id).fetch_optional(&mut *tx).await?.ok_or_else(|| bad("phiếu không đúng, đã dùng hoặc khác tiền tệ"))?;
    let (id, amt): (i64, Decimal) = (r.get(0), r.get(1));
    ledger::post(&mut tx, &format!("voucher:{id}"), r.get(2), "Phiếu nạp tiền", Some(("voucher", id)), &[ledger::e("wallet", Some(c.id), amt), ledger::e("expense:voucher", None, -amt)]).await?;
    tx.commit().await?;
    Ok(Json(json!({"amount": amt})))
}
async fn auto_topup(State(app): A, c: Client, Json(b): J) -> Res { c.need("billing")?; exec!(&app.db, "UPDATE clients SET auto_topup=$2 WHERE id=$1", c.id, json!({"enabled": b["enabled"] == json!(true), "threshold": num(&b["threshold"]), "amount": num(&b["amount"])})); ok() }
async fn quotes(State(app): A, c: Client) -> Res { c.need("billing")?; Ok(Json(rows!(&app.db, "SELECT id,number,subject,currency,items,status,valid_until,invoice_id,created_at FROM quotes WHERE client_id=$1 AND status<>'draft' ORDER BY id DESC", c.id))) }
async fn quote_answer(State(app): A, c: Client, Path((id, ans)): Path<(i64, String)>) -> Res {
    c.need("billing")?;
    let mut tx = app.db.begin().await?;
    let r = sqlx::query("UPDATE quotes SET status=$3 WHERE id=$1 AND client_id=$2 AND status='sent' AND (valid_until IS NULL OR valid_until>now()) RETURNING currency,items,subject").bind(id).bind(c.id).bind(match ans.as_str() { "accept" => "accepted", "decline" => "declined", _ => return Err(bad("chọn accept hoặc decline")) }).fetch_optional(&mut *tx).await?.ok_or_else(|| bad("báo giá không còn hiệu lực"))?;
    let mut inv = None;
    if ans == "accept" {
        let cur = price::currency(&mut tx, r.get(0)).await?;
        let its: Vec<_> = r.get::<Value, _>(1).as_array().unwrap_or(&vec![]).iter().map(|x| { let q = if x["qty"].is_null() { Decimal::ONE } else { num(&x["qty"]) }; let mut i = invoice::Item::new("custom", s(x, "description"), cur.round(q * num(&x["price"]))); i.qty = q; i }).collect();
        let i = invoice::create(&app, &mut tx, c.id, &cur, "invoice", chrono::Utc::now() + chrono::Duration::days(7), &its, Some(&r.get::<String, _>(2))).await?;
        exec!(&mut *tx, "UPDATE quotes SET invoice_id=$2 WHERE id=$1", id, i);
        inv = Some(i);
    }
    tx.commit().await?;
    Ok(Json(json!({"invoice_id": inv})))
}
// ---- Hỗ trợ ----
async fn departments(State(app): A, _: Client) -> Res { Ok(Json(rows!(&app.db, "SELECT id,name,description FROM departments WHERE NOT hidden ORDER BY sort,id"))) }
async fn tickets(State(app): A, c: Client) -> Res { c.need("tickets")?; Ok(Json(rows!(&app.db, "SELECT t.id,t.number,t.subject,t.status,t.priority,d.name department,t.last_reply_at,t.created_at FROM tickets t JOIN departments d ON d.id=t.department_id WHERE t.client_id=$1 ORDER BY t.last_reply_at DESC LIMIT 300", c.id))) }
pub async fn open_ticket(app: &App, c: &Client, b: &Value) -> Res<Value> {
    c.need("tickets")?;
    auth::throttle(app, &format!("ticket:{}", c.id), 10, 60).await?;
    let (subj, body) = (need(b, "subject")?, need(b, "body")?);
    if subj.chars().count() > 200 || body.len() > 50_000 { return Err(bad("nội dung quá dài")); }
    let sid = b["service_id"].as_i64();
    if let Some(i) = sid { own(app, c, i).await?; }
    let mut tx = app.db.begin().await?;
    let r = sqlx::query("INSERT INTO tickets(number,client_id,department_id,service_id,subject,priority) SELECT nextval('ticket_number_seq')::text,$1,id,$3,$4,$5 FROM departments WHERE ($2::bigint IS NULL OR id=$2) AND NOT hidden ORDER BY sort,id LIMIT 1 RETURNING id,number").bind(c.id).bind(b["department_id"].as_i64()).bind(sid).bind(&subj).bind(match s(b, "priority").as_str() { "low" => "low", "high" => "high", "urgent" => "urgent", _ => "normal" }).fetch_optional(&mut *tx).await?.ok_or_else(|| bad("phòng ban không hợp lệ"))?;
    let (id, n): (i64, String) = (r.get(0), r.get(1));
    say(&mut tx, c, id, &body).await?;
    events::emit(&mut tx, "ticket.created", None, json!({"ticket_id": id, "number": n, "subject": subj, "client_id": c.id})).await?;
    tx.commit().await?;
    Ok(json!({"id": id, "number": n}))
}
async fn say(d: &mut sqlx::PgConnection, c: &Client, id: i64, body: &str) -> Res<()> { exec!(d, "INSERT INTO ticket_messages(ticket_id,author_kind,author_id,author_name,body) SELECT $1,'client',id,coalesce((SELECT name FROM client_contacts WHERE id=$4),nullif(trim(last_name||' '||first_name),''),email),$3 FROM clients WHERE id=$2", id, c.id, body, c.contact_id); Ok(()) }
async fn ticket_create(State(app): A, c: Client, Json(b): J) -> Res { Ok(Json(open_ticket(&app, &c, &b).await?)) }
async fn ticket(State(app): A, c: Client, Path(id): P) -> Res { c.need("tickets")?; Ok(Json(row!(&app.db, "SELECT t.id,t.number,t.subject,t.status,t.priority,t.rating,t.service_id,d.name department,t.created_at,(SELECT coalesce(json_agg(m ORDER BY m.id),'[]') FROM (SELECT id,author_kind,author_name,body,created_at FROM ticket_messages WHERE ticket_id=t.id AND NOT internal) m) messages FROM tickets t JOIN departments d ON d.id=t.department_id WHERE t.id=$1 AND t.client_id=$2", id, c.id))) }
async fn ticket_reply(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res {
    c.need("tickets")?;
    let body = need(&b, "body")?;
    if body.len() > 50_000 { return Err(bad("nội dung quá dài")); }
    auth::throttle(&app, &format!("treply:{}", c.id), 30, 10).await?;
    let mut tx = app.db.begin().await?;
    let n: String = sqlx::query_scalar("UPDATE tickets SET status='customer_reply',last_reply_at=now(),closed_at=NULL WHERE id=$1 AND client_id=$2 RETURNING number").bind(id).bind(c.id).fetch_one(&mut *tx).await?;
    say(&mut tx, &c, id, &body).await?;
    events::emit(&mut tx, "ticket.customer_reply", None, json!({"ticket_id": id, "number": n})).await?;
    tx.commit().await?;
    ok()
}
async fn ticket_close(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res { c.need("tickets")?; if exec!(&app.db, "UPDATE tickets SET status='closed',closed_at=coalesce(closed_at,now()),rating=coalesce($3,rating) WHERE id=$1 AND client_id=$2", id, c.id, b["rating"].as_i64().map(|r| r as i32)) == 0 { return Err(not_found("không có phiếu này")); } ok() }
// ---- Khoá ----
async fn keys(State(app): A, c: Client) -> Res { Ok(Json(rows!(&app.db, "SELECT id,name,fingerprint,created_at FROM ssh_keys WHERE client_id=$1 ORDER BY id", c.id))) }
async fn key_add(State(app): A, c: Client, Json(b): J) -> Res {
    use base64::Engine;
    use sha2::Digest;
    c.need("services")?;
    let k = need(&b, "public_key")?;
    let p: Vec<&str> = k.split_whitespace().collect();
    let raw = p.get(1).and_then(|x| base64::engine::general_purpose::STANDARD.decode(x).ok()).filter(|r| r.len() > 32);
    if k.contains(['\n', '\r', '\'', '"', '`', '$', '\\']) || k.len() > 8000 || !["ssh-ed25519", "ssh-rsa", "ecdsa-sha2-nistp256", "ecdsa-sha2-nistp384", "ecdsa-sha2-nistp521", "sk-ssh-ed25519@openssh.com"].contains(&p.first().copied().unwrap_or("")) { return Err(bad("khoá công khai SSH không hợp lệ")); }
    let fp = format!("SHA256:{}", base64::engine::general_purpose::STANDARD_NO_PAD.encode(sha2::Sha256::digest(raw.ok_or_else(|| bad("khoá công khai SSH không hợp lệ"))?)));
    let id: i64 = sqlx::query_scalar("INSERT INTO ssh_keys(client_id,name,public_key,fingerprint) VALUES($1,$2,$3,$4) RETURNING id").bind(c.id).bind(need(&b, "name")?).bind(&k).bind(&fp).fetch_one(&app.db).await?;
    Ok(Json(json!({"id": id, "fingerprint": fp})))
}
async fn key_del(State(app): A, c: Client, Path(id): P) -> Res { c.need("services")?; exec!(&app.db, "DELETE FROM ssh_keys WHERE id=$1 AND client_id=$2", id, c.id); ok() }
pub const CLIENT_SCOPES: &[&str] = &["services", "domains", "orders", "billing", "tickets", "account", "ai"];
fn scopes(b: &Value, k: &str) -> Res<Vec<String>> { let v: Vec<String> = b[k].as_array().map(|a| a.iter().map(htc_modules::val_str).collect()).unwrap_or_default(); if v.is_empty() || v.iter().any(|x| !CLIENT_SCOPES.contains(&x.as_str())) { return Err(bad(format!("chọn quyền trong: {}", CLIENT_SCOPES.join(", ")))); } Ok(v) }
async fn apikeys(State(app): A, c: Client) -> Res { c.owner_only()?; Ok(Json(rows!(&app.db, "SELECT id,name,prefix,scopes,ip_allow,expires_at,last_used_at,created_at FROM api_keys WHERE kind='client' AND subject_id=$1 ORDER BY id DESC", c.id))) }
async fn apikey_add(State(app): A, c: Client, Json(b): J) -> Res {
    c.owner_only()?;
    let t = crypto::token("cmpk_");
    let ips: Vec<String> = b["ip_allow"].as_array().map(|a| a.iter().map(htc_modules::val_str).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
    if ips.iter().any(|i| i.parse::<std::net::IpAddr>().is_err()) { return Err(bad("IP không hợp lệ")); }
    exec!(&app.db, "INSERT INTO api_keys(kind,subject_id,name,prefix,key_hash,scopes,ip_allow,expires_at) VALUES('client',$1,$2,$3,$4,$5,$6,CASE WHEN $7::int>0 THEN now()+make_interval(days=>$7::int) END)", c.id, need(&b, "name")?, &t[..12], crypto::sha(&t), scopes(&b, "scopes")?, ips, b["days"].as_i64().unwrap_or(0) as i32);
    app.audit("client", Some(c.id), "apikey.create", &t[..12], &c.ip, json!({})).await;
    Ok(Json(json!({"key": t})))
}
async fn apikey_del(State(app): A, c: Client, Path(id): P) -> Res { c.owner_only()?; exec!(&app.db, "DELETE FROM api_keys WHERE id=$1 AND kind='client' AND subject_id=$2", id, c.id); ok() }
async fn contacts(State(app): A, c: Client) -> Res { c.owner_only()?; Ok(Json(rows!(&app.db, "SELECT id,name,email,phone,permissions,active FROM client_contacts WHERE client_id=$1 ORDER BY id", c.id))) }
async fn contact_add(State(app): A, c: Client, Json(b): J) -> Res {
    c.owner_only()?;
    let p = need(&b, "password")?;
    auth::check_new_password(&p)?;
    exec!(&app.db, "INSERT INTO client_contacts(client_id,name,email,phone,password_hash,permissions) VALUES($1,$2,lower($3),$4,$5,$6)", c.id, need(&b, "name")?, need(&b, "email")?, s(&b, "phone"), crypto::hash_password(p).await?, scopes(&b, "permissions")?);
    ok()
}
async fn contact_del(State(app): A, c: Client, Path(id): P) -> Res { c.owner_only()?; exec!(&app.db, "DELETE FROM sessions WHERE contact_id=(SELECT id FROM client_contacts WHERE id=$1 AND client_id=$2)", id, c.id); exec!(&app.db, "DELETE FROM client_contacts WHERE id=$1 AND client_id=$2", id, c.id); ok() }
async fn aikey_del(State(app): A, c: Client, Path(id): P) -> Res { c.need("ai")?; exec!(&app.db, "DELETE FROM ai_keys WHERE id=$1 AND client_id=$2", id, c.id); ok() }
async fn ai_usage(State(app): A, c: Client) -> Res { c.need("ai")?; Ok(Json(rows!(&app.db, "SELECT date_trunc('day',created_at) AS day,model,sum(tokens_in) tokens_in,sum(tokens_out) tokens_out,sum(cost) cost,sum(credits) credits,currency,count(*) calls FROM ai_usage WHERE client_id=$1 AND created_at>now()-interval '31 days' GROUP BY day,model,currency ORDER BY 1 DESC", c.id))) }
async fn affiliate(State(app): A, c: Client) -> Res { feature(&app, "affiliate").await?; Ok(Json(first(rows!(&app.db, "SELECT a.code,a.percent,a.clicks,(SELECT count(*) FROM clients WHERE referred_by=a.id) signups,(SELECT coalesce(json_agg(k ORDER BY k.id DESC),'[]') FROM (SELECT id,amount,currency,status,created_at FROM affiliate_commissions WHERE affiliate_id=a.id ORDER BY id DESC LIMIT 100) k) commissions FROM affiliates a WHERE client_id=$1", c.id)))) }
async fn affiliate_join(State(app): A, c: Client) -> Res { feature(&app, "affiliate").await?; exec!(&app.db, "INSERT INTO affiliates(client_id,code,percent) VALUES($1,$2,$3) ON CONFLICT(client_id) DO NOTHING", c.id, crypto::token("")[..10].replace(['-', '_'], "x").to_uppercase(), num(&app.setting("affiliate").await?["percent"])); affiliate(State(app), c).await }
async fn downloads(State(app): A, c: Client) -> Res { Ok(Json(rows!(&app.db, "SELECT id,title,category,url,description FROM downloads d WHERE cardinality(product_ids)=0 OR EXISTS(SELECT 1 FROM services s WHERE s.client_id=$1 AND s.status='active' AND s.product_id=ANY(d.product_ids)) ORDER BY category,title", c.id))) }
async fn activity(State(app): A, c: Client) -> Res { c.owner_only()?; Ok(Json(rows!(&app.db, "SELECT action,target,ip,actor_kind,created_at FROM audit_log WHERE (actor_kind='client' AND actor_id=$1) OR (actor_kind='staff_as_client' AND target=$1::text) ORDER BY id DESC LIMIT 100", c.id))) }
// ---- VPC & Auto Scaling ----
async fn vpcs(State(app): A, c: Client) -> Res { c.need("services")?; Ok(Json(rows!(&app.db, "SELECT v.id,v.name,v.cidr::text,v.status,s.location,v.data->'members' members FROM vpcs v LEFT JOIN servers s ON s.id=v.server_id WHERE v.client_id=$1 ORDER BY v.id", c.id))) }
/// Mạng riêng nằm trên một máy chủ: chỉ nối được các máy cùng máy chủ đó.
async fn vpc_add(State(app): A, c: Client, Json(b): J) -> Res {
    c.need("services")?;
    let r = own(&app, &c, b["service_id"].as_i64().ok_or_else(|| bad("chọn máy đầu tiên"))?).await?;
    let srv: i64 = r.get::<Option<i64>, _>("server_id").ok_or_else(|| bad("máy chưa sẵn sàng"))?;
    if !app.reg.module(r.get("module"))?.meta().supports("vpc_create") { return Err(bad("loại máy này chưa hỗ trợ mạng riêng")); }
    let cidr = Some(s(&b, "cidr")).filter(|x| !x.is_empty()).unwrap_or("10.10.0.0/24".into());
    if !sqlx::query_scalar::<_, bool>("SELECT $1::cidr <<= ANY(ARRAY['10.0.0.0/8','172.16.0.0/12','192.168.0.0/16']::cidr[]) AND masklen($1::cidr) BETWEEN 16 AND 28").bind(&cidr).fetch_one(&app.db).await? { return Err(bad("dải phải thuộc 10/8, 172.16/12 hoặc 192.168/16, từ /16 đến /28")); }
    let id: i64 = sqlx::query_scalar("INSERT INTO vpcs(client_id,server_id,name,cidr,data) VALUES($1,$2,$3,$4::cidr,'{\"members\":[]}') RETURNING id").bind(c.id).bind(srv).bind(need(&b, "name")?).bind(&cidr).fetch_one(&app.db).await?;
    match provision::server_call(&app, srv, "vpc_create", &json!({"vpc_id": id, "cidr": cidr})).await {
        Ok(_) => { exec!(&app.db, "UPDATE vpcs SET status='active' WHERE id=$1", id); Ok(Json(json!({"id": id}))) }
        Err(e) => { exec!(&app.db, "DELETE FROM vpcs WHERE id=$1", id); Err(e.into()) }
    }
}
async fn vpc_get(app: &App, c: &Client, id: i64) -> Res<(i64, Vec<i64>)> { c.need("services")?; let r = sqlx::query("SELECT server_id,data FROM vpcs WHERE id=$1 AND client_id=$2").bind(id).bind(c.id).fetch_one(&app.db).await?; Ok((r.get(0), r_ids(&r.get::<Value, _>(1)["members"]))) }
async fn vpc_op(State(app): A, c: Client, Path((id, op, sid)): Path<(i64, String, i64)>) -> Res {
    let (srv, mut m) = vpc_get(&app, &c, id).await?;
    let r = own(&app, &c, sid).await?;
    if r.get::<Option<i64>, _>("server_id") != Some(srv) { return Err(bad("máy nằm ở máy chủ khác với mạng này")); }
    match op.as_str() { "attach" if !m.contains(&sid) => m.push(sid), "detach" if m.contains(&sid) => m.retain(|x| *x != sid), "attach" | "detach" => return ok(), _ => return Err(bad("chọn attach hoặc detach")) }
    provision::run(&app, sid, &format!("vpc_{op}"), &json!({"vpc_id": id})).await?;
    exec!(&app.db, "UPDATE vpcs SET data=jsonb_build_object('members',$2::jsonb) WHERE id=$1", id, json!(m));
    ok()
}
async fn vpc_del(State(app): A, c: Client, Path(id): P) -> Res {
    let (srv, m) = vpc_get(&app, &c, id).await?;
    if !m.is_empty() { return Err(conflict("hãy tháo hết máy ra khỏi mạng trước")); }
    provision::server_call(&app, srv, "vpc_delete", &json!({"vpc_id": id})).await?;
    exec!(&app.db, "DELETE FROM vpcs WHERE id=$1", id);
    ok()
}
async fn asgs(State(app): A, c: Client) -> Res { c.need("services")?; Ok(Json(rows!(&app.db, "SELECT g.id,g.name,g.product_id,p.name product,g.options,g.min_size,g.max_size,g.cpu_up,g.cpu_down,g.cooldown_minutes,g.enabled,(SELECT coalesce(json_agg(json_build_object('id',s.id,'status',s.status,'ips',s.ips)),'[]') FROM services s WHERE s.data->>'asg_id'=g.id::text AND s.status NOT IN ('terminated','cancelled')) members FROM autoscale_groups g JOIN products p ON p.id=g.product_id WHERE g.client_id=$1 ORDER BY g.id", c.id))) }
async fn asg_save(app: &App, c: &Client, id: Option<i64>, b: &Value) -> Res {
    c.need("orders")?;
    let n = |k: &str, d: i64| b[k].as_i64().or(s(b, k).parse().ok()).unwrap_or(d) as i32;
    let pid = b["product_id"].as_i64().ok_or_else(|| bad("chọn gói"))?;
    if n("max_size", 3) > 20 { return Err(bad("tối đa 20 máy một nhóm")); }
    if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM products p WHERE id=$1 AND NOT archived AND EXISTS(SELECT 1 FROM jsonb_each(pricing) e WHERE e.value ? 'hourly'))").bind(pid).fetch_one(&app.db).await? { return Err(bad("nhóm Auto Scaling chỉ dùng gói tính theo giờ")); }
    let id: i64 = sqlx::query_scalar(if id.is_some() { "UPDATE autoscale_groups SET name=$3,product_id=$4,options=$5,min_size=$6,max_size=$7,cpu_up=$8,cpu_down=$9,cooldown_minutes=$10,enabled=$11 WHERE id=$1 AND client_id=$2 RETURNING id" } else { "INSERT INTO autoscale_groups(client_id,name,product_id,options,min_size,max_size,cpu_up,cpu_down,cooldown_minutes,enabled) SELECT $2,$3,$4,$5,$6,$7,$8,$9,$10,$11 WHERE $1::bigint IS NULL RETURNING id" })
        .bind(id).bind(c.id).bind(need(b, "name")?).bind(pid).bind(if b["options"].is_object() { b["options"].clone() } else { json!({}) }).bind(n("min_size", 1)).bind(n("max_size", 3)).bind(n("cpu_up", 75)).bind(n("cpu_down", 25)).bind(n("cooldown_minutes", 10).clamp(5, 1440)).bind(b["enabled"] != json!(false)).fetch_one(&app.db).await?;
    Ok(Json(json!({"id": id})))
}
async fn asg_add(State(app): A, c: Client, Json(b): J) -> Res { asg_save(&app, &c, None, &b).await }
async fn asg_put(State(app): A, c: Client, Path(id): P, Json(b): J) -> Res { asg_save(&app, &c, Some(id), &b).await }
async fn asg_del(State(app): A, c: Client, Path(id): P) -> Res {
    c.need("orders")?;
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM services WHERE client_id=$2 AND data->>'asg_id'=$1::text AND status NOT IN ('terminated','cancelled')").bind(id).bind(c.id).fetch_one(&app.db).await? > 0 { return Err(conflict("nhóm còn máy; đặt tối thiểu 0 và huỷ các máy trước")); }
    exec!(&app.db, "DELETE FROM autoscale_groups WHERE id=$1 AND client_id=$2", id, c.id);
    ok()
}
// ---- Đại lý ----
async fn rs(app: &App, c: &Client) -> Res<i64> { c.need("reseller")?; feature(app, "reseller").await?; sqlx::query_scalar("SELECT id FROM resellers WHERE client_id=$1 AND status='active'").bind(c.id).fetch_optional(&app.db).await?.ok_or_else(|| forbidden("tài khoản chưa là đại lý")) }
async fn rs_home(State(app): A, c: Client) -> Res {
    let r = rs(&app, &c).await?;
    let mut v = row!(&app.db, "SELECT id,name,domain,logo_url,primary_color,support_email,discount_percent,ai_markup_percent,(SELECT count(*) FROM clients WHERE reseller_id=r.id) clients,(SELECT count(*) FROM services s JOIN clients k ON k.id=s.client_id WHERE k.reseller_id=r.id AND s.status='active') services,(SELECT coalesce(sum(amount),0) FROM ledger_entries WHERE client_id=r.client_id AND account='wallet' AND idem_key LIKE 'margin:%' AND created_at>=date_trunc('month',now())) margin FROM resellers r WHERE id=$1", r);
    v["cname"] = json!(url::Url::parse(&app.cfg.portal_url).ok().and_then(|u| u.host_str().map(String::from)));
    Ok(Json(v))
}
async fn rs_put(State(app): A, c: Client, Json(b): J) -> Res {
    c.owner_only()?;
    let r = rs(&app, &c).await?;
    let col = s(&b, "primary_color");
    if !col.is_empty() && !(col.len() == 7 && col.starts_with('#') && col[1..].chars().all(|c| c.is_ascii_hexdigit())) { return Err(bad("màu phải dạng #rrggbb")); }
    let logo = s(&b, "logo_url");
    if !logo.is_empty() && !logo.starts_with("https://") { return Err(bad("logo phải là địa chỉ https")); }
    exec!(&app.db, "UPDATE resellers SET name=coalesce(nullif($2,''),name),logo_url=nullif($3,''),primary_color=coalesce(nullif($4,''),primary_color),support_email=nullif($5,''),ai_markup_percent=least(greatest(coalesce($6::text::numeric,ai_markup_percent),0),500) WHERE id=$1", r, s(&b, "name"), logo, col, s(&b, "support_email"), if b["ai_markup_percent"].is_null() { None } else { Some(num(&b["ai_markup_percent"]).to_string()) });
    ok()
}
async fn rs_clients(State(app): A, c: Client) -> Res { let r = rs(&app, &c).await?; Ok(Json(rows!(&app.db, "SELECT k.id,k.email,k.first_name,k.last_name,k.company,k.status,k.created_at,(SELECT count(*) FROM services s WHERE s.client_id=k.id AND s.status='active') services,(SELECT coalesce(sum(total-paid),0) FROM invoices i WHERE i.client_id=k.id AND i.status='unpaid' AND i.kind='invoice') due FROM clients k WHERE k.reseller_id=$1 ORDER BY k.id DESC LIMIT 1000", r))) }
async fn rs_client_add(State(app): A, c: Client, Json(b): J) -> Res { let r = rs(&app, &c).await?; let p = s(&b, "password"); Ok(Json(json!({"id": account::create_client(&app, &b, Some(r), Some(p).filter(|p| !p.is_empty())).await?}))) }
async fn rs_login(State(app): A, c: Client, Path(id): P) -> Res {
    c.owner_only()?;
    let r = rs(&app, &c).await?;
    sqlx::query("SELECT 1 FROM clients WHERE id=$1 AND reseller_id=$2").bind(id).bind(r).fetch_optional(&app.db).await?.ok_or_else(|| not_found("không phải khách của bạn"))?;
    let mut d = app.db.acquire().await?;
    let t = account::one_time(&mut d, "login_as", id, 2, json!({"reseller_id": r})).await?;
    app.audit("client", Some(c.id), "reseller.login_as", &id.to_string(), &c.ip, json!({})).await;
    Ok(Json(json!({"token": t})))
}
async fn rs_prices(State(app): A, c: Client) -> Res { let r = rs(&app, &c).await?; Ok(Json(rows!(&app.db, "SELECT p.id,p.name,g.name group_name,p.pricing base,x.pricing retail,coalesce(x.hidden,false) hidden,r.discount_percent FROM products p JOIN product_groups g ON g.id=p.group_id CROSS JOIN resellers r LEFT JOIN reseller_prices x ON x.product_id=p.id AND x.reseller_id=r.id WHERE r.id=$1 AND p.reseller_visible AND NOT p.archived AND NOT p.hidden ORDER BY g.sort,p.sort,p.id", r))) }
async fn rs_price_put(State(app): A, c: Client, Path(pid): P, Json(b): J) -> Res {
    let r = rs(&app, &c).await?;
    let p = if b["pricing"].is_object() { b["pricing"].clone() } else { json!({}) };
    price::validate(&p)?;
    let q = sqlx::query("SELECT p.pricing,r.discount_percent FROM products p,resellers r WHERE p.id=$1 AND r.id=$2 AND p.reseller_visible AND NOT p.archived").bind(pid).bind(r).fetch_one(&app.db).await?;
    let (base, pc): (Value, Decimal) = (q.get(0), q.get(1));
    for (cur, cs) in p.as_object().unwrap() { for (cy, v) in cs.as_object().unwrap() {
        let Some(bv) = base[cur].get(cy) else { return Err(bad(format!("sản phẩm không bán {cur}/{cy}"))) };
        let floor = num(&bv["price"]) - price::pct(num(&bv["price"]), pc);
        if num(&v["price"]) < floor { return Err(bad(format!("{cur}/{cy}: giá bán không được thấp hơn giá sỉ {}", floor.normalize()))); }
    } }
    exec!(&app.db, "INSERT INTO reseller_prices(reseller_id,product_id,pricing,hidden) VALUES($1,$2,$3,$4) ON CONFLICT(reseller_id,product_id) DO UPDATE SET pricing=$3,hidden=$4", r, pid, p, b["hidden"] == json!(true));
    ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dns_records() {
        let r = |t: &str, n: &str, v: &str| check_record(&json!({"type": t, "name": n, "content": v}));
        assert!(r("A", "www", "1.2.3.4").is_ok());
        assert!(r("A", "www", "1.2.3").is_err());
        assert!(r("CNAME", "@", "a.vn").is_err());
        assert!(r("TXT", "_dmarc", "v=DMARC1").is_ok());
        assert!(r("SRV", "_sip._tcp", "5 5060 sip.a.vn").is_ok());
        assert!(r("MX", "@", "mail.a.vn").is_ok());
        assert!(r("A", "a b", "1.2.3.4").is_err());
    }
}
