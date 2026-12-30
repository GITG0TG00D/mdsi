use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde::Serialize;

use crate::config::{MdsiConfig, PeerConfig};
use crate::domain::crypto_pem::pem_sha256_fingerprint;
use crate::domain::env_probe::{
    default_search_dirs, render_macos_launch_agent, render_remote_linux_lan_mouse_unit,
    resolve_binary_in_dirs,
};
use crate::domain::lan_mouse_sync::default_lan_mouse_config_path;
use crate::domain::topology::{
    build_mesh_topology, render_node_lan_mouse_toml, MeshTopology, NodeId, NodeTomlSpec,
};
use crate::error::MdsiError;
use crate::shell::remote_scripts::{remote_is_active_cmd, remote_start_cmd, remote_stop_cmd};
use crate::shell::ssh::{RemoteOs, SshMux};

/// Options controlling mutual DTLS mesh pairing.
#[derive(Debug, Clone, Copy)]
pub struct PairOptions {
    pub bootstrap_remote: bool,
    pub write_remote: bool,
}

/// Per-peer outcome from `pair_and_sync_mesh`.
#[derive(Debug, Clone, Serialize)]
pub struct PairPeerReport {
    pub name: String,
    pub target: String,
    pub os: String,
    pub fingerprint: Option<String>,
    pub detected_host_ip: Option<String>,
    pub synced_remote_config: bool,
    pub error: Option<String>,
}

/// Complete outcome from `pair_and_sync_mesh`, including ready-to-paste manual configs.
#[derive(Debug, Clone, Serialize)]
pub struct MeshPairReport {
    pub host_fingerprint: Option<String>,
    pub peers: Vec<PairPeerReport>,
    pub manual_snippets: BTreeMap<String, String>,
}

fn err_report(peer: &PeerConfig, err: String) -> PairPeerReport {
    PairPeerReport {
        name: peer.name.to_string(),
        target: peer.ssh_target(),
        os: "unknown".to_string(),
        fingerprint: None,
        detected_host_ip: None,
        synced_remote_config: false,
        error: Some(err),
    }
}

fn local_lan_mouse_config_path(cfg: &MdsiConfig) -> PathBuf {
    cfg.general
        .lan_mouse_config_path
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(default_lan_mouse_config_path)
}

fn local_pem_path(cfg: &MdsiConfig) -> PathBuf {
    let cfg_path = local_lan_mouse_config_path(cfg);
    cfg_path
        .parent()
        .map(|p| p.join("lan-mouse.pem"))
        .unwrap_or_else(|| PathBuf::from("lan-mouse.pem"))
}

/// Reads the local `lan-mouse.pem` fingerprint, briefly invoking `lan-mouse` to generate it if missing.
pub fn ensure_local_lan_mouse_fingerprint(cfg: &MdsiConfig) -> Option<String> {
    let pem_path = local_pem_path(cfg);
    if !pem_path.exists() {
        let bin = cfg.general.lan_mouse_bin.as_deref().unwrap_or("lan-mouse");
        let dirs = default_search_dirs();
        let exe = resolve_binary_in_dirs(bin, &dirs)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| bin.to_string());
        if let Ok(mut child) = Command::new(exe)
            .arg("daemon")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            thread::sleep(Duration::from_millis(350));
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    let raw = fs::read_to_string(pem_path).ok()?;
    pem_sha256_fingerprint(&raw).ok()
}

fn remote_probe_cmd(os: RemoteOs) -> &'static str {
    match os {
        RemoteOs::Linux | RemoteOs::Macos => {
            "export PATH=\"$HOME/.local/bin:/opt/homebrew/bin:$PATH\"; \
             P=\"$HOME/.config/lan-mouse/lan-mouse.pem\"; \
             if [ ! -f \"$P\" ]; then \
               lan-mouse daemon >/dev/null 2>&1 & LP=$!; \
               sleep 1; kill \"$LP\" 2>/dev/null || true; \
             fi; \
             printf 'HOSTIP=%s\\n' \"${SSH_CONNECTION%% *}\"; \
             cat \"$P\" 2>/dev/null || true"
        }
        RemoteOs::Windows => {
            "powershell -NoProfile -NonInteractive -Command \
             \"$p=\\\"$env:APPDATA\\lan-mouse\\lan-mouse.pem\\\"; \
             if (!(Test-Path $p)) { $proc=Start-Process lan-mouse -ArgumentList 'daemon' -PassThru -WindowStyle Hidden; \
             Start-Sleep -Seconds 1; Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }; \
             $ip=($env:SSH_CONNECTION -split ' ')[0]; Write-Output \\\"HOSTIP=$ip\\\"; \
             if (Test-Path $p) { Get-Content $p -Raw }\""
        }
    }
}

fn parse_probe_output(raw: &str) -> (Option<String>, Option<String>) {
    let mut host_ip = None;
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("HOSTIP=") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                host_ip = Some(trimmed.to_string());
            }
            break;
        }
    }
    (host_ip, pem_sha256_fingerprint(raw).ok())
}

fn bootstrap_remote_unit(mux: &SshMux, os: RemoteOs) {
    match os {
        RemoteOs::Linux => {
            let unit = render_remote_linux_lan_mouse_unit();
            let cmd = "D=\"$HOME/.config/systemd/user\"; U=\"$D/lan-mouse.service\"; \
                       mkdir -p \"$D\" && [ ! -f \"$U\" ] && cat > \"$U\" || true; \
                       systemctl --user daemon-reload";
            let _ = mux.pipe_in(cmd, unit.as_bytes());
        }
        RemoteOs::Macos => {
            let plist = render_macos_launch_agent("/opt/homebrew/bin/lan-mouse");
            let cmd = "D=\"$HOME/Library/LaunchAgents\"; P=\"$D/io.mdsi.lan-mouse.plist\"; \
                       mkdir -p \"$D\" && [ ! -f \"$P\" ] && cat > \"$P\" || true";
            let _ = mux.pipe_in(cmd, plist.as_bytes());
        }
        RemoteOs::Windows => {
            let cmd = "schtasks /Create /F /TN \"MDSI-LanMouse\" /SC ONCE /ST 00:00 \
                       /TR \"lan-mouse.exe daemon\" >NUL 2>&1";
            let _ = mux.exec(cmd);
        }
    }
}

fn remote_read_config(mux: &SshMux, os: RemoteOs) -> Option<String> {
    let cmd = match os {
        RemoteOs::Linux | RemoteOs::Macos => {
            "cat \"$HOME/.config/lan-mouse/config.toml\" 2>/dev/null || true"
        }
        RemoteOs::Windows => {
            "powershell -NoProfile -NonInteractive -Command \"if (Test-Path \\\"$env:APPDATA\\lan-mouse\\config.toml\\\") { Get-Content \\\"$env:APPDATA\\lan-mouse\\config.toml\\\" -Raw }\""
        }
    };
    let raw = mux.exec(cmd).ok()?;
    let text = String::from_utf8_lossy(&raw).to_string();
    (!text.trim().is_empty()).then_some(text)
}

fn remote_write_config(mux: &SshMux, os: RemoteOs, content: &str) -> Result<(), MdsiError> {
    let cmd = match os {
        RemoteOs::Linux | RemoteOs::Macos => {
            "mkdir -p \"$HOME/.config/lan-mouse\" && cat > \"$HOME/.config/lan-mouse/config.toml\""
        }
        RemoteOs::Windows => {
            "powershell -NoProfile -NonInteractive -Command \
             \"$d=\\\"$env:APPDATA\\lan-mouse\\\"; New-Item -ItemType Directory -Force -Path $d | Out-Null; \
             [Console]::InputEncoding=[Text.Encoding]::UTF8; \
             Set-Content -Path \\\"$d\\config.toml\\\" -Value ([Console]::In.ReadToEnd()) -Encoding UTF8\""
        }
    };
    mux.pipe_in(cmd, content.as_bytes())
}

fn probe_peer(
    cfg: &MdsiConfig,
    peer: &PeerConfig,
    bootstrap_remote: bool,
) -> (PairPeerReport, Option<(SshMux, RemoteOs)>) {
    let mux = match SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs) {
        Ok(m) => m,
        Err(err) => return (err_report(peer, err.to_string()), None),
    };
    if let Err(err) = mux.ensure_master() {
        return (err_report(peer, err.to_string()), None);
    }
    let os = match mux.detect_remote_os(peer.platform) {
        Ok(o) => o,
        Err(err) => return (err_report(peer, err.to_string()), None),
    };
    if bootstrap_remote {
        bootstrap_remote_unit(&mux, os);
    }
    let (host_ip, fp) = mux
        .exec(remote_probe_cmd(os))
        .ok()
        .map(|b| parse_probe_output(&String::from_utf8_lossy(&b)))
        .unwrap_or((None, None));
    let os_name = match os {
        RemoteOs::Linux => "linux",
        RemoteOs::Macos => "macos",
        RemoteOs::Windows => "windows",
    };
    let rep = PairPeerReport {
        name: peer.name.to_string(),
        target: peer.ssh_target(),
        os: os_name.to_string(),
        fingerprint: fp,
        detected_host_ip: host_ip,
        synced_remote_config: false,
        error: None,
    };
    (rep, Some((mux, os)))
}

struct SyncCtx<'a> {
    cfg: &'a MdsiConfig,
    topo: &'a MeshTopology,
    all_fps: &'a [(String, String)],
    write_remote: bool,
}

fn sync_peers(
    ctx: &SyncCtx<'_>,
    handles: Vec<(usize, Option<(SshMux, RemoteOs)>)>,
    reports: &mut [PairPeerReport],
    snippets: &mut BTreeMap<String, String>,
) -> Result<(), MdsiError> {
    for ((idx, handle), rep) in handles.into_iter().zip(reports.iter_mut()) {
        let links = ctx
            .topo
            .links_by_node
            .get(&NodeId::Peer(idx))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let port = ctx.cfg.peers[idx].lan_mouse_port;
        let snippet = render_node_lan_mouse_toml(&NodeTomlSpec {
            existing_toml: None,
            listen_port: port,
            release_bind: &[],
            links,
            authorized_fps: ctx.all_fps,
        })?;
        snippets.insert(rep.name.to_string(), snippet);
        if ctx.write_remote {
            if let Some((mux, os)) = handle {
                let existing = remote_read_config(&mux, os);
                let merged = render_node_lan_mouse_toml(&NodeTomlSpec {
                    existing_toml: existing.as_deref(),
                    listen_port: port,
                    release_bind: &[],
                    links,
                    authorized_fps: ctx.all_fps,
                })?;
                if remote_write_config(&mux, os, &merged).is_ok() {
                    rep.synced_remote_config = true;
                    let active = mux
                        .exec(remote_is_active_cmd(os))
                        .ok()
                        .is_some_and(|b| String::from_utf8_lossy(&b).trim() == "active");
                    if active {
                        let _ = mux.exec(remote_stop_cmd(os));
                        let _ = mux.exec(remote_start_cmd(os));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Computes fingerprints, builds manual snippets, and optionally syncs DTLS + multi-hop configs over SSH.
pub fn pair_and_sync_mesh(
    cfg: &MdsiConfig,
    opts: PairOptions,
) -> Result<MeshPairReport, MdsiError> {
    let host_fingerprint = ensure_local_lan_mouse_fingerprint(cfg);
    let mut reports = Vec::new();
    let mut handles = Vec::new();
    let mut detected_host_ips = Vec::new();
    let mut all_fps = Vec::new();
    if let Some(fp) = &host_fingerprint {
        all_fps.push((fp.to_string(), "host".to_string()));
    }

    for (idx, peer) in cfg.peers.iter().enumerate() {
        if !peer.enabled {
            continue;
        }
        let (rep, handle) = probe_peer(cfg, peer, opts.bootstrap_remote);
        if let Some(ip) = &rep.detected_host_ip {
            if !detected_host_ips.contains(ip) {
                detected_host_ips.push(ip.to_string());
            }
        }
        if let Some(fp) = &rep.fingerprint {
            all_fps.push((fp.to_string(), peer.name.to_string()));
        }
        reports.push(rep);
        handles.push((idx, handle));
    }

    let topo = build_mesh_topology(cfg, &detected_host_ips)?;
    let mut manual_snippets = BTreeMap::new();
    let host_links = topo
        .links_by_node
        .get(&NodeId::Host)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let local_cfg_path = local_lan_mouse_config_path(cfg);
    let existing_local = fs::read_to_string(&local_cfg_path).ok();
    let host_toml = render_node_lan_mouse_toml(&NodeTomlSpec {
        existing_toml: existing_local.as_deref(),
        listen_port: cfg.general.listen_port,
        release_bind: &cfg.general.release_bind,
        links: host_links,
        authorized_fps: &all_fps,
    })?;
    manual_snippets.insert("host".to_string(), host_toml.to_string());
    if opts.write_remote {
        if let Some(parent) = local_cfg_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&local_cfg_path, &host_toml);
    }

    let ctx = SyncCtx {
        cfg,
        topo: &topo,
        all_fps: &all_fps,
        write_remote: opts.write_remote,
    };
    sync_peers(&ctx, handles, &mut reports, &mut manual_snippets)?;

    Ok(MeshPairReport {
        host_fingerprint,
        peers: reports,
        manual_snippets,
    })
}
