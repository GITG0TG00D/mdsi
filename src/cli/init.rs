use std::path::Path;

use crate::config::{
    default_config_path, load_config, save_config, validate_peer, PeerConfig, PeerPlatform,
    ScreenPosition,
};
use crate::domain::env_probe::render_lan_mouse_clients_toml;
use crate::error::DssiError;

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
}

fn split_user_host(raw: &str) -> (Option<String>, String) {
    if let Some((user, host)) = raw.split_once('@') {
        (Some(user.trim().to_string()), host.trim().to_string())
    } else {
        (None, raw.trim().to_string())
    }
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
    if opts.print_lan_mouse {
        println!("\n# Add to ~/.config/lan-mouse/config.toml:");
        print!("{}", render_lan_mouse_clients_toml(&cfg.peers));
    }
    println!("Next: run 'dssi doctor --config {}'", target.display());
    Ok(())
}
