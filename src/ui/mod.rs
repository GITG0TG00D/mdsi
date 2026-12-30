pub mod api;
pub mod http;
pub mod launcher;

use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::config::MdsiConfig;
use crate::error::MdsiError;
pub use crate::ui::launcher::{launch_ui, UiLaunchMode, UiOptions};

const IDLE_TIMEOUT_SECS: u64 = 900;
const INDEX_HTML: &str = include_str!("page.html");

struct ServerCtx {
    token: String,
    bound_port: u16,
    shutdown: Arc<AtomicBool>,
    close_armed: Arc<AtomicBool>,
}

fn epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn generate_capability_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let mut hasher = Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(pid.to_le_bytes());
    let digest = hasher.finalize();
    digest[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join("")
}

fn spawn_idle_watcher(bound_port: u16, shutdown: Arc<AtomicBool>, last_activity: Arc<AtomicU64>) {
    thread::spawn(move || {
        while !shutdown.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_secs(30));
            let idle = epoch_secs().saturating_sub(last_activity.load(Ordering::Relaxed));
            if idle >= IDLE_TIMEOUT_SECS {
                shutdown.store(true, Ordering::Relaxed);
                let _ = std::net::TcpStream::connect(("127.0.0.1", bound_port));
                break;
            }
        }
    });
}

fn extract_query_token(path: &str) -> Option<&str> {
    let (_, query) = path.split_once('?')?;
    for pair in query.split('&') {
        if let Some(val) = pair.strip_prefix("token=") {
            return Some(val);
        }
    }
    None
}

fn arm_window_close_shutdown(ctx: &ServerCtx) {
    ctx.close_armed.store(true, Ordering::Relaxed);
    let close_armed = Arc::clone(&ctx.close_armed);
    let shutdown = Arc::clone(&ctx.shutdown);
    let port = ctx.bound_port;
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(1200));
        if close_armed.load(Ordering::Relaxed) {
            shutdown.store(true, Ordering::Relaxed);
            let _ = std::net::TcpStream::connect(("127.0.0.1", port));
        }
    });
}

fn send_json(sock: &mut std::net::TcpStream, status: u16, reason: &'static str, body: &[u8]) {
    let _ = http::write_http_response(
        sock,
        http::HttpResponse {
            status,
            reason,
            content_type: "application/json",
            body,
        },
    );
}

fn handle_connection(
    sock: &mut std::net::TcpStream,
    state: &mut api::UiState,
    ctx: &ServerCtx,
) -> bool {
    let Ok(Some(req)) = http::read_http_request(sock) else {
        return false;
    };
    let path_only = req.path.split('?').next().unwrap_or("/");
    if req.method == "POST" && path_only == "/api/window-closed" {
        let provided = req
            .headers
            .get("x-mdsi-token")
            .map(String::as_str)
            .or_else(|| extract_query_token(&req.path));
        if provided == Some(ctx.token.as_str()) {
            send_json(sock, 200, "OK", br#"{"ok":true}"#);
            arm_window_close_shutdown(ctx);
            return false;
        }
    }
    ctx.close_armed.store(false, Ordering::Relaxed);
    if req.method == "GET" && path_only == "/" {
        let _ = http::write_http_response(
            sock,
            http::HttpResponse {
                status: 200,
                reason: "OK",
                content_type: "text/html; charset=utf-8",
                body: INDEX_HTML.as_bytes(),
            },
        );
        return false;
    }
    if path_only.starts_with("/api/") {
        if req.headers.get("x-mdsi-token").map(String::as_str) != Some(ctx.token.as_str()) {
            send_json(
                sock,
                403,
                "Forbidden",
                br#"{"ok":false,"error":"missing or invalid X-Mdsi-Token"}"#,
            );
            return false;
        }
        let (status, reason, body, should_exit) = api::handle_api(state, &req);
        send_json(sock, status, reason, body.as_bytes());
        return should_exit;
    }
    send_json(
        sock,
        404,
        "Not Found",
        br#"{"ok":false,"error":"not found"}"#,
    );
    false
}

/// Runs the ephemeral loopback-only (`127.0.0.1`) visual setup UI until closed or 900s idle.
pub fn run_ui_server(
    config_path: Option<&Path>,
    initial_cfg: &MdsiConfig,
    opts: UiOptions,
) -> Result<(), MdsiError> {
    let listener = TcpListener::bind(("127.0.0.1", opts.port.unwrap_or(0)))?;
    let bound_port = listener.local_addr()?.port();
    let token = generate_capability_token();
    let url = format!("http://127.0.0.1:{bound_port}/?token={token}");
    println!("MDSI Setup UI listening on {url} (0 MiB RAM once closed)");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    launch_ui(&url, opts.launch_mode);

    let ctx = ServerCtx {
        token,
        bound_port,
        shutdown: Arc::new(AtomicBool::new(false)),
        close_armed: Arc::new(AtomicBool::new(false)),
    };
    let last_activity = Arc::new(AtomicU64::new(epoch_secs()));
    spawn_idle_watcher(
        bound_port,
        Arc::clone(&ctx.shutdown),
        Arc::clone(&last_activity),
    );

    let mut state = api::UiState::new(config_path, initial_cfg.clone());
    for stream in listener.incoming() {
        let Ok(mut sock) = stream else {
            continue;
        };
        last_activity.store(epoch_secs(), Ordering::Relaxed);
        if ctx.shutdown.load(Ordering::Relaxed) {
            break;
        }
        if handle_connection(&mut sock, &mut state, &ctx) {
            ctx.shutdown.store(true, Ordering::Relaxed);
            break;
        }
    }
    Ok(())
}
