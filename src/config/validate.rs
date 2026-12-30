use std::collections::BTreeSet;

use crate::config::schema::{MdsiConfig, PeerConfig, MAX_ALLOWED_CLIPBOARD_BYTES};
use crate::error::MdsiError;

/// Validates shell-safety, uniqueness, and numeric bounds across the entire config.
pub fn validate_config(cfg: &MdsiConfig) -> Result<(), MdsiError> {
    let general = &cfg.general;
    if general.ssh_connect_timeout_secs == 0 || general.ssh_connect_timeout_secs > 30 {
        return Err(MdsiError::Config(
            "general.ssh_connect_timeout_secs must be between 1 and 30".to_string(),
        ));
    }
    if general.max_clipboard_bytes == 0 || general.max_clipboard_bytes > MAX_ALLOWED_CLIPBOARD_BYTES
    {
        return Err(MdsiError::Config(format!(
            "general.max_clipboard_bytes must be between 1 and {MAX_ALLOWED_CLIPBOARD_BYTES}"
        )));
    }

    let mut seen_names = BTreeSet::new();
    for peer in &cfg.peers {
        validate_peer(peer)?;
        if !seen_names.insert(peer.name.clone()) {
            return Err(MdsiError::Config(format!(
                "duplicate peer name '{}'",
                peer.name
            )));
        }
    }
    Ok(())
}

/// Validates a single peer entry.
pub fn validate_peer(peer: &PeerConfig) -> Result<(), MdsiError> {
    validate_safe_token("peer.name", &peer.name)?;
    validate_safe_token("peer.host", &peer.host)?;
    if let Some(user) = &peer.user {
        validate_safe_token("peer.user", user)?;
    }
    if peer.ssh_port == 0 {
        return Err(MdsiError::Config(format!(
            "peer '{}' ssh_port must be >= 1",
            peer.name
        )));
    }
    if peer.lan_mouse_port == 0 {
        return Err(MdsiError::Config(format!(
            "peer '{}' lan_mouse_port must be >= 1",
            peer.name
        )));
    }
    Ok(())
}

/// Rejects empty tokens or any character outside `[A-Za-z0-9._-]`.
pub fn validate_safe_token(field: &str, value: &str) -> Result<(), MdsiError> {
    if value.is_empty() {
        return Err(MdsiError::Config(format!("{field} must not be empty")));
    }
    let valid = value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !valid {
        return Err(MdsiError::Config(format!(
            "{field} contains disallowed characters; only [A-Za-z0-9._-] permitted"
        )));
    }
    Ok(())
}

/// Returns enabled peers or fails closed with an onboarding hint.
pub fn require_enabled_peers(cfg: &MdsiConfig) -> Result<Vec<&PeerConfig>, MdsiError> {
    let enabled: Vec<&PeerConfig> = cfg.peers.iter().filter(|p| p.enabled).collect();
    if enabled.is_empty() {
        return Err(MdsiError::Config(
            "no enabled peers configured. HOW TO FIX: Run 'mdsi init --host user@host'".to_string(),
        ));
    }
    Ok(enabled)
}
