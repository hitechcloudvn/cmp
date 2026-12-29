//! Đăng nhập bằng Google, GitHub, OIDC bất kỳ (gồm HiTechCloud ID) và passkey (WebAuthn).
use super::{account::{one_time, take, ua, Who}, public::reseller, *};
use crate::{auth::{self, Ip}, crypto};
use axum::{extract::Path, http::HeaderMap};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use sha2::{Digest, Sha256};
use sqlx::Row;

struct Prov { auth: String, token: String, info: String, scope: &'static str, id: String, secret: String }
async fn provider(app: &App, p: &str) -> Res<Prov> {
    let o = app.setting("oauth").await?;
    let c = &o[p];
    let (id, secret) = (s(c, "client_id"), app.vault.open_opt(c["client_secret_enc"].as_str())?);
    if id.is_empty() { return Err(not_found("chưa bật cách đăng nhập này")); }
    let f = |a: &str, t: &str, i: &str, sc| Prov { auth: a.into(), token: t.into(), info: i.into(), scope: sc, id: id.clone(), secret: secret.clone() };
    Ok(match p {
        "google" => f("https://accounts.google.com/o/oauth2/v2/auth", "https://oauth2.googleapis.com/token", "https://openidconnect.googleapis.com/v1/userinfo", "openid email profile"),
        "github" => f("https://github.com/login/oauth/authorize", "https://github.com/login/oauth/access_token", "https://api.github.com/user", "read:user user:email"),
        "oidc" => {
            let d: Value = app.http.get(format!("{}/.well-known/openid-configuration", need(c, "issuer")?.trim_end_matches('/'))).send().await.and_then(|r| r.error_for_status()).map_err(|e| bad(format!("OIDC: {e}")))?.json().await.map_err(|e| bad(format!("OIDC: {e}")))?;
            f(&s(&d, "authorization_endpoint"), &s(&d, "token_endpoint"), &s(&d, "userinfo_endpoint"), "openid email profile")
        }
        _ => return Err(not_found("không có nhà cung cấp này")),
    })
}
/// `redirect_uri` luôn là trang callback của đúng cổng đang mở; Origin lạ bị từ chối.
async fn portal(app: &App, h: &HeaderMap) -> Res<String> {
    if let Some(r) = reseller(app, h).await? { return Ok(format!("https://{}", s(&r, "domain"))); }
    Ok(app.cfg.portal_url.trim_end_matches('/').into())
}
pub async fn start(State(app): State<App>, h: HeaderMap, Path(p): Path<String>) -> Res {
    let v = provider(&app, &p).await?;
    let ver = crypto::token("");
    let back = format!("{}/login/{p}", portal(&app, &h).await?);
    let mut c = app.db.acquire().await?;
    let st = one_time(&mut c, "oauth", 0, 15, json!({"verifier": ver, "provider": p, "back": back})).await?;
    let mut u = url::Url::parse(&v.auth).map_err(|_| bad("địa chỉ OIDC sai"))?;
    u.query_pairs_mut().append_pair("client_id", &v.id).append_pair("redirect_uri", &back).append_pair("response_type", "code").append_pair("scope", v.scope).append_pair("state", &st).append_pair("code_challenge", &B64.encode(Sha256::digest(ver.as_bytes()))).append_pair("code_challenge_method", "S256");
    // `state` trả riêng để trình duyệt giữ lại và so khi quay về (chống đăng nhập chéo).
    Ok(Json(json!({"url": u.to_string(), "state": st})))
}
pub async fn finish(State(app): State<App>, Ip(ip): Ip, h: HeaderMap, Path(p): Path<String>, Json(b): Json<Value>) -> Res {
    let (_, d) = take(&app, "oauth", &need(&b, "state")?).await?;
    if d["provider"] != json!(p) { return Err(bad("sai nhà cung cấp")); }
    let v = provider(&app, &p).await?;
    let up = |e: reqwest::Error| unauth(format!("nhà cung cấp từ chối: {}", e.without_url()));
    let form = [("grant_type", "authorization_code".to_string()), ("code", need(&b, "code")?), ("redirect_uri", s(&d, "back")), ("client_id", v.id), ("client_secret", v.secret), ("code_verifier", s(&d, "verifier"))];
    let t: Value = app.http.post(&v.token).header("accept", "application/json").form(&form).send().await.map_err(up)?.error_for_status().map_err(up)?.json().await.map_err(up)?;
    let get = |u: String| app.http.get(u).bearer_auth(s(&t, "access_token")).header("user-agent", "HiTechCloud-CMP").header("accept", "application/json").send();
    let me: Value = get(v.info).await.map_err(up)?.error_for_status().map_err(up)?.json().await.map_err(up)?;
    let sub = if p == "github" { s(&me, "id") } else { s(&me, "sub") };
    if sub.is_empty() { return Err(unauth("nhà cung cấp không trả mã người dùng")); }
    let res = reseller(&app, &h).await?.and_then(|r| r["id"].as_i64());
    let mut id: Option<i64> = sqlx::query_scalar("SELECT i.client_id FROM identities i JOIN clients c ON c.id=i.client_id WHERE i.provider=$1 AND i.subject=$2 AND c.reseller_id IS NOT DISTINCT FROM $3").bind(&p).bind(&sub).bind(res).fetch_optional(&app.db).await?;
    if id.is_none() {
        let (email, ok) = if p == "github" {
            let l: Value = get("https://api.github.com/user/emails".into()).await.map_err(up)?.json().await.map_err(up)?;
            l.as_array().and_then(|a| a.iter().find(|e| e["primary"] == json!(true))).map(|e| (s(e, "email"), e["verified"] == json!(true))).unwrap_or_default()
        } else { (s(&me, "email"), me["email_verified"] == json!(true) || me["email_verified"] == json!("true")) };
        // Chỉ nối tài khoản khi nhà cung cấp cam kết email đã xác minh, và phía CMP cũng đã xác minh.
        if !ok || email.is_empty() { return Err(forbidden("email tại nhà cung cấp chưa được xác minh")); }
        let old: Option<(i64, bool)> = sqlx::query_as("SELECT id,email_verified_at IS NOT NULL FROM clients WHERE lower(email)=lower($1) AND reseller_id IS NOT DISTINCT FROM $2").bind(&email).bind(res).fetch_optional(&app.db).await?;
        let cid = match old {
            Some((i, true)) => i,
            Some((_, false)) => return Err(conflict("email này đã có tài khoản chưa xác minh; hãy đăng nhập bằng mật khẩu và xác minh email trước")),
            None => {
                if app.setting("features").await?["registration"] == json!(false) { return Err(forbidden("đang tạm đóng đăng ký")); }
                let first = [s(&me, "given_name"), s(&me, "name"), s(&me, "login")].into_iter().find(|x| !x.is_empty()).unwrap_or_default();
                let i = super::account::create_client(&app, &json!({"email": email, "first_name": first, "last_name": s(&me, "family_name")}), res, None).await?;
                exec!(&app.db, "UPDATE clients SET email_verified_at=now() WHERE id=$1", i);
                i
            }
        };
        exec!(&app.db, "INSERT INTO identities(client_id,provider,subject) VALUES($1,$2,$3) ON CONFLICT DO NOTHING", cid, &p, &sub);
        id = Some(cid);
    }
    finish_login(&app, id.unwrap(), &p, &ip, &h).await
}
async fn finish_login(app: &App, id: i64, how: &str, ip: &str, h: &HeaderMap) -> Res {
    let st: String = sqlx::query_scalar("UPDATE clients SET last_login_at=now() WHERE id=$1 RETURNING status").bind(id).fetch_one(&app.db).await?;
    if st != "active" { return Err(forbidden("tài khoản không hoạt động")); }
    app.audit("client", Some(id), "login", how, ip, json!({})).await;
    Ok(Json(json!({"token": auth::new_session(app, "client", id, None, None, ip, &ua(h)).await?})))
}
// ---- Passkey ----
async fn rp(app: &App, h: &HeaderMap) -> Res<(String, String)> {
    let o = portal(app, h).await?;
    Ok((url::Url::parse(&o).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default(), o))
}
pub async fn pk_login_options(State(app): State<App>, h: HeaderMap) -> Res {
    let mut c = app.db.acquire().await?;
    let ch = one_time(&mut c, "passkey", 0, 5, json!({})).await?;
    Ok(Json(json!({"challenge": B64.encode(&ch), "token": ch, "rpId": rp(&app, &h).await?.0, "userVerification": "required", "timeout": 120000})))
}
pub async fn pk_reg_options(State(app): State<App>, h: HeaderMap, w: Who) -> Res {
    let ("client", _, id) = w.own()? else { return Err(forbidden("passkey dành cho khách hàng")) };
    let mut c = app.db.acquire().await?;
    let ch = one_time(&mut c, "passkey_reg", id, 5, json!({})).await?;
    let u = sqlx::query("SELECT email,trim(last_name||' '||first_name) FROM clients WHERE id=$1").bind(id).fetch_one(&mut *c).await?;
    let ex: Vec<String> = sqlx::query_scalar("SELECT credential_id FROM passkeys WHERE client_id=$1").bind(id).fetch_all(&mut *c).await?;
    Ok(Json(json!({"token": ch, "publicKey": {"challenge": B64.encode(&ch), "rp": {"id": rp(&app, &h).await?.0, "name": app.setting("company").await?["name"]}, "user": {"id": B64.encode(format!("c{id}")), "name": u.get::<String, _>(0), "displayName": u.get::<String, _>(1)}, "pubKeyCredParams": [{"type": "public-key", "alg": -7}], "authenticatorSelection": {"residentKey": "required", "userVerification": "required"}, "excludeCredentials": ex.iter().map(|i| json!({"type": "public-key", "id": i})).collect::<Vec<_>>(), "attestation": "none"}})))
}
fn b64(v: &Value, k: &str) -> Res<Vec<u8>> { B64.decode(s(v, k).trim_end_matches('=')).map_err(|_| bad(format!("`{k}` sai mã hoá"))) }
fn check_client_data(raw: &[u8], typ: &str, token: &str, origin: &str) -> Res<()> {
    let d: Value = serde_json::from_slice(raw).map_err(|_| bad("clientData sai"))?;
    if d["type"] != json!(typ) || s(&d, "challenge") != B64.encode(token) || s(&d, "origin") != origin { return Err(unauth("passkey không dành cho trang này")); }
    Ok(())
}
/// Trả (cờ, bộ đếm). Yêu cầu có mặt người dùng và đã xác minh sinh trắc/PIN.
fn check_auth_data(a: &[u8], rp: &str) -> Res<(u8, u32)> {
    if a.len() < 37 || a[..32] != Sha256::digest(rp.as_bytes())[..] || a[32] & 5 != 5 { return Err(unauth("dữ liệu passkey không hợp lệ")); }
    Ok((a[32], u32::from_be_bytes([a[33], a[34], a[35], a[36]])))
}
/// Lấy khoá P-256 (x, y) từ khoá công khai COSE.
fn cose_p256(b: &[u8]) -> Option<Vec<u8>> {
    let v: ciborium::Value = ciborium::from_reader(b).ok()?;
    let g = |k: i64| v.as_map()?.iter().find(|(a, _)| a.as_integer() == Some(k.into())).map(|(_, v)| v.clone());
    if g(3)?.as_integer()? != (-7).into() || g(-1)?.as_integer()? != 1.into() { return None; }
    let mut out = vec![4u8];
    for k in [-2, -3] { let c = g(k)?.into_bytes().ok()?; if c.len() != 32 { return None; } out.extend(c); }
    Some(out)
}
pub async fn pk_register(State(app): State<App>, h: HeaderMap, w: Who, Json(b): Json<Value>) -> Res {
    let ("client", _, id) = w.own()? else { return Err(forbidden("passkey dành cho khách hàng")) };
    let tok = need(&b, "token")?;
    let (owner, _) = take(&app, "passkey_reg", &tok).await?;
    if owner != id { return Err(forbidden("sai tài khoản")); }
    let (rpid, origin) = rp(&app, &h).await?;
    check_client_data(&b64(&b, "client_data")?, "webauthn.create", &tok, &origin)?;
    let att: ciborium::Value = ciborium::from_reader(&b64(&b, "attestation")?[..]).map_err(|_| bad("attestation sai"))?;
    let ad = att.as_map().and_then(|m| m.iter().find(|(k, _)| k.as_text() == Some("authData"))).and_then(|(_, v)| v.as_bytes().cloned()).ok_or_else(|| bad("thiếu authData"))?;
    let (fl, cnt) = check_auth_data(&ad, &rpid)?;
    if fl & 0x40 == 0 || ad.len() < 55 { return Err(bad("thiếu khoá công khai")); }
    let n = u16::from_be_bytes([ad[53], ad[54]]) as usize;
    let cred = ad.get(55..55 + n).ok_or_else(|| bad("thiếu mã khoá"))?;
    let key = cose_p256(&ad[55 + n..]).ok_or_else(|| bad("chỉ hỗ trợ khoá ES256"))?;
    let name = s(&b, "name");
    exec!(&app.db, "INSERT INTO passkeys(client_id,name,credential_id,public_key,counter) VALUES($1,$2,$3,$4,$5)", id, if name.is_empty() { "Passkey".into() } else { name }, B64.encode(cred), key, cnt as i64);
    ok()
}
pub async fn pk_login(State(app): State<App>, Ip(ip): Ip, h: HeaderMap, Json(b): Json<Value>) -> Res {
    use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
    auth::throttle(&app, &format!("login:{ip}"), 30, 15).await?;
    let tok = need(&b, "token")?;
    take(&app, "passkey", &tok).await?;
    let (rpid, origin) = rp(&app, &h).await?;
    let (cd, ad, sig) = (b64(&b, "client_data")?, b64(&b, "auth_data")?, b64(&b, "signature")?);
    check_client_data(&cd, "webauthn.get", &tok, &origin)?;
    let (_, cnt) = check_auth_data(&ad, &rpid)?;
    let r = sqlx::query("SELECT k.id,k.client_id,k.public_key,k.counter FROM passkeys k JOIN clients c ON c.id=k.client_id WHERE k.credential_id=$1 AND c.reseller_id IS NOT DISTINCT FROM $2").bind(need(&b, "id")?.trim_end_matches('=')).bind(reseller(&app, &h).await?.and_then(|r| r["id"].as_i64())).fetch_optional(&app.db).await?.ok_or_else(|| unauth("không nhận ra passkey này"))?;
    let mut msg = ad;
    msg.extend(Sha256::digest(&cd));
    let good = VerifyingKey::from_sec1_bytes(&r.get::<Vec<u8>, _>(2)).ok().zip(Signature::from_der(&sig).ok()).is_some_and(|(k, s)| k.verify(&msg, &s).is_ok());
    if !good { return Err(unauth("chữ ký passkey không đúng")); }
    // Bộ đếm lùi nghĩa là khoá đã bị sao chép.
    let old: i64 = r.get(3);
    if old > 0 && cnt as i64 <= old { return Err(unauth("passkey có dấu hiệu bị sao chép")); }
    exec!(&app.db, "UPDATE passkeys SET counter=$2,last_used_at=now() WHERE id=$1", r.get::<i64, _>(0), cnt as i64);
    finish_login(&app, r.get(1), "passkey", &ip, &h).await
}
pub async fn pk_list(State(app): State<App>, w: Who) -> Res { let (_, _, id) = w.own()?; Ok(Json(rows!(&app.db, "SELECT id,name,last_used_at,created_at FROM passkeys WHERE client_id=$1 AND $2 ORDER BY id", id, matches!(w, Who::C(_))))) }
pub async fn pk_delete(State(app): State<App>, w: Who, Path(k): Path<i64>) -> Res { let ("client", _, id) = w.own()? else { return Err(forbidden("passkey dành cho khách hàng")) }; exec!(&app.db, "DELETE FROM passkeys WHERE id=$1 AND client_id=$2", k, id); ok() }
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webauthn_checks() {
        let cd = json!({"type": "webauthn.get", "challenge": B64.encode("cmpt_x"), "origin": "https://p.vn"}).to_string();
        assert!(check_client_data(cd.as_bytes(), "webauthn.get", "cmpt_x", "https://p.vn").is_ok());
        assert!(check_client_data(cd.as_bytes(), "webauthn.get", "cmpt_x", "https://evil.vn").is_err());
        assert!(check_client_data(cd.as_bytes(), "webauthn.get", "cmpt_y", "https://p.vn").is_err());
        let mut a = Sha256::digest(b"p.vn").to_vec();
        a.extend([5, 0, 0, 0, 9]);
        assert_eq!(check_auth_data(&a, "p.vn").unwrap(), (5, 9));
        a[32] = 1;
        assert!(check_auth_data(&a, "p.vn").is_err(), "bắt buộc xác minh người dùng");
        let k = ciborium::Value::Map(vec![(1.into(), 2.into()), (3.into(), ciborium::Value::Integer((-7).into())), (ciborium::Value::Integer((-1).into()), 1.into()), (ciborium::Value::Integer((-2).into()), ciborium::Value::Bytes(vec![1; 32])), (ciborium::Value::Integer((-3).into()), ciborium::Value::Bytes(vec![2; 32]))]);
        let mut o = vec![];
        ciborium::into_writer(&k, &mut o).unwrap();
        assert_eq!(cose_p256(&o).unwrap().len(), 65);
    }
}
