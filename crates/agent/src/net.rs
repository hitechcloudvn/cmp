//! VPN WireGuard và proxy 3proxy. Trạng thái nằm trong một tệp JSON; cấu hình luôn sinh lại từ tệp đó.
use super::*;
use std::{collections::BTreeMap, net::{IpAddr, Ipv4Addr, Ipv6Addr}};

fn file(a: &Agent, d: &str) -> PathBuf { a.cfg.data.join(format!("{d}.json")) }
fn month() -> i64 { let d = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64 / 86400; let z = d + 719468; let doe = z.rem_euclid(146097); let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; let mp = (5 * (doe - (365 * yoe + yoe / 4 - yoe / 100)) + 2) / 153; (yoe + z.div_euclid(146097) * 400) * 12 + mp }
/// Cộng dồn lưu lượng tháng, tính phần mới so với lần báo CMP trước, và cho biết có quá hạn mức không.
fn meter(s: &mut Value, now: f64) {
    let old = s["seen"].as_f64().unwrap_or(0.0);
    let add = if now >= old { now - old } else { now };
    s["seen"] = json!(now);
    if s["month"] != json!(month()) { s["month"] = json!(month()); s["used"] = json!(0.0); }
    for k in ["used", "report"] { s[k] = json!(s[k].as_f64().unwrap_or(0.0) + add); }
}
fn over(s: &Value) -> bool { let q = s["quota_gb"].as_f64().unwrap_or(0.0); q > 0.0 && s["month"] == json!(month()) && s["used"].as_f64().unwrap_or(0.0) >= q * 1e9 }
fn live(s: &Value) -> bool { s["off"] != json!(true) && !over(s) }
fn report(s: &mut Value) -> Outcome { let v = s["report"].as_f64().unwrap_or(0.0); s["report"] = json!(0.0); Outcome { usage: vec![htc_modules::Usage { metric: "bandwidth_gb".into(), value: v / 1e9, gauge: false }], view: json!({"used_gb": s["used"].as_f64().unwrap_or(0.0) / 1e9, "quota_gb": s["quota_gb"]}), ..Default::default() } }
fn gone() -> anyhow::Error { Gone("dịch vụ chưa có trên node".into()).into() }
/// Địa chỉ trống đầu tiên trong dải, chừa địa chỉ mạng và gateway.
pub fn next_ip(cidr: &str, used: &[String]) -> Result<Ipv4Addr> {
    let (n, l) = cidr.split_once('/').ok_or_else(|| anyhow!("dải IP sai"))?;
    let (n, l) = (u32::from(n.parse::<Ipv4Addr>()?), l.parse::<u32>()?);
    if !(8..=30).contains(&l) { bail!("dải IP phải từ /8 đến /30"); }
    let size = 1u32 << (32 - l);
    let base = n & !(size - 1);
    (2..size - 1).map(|i| Ipv4Addr::from(base + i)).find(|i| !used.contains(&i.to_string())).ok_or_else(|| anyhow!("hết địa chỉ trong {cidr}"))
}
const WG: &str = "wg-htc";
pub fn wg_nft(sub: &str) -> String { format!("table inet htc_wg\ndelete table inet htc_wg\ntable inet htc_wg {{\n  chain c_post {{ type nat hook postrouting priority 100; ip saddr {sub} oifname != \"{WG}\" masquerade; }}\n  chain c_fwd {{ type filter hook forward priority 0; policy accept; iifname \"{WG}\" oifname \"{WG}\" drop; iifname \"{WG}\" ip daddr {{ 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16 }} drop; }}\n  chain c_in {{ type filter hook input priority 0; policy accept; iifname \"{WG}\" ct state new drop; }}\n}}\n") }
async fn wg_sync(a: &Agent, st: &Value) -> Result<()> {
    let c = &st["server"];
    if c["private"].is_null() { return Ok(()); }
    let port = val_str(&c["endpoint"]).rsplit(':').next().and_then(|p| p.parse::<u16>().ok()).unwrap_or(51820);
    let mut t = format!("[Interface]\nPrivateKey = {}\nListenPort = {port}\n", val_str(&c["private"]));
    for p in st["svc"].as_object().into_iter().flatten().map(|x| x.1).filter(|p| live(p)) { t += &format!("\n[Peer]\nPublicKey = {}\nPresharedKey = {}\nAllowedIPs = {}/32\n", val_str(&p["public"]), val_str(&p["psk"]), val_str(&p["ip"])); }
    let f = a.cfg.data.join("wg-htc.conf");
    write_private(&f, &t).await?;
    let sub = val_str(&c["subnet"]);
    let gw = Ipv4Addr::from(u32::from(next_ip(&sub, &[])?) - 1);
    if sh("ip", &["link", "show", WG]).await.is_err() { sh("ip", &["link", "add", WG, "type", "wireguard"]).await?; }
    sh("wg", &["syncconf", WG, &f.to_string_lossy()]).await?;
    sh("ip", &["address", "replace", &format!("{gw}/{}", sub.split('/').nth(1).unwrap_or("16")), "dev", WG]).await?;
    sh("ip", &["link", "set", WG, "up"]).await?;
    // NAT riêng cho dải VPN; khách trong hầm không nói chuyện được với nhau hay với mạng nội bộ của node.
    let nft = wg_nft(&sub);
    sh_in("nft", &["-f", "-"], Some(&nft)).await?;
    sh("sysctl", &["-qw", "net.ipv4.ip_forward=1"]).await?;
    // Giới hạn tốc độ tải về theo từng khách.
    let _ = sh("tc", &["qdisc", "replace", "dev", WG, "root", "handle", "1:", "htb"]).await;
    let _ = sh("tc", &["filter", "del", "dev", WG]).await;
    for (id, p) in st["svc"].as_object().into_iter().flatten() {
        let m = p["net_mbps"].as_i64().unwrap_or(0);
        if m > 0 && live(p) { let c = format!("1:{:x}", id.parse::<i64>().unwrap_or(1).rem_euclid(65000) + 16); let (r, ip) = (format!("{m}mbit"), format!("{}/32", val_str(&p["ip"]))); sh("tc", &["class", "replace", "dev", WG, "parent", "1:", "classid", &c, "htb", "rate", &r]).await?; sh("tc", &["filter", "add", "dev", WG, "parent", "1:", "protocol", "ip", "u32", "match", "ip", "dst", &ip, "flowid", &c]).await?; }
    }
    Ok(())
}
async fn wg_read(st: &mut Value) {
    let Ok(t) = sh("wg", &["show", WG, "transfer"]).await else { return };
    let m: HashMap<&str, f64> = t.lines().filter_map(|l| { let v: Vec<&str> = l.split_whitespace().collect(); Some((*v.first()?, v.get(1)?.parse::<f64>().ok()? + v.get(2)?.parse::<f64>().ok()?)) }).collect();
    for (_, s) in st["svc"].as_object_mut().into_iter().flatten() { if let Some(n) = m.get(val_str(&s["public"]).as_str()) { meter(s, *n); } }
}
pub fn wg_client(st: &Value, s: &Value) -> String { let c = &st["server"]; format!("[Interface]\nPrivateKey = {}\nAddress = {}/32\nDNS = {}\n\n[Peer]\nPublicKey = {}\nPresharedKey = {}\nAllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = {}\nPersistentKeepalive = 25\n", val_str(&s["private"]), val_str(&s["ip"]), val_str(&c["dns"]), val_str(&c["public"]), val_str(&s["psk"]), val_str(&c["endpoint"])) }
async fn pair() -> Result<(String, String)> { let k = sh("wg", &["genkey"]).await?.trim().to_string(); let p = sh_in("wg", &["pubkey"], Some(&k)).await?.trim().to_string(); Ok((k, p)) }
pub async fn wireguard(a: &A, op: &str, r: &Req) -> Result<Outcome> {
    let f = file(a, "wireguard");
    let mut st = read_json(&f).await;
    let k = r.id.to_string();
    if op == "test" { return Ok(Outcome::view(json!({"version": sh("wg", &["--version"]).await?.trim()}))); }
    if op == "config" { let s = &st["svc"][&k]; if s.is_null() { return Err(gone()); } return Ok(Outcome::view(json!({"type": "file", "name": format!("vpn-{k}.conf"), "content": wg_client(&st, s), "qr": true}))); }
    if op == "status" { let s = &st["svc"][&k]; if s.is_null() { return Err(gone()); } return Ok(Outcome { power: Some(if live(s) { "running" } else { "stopped" }.into()), view: json!({"ip": s["ip"], "used_gb": s["used"].as_f64().unwrap_or(0.0) / 1e9, "over_quota": over(s)}), ..Default::default() }); }
    if st["server"]["private"].is_null() { let (p, q) = pair().await?; st["server"] = json!({"private": p, "public": q}); }
    for (x, d) in [("endpoint", ""), ("subnet", "10.66.0.0/16"), ("dns", "1.1.1.1")] { let v = val_str(&r.server[x]); if x == "dns" && !v.is_empty() && v.split(',').any(|i| i.trim().parse::<IpAddr>().is_err()) { bail!("DNS không hợp lệ"); } if !v.is_empty() || st["server"][x].is_null() { st["server"][x] = json!(if v.is_empty() { d.to_string() } else { word(&v.replace(['/', ','], "-"))?; v }); } }
    if val_str(&st["server"]["endpoint"]).is_empty() { bail!("máy chủ chưa đặt địa chỉ công khai (endpoint)"); }
    wg_read(&mut st).await;
    if op != "create" && st["svc"][&k].is_null() { return if op == "terminate" { Ok(Outcome::ok()) } else { Err(gone()) }; }
    let mut out = Outcome::ok();
    match op {
        "create" | "change_package" | "rotate" => {
            let mut s = st["svc"][&k].take();
            if s.is_null() { let used: Vec<String> = st["svc"].as_object().map(|o| o.values().map(|x| val_str(&x["ip"])).collect()).unwrap_or_default(); s = json!({"ip": next_ip(&val_str(&st["server"]["subnet"]), &used)?.to_string()}); }
            if op != "change_package" && (op == "rotate" || s["private"].is_null()) { let (p, q) = pair().await?; s["private"] = json!(p); s["public"] = json!(q); s["psk"] = json!(sh("wg", &["genpsk"]).await?.trim()); s["seen"] = json!(0.0); }
            s["quota_gb"] = json!(r.num("quota_gb", 0));
            s["net_mbps"] = json!(r.num("net_mbps", 0));
            out.data = json!({"remote_id": k, "vpn_ip": s["ip"]});
            out.power = Some("running".into());
            st["svc"][&k] = s;
        }
        "suspend" => st["svc"][&k]["off"] = json!(true),
        "unsuspend" => st["svc"][&k]["off"] = json!(false),
        "terminate" => { st["svc"].as_object_mut().unwrap().remove(&k); }
        "usage" => out = report(&mut st["svc"][&k]),
        _ => bail!("WireGuard không hỗ trợ {op}"),
    }
    write_private(&f, &st.to_string()).await?;
    wg_sync(a, &st).await?;
    Ok(out)
}
// ---- Proxy ----
pub fn proxy_conf(st: &Value) -> String {
    let mut t = String::from("nserver 1.1.1.1\nnserver 8.8.8.8\nnscache 65536\ntimeouts 1 5 30 60 180 1800 15 60\nmaxconn 200\nauth strong\n");
    for s in st["svc"].as_object().into_iter().flatten().map(|x| x.1).filter(|s| live(s)) {
        t += &format!("users {}:CL:{}\n", val_str(&s["user"]), val_str(&s["pass"]));
        for p in s["list"].as_array().into_iter().flatten() {
            let ip = val_str(&p["ip"]);
            // Chặn dùng proxy để chui vào mạng nội bộ của node.
            t += &format!("flush\nauth strong\ndeny * * 127.0.0.0/8,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,169.254.0.0/16\nallow {}\n", val_str(&s["user"]));
            let v6 = if ip.contains(':') { "-6 " } else { "" };
            for (k, c) in [("http", "proxy"), ("socks", "socks")] { if let Some(port) = p[k].as_i64() { t += &format!("{c} -n -a {v6}-p{port} {}\n", if ip.is_empty() { String::new() } else { format!("-e{ip}") }); } }
        }
    }
    t
}
fn ports(s: &Value) -> Vec<i64> { s["list"].as_array().into_iter().flatten().flat_map(|p| [p["http"].as_i64(), p["socks"].as_i64()]).flatten().collect() }
fn proxy_nft(st: &Value) -> String {
    let (mut c, mut i, mut o) = (String::new(), String::new(), String::new());
    for (id, s) in st["svc"].as_object().into_iter().flatten() { let p: Vec<String> = ports(s).iter().map(|x| x.to_string()).collect(); if p.is_empty() { continue; } let p = p.join(", "); c += &format!("  counter s{id} {{ }}\n"); i += &format!("    tcp dport {{ {p} }} counter name s{id}\n"); o += &format!("    tcp sport {{ {p} }} counter name s{id}\n"); }
    format!("table inet htc_proxy\ndelete table inet htc_proxy\ntable inet htc_proxy {{\n{c}  chain c_in {{\n    type filter hook input priority 0; policy accept;\n{i}  }}\n  chain c_out {{\n    type filter hook output priority 0; policy accept;\n{o}  }}\n}}\n")
}
async fn proxy_read(st: &mut Value) {
    let Ok(t) = sh("nft", &["-j", "list", "counters", "table", "inet", "htc_proxy"]).await else { return };
    let v: Value = serde_json::from_str(&t).unwrap_or_default();
    let m: BTreeMap<String, f64> = v["nftables"].as_array().into_iter().flatten().filter_map(|x| Some((val_str(&x["counter"]["name"]).strip_prefix('s')?.to_string(), x["counter"]["bytes"].as_f64()?))).collect();
    for (id, s) in st["svc"].as_object_mut().into_iter().flatten() { if let Some(n) = m.get(id) { meter(s, *n); } }
}
async fn proxy_sync(a: &Agent, st: &mut Value) -> Result<()> {
    // Nạp lại bảng làm bộ đếm về 0, nên đánh dấu lại mốc đã đọc.
    sh_in("nft", &["-f", "-"], Some(&proxy_nft(st))).await?;
    for (_, s) in st["svc"].as_object_mut().into_iter().flatten() { s["seen"] = json!(0.0); for p in s["list"].as_array().into_iter().flatten() { let ip = val_str(&p["ip"]); if ip.contains(':') { sh("ip", &["-6", "address", "replace", &format!("{ip}/128"), "dev", "lo"]).await?; } } }
    write_private(&a.cfg.data.join("3proxy.cfg"), &proxy_conf(st)).await?;
    sh("systemctl", &["restart", "htc-3proxy"]).await?;
    Ok(())
}
fn rand6(prefix: &str) -> Result<String> { let (n, l) = prefix.split_once('/').ok_or_else(|| anyhow!("dải IPv6 sai"))?; let (n, l): (Ipv6Addr, u32) = (n.parse()?, l.parse()?); if !(32..=112).contains(&l) { bail!("dải IPv6 phải từ /32 đến /112"); } let mask = u128::MAX << (128 - l); Ok(Ipv6Addr::from((u128::from(n) & mask) | (rand::random::<u128>() & !mask)).to_string()) }
pub fn allocate(st: &Value, r: &Req, old: &[Value]) -> Result<Vec<Value>> {
    let (lo, hi) = (val_str(&r.server["port_from"]).parse::<i64>().unwrap_or(20000), val_str(&r.server["port_to"]).parse::<i64>().unwrap_or(29999));
    if lo < 1024 || hi > 65535 || lo > hi { bail!("dải cổng không hợp lệ"); }
    let mut used: std::collections::HashSet<i64> = st["svc"].as_object().into_iter().flatten().flat_map(|x| ports(x.1)).chain(old.iter().flat_map(|p| [p["http"].as_i64(), p["socks"].as_i64()]).flatten()).collect();
    let mut take = || -> Result<i64> { let p = (lo..=hi).find(|p| !used.contains(p)).ok_or_else(|| anyhow!("hết cổng proxy trên node"))?; used.insert(p); Ok(p) };
    let (n, proto, v6) = (r.num("count", 1).clamp(1, 1000), r.cfg("proto", "both"), r.cfg("ip_version", "ipv4") == "ipv6");
    let v4: Vec<&IpLease> = r.ips.iter().filter(|i| i.address.contains('.')).collect();
    let mut out: Vec<Value> = old.iter().take(n as usize).cloned().collect();
    while (out.len() as i64) < n {
        let ip = if v6 { rand6(&val_str(&r.server["ipv6_prefix"]))? } else if v4.is_empty() { String::new() } else { v4[out.len() % v4.len()].address.clone() };
        let mut p = json!({"ip": ip});
        if proto != "socks5" { p["http"] = json!(take()?); }
        if proto != "http" { p["socks"] = json!(take()?); }
        out.push(p);
    }
    Ok(out)
}
pub async fn proxy(a: &A, op: &str, r: &Req) -> Result<Outcome> {
    let f = file(a, "proxy");
    let mut st = read_json(&f).await;
    let k = r.id.to_string();
    if op == "test" { return Ok(Outcome::view(json!({"3proxy": sh("systemctl", &["is-enabled", "htc-3proxy"]).await?.trim()}))); }
    if op == "config" {
        let (s, h) = (&st["svc"][&k], word(&val_str(&r.server["endpoint"]))?);
        if s.is_null() { return Err(gone()); }
        let t: String = s["list"].as_array().into_iter().flatten().flat_map(|p| ["http", "socks"].into_iter().filter_map(|x| Some(format!("{}://{}:{}@{h}:{}\n", if x == "socks" { "socks5" } else { "http" }, val_str(&s["user"]), val_str(&s["pass"]), p[x].as_i64()?))).collect::<Vec<_>>()).collect();
        return Ok(Outcome::view(json!({"type": "file", "name": format!("proxy-{k}.txt"), "content": t})));
    }
    if op == "status" { let s = &st["svc"][&k]; if s.is_null() { return Err(gone()); } return Ok(Outcome { power: Some(if live(s) { "running" } else { "stopped" }.into()), view: json!({"count": s["list"].as_array().map(|l| l.len()), "used_gb": s["used"].as_f64().unwrap_or(0.0) / 1e9, "over_quota": over(s)}), ..Default::default() }); }
    proxy_read(&mut st).await;
    if op != "create" && st["svc"][&k].is_null() { return if op == "terminate" { Ok(Outcome::ok()) } else { Err(gone()) }; }
    let mut out = Outcome::ok();
    let pw = |p: String| p.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>();
    match op {
        "create" | "change_package" | "rotate" => {
            let mut s = st["svc"][&k].take();
            if s.is_null() { s = json!({"user": format!("u{k}"), "pass": pw(htc_modules::gen_password(24))}); }
            let old: Vec<Value> = if op == "rotate" { vec![] } else { s["list"].as_array().cloned().unwrap_or_default() };
            s["list"] = json!(allocate(&st, r, &old)?);
            s["quota_gb"] = json!(r.num("quota_gb", 0));
            out = Outcome { data: json!({"remote_id": k}), username: Some(val_str(&s["user"])), password: Some(val_str(&s["pass"])), power: Some("running".into()), ..Default::default() };
            st["svc"][&k] = s;
        }
        "change_password" => { let p = pw(r.arg("password")); if p.len() < 10 { bail!("mật khẩu proxy cần ít nhất 10 chữ và số"); } st["svc"][&k]["pass"] = json!(p); out.password = Some(p); }
        "suspend" => st["svc"][&k]["off"] = json!(true),
        "unsuspend" => st["svc"][&k]["off"] = json!(false),
        "terminate" => { st["svc"].as_object_mut().unwrap().remove(&k); }
        "usage" => { out = report(&mut st["svc"][&k]); write_private(&f, &st.to_string()).await?; return Ok(out); }
        _ => bail!("Proxy không hỗ trợ {op}"),
    }
    write_private(&f, &st.to_string()).await?;
    proxy_sync(a, &mut st).await?;
    write_private(&f, &st.to_string()).await?;
    Ok(out)
}
/// Mỗi phút: đọc lưu lượng, cắt người vượt hạn mức, mở lại khi sang tháng. Cũng dựng lại sau khi node khởi động.
pub async fn tick(a: &Agent, d: &str) -> Result<()> {
    let f = file(a, d);
    let mut st = read_json(&f).await;
    if st["svc"].as_object().is_none_or(|o| o.is_empty()) { return Ok(()); }
    let on = |st: &Value| st["svc"].as_object().unwrap().iter().filter(|x| live(x.1)).map(|x| x.0.clone()).collect::<Vec<_>>();
    let before = on(&st);
    let up = if d == "proxy" { sh("nft", &["list", "table", "inet", "htc_proxy"]).await.is_ok() } else { sh("ip", &["link", "show", WG]).await.is_ok() };
    if d == "proxy" { proxy_read(&mut st).await } else { wg_read(&mut st).await }
    let changed = before != on(&st) || !up;
    if changed { if d == "proxy" { proxy_sync(a, &mut st).await? } else { wg_sync(a, &st).await? } }
    write_private(&f, &st.to_string()).await
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::req;
    #[test]
    fn addresses() {
        assert_eq!(next_ip("10.66.0.0/16", &[]).unwrap().to_string(), "10.66.0.2");
        assert_eq!(next_ip("10.66.0.0/30", &["10.66.0.2".into()]).err().map(|e| e.to_string().contains("hết")), Some(true));
        let x: Ipv6Addr = rand6("2001:db8:1::/64").unwrap().parse().unwrap();
        assert_eq!(&x.segments()[..4], &[0x2001, 0xdb8, 1, 0]);
    }
    #[test]
    fn quota_and_counter_reset() {
        let mut s = json!({"quota_gb": 1});
        meter(&mut s, 6e8);
        assert!(live(&s));
        meter(&mut s, 5e8);
        assert_eq!(s["used"].as_f64().unwrap(), 1.1e9, "bộ đếm về 0 vẫn cộng đúng");
        assert!(over(&s) && !live(&s));
        s["month"] = json!(0);
        assert!(live(&s), "sang tháng mới thì mở lại");
        assert_eq!(report(&mut s).usage[0].value, 1.1);
        assert_eq!(report(&mut s).usage[0].value, 0.0, "không báo trùng");
        assert!(month() > 24000);
    }
    #[tokio::test]
    async fn proxy_ports_and_config() {
        let mut r = req(json!({"count": "2", "proto": "both"}));
        r.server = json!({"port_from": 20000, "port_to": 20005});
        let l = allocate(&json!({}), &r, &[]).unwrap();
        let st = json!({"svc": {"7": {"user": "u7", "pass": "abc", "list": l}, "8": {"user": "u8", "pass": "x", "off": true, "list": [{"ip": "", "http": 20004}]}}});
        assert_eq!(ports(&st["svc"]["7"]), [20000, 20001, 20002, 20003]);
        assert!(allocate(&st, &r, &[]).is_err(), "hết cổng");
        let c = proxy_conf(&st);
        assert!(c.contains("proxy -n -a -p20000 -e203.0.113.9") && !c.contains("u8"), "{c}");
        for t in [wg_nft("10.66.0.0/16"), proxy_nft(&st)] { if let Err(e) = sh_in("nft", &["-c", "-f", "-"], Some(&t)).await { assert!(e.to_string().contains("not permitted") || e.to_string().contains("không chạy được") || e.to_string().contains("cache initialization"), "{e}"); } }
        assert!(c.find("deny").unwrap() < c.find("allow").unwrap());
        assert!(wg_client(&json!({"server": {"endpoint": "vpn.vn:51820"}}), &json!({"ip": "10.66.0.2"})).contains("Endpoint = vpn.vn:51820"));
    }
}
