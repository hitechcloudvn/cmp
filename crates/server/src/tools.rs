//! Công cụ dùng chung cho AI Chat, trợ lý quản trị và máy chủ MCP. Quyền kiểm ở từng công cụ, không dựa vào AI.
use crate::{auth::{Client, Staff}, error::*, jobs, routes::client as cl, rows, state::App};
use serde_json::{json, Value};

pub enum Actor { C(Client), S(Staff) }
pub struct Tool { pub name: &'static str, pub desc: &'static str, pub params: Value, /// Thay đổi dữ liệu: phải có người xác nhận.
    pub write: bool }
fn t(name: &'static str, desc: &'static str, write: bool, props: Value, req: &[&str]) -> Tool { Tool { name, desc, write, params: json!({"type": "object", "properties": props, "required": req, "additionalProperties": false}) } }
pub fn list(a: &Actor) -> Vec<Tool> {
    let id = json!({"id": {"type": "integer"}});
    let q = json!({"query": {"type": "string"}});
    match a {
        Actor::C(_) => vec![
            t("list_services", "Dịch vụ của khách: trạng thái, IP, hạn dùng", false, json!({}), &[]), t("get_service", "Chi tiết một dịch vụ và tài nguyên gần nhất", false, id.clone(), &["id"]), t("list_invoices", "Hoá đơn gần đây và số dư ví", false, json!({}), &[]), t("list_domains", "Tên miền và ngày hết hạn", false, json!({}), &[]),
            t("search_catalog", "Tìm sản phẩm đang bán và giá", false, q.clone(), &["query"]), t("search_knowledge", "Tìm bài hướng dẫn", false, q, &["query"]),
            t("service_action", "Bật, tắt, khởi động lại máy", true, json!({"id": {"type": "integer"}, "action": {"type": "string", "enum": ["start", "stop", "shutdown", "reboot"]}}), &["id", "action"]),
            t("open_ticket", "Mở phiếu hỗ trợ cho nhân viên xử lý", true, json!({"subject": {"type": "string"}, "body": {"type": "string"}, "service_id": {"type": "integer"}}), &["subject", "body"]),
        ],
        Actor::S(_) => vec![
            t("search_clients", "Tìm khách theo tên, email, điện thoại", false, q.clone(), &["query"]), t("get_client", "Khách hàng: dịch vụ, công nợ, ví", false, id.clone(), &["id"]), t("search_services", "Tìm dịch vụ theo tên, IP, tên miền", false, q.clone(), &["query"]), t("list_failed_jobs", "Tác vụ lỗi gần đây", false, json!({}), &[]), t("list_servers", "Máy chủ và tình trạng", false, json!({}), &[]), t("list_open_tickets", "Phiếu đang chờ trả lời", false, json!({}), &[]), t("revenue_summary", "Doanh thu theo tháng", false, json!({}), &[]), t("search_knowledge", "Tìm bài hướng dẫn", false, q, &["query"]),
            t("service_action", "Thao tác dịch vụ của khách", true, json!({"id": {"type": "integer"}, "action": {"type": "string", "enum": ["start", "stop", "reboot", "suspend", "unsuspend"]}}), &["id", "action"]), t("retry_job", "Chạy lại tác vụ lỗi", true, id, &["id"]), t("ticket_note", "Thêm ghi chú nội bộ vào phiếu", true, json!({"id": {"type": "integer"}, "body": {"type": "string"}}), &["id", "body"]),
        ],
    }
}
pub fn openai(a: &Actor) -> Vec<Value> { list(a).into_iter().map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.desc, "parameters": t.params}})).collect() }
pub fn is_write(a: &Actor, n: &str) -> Option<bool> { list(a).iter().find(|t| t.name == n).map(|t| t.write) }
fn need_id(v: &Value) -> Res<i64> { v["id"].as_i64().ok_or_else(|| bad("thiếu id")) }
pub async fn call(app: &App, a: &Actor, name: &str, v: &Value) -> Res<Value> {
    let q = htc_modules::val_str(&v["query"]).replace(['%', '_'], "");
    if name == "search_knowledge" { return Ok(rows!(&app.db, "SELECT title,slug,left(body,1500) body FROM kb_articles WHERE published AND (title ILIKE '%'||$1||'%' OR to_tsvector('simple',title||' '||body) @@ websearch_to_tsquery('simple',$2)) LIMIT 5", &q, q.split_whitespace().collect::<Vec<_>>().join(" or "))); }
    match a {
        Actor::C(c) => match name {
            "list_services" => { c.need("services")?; Ok(rows!(&app.db, "SELECT id,name,domain,status,ips,power,next_due_at,recurring_amount,currency,cycle FROM services WHERE client_id=$1 AND status NOT IN ('terminated','cancelled') ORDER BY id DESC LIMIT 50", c.id)) }
            "get_service" => { c.need("services")?; Ok(rows!(&app.db, "SELECT s.id,s.name,s.domain,s.status,s.ips,s.power,s.next_due_at,s.suspend_reason,p.name product,(SELECT json_build_object('cpu',cpu,'ram',ram,'disk',disk,'at',ts) FROM metrics WHERE service_id=s.id ORDER BY ts DESC LIMIT 1) metrics FROM services s JOIN products p ON p.id=s.product_id WHERE s.client_id=$1 AND s.id=$2", c.id, need_id(v)?)) }
            "list_invoices" => { c.need("billing")?; Ok(json!({"invoices": rows!(&app.db, "SELECT id,number,status,total,paid,currency,due_at FROM invoices WHERE client_id=$1 AND status<>'draft' ORDER BY id DESC LIMIT 20", c.id), "wallet": rows!(&app.db, "SELECT currency,sum(amount) balance FROM ledger_entries WHERE client_id=$1 AND account='wallet' GROUP BY 1", c.id)})) }
            "list_domains" => { c.need("domains")?; Ok(rows!(&app.db, "SELECT id,name,status,expires_at,auto_renew FROM domains WHERE client_id=$1 AND status<>'cancelled' ORDER BY expires_at LIMIT 50", c.id)) }
            // Khách của đại lý không được thấy giá gốc.
            "search_catalog" => Ok(rows!(&app.db, "SELECT p.id,p.name,g.name group_name,p.description,CASE WHEN c.reseller_id IS NULL THEN p.pricing END pricing FROM products p JOIN product_groups g ON g.id=p.group_id JOIN clients c ON c.id=$2 WHERE NOT p.hidden AND NOT p.archived AND (p.name ILIKE '%'||$1||'%' OR p.description ILIKE '%'||$1||'%' OR g.name ILIKE '%'||$1||'%') LIMIT 15", q, c.id)),
            "service_action" => cl::do_op(app, c, need_id(v)?, v["action"].as_str().unwrap_or(""), &json!({})).await,
            "open_ticket" => cl::open_ticket(app, c, v).await,
            _ => Err(not_found("không có công cụ này")),
        },
        Actor::S(s) => match name {
            "search_clients" => { s.need("clients.read")?; Ok(rows!(&app.db, "SELECT id,email,trim(last_name||' '||first_name) AS name,company,status FROM clients WHERE email ILIKE '%'||$1||'%' OR (last_name||' '||first_name) ILIKE '%'||$1||'%' OR company ILIKE '%'||$1||'%' OR phone ILIKE '%'||$1||'%' LIMIT 20", q)) }
            "get_client" => { s.need("clients.read")?; let i = need_id(v)?; Ok(json!({"client": rows!(&app.db, "SELECT id,email,trim(last_name||' '||first_name) AS name,company,status,created_at FROM clients WHERE id=$1", i), "services": if s.need("services.read").is_ok() { rows!(&app.db, "SELECT id,name,domain,status,ips,next_due_at FROM services WHERE client_id=$1 ORDER BY id DESC LIMIT 50", i) } else { Value::Null }, "unpaid": if s.need("billing.read").is_ok() { rows!(&app.db, "SELECT id,number,total-paid due,currency,due_at FROM invoices WHERE client_id=$1 AND status='unpaid'", i) } else { Value::Null }})) }
            "search_services" => { s.need("services.read")?; Ok(rows!(&app.db, "SELECT id,name,domain,status,ips,client_id,server_id,suspend_reason FROM services WHERE name ILIKE '%'||$1||'%' OR domain ILIKE '%'||$1||'%' OR $1=ANY(ips) LIMIT 30", q)) }
            "list_failed_jobs" => { s.need("services.read")?; Ok(rows!(&app.db, "SELECT id,kind,service_id,domain_id,last_error,attempts,finished_at FROM jobs WHERE status='failed' ORDER BY id DESC LIMIT 30")) }
            "list_servers" => { s.need("infra.read")?; Ok(rows!(&app.db, "SELECT id,name,module,location,status,status_detail,last_check_at FROM servers ORDER BY (status='down') DESC,name LIMIT 100")) }
            "list_open_tickets" => { s.need("support.read")?; Ok(rows!(&app.db, "SELECT id,number,subject,priority,status,client_id,last_reply_at FROM tickets WHERE status IN ('open','customer_reply') ORDER BY last_reply_at LIMIT 40")) }
            "revenue_summary" => { s.need("reports.read")?; Ok(rows!(&app.db, "SELECT to_char(date_trunc('month',created_at),'YYYY-MM') AS month,currency,sum(amount) revenue FROM ledger_entries WHERE account='revenue' AND created_at>now()-interval '12 months' GROUP BY 1,2 ORDER BY 1")) }
            "service_action" => { s.need("services.write")?; let op = v["action"].as_str().unwrap_or(""); if !["start", "stop", "reboot", "suspend", "unsuspend"].contains(&op) { return Err(bad("thao tác không hỗ trợ")); } let i = need_id(v)?; let mut d = app.db.acquire().await?; app.audit("staff", Some(s.id), &format!("services.{op}"), &i.to_string(), &s.ip, json!({"via": "ai"})).await; Ok(json!({"job_id": jobs::enqueue(&mut d, op, Some(i), None, if op == "suspend" { json!({"reason": "staff"}) } else { json!({}) }, &format!("staff:{}", s.id)).await?})) }
            "retry_job" => { s.need("services.write")?; let n = crate::exec!(&app.db, "UPDATE jobs SET status='queued',attempts=0,run_at=now(),finished_at=NULL WHERE id=$1 AND status='failed'", need_id(v)?); Ok(json!({"requeued": n})) }
            "ticket_note" => { s.need("support.write")?; crate::exec!(&app.db, "INSERT INTO ticket_messages(ticket_id,author_kind,author_id,author_name,body,internal) VALUES($1,'staff',$2,$3,$4,true)", need_id(v)?, s.id, &s.name, v["body"].as_str()); Ok(json!({"ok": true})) }
            _ => Err(not_found("không có công cụ này")),
        },
    }
}
