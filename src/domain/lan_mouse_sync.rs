use std::env;
use std::path::PathBuf;

use toml::value::{Array, Table, Value};

use crate::config::MdsiConfig;
use crate::error::MdsiError;

/// Returns the default `lan-mouse` `config.toml` path for the current OS.
pub fn default_lan_mouse_config_path() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(appdata) = env::var("APPDATA") {
            return PathBuf::from(appdata).join("lan-mouse").join("config.toml");
        }
    }
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("lan-mouse").join("config.toml");
        }
    }
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".config")
        .join("lan-mouse")
        .join("config.toml")
}

/// Merges enabled `[[peers]]` into `lan-mouse`'s `config.toml`, preserving `[authorized_fingerprints]`.
pub fn merge_lan_mouse_config(
    existing_toml: Option<&str>,
    cfg: &MdsiConfig,
) -> Result<String, MdsiError> {
    let mut table: Table = match existing_toml {
        Some(raw) if !raw.trim().is_empty() => toml::from_str::<Table>(raw)
            .map_err(|e| MdsiError::Config(format!("invalid lan-mouse config.toml: {e}")))?,
        _ => Table::new(),
    };

    table.insert(
        "port".to_string(),
        Value::Integer(i64::from(cfg.general.listen_port)),
    );
    if !cfg.general.release_bind.is_empty() {
        let bind_arr: Array = cfg
            .general
            .release_bind
            .iter()
            .map(|k| Value::String(k.clone()))
            .collect();
        table.insert("release_bind".to_string(), Value::Array(bind_arr));
    }

    let mut clients: Array = Vec::new();
    for peer in cfg.peers.iter().filter(|p| p.enabled) {
        let mut entry = Table::new();
        entry.insert("hostname".to_string(), Value::String(peer.host.clone()));
        let ips: Array = peer
            .effective_ips()
            .into_iter()
            .map(Value::String)
            .collect();
        entry.insert("ips".to_string(), Value::Array(ips));
        entry.insert(
            "port".to_string(),
            Value::Integer(i64::from(peer.lan_mouse_port)),
        );
        entry.insert(
            "position".to_string(),
            Value::String(peer.position.as_str().to_string()),
        );
        entry.insert(
            "activate_on_startup".to_string(),
            Value::Boolean(peer.activate_on_startup),
        );
        if let Some(hook) = &peer.enter_hook {
            entry.insert("enter_hook".to_string(), Value::String(hook.clone()));
        }
        clients.push(Value::Table(entry));
    }
    table.insert("clients".to_string(), Value::Array(clients));

    toml::to_string_pretty(&table).map_err(|e| MdsiError::Config(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{PeerConfig, PeerPlatform, ScreenPosition};

    #[test]
    fn merges_clients_and_preserves_fingerprints() {
        let existing = r#"
[authorized_fingerprints]
"aa:bb:cc" = "trusted-peer"
"#;
        let cfg = MdsiConfig {
            peers: vec![PeerConfig {
                name: "win-pc".to_string(),
                host: "192.0.2.30".to_string(),
                user: Some("dev".to_string()),
                ssh_port: 22,
                lan_mouse_port: 4242,
                position: ScreenPosition::Left,
                platform: PeerPlatform::Windows,
                enabled: true,
                ips: vec!["192.0.2.30".to_string(), "100.64.0.10".to_string()],
                ssh_identity_file: None,
                clipboard_enabled: true,
                manage_remote_service: true,
                activate_on_startup: true,
                enter_hook: None,
                grid_x: None,
                grid_y: None,
            }],
            ..Default::default()
        };
        let merged = merge_lan_mouse_config(Some(existing), &cfg)
            .unwrap_or_else(|e| panic!("merge failed: {e}"));
        assert!(merged.contains("trusted-peer"));
        assert!(merged.contains("192.0.2.30"));
        assert!(merged.contains("100.64.0.10"));
        assert!(merged.contains("position = \"left\""));
    }
}
