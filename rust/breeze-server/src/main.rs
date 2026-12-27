//! `breeze-server` 二进制入口。

use anyhow::Result;
use breeze_server::config::{Config, ParsedArgs, USAGE};
use breeze_server::services::{log_forward, memory, recent_errors, storage};
use breeze_server::{AppState, app};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// 收到退出信号后，等待进行中的请求完成的最长时间。
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

fn main() -> Result<()> {
    memory::configure_allocator();
    tokio::runtime::Runtime::new()?.block_on(run())
}

async fn run() -> Result<()> {
    init_tracing();

    let ParsedArgs::Run(config) = Config::parse_args(std::env::args().skip(1))? else {
        print!("{USAGE}");
        return Ok(());
    };

    tracing::info!(
        "starting breeze-server data_dir={} host={} port={}",
        config.data_dir.display(),
        config.host,
        config.port
    );

    let address = config.socket_addr()?;
    let state = AppState::new(config)?;
    // 后台自动同步：读 `UserSetting` 里的 syncSetting 排期，设置变更时重新排期。
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let sync_service = Arc::clone(&state.sync);
    let scheduler = tokio::spawn(async move {
        sync_service.scheduler_loop(shutdown_rx).await;
    });
    let cache_cleaner = tokio::spawn(clean_cache_periodically(state.clone()));
    let plugin_releaser = tokio::spawn(memory::release_idle_plugins(state.clone()));
    let log_forward = tokio::spawn(log_forward::follow_setting(state.clone()));
    warn_about_auth(&state);
    let router = app(state);

    let listener = tokio::net::TcpListener::bind(address).await?;
    tracing::info!("listening on http://{address}");

    // 登录限速需要知道客户端地址。
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    let (stopping_tx, stopping) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(listener, service).with_graceful_shutdown(async move {
        shutdown_signal().await;
        let _ = stopping_tx.send(());
    });
    tokio::select! {
        result = server => result?,
        // WebSocket 是长连接，不能无限等它们自己断开。
        () = async {
            let _ = stopping.await;
            tokio::time::sleep(SHUTDOWN_TIMEOUT).await;
        } => tracing::info!("closing remaining connections"),
    }
    let _ = shutdown_tx.send(true);
    scheduler.abort();
    cache_cleaner.abort();
    plugin_releaser.abort();
    log_forward.abort();
    Ok(())
}

/// 每 30 分钟按设置里的缓存上限清理（与 App 的「自动清理缓存」共用开关与上限），
/// 磁盘快满时马上清理。
async fn clean_cache_periodically(state: AppState) {
    let root = state.config.cache_root();
    let mut interval = tokio::time::interval(Duration::from_secs(10));
    for tick in 0u64.. {
        interval.tick().await;
        if tick % 180 != 0 && storage::space_to_free(&root) == 0 {
            continue;
        }
        if let Err(error) = storage::enforce_cache_limit(&state).await {
            tracing::warn!("failed to clean the cache: {error:#}");
        }
    }
}

fn warn_about_auth(state: &AppState) {
    if !state.auth.is_required() {
        tracing::warn!("login is disabled: anyone who can reach this port has full access");
    } else if !state.auth.is_configured() {
        tracing::warn!("no password yet: open the web page now and set one");
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,breeze_server=info,breeze_core=info"));
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(recent_errors::RecentErrors)
        .try_init();
}

async fn shutdown_signal() {
    let interrupt = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        // `docker stop` 与 systemd 发的是 SIGTERM。
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => tokio::select! {
                _ = interrupt => {}
                _ = terminate.recv() => {}
            },
            Err(_) => drop(interrupt.await),
        }
    }
    #[cfg(not(unix))]
    let _ = interrupt.await;
    tracing::info!("shutdown signal received");
}
