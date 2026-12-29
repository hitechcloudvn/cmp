use anyhow::{anyhow, Result};
use argon2::{password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString}, Argon2};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use chacha20poly1305::{aead::{Aead, KeyInit}, ChaCha20Poly1305, Nonce};
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::{Digest, Sha256};

/// Mã hoá bí mật trong cơ sở dữ liệu bằng khoá chủ đặt ngoài cơ sở dữ liệu.
#[derive(Clone)]
pub struct Vault(ChaCha20Poly1305);
impl Vault {
    pub fn new(master: &str) -> Result<Self> {
        if master.len() < 32 {
            return Err(anyhow!("CMP_MASTER_KEY phải dài ít nhất 32 ký tự (tạo bằng `openssl rand -hex 32`)"));
        }
        Ok(Vault(ChaCha20Poly1305::new_from_slice(&Sha256::digest(format!("cmp-vault:{master}"))).unwrap()))
    }
    pub fn seal(&self, s: &str) -> String {
        let mut n = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut n);
        let mut out = n.to_vec();
        out.extend(self.0.encrypt(Nonce::from_slice(&n), s.as_bytes()).expect("encrypt"));
        format!("v1.{}", B64.encode(out))
    }
    pub fn open(&self, s: &str) -> Result<String> {
        let raw = B64.decode(s.strip_prefix("v1.").ok_or_else(|| anyhow!("bí mật sai định dạng"))?)?;
        if raw.len() < 13 {
            return Err(anyhow!("bí mật hỏng"));
        }
        let p = self.0.decrypt(Nonce::from_slice(&raw[..12]), &raw[12..]).map_err(|_| anyhow!("không giải mã được: CMP_MASTER_KEY đã đổi?"))?;
        Ok(String::from_utf8(p)?)
    }
    pub fn open_opt(&self, s: Option<&str>) -> Result<String> {
        s.map(|s| self.open(s)).unwrap_or(Ok(String::new()))
    }
}
pub async fn hash_password(p: String) -> Result<String> {
    tokio::task::spawn_blocking(move || Argon2::default().hash_password(p.as_bytes(), &SaltString::generate(&mut OsRng)).map(|h| h.to_string()).map_err(|e| anyhow!("{e}"))).await?
}
pub async fn verify_password(p: String, h: String) -> bool {
    tokio::task::spawn_blocking(move || PasswordHash::new(&h).is_ok_and(|h| Argon2::default().verify_password(p.as_bytes(), &h).is_ok())).await.unwrap_or(false)
}
pub fn token(prefix: &str) -> String {
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    format!("{prefix}{}", B64.encode(b))
}
pub fn sha(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}
pub fn hmac256(key: &str, msg: &str) -> String {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(key.as_bytes()).unwrap();
    m.update(msg.as_bytes());
    hex::encode(m.finalize().into_bytes())
}

const B32: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
pub fn totp_secret() -> String {
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    b.iter().map(|x| B32[(x & 31) as usize] as char).collect()
}
fn totp_at(secret: &str, step: u64) -> Option<String> {
    let (mut buf, mut bits, mut key) = (0u32, 0, vec![]);
    for c in secret.bytes() {
        buf = (buf << 5) | B32.iter().position(|x| *x == c)? as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            key.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    let mut m = <Hmac<sha1::Sha1> as Mac>::new_from_slice(&key).ok()?;
    m.update(&step.to_be_bytes());
    let h = m.finalize().into_bytes();
    let o = (h[19] & 15) as usize;
    Some(format!("{:06}", (u32::from_be_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]) & 0x7fff_ffff) % 1_000_000))
}
/// Chấp nhận lệch một bước 30 giây.
pub fn totp_ok(secret: &str, code: &str, now: i64) -> bool {
    let s = (now / 30) as u64;
    [s - 1, s, s + 1].iter().any(|s| totp_at(secret, *s).is_some_and(|c| htc_modules::gateway::same(&c, code.trim())))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn totp_rfc6238() {
        assert_eq!(totp_at("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", 1).unwrap(), "287082");
        assert!(totp_ok("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", "287082", 59));
    }
    #[test]
    fn vault() {
        let v = Vault::new(&"k".repeat(32)).unwrap();
        let s = v.seal("bí mật");
        assert_eq!(v.open(&s).unwrap(), "bí mật");
        assert!(Vault::new(&"x".repeat(32)).unwrap().open(&s).is_err());
    }
}
