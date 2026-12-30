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
use crate::shell::remote_scripts::{
    remote_pull_primary_script, remote_pull_script, remote_push_script,
};
use crate::shell::ssh::{RemoteOs, SshMux};

fn digest_path() -> Result<PathBuf, MdsiError> {
    Ok(ensure_state_dir()?.join("last_clip.sha256"))
}

fn primary_digest_path() -> Result<PathBuf, MdsiError> {
    Ok(ensure_state_dir()?.join("last_primary_clip.sha256"))
}

fn read_digest_file(path: Option<PathBuf>) -> Option<String> {
    let raw = fs::read_to_string(path?).ok()?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn write_digest_file(path: Result<PathBuf, MdsiError>, digest: &str) {
    if let Ok(p) = path {
        let _ = fs::write(p, digest);
    }
}

fn read_last_digest() -> Option<String> {
    read_digest_file(digest_path().ok())
}

fn write_last_digest(digest: &str) {
    write_digest_file(digest_path(), digest);
}

fn read_last_primary_digest() -> Option<String> {
    read_digest_file(primary_digest_path().ok())
}

fn write_last_primary_digest(digest: &str) {
    write_digest_file(primary_digest_path(), digest);
}

/// Clears cached clipboard digests so startup or toggle-on performs a fresh sync.
pub fn reset_clipboard_digests() {
    if let Ok(p) = digest_path() {
        let _ = fs::remove_file(p);
    }
    if let Ok(p) = primary_digest_path() {
        let _ = fs::remove_file(p);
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

const WINDOWS_CLIP_READ_PS: &str = "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
    $out=[Console]::OpenStandardOutput(); \
    if ([Windows.Forms.Clipboard]::ContainsImage()) { \
      $img=[Windows.Forms.Clipboard]::GetImage(); $ms=New-Object IO.MemoryStream; \
      $img.Save($ms,[Drawing.Imaging.ImageFormat]::Png); $b=$ms.ToArray(); \
      $h=[Text.Encoding]::ASCII.GetBytes('DATA image/png '+$b.Length+\"`n\"); \
      $out.Write($h,0,$h.Length); $out.Write($b,0,$b.Length); \
      $img.Dispose(); $ms.Dispose(); exit 0 } \
    $t=Get-Clipboard -Raw -ErrorAction SilentlyContinue; \
    if (-not $t) { $e=[Text.Encoding]::ASCII.GetBytes(\"EMPTY`n\"); $out.Write($e,0,$e.Length); exit 0 } \
    $b=[Text.Encoding]::UTF8.GetBytes($t); \
    $h=[Text.Encoding]::ASCII.GetBytes('DATA text/plain;charset=utf-8 '+$b.Length+\"`n\"); \
    $out.Write($h,0,$h.Length); $out.Write($b,0,$b.Length)";

const WINDOWS_CLIP_WRITE_PNG_PS: &str =
    "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
    $ms=New-Object IO.MemoryStream; [Console]::OpenStandardInput().CopyTo($ms); \
    $ms.Position=0; $img=[Drawing.Image]::FromStream($ms); \
    [Windows.Forms.Clipboard]::SetImage($img); $img.Dispose(); $ms.Dispose()";

fn check_size(len: usize, max: usize) -> Result<(), MdsiError> {
    if len > max {
        return Err(MdsiError::PayloadTooLarge { size: len, max });
    }
    Ok(())
}

fn read_wayland_clipboard(
    cfg: &MdsiConfig,
    socket: &str,
) -> Result<Option<(MimeKind, Vec<u8>)>, MdsiError> {
    let wp = resolve_tool(cfg.general.wl_paste_bin.as_deref(), "wl-paste");
    let xdg = env::var("XDG_RUNTIME_DIR").ok();
    let runtime = resolve_runtime_dir(xdg.as_deref(), current_uid());
    let types_out = Command::new(&wp)
        .arg("--list-types")
        .env("WAYLAND_DISPLAY", socket)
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
        .env("WAYLAND_DISPLAY", socket)
        .env("XDG_RUNTIME_DIR", &runtime)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Ok(None);
    }
    check_size(out.stdout.len(), cfg.general.max_clipboard_bytes)?;
    Ok(Some((mime, out.stdout)))
}

fn read_x11_clipboard(
    cfg: &MdsiConfig,
    display: &str,
) -> Result<Option<(MimeKind, Vec<u8>)>, MdsiError> {
    let xclip = resolve_tool(cfg.general.xclip_bin.as_deref(), "xclip");
    let out = Command::new(&xclip)
        .args(["-selection", "clipboard", "-o"])
        .env("DISPLAY", display)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    if !out.status.success() || out.stdout.is_empty() {
        return Ok(None);
    }
    check_size(out.stdout.len(), cfg.general.max_clipboard_bytes)?;
    Ok(Some((MimeKind::TextUtf8, out.stdout)))
}

fn read_macos_clipboard(max_bytes: usize) -> Result<Option<(MimeKind, Vec<u8>)>, MdsiError> {
    if let Ok(state_dir) = ensure_state_dir() {
        let tmp_png = state_dir.join("local_read.png");
        let ok = Command::new("pngpaste")
            .arg(&tmp_png)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            let bytes = fs::read(&tmp_png).unwrap_or_default();
            let _ = fs::remove_file(&tmp_png);
            if !bytes.is_empty() {
                check_size(bytes.len(), max_bytes)?;
                return Ok(Some((MimeKind::ImagePng, bytes)));
            }
        }
    }
    let out = Command::new("pbpaste")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    if !out.status.success() || out.stdout.is_empty() {
        return Ok(None);
    }
    check_size(out.stdout.len(), max_bytes)?;
    Ok(Some((MimeKind::TextUtf8, out.stdout)))
}

fn read_windows_clipboard(max_bytes: usize) -> Result<Option<(MimeKind, Vec<u8>)>, MdsiError> {
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            WINDOWS_CLIP_READ_PS,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Ok(None);
    }
    decode_clip_frame(&out.stdout, max_bytes)
}

fn read_local_clipboard(cfg: &MdsiConfig) -> Result<Option<(MimeKind, Vec<u8>)>, MdsiError> {
    let max = cfg.general.max_clipboard_bytes;
    match local_session() {
        DisplaySession::Wayland { socket } => read_wayland_clipboard(cfg, &socket),
        DisplaySession::X11 { display } => read_x11_clipboard(cfg, &display),
        DisplaySession::MacosNative => read_macos_clipboard(max),
        DisplaySession::WindowsNative => read_windows_clipboard(max),
        DisplaySession::Headless => Ok(None),
    }
}

fn write_macos_png(payload: &[u8]) -> Result<(), MdsiError> {
    let tmp_png = ensure_state_dir()?.join("local_write.png");
    fs::write(&tmp_png, payload)?;
    let script = format!(
        "set the clipboard to (read (POSIX file \"{}\") as «class PNGf»)",
        tmp_png.display()
    );
    let _ = Command::new("osascript")
        .args(["-e", &script])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = fs::remove_file(&tmp_png);
    Ok(())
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
        DisplaySession::MacosNative if mime == MimeKind::ImagePng => {
            return write_macos_png(payload);
        }
        DisplaySession::MacosNative => Command::new("pbcopy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?,
        DisplaySession::WindowsNative => {
            let ps_cmd = if mime == MimeKind::ImagePng {
                WINDOWS_CLIP_WRITE_PNG_PS
            } else {
                "[Console]::InputEncoding=[Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())"
            };
            Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", ps_cmd])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?
        }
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

/// Fans out a clipboard payload to every enabled peer except `skip_peer_name`.
pub fn broadcast_payload_to_peers(
    cfg: &MdsiConfig,
    mime: MimeKind,
    payload: &[u8],
    skip_peer_name: Option<&str>,
) {
    for peer in cfg
        .peers
        .iter()
        .filter(|p| p.enabled && p.clipboard_enabled)
    {
        if skip_peer_name == Some(peer.name.as_str()) {
            continue;
        }
        if let Ok(mux) = SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs) {
            if mux.ensure_master().is_ok() {
                if let Ok(os) = mux.detect_remote_os(peer.platform) {
                    let script = remote_push_script(os, mime);
                    let _ = mux.pipe_in(&script, payload);
                }
            }
        }
    }
}

fn try_pull_primary(
    cfg: &MdsiConfig,
    peer_name: &str,
    mux: &SshMux,
    os: RemoteOs,
) -> Result<bool, MdsiError> {
    let Some(script) = remote_pull_primary_script(os) else {
        return Ok(false);
    };
    let raw = mux.exec(script)?;
    let Some((mime, payload)) = decode_clip_frame(&raw, cfg.general.max_clipboard_bytes)? else {
        return Ok(false);
    };
    let digest = compute_clip_digest(mime, &payload);
    let last_clip = read_last_digest();
    let last_primary = read_last_primary_digest();
    if last_clip.as_deref() == Some(digest.as_str())
        || !should_sync_clipboard(None, &payload, last_primary.as_deref(), &digest)
    {
        return Ok(false);
    }
    write_last_primary_digest(&digest);
    write_last_digest(&digest);
    write_local_clipboard(cfg, mime, &payload)?;
    if cfg.general.broadcast_clipboard {
        broadcast_payload_to_peers(cfg, mime, &payload, Some(peer_name));
    }
    Ok(true)
}

/// Pulls the remote peer's clipboard into the local clipboard (and fans out in mesh mode).
pub fn pull_peer_to_local(cfg: &MdsiConfig, peer: &PeerConfig) -> Result<bool, MdsiError> {
    let mux = SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs)?;
    mux.ensure_master()?;
    let os = mux.detect_remote_os(peer.platform)?;
    let raw = mux.exec(remote_pull_script(os))?;
    let Some((mime, payload)) = decode_clip_frame(&raw, cfg.general.max_clipboard_bytes)? else {
        return try_pull_primary(cfg, &peer.name, &mux, os);
    };
    let digest = compute_clip_digest(mime, &payload);
    let last = read_last_digest();
    if !should_sync_clipboard(None, &payload, last.as_deref(), &digest) {
        return try_pull_primary(cfg, &peer.name, &mux, os);
    }
    write_last_digest(&digest);
    write_local_clipboard(cfg, mime, &payload)?;
    if cfg.general.broadcast_clipboard {
        broadcast_payload_to_peers(cfg, mime, &payload, Some(&peer.name));
    }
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
