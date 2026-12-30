use std::env;
use std::fs;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde::Serialize;

use crate::cli::peers::sync_lan_mouse_quiet;
use crate::config::{require_enabled_peers, MdsiConfig};
use crate::domain::env_probe::{
    current_uid, detect_display_session, resolve_runtime_dir, DisplaySession,
};
use crate::error::MdsiError;
use crate::shell::clipboard::reset_clipboard_digests;
use crate::shell::notify::send_notification;
use crate::shell::remote_scripts::{remote_is_active_cmd, remote_stop_cmd};
use crate::shell::ssh::SshMux;

pub const UNIT_NAME: &str = "mdsi.service";

/// Per-peer runtime status entry.
#[derive(Debug, Clone, Serialize)]
pub struct PeerStatus {
    pub name: String,
    pub target: String,
    pub ssh_mux_alive: bool,
    pub remote_active: Option<bool>,
}

/// Structured status output for `mdsi status [--json]`.
#[derive(Debug, Clone, Serialize)]
pub struct StatusReport {
    pub active: bool,
    pub autostart: bool,
    pub display_session: String,
    pub local_rss_kib: u64,
    pub peers: Vec<PeerStatus>,
}

/// Options for `mdsi status`.
#[derive(Debug, Clone, Copy, Default)]
pub struct StatusOptions {
    pub json: bool,
    pub probe_remote: bool,
}

fn systemctl_user_ok(args: &[&str]) -> bool {
    let status = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    matches!(status, Ok(s) if s.success())
}

fn sum_local_mdsi_rss_kib(active: bool) -> u64 {
    if !active {
        return 0;
    }
    let Ok(entries) = fs::read_dir("/proc") else {
        return 0;
    };
    let mut total_kib = 0u64;
    for entry in entries.flatten() {
        let Ok(raw) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let cmd = String::from_utf8_lossy(&raw);
        let is_ours = cmd.contains("lan-mouse")
            || cmd.contains("clip-event")
            || cmd.contains("/mdsi\0daemon");
        if !is_ours {
            continue;
        }
        if let Ok(status) = fs::read_to_string(entry.path().join("status")) {
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("VmRSS:") {
                    if let Some(num) = rest.split_whitespace().next() {
                        total_kib = total_kib.saturating_add(num.parse::<u64>().unwrap_or(0));
                    }
                    break;
                }
            }
        }
    }
    total_kib
}

fn format_session(session: &DisplaySession) -> String {
    match session {
        DisplaySession::Wayland { socket } => format!("wayland:{socket}"),
        DisplaySession::X11 { display } => format!("x11:{display}"),
        DisplaySession::MacosNative => "macos-native".to_string(),
        DisplaySession::WindowsNative => "windows-native".to_string(),
        DisplaySession::Headless => "headless".to_string(),
    }
}

/// Starts `mdsi.service` after verifying at least one enabled peer is configured.
pub fn cmd_on(cfg: &MdsiConfig) -> Result<(), MdsiError> {
    let peers = require_enabled_peers(cfg)?;
    if cfg.general.auto_sync_lan_mouse_config {
        let _ = sync_lan_mouse_quiet(cfg);
    }
    if !systemctl_user_ok(&["start", UNIT_NAME]) {
        return Err(MdsiError::Command(format!(
            "failed to start {UNIT_NAME}. HOW TO FIX: Run 'mdsi install' first."
        )));
    }
    for _ in 0..15 {
        if systemctl_user_ok(&["is-active", "--quiet", UNIT_NAME]) {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let body = format!("Active with {} peer(s)", peers.len());
    send_notification(cfg.general.notify, "MDSI: ON", &body);
    println!("MDSI: ON ({} peer(s))", peers.len());
    Ok(())
}

/// Stops `mdsi.service` and all remote `lan-mouse` instances (`0 MiB` idle RAM).
pub fn cmd_off(cfg: &MdsiConfig) -> Result<(), MdsiError> {
    let _ = systemctl_user_ok(&["stop", UNIT_NAME]);
    reset_clipboard_digests();
    for peer in cfg.peers.iter().filter(|p| p.enabled) {
        if let Ok(mux) = SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs) {
            if mux.check_master() {
                if let Ok(os) = mux.detect_remote_os(peer.platform) {
                    let _ = mux.exec(remote_stop_cmd(os));
                }
            }
            mux.close_master();
        }
    }
    send_notification(
        cfg.general.notify,
        "MDSI: OFF",
        "Disconnected — 0 MiB idle RAM",
    );
    println!("MDSI: OFF (0 MiB idle RAM)");
    Ok(())
}

/// Toggles MDSI between ON and OFF.
pub fn cmd_toggle(cfg: &MdsiConfig) -> Result<(), MdsiError> {
    if systemctl_user_ok(&["is-active", "--quiet", UNIT_NAME]) {
        cmd_off(cfg)
    } else {
        cmd_on(cfg)
    }
}

/// Prints status for the local daemon and all enabled peers.
pub fn cmd_status(cfg: &MdsiConfig, opts: StatusOptions) -> Result<(), MdsiError> {
    let active = systemctl_user_ok(&["is-active", "--quiet", UNIT_NAME]);
    let autostart = systemctl_user_ok(&["is-enabled", "--quiet", UNIT_NAME]);
    let xdg = env::var("XDG_RUNTIME_DIR").ok();
    let runtime = resolve_runtime_dir(xdg.as_deref(), current_uid());
    let wayland_env = env::var("WAYLAND_DISPLAY").ok();
    let x11_env = env::var("DISPLAY").ok();
    let session = detect_display_session(&runtime, wayland_env.as_deref(), x11_env.as_deref());
    let local_rss_kib = sum_local_mdsi_rss_kib(active);

    let mut peers = Vec::new();
    for peer in cfg.peers.iter().filter(|p| p.enabled) {
        let mux = SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs)?;
        let alive = mux.check_master();
        let remote_active = if alive || opts.probe_remote {
            mux.detect_remote_os(peer.platform)
                .ok()
                .and_then(|os| mux.exec(remote_is_active_cmd(os)).ok())
                .map(|b| String::from_utf8_lossy(&b).trim() == "active")
        } else {
            None
        };
        peers.push(PeerStatus {
            name: peer.name.clone(),
            target: peer.ssh_target(),
            ssh_mux_alive: alive,
            remote_active,
        });
    }

    let report = StatusReport {
        active,
        autostart,
        display_session: format_session(&session),
        local_rss_kib,
        peers,
    };
    if opts.json {
        let text = serde_json::to_string_pretty(&report)
            .map_err(|e| MdsiError::Protocol(e.to_string()))?;
        println!("{text}");
    } else {
        let state = if report.active { "ON" } else { "OFF" };
        let auto = if report.autostart {
            "enabled"
        } else {
            "disabled"
        };
        println!("MDSI       : {state} (autostart: {auto})");
        println!(
            "Local RSS  : {} KiB ({})",
            report.local_rss_kib, report.display_session
        );
        for p in &report.peers {
            let mux_s = if p.ssh_mux_alive { "alive" } else { "closed" };
            println!("Peer {:<10}: {} (ssh={mux_s})", p.name, p.target);
        }
    }
    Ok(())
}

/// Manages `mdsi.service` boot autostart (`on`, `off`, `status`).
pub fn cmd_autostart(action: &str) -> Result<(), MdsiError> {
    match action {
        "on" => {
            if !systemctl_user_ok(&["enable", UNIT_NAME]) {
                return Err(MdsiError::Command(format!("failed to enable {UNIT_NAME}")));
            }
            println!("Autostart: enabled");
        }
        "off" => {
            if !systemctl_user_ok(&["disable", UNIT_NAME]) {
                return Err(MdsiError::Command(format!("failed to disable {UNIT_NAME}")));
            }
            println!("Autostart: disabled");
        }
        "status" => {
            let enabled = systemctl_user_ok(&["is-enabled", "--quiet", UNIT_NAME]);
            println!(
                "Autostart: {}",
                if enabled { "enabled" } else { "disabled" }
            );
        }
        other => {
            return Err(MdsiError::Config(format!(
                "invalid autostart action '{other}' (expected on|off|status)"
            )));
        }
    }
    Ok(())
}
