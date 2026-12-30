//! HiTechCloud CMP: máy chủ API, worker và bộ lịch.
#[macro_use]
mod macros;
mod auth;
mod billing;
mod crud;
mod crypto;
mod error;
mod events;
mod guard;
mod jobs;
mod net;
mod provision;
mod routes;
mod scheduler;
mod seed;
mod state;
#[cfg(test)]
mod tests;
mod tools;

use anyhow::Result;
use clap::{Parser, Subcommand};
use state::{App, Config};

#[derive(Parser)]
#[command(name = "cmp-server", version, about = "HiTechCloud CMP")]
struct Cli { #[command(subcommand)] cmd: Cmd }
#[derive(Subcommand)]
enum Cmd {
    /// Chạy máy chủ (tự cập nhật lược đồ trước khi nhận yêu cầu)
    Serve(Config),
    /// Chỉ cập nhật lược đồ cơ sở dữ liệu
    Migrate(Config),
    /// Tạo hoặc đặt lại tài khoản quản trị
    CreateAdmin { #[command(flatten)] cfg: Config, #[arg(long)] email: String, #[arg(long, default_value = "Quản trị viên")] name: String, /// Bỏ trống để sinh ngẫu nhiên và in ra một lần
        #[arg(long, env = "CMP_ADMIN_PASSWORD", hide_env_values = true)] password: Option<String> },
    /// Nạp danh mục dịch vụ HiTechCloud (giá để trống nghĩa là chờ bạn nhập)
    Seed { #[command(flatten)] cfg: Config, /// Thêm khách, dịch vụ và hoá đơn mẫu để dùng thử
        #[arg(long)] demo: bool },
    /// Xuất hoặc nhập cấu hình YAML
    #[command(name = "config")]
    ConfigFile { #[command(flatten)] cfg: Config, /// Tệp để nhập; bỏ trống để xuất ra màn hình
        #[arg(long)] file: Option<String>, #[arg(long)] apply: bool },
}
async fn open(cfg: Config) -> Result<App> {
    let app = App::new(cfg).await?;
    sqlx::migrate!("../../migrations").run(&app.db).await?;
    events::sync_runtime(&app).await?;
    Ok(app)
}
#[cfg(test)]
#[test]
fn cli_is_consistent() { use clap::CommandFactory; Cli::command().debug_assert(); Cli::try_parse_from(["cmp-server", "seed", "--database-url", "x", "--master-key", "y"]).map(|_| ()).unwrap(); }
#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn,tower_http=info".into())).init();
    let _ = rustls::crypto::ring::default_provider().install_default();
    match Cli::parse().cmd {
        Cmd::Migrate(c) => { open(c).await?; println!("Lược đồ đã ở bản mới nhất."); }
        Cmd::Serve(c) => {
            let app = open(c).await?;
            if !app.cfg.no_worker { jobs::spawn(app.clone()); scheduler::spawn(app.clone()); }
            let l = tokio::net::TcpListener::bind(&app.cfg.bind).await?;
            tracing::info!(bind = %app.cfg.bind, modules = app.reg.modules.len(), registrars = app.reg.registrars.len(), gateways = app.reg.gateways.len(), "HiTechCloud CMP sẵn sàng");
            axum::serve(l, routes::router(app).into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(async {
                let mut t = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
                tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = t.recv() => {} }
            }).await?;
        }
        Cmd::CreateAdmin { cfg, email, name, password } => {
            let app = open(cfg).await?;
            let gen = password.is_none();
            let p = password.unwrap_or_else(|| htc_modules::gen_password(20));
            auth::check_new_password(&p)?;
            sqlx::query("INSERT INTO staff(email,name,password_hash,role_id) SELECT lower($1),$2,$3,id FROM roles WHERE '*'=ANY(permissions) ORDER BY id LIMIT 1 ON CONFLICT (lower(email)) DO UPDATE SET password_hash=$3,active=true,totp_enabled=false,role_id=excluded.role_id").bind(&email).bind(name).bind(crypto::hash_password(p.clone()).await?).execute(&app.db).await?;
            println!("Tài khoản quản trị: {email}");
            if gen { println!("Mật khẩu (chỉ hiện một lần): {p}"); }
        }
        Cmd::Seed { cfg, demo } => { let app = open(cfg).await?; seed::catalog(&app).await?; if demo { seed::demo(&app).await?; } println!("Đã nạp danh mục."); }
        Cmd::ConfigFile { cfg, file, apply } => {
            let app = open(cfg).await?;
            match file {
                None => print!("{}", serde_yaml::to_string(&routes::portable::dump(&app).await?)?),
                Some(f) => println!("{}", serde_json::to_string_pretty(&routes::portable::apply(&app, &serde_yaml::from_str(&std::fs::read_to_string(f)?)?, !apply).await?)?),
            }
        }
    }
    Ok(())
}
