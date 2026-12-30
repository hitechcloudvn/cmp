//! Dựng ngữ cảnh cho module, chọn máy chủ, cấp IP và ghi kết quả trở lại cơ sở dữ liệu.
use crate::{error::*, state::App};
use htc_modules::{merge, val_str, ClientCtx, Ctx, IpLease, ModError, Outcome, ServerCtx, ServiceCtx};
use serde_json::{json, Value};
use sqlx::{postgres::PgRow, PgConnection, Row};

#[derive(Debug)]
pub enum OpErr { Module(ModError), App(AppError) }
impl From<ModError> for OpErr { fn from(e: ModError) -> Self { OpErr::Module(e) } }
impl From<AppError> for OpErr { fn from(e: AppError) -> Self { OpErr::App(e) } }
impl From<sqlx::Error> for OpErr { fn from(e: sqlx::Error) -> Self { OpErr::App(e.into()) } }
impl From<anyhow::Error> for OpErr { fn from(e: anyhow::Error) -> Self { OpErr::App(e.into()) } }
impl From<OpErr> for AppError { fn from(e: OpErr) -> Self { match e { OpErr::Module(m) => m.into(), OpErr::App(a) => a } } }
impl std::fmt::Display for OpErr { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { match self { OpErr::Module(m) => m.fmt(f), OpErr::App(a) => a.fmt(f) } } }

pub fn server_ctx(app: &App, r: &PgRow) -> Res<ServerCtx> {
    Ok(ServerCtx { id: r.get("id"), hostname: r.get("hostname"), port: r.get::<Option<i32>, _>("port").map(|p| p as u16), username: r.get("username"), secret: app.vault.open_opt(r.get::<Option<&str>, _>("secret_enc"))?, verify_tls: r.get("verify_tls"), ca_pem: r.get("ca_pem"), config: r.get("config") })
}
pub async fn server_call(app: &App, id: i64, op: &str, args: &Value) -> Result<Outcome, OpErr> {
    let r = sqlx::query("SELECT * FROM servers WHERE id=$1").bind(id).fetch_one(&app.db).await?;
    let m = app.reg.module(r.get("module"))?;
    Ok(m.call(&Ctx { server: server_ctx(app, &r)?, ..Default::default() }, op, args).await?)
}
async fn pick_server(c: &mut PgConnection, module: &str, group: Option<i64>) -> Res<Option<i64>> {
    // Khoá để hai dịch vụ tạo cùng lúc không cùng nhận chỗ cuối của một máy chủ.
    sqlx::query("SELECT pg_advisory_xact_lock(771001)").execute(&mut *c).await?;
    let strat: Option<String> = match group { Some(g) => sqlx::query_scalar("SELECT strategy FROM server_groups WHERE id=$1").bind(g).fetch_optional(&mut *c).await?, None => None };
    let order = match strat.as_deref() { Some("fill") => "n DESC, id", Some("round_robin") => "last NULLS FIRST, id", _ => "n::float8/coalesce(nullif(max_accounts,0),1000000), n, id" };
    Ok(sqlx::query_scalar(&format!("SELECT id FROM (SELECT s.id,s.max_accounts,(SELECT count(*) FROM services v WHERE v.server_id=s.id AND v.status NOT IN ('terminated','cancelled')) n,(SELECT max(v.id) FROM services v WHERE v.server_id=s.id) last FROM servers s WHERE s.enabled AND s.status<>'down' AND s.module=$1 AND ($2::bigint IS NULL OR s.group_id=$2)) x WHERE max_accounts IS NULL OR n<max_accounts ORDER BY {order} LIMIT 1")).bind(module).bind(group).fetch_optional(c).await?)
}
/// Cấp IP cho dịch vụ cho đủ `want` địa chỉ IPv4 (hoặc IPv6). Dải nào dùng máy chủ nhóm khác thì bỏ qua.
pub async fn allocate(c: &mut PgConnection, sid: i64, group: Option<i64>, want: i64, v6: bool) -> Res<()> {
    let fam = if v6 { 6 } else { 4 };
    let have: i64 = sqlx::query_scalar("SELECT count(*) FROM ip_addresses WHERE service_id=$1 AND family(address)=$2").bind(sid).bind(fam).fetch_one(&mut *c).await?;
    if have >= want { return Ok(()); }
    let pools: Vec<i64> = sqlx::query_scalar("SELECT id FROM ip_pools WHERE family(cidr)=$1 AND (server_group_id IS NULL OR server_group_id=$2) ORDER BY (server_group_id IS NULL), id FOR UPDATE").bind(fam).bind(group).fetch_all(&mut *c).await?;
    // Không khai báo dải nào: để hệ thống đích tự cấp (DHCP).
    if pools.is_empty() { return Ok(()); }
    let mut left = want - have;
    for p in pools {
        while left > 0 {
            let reused = sqlx::query("UPDATE ip_addresses SET status='used',service_id=$2,released_at=NULL WHERE id=(SELECT a.id FROM ip_addresses a JOIN ip_pools p ON p.id=a.pool_id WHERE a.pool_id=$1 AND a.status='free' AND (a.released_at IS NULL OR a.released_at<now()-make_interval(hours=>p.cooldown_hours)) ORDER BY a.address LIMIT 1)").bind(p).bind(sid).execute(&mut *c).await?.rows_affected();
            let n = if reused > 0 { 1 } else {
                sqlx::query("INSERT INTO ip_addresses(pool_id,address,status,service_id) SELECT p.id, set_masklen(host(network(p.cidr))::inet + n, CASE WHEN family(p.cidr)=4 THEN 32 ELSE 128 END), 'used', $2 FROM ip_pools p, generate_series(CASE WHEN masklen(p.cidr) IN (31,32,127,128) THEN 0 ELSE 1 END, CASE WHEN family(p.cidr)=6 THEN least(power(2,least(128-masklen(p.cidr),16))::int-1,65535) WHEN masklen(p.cidr)>=31 THEN power(2,32-masklen(p.cidr))::int-1 ELSE least(power(2,least(32-masklen(p.cidr),16))::int-2,65534) END) n WHERE p.id=$1 AND (p.gateway IS NULL OR host(p.gateway)<>host(network(p.cidr)::inet + n)) AND NOT EXISTS(SELECT 1 FROM ip_addresses a WHERE host(a.address)=host(network(p.cidr)::inet + n)) ORDER BY n LIMIT 1").bind(p).bind(sid).execute(&mut *c).await?.rows_affected()
            };
            if n == 0 { break; }
            left -= 1;
        }
        if left <= 0 { return Ok(()); }
    }
    Err(conflict("hết địa chỉ IP trong các dải được phép; hãy thêm dải IP rồi chạy lại"))
}
pub async fn release_ips(c: &mut PgConnection, sid: i64) -> Res<()> {
    sqlx::query("UPDATE ip_addresses SET status='free',service_id=NULL,rdns=NULL,released_at=now() WHERE service_id=$1").bind(sid).execute(c).await?;
    Ok(())
}
/// Trộn cấu hình; số có dấu `+` hoặc tuỳ chọn cộng dồn thì cộng vào giá trị gốc.
fn overlay(cfg: &mut Value, extra: &Value) {
    for (k, v) in extra.as_object().into_iter().flatten() {
        let s = val_str(v);
        match s.strip_prefix('+').and_then(|n| n.parse::<f64>().ok()) {
            Some(n) => { let base: f64 = val_str(&cfg[k]).parse().unwrap_or(0.0); cfg[k] = json!((base + n) as i64); }
            None => { cfg[k] = v.clone(); }
        }
    }
}
pub fn build_config(module_config: &Value, defs: &Value, options: &Value, addons: &[Value], over: &Value) -> Value {
    let mut cfg = if module_config.is_object() { module_config.clone() } else { json!({}) };
    for (k, v) in options.as_object().into_iter().flatten() {
        let d = defs.as_array().and_then(|a| a.iter().find(|d| d["key"] == json!(k)));
        // Tuỳ chọn kiểu số lượng có `add` thì cộng thêm vào cấu hình gốc (vd thêm RAM), nhân theo `unit`.
        match d.filter(|d| d["add"] == json!(true)) {
            Some(d) => { let n: i64 = val_str(v).parse().unwrap_or(0); overlay(&mut cfg, &json!({k: format!("+{}", n * d["unit"].as_i64().unwrap_or(1))})); }
            None => { cfg[k] = v.clone(); }
        }
    }
    for a in addons { overlay(&mut cfg, a); }
    merge(&mut cfg, over);
    cfg
}
pub struct Loaded { pub ctx: Ctx, pub module: std::sync::Arc<dyn htc_modules::Module>, pub client_id: i64, pub status: String, pub addon: bool }
pub async fn load(app: &App, sid: i64, op: &str) -> Result<Loaded, OpErr> {
    let mut tx = app.db.begin().await?;
    let s = sqlx::query("SELECT s.*,p.module,p.module_config,p.options AS defs,p.server_group_id,row_to_json(c)::jsonb AS cl FROM services s JOIN products p ON p.id=s.product_id JOIN clients c ON c.id=s.client_id WHERE s.id=$1 FOR UPDATE OF s").bind(sid).fetch_one(&mut *tx).await?;
    let addon = s.get::<Option<i64>, _>("addon_id").is_some();
    let mid: String = if addon { "manual".into() } else { s.get("module") };
    let module = app.reg.module(&mid)?;
    let meta = module.meta();
    if !meta.supports(op) { return Err(ModError::Unsupported(op.into()).into()); }
    let (name, dom): (String, Option<String>) = (s.get("name"), s.get("domain"));
    let addons: Vec<Value> = sqlx::query_scalar("SELECT a.module_config FROM services s JOIN addons a ON a.id=s.addon_id WHERE s.parent_id=$1 AND s.status='active'").bind(sid).fetch_all(&mut *tx).await?;
    let mut cfg = build_config(&s.get("module_config"), &s.get("defs"), &s.get("options"), &addons, &s.get("config"));
    let mut server_id: Option<i64> = s.get("server_id");
    let group: Option<i64> = s.get("server_group_id");
    if server_id.is_none() && !matches!(mid.as_str(), "manual" | "ai_plan") {
        server_id = pick_server(&mut tx, &mid, group).await?;
        if server_id.is_none() { return Err(conflict(format!("không còn máy chủ `{mid}` nào nhận thêm dịch vụ")).into()); }
    }
    let mut server = ServerCtx::default();
    if let Some(id) = server_id {
        let r = sqlx::query("SELECT * FROM servers WHERE id=$1").bind(id).fetch_one(&mut *tx).await?;
        server = server_ctx(app, &r)?;
    }
    let (mut user, mut pass) = (s.get::<Option<String>, _>("username").unwrap_or_default(), app.vault.open_opt(s.get::<Option<&str>, _>("password_enc"))?);
    if op == "create" {
        if pass.is_empty() { pass = htc_modules::gen_password(16); }
        if user.is_empty() && meta.category == "hosting" { user = htc_modules::gen_username(dom.as_deref().unwrap_or(""), sid); }
    }
    if matches!(op, "create" | "change_package") && meta.product_fields.iter().any(|f| f.key == "ip_count") {
        let n = val_str(&cfg["ip_count"]).parse().unwrap_or(if meta.category == "vm" { 1 } else { 0 });
        allocate(&mut tx, sid, group, n, false).await?;
        let n6 = val_str(&cfg["ipv6_count"]).parse().unwrap_or(0);
        if n6 > 0 { allocate(&mut tx, sid, group, n6, true).await?; }
    }
    let ips = sqlx::query("SELECT host(a.address) a,masklen(p.cidr) m,coalesce(host(p.gateway),'') g,p.vlan,coalesce(p.bridge,'') b,p.dns FROM ip_addresses a JOIN ip_pools p ON p.id=a.pool_id WHERE a.service_id=$1 ORDER BY family(a.address),a.id").bind(sid).fetch_all(&mut *tx).await?.iter().map(|r| IpLease { address: r.get("a"), prefix: r.get::<i32, _>("m") as u8, gateway: r.get("g"), vlan: r.get("vlan"), bridge: r.get("b"), dns: r.get("dns") }).collect();
    let tpl = val_str(&cfg["template"]);
    if !tpl.is_empty() {
        // Thư viện hệ điều hành: cùng một mẫu có mã khác nhau trên từng máy chủ/module.
        if let Some(r) = sqlx::query("SELECT refs,image_url,sha256 FROM os_templates WHERE enabled AND (id::text=$1 OR name=$1)").bind(&tpl).fetch_optional(&mut *tx).await? {
            let refs: Value = r.get(0);
            let x = [server.id.to_string(), mid.clone()].iter().map(|k| val_str(&refs[k])).find(|x| !x.is_empty()).unwrap_or(tpl);
            cfg["template"] = json!(x);
            cfg["template_url"] = json!(r.get::<Option<String>, _>(1));
            cfg["template_sha256"] = json!(r.get::<Option<String>, _>(2));
        }
    }
    let data: Value = s.get("data");
    let kid: Vec<i64> = data["ssh_key_ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
    let ssh_keys = sqlx::query_scalar("SELECT public_key FROM ssh_keys WHERE client_id=$1 AND id=ANY($2)").bind(s.get::<i64, _>("client_id")).bind(kid).fetch_all(&mut *tx).await?;
    // Lưu trước khi gọi ra ngoài: nếu tiến trình chết giữa chừng thì lần sau dùng lại đúng thông tin này.
    if op == "create" { sqlx::query("UPDATE services SET server_id=$2,username=nullif($3,''),password_enc=$4,status='provisioning' WHERE id=$1").bind(sid).bind(server_id).bind(&user).bind(app.vault.seal(&pass)).execute(&mut *tx).await?; }
    let c: Value = s.get("cl");
    let g = |k: &str| val_str(&c[k]);
    let client = ClientCtx { id: s.get("client_id"), name: format!("{} {}", g("last_name"), g("first_name")).trim().into(), email: g("email"), company: g("company"), phone: g("phone"), address: g("address"), city: g("city"), country: g("country") };
    let ctx = Ctx { server, service: ServiceCtx { id: sid, name, domain: dom.unwrap_or_default(), username: user, password: pass, config: cfg, data, ips, ssh_keys, client } };
    let l = Loaded { ctx, module, client_id: s.get("client_id"), status: s.get("status"), addon };
    tx.commit().await?;
    Ok(l)
}
pub async fn save(app: &App, sid: i64, o: &Outcome) -> Res<()> {
    let ips: Vec<String> = o.ips.iter().filter(|i| i.parse::<std::net::IpAddr>().is_ok()).cloned().collect();
    sqlx::query("UPDATE services SET data=data||$2,username=coalesce($3,username),password_enc=coalesce($4,password_enc),ips=CASE WHEN cardinality($5::text[])>0 THEN $5 ELSE ips END,power=coalesce($6,power) WHERE id=$1")
        .bind(sid).bind(if o.data.is_object() { o.data.clone() } else { json!({}) }).bind(&o.username).bind(o.password.as_ref().map(|p| app.vault.seal(p))).bind(&ips).bind(&o.power).execute(&app.db).await?;
    for u in &o.usage {
        sqlx::query("INSERT INTO usage_records(service_id,metric,value,mode) VALUES($1,$2,$3::float8::numeric,$4)").bind(sid).bind(&u.metric).bind(u.value).bind(if u.gauge { "gauge" } else { "delta" }).execute(&app.db).await?;
    }
    Ok(())
}
pub async fn run(app: &App, sid: i64, op: &str, args: &Value) -> Result<Outcome, OpErr> {
    let l = load(app, sid, op).await?;
    match l.module.call(&l.ctx, op, args).await {
        Ok(o) => { save(app, sid, &o).await?; Ok(o) }
        Err(ModError::Partial { data, message }) => { save(app, sid, &Outcome::data(data.clone())).await?; Err(ModError::Partial { data, message }.into()) }
        Err(e) => Err(e.into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_layers() {
        let c = build_config(&json!({"cpu": 2, "ram_mb": 2048}), &json!([{"key": "ram_mb", "add": true, "unit": 1024}]), &json!({"ram_mb": "3", "template": "ubuntu"}), &[json!({"disk_gb": "+50"})], &json!({"cpu": 4}));
        assert_eq!(c, json!({"cpu": 4, "ram_mb": 5120, "template": "ubuntu", "disk_gb": 50}));
    }
}
