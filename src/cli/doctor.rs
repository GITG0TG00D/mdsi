use std::env;

use serde::Serialize;

use crate::config::{validate_config, MdsiConfig};
use crate::domain::env_probe::{
    current_uid, default_search_dirs, detect_display_session, resolve_binary_in_dirs,
    resolve_runtime_dir, DisplaySession,
};
use crate::error::MdsiError;
use crate::shell::ssh::SshMux;

/// Result status for a single `mdsi doctor` preflight check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

/// Single diagnostic check item emitted by `mdsi doctor`.
#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub name: &'static str,
    pub status: CheckStatus,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

/// Full structured report for `mdsi doctor --json`.
#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub overall_status: CheckStatus,
    pub checks: Vec<DoctorCheck>,
}

/// Options for `mdsi doctor`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DoctorOptions {
    pub offline: bool,
    pub json: bool,
}

fn check_config_and_peers(cfg: &MdsiConfig) -> DoctorCheck {
    if let Err(err) = validate_config(cfg) {
        return DoctorCheck {
            name: "config_validation",
            status: CheckStatus::Fail,
            summary: err.to_string(),
            remediation: Some("HOW TO FIX: Fix the invalid field in config.toml.".to_string()),
        };
    }
    let enabled = cfg.peers.iter().filter(|p| p.enabled).count();
    if enabled == 0 {
        return DoctorCheck {
            name: "config_validation",
            status: CheckStatus::Fail,
            summary: "no enabled peers configured".to_string(),
            remediation: Some(
                "HOW TO FIX: Run 'mdsi init --host user@host --position right'.".to_string(),
            ),
        };
    }
    DoctorCheck {
        name: "config_validation",
        status: CheckStatus::Pass,
        summary: format!("valid config with {enabled} enabled peer(s)"),
        remediation: None,
    }
}

fn check_clipboard_tools(session: &DisplaySession, dirs: &[std::path::PathBuf]) -> DoctorCheck {
    match session {
        DisplaySession::Wayland { .. } => {
            let has_copy = resolve_binary_in_dirs("wl-copy", dirs).is_some();
            let has_paste = resolve_binary_in_dirs("wl-paste", dirs).is_some();
            if has_copy && has_paste {
                DoctorCheck {
                    name: "clipboard_tools",
                    status: CheckStatus::Pass,
                    summary: "wl-copy and wl-paste found".to_string(),
                    remediation: None,
                }
            } else {
                DoctorCheck {
                    name: "clipboard_tools",
                    status: CheckStatus::Fail,
                    summary: "missing wl-copy or wl-paste".to_string(),
                    remediation: Some("HOW TO FIX: Install wl-clipboard.".to_string()),
                }
            }
        }
        DisplaySession::X11 { .. } => {
            if resolve_binary_in_dirs("xclip", dirs).is_some()
                || resolve_binary_in_dirs("xsel", dirs).is_some()
            {
                DoctorCheck {
                    name: "clipboard_tools",
                    status: CheckStatus::Pass,
                    summary: "X11 clipboard tool found".to_string(),
                    remediation: None,
                }
            } else {
                DoctorCheck {
                    name: "clipboard_tools",
                    status: CheckStatus::Fail,
                    summary: "missing xclip or xsel".to_string(),
                    remediation: Some("HOW TO FIX: Install xclip or xsel.".to_string()),
                }
            }
        }
        DisplaySession::MacosNative => DoctorCheck {
            name: "clipboard_tools",
            status: CheckStatus::Pass,
            summary: "macOS pbcopy/pbpaste native clipboard".to_string(),
            remediation: None,
        },
        DisplaySession::WindowsNative => DoctorCheck {
            name: "clipboard_tools",
            status: CheckStatus::Pass,
            summary: "Windows PowerShell native clipboard".to_string(),
            remediation: None,
        },
        DisplaySession::Headless => DoctorCheck {
            name: "clipboard_tools",
            status: CheckStatus::Warn,
            summary: "skipped (headless session)".to_string(),
            remediation: None,
        },
    }
}

fn check_display_and_tools(cfg: &MdsiConfig) -> Vec<DoctorCheck> {
    let xdg = env::var("XDG_RUNTIME_DIR").ok();
    let runtime = resolve_runtime_dir(xdg.as_deref(), current_uid());
    let wayland_env = env::var("WAYLAND_DISPLAY").ok();
    let x11_env = env::var("DISPLAY").ok();
    let session = detect_display_session(&runtime, wayland_env.as_deref(), x11_env.as_deref());
    let dirs = default_search_dirs();

    let session_check = match &session {
        DisplaySession::Wayland { socket } => DoctorCheck {
            name: "display_session",
            status: CheckStatus::Pass,
            summary: format!("Wayland session detected ({socket})"),
            remediation: None,
        },
        DisplaySession::X11 { display } => DoctorCheck {
            name: "display_session",
            status: CheckStatus::Pass,
            summary: format!("X11 session detected ({display})"),
            remediation: None,
        },
        DisplaySession::MacosNative => DoctorCheck {
            name: "display_session",
            status: CheckStatus::Pass,
            summary: "macOS native desktop session".to_string(),
            remediation: None,
        },
        DisplaySession::WindowsNative => DoctorCheck {
            name: "display_session",
            status: CheckStatus::Pass,
            summary: "Windows native desktop session".to_string(),
            remediation: None,
        },
        DisplaySession::Headless => DoctorCheck {
            name: "display_session",
            status: CheckStatus::Warn,
            summary: "no Wayland or X11 display session detected".to_string(),
            remediation: Some("HOW TO FIX: Run inside your desktop session.".to_string()),
        },
    };

    let lm_target = cfg.general.lan_mouse_bin.as_deref().unwrap_or("lan-mouse");
    let lm_check = if let Some(p) = resolve_binary_in_dirs(lm_target, &dirs) {
        DoctorCheck {
            name: "lan_mouse_binary",
            status: CheckStatus::Pass,
            summary: format!("found {}", p.display()),
            remediation: None,
        }
    } else {
        DoctorCheck {
            name: "lan_mouse_binary",
            status: CheckStatus::Fail,
            summary: format!("'{lm_target}' not found in PATH"),
            remediation: Some(
                "HOW TO FIX: Install lan-mouse or set general.lan_mouse_bin in config.toml."
                    .to_string(),
            ),
        }
    };

    vec![
        session_check,
        lm_check,
        check_clipboard_tools(&session, &dirs),
    ]
}

fn check_peers_live(cfg: &MdsiConfig) -> Vec<DoctorCheck> {
    let mut out = Vec::new();
    for peer in cfg.peers.iter().filter(|p| p.enabled) {
        let mux = match SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs) {
            Ok(m) => m,
            Err(err) => {
                out.push(DoctorCheck {
                    name: "peer_ssh",
                    status: CheckStatus::Fail,
                    summary: format!("{}: {err}", peer.name),
                    remediation: Some("HOW TO FIX: Check XDG_RUNTIME_DIR permissions.".to_string()),
                });
                continue;
            }
        };
        if let Err(err) = mux.ensure_master() {
            out.push(DoctorCheck {
                name: "peer_ssh",
                status: CheckStatus::Fail,
                summary: format!("{} ({}): {err}", peer.name, peer.ssh_target()),
                remediation: Some(
                    "HOW TO FIX: Ensure passwordless SSH key auth works with ssh -o BatchMode=yes."
                        .to_string(),
                ),
            });
            continue;
        }
        let os_summary = mux
            .detect_remote_os(peer.platform)
            .map(|os| format!("{os:?}"))
            .unwrap_or_else(|_| "unknown".to_string());
        out.push(DoctorCheck {
            name: "peer_ssh",
            status: CheckStatus::Pass,
            summary: format!("{} reachable ({os_summary})", peer.ssh_target()),
            remediation: None,
        });
    }
    out
}

/// Runs preflight diagnostics and returns `true` when zero checks failed.
pub fn cmd_doctor(cfg: &MdsiConfig, opts: DoctorOptions) -> Result<bool, MdsiError> {
    let mut checks = vec![check_config_and_peers(cfg)];
    checks.extend(check_display_and_tools(cfg));
    if !opts.offline {
        checks.extend(check_peers_live(cfg));
    }

    let has_fail = checks.iter().any(|c| c.status == CheckStatus::Fail);
    let has_warn = checks.iter().any(|c| c.status == CheckStatus::Warn);
    let overall_status = if has_fail {
        CheckStatus::Fail
    } else if has_warn {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    };

    if opts.json {
        let report = DoctorReport {
            overall_status,
            checks,
        };
        let text = serde_json::to_string_pretty(&report)
            .map_err(|e| MdsiError::Protocol(e.to_string()))?;
        println!("{text}");
    } else {
        for c in &checks {
            println!("[{:?}] {}: {}", c.status, c.name, c.summary);
            if let Some(fix) = &c.remediation {
                println!("       {fix}");
            }
        }
    }
    Ok(!has_fail)
}
