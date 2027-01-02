use std::env;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::config::PeerConfig;
use crate::error::MdsiError;

/// Active local display session detected dynamically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplaySession {
    Wayland { socket: String },
    X11 { display: String },
    MacosNative,
    WindowsNative,
    Headless,
}

impl DisplaySession {
    /// Returns the full Wayland Unix socket path if this session is Wayland.
    pub fn wayland_socket_path(&self, runtime_dir: &Path) -> Option<PathBuf> {
        match self {
            DisplaySession::Wayland { socket } => Some(runtime_dir.join(socket)),
            _ => None,
        }
    }
}

/// Returns true when the active desktop environment is COSMIC.
pub fn is_cosmic_desktop(xdg_current_desktop: Option<&str>, desktop_session: Option<&str>) -> bool {
    let matches = |val: Option<&str>| {
        val.is_some_and(|s| s.to_ascii_lowercase().contains("cosmic"))
    };
    matches(xdg_current_desktop) || matches(desktop_session)
}

/// Parses the effective numeric UID from `/proc/self/status`.
pub fn parse_uid_from_proc_status(raw: &str) -> Option<u32> {
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            let first = rest.split_whitespace().next()?;
            return first.parse::<u32>().ok();
        }
    }
    None
}

/// Returns the current user's numeric UID without `unsafe`.
pub fn current_uid() -> u32 {
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| parse_uid_from_proc_status(&s))
        .unwrap_or(1000)
}

/// Resolves the base XDG runtime directory (falling back to temp dir on macOS/Windows).
pub fn resolve_runtime_dir(xdg_env: Option<&str>, uid: u32) -> PathBuf {
    if let Some(dir) = xdg_env {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir.trim());
        }
    }
    let linux_dir = PathBuf::from(format!("/run/user/{uid}"));
    if cfg!(target_os = "linux") || linux_dir.exists() {
        return linux_dir;
    }
    env::temp_dir().join(format!("mdsi-runtime-{uid}"))
}

/// Ensures `$XDG_RUNTIME_DIR/mdsi` exists (`0700` on Unix) and returns its path.
pub fn ensure_state_dir() -> Result<PathBuf, MdsiError> {
    let xdg = env::var("XDG_RUNTIME_DIR").ok();
    let dir = resolve_runtime_dir(xdg.as_deref(), current_uid()).join("mdsi");
    fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    Ok(dir)
}

/// Detects active Wayland socket (ignoring `.lock` files), falling back to X11 `DISPLAY`.
pub fn detect_display_session(
    runtime_dir: &Path,
    wayland_env: Option<&str>,
    x11_env: Option<&str>,
) -> DisplaySession {
    if let Some(candidate) = wayland_env {
        let trimmed = candidate.trim();
        if !trimmed.is_empty() && !trimmed.contains('/') && runtime_dir.join(trimmed).exists() {
            return DisplaySession::Wayland {
                socket: trimmed.to_string(),
            };
        }
    }

    let mut sockets: Vec<String> = Vec::new();
    if let Ok(entries) = fs::read_dir(runtime_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("wayland-") && !name.ends_with(".lock") {
                sockets.push(name);
            }
        }
    }
    sockets.sort();
    if let Some(first) = sockets.into_iter().next() {
        return DisplaySession::Wayland { socket: first };
    }

    if let Some(disp) = x11_env {
        let trimmed = disp.trim();
        if !trimmed.is_empty() {
            return DisplaySession::X11 {
                display: trimmed.to_string(),
            };
        }
    }

    if cfg!(target_os = "macos") {
        return DisplaySession::MacosNative;
    }
    if cfg!(target_os = "windows") {
        return DisplaySession::WindowsNative;
    }
    DisplaySession::Headless
}

/// Collects candidate binary search directories from `PATH` and `$HOME/.local/bin`.
pub fn default_search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(path_var) = env::var("PATH") {
        for part in env::split_paths(&path_var) {
            dirs.push(part);
        }
    }
    if let Ok(home) = env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".local").join("bin"));
    }
    dirs
}

/// Resolves an explicit path or bare executable name across `dirs`.
pub fn resolve_binary_in_dirs(name_or_path: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let candidate = Path::new(name_or_path);
    if candidate.is_absolute() || name_or_path.contains('/') {
        return candidate.exists().then(|| candidate.to_path_buf());
    }
    dirs.iter()
        .map(|d| d.join(name_or_path))
        .find(|p| p.exists())
}

/// Renders the local Linux `systemd --user` unit file for `mdsi.service`.
pub fn render_systemd_unit(mdsi_exe: &Path) -> String {
    format!(
        "[Unit]\n\
         Description=MDSI — Multi Desktop, Single Input KVM & Clipboard Controller\n\
         After=graphical-session.target\n\
         PartOf=graphical-session.target\n\n\
         [Service]\n\
         Type=simple\n\
         ExecStart={} daemon\n\
         Restart=on-failure\n\
         RestartSec=2\n\
         PassEnvironment=DISPLAY WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_RUNTIME_DIR\n\n\
         [Install]\n\
         WantedBy=graphical-session.target\n",
        mdsi_exe.display()
    )
}

/// Renders a user-level remote Linux `lan-mouse.service` unit (disabled at boot by default).
pub fn render_remote_linux_lan_mouse_unit() -> &'static str {
    "[Unit]\n\
     Description=Lan Mouse — Software KVM Client (managed by MDSI)\n\
     After=graphical-session.target\n\
     PartOf=graphical-session.target\n\n\
     [Service]\n\
     Type=simple\n\
     Environment=\"PATH=%h/.local/bin:/usr/local/bin:/usr/bin:/bin\"\n\
     ExecStart=/bin/sh -lc 'D=\"${XDG_RUNTIME_DIR:-/run/user/$(id -u)}\"; \
     W=$(ls \"$D\"/wayland-* 2>/dev/null | grep -v \"\\.lock$\" | sort | head -n1); \
     [ -n \"$W\" ] && export WAYLAND_DISPLAY=\"$(basename \"$W\")\"; \
     export XDG_RUNTIME_DIR=\"$D\"; exec lan-mouse daemon'\n\
     Restart=on-failure\n\
     RestartSec=3\n\n\
     [Install]\n\
     WantedBy=graphical-session.target\n"
}

/// Renders a macOS `LaunchAgent` plist (`~/Library/LaunchAgents/io.mdsi.lan-mouse.plist`).
pub fn render_macos_launch_agent(lan_mouse_bin: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n\
         <key>Label</key><string>io.mdsi.lan-mouse</string>\n\
         <key>ProgramArguments</key><array>\n\
         <string>{lan_mouse_bin}</string><string>daemon</string>\n\
         </array>\n\
         <key>RunAtLoad</key><false/>\n\
         <key>KeepAlive</key><false/>\n\
         </dict></plist>\n"
    )
}

/// Renders a macOS controller `LaunchAgent` plist (`~/Library/LaunchAgents/io.mdsi.controller.plist`).
pub fn render_macos_controller_plist(mdsi_exe: &Path, autostart: bool) -> String {
    let run_at_load = if autostart { "<true/>" } else { "<false/>" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n\
         <key>Label</key><string>io.mdsi.controller</string>\n\
         <key>ProgramArguments</key><array>\n\
         <string>{}</string><string>daemon</string>\n\
         </array>\n\
         <key>RunAtLoad</key>{run_at_load}\n\
         <key>KeepAlive</key><false/>\n\
         </dict></plist>\n",
        mdsi_exe.display()
    )
}

/// Renders `[[clients]]` entries compatible with `lan-mouse` `config.toml`.
pub fn render_lan_mouse_clients_toml(peers: &[PeerConfig]) -> String {
    let mut out = String::new();
    for peer in peers.iter().filter(|p| p.enabled) {
        out.push_str(&format!(
            "[[clients]]\nhostname = \"{}\"\nips = [\"{}\"]\nport = {}\nposition = \"{}\"\nactivate_on_startup = true\n\n",
            peer.host,
            peer.host,
            peer.lan_mouse_port,
            peer.position.as_str()
        ));
    }
    out
}

/// Renders ready-to-paste toggle hotkey snippets for popular Linux desktops.
pub fn render_hotkey_snippets(mdsi_exe: &Path) -> String {
    let cmd = format!("{} toggle", mdsi_exe.display());
    format!(
        "# COSMIC (~/.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom)\n\
         (modifiers: [Super, Shift], key: \"k\"): Spawn(\"{cmd}\"),\n\n\
         # Hyprland (~/.config/hypr/hyprland.conf)\n\
         bind = SUPER SHIFT, K, exec, {cmd}\n\n\
         # Sway (~/.config/sway/config)\n\
         bindsym $mod+Shift+k exec {cmd}\n\n\
         # KDE Plasma / GNOME Settings\n\
         # Add a custom shortcut bound to Super+Shift+K running: {cmd}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_uid_and_detects_wayland_before_x11() {
        assert_eq!(
            parse_uid_from_proc_status("Name:\tmdsi\nUid:\t1002\t1002\t1002\t1002\n"),
            Some(1002)
        );
        let tmp = tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let _ = fs::write(tmp.path().join("wayland-0.lock"), b"");
        let _ = fs::write(tmp.path().join("wayland-1"), b"");
        assert_eq!(
            detect_display_session(tmp.path(), None, Some(":0")),
            DisplaySession::Wayland {
                socket: "wayland-1".to_string()
            }
        );
    }

    #[test]
    fn falls_back_to_x11_then_headless() {
        let tmp = tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
        assert_eq!(
            detect_display_session(tmp.path(), None, Some(":0")),
            DisplaySession::X11 {
                display: ":0".to_string()
            }
        );
        let expected = if cfg!(target_os = "macos") {
            DisplaySession::MacosNative
        } else if cfg!(target_os = "windows") {
            DisplaySession::WindowsNative
        } else {
            DisplaySession::Headless
        };
        assert_eq!(detect_display_session(tmp.path(), None, None), expected);
    }

    #[test]
    fn renders_remote_linux_and_macos_units() {
        let linux_unit = render_remote_linux_lan_mouse_unit();
        assert!(linux_unit.contains("exec lan-mouse daemon"));
        assert!(linux_unit.contains("WAYLAND_DISPLAY"));

        let mac_plist = render_macos_launch_agent("/opt/homebrew/bin/lan-mouse");
        assert!(mac_plist.contains("io.mdsi.lan-mouse"));
        assert!(mac_plist.contains("<false/>"));

        let ctrl_plist = render_macos_controller_plist(Path::new("/usr/local/bin/mdsi"), false);
        assert!(ctrl_plist.contains("io.mdsi.controller"));
        assert!(ctrl_plist.contains("<false/>"));
        let ctrl_auto = render_macos_controller_plist(Path::new("/usr/local/bin/mdsi"), true);
        assert!(ctrl_auto.contains("<true/>"));
    }

    #[test]
    fn detects_cosmic_desktop_and_wayland_socket_path() {
        assert!(is_cosmic_desktop(Some("COSMIC"), None));
        assert!(is_cosmic_desktop(Some("pop:COSMIC"), None));
        assert!(is_cosmic_desktop(None, Some("cosmic")));
        assert!(!is_cosmic_desktop(Some("GNOME"), Some("ubuntu")));
        assert!(!is_cosmic_desktop(None, None));

        let wl = DisplaySession::Wayland {
            socket: "wayland-1".to_string(),
        };
        assert_eq!(
            wl.wayland_socket_path(Path::new("/run/user/1000")),
            Some(PathBuf::from("/run/user/1000/wayland-1"))
        );
        assert_eq!(
            DisplaySession::X11 {
                display: ":0".to_string()
            }
            .wayland_socket_path(Path::new("/run/user/1000")),
            None
        );
    }
}
