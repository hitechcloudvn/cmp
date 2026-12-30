use crate::crypto::Vault;
use anyhow::Result;
use htc_modules::{merge, Registry};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;

#[derive(Clone, Debug, clap::Args)]
pub struct Config {
    #[arg(long, env = "DATABASE_URL")]
    pub database_url: String,
    #[arg(long, env = "CMP_MASTER_KEY", hide_env_values = true)]
    pub master_key: String,
    #[arg(long, env = "CMP_BIND", default_value = "127.0.0.1:8088")]
    pub bind: String,
    /// Địa chỉ công khai của API (cho webhook thanh toán).
    #[arg(long, env = "CMP_API_URL", default_value = "http://localhost:8088")]
    pub api_url: String,
    #[arg(long, env = "CMP_PORTAL_URL", default_value = "http://localhost:5174")]
    pub portal_url: String,
    #[arg(long, env = "CMP_ADMIN_URL", default_value = "http://localhost:5173")]
    pub admin_url: String,
    /// Thư mục connector JSON, cách nhau bằng dấu phẩy.
    #[arg(long, env = "CMP_CONNECTORS", default_value = "connectors")]
    pub connectors: String,
    /// Số proxy tin cậy phía trước (để đọc đúng IP khách từ X-Forwarded-For).
    #[arg(long, env = "CMP_TRUSTED_PROXIES", default_value_t = 0)]
    pub trusted_proxies: usize,
    /// Chỉ chạy API, không chạy tác vụ nền.
    #[arg(long, env = "CMP_NO_WORKER", default_value_t = false)]
    pub no_worker: bool,
    /// Demo công khai: chặn mọi thao tác ghi.
    #[arg(id = "read_only", long = "read-only", env = "CMP_DEMO", default_value_t = false)]
    pub demo: bool,
    /// Số yêu cầu API tối đa mỗi phút cho một phiên hoặc khoá, tính trên từng tiến trình.
    #[arg(long, env = "CMP_RATE_PER_MINUTE", default_value_t = 600)]
    pub rate_per_minute: u64,
}
pub struct Inner {
    pub db: PgPool,
    pub vault: Vault,
    pub cfg: Config,
    pub reg: Registry,
    pub http: reqwest::Client,
}
#[derive(Clone)]
pub struct App(pub Arc<Inner>);
impl std::ops::Deref for App {
    type Target = Inner;
    fn deref(&self) -> &Inner { &self.0 }
}
impl App {
    pub async fn new(cfg: Config) -> Result<Self> {
        let db = sqlx::postgres::PgPoolOptions::new().max_connections(20).connect(&cfg.database_url).await?;
        Self::with_db(cfg, db)
    }
    pub fn with_db(cfg: Config, db: PgPool) -> Result<Self> {
        let dirs: Vec<_> = cfg.connectors.split(',').map(|s| s.trim().into()).collect();
        let reg = Registry::load(&dirs);
        for e in &reg.errors { tracing::warn!("connector bị bỏ qua: {e}"); }
        let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(300)).connect_timeout(std::time::Duration::from_secs(10)).build()?;
        Ok(App(Arc::new(Inner { db, vault: Vault::new(&cfg.master_key)?, cfg, reg, http })))
    }
    pub async fn setting(&self, key: &str) -> Result<Value, sqlx::Error> {
        Ok(sqlx::query_scalar("SELECT value FROM settings WHERE key=$1").bind(key).fetch_optional(&self.db).await?.unwrap_or(json!({})))
    }
    pub async fn set_setting(&self, key: &str, patch: &Value) -> Result<Value, sqlx::Error> {
        let mut v = self.setting(key).await?;
        merge(&mut v, patch);
        sqlx::query("INSERT INTO settings(key,value) VALUES($1,$2) ON CONFLICT(key) DO UPDATE SET value=$2, updated_at=now()").bind(key).bind(&v).execute(&self.db).await?;
        Ok(v)
    }
    pub async fn audit(&self, kind: &str, id: Option<i64>, action: &str, target: &str, ip: &str, data: Value) {
        if let Err(e) = sqlx::query("INSERT INTO audit_log(actor_kind,actor_id,action,target,ip,data) VALUES($1,$2,$3,$4,$5,$6)").bind(kind).bind(id).bind(action).bind(target).bind(ip).bind(crate::crud::mask(data)).execute(&self.db).await {
            tracing::error!("audit: {e}");
        }
    }
}
