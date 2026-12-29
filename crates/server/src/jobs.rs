//! Hàng đợi việc bền vững trong Postgres. Mỗi dịch vụ chỉ chạy một việc một lúc.
use crate::{error::*, events, provision::{self, OpErr}, state::App};
use chrono::{DateTime, Utc};
use htc_modules::{registrar::{Contact, DomainCtx, DomainOutcome, RegistrarCtx}, ModError};
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};
use std::time::Duration;

pub async fn enqueue(c: &mut PgConnection, kind: &str, service: Option<i64>, domain: Option<i64>, payload: Value, by: &str) -> Res<i64> {
    // Trùng việc đang chờ thì dùng lại, không xếp thêm.
    if let Some(id) = sqlx::query_scalar::<_, i64>("SELECT id FROM jobs WHERE status='queued' AND kind=$1 AND service_id IS NOT DISTINCT FROM $2 AND domain_id IS NOT DISTINCT FROM $3 AND payload=$4 LIMIT 1").bind(kind).bind(service).bind(domain).bind(&payload).fetch_optional(&mut *c).await? { return Ok(id); }
    Ok(sqlx::query_scalar("INSERT INTO jobs(kind,service_id,domain_id,payload,created_by) VALUES($1,$2,$3,$4,$5) RETURNING id").bind(kind).bind(service).bind(domain).bind(payload).bind(by).fetch_one(c).await?)
}
/// Lấy và chạy một việc. `false` khi không còn việc.
pub async fn run_one(app: &App) -> Res<bool> {
    let Some(j) = sqlx::query("UPDATE jobs SET status='running',attempts=attempts+1,locked_at=now() WHERE id=(SELECT j.id FROM jobs j WHERE j.status='queued' AND j.run_at<=now() AND NOT EXISTS(SELECT 1 FROM jobs r WHERE r.status='running' AND ((r.service_id=j.service_id) OR (r.domain_id=j.domain_id))) AND NOT EXISTS(SELECT 1 FROM jobs e WHERE e.status='queued' AND e.id<j.id AND (e.service_id=j.service_id OR e.domain_id=j.domain_id)) ORDER BY j.id LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING *").fetch_optional(&app.db).await? else { return Ok(false) };
    let id: i64 = j.get("id");
    let beat = { let a = app.clone(); tokio::spawn(async move { loop { tokio::time::sleep(Duration::from_secs(30)).await; let _ = sqlx::query("UPDATE jobs SET locked_at=now() WHERE id=$1 AND status='running'").bind(id).execute(&a.db).await; } }) };
    let kind: String = j.get("kind");
    let (sid, did, p): (Option<i64>, Option<i64>, Value) = (j.get("service_id"), j.get("domain_id"), j.get("payload"));
    let a2 = app.clone();
    let k2 = kind.clone();
    // Chạy trong task riêng: một module panic không kéo sập worker.
    let res = tokio::spawn(async move { execute(&a2, &k2, sid, did, &p).await }).await.unwrap_or_else(|e| Err(OpErr::App(bad(format!("module dừng đột ngột: {e}")))));
    beat.abort();
    match res {
        Ok(v) => { sqlx::query("UPDATE jobs SET status='done',result=$2,last_error=NULL,finished_at=now() WHERE id=$1").bind(id).bind(crate::crud::mask(v)).execute(&app.db).await?; }
        Err(e) => fail(app, id, &kind, sid, did, j.get("attempts"), j.get("max_attempts"), e).await?,
    }
    Ok(true)
}
const CREATES: &[&str] = &["create", "domain_order", "domain_renew", "reinstall", "backup_restore", "snapshot_restore"];
#[allow(clippy::too_many_arguments)]
async fn fail(app: &App, id: i64, kind: &str, sid: Option<i64>, did: Option<i64>, attempts: i32, max: i32, e: OpErr) -> Res<()> {
    let msg = e.to_string();
    let retry = match &e {
        OpErr::Module(ModError::Unsupported(_) | ModError::Config(_)) => false,
        OpErr::Module(m) if CREATES.contains(&kind) => m.retry_create(),
        // Thiếu máy chủ hoặc IP: thử lại sau, không mất đơn.
        OpErr::App(a) => a.status == axum::http::StatusCode::CONFLICT || a.status.is_server_error(),
        _ => true,
    } && attempts < max;
    let mut tx = app.db.begin().await?;
    if retry {
        sqlx::query("UPDATE jobs SET status='queued',last_error=$2,run_at=now()+make_interval(secs=>$3) WHERE id=$1").bind(id).bind(&msg).bind(30.0 * 3f64.powi(attempts - 1)).execute(&mut *tx).await?;
        if let (Some(d), "domain_order") = (did, kind) { sqlx::query("UPDATE domains SET status='pending' WHERE id=$1 AND status='processing'").bind(d).execute(&mut *tx).await?; }
    } else {
        sqlx::query("UPDATE jobs SET status='failed',last_error=$2,finished_at=now() WHERE id=$1").bind(id).bind(&msg).execute(&mut *tx).await?;
        if let (Some(s), "create") = (sid, kind) { sqlx::query("UPDATE services SET status='failed' WHERE id=$1 AND status IN ('pending','provisioning')").bind(s).execute(&mut *tx).await?; }
        if let (Some(s), "terminate") = (sid, kind) { sqlx::query("UPDATE services SET status='suspended',suspend_reason='terminate_failed' WHERE id=$1 AND status='terminating'").bind(s).execute(&mut *tx).await?; }
        if let (Some(d), "domain_order") = (did, kind) { sqlx::query("UPDATE domains SET status='failed' WHERE id=$1 AND status IN ('pending','processing')").bind(d).execute(&mut *tx).await?; }
        sqlx::query("UPDATE snapshots SET status='failed' WHERE id=(SELECT (payload->>'snapshot_id')::bigint FROM jobs WHERE id=$1) AND status='pending'").bind(id).execute(&mut *tx).await?;
        events::emit(&mut tx, "job.failed", None, json!({"job_id": id, "kind": kind, "service_id": sid, "domain_id": did, "error": msg})).await?;
    }
    tx.commit().await?;
    tracing::warn!(job = id, kind, retry, "tác vụ lỗi: {msg}");
    Ok(())
}
/// Việc đang chạy mà worker đã chết. Việc tạo mới không tự chạy lại vì chưa rõ đã tạo hay chưa.
pub async fn reap(app: &App) -> Res<()> {
    for r in sqlx::query("SELECT id,kind,service_id,domain_id,attempts,max_attempts FROM jobs WHERE status='running' AND locked_at<now()-interval '3 minutes'").fetch_all(&app.db).await? {
        fail(app, r.get(0), &r.get::<String, _>(1), r.get(2), r.get(3), r.get(4), r.get(5), OpErr::Module(ModError::Ambiguous("worker dừng khi đang chạy; hãy kiểm tra trên hệ thống đích rồi bấm chạy lại".into()))).await?;
    }
    Ok(())
}
async fn execute(app: &App, kind: &str, sid: Option<i64>, did: Option<i64>, p: &Value) -> Result<Value, OpErr> {
    if let Some(s) = sid { return service_op(app, s, kind, p).await; }
    if let Some(d) = did { return domain_op(app, d, kind, p).await; }
    if let Some(z) = p["zone_id"].as_i64() { return zone_op(app, z, kind).await; }
    Err(OpErr::App(bad(format!("không hiểu việc `{kind}`"))))
}
async fn service_op(app: &App, sid: i64, kind: &str, p: &Value) -> Result<Value, OpErr> {
    let s = sqlx::query("SELECT s.status,s.name,s.domain,s.client_id,s.addon_id,s.parent_id,p.module FROM services s JOIN products p ON p.id=s.product_id WHERE s.id=$1").bind(sid).fetch_one(&app.db).await?;
    let st: String = s.get("status");
    let cid: i64 = s.get("client_id");
    // Việc đã lỗi thời (dịch vụ đã đổi trạng thái trong lúc chờ) thì bỏ qua thay vì làm sai.
    let skip = match kind { "create" => !matches!(st.as_str(), "pending" | "provisioning" | "failed"), "suspend" => st != "active", "unsuspend" => st != "suspended", "terminate" => matches!(st.as_str(), "terminated" | "cancelled"), "renew" => !matches!(st.as_str(), "active" | "suspended"), _ => st != "active" };
    if skip { return Ok(json!({"skipped": format!("dịch vụ đang ở trạng thái {st}")})); }
    let meta = app.reg.module(if s.get::<Option<i64>, _>("addon_id").is_some() { "manual" } else { s.get("module") })?.meta();
    let mut args = p.clone();
    if kind == "firewall_sync" { args["rules"] = sqlx::query_scalar("SELECT coalesce(json_agg(r ORDER BY position,id),'[]')::jsonb FROM firewall_rules r WHERE service_id=$1").bind(sid).fetch_one(&app.db).await?; }
    if let Some(e) = p["password_enc"].as_str() { args["password"] = json!(app.vault.open(e)?); }
    if kind == "reinstall" && !p["template"].is_null() { sqlx::query("UPDATE services SET options=options||jsonb_build_object('template',$2::text) WHERE id=$1").bind(sid).bind(p["template"].as_str()).execute(&app.db).await?; }
    // `renew`, `change_package`... mà module không có thì chỉ cập nhật phía CMP.
    let optional = matches!(kind, "renew" | "change_package") && !meta.supports(kind);
    let gone = kind == "terminate" && matches!(st.as_str(), "pending");
    let o = if optional || gone { htc_modules::Outcome::ok() } else { provision::run(app, sid, kind, &args).await? };
    let mut tx = app.db.begin().await?;
    let info = |extra: Value| { let mut v = json!({"service_id": sid, "service": s.get::<String, _>("name"), "domain": s.get::<Option<String>, _>("domain").unwrap_or_default()}); htc_modules::merge(&mut v, &extra); v };
    match kind {
        "create" => {
            sqlx::query("UPDATE services SET status='active',activated_at=coalesce(activated_at,now()),last_charged_at=now(),usage_billed_to=coalesce(usage_billed_to,now()) WHERE id=$1").bind(sid).execute(&mut *tx).await?;
            if let Some(par) = s.get::<Option<i64>, _>("parent_id") { enqueue(&mut tx, "change_package", Some(par), None, json!({}), "addon").await?; }
            events::emit(&mut tx, "service.active", Some(cid), info(json!({}))).await?;
        }
        "suspend" => {
            sqlx::query("UPDATE services SET status='suspended',suspend_reason=$2,suspended_at=now() WHERE id=$1").bind(sid).bind(p["reason"].as_str().unwrap_or("staff")).execute(&mut *tx).await?;
            let why = match p["reason"].as_str() { Some("overdue") => "quá hạn thanh toán", Some("balance") => "ví hết tiền", Some("client") => "theo yêu cầu của bạn", _ => "theo quyết định của quản trị viên" };
            events::emit(&mut tx, "service.suspended", Some(cid), info(json!({"reason": why}))).await?;
        }
        "unsuspend" => {
            sqlx::query("UPDATE services SET status='active',suspend_reason=NULL,suspended_at=NULL,last_charged_at=now() WHERE id=$1").bind(sid).execute(&mut *tx).await?;
            events::emit(&mut tx, "service.unsuspended", Some(cid), info(json!({}))).await?;
        }
        "terminate" => {
            sqlx::query("UPDATE services SET status='terminated',terminated_at=now(),power=NULL WHERE id=$1").bind(sid).execute(&mut *tx).await?;
            provision::release_ips(&mut tx, sid).await?;
            sqlx::query("UPDATE cancellation_requests SET status='done' WHERE service_id=$1 AND status='open'").bind(sid).execute(&mut *tx).await?;
            sqlx::query("UPDATE services SET status='terminated',terminated_at=now() WHERE parent_id=$1 AND status IN ('active','suspended')").bind(sid).execute(&mut *tx).await?;
            sqlx::query("UPDATE devices SET service_id=NULL,status='available' WHERE service_id=$1").bind(sid).execute(&mut *tx).await?;
            // Hoá đơn gia hạn chưa trả của riêng dịch vụ này không còn ý nghĩa.
            for i in sqlx::query_scalar::<_, i64>("SELECT v.id FROM invoices v WHERE v.status='unpaid' AND EXISTS(SELECT 1 FROM invoice_items i WHERE i.invoice_id=v.id AND i.service_id=$1) AND NOT EXISTS(SELECT 1 FROM invoice_items i WHERE i.invoice_id=v.id AND i.service_id IS DISTINCT FROM $1)").bind(sid).fetch_all(&mut *tx).await? { crate::billing::orders::release(&mut tx, i).await?; }
            events::emit(&mut tx, "service.terminated", Some(cid), info(json!({}))).await?;
        }
        "snapshot_create" | "backup_create" => { sqlx::query("UPDATE snapshots SET status='ready',remote_id=$2,size_gb=$3::float8::numeric WHERE id=$1").bind(p["snapshot_id"].as_i64()).bind(htc_modules::val_str(&o.view["remote_id"])).bind(o.view["size_gb"].as_f64()).execute(&mut *tx).await?; }
        "snapshot_delete" | "backup_delete" => { sqlx::query("DELETE FROM snapshots WHERE id=$1").bind(p["snapshot_id"].as_i64()).execute(&mut *tx).await?; }
        // Máy cài lại có khoá SSH mới: quên dấu vân tay cũ để AI Agent kết nối được.
        "reinstall" | "backup_restore" => { sqlx::query("UPDATE services SET data=data-'ssh_fp' WHERE id=$1").bind(sid).execute(&mut *tx).await?; }
        _ => {}
    }
    tx.commit().await?;
    Ok(json!({"ok": true, "view": if matches!(kind, "sso" | "console") { Value::Null } else { o.view }}))
}
pub struct Dom { pub reg: RegistrarCtx, pub module: std::sync::Arc<dyn htc_modules::registrar::Registrar>, pub ctx: DomainCtx, pub client: i64, pub action: String, pub status: String, pub manual: bool }
pub async fn load_domain(app: &App, did: i64) -> Result<Dom, OpErr> {
    let d = sqlx::query("SELECT d.*,r.module,r.username,r.hostname,r.secret_enc,r.config FROM domains d LEFT JOIN registrars r ON r.id=d.registrar_id WHERE d.id=$1").bind(did).fetch_one(&app.db).await?;
    let mid: String = d.get::<Option<String>, _>("module").unwrap_or("manual_registrar".into());
    let module = app.reg.registrars.get(&mid).cloned().ok_or_else(|| htc_modules::cfg_err(format!("không có module nhà đăng ký `{mid}`")))?;
    let contact: Contact = serde_json::from_value(d.get("contacts")).unwrap_or_default();
    Ok(Dom {
        reg: RegistrarCtx { hostname: d.get::<Option<String>, _>("hostname").unwrap_or_default(), username: d.get::<Option<String>, _>("username").unwrap_or_default(), secret: app.vault.open_opt(d.get::<Option<&str>, _>("secret_enc"))?, config: d.get::<Option<Value>, _>("config").unwrap_or(json!({})) },
        module, client: d.get("client_id"), action: d.get("action"), status: d.get("status"), manual: mid == "manual_registrar",
        ctx: DomainCtx { name: d.get("name"), years: d.get("years"), privacy: d.get("privacy"), epp: app.vault.open_opt(d.get::<Option<&str>, _>("epp_enc"))?, nameservers: d.get("nameservers"), contact: Contact { phone: intl_phone(&contact.phone), ..contact }, data: d.get("data"), expires_at: d.get("expires_at") },
    })
}
/// `0901234567` -> `+84.901234567` theo định dạng nhà đăng ký yêu cầu.
fn intl_phone(p: &str) -> String {
    let d: String = p.chars().filter(|c| c.is_ascii_digit()).collect();
    if p.trim_start().starts_with('+') && p.contains('.') || d.is_empty() { return p.trim().into(); }
    if let Some(r) = d.strip_prefix("84").filter(|_| p.trim_start().starts_with('+') || d.len() > 10) { return format!("+84.{r}"); }
    if let Some(r) = d.strip_prefix('0') { return format!("+84.{r}"); }
    p.trim().into()
}
pub async fn save_domain(app: &App, did: i64, o: &DomainOutcome) -> Res<()> {
    let st = o.status.as_deref().filter(|s| ["active", "expired", "transferred_away", "processing"].contains(s));
    sqlx::query("UPDATE domains SET data=data||$2,expires_at=coalesce($3,expires_at),status=coalesce($4,status),nameservers=coalesce($5,nameservers),locked=coalesce($6,locked),epp_enc=coalesce($7,epp_enc) WHERE id=$1")
        .bind(did).bind(if o.data.is_object() { o.data.clone() } else { json!({}) }).bind(o.expires_at).bind(st).bind(&o.nameservers).bind(o.locked).bind(o.epp.as_ref().map(|e| app.vault.seal(e))).execute(&app.db).await?;
    Ok(())
}
async fn domain_op(app: &App, did: i64, kind: &str, p: &Value) -> Result<Value, OpErr> {
    let mut d = load_domain(app, did).await?;
    let op = match kind {
        "domain_order" => { if !matches!(d.status.as_str(), "pending" | "failed") { return Ok(json!({"skipped": d.status})); } sqlx::query("UPDATE domains SET status='processing' WHERE id=$1").bind(did).execute(&app.db).await?; d.action.clone() }
        "domain_renew" => { d.ctx.years = p["years"].as_i64().unwrap_or(1) as i32; "renew".into() }
        "domain_op" => p["op"].as_str().unwrap_or("").to_string(),
        o => return Err(OpErr::App(bad(format!("không hiểu việc `{o}`")))),
    };
    if let Some(n) = p["nameservers"].as_array() { d.ctx.nameservers = n.iter().map(htc_modules::val_str).collect(); }
    if p["contact"].is_object() { d.ctx.contact = serde_json::from_value(p["contact"].clone()).map_err(|e| OpErr::App(bad(e.to_string())))?; }
    if let Some(x) = p["privacy"].as_bool() { d.ctx.privacy = x; }
    let o = match d.module.call(&d.reg, &d.ctx, &op, p).await {
        Err(ModError::Partial { data, message }) => { save_domain(app, did, &DomainOutcome { data: data.clone(), ..Default::default() }).await?; return Err(ModError::Partial { data, message }.into()); }
        r => r?,
    };
    save_domain(app, did, &o).await?;
    let mut tx = app.db.begin().await?;
    match op.as_str() {
        "register" | "transfer" => {
            // Chuyển tên miền thường mất vài ngày: giữ `processing` cho tới khi đồng bộ thấy đã về.
            if op == "register" || d.manual || o.status.as_deref() == Some("active") {
                let exp: Option<DateTime<Utc>> = sqlx::query_scalar("UPDATE domains SET status='active',registered_at=coalesce(registered_at,now()),expires_at=coalesce(expires_at,now()+make_interval(years=>years)) WHERE id=$1 RETURNING expires_at").bind(did).fetch_one(&mut *tx).await?;
                events::emit(&mut tx, "domain.active", Some(d.client), json!({"domain": d.ctx.name, "domain_id": did, "expires_at": exp})).await?;
            }
        }
        "renew" => {
            let exp: Option<DateTime<Utc>> = sqlx::query_scalar("UPDATE domains SET status='active',expires_at=CASE WHEN expires_at IS NOT DISTINCT FROM $2 THEN $2+make_interval(years=>$3) ELSE expires_at END WHERE id=$1 RETURNING expires_at").bind(did).bind(d.ctx.expires_at).bind(d.ctx.years).fetch_one(&mut *tx).await?;
            events::emit(&mut tx, "domain.renewed", Some(d.client), json!({"domain": d.ctx.name, "domain_id": did, "expires_at": exp})).await?;
        }
        "nameservers" => { sqlx::query("UPDATE domains SET nameservers=$2 WHERE id=$1").bind(did).bind(&d.ctx.nameservers).execute(&mut *tx).await?; }
        "contacts" => { sqlx::query("UPDATE domains SET contacts=$2 WHERE id=$1").bind(did).bind(json!(d.ctx.contact)).execute(&mut *tx).await?; }
        "lock" | "unlock" => { sqlx::query("UPDATE domains SET locked=$2 WHERE id=$1").bind(did).bind(op == "lock").execute(&mut *tx).await?; }
        "privacy" => { sqlx::query("UPDATE domains SET privacy=$2 WHERE id=$1").bind(did).bind(d.ctx.privacy).execute(&mut *tx).await?; }
        "sync" => { sqlx::query("UPDATE domains SET last_sync_at=now() WHERE id=$1").bind(did).execute(&mut *tx).await?; }
        _ => {}
    }
    if d.manual && op != "sync" { events::emit(&mut tx, "domain.manual", None, json!({"domain": d.ctx.name, "op": op})).await?; }
    tx.commit().await?;
    Ok(json!({"ok": true, "view": o.view}))
}
async fn zone_op(app: &App, z: i64, kind: &str) -> Result<Value, OpErr> {
    let r = sqlx::query("SELECT z.name,z.server_id,s.nameservers,(SELECT coalesce(json_agg(d ORDER BY d.id),'[]')::jsonb FROM dns_records d WHERE d.zone_id=z.id) recs FROM dns_zones z LEFT JOIN servers s ON s.id=z.server_id WHERE z.id=$1").bind(z).fetch_optional(&app.db).await?;
    let Some(r) = r else { return Ok(json!({"skipped": "vùng đã xoá"})) };
    let srv: i64 = r.get::<Option<i64>, _>(1).ok_or_else(|| OpErr::App(bad("chưa có máy chủ DNS")))?;
    let args = json!({"zone": r.get::<String, _>(0), "nameservers": r.get::<Vec<String>, _>(2), "records": r.get::<Value, _>(3)});
    let res = async {
        if kind == "zone_delete" { provision::server_call(app, srv, "zone_delete", &args).await?; return Ok(()); }
        provision::server_call(app, srv, "zone_create", &args).await?;
        provision::server_call(app, srv, "zone_sync", &args).await?;
        Ok::<_, OpErr>(())
    }.await;
    match &res {
        Ok(()) if kind == "zone_delete" => { sqlx::query("DELETE FROM dns_zones WHERE id=$1").bind(z).execute(&app.db).await?; }
        Ok(()) => { sqlx::query("UPDATE dns_zones SET status='active',error=NULL WHERE id=$1").bind(z).execute(&app.db).await?; }
        Err(e) => { sqlx::query("UPDATE dns_zones SET status='error',error=$2 WHERE id=$1").bind(z).bind(e.to_string()).execute(&app.db).await?; }
    }
    res.map(|_| json!({"ok": true}))
}
pub fn spawn(app: App) {
    for _ in 0..4 {
        let a = app.clone();
        tokio::spawn(async move { loop { match run_one(&a).await { Ok(true) => {} Ok(false) => tokio::time::sleep(Duration::from_secs(1)).await, Err(e) => { tracing::error!("worker: {e}"); tokio::time::sleep(Duration::from_secs(5)).await; } } } });
    }
    tokio::spawn(async move { loop {
        let n = events::flush(&app).await.unwrap_or(0) + events::flush_webhooks(&app).await.unwrap_or(0);
        if n == 0 { tokio::time::sleep(Duration::from_secs(3)).await; }
    } });
}
#[cfg(test)]
mod tests {
    #[test]
    fn phones() {
        assert_eq!(super::intl_phone("0901 234 567"), "+84.901234567");
        assert_eq!(super::intl_phone("+84901234567"), "+84.901234567");
        assert_eq!(super::intl_phone("+1.5551234"), "+1.5551234");
    }
}
