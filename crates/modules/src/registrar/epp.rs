//! EPP gốc (RFC 5730–5734) qua TLS, dùng cho registry và nhà đăng ký cấp EPP.
use super::*;
use crate::{path, remote, val_str, xml, ModError};
use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer, ServerName};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::{client::TlsStream, TlsConnector};

pub struct Epp;
type Io = TlsStream<tokio::net::TcpStream>;

const NS: &str = r#"xmlns="urn:ietf:params:xml:ns:epp-1.0""#;
fn frame(body: &str) -> String {
    let tr: u64 = rand::random();
    format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?><epp {NS}><command>{body}<clTRID>CMP-{tr:016x}</clTRID></command></epp>"#)
}
async fn write(io: &mut Io, s: &str) -> Result<()> {
    let mut b = (s.len() as u32 + 4).to_be_bytes().to_vec();
    b.extend_from_slice(s.as_bytes());
    io.write_all(&b).await.map_err(|e| ModError::Ambiguous(e.to_string()))?;
    io.flush().await.map_err(|e| ModError::Ambiguous(e.to_string()))
}
async fn read(io: &mut Io) -> Result<Value> {
    let go = async {
        let n = io.read_u32().await? as usize;
        if !(4..=4 << 20).contains(&n) {
            return Err(std::io::Error::other("độ dài khung EPP không hợp lệ"));
        }
        let mut b = vec![0; n - 4];
        io.read_exact(&mut b).await?;
        Ok(b)
    };
    let b = tokio::time::timeout(std::time::Duration::from_secs(60), go).await.map_err(|_| ModError::Ambiguous("EPP không trả lời".into()))?.map_err(|e| ModError::Ambiguous(e.to_string()))?;
    xml::parse(&String::from_utf8_lossy(&b)).map_err(remote)
}
async fn cmd(io: &mut Io, body: &str) -> Result<Value> {
    write(io, &frame(body)).await?;
    let v = read(io).await?;
    let r = path(&v, "epp.response.result");
    let code: i32 = val_str(&r["@code"]).parse().unwrap_or(0);
    if (1000..2000).contains(&code) {
        return Ok(v);
    }
    let msg = val_str(&r["msg"]["#text"]);
    let msg = format!("EPP {code} {}", if msg.is_empty() { val_str(&r["msg"]) } else { msg });
    Err(if code == 2303 { ModError::NotFound(msg) } else { remote(msg) })
}
async fn connect(r: &RegistrarCtx) -> Result<Io> {
    need(&r.hostname, "địa chỉ máy chủ EPP")?;
    let (host, port) = r.hostname.rsplit_once(':').and_then(|(h, p)| Some((h, p.parse().ok()?))).unwrap_or((r.hostname.as_str(), 700u16));
    let mut roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    for c in CertificateDer::pem_slice_iter(val_str(&r.config["ca_pem"]).as_bytes()).flatten() {
        roots.add(c).map_err(|e| cfg_err(e.to_string()))?;
    }
    let b = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions().map_err(|e| cfg_err(e.to_string()))?
        .with_root_certificates(roots);
    let (cert, key) = (val_str(&r.config["client_cert"]), val_str(&r.config["client_key"]));
    let conf = if cert.is_empty() {
        b.with_no_client_auth()
    } else {
        let chain = CertificateDer::pem_slice_iter(cert.as_bytes()).collect::<std::result::Result<Vec<_>, _>>().map_err(|e| cfg_err(e.to_string()))?;
        b.with_client_auth_cert(chain, PrivateKeyDer::from_pem_slice(key.as_bytes()).map_err(|e| cfg_err(e.to_string()))?).map_err(|e| cfg_err(e.to_string()))?
    };
    let name = ServerName::try_from(host.to_string()).map_err(|e| cfg_err(e.to_string()))?;
    let go = async {
        let t = tokio::net::TcpStream::connect((host, port)).await?;
        TlsConnector::from(Arc::new(conf)).connect(name, t).await
    };
    let mut io = tokio::time::timeout(std::time::Duration::from_secs(15), go).await.map_err(|_| ModError::Connect("hết giờ".into()))?.map_err(|e| ModError::Connect(e.to_string()))?;
    let greeting = read(&mut io).await?;
    let uris = |p: &str| xml::list(path(&greeting, p)).iter().map(val_str).collect::<Vec<_>>();
    let objs: String = uris("epp.greeting.svcMenu.objURI").iter().map(|u| format!("<objURI>{}</objURI>", xml::esc(u))).collect();
    let exts: String = uris("epp.greeting.svcMenu.svcExtension.extURI").iter().map(|u| format!("<extURI>{}</extURI>", xml::esc(u))).collect();
    let exts = if exts.is_empty() { exts } else { format!("<svcExtension>{exts}</svcExtension>") };
    cmd(&mut io, &format!("<login><clID>{}</clID><pw>{}</pw><options><version>1.0</version><lang>en</lang></options><svcs>{objs}{exts}</svcs></login>", xml::esc(&r.username), xml::esc(&r.secret))).await?;
    Ok(io)
}
const D: &str = r#"xmlns:domain="urn:ietf:params:xml:ns:domain-1.0""#;
const C: &str = r#"xmlns:contact="urn:ietf:params:xml:ns:contact-1.0""#;
fn dom(verb: &str, attr: &str, inner: &str) -> String {
    format!("<{verb}{attr}><domain:{verb} {D}>{inner}</domain:{verb}></{verb}>")
}
fn contact_xml(id: &str, c: &Contact) -> String {
    let e = xml::esc;
    let org = if c.company.is_empty() { String::new() } else { format!("<contact:org>{}</contact:org>", e(&c.company)) };
    format!(
        r#"<create><contact:create {C}><contact:id>{id}</contact:id><contact:postalInfo type="int"><contact:name>{} {}</contact:name>{org}<contact:addr><contact:street>{}</contact:street><contact:city>{}</contact:city><contact:sp>{}</contact:sp><contact:pc>{}</contact:pc><contact:cc>{}</contact:cc></contact:addr></contact:postalInfo><contact:voice>{}</contact:voice><contact:email>{}</contact:email><contact:authInfo><contact:pw>{}</contact:pw></contact:authInfo></contact:create></create>"#,
        e(&c.first_name), e(&c.last_name), e(&c.address), e(&c.city), e(&c.state), e(&c.postcode), e(&c.country), e(&c.phone), e(&c.email), crate::gen_password(16)
    )
}
fn hosts(ns: &[String]) -> String {
    ns.iter().map(|n| format!("<domain:hostObj>{}</domain:hostObj>", xml::esc(n))).collect()
}
async fn info(io: &mut Io, name: &str, epp: &str) -> Result<Value> {
    let auth = if epp.is_empty() { String::new() } else { format!("<domain:authInfo><domain:pw>{}</domain:pw></domain:authInfo>", xml::esc(epp)) };
    let v = cmd(io, &dom("info", "", &format!(r#"<domain:name hosts="all">{name}</domain:name>{auth}"#))).await?;
    Ok(path(&v, "epp.response.resData.infData").clone())
}
fn from_info(i: &Value) -> DomainOutcome {
    let st: Vec<String> = xml::list(&i["status"]).iter().map(|s| val_str(&s["@s"])).collect();
    DomainOutcome {
        expires_at: parse_time(&val_str(&i["exDate"])),
        nameservers: Some(xml::list(path(i, "ns.hostObj")).iter().map(val_str).collect()),
        locked: Some(st.iter().any(|s| s == "clientTransferProhibited")),
        epp: Some(val_str(path(i, "authInfo.pw"))).filter(|s| !s.is_empty()),
        view: json!({"statuses": st, "registrant": val_str(&i["registrant"])}),
        ..Default::default()
    }
}

#[async_trait]
impl Registrar for Epp {
    fn meta(&self) -> Meta {
        Meta::new("epp", "EPP (registry / nhà đăng ký)", "registrar").desc("Kết nối trực tiếp chuẩn EPP RFC 5730–5734, cổng 700, có chứng thư máy khách.").server(epp_fields())
            .ops(&["test", "check", "register", "transfer", "renew", "sync", "nameservers", "contacts", "lock", "unlock", "epp"], &[])
    }
    async fn call(&self, r: &RegistrarCtx, d: &DomainCtx, op: &str, _: &Value) -> Result<DomainOutcome> {
        let mut io = connect(r).await?;
        let io = &mut io;
        let name = xml::esc(&d.name);
        let out = match op {
            "test" => DomainOutcome { view: json!({"ok": true}), ..Default::default() },
            "check" => {
                let v = cmd(io, &dom("check", "", &format!("<domain:name>{name}</domain:name>"))).await?;
                DomainOutcome { available: Some(matches!(val_str(path(&v, "epp.response.resData.chkData.cd.name.@avail")).as_str(), "1" | "true")), ..Default::default() }
            }
            "register" => {
                let prefix = Some(val_str(&r.config["contact_prefix"])).filter(|s| !s.is_empty()).unwrap_or("HTC".into());
                let id = format!("{prefix}{:09x}", rand::random::<u32>());
                cmd(io, &contact_xml(&id, &d.contact)).await?;
                let pw = crate::gen_password(16);
                let v = cmd(io, &dom("create", "", &format!(
                    r#"<domain:name>{name}</domain:name><domain:period unit="y">{}</domain:period><domain:ns>{}</domain:ns><domain:registrant>{id}</domain:registrant><domain:contact type="admin">{id}</domain:contact><domain:contact type="tech">{id}</domain:contact><domain:contact type="billing">{id}</domain:contact><domain:authInfo><domain:pw>{pw}</domain:pw></domain:authInfo>"#,
                    d.years, hosts(&d.nameservers)))).await?;
                DomainOutcome { data: json!({"contact_id": id}), expires_at: parse_time(&val_str(path(&v, "epp.response.resData.creData.exDate"))), epp: Some(pw), ..Default::default() }
            }
            "transfer" => {
                need(&d.epp, "mã EPP")?;
                cmd(io, &dom("transfer", r#" op="request""#, &format!(r#"<domain:name>{name}</domain:name><domain:period unit="y">{}</domain:period><domain:authInfo><domain:pw>{}</domain:pw></domain:authInfo>"#, d.years.max(1), xml::esc(&d.epp)))).await?;
                DomainOutcome { status: Some("processing".into()), ..Default::default() }
            }
            "renew" => {
                let cur = parse_time(&val_str(&info(io, &name, "").await?["exDate"])).ok_or_else(|| remote("registry không trả hạn dùng"))?;
                // curExpDate làm lệnh gia hạn không thể bị áp dụng hai lần.
                if d.expires_at.is_some_and(|e| cur > e + chrono::Duration::days(180)) {
                    return Ok(DomainOutcome { expires_at: Some(cur), view: json!({"already": true}), ..Default::default() });
                }
                let v = cmd(io, &dom("renew", "", &format!(r#"<domain:name>{name}</domain:name><domain:curExpDate>{}</domain:curExpDate><domain:period unit="y">{}</domain:period>"#, cur.format("%Y-%m-%d"), d.years))).await?;
                DomainOutcome { expires_at: parse_time(&val_str(path(&v, "epp.response.resData.renData.exDate"))), ..Default::default() }
            }
            "sync" | "epp" => from_info(&info(io, &name, "").await?),
            "nameservers" => {
                let old: Vec<String> = from_info(&info(io, &name, "").await?).nameservers.unwrap_or_default();
                let add: Vec<_> = d.nameservers.iter().filter(|n| !old.contains(n)).cloned().collect();
                let rem: Vec<_> = old.iter().filter(|n| !d.nameservers.contains(n)).cloned().collect();
                if !add.is_empty() || !rem.is_empty() {
                    let part = |t: &str, v: &[String]| if v.is_empty() { String::new() } else { format!("<domain:{t}><domain:ns>{}</domain:ns></domain:{t}>", hosts(v)) };
                    cmd(io, &dom("update", "", &format!("<domain:name>{name}</domain:name>{}{}", part("add", &add), part("rem", &rem)))).await?;
                }
                DomainOutcome { nameservers: Some(d.nameservers.clone()), ..Default::default() }
            }
            "contacts" => {
                let id = format!("HTC{:09x}", rand::random::<u32>());
                cmd(io, &contact_xml(&id, &d.contact)).await?;
                cmd(io, &dom("update", "", &format!("<domain:name>{name}</domain:name><domain:chg><domain:registrant>{id}</domain:registrant></domain:chg>"))).await?;
                DomainOutcome { data: json!({"contact_id": id}), ..Default::default() }
            }
            "lock" | "unlock" => {
                let t = if op == "lock" { "add" } else { "rem" };
                cmd(io, &dom("update", "", &format!(r#"<domain:name>{name}</domain:name><domain:{t}><domain:status s="clientTransferProhibited"/></domain:{t}>"#))).await?;
                DomainOutcome { locked: Some(op == "lock"), ..Default::default() }
            }
            o => return Err(ModError::Unsupported(o.into())),
        };
        let _ = write(io, &frame("<logout/>")).await;
        Ok(out)
    }
}
