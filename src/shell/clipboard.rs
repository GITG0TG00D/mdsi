use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::config::{MdsiConfig, PeerConfig};
use crate::domain::env_probe::{
    current_uid, default_search_dirs, detect_display_session, ensure_state_dir,
    resolve_binary_in_dirs, resolve_runtime_dir, DisplaySession,
};
use crate::domain::protocol::{
    compute_clip_digest, decode_clip_frame, select_best_mime, should_sync_clipboard, MimeKind,
};
use crate::error::MdsiError;
use crate::shell::remote_scripts::{remote_pull_script, remote_push_script};
use crate::shell::ssh::SshMux;

fn digest_path() -> Result<PathBuf, MdsiError> {
    Ok(ensure_state_dir()?.join("last_clip.sha256"))
}

fn read_last_digest() -> Option<String> {
    let raw = fs::read_to_string(digest_path().ok()?).ok()?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn write_last_digest(digest: &str) {
    if let Ok(path) = digest_path() {
        let _ = fs::write(path, digest);
    }
}

fn local_session() -> DisplaySession {
    let xdg = env::var("XDG_RUNTIME_DIR").ok();
    let runtime = resolve_runtime_dir(xdg.as_deref(), current_uid());
    let wayland_env = env::var("WAYLAND_DISPLAY").ok();
    let x11_env = env::var("DISPLAY").ok();
    detect_display_session(&runtime, wayland_env.as_deref(), x11_env.as_deref())
}

fn resolve_tool(override_path: Option<&str>, fallback_name: &str) -> String {
    let dirs = default_search_dirs();
    let target = override_path.unwrap_or(fallback_name);
    resolve_binary_in_dirs(target, &dirs)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| target.to_string())
}

fn read_local_clipboard(cfg: &MdsiConfig) -> Result<Option<(MimeKind, Vec<u8>)>, MdsiError> {
    match local_session() {
        DisplaySession::Wayland { socket } => {
            let wp = resolve_tool(cfg.general.wl_paste_bin.as_deref(), "wl-paste");
            let xdg = env::var("XDG_RUNTIME_DIR").ok();
            let runtime = resolve_runtime_dir(xdg.as_deref(), current_uid());
            let types_out = Command::new(&wp)
                .arg("--list-types")
                .env("WAYLAND_DISPLAY", &socket)
                .env("XDG_RUNTIME_DIR", &runtime)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()?;
            if !types_out.status.success() {
                return Ok(None);
            }
            let offered: Vec<String> = String::from_utf8_lossy(&types_out.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .collect();
            let Some(mime) = select_best_mime(&offered) else {
                return Ok(None);
            };
            let out = Command::new(&wp)
                .args(["--no-newline", "--type", mime.as_str()])
                .env("WAYLAND_DISPLAY", &socket)
                .env("XDG_RUNTIME_DIR", &runtime)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()?;
            if !out.status.success() {
                return Ok(None);
            }
            if out.stdout.len() > cfg.general.max_clipboard_bytes {
                return Err(MdsiError::PayloadTooLarge {
                    size: out.stdout.len(),
                    max: cfg.general.max_clipboard_bytes,
                });
            }
            Ok(Some((mime, out.stdout)))
        }
        DisplaySession::X11 { display } => {
            let xclip = resolve_tool(cfg.general.xclip_bin.as_deref(), "xclip");
            let out = Command::new(&xclip)
                .args(["-selection", "clipboard", "-o"])
                .env("DISPLAY", &display)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()?;
            if !out.status.success() || out.stdout.is_empty() {
                return Ok(None);
            }
            Ok(Some((MimeKind::TextUtf8, out.stdout)))
        }
        DisplaySession::MacosNative | DisplaySession::WindowsNative | DisplaySession::Headless => {
            Ok(None)
        }
    }
}

fn write_local_clipboard(
    cfg: &MdsiConfig,
    mime: MimeKind,
    payload: &[u8],
) -> Result<(), MdsiError> {
    let mut child = match local_session() {
        DisplaySession::Wayland { socket } => {
            let wc = resolve_tool(cfg.general.wl_copy_bin.as_deref(), "wl-copy");
            let xdg = env::var("XDG_RUNTIME_DIR").ok();
            let runtime = resolve_runtime_dir(xdg.as_deref(), current_uid());
            Command::new(wc)
                .args(["--type", mime.as_str()])
                .env("WAYLAND_DISPLAY", socket)
                .env("XDG_RUNTIME_DIR", runtime)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?
        }
        DisplaySession::X11 { display } => {
            let xclip = resolve_tool(cfg.general.xclip_bin.as_deref(), "xclip");
            Command::new(xclip)
                .args(["-selection", "clipboard", "-t", mime.as_str(), "-i"])
                .env("DISPLAY", display)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?
        }
        DisplaySession::MacosNative => Command::new("pbcopy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?,
        DisplaySession::WindowsNative => Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::InputEncoding=[Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?,
        DisplaySession::Headless => {
            return Err(MdsiError::Command(
                "no local Wayland, X11, macOS, or Windows display session detected".into(),
            ));
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(payload)?;
    }
    let _ = child.wait();
    Ok(())
}

/// Pushes the local clipboard to a specific remote peer.
pub fn push_local_to_peer(cfg: &MdsiConfig, peer: &PeerConfig) -> Result<bool, MdsiError> {
    let Some((mime, payload)) = read_local_clipboard(cfg)? else {
        return Ok(false);
    };
    let digest = compute_clip_digest(mime, &payload);
    let last = read_last_digest();
    if !should_sync_clipboard(None, &payload, last.as_deref(), &digest) {
        return Ok(false);
    }
    write_last_digest(&digest);
    let mux = SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs)?;
    mux.ensure_master()?;
    let os = mux.detect_remote_os(peer.platform)?;
    let script = remote_push_script(os, mime);
    mux.pipe_in(&script, &payload)?;
    Ok(true)
}

/// Pulls the remote peer's clipboard into the local clipboard.
pub fn pull_peer_to_local(cfg: &MdsiConfig, peer: &PeerConfig) -> Result<bool, MdsiError> {
    let mux = SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs)?;
    mux.ensure_master()?;
    let os = mux.detect_remote_os(peer.platform)?;
    let raw = mux.exec(remote_pull_script(os))?;
    let Some((mime, payload)) = decode_clip_frame(&raw, cfg.general.max_clipboard_bytes)? else {
        return Ok(false);
    };
    let digest = compute_clip_digest(mime, &payload);
    let last = read_last_digest();
    if !should_sync_clipboard(None, &payload, last.as_deref(), &digest) {
        return Ok(false);
    }
    write_last_digest(&digest);
    write_local_clipboard(cfg, mime, &payload)?;
    Ok(true)
}

/// Handles a single `wl-paste --watch` callback invocation via stdin.
pub fn handle_watch_clip_event(
    cfg: &MdsiConfig,
    watched_mime: MimeKind,
) -> Result<bool, MdsiError> {
    let clip_state = env::var("CLIPBOARD_STATE").ok();
    if matches!(clip_state.as_deref(), Some("nil") | Some("sensitive")) {
        return Ok(false);
    }
    let limit = cfg.general.max_clipboard_bytes.saturating_add(1) as u64;
    let mut payload = Vec::new();
    let _ = io::stdin().lock().take(limit).read_to_end(&mut payload)?;
    if payload.len() > cfg.general.max_clipboard_bytes {
        return Err(MdsiError::PayloadTooLarge {
            size: payload.len(),
            max: cfg.general.max_clipboard_bytes,
        });
    }
    let digest = compute_clip_digest(watched_mime, &payload);
    let last = read_last_digest();
    if !should_sync_clipboard(clip_state.as_deref(), &payload, last.as_deref(), &digest) {
        return Ok(false);
    }
    write_last_digest(&digest);
    let mut sent = false;
    for peer in cfg.peers.iter().filter(|p| p.enabled) {
        if let Ok(mux) = SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs) {
            if mux.ensure_master().is_ok() {
                if let Ok(os) = mux.detect_remote_os(peer.platform) {
                    let script = remote_push_script(os, watched_mime);
                    if mux.pipe_in(&script, &payload).is_ok() {
                        sent = true;
                    }
                }
            }
        }
    }
    Ok(sent)
}
