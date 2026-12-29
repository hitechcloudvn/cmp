//! Đăng ký, đăng nhập, xác thực hai lớp, đặt lại mật khẩu — cho cả khách hàng và nhân viên.
use super::{public::reseller, *};
use crate::{auth::{self, Client, Ip, Staff}, crypto, events};
use axum::{extract::Path, http::HeaderMap};
use chrono::Utc;
use sqlx::Row;

pub fn api() -> Api {
    Api::new().post("/register", "Khách đăng ký tài khoản", register).post("/login", "Khách đăng nhập", login).post("/staff/login", "Nhân viên đăng nhập", staff_login).post("/logout", "Đăng xuất", logout)
        .post("/forgot", "Xin đặt lại mật khẩu", forgot).post("/reset", "Đặt lại mật khẩu", reset).post("/verify", "Xác minh email", verify).post("/exchange", "Đổi mã một lần lấy phiên", exchange)
        .get("/sessions", "Các phiên đang đăng nhập", sessions).del("/sessions/{id}", "Thu hồi phiên", revoke).post("/totp/setup", "Bắt đầu bật xác thực hai lớp", totp_setup).post("/totp/enable", "Xác nhận bật hai lớp", totp_enable).post("/totp/disable", "Tắt hai lớp", totp_disable).post("/password", "Đổi mật khẩu", password)
        .get("/social/{provider}", "Bắt đầu đăng nhập Google/GitHub/OIDC", social::start).post("/social/{provider}", "Hoàn tất đăng nhập liên kết", social::finish)
        .post("/passkey/options", "Yêu cầu đăng nhập bằng passkey", social::pk_login_options).post("/passkey/login", "Đăng nhập bằng passkey", social::pk_login).post("/passkey/register-options", "Yêu cầu thêm passkey", social::pk_reg_options).post("/passkey/register", "Thêm passkey", social::pk_register).get("/passkeys", "Danh sách passkey", social::pk_list).del("/passkeys/{id}", "Xoá passkey", social::pk_delete)
}
pub fn ua(h: &HeaderMap) -> String { h.get("user-agent").and_then(|v| v.to_str().ok()).unwrap_or("").to_string() }
fn valid_email(e: &str) -> bool { e.len() <= 254 && e.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !e.contains(char::is_whitespace)) }
pub async fn create_client(app: &App, b: &Value, reseller: Option<i64>, pw: Option<String>) -> Res<i64> {
    let email = need(b, "email")?.to_lowercase();
    if !valid_email(&email) { return Err(bad("email không hợp lệ")); }
    let hash = match pw { Some(p) => { auth::check_new_password(&p)?; crypto::hash_password(p).await? } None => "!".into() };
    let cur = s(b, "currency");
    let mut tx = app.db.begin().await?;
    let id: i64 = sqlx::query_scalar("INSERT INTO clients(reseller_id,email,password_hash,first_name,last_name,company,tax_id,phone,address,city,state,country,currency,language,marketing_opt_in,referred_by,custom) VALUES($1,$2,$3,$4,$5,nullif($6,''),nullif($7,''),nullif($8,''),nullif($9,''),nullif($10,''),nullif($11,''),coalesce(nullif($12,''),'VN'),coalesce((SELECT code FROM currencies WHERE code=$13 AND enabled),(SELECT code FROM currencies WHERE is_default)),CASE WHEN $14='en' THEN 'en' ELSE 'vi' END,$15,(SELECT id FROM affiliates WHERE code=$16 AND enabled),jsonb_strip_nulls(jsonb_build_object('id_number',nullif($17,''),'birthday',nullif($18,'')))) RETURNING id")
        .bind(reseller).bind(&email).bind(hash).bind(s(b, "first_name")).bind(s(b, "last_name")).bind(s(b, "company")).bind(s(b, "tax_id")).bind(s(b, "phone")).bind(s(b, "address")).bind(s(b, "city")).bind(s(b, "state")).bind(s(b, "country")).bind(cur).bind(s(b, "language")).bind(b["marketing_opt_in"] == json!(true)).bind(s(b, "ref")).bind(s(b, "id_number")).bind(s(b, "birthday"))
        .fetch_one(&mut *tx).await.map_err(|e| match AppError::from(e) { e if e.code == "conflict" => conflict("email này đã có tài khoản"), e => e })?;
    send_verify(&mut tx, id).await?;
    tx.commit().await?;
    Ok(id)
}
pub async fn send_verify(c: &mut sqlx::PgConnection, id: i64) -> Res<()> {
    let t = one_time(c, "verify", id, 48 * 60, json!({})).await?;
    let link = link(c, id, &format!("/verify?token={t}")).await?;
    events::mail(c, "client.verify", id, None, json!({"link": link})).await
}
/// Liên kết về đúng cổng của khách: cổng đại lý hoặc cổng chính.
async fn link(c: &mut sqlx::PgConnection, client: i64, path: &str) -> Res<String> {
    let base: Option<String> = sqlx::query_scalar("SELECT coalesce((SELECT 'https://'||r.domain FROM clients c JOIN resellers r ON r.id=c.reseller_id WHERE c.id=$1 AND r.domain IS NOT NULL),(SELECT value->>'portal_url' FROM settings WHERE key='runtime'))").bind(client).fetch_one(c).await?;
    Ok(format!("{}{path}", base.unwrap_or_default()))
}
pub async fn one_time(c: &mut sqlx::PgConnection, purpose: &str, subject: i64, mins: i32, data: Value) -> Res<String> {
    let t = crypto::token("cmpt_");
    exec!(c, "INSERT INTO one_time_tokens(token_hash,purpose,subject_id,expires_at,data) VALUES($1,$2,$3,now()+make_interval(mins=>$4),$5)", crypto::sha(&t), purpose, subject, mins, data);
    Ok(t)
}
pub async fn take(app: &App, purpose: &str, t: &str) -> Res<(i64, Value)> {
    sqlx::query_as("DELETE FROM one_time_tokens WHERE token_hash=$1 AND purpose=$2 AND expires_at>now() RETURNING subject_id,data").bind(crypto::sha(t)).bind(purpose).fetch_optional(&app.db).await?.ok_or_else(|| bad("liên kết không đúng hoặc đã hết hạn"))
}
async fn register(State(app): State<App>, Ip(ip): Ip, h: HeaderMap, Json(b): Json<Value>) -> Res {
    if app.setting("features").await?["registration"] == json!(false) { return Err(forbidden("đang tạm đóng đăng ký")); }
    auth::throttle(&app, &format!("register:{ip}"), 10, 60).await?;
    let r = reseller(&app, &h).await?.and_then(|r| r["id"].as_i64());
    let id = create_client(&app, &b, r, Some(need(&b, "password")?)).await?;
    app.audit("client", Some(id), "register", &id.to_string(), &ip, json!({})).await;
    Ok(Json(json!({"token": auth::new_session(&app, "client", id, None, None, &ip, &ua(&h)).await?, "client_id": id})))
}
fn check_totp(app: &App, enabled: bool, enc: Option<&str>, code: &str) -> Res<()> {
    if !enabled { return Ok(()); }
    if code.is_empty() { return Err(AppError { status: axum::http::StatusCode::UNAUTHORIZED, code: "totp_required", message: "nhập mã xác thực hai lớp".into() }); }
    if crypto::totp_ok(&app.vault.open_opt(enc)?, code, Utc::now().timestamp()) { Ok(()) } else { Err(AppError { status: axum::http::StatusCode::UNAUTHORIZED, code: "totp_invalid", message: "mã xác thực không đúng".into() }) }
}
/// Một mã TOTP chỉ dùng được một lần.
async fn burn_totp(app: &App, kind: &str, id: i64, enabled: bool, code: &str) -> Res<()> {
    if !enabled { return Ok(()); }
    auth::throttle(app, &format!("totp-used:{kind}:{id}:{}", code.trim()), 1, 3).await.map_err(|_| unauth("mã đã dùng, hãy đợi mã mới"))
}
async fn login(State(app): State<App>, Ip(ip): Ip, h: HeaderMap, Json(b): Json<Value>) -> Res {
    let (email, pw) = (need(&b, "email")?.to_lowercase(), need(&b, "password")?);
    auth::throttle(&app, &format!("login:{ip}"), 30, 15).await?;
    auth::throttle(&app, &format!("login:{email}"), 10, 15).await?;
    let res = reseller(&app, &h).await?.and_then(|r| r["id"].as_i64());
    let r = sqlx::query("SELECT id,NULL::bigint contact,password_hash,totp_enabled,totp_secret_enc,status FROM clients WHERE lower(email)=$1 AND reseller_id IS NOT DISTINCT FROM $2 UNION ALL SELECT c.client_id,c.id,coalesce(c.password_hash,'!'),false,NULL,k.status FROM client_contacts c JOIN clients k ON k.id=c.client_id WHERE lower(c.email)=$1 AND c.active AND k.reseller_id IS NOT DISTINCT FROM $2 LIMIT 1").bind(&email).bind(res).fetch_optional(&app.db).await?;
    // Luôn băm một lần để thời gian phản hồi không tiết lộ email có tồn tại hay không.
    let hash = r.as_ref().map(|r| r.get::<String, _>("password_hash")).unwrap_or("$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHRzb21lc2FsdA$RdescudvJCsgt3ub+b7dWRWJTmaaJObG".into());
    let good = crypto::verify_password(pw, hash).await;
    let Some(r) = r.filter(|_| good) else { return Err(unauth("email hoặc mật khẩu không đúng")) };
    if r.get::<String, _>("status") != "active" { return Err(forbidden("tài khoản không hoạt động, hãy liên hệ hỗ trợ")); }
    let id: i64 = r.get("id");
    check_totp(&app, r.get("totp_enabled"), r.get("totp_secret_enc"), &s(&b, "totp"))?;
    burn_totp(&app, "client", id, r.get("totp_enabled"), &s(&b, "totp")).await?;
    exec!(&app.db, "DELETE FROM login_attempts WHERE key=$1", format!("login:{email}"));
    exec!(&app.db, "UPDATE clients SET last_login_at=now() WHERE id=$1", id);
    app.audit("client", Some(id), "login", &id.to_string(), &ip, json!({"contact_id": r.get::<Option<i64>, _>("contact")})).await;
    Ok(Json(json!({"token": auth::new_session(&app, "client", id, r.get("contact"), None, &ip, &ua(&h)).await?})))
}
async fn staff_login(State(app): State<App>, Ip(ip): Ip, h: HeaderMap, Json(b): Json<Value>) -> Res {
    let (email, pw) = (need(&b, "email")?.to_lowercase(), need(&b, "password")?);
    auth::throttle(&app, &format!("slogin:{ip}"), 20, 15).await?;
    auth::throttle(&app, &format!("slogin:{email}"), 8, 15).await?;
    let r = sqlx::query("SELECT id,password_hash,totp_enabled,totp_secret_enc FROM staff WHERE lower(email)=$1 AND active").bind(&email).fetch_optional(&app.db).await?;
    let hash = r.as_ref().map(|r| r.get::<String, _>("password_hash")).unwrap_or("$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHRzb21lc2FsdA$RdescudvJCsgt3ub+b7dWRWJTmaaJObG".into());
    let good = crypto::verify_password(pw, hash).await;
    let Some(r) = r.filter(|_| good) else { app.audit("staff", None, "login.failed", &email, &ip, json!({})).await; return Err(unauth("email hoặc mật khẩu không đúng")) };
    let id: i64 = r.get("id");
    check_totp(&app, r.get("totp_enabled"), r.get("totp_secret_enc"), &s(&b, "totp"))?;
    burn_totp(&app, "staff", id, r.get("totp_enabled"), &s(&b, "totp")).await?;
    exec!(&app.db, "DELETE FROM login_attempts WHERE key=$1", format!("slogin:{email}"));
    exec!(&app.db, "UPDATE staff SET last_login_at=now() WHERE id=$1", id);
    app.audit("staff", Some(id), "login", &id.to_string(), &ip, json!({})).await;
    Ok(Json(json!({"token": auth::new_session(&app, "staff", id, None, None, &ip, &ua(&h)).await?})))
}
async fn logout(State(app): State<App>, h: HeaderMap) -> Res { if let Some(t) = auth::bearer(&h) { exec!(&app.db, "DELETE FROM sessions WHERE token_hash=$1", crypto::sha(&t)); } ok() }
async fn forgot(State(app): State<App>, Ip(ip): Ip, h: HeaderMap, Json(b): Json<Value>) -> Res {
    let email = need(&b, "email")?.to_lowercase();
    auth::throttle(&app, &format!("forgot:{ip}"), 10, 60).await?;
    auth::throttle(&app, &format!("forgot:{email}"), 3, 60).await?;
    let res = reseller(&app, &h).await?.and_then(|r| r["id"].as_i64());
    let mut c = app.db.acquire().await?;
    if let Some(id) = sqlx::query_scalar::<_, i64>("SELECT id FROM clients WHERE lower(email)=$1 AND reseller_id IS NOT DISTINCT FROM $2 AND status='active'").bind(&email).bind(res).fetch_optional(&mut *c).await? {
        let t = one_time(&mut c, "reset", id, 60, json!({})).await?;
        let l = link(&mut c, id, &format!("/reset?token={t}")).await?;
        events::mail(&mut c, "client.reset", id, None, json!({"link": l})).await?;
    }
    // Không tiết lộ email có tài khoản hay không.
    ok()
}
async fn reset(State(app): State<App>, Ip(ip): Ip, Json(b): Json<Value>) -> Res {
    let p = need(&b, "password")?;
    auth::check_new_password(&p)?;
    let (id, _) = take(&app, "reset", &need(&b, "token")?).await?;
    exec!(&app.db, "UPDATE clients SET password_hash=$2,email_verified_at=coalesce(email_verified_at,now()) WHERE id=$1", id, crypto::hash_password(p).await?);
    exec!(&app.db, "DELETE FROM sessions WHERE kind='client' AND subject_id=$1", id);
    app.audit("client", Some(id), "password.reset", &id.to_string(), &ip, json!({})).await;
    ok()
}
async fn verify(State(app): State<App>, Json(b): Json<Value>) -> Res {
    let (id, _) = take(&app, "verify", &need(&b, "token")?).await?;
    exec!(&app.db, "UPDATE clients SET email_verified_at=now() WHERE id=$1", id);
    ok()
}
/// Đổi mã một lần (nhân viên đăng nhập hộ, đại lý vào tài khoản khách) lấy phiên.
async fn exchange(State(app): State<App>, Ip(ip): Ip, h: HeaderMap, Json(b): Json<Value>) -> Res {
    let (id, d) = take(&app, "login_as", &need(&b, "token")?).await?;
    Ok(Json(json!({"token": auth::new_session(&app, "client", id, None, d["staff_id"].as_i64().or(Some(0)), &ip, &ua(&h)).await?})))
}
/// Người đang đăng nhập, bất kể là khách hay nhân viên.
pub enum Who { C(Client), S(Staff) }
impl axum::extract::FromRequestParts<App> for Who {
    type Rejection = AppError;
    async fn from_request_parts(p: &mut axum::http::request::Parts, app: &App) -> Result<Self, AppError> {
        if let Ok(s) = Staff::from_request_parts(p, app).await { return Ok(Who::S(s)); }
        Ok(Who::C(Client::from_request_parts(p, app).await?))
    }
}
impl Who {
    /// (loại, bảng, mã). Từ chối khoá API, người đăng nhập hộ và liên hệ phụ.
    pub fn own(&self) -> Res<(&'static str, &'static str, i64)> {
        match self { Who::C(c) => { c.owner_only()?; Ok(("client", "clients", c.id)) } Who::S(s) if s.api_key => Err(forbidden("khoá API không đổi được thông tin đăng nhập")), Who::S(s) => Ok(("staff", "staff", s.id)) }
    }
}
async fn sessions(State(app): State<App>, w: Who) -> Res { let (k, _, id) = w.own()?; Ok(Json(rows!(&app.db, "SELECT left(token_hash,16) id,ip,user_agent,created_at,expires_at,impersonator_id IS NOT NULL impersonated FROM sessions WHERE kind=$1 AND subject_id=$2 AND expires_at>now() ORDER BY created_at DESC", k, id))) }
async fn revoke(State(app): State<App>, w: Who, Path(sid): Path<String>) -> Res { let (k, _, id) = w.own()?; if sid.len() != 16 { return Err(bad("mã phiên không đúng")); } exec!(&app.db, "DELETE FROM sessions WHERE kind=$1 AND subject_id=$2 AND left(token_hash,16)=$3", k, id, sid); ok() }
async fn confirm_pw(app: &App, t: &str, id: i64, b: &Value) -> Res<()> {
    auth::throttle(app, &format!("confirm:{t}:{id}"), 10, 15).await?;
    let h: String = sqlx::query_scalar(&format!("SELECT password_hash FROM {t} WHERE id=$1")).bind(id).fetch_one(&app.db).await?;
    // Tài khoản tạo qua Google/GitHub chưa có mật khẩu.
    if h == "!" || crypto::verify_password(s(b, "current_password"), h).await { Ok(()) } else { Err(bad("mật khẩu hiện tại không đúng")) }
}
async fn totp_setup(State(app): State<App>, w: Who, Json(b): Json<Value>) -> Res {
    let (_, t, id) = w.own()?;
    confirm_pw(&app, t, id, &b).await?;
    let r = sqlx::query(&format!("SELECT email,totp_enabled FROM {t} WHERE id=$1")).bind(id).fetch_one(&app.db).await?;
    if r.get::<bool, _>(1) { return Err(bad("đã bật rồi, hãy tắt trước khi đổi")); }
    let sec = crypto::totp_secret();
    exec!(&app.db, &format!("UPDATE {t} SET totp_secret_enc=$2 WHERE id=$1"), id, app.vault.seal(&sec));
    let iss = app.setting("company").await?["name"].as_str().unwrap_or("CMP").to_string();
    let e = |x: &str| url::form_urlencoded::byte_serialize(x.as_bytes()).collect::<String>().replace('+', "%20");
    Ok(Json(json!({"secret": sec, "uri": format!("otpauth://totp/{}:{}?secret={sec}&issuer={}", e(&iss), e(&r.get::<String, _>(0)), e(&iss))})))
}
async fn totp_enable(State(app): State<App>, w: Who, Json(b): Json<Value>) -> Res {
    let (_, t, id) = w.own()?;
    let enc: Option<String> = sqlx::query_scalar(&format!("SELECT totp_secret_enc FROM {t} WHERE id=$1")).bind(id).fetch_one(&app.db).await?;
    if enc.is_none() || !crypto::totp_ok(&app.vault.open_opt(enc.as_deref())?, &need(&b, "code")?, Utc::now().timestamp()) { return Err(bad("mã không đúng")); }
    exec!(&app.db, &format!("UPDATE {t} SET totp_enabled=true WHERE id=$1"), id);
    ok()
}
async fn totp_disable(State(app): State<App>, w: Who, Json(b): Json<Value>) -> Res {
    let (_, t, id) = w.own()?;
    confirm_pw(&app, t, id, &b).await?;
    exec!(&app.db, &format!("UPDATE {t} SET totp_enabled=false,totp_secret_enc=NULL WHERE id=$1"), id);
    ok()
}
async fn password(State(app): State<App>, w: Who, h: HeaderMap, Json(b): Json<Value>) -> Res {
    let (k, t, id) = w.own()?;
    confirm_pw(&app, t, id, &b).await?;
    let p = need(&b, "password")?;
    auth::check_new_password(&p)?;
    exec!(&app.db, &format!("UPDATE {t} SET password_hash=$2 WHERE id=$1"), id, crypto::hash_password(p).await?);
    exec!(&app.db, "DELETE FROM sessions WHERE kind=$1 AND subject_id=$2 AND token_hash<>$3", k, id, crypto::sha(&auth::bearer(&h).unwrap_or_default()));
    ok()
}
