use std::fs;
use std::path::Path;

use crate::config::{default_config_path, load_config, save_config, MdsiConfig};
use crate::domain::lan_mouse_sync::{default_lan_mouse_config_path, merge_lan_mouse_config};
use crate::error::MdsiError;

/// Lists all configured peers (unlimited desktops).
pub fn cmd_peer_list(cfg: &MdsiConfig, json: bool) -> Result<(), MdsiError> {
    if json {
        let text = serde_json::to_string_pretty(&cfg.peers)
            .map_err(|e| MdsiError::Protocol(e.to_string()))?;
        println!("{text}");
        return Ok(());
    }
    if cfg.peers.is_empty() {
        println!("No peers configured. Run: mdsi init --host user@host");
        return Ok(());
    }
    for peer in &cfg.peers {
        let state = if peer.enabled { "enabled" } else { "disabled" };
        println!(
            "{:<14} {:<24} pos={:<6} os={:<7} [{}]",
            peer.name,
            peer.ssh_target(),
            peer.position.as_str(),
            peer.platform.as_str(),
            state
        );
    }
    Ok(())
}

/// Enables or disables a named peer in `config.toml`.
pub fn cmd_peer_set_enabled(
    config_path: Option<&Path>,
    name: &str,
    enabled: bool,
) -> Result<(), MdsiError> {
    let target = config_path
        .map(Path::to_path_buf)
        .unwrap_or_else(default_config_path);
    let mut cfg = load_config(Some(&target))?;
    let peer = cfg
        .peers
        .iter_mut()
        .find(|p| p.name == name)
        .ok_or_else(|| MdsiError::Config(format!("peer '{name}' not found")))?;
    peer.enabled = enabled;
    save_config(&target, &cfg)?;
    if should_auto_sync_lan_mouse(config_path, &cfg) {
        let _ = cmd_sync_lan_mouse(&cfg);
    }
    let state = if enabled { "enabled" } else { "disabled" };
    println!("Peer '{name}' {state}");
    Ok(())
}

/// Removes a named peer from `config.toml`.
pub fn cmd_peer_remove(config_path: Option<&Path>, name: &str) -> Result<(), MdsiError> {
    let target = config_path
        .map(Path::to_path_buf)
        .unwrap_or_else(default_config_path);
    let mut cfg = load_config(Some(&target))?;
    let before = cfg.peers.len();
    cfg.peers.retain(|p| p.name != name);
    if cfg.peers.len() == before {
        return Err(MdsiError::Config(format!("peer '{name}' not found")));
    }
    save_config(&target, &cfg)?;
    if should_auto_sync_lan_mouse(config_path, &cfg) {
        let _ = cmd_sync_lan_mouse(&cfg);
    }
    println!("Removed peer '{name}'");
    Ok(())
}

/// Returns whether auto-sync should write `lan-mouse`'s config for the given `--config` override.
pub fn should_auto_sync_lan_mouse(config_path: Option<&Path>, cfg: &MdsiConfig) -> bool {
    cfg.general.auto_sync_lan_mouse_config
        && (config_path.is_none() || cfg.general.lan_mouse_config_path.is_some())
}

/// Syncs enabled `[[peers]]` into `lan-mouse`'s `config.toml` without printing to stdout.
pub fn sync_lan_mouse_quiet(cfg: &MdsiConfig) -> Result<std::path::PathBuf, MdsiError> {
    let target = cfg
        .general
        .lan_mouse_config_path
        .as_ref()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(default_lan_mouse_config_path);
    let existing = fs::read_to_string(&target).ok();
    let merged = merge_lan_mouse_config(existing.as_deref(), cfg)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&target, merged)?;
    Ok(target)
}

/// Syncs enabled `[[peers]]` into `lan-mouse`'s `config.toml`, preserving fingerprints.
pub fn cmd_sync_lan_mouse(cfg: &MdsiConfig) -> Result<(), MdsiError> {
    let target = sync_lan_mouse_quiet(cfg)?;
    println!("Synced {}", target.display());
    Ok(())
}
