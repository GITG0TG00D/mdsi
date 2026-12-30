use std::env;
use std::fs;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde::Serialize;

use crate::cli::install::{macos_plist_path, MACOS_LABEL, WINDOWS_TASK};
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

fn cmd_ok(prog: &str, args: &[&str]) -> bool {
    Command::new(prog)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn local_service_start() -> bool {
    if cfg!(target_os = "macos") {
        cmd_ok("launchctl", &["start", MACOS_LABEL])
    } else if cfg!(target_os = "windows") {
        cmd_ok("schtasks", &["/Run", "/TN", WINDOWS_TASK])
    } else {
        systemctl_user_ok(&["start", UNIT_NAME])
    }
}

fn local_service_stop() {
    if cfg!(target_os = "macos") {
        let _ = cmd_ok("launchctl", &["stop", MACOS_LABEL]);
    } else if cfg!(target_os = "windows") {
        let _ = cmd_ok(
            "powershell",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-CimInstance Win32_Process -Filter \"Name='mdsi.exe'\" | Where-Object { $_.CommandLine -match 'daemon' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }",
            ],
        );
    } else {
        let _ = systemctl_user_ok(&["stop", UNIT_NAME]);
    }
}

fn local_service_active() -> bool {
    if cfg!(target_os = "macos") {
        cmd_ok("pgrep", &["-f", "mdsi daemon"])
    } else if cfg!(target_os = "windows") {
        cmd_ok(
            "powershell",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "if (Get-CimInstance Win32_Process -Filter \"Name='mdsi.exe'\" | Where-Object { $_.CommandLine -match 'daemon' }) { exit 0 } else { exit 1 }",
            ],
        )
    } else {
        systemctl_user_ok(&["is-active", "--quiet", UNIT_NAME])
    }
}

fn local_service_autostart() -> bool {
    if cfg!(target_os = "macos") {
        fs::read_to_string(macos_plist_path())
            .is_ok_and(|s| s.contains("<key>RunAtLoad</key><true/>"))
    } else if cfg!(target_os = "windows") {
        cmd_ok("schtasks", &["/Query", "/TN", WINDOWS_TASK])
    } else {
        systemctl_user_ok(&["is-enabled", "--quiet", UNIT_NAME])
    }
}

fn set_macos_autostart(enable: bool) -> Result<(), MdsiError> {
    let plist = macos_plist_path();
    let raw = fs::read_to_string(&plist)?;
    let updated = if enable {
        raw.replace(
            "<key>RunAtLoad</key><false/>",
            "<key>RunAtLoad</key><true/>",
        )
    } else {
        raw.replace(
            "<key>RunAtLoad</key><true/>",
            "<key>RunAtLoad</key><false/>",
        )
    };
    fs::write(&plist, updated)?;
    Ok(())
}

/// Starts the local MDSI controller service after verifying at least one enabled peer.
pub fn cmd_on(cfg: &MdsiConfig) -> Result<(), MdsiError> {
    let peers = require_enabled_peers(cfg)?;
    if cfg.general.auto_sync_lan_mouse_config {
        let _ = sync_lan_mouse_quiet(cfg);
    }
    if !local_service_start() {
        return Err(MdsiError::Command(format!(
            "failed to start {UNIT_NAME}. HOW TO FIX: Run 'mdsi install' first."
        )));
    }
    for _ in 0..15 {
        if local_service_active() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let body = format!("Active with {} peer(s)", peers.len());
    send_notification(cfg.general.notify, "MDSI: ON", &body);
    println!("MDSI: ON ({} peer(s))", peers.len());
    Ok(())
}

/// Stops the local MDSI service and all remote `lan-mouse` instances (`0 MiB` idle RAM).
pub fn cmd_off(cfg: &MdsiConfig) -> Result<(), MdsiError> {
    local_service_stop();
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
    if local_service_active() {
        cmd_off(cfg)
    } else {
        cmd_on(cfg)
    }
}

/// Prints status for the local daemon and all enabled peers.
pub fn cmd_status(cfg: &MdsiConfig, opts: StatusOptions) -> Result<(), MdsiError> {
    let active = local_service_active();
    let autostart = local_service_autostart();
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

/// Manages local controller boot autostart (`on`, `off`, `status`).
pub fn cmd_autostart(action: &str) -> Result<(), MdsiError> {
    match action {
        "on" => {
            if cfg!(target_os = "macos") {
                set_macos_autostart(true)?;
            } else if cfg!(target_os = "windows") {
                let _ = cmd_ok("schtasks", &["/Change", "/TN", WINDOWS_TASK, "/ENABLE"]);
            } else if !systemctl_user_ok(&["enable", UNIT_NAME]) {
                return Err(MdsiError::Command(format!("failed to enable {UNIT_NAME}")));
            }
            println!("Autostart: enabled");
        }
        "off" => {
            if cfg!(target_os = "macos") {
                set_macos_autostart(false)?;
            } else if cfg!(target_os = "windows") {
                let _ = cmd_ok("schtasks", &["/Change", "/TN", WINDOWS_TASK, "/DISABLE"]);
            } else if !systemctl_user_ok(&["disable", UNIT_NAME]) {
                return Err(MdsiError::Command(format!("failed to disable {UNIT_NAME}")));
            }
            println!("Autostart: disabled");
        }
        "status" => {
            let enabled = local_service_autostart();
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
