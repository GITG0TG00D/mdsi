use std::path::Path;

use crate::config::{
    default_config_path, load_config, save_config, validate_peer, DssiConfig, PeerConfig,
    PeerPlatform, ScreenPosition,
};
use crate::domain::env_probe::{
    render_lan_mouse_clients_toml, render_macos_launch_agent, render_remote_linux_lan_mouse_unit,
};
use crate::error::DssiError;
use crate::shell::ssh::{RemoteOs, SshMux};

/// Options for `dssi init`.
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
    cfg: &DssiConfig,
    peer: &PeerConfig,
    force: bool,
) -> Result<(), DssiError> {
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
                "D=\"$HOME/Library/LaunchAgents\"; P=\"$D/io.dssi.lan-mouse.plist\"; \
                 mkdir -p \"$D\" && {guard}cat > \"$P\" || true"
            );
            mux.pipe_in(&cmd, plist.as_bytes())?;
            println!(
                "Bootstrapped ~/Library/LaunchAgents/io.dssi.lan-mouse.plist on {}",
                peer.ssh_target()
            );
        }
    }
    Ok(())
}

/// Writes or updates a `dssi` TOML configuration file with a new peer.
pub fn cmd_init(config_path: Option<&Path>, opts: InitOptions) -> Result<(), DssiError> {
    let target = config_path
        .map(Path::to_path_buf)
        .unwrap_or_else(default_config_path);
    let (user, host) = split_user_host(&opts.host);
    let position = ScreenPosition::parse(&opts.position).ok_or_else(|| {
        DssiError::Config(format!(
            "invalid position '{}' (expected left|right|top|bottom)",
            opts.position
        ))
    })?;
    let platform = PeerPlatform::parse(&opts.platform).ok_or_else(|| {
        DssiError::Config(format!(
            "invalid platform '{}' (expected auto|linux|macos)",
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
    };
    validate_peer(&peer)?;

    let mut cfg = load_config(Some(&target))?;
    let peer_snapshot = peer.clone();
    if let Some(existing) = cfg.peers.iter_mut().find(|p| p.name == peer.name) {
        if !opts.force {
            return Err(DssiError::Config(format!(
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
    println!("Saved DSSI config to {}", target.display());
    if opts.bootstrap_remote {
        bootstrap_peer_service(&cfg, &peer_snapshot, opts.force)?;
    }
    if opts.print_lan_mouse {
        println!("\n# Add to ~/.config/lan-mouse/config.toml:");
        print!("{}", render_lan_mouse_clients_toml(&cfg.peers));
    }
    println!("Next: run 'dssi doctor --config {}'", target.display());
    Ok(())
}
