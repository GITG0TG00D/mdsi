use std::process::{Command, Stdio};

use crate::domain::env_probe::{default_search_dirs, resolve_binary_in_dirs};

/// Sends a best-effort desktop notification via `notify-send`, `gdbus`, or `osascript`.
pub fn send_notification(enabled: bool, summary: &str, body: &str) {
    if !enabled {
        return;
    }
    let dirs = default_search_dirs();
    if let Some(bin) = resolve_binary_in_dirs("notify-send", &dirs) {
        let _ = Command::new(bin)
            .args(["-a", "dssi", "-t", "2500", summary, body])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        return;
    }
    if let Some(bin) = resolve_binary_in_dirs("gdbus", &dirs) {
        let _ = Command::new(bin)
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.Notifications",
                "--object-path",
                "/org/freedesktop/Notifications",
                "--method",
                "org.freedesktop.Notifications.Notify",
                "dssi",
                "0",
                "input-mouse",
                summary,
                body,
                "[]",
                "{}",
                "2500",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        return;
    }
    if let Some(bin) = resolve_binary_in_dirs("osascript", &dirs) {
        let script = format!("display notification \"{body}\" with title \"{summary}\"");
        let _ = Command::new(bin)
            .args(["-e", &script])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}
