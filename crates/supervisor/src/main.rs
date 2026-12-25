use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use traddy_supervisor::{build_router, SupervisorEngine};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let workspace_root = std::env::var("TRADDY_ROOT").unwrap_or_else(|_| ".".to_string());
    let port: u16 = std::env::var("TRADDY_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8787);

    let engine = SupervisorEngine::bootstrap_offline_vertical_slice(&workspace_root)
        .expect("bootstrap Neon Swarm V8 supervisor");
    let shared = Arc::new(Mutex::new(engine));
    let app = build_router(shared);

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    tracing::info!("Neon Swarm V8 Supervisor API listening on http://{addr} (PAPER-ONLY DEFAULT)");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind supervisor TCP listener");
    axum::serve(listener, app).await.expect("serve supervisor API");
}
