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
    if general.listen_port == 0 {
        return Err(MdsiError::Config(
            "general.listen_port must be >= 1".to_string(),
        ));
    }
    if let Some(ref host_name) = general.host_name {
        validate_safe_token("general.host_name", host_name)?;
    }
    for ip in &general.host_ips {
        validate_ip_token("general.host_ips", ip)?;
    }

    let mut seen_names = BTreeSet::new();
    let mut occupied = BTreeSet::new();
    occupied.insert((0i32, 0i32));
    for peer in &cfg.peers {
        validate_peer(peer)?;
        if !seen_names.insert(peer.name.clone()) {
            return Err(MdsiError::Config(format!(
                "duplicate peer name '{}'",
                peer.name
            )));
        }
        if peer.enabled {
            if let (Some(x), Some(y)) = (peer.grid_x, peer.grid_y) {
                if !occupied.insert((x, y)) {
                    return Err(MdsiError::Config(format!(
                        "duplicate grid cell ({x}, {y}) for peer '{}'",
                        peer.name
                    )));
                }
            }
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
    for ip in &peer.ips {
        validate_ip_token("peer.ips", ip)?;
    }
    if let Some(id_file) = &peer.ssh_identity_file {
        if id_file.is_empty() || id_file.contains('\0') || id_file.contains('\n') {
            return Err(MdsiError::Config(format!(
                "peer '{}' ssh_identity_file must be a valid single-line path",
                peer.name
            )));
        }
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
    if let Some(x) = peer.grid_x {
        if !(-32..=32).contains(&x) {
            return Err(MdsiError::Config(format!(
                "peer '{}' grid_x must be between -32 and 32",
                peer.name
            )));
        }
    }
    if let Some(y) = peer.grid_y {
        if !(-32..=32).contains(&y) {
            return Err(MdsiError::Config(format!(
                "peer '{}' grid_y must be between -32 and 32",
                peer.name
            )));
        }
    }
    if (peer.grid_x, peer.grid_y) == (Some(0), Some(0)) {
        return Err(MdsiError::Config(format!(
            "peer '{}' cannot occupy (0, 0), which is reserved for the local host",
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

/// Allows IPv4, IPv6 (`:`), and hostnames while rejecting whitespace and shell metacharacters.
pub fn validate_ip_token(field: &str, value: &str) -> Result<(), MdsiError> {
    if value.is_empty() {
        return Err(MdsiError::Config(format!(
            "{field} entry must not be empty"
        )));
    }
    let valid = value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'));
    if !valid {
        return Err(MdsiError::Config(format!(
            "{field} entry '{value}' contains disallowed characters"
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
