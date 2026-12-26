use std::net::SocketAddr;
use std::sync::Arc;
use traddy_supervisor::{build_enterprise_router, EnterpriseRuntime};

async fn shutdown_signal(runtime: Arc<EnterpriseRuntime>) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut sigterm) = signal(SignalKind::terminate()) {
            sigterm.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("Received SIGINT — initiating graceful drain and SQLite WAL checkpoint"),
        _ = terminate => tracing::info!("Received SIGTERM — initiating graceful drain and SQLite WAL checkpoint"),
    }

    match runtime.begin_graceful_shutdown() {
        Ok(n) => tracing::info!(
            checkpointed_tenants = n,
            "Marked /api/readyz DRAINING (503) and checkpointed all SQLite WAL stores"
        ),
        Err(e) => tracing::error!(error = %e, "Graceful shutdown WAL checkpoint encountered error"),
    }
}

fn run_healthcheck_probe() -> i32 {
    use std::io::{Read, Write};
    use std::time::Duration;

    let port: u16 = std::env::var("TRADDY_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8787);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(2)) else {
        return 1;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let req = format!("GET /api/livez HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return 1;
    }
    let mut buf = [0u8; 256];
    match stream.read(&mut buf) {
        Ok(n) if n > 0 => {
            let head = String::from_utf8_lossy(&buf[..n]);
            if head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200") {
                0
            } else {
                1
            }
        }
        _ => 1,
    }
}

#[tokio::main]
async fn main() {
    if std::env::args().any(|a| a == "--healthcheck") {
        std::process::exit(run_healthcheck_probe());
    }

    let env_filter = std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string());
    if std::env::var("TRADDY_LOG_FORMAT")
        .map(|v| v.eq_ignore_ascii_case("json"))
        .unwrap_or(false)
    {
        tracing_subscriber::fmt()
            .json()
            .with_env_filter(env_filter)
            .init();
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(env_filter)
            .init();
    }

    let workspace_root = std::env::var("TRADDY_ROOT").unwrap_or_else(|_| ".".to_string());
    let data_dir = std::env::var("TRADDY_DATA_DIR").ok();
    let port: u16 = std::env::var("TRADDY_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8787);

    let bind_addr: SocketAddr = if let Ok(raw) = std::env::var("TRADDY_BIND_ADDR") {
        raw.parse()
            .unwrap_or_else(|e| panic!("invalid TRADDY_BIND_ADDR '{raw}': {e}"))
    } else {
        SocketAddr::from(([127, 0, 0, 1], port))
    };

    let runtime = match EnterpriseRuntime::from_env(bind_addr, &workspace_root, data_dir.as_deref()) {
        Ok(rt) => Arc::new(rt),
        Err(e) => {
            eprintln!("FATAL: {e}");
            std::process::exit(2);
        }
    };

    let app = build_enterprise_router(Arc::clone(&runtime));
    tracing::info!(
        deployment_mode = ?runtime.deployment_mode,
        bind_addr = %bind_addr,
        storage = data_dir.as_deref().unwrap_or("in-memory"),
        "Traddy Enterprise Supervisor API listening (PAPER-ONLY DEFAULT, fail-closed guards active)"
    );

    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .expect("bind supervisor TCP listener");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(Arc::clone(&runtime)))
        .await
        .expect("serve supervisor API");
}
