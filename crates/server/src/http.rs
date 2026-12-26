//! The local web server. It listens on this computer only and answers only its own pages.
use crate::assets::{Assets, HOW_TO_BUILD};
use crate::data_dir::{DataDir, Running};
use crate::host::{Host, envelope, log};
use crate::limit::Limiter;
use crate::run::CLOSING;
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::Value;
use std::net::{Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use traddy_domain::{ApiError, ApiResult};

/// A backup comes back in one request, and screenshots make it large.
const MAX_BODY: usize = 320 << 20;
const MAX_ALERT: usize = 32 << 10;
/// Alerts come from outside, so a sender that never finishes must not keep a connection.
const ALERT_WAIT: Duration = Duration::from_secs(10);

/// Pages may run their own scripts, their own worker and WebAssembly, and talk to this server. Nothing else.
/// The chart library adds a style element, so styles alone may be inline.
const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

const HEADERS: [(&str, &str); 7] = [
    ("content-security-policy", POLICY),
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "no-referrer"),
    ("cross-origin-opener-policy", "same-origin"),
    ("cross-origin-resource-policy", "same-origin"),
    ("permissions-policy", "camera=(), microphone=(), geolocation=(), payment=(), usb=()"),
];

pub struct Web {
    pub host: Arc<Host>,
    pub assets: Assets,
    pub port: u16,
    pub alerts: Limiter,
    pub tools: Limiter,
}

/// Claims the port. Only 127.0.0.1, so no other computer can connect.
pub fn listen(port: u16) -> ApiResult<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| {
        let why = if e.kind() == std::io::ErrorKind::AddrInUse { "another program is using it".to_string() } else { e.to_string() };
        ApiError::new("port", format!("Traddy cannot listen on port {port}: {why}.")).hint("Close the other program, or choose another port with --port.")
    })
}

/// Serves until it is asked to stop, then lets running work finish.
pub fn serve(listener: TcpListener, web: Web, data: &DataDir) -> ApiResult<()> {
    let failed = |e: std::io::Error| ApiError::internal(format!("The web server stopped: {e}."));
    let host = web.host.clone();
    let here = Running { pid: std::process::id(), port: web.port };
    // One request at a time uses the application, so many waiting threads would only cost memory. The deep stack
    // is for strategies with rules inside rules.
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(64)
        .thread_stack_size(8 << 20)
        .enable_all()
        .build()
        .map_err(failed)?;
    let result = rt.block_on(async {
        listener.set_nonblocking(true).map_err(failed)?;
        let listener = tokio::net::TcpListener::from_std(listener).map_err(failed)?;
        let (stop, stopping) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            asked_to_stop().await;
            log("closing. The change being saved is finished first.");
            CLOSING.store(true, Ordering::Relaxed);
            let _ = stop.send(true);
            asked_to_stop().await;
            std::process::exit(130);
        });
        tokio::spawn(tick(host.clone()));
        let stopped = |mut rx: tokio::sync::watch::Receiver<bool>| async move {
            let _ = rx.wait_for(|s| *s).await;
        };
        let server = axum::serve(listener, router(Arc::new(web))).with_graceful_shutdown(stopped(stopping.clone()));
        data.announce(&here)?;
        tokio::select! {
            r = server.into_future() => r.map_err(failed),
            // A page that stays connected must not keep the server alive.
            () = async { stopped(stopping).await; tokio::time::sleep(Duration::from_secs(5)).await } => Ok(()),
        }
    });
    data.retire();
    rt.shutdown_timeout(Duration::from_secs(20));
    host.close();
    result
}

async fn tick(host: Arc<Host>) {
    let mut every = tokio::time::interval(Duration::from_secs(1));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let host = host.clone();
        let _ = tokio::task::spawn_blocking(move || host.tick()).await;
    }
}

/// Ctrl-C, a stop signal, or the terminal window being closed.
async fn asked_to_stop() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let (Ok(mut term), Ok(mut hangup)) = (signal(SignalKind::terminate()), signal(SignalKind::hangup())) {
            tokio::select! { _ = term.recv() => {}, _ = hangup.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

pub fn router(web: Arc<Web>) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/rpc", post(call))
        .route("/api/tool", post(tool))
        .route("/api/alerts/{secret}", post(alert))
        .fallback(page)
        .layer(from_fn_with_state(web.clone(), guard))
        .with_state(web)
}

type Refusal = (StatusCode, &'static str, &'static str);

/// Turns away everything that does not come from this server's own pages or this computer's own programs.
async fn guard(State(web): State<Arc<Web>>, request: Request, next: Next) -> Response {
    let mut response = match check(request.method(), request.uri(), request.headers(), web.port) {
        Ok(()) => next.run(request).await,
        Err(r) => refuse(r),
    };
    for (name, value) in HEADERS {
        response.headers_mut().insert(HeaderName::from_static(name), HeaderValue::from_static(value));
    }
    response.headers_mut().entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    response
}

fn check(method: &Method, uri: &Uri, headers: &HeaderMap, port: u16) -> Result<(), Refusal> {
    let text = |name: HeaderName| headers.get(name).map(|v| v.to_str().unwrap_or("?"));
    // Alerts come from outside through a tunnel the trader sets up, so they carry a foreign host name. They need
    // their secret instead. A browser would add an origin; the alert service never does.
    if uri.path().starts_with("/api/alerts/") {
        return if headers.contains_key(header::ORIGIN) { Err(FOREIGN) } else { Ok(()) };
    }
    // A tunnel set up for alerts must not open the rest, even when it is told to pass on our own host name.
    if FORWARDED.iter().any(|name| headers.contains_key(*name)) {
        return Err((StatusCode::FORBIDDEN, "Traddy answers this computer only. Through a tunnel it accepts alerts and nothing else.", "Open the address the terminal shows."));
    }
    // Against a website whose name is made to point at this computer after its page has loaded.
    let host = text(header::HOST).unwrap_or("").to_ascii_lowercase();
    if local_name(&host) != Some(port) || headers.get_all(header::HOST).iter().count() != 1 {
        return Err((StatusCode::FORBIDDEN, "Traddy answers only when it is opened as 127.0.0.1 or localhost.", "Open the address the terminal shows."));
    }
    // Another port on this computer is allowed, because the interface's development server passes requests on.
    // A page there still cannot reach us by itself: the extra header below needs a permission we never give.
    if let Some(origin) = text(header::ORIGIN)
        && origin.strip_prefix("http://").and_then(local_name).is_none()
    {
        return Err(FOREIGN);
    }
    if method == Method::POST {
        if text(HeaderName::from_static("x-traddy")) != Some("1") {
            return Err((StatusCode::FORBIDDEN, "The request lacks the header x-traddy: 1.", "Programs that talk to Traddy must send it."));
        }
        let kind = text(header::CONTENT_TYPE).unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        if kind != "application/json" {
            return Err((StatusCode::UNSUPPORTED_MEDIA_TYPE, "The request must be JSON.", "Send the header content-type: application/json."));
        }
    }
    Ok(())
}

/// What tunnels and proxies add to a request they pass on.
const FORWARDED: [&str; 4] = ["x-forwarded-for", "x-forwarded-host", "x-forwarded-proto", "forwarded"];

const FOREIGN: Refusal = (StatusCode::FORBIDDEN, "Traddy does not answer requests from other websites.", "Open Traddy at the address the terminal shows.");
const TOO_LARGE: Refusal = (StatusCode::PAYLOAD_TOO_LARGE, "The request is larger than Traddy accepts.", "Split the file into smaller parts.");

/// The port of `127.0.0.1:4870`, `localhost:4870` or `[::1]:4870`.
fn local_name(authority: &str) -> Option<u16> {
    let rest = ["127.0.0.1", "localhost", "[::1]"].iter().find_map(|name| authority.strip_prefix(name))?;
    if rest.is_empty() { Some(80) } else { rest.strip_prefix(':')?.parse().ok() }
}

fn refuse((status, message, hint): Refusal) -> Response {
    json(status, envelope(&Err(ApiError::new("refused", message).hint(hint))))
}

fn json(status: StatusCode, body: String) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store")], body).into_response()
}

async fn text_of(request: Request, limit: usize) -> Result<String, Refusal> {
    let announced = request.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
    if announced.is_some_and(|n| n > limit) {
        return Err(TOO_LARGE);
    }
    let bytes: Bytes = to_bytes(request.into_body(), limit).await.map_err(|_| TOO_LARGE)?;
    String::from_utf8(bytes.into()).map_err(|_| (StatusCode::BAD_REQUEST, "The request is not UTF-8 text.", "Send JSON as UTF-8."))
}

/// Says who answers, and where this program lies: an agent needs the whole path to start `traddy mcp`.
async fn health() -> Response {
    let program = std::env::current_exe().and_then(|p| p.canonicalize()).ok().map(|p| p.display().to_string());
    json(StatusCode::OK, serde_json::json!({ "name": "traddy", "version": env!("CARGO_PKG_VERSION"), "program": program }).to_string())
}

/// Runs `work` where it may take its time.
async fn aside(work: impl FnOnce() -> String + Send + 'static) -> Response {
    match tokio::task::spawn_blocking(work).await {
        Ok(body) => json(StatusCode::OK, body),
        Err(_) => refuse((StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong inside Traddy.", "Try again. The terminal shows the details.")),
    }
}

async fn call(State(web): State<Arc<Web>>, request: Request) -> Response {
    match text_of(request, MAX_BODY).await {
        Ok(body) => aside(move || web.host.reply(&body)).await,
        Err(r) => refuse(r),
    }
}

/// The same tools that `traddy mcp` offers, for when it finds this server already using the data.
async fn tool(State(web): State<Arc<Web>>, request: Request) -> Response {
    let body = match text_of(request, 1 << 20).await {
        Ok(body) => body,
        Err(r) => return refuse(r),
    };
    aside(move || {
        let r = serde_json::from_str::<Value>(&body)
            .map_err(|e| ApiError::invalid(format!("The request is not valid JSON: {e}.")))
            .and_then(|v| {
                web.tools.pass()?;
                web.host.tool(v["name"].as_str().unwrap_or(""), &v["arguments"])
            });
        envelope(&r)
    })
    .await
}

/// Answers before the alert is looked at, so neither the words nor the time taken tell whether the secret was right.
async fn alert(State(web): State<Arc<Web>>, Path(secret): Path<String>, request: Request) -> Response {
    let say = |status: StatusCode, words: &'static str| (status, [(header::CONTENT_TYPE, "text/plain")], words).into_response();
    let body = match tokio::time::timeout(ALERT_WAIT, text_of(request, MAX_ALERT)).await {
        Ok(Ok(body)) => body,
        Ok(Err((status, ..))) => return say(status, "Not accepted.\n"),
        Err(_) => return say(StatusCode::REQUEST_TIMEOUT, "Too slow.\n"),
    };
    if web.alerts.pass().is_err() {
        return say(StatusCode::TOO_MANY_REQUESTS, "Too many.\n");
    }
    tokio::task::spawn_blocking(move || web.host.alert(&secret, &body));
    say(StatusCode::ACCEPTED, "Received.\n")
}

async fn page(State(web): State<Arc<Web>>, method: Method, uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") || path == "api" {
        return refuse((StatusCode::NOT_FOUND, "There is nothing at this address.", "Requests go to /api/rpc."));
    }
    if method != Method::GET && method != Method::HEAD {
        return refuse((StatusCode::METHOD_NOT_ALLOWED, "Pages can only be read.", "Requests go to /api/rpc."));
    }
    let build = |status| (status, [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], HOW_TO_BUILD).into_response();
    match web.assets.get(path) {
        Some(a) => ([(header::CONTENT_TYPE, a.content_type), (header::CACHE_CONTROL, a.cache)], Body::from(a.bytes.into_owned())).into_response(),
        None if path.is_empty() || path == "index.html" => build(StatusCode::SERVICE_UNAVAILABLE),
        None => (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, "text/plain")], "There is no such page.\n").into_response(),
    }
}
