use std::path::Path;

use crate::cli::peers::{cmd_sync_lan_mouse, should_auto_sync_lan_mouse};
use crate::config::{
    default_config_path, load_config, save_config, validate_peer, MdsiConfig, PeerConfig,
    PeerPlatform, ScreenPosition,
};
use crate::domain::env_probe::{
    render_lan_mouse_clients_toml, render_macos_launch_agent, render_remote_linux_lan_mouse_unit,
};
use crate::error::MdsiError;
use crate::shell::ssh::{RemoteOs, SshMux};

/// Options for `mdsi init`.
#[derive(Debug, Clone)]
pub struct InitOptions {
    pub host: String,
    pub name: String,
    pub position: String,
    pub ssh_port: u16,
    pub lan_mouse_port: u16,
    pub platform: String,
    pub force: bool,
    pub print_lan_mouse: bool,
    pub bootstrap_remote: bool,
}

fn split_user_host(raw: &str) -> (Option<String>, String) {
    if let Some((user, host)) = raw.split_once('@') {
        (Some(user.trim().to_string()), host.trim().to_string())
    } else {
        (None, raw.trim().to_string())
    }
}

fn bootstrap_peer_service(
    cfg: &MdsiConfig,
    peer: &PeerConfig,
    force: bool,
) -> Result<(), MdsiError> {
    let mux = SshMux::for_peer(peer, cfg.general.ssh_connect_timeout_secs)?;
    mux.ensure_master()?;
    let os = mux.detect_remote_os(peer.platform)?;
    match os {
        RemoteOs::Linux => {
            let unit = render_remote_linux_lan_mouse_unit();
            let guard = if force { "" } else { "[ ! -f \"$U\" ] && " };
            let cmd = format!(
                "D=\"$HOME/.config/systemd/user\"; U=\"$D/lan-mouse.service\"; \
                 mkdir -p \"$D\" && {guard}cat > \"$U\" || true; \
                 systemctl --user daemon-reload"
            );
            mux.pipe_in(&cmd, unit.as_bytes())?;
            println!(
                "Bootstrapped ~/.config/systemd/user/lan-mouse.service on {}",
                peer.ssh_target()
            );
        }
        RemoteOs::Macos => {
            let plist = render_macos_launch_agent("/opt/homebrew/bin/lan-mouse");
            let guard = if force { "" } else { "[ ! -f \"$P\" ] && " };
            let cmd = format!(
                "D=\"$HOME/Library/LaunchAgents\"; P=\"$D/io.mdsi.lan-mouse.plist\"; \
                 mkdir -p \"$D\" && {guard}cat > \"$P\" || true"
            );
            mux.pipe_in(&cmd, plist.as_bytes())?;
            println!(
                "Bootstrapped ~/Library/LaunchAgents/io.mdsi.lan-mouse.plist on {}",
                peer.ssh_target()
            );
        }
        RemoteOs::Windows => {
            let cmd = "schtasks /Create /F /TN \"MDSI-LanMouse\" /SC ONCE /ST 00:00 \
                       /TR \"lan-mouse.exe daemon\" >NUL 2>&1";
            mux.exec(cmd)?;
            println!(
                "Bootstrapped scheduled task MDSI-LanMouse on {}",
                peer.ssh_target()
            );
        }
    }
    Ok(())
}

/// Writes or updates a `mdsi` TOML configuration file with a new peer.
pub fn cmd_init(config_path: Option<&Path>, opts: InitOptions) -> Result<(), MdsiError> {
    let target = config_path
        .map(Path::to_path_buf)
        .unwrap_or_else(default_config_path);
    let (user, host) = split_user_host(&opts.host);
    let position = ScreenPosition::parse(&opts.position).ok_or_else(|| {
        MdsiError::Config(format!(
            "invalid position '{}' (expected left|right|top|bottom)",
            opts.position
        ))
    })?;
    let platform = PeerPlatform::parse(&opts.platform).ok_or_else(|| {
        MdsiError::Config(format!(
            "invalid platform '{}' (expected auto|linux|macos|windows)",
            opts.platform
        ))
    })?;

    let peer = PeerConfig {
        name: opts.name,
        host,
        user,
        ssh_port: opts.ssh_port,
        lan_mouse_port: opts.lan_mouse_port,
        position,
        platform,
        enabled: true,
        ips: Vec::new(),
        ssh_identity_file: None,
        clipboard_enabled: true,
        manage_remote_service: true,
        activate_on_startup: true,
        enter_hook: None,
        grid_x: None,
        grid_y: None,
    };
    validate_peer(&peer)?;

    let mut cfg = load_config(Some(&target))?;
    let peer_snapshot = peer.clone();
    if let Some(existing) = cfg.peers.iter_mut().find(|p| p.name == peer.name) {
        if !opts.force {
            return Err(MdsiError::Config(format!(
                "peer '{}' already exists in {} (pass --force to overwrite)",
                peer.name,
                target.display()
            )));
        }
        *existing = peer;
    } else {
        cfg.peers.push(peer);
    }

    save_config(&target, &cfg)?;
    if should_auto_sync_lan_mouse(config_path, &cfg) {
        let _ = cmd_sync_lan_mouse(&cfg);
    }
    println!("Saved MDSI config to {}", target.display());
    if opts.bootstrap_remote {
        bootstrap_peer_service(&cfg, &peer_snapshot, opts.force)?;
    }
    if opts.print_lan_mouse {
        println!("\n# Add to ~/.config/lan-mouse/config.toml:");
        print!("{}", render_lan_mouse_clients_toml(&cfg.peers));
    }
    println!("Next: run 'mdsi doctor --config {}'", target.display());
    Ok(())
}
