use std::env;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cli::peers::sync_lan_mouse_quiet;
use crate::config::{require_enabled_peers, MdsiConfig, PeerConfig};
use crate::domain::env_probe::{
    current_uid, default_search_dirs, detect_display_session, resolve_binary_in_dirs,
    resolve_runtime_dir, DisplaySession,
};
use crate::domain::protocol::{
    classify_lan_mouse_log, CosmicFocusTrigger, EdgeDebouncer, EdgeDirection, EdgeSignal,
};
use crate::error::MdsiError;
use crate::shell::clipboard::{pull_peer_to_local, push_local_to_peer, reset_clipboard_digests};
use crate::shell::cosmic_focus::spawn_cosmic_focus_worker;
use crate::shell::remote_scripts::{remote_start_cmd, remote_stop_cmd};
use crate::shell::ssh::SshMux;

enum DaemonEvent {
    Edge(EdgeSignal),
    Shutdown,
    LanMouseExited,
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn resolve_bin(override_path: Option<&str>, fallback: &str) -> String {
    let dirs = default_search_dirs();
    let target = override_path.unwrap_or(fallback);
    resolve_binary_in_dirs(target, &dirs)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| target.to_string())
}

#[derive(Clone)]
struct LogForwarder {
    event_tx: Sender<DaemonEvent>,
    focus_tx: Option<Sender<()>>,
}

fn spawn_log_reader<R: std::io::Read + Send + 'static>(
    reader: R,
    forwarder: LogForwarder,
    notify_exit: bool,
) {
    thread::spawn(move || {
        let mut focus_trigger = CosmicFocusTrigger::new();
        for line in BufReader::new(reader).lines().map_while(Result::ok) {
            eprintln!("{line}");
            if let Some(ref ftx) = forwarder.focus_tx {
                if focus_trigger.observe_line(&line, now_millis()) {
                    let _ = ftx.send(());
                }
            }
            if let Some(sig) = classify_lan_mouse_log(&line) {
                let _ = forwarder.event_tx.send(DaemonEvent::Edge(sig));
            }
        }
        if notify_exit {
            let _ = forwarder.event_tx.send(DaemonEvent::LanMouseExited);
        }
    });
}

fn spawn_wayland_watcher(
    cfg: &MdsiConfig,
    socket: &str,
    watch_type: &str,
    clip_mime: &str,
) -> Option<Child> {
    let exe = env::current_exe().ok()?;
    let wp = resolve_bin(cfg.general.wl_paste_bin.as_deref(), "wl-paste");
    let xdg = env::var("XDG_RUNTIME_DIR").ok();
    let runtime = resolve_runtime_dir(xdg.as_deref(), current_uid());
    Command::new(wp)
        .args(["--type", watch_type, "--watch"])
        .arg(exe)
        .args(["clip-event", "--mime", clip_mime])
        .env("WAYLAND_DISPLAY", socket)
        .env("XDG_RUNTIME_DIR", runtime)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

fn reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn start_remote_peers(cfg: &MdsiConfig, peers: &[&PeerConfig]) {
    for peer in peers.iter().filter(|p| p.manage_remote_service) {
        if let Ok(mux) = SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs) {
            if mux.ensure_master().is_ok() {
                if let Ok(os) = mux.detect_remote_os(peer.platform) {
                    let _ = mux.exec(remote_start_cmd(os));
                }
            }
        }
    }
}

fn stop_remote_peers(cfg: &MdsiConfig, peers: &[&PeerConfig]) {
    for peer in peers {
        if let Ok(mux) = SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs) {
            if peer.manage_remote_service && mux.check_master() {
                if let Ok(os) = mux.detect_remote_os(peer.platform) {
                    let _ = mux.exec(remote_stop_cmd(os));
                }
            }
            mux.close_master();
        }
    }
}

fn spawn_wayland_watchers(cfg: &MdsiConfig, session: &DisplaySession) -> Vec<Child> {
    let mut watchers = Vec::new();
    if let DisplaySession::Wayland { ref socket } = session {
        if let Some(w) = spawn_wayland_watcher(cfg, socket, "text", "text/plain;charset=utf-8") {
            watchers.push(w);
        }
        if let Some(w) = spawn_wayland_watcher(cfg, socket, "image/png", "image/png") {
            watchers.push(w);
        }
    }
    watchers
}

fn push_initial_clipboard(cfg: &MdsiConfig, peers: &[&PeerConfig]) {
    for peer in peers.iter().filter(|p| p.clipboard_enabled) {
        let _ = push_local_to_peer(cfg, peer);
    }
}

fn spawn_lan_mouse(
    cfg: &MdsiConfig,
    runtime: &std::path::Path,
    session: &DisplaySession,
) -> Result<Child, MdsiError> {
    let lm_bin = resolve_bin(cfg.general.lan_mouse_bin.as_deref(), "lan-mouse");
    let mut lm_cmd = Command::new(lm_bin);
    lm_cmd
        .arg("daemon")
        .env("XDG_RUNTIME_DIR", runtime)
        .env("RUST_LOG", "info")
        .env("LAN_MOUSE_LOG_LEVEL", "info")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let DisplaySession::Wayland { ref socket } = session {
        lm_cmd.env("WAYLAND_DISPLAY", socket);
    }
    Ok(lm_cmd.spawn()?)
}

/// Runs the foreground `mdsi daemon` supervisor across Linux, macOS, and Windows.
pub fn run_daemon(cfg: &MdsiConfig) -> Result<(), MdsiError> {
    let peers = require_enabled_peers(cfg)?;
    let xdg = env::var("XDG_RUNTIME_DIR").ok();
    let runtime = resolve_runtime_dir(xdg.as_deref(), current_uid());
    let wayland_env = env::var("WAYLAND_DISPLAY").ok();
    let x11_env = env::var("DISPLAY").ok();
    let session = detect_display_session(&runtime, wayland_env.as_deref(), x11_env.as_deref());

    if cfg.general.auto_sync_lan_mouse_config {
        let _ = sync_lan_mouse_quiet(cfg);
    }
    reset_clipboard_digests();
    start_remote_peers(cfg, &peers);
    push_initial_clipboard(cfg, &peers);

    let mut lan_mouse = spawn_lan_mouse(cfg, &runtime, &session)?;

    let (tx, rx) = mpsc::channel();
    let forwarder = LogForwarder {
        event_tx: tx.clone(),
        focus_tx: spawn_cosmic_focus_worker(&runtime, &session),
    };
    if let Some(stdout) = lan_mouse.stdout.take() {
        spawn_log_reader(stdout, forwarder.clone(), true);
    }
    if let Some(stderr) = lan_mouse.stderr.take() {
        spawn_log_reader(stderr, forwarder, false);
    }
    let watchers = spawn_wayland_watchers(cfg, &session);

    let sig_tx = tx;
    let _ = ctrlc::set_handler(move || {
        let _ = sig_tx.send(DaemonEvent::Shutdown);
    });

    let mut last_active_peer: usize = 0;
    let mut debouncer = EdgeDebouncer::new(cfg.general.edge_debounce_ms);
    while let Ok(ev) = rx.recv() {
        match ev {
            DaemonEvent::Edge(sig) if debouncer.allow(sig.direction, now_millis()) => {
                if let Some(idx) = sig.peer_index {
                    if idx < peers.len() {
                        last_active_peer = idx;
                    }
                }
                let target_idx = sig.peer_index.unwrap_or(last_active_peer);
                if let Some(peer) = peers.get(target_idx).copied() {
                    if peer.clipboard_enabled {
                        match sig.direction {
                            EdgeDirection::EnteredRemote => {
                                let _ = push_local_to_peer(cfg, peer);
                            }
                            EdgeDirection::ReturnedLocal => {
                                let _ = pull_peer_to_local(cfg, peer);
                            }
                        }
                    }
                }
            }
            DaemonEvent::Edge(_) => {}
            DaemonEvent::Shutdown | DaemonEvent::LanMouseExited => break,
        }
    }

    for mut w in watchers {
        reap(&mut w);
    }
    reap(&mut lan_mouse);
    stop_remote_peers(cfg, &peers);
    Ok(())
}
