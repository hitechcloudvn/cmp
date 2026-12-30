//! Gọi ra địa chỉ do khách nhập. Chỉ cho phép IP công khai, và ghim IP đã kiểm tra để DNS đổi giữa chừng không lách được.
use crate::error::*;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

pub fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_multicast() || a.is_unspecified() || a.is_broadcast() || a.is_documentation()
                || o[0] == 0 || o[0] >= 240 || (o[0] == 100 && (64..128).contains(&o[1])) || (o[0] == 192 && o[1] == 0 && o[2] == 0) || (o[0] == 198 && (18..20).contains(&o[1])))
        }
        IpAddr::V6(a) => {
            if let Some(v) = a.to_ipv4_mapped() { return public_ip(v.into()); }
            let s = a.segments();
            // Các dải nhúng IPv4 (NAT64, 6to4, Teredo) có thể dẫn về mạng trong.
            if s[0] == 0x64 && s[1] == 0xff9b { return public_ip(Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8).into()); }
            s[0] & 0xe000 == 0x2000 && s[0] != 0x2002 && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0xdb8)) && s[0] != 0x3fff
        }
    }
}
async fn resolve(host: &str, port: u16) -> Res<SocketAddr> {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    let l: Vec<SocketAddr> = tokio::time::timeout(std::time::Duration::from_secs(5), tokio::net::lookup_host((h, port))).await.map_err(|_| bad("DNS không trả lời"))?.map_err(|_| bad("không tìm thấy tên miền"))?.collect();
    if l.is_empty() { return Err(bad("không tìm thấy tên miền")); }
    if l.iter().any(|a| !public_ip(a.ip())) { return Err(bad("địa chỉ này thuộc mạng nội bộ nên không được phép")); }
    Ok(l[0])
}
/// Máy khách HTTP chỉ nối tới đúng IP đã kiểm tra, không đi theo chuyển hướng, không qua proxy của máy chủ.
pub async fn client(url: &str) -> Res<(reqwest::Client, url::Url)> {
    let u = url::Url::parse(url).map_err(|_| bad("địa chỉ không hợp lệ"))?;
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some() { return Err(bad("chỉ nhận địa chỉ http hoặc https, không kèm mật khẩu")); }
    let host = u.host_str().ok_or_else(|| bad("địa chỉ không hợp lệ"))?.to_string();
    let a = resolve(&host, u.port_or_known_default().unwrap_or(443)).await?;
    let c = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).resolve(&host, a).timeout(std::time::Duration::from_secs(15)).connect_timeout(std::time::Duration::from_secs(8)).build().map_err(anyhow::Error::from)?;
    Ok((c, u))
}
pub fn split(t: &str) -> Res<(&str, u16)> {
    let (h, p) = t.rsplit_once(':').ok_or_else(|| bad("cần dạng tên-miền:cổng"))?;
    let p: u16 = p.parse().ok().filter(|p| *p > 0).ok_or_else(|| bad("cổng không hợp lệ"))?;
    if h.is_empty() || h.contains('/') { return Err(bad("cần dạng tên-miền:cổng")); }
    Ok((h, p))
}
pub async fn tcp(target: &str) -> Res<()> {
    let (h, p) = split(target)?;
    let a = resolve(h, p).await?;
    tokio::time::timeout(std::time::Duration::from_secs(8), tokio::net::TcpStream::connect(a)).await.map_err(|_| bad("quá thời gian chờ"))?.map_err(|e| bad(e.kind().to_string()))?;
    Ok(())
}
/// Tối đa 512 KB đầu của trang, đủ để tìm từ khoá.
pub async fn page(url: &str) -> Res<(u16, String)> {
    let (c, u) = client(url).await?;
    let mut r = c.get(u).header("user-agent", "HiTechCloud-CMP-Monitor").send().await.map_err(|e| bad(if e.is_timeout() { "quá thời gian chờ" } else if e.is_connect() { "không kết nối được" } else { "lỗi khi tải trang" }))?;
    let st = r.status().as_u16();
    let mut b = vec![];
    while let Ok(Some(x)) = r.chunk().await { b.extend_from_slice(&x); if b.len() > 512 << 10 { break; } }
    Ok((st, String::from_utf8_lossy(&b).into_owned()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_public() {
        for x in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "198.18.0.1", "255.255.255.255", "::1", "::", "fe80::1", "fc00::1", "::ffff:10.0.0.1", "64:ff9b::a00:1", "2002:a00:1::", "2001:db8::1"] { assert!(!public_ip(x.parse().unwrap()), "{x}"); }
        for x in ["1.1.1.1", "8.8.8.8", "203.162.4.190", "2606:4700:4700::1111", "2001:4860:4860::8888", "64:ff9b::808:808"] { assert!(public_ip(x.parse().unwrap()), "{x}"); }
    }
    #[tokio::test]
    async fn refuses_internal() {
        for u in ["http://127.0.0.1:1/", "http://localhost/", "http://169.254.169.254/latest", "ftp://example.com/", "http://a:b@example.com/", "http://[::1]/", "http://2130706433/", "http://0x7f.1/"] { assert!(client(u).await.is_err(), "{u}"); }
        assert!(tcp("127.0.0.1:22").await.is_err() && split("example.com:0").is_err() && split("example.com").is_err());
    }
}
