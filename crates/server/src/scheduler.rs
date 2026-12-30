//! Bộ lịch. Nhiều máy chủ CMP cùng chạy được: chỉ nút giữ khoá trong Postgres làm việc định kỳ,
//! nút đó chết thì nút khác nhận khoá ngay (HA cho tầng điều khiển).
use crate::{billing::{cycle, orders}, error::*, events, jobs, provision, state::App};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::Row;
use std::{collections::HashMap, time::Duration};

pub static LEADER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn spawn(app: App) {
    use std::sync::atomic::Ordering::Relaxed;
    tokio::spawn(async move { loop {
        if let Ok(c) = app.db.acquire().await {
            // Tách khỏi pool: khoá sống đúng bằng kết nối này.
            let mut c = c.detach();
            if sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_lock(7710001)").fetch_one(&mut c).await.unwrap_or(false) {
                LEADER.store(true, Relaxed);
                let mut last: HashMap<&'static str, DateTime<Utc>> = HashMap::new();
                while sqlx::query("SELECT 1").execute(&mut c).await.is_ok() { tick(&app, &mut last).await; tokio::time::sleep(Duration::from_secs(15)).await; }
                LEADER.store(false, Relaxed);
            }
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
    } });
}
async fn tick(app: &App, last: &mut HashMap<&'static str, DateTime<Utc>>) {
    for (name, secs) in TASKS {
        if last.get(name).is_some_and(|t| (Utc::now() - *t).num_seconds() < *secs) { continue; }
        last.insert(name, Utc::now());
        let a = app.clone();
        // Việc lâu không chặn việc khác, và giới hạn thời gian để không treo bộ lịch.
        match tokio::time::timeout(Duration::from_secs(600), tokio::spawn(async move { run(&a, name).await })).await {
            Ok(Ok(Err(e))) => tracing::error!("lịch {name}: {e}"),
            Ok(Err(e)) => tracing::error!("lịch {name} dừng đột ngột: {e}"),
            Err(_) => tracing::error!("lịch {name} quá 10 phút"),
            _ => {}
        }
    }
    let _ = app.set_setting("scheduler", &json!({"last_tick": Utc::now()})).await;
}
pub const TASKS: &[(&str, i64)] = &[("reap", 30), ("payments", 60), ("hourly", 60), ("wallets", 300), ("renewals", 600), ("domain_renewals", 3600), ("dunning", 600), ("commissions", 3600), ("servers", 60), ("metrics", 300), ("usage", 3600), ("backups", 300), ("autoscale", 300), ("groups", 120), ("ha", 30), ("domains", 3600), ("monitors", 30), ("telegram", 15), ("cleanup", 3600)];
pub async fn run(app: &App, name: &str) -> Res<()> {
    match name {
        "reap" => jobs::reap(app).await,
        "payments" => crate::routes::pay::sweep(app).await,
        "hourly" => cycle::hourly(app).await.map(|_| ()),
        "wallets" => cycle::wallets(app).await,
        "renewals" => cycle::renewals(app).await.map(|_| ()),
        "domain_renewals" => cycle::domain_renewals(app).await.map(|_| ()),
        "dunning" => cycle::dunning(app).await,
        "commissions" => cycle::commissions(app).await,
        "servers" => servers(app).await,
        "metrics" => metrics(app).await,
        "usage" => usage(app).await,
        "backups" => backups(app).await,
        "autoscale" => autoscale(app).await,
        "groups" => groups(app).await,
        "ha" => ha(app).await,
        "domains" => domains(app).await,
        "monitors" => crate::routes::extra::sweep(app).await,
        "telegram" => crate::routes::extra::tg_poll(app).await,
        "cleanup" => cleanup(app).await,
        o => Err(bad(format!("không có việc `{o}`"))),
    }
}
/// Chạy đồng thời có giới hạn cho nhiều máy chủ/dịch vụ.
async fn each<F, Fut>(ids: Vec<i64>, n: usize, f: F) where F: Fn(i64) -> Fut, Fut: std::future::Future<Output = ()> {
    use futures_util::StreamExt;
    futures_util::stream::iter(ids).for_each_concurrent(n, f).await;
}
async fn servers(app: &App) -> Res<()> {
    let ids = sqlx::query_scalar("SELECT id FROM servers WHERE enabled").fetch_all(&app.db).await?;
    each(ids, 10, |id| async move { let _ = check_server(app, id).await; }).await;
    Ok(())
}
pub async fn check_server(app: &App, id: i64) -> Res<Value> {
    let r = sqlx::query("SELECT name,module,status FROM servers WHERE id=$1").bind(id).fetch_one(&app.db).await?;
    let meta = app.reg.module(r.get("module"))?.meta();
    if !meta.supports("test") { return Ok(json!({"status": "unknown"})); }
    let res = tokio::time::timeout(Duration::from_secs(30), provision::server_call(app, id, "test", &json!({}))).await;
    let (ok, detail, view) = match res { Ok(Ok(o)) => (true, String::new(), o.view), Ok(Err(e)) => (false, e.to_string(), json!({})), Err(_) => (false, "quá 30 giây không trả lời".into(), json!({})) };
    let old: String = r.get("status");
    // Cần hai lần lỗi liên tiếp mới coi là hỏng, tránh báo động giả.
    let new = if ok { "up" } else if matches!(old.as_str(), "failing" | "down") { "down" } else { "failing" };
    let mut metrics = json!({});
    if ok && meta.supports("host_metrics") { if let Ok(o) = provision::server_call(app, id, "host_metrics", &json!({})).await { metrics = o.view; } }
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE servers SET status=$2,status_detail=$3,metrics=CASE WHEN $4='{}'::jsonb THEN metrics ELSE $4 END,last_check_at=now(),config=CASE WHEN $2='down' AND status<>'down' THEN config||jsonb_build_object('down_since',now()) WHEN $2='up' THEN config-'down_since' ELSE config END WHERE id=$1").bind(id).bind(new).bind(&detail).bind(&metrics).execute(&mut *tx).await?;
    if old != new && (new == "down" || (new == "up" && old == "down")) { events::emit(&mut tx, if ok { "server.up" } else { "server.down" }, None, json!({"server_id": id, "server": r.get::<String, _>("name"), "error": detail})).await?; }
    tx.commit().await?;
    Ok(json!({"status": new, "ok": ok, "detail": detail, "view": view}))
}
async fn live(app: &App, op: &str) -> Res<Vec<i64>> {
    let mods: Vec<String> = app.reg.modules.values().map(|m| m.meta()).filter(|m| m.supports(op) && (op != "status" || m.category == "vm")).map(|m| m.id).collect();
    Ok(sqlx::query_scalar("SELECT s.id FROM services s JOIN products p ON p.id=s.product_id JOIN servers v ON v.id=s.server_id WHERE s.status='active' AND s.addon_id IS NULL AND v.status<>'down' AND p.module=ANY($1)").bind(mods).fetch_all(&app.db).await?)
}
async fn metrics(app: &App) -> Res<()> {
    each(live(app, "status").await?, 20, |id| async move {
        if let Ok(Ok(o)) = tokio::time::timeout(Duration::from_secs(30), provision::run(app, id, "status", &json!({}))).await {
            let v = &o.view;
            if v["cpu"].is_number() { let _ = sqlx::query("INSERT INTO metrics(service_id,cpu,ram,disk,net_in,net_out) VALUES($1,$2,$3,$4,$5,$6)").bind(id).bind(v["cpu"].as_f64().map(|x| x as f32)).bind(v["ram"].as_f64().map(|x| x as f32)).bind(v["disk"].as_f64().map(|x| x as f32)).bind(v["net_in"].as_i64()).bind(v["net_out"].as_i64()).execute(&app.db).await; }
        }
    }).await;
    Ok(())
}
async fn usage(app: &App) -> Res<()> {
    each(live(app, "usage").await?, 10, |id| async move { if let Ok(Err(e)) = tokio::time::timeout(Duration::from_secs(60), provision::run(app, id, "usage", &json!({}))).await { tracing::debug!(id, "usage: {e}"); } }).await;
    Ok(())
}
async fn backups(app: &App) -> Res<()> {
    for p in sqlx::query("UPDATE backup_policies b SET last_run_at=now() FROM services s WHERE s.id=b.service_id AND s.status='active' AND b.enabled AND (b.last_run_at IS NULL OR b.last_run_at<=now()-make_interval(hours=>b.every_hours)) RETURNING b.service_id,b.kind,b.keep").fetch_all(&app.db).await? {
        let (sid, kind, keep): (i64, String, i32) = (p.get(0), p.get(1), p.get(2));
        let mut tx = app.db.begin().await?;
        let id: i64 = sqlx::query_scalar("INSERT INTO snapshots(service_id,kind,name) VALUES($1,$2,'tự động '||to_char(now() AT TIME ZONE 'Asia/Ho_Chi_Minh','YYYY-MM-DD HH24:MI')) RETURNING id").bind(sid).bind(&kind).fetch_one(&mut *tx).await?;
        jobs::enqueue(&mut tx, &format!("{kind}_create"), Some(sid), None, json!({"snapshot_id": id, "name": format!("auto-{id}")}), "policy").await?;
        // Chỉ xoá bản tự động cũ, không đụng bản khách tự tạo.
        for o in sqlx::query("SELECT id,remote_id FROM snapshots WHERE service_id=$1 AND kind=$2 AND status='ready' AND name LIKE 'tự động %' ORDER BY id DESC OFFSET $3").bind(sid).bind(&kind).bind((keep - 1).max(0) as i64).fetch_all(&mut *tx).await? {
            jobs::enqueue(&mut tx, &format!("{kind}_delete"), Some(sid), None, json!({"snapshot_id": o.get::<i64, _>(0), "remote_id": o.get::<Option<String>, _>(1)}), "policy").await?;
        }
        tx.commit().await?;
    }
    Ok(())
}
/// Tăng gói khi CPU cao liên tục (scale dọc).
async fn autoscale(app: &App) -> Res<()> {
    for r in sqlx::query("SELECT a.service_id,a.target_product_id FROM autoscale_policies a JOIN services s ON s.id=a.service_id WHERE a.enabled AND s.status='active' AND s.product_id<>a.target_product_id AND (a.triggered_at IS NULL OR a.triggered_at<now()-interval '1 day') AND (SELECT count(*)>=greatest(a.minutes/5,1) AND avg(cpu)>=a.cpu_percent FROM metrics m WHERE m.service_id=s.id AND m.ts>now()-make_interval(mins=>a.minutes+1))").fetch_all(&app.db).await? {
        let sid: i64 = r.get(0);
        sqlx::query("UPDATE autoscale_policies SET triggered_at=now() WHERE service_id=$1").bind(sid).execute(&app.db).await?;
        if let Err(e) = orders::upgrade(app, sid, r.get(1), &json!({}), false).await { tracing::warn!(sid, "autoscale: {e}"); }
    }
    Ok(())
}
/// Nhóm Auto Scaling: thêm/bớt máy theo CPU trung bình của cả nhóm (scale ngang).
async fn groups(app: &App) -> Res<()> {
    for g in sqlx::query("SELECT g.*,(SELECT count(*) FROM services s WHERE s.data->>'asg_id'=g.id::text AND s.status IN ('pending','provisioning','active')) size,(SELECT count(*) FROM services s WHERE s.data->>'asg_id'=g.id::text AND s.status IN ('pending','provisioning')) building,(SELECT avg(m.cpu)::float8 FROM metrics m JOIN services s ON s.id=m.service_id WHERE s.data->>'asg_id'=g.id::text AND s.status='active' AND m.ts>now()-interval '11 minutes') cpu FROM autoscale_groups g WHERE g.enabled").fetch_all(&app.db).await? {
        let (id, size, building, cpu): (i64, i64, i64, Option<f64>) = (g.get("id"), g.get("size"), g.get("building"), g.get("cpu"));
        let (min, max) = (g.get::<i32, _>("min_size") as i64, g.get::<i32, _>("max_size") as i64);
        let cool = g.get::<Option<DateTime<Utc>>, _>("last_action_at").is_some_and(|t| (Utc::now() - t).num_minutes() < g.get::<i32, _>("cooldown_minutes") as i64);
        let want = if size < min { size + 1 } else if building > 0 || cool { size } else { match cpu { Some(c) if c >= g.get::<i32, _>("cpu_up") as f64 => size + 1, Some(c) if c <= g.get::<i32, _>("cpu_down") as f64 => size - 1, _ => size } }.clamp(min, max);
        if want == size { continue; }
        sqlx::query("UPDATE autoscale_groups SET last_action_at=now() WHERE id=$1").bind(id).execute(&app.db).await?;
        if want > size {
            let cid: i64 = g.get("client_id");
            let item = json!({"product_id": g.get::<i64, _>("product_id"), "cycle": "hourly", "options": g.get::<Value, _>("options"), "hostname": format!("asg{id}-{}", Utc::now().timestamp() % 100_000)});
            match orders::checkout(app, orders::Checkout { client_id: cid, items: &[item], promo: None, ip: "", notes: Some("Auto Scaling"), staff: true }).await {
                Ok(o) => { sqlx::query("UPDATE services SET data=data||jsonb_build_object('asg_id',$2::text) WHERE order_id=$1").bind(o["order_id"].as_i64()).bind(id.to_string()).execute(&app.db).await?; }
                Err(e) => tracing::warn!(id, "Auto Scaling không thêm được máy: {e}"),
            }
        } else if let Some(s) = sqlx::query_scalar::<_, i64>("SELECT id FROM services WHERE data->>'asg_id'=$1 AND status='active' ORDER BY id DESC LIMIT 1").bind(id.to_string()).fetch_optional(&app.db).await? {
            let mut c = app.db.acquire().await?;
            jobs::enqueue(&mut c, "terminate", Some(s), None, json!({}), "autoscale").await?;
        }
    }
    Ok(())
}
/// Khởi động lại VM ở máy khác khi máy chủ chết. Chỉ làm khi đã tắt nguồn chắc chắn máy cũ (fencing),
/// nếu không hai máy cùng ghi một ổ đĩa sẽ hỏng dữ liệu.
async fn ha(app: &App) -> Res<()> {
    let set = app.setting("automation").await?;
    if set["ha"] != json!(true) { return Ok(()); }
    for r in sqlx::query("SELECT id,name,module,group_id,config FROM servers WHERE enabled AND status='down' AND (config->>'down_since')::timestamptz<now()-make_interval(secs=>$1) AND coalesce(config->>'ha_shared_storage','')='true' AND group_id IS NOT NULL").bind(set["ha_wait_seconds"].as_f64().unwrap_or(180.0)).fetch_all(&app.db).await? {
        let (id, cfg): (i64, Value) = (r.get("id"), r.get("config"));
        if !app.reg.module(r.get("module"))?.meta().supports("ha_start") { continue; }
        let vms: Vec<i64> = sqlx::query_scalar("SELECT id FROM services WHERE server_id=$1 AND status='active' AND ha_enabled").bind(id).fetch_all(&app.db).await?;
        if vms.is_empty() { continue; }
        let Some(bmc) = cfg["fence_server_id"].as_i64().or_else(|| cfg["fence_server_id"].as_str().and_then(|s| s.parse().ok())) else { tracing::error!(id, "HA: chưa khai báo BMC để tắt nguồn, không chuyển máy"); continue };
        if let Err(e) = fence(app, bmc, &cfg).await { tracing::error!(id, "HA: không tắt được nguồn máy chết: {e}"); continue; }
        for v in vms {
            let Some(t) = sqlx::query("SELECT s.id,s.name FROM servers s WHERE s.group_id=$1 AND s.module=$2 AND s.status='up' AND s.enabled AND s.id<>$3 ORDER BY (SELECT count(*) FROM services x WHERE x.server_id=s.id AND x.status='active') LIMIT 1").bind(r.get::<i64, _>("group_id")).bind(r.get::<String, _>("module")).bind(id).fetch_optional(&app.db).await? else { break };
            sqlx::query("UPDATE services SET server_id=$2 WHERE id=$1").bind(v).bind(t.get::<i64, _>(0)).execute(&app.db).await?;
            match provision::run(app, v, "ha_start", &json!({})).await {
                Ok(_) => { let mut c = app.db.acquire().await?; events::emit(&mut c, "ha.restarted", None, json!({"service_id": v, "server": t.get::<String, _>(1)})).await?; }
                Err(e) => { sqlx::query("UPDATE services SET server_id=$2 WHERE id=$1").bind(v).bind(id).execute(&app.db).await?; tracing::error!(v, "HA: {e}"); }
            }
        }
    }
    Ok(())
}
async fn fence(app: &App, bmc: i64, cfg: &Value) -> Result<(), provision::OpErr> {
    let r = sqlx::query("SELECT * FROM servers WHERE id=$1").bind(bmc).fetch_one(&app.db).await?;
    let m = app.reg.module(r.get("module"))?;
    let ctx = htc_modules::Ctx { server: provision::server_ctx(app, &r)?, service: htc_modules::ServiceCtx { data: json!({"remote_id": cfg["fence_remote_id"].as_str().unwrap_or("1")}), config: cfg.clone(), ..Default::default() } };
    m.call(&ctx, "stop", &json!({"force": true})).await?;
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_secs(3)).await;
        if m.call(&ctx, "status", &json!({})).await?.power.as_deref() == Some("stopped") { return Ok(()); }
    }
    Err(provision::OpErr::App(bad("BMC chưa báo tắt nguồn")))
}
async fn domains(app: &App) -> Res<()> {
    let mut c = app.db.acquire().await?;
    if app.setting("automation").await?["domain_sync"] != json!(false) {
        for d in sqlx::query("SELECT d.id,r.module FROM domains d JOIN registrars r ON r.id=d.registrar_id WHERE r.enabled AND d.status IN ('active','processing') AND (d.last_sync_at IS NULL OR d.last_sync_at<now()-CASE WHEN d.status='processing' THEN interval '1 hour' ELSE interval '1 day' END) LIMIT 300").fetch_all(&mut *c).await? {
            if app.reg.registrars.get(&d.get::<String, _>(1)).is_some_and(|m| m.meta().supports("sync")) { jobs::enqueue(&mut c, "domain_op", None, Some(d.get(0)), json!({"op": "sync"}), "automation").await?; }
        }
    }
    sqlx::query("UPDATE domains SET status='expired' WHERE status='active' AND expires_at<now()").execute(&mut *c).await?;
    for d in sqlx::query("SELECT id,client_id,name,expires_at,ceil(extract(epoch FROM expires_at-now())/86400)::int AS days,coalesce((data->>'notified_days')::int,999) AS sent FROM domains WHERE status='active' AND expires_at<now()+interval '30 days'").fetch_all(&mut *c).await? {
        let (days, sent): (i32, i32) = (d.get("days"), d.get("sent"));
        let Some(m) = [1, 7, 30].into_iter().find(|m| days <= *m) else { continue };
        if sent <= m { continue; }
        events::emit(&mut c, "domain.expiring", Some(d.get("client_id")), json!({"domain": d.get::<String, _>("name"), "domain_id": d.get::<i64, _>("id"), "expires_at": d.get::<DateTime<Utc>, _>("expires_at")})).await?;
        sqlx::query("UPDATE domains SET data=data||jsonb_build_object('notified_days',$2::int) WHERE id=$1").bind(d.get::<i64, _>("id")).bind(m).execute(&mut *c).await?;
    }
    // Đã gia hạn thì nhắc lại từ đầu cho kỳ sau.
    sqlx::query("UPDATE domains SET data=data-'notified_days' WHERE expires_at>now()+interval '31 days' AND data ? 'notified_days'").execute(&mut *c).await?;
    Ok(())
}
async fn cleanup(app: &App) -> Res<()> {
    for q in ["DELETE FROM idempotency WHERE created_at<now()-interval '24 hours'", "DELETE FROM monitor_checks WHERE at<now()-interval '31 days'", "DELETE FROM login_attempts WHERE created_at<now()-interval '2 days'", "DELETE FROM sessions WHERE expires_at<now()", "DELETE FROM ai_holds WHERE expires_at<now()", "DELETE FROM one_time_tokens WHERE expires_at<now()", "DELETE FROM metrics WHERE ts<now()-interval '30 days'", "DELETE FROM gateway_log WHERE created_at<now()-interval '180 days'", "DELETE FROM webhook_deliveries WHERE created_at<now()-interval '30 days'", "DELETE FROM jobs WHERE status='done' AND finished_at<now()-interval '90 days'", "UPDATE quotes SET status='expired' WHERE status='sent' AND valid_until<now()", "UPDATE payments SET status='cancelled' WHERE status='pending' AND created_at<now()-interval '30 days'",
        "UPDATE tickets SET status='closed',closed_at=now() WHERE status='answered' AND last_reply_at<now()-interval '7 days'"] { sqlx::query(q).execute(&app.db).await?; }
    Ok(())
}
