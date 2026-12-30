pub mod schema;
pub mod validate;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub use schema::{
    GeneralConfig, MdsiConfig, PeerConfig, PeerPlatform, ScreenPosition, DEFAULT_EDGE_DEBOUNCE_MS,
    DEFAULT_LAN_MOUSE_PORT, DEFAULT_MAX_CLIPBOARD_BYTES, DEFAULT_SSH_CONNECT_TIMEOUT_SECS,
    DEFAULT_SSH_PORT, MAX_ALLOWED_CLIPBOARD_BYTES,
};
pub use validate::{
    require_enabled_peers, validate_config, validate_ip_token, validate_peer, validate_safe_token,
};

use crate::error::MdsiError;

/// Returns the default config file path (`$XDG_CONFIG_HOME/mdsi/config.toml`).
pub fn default_config_path() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("mdsi").join("config.toml");
        }
    }
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".config")
        .join("mdsi")
        .join("config.toml")
}

/// Loads `MdsiConfig` from an optional TOML path, applies `MDSI_*` env overrides, and validates.
pub fn load_config(path: Option<&Path>) -> Result<MdsiConfig, MdsiError> {
    let target = path
        .map(Path::to_path_buf)
        .unwrap_or_else(default_config_path);
    let parsed = if target.exists() {
        let raw = fs::read_to_string(&target)?;
        toml::from_str::<MdsiConfig>(&raw).map_err(|e| MdsiError::Config(e.to_string()))?
    } else {
        MdsiConfig::default()
    };
    let cfg = apply_env_overrides(parsed);
    validate_config(&cfg)?;
    Ok(cfg)
}

/// Saves a validated `MdsiConfig` to disk as pretty TOML.
pub fn save_config(path: &Path, cfg: &MdsiConfig) -> Result<(), MdsiError> {
    validate_config(cfg)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let raw = toml::to_string_pretty(cfg).map_err(|e| MdsiError::Config(e.to_string()))?;
    fs::write(path, raw)?;
    Ok(())
}

fn apply_env_overrides(mut cfg: MdsiConfig) -> MdsiConfig {
    if let Ok(v) = env::var("MDSI_SSH_TIMEOUT_SECS") {
        if let Ok(parsed) = v.parse::<u64>() {
            cfg.general.ssh_connect_timeout_secs = parsed;
        }
    }
    if let Ok(v) = env::var("MDSI_MAX_CLIPBOARD_BYTES") {
        if let Ok(parsed) = v.parse::<usize>() {
            cfg.general.max_clipboard_bytes = parsed;
        }
    }
    if let Ok(v) = env::var("MDSI_NOTIFY") {
        if let Ok(parsed) = v.parse::<bool>() {
            cfg.general.notify = parsed;
        }
    }
    cfg
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_peer(name: &str, host: &str) -> PeerConfig {
        PeerConfig {
            name: name.to_string(),
            host: host.to_string(),
            user: Some("alice".to_string()),
            ssh_port: DEFAULT_SSH_PORT,
            lan_mouse_port: DEFAULT_LAN_MOUSE_PORT,
            position: ScreenPosition::Right,
            platform: PeerPlatform::Auto,
            enabled: true,
            ips: Vec::new(),
            ssh_identity_file: None,
            clipboard_enabled: true,
            manage_remote_service: true,
            activate_on_startup: true,
            enter_hook: None,
            grid_x: None,
            grid_y: None,
        }
    }

    #[test]
    fn validates_multi_peer_config_and_rejects_duplicates() {
        let ok = MdsiConfig {
            general: GeneralConfig::default(),
            peers: vec![
                sample_peer("linux-box", "192.0.2.10"),
                sample_peer("mac-mini", "192.0.2.20"),
            ],
        };
        assert!(validate_config(&ok).is_ok());

        let dup = MdsiConfig {
            general: GeneralConfig::default(),
            peers: vec![
                sample_peer("same", "192.0.2.10"),
                sample_peer("same", "192.0.2.20"),
            ],
        };
        assert!(validate_config(&dup).is_err());
    }

    #[test]
    fn rejects_shell_metacharacters_and_zero_ports() {
        let bad = sample_peer("dev", "192.0.2.10;id");
        assert!(validate_peer(&bad).is_err());

        let mut bad_port = sample_peer("dev", "192.0.2.10");
        bad_port.ssh_port = 0;
        assert!(validate_peer(&bad_port).is_err());
    }
}
