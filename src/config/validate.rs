use std::collections::BTreeSet;

use crate::config::schema::{DssiConfig, PeerConfig, MAX_ALLOWED_CLIPBOARD_BYTES};
use crate::error::DssiError;

/// Validates shell-safety, uniqueness, and numeric bounds across the entire config.
pub fn validate_config(cfg: &DssiConfig) -> Result<(), DssiError> {
    let general = &cfg.general;
    if general.ssh_connect_timeout_secs == 0 || general.ssh_connect_timeout_secs > 30 {
        return Err(DssiError::Config(
            "general.ssh_connect_timeout_secs must be between 1 and 30".to_string(),
        ));
    }
    if general.max_clipboard_bytes == 0 || general.max_clipboard_bytes > MAX_ALLOWED_CLIPBOARD_BYTES
    {
        return Err(DssiError::Config(format!(
            "general.max_clipboard_bytes must be between 1 and {MAX_ALLOWED_CLIPBOARD_BYTES}"
        )));
    }

    let mut seen_names = BTreeSet::new();
    for peer in &cfg.peers {
        validate_peer(peer)?;
        if !seen_names.insert(peer.name.clone()) {
            return Err(DssiError::Config(format!(
                "duplicate peer name '{}'",
                peer.name
            )));
        }
    }
    Ok(())
}

/// Validates a single peer entry.
pub fn validate_peer(peer: &PeerConfig) -> Result<(), DssiError> {
    validate_safe_token("peer.name", &peer.name)?;
    validate_safe_token("peer.host", &peer.host)?;
    if let Some(user) = &peer.user {
        validate_safe_token("peer.user", user)?;
    }
    if peer.ssh_port == 0 {
        return Err(DssiError::Config(format!(
            "peer '{}' ssh_port must be >= 1",
            peer.name
        )));
    }
    if peer.lan_mouse_port == 0 {
        return Err(DssiError::Config(format!(
            "peer '{}' lan_mouse_port must be >= 1",
            peer.name
        )));
    }
    Ok(())
}

/// Rejects empty tokens or any character outside `[A-Za-z0-9._-]`.
pub fn validate_safe_token(field: &str, value: &str) -> Result<(), DssiError> {
    if value.is_empty() {
        return Err(DssiError::Config(format!("{field} must not be empty")));
    }
    let valid = value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !valid {
        return Err(DssiError::Config(format!(
            "{field} contains disallowed characters; only [A-Za-z0-9._-] permitted"
        )));
    }
    Ok(())
}

/// Returns enabled peers or fails closed with an onboarding hint.
pub fn require_enabled_peers(cfg: &DssiConfig) -> Result<Vec<&PeerConfig>, DssiError> {
    let enabled: Vec<&PeerConfig> = cfg.peers.iter().filter(|p| p.enabled).collect();
    if enabled.is_empty() {
        return Err(DssiError::Config(
            "no enabled peers configured. HOW TO FIX: Run 'dssi init --host user@host'".to_string(),
        ));
    }
    Ok(enabled)
}
