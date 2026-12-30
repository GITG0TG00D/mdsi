use std::env;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::domain::env_probe::{default_search_dirs, resolve_binary_in_dirs};

/// Controls how `mdsi ui` opens its local interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLaunchMode {
    AppWindow,
    BrowserTab,
    NoOpen,
}

/// Options for starting the ephemeral loopback setup UI.
#[derive(Debug, Clone, Copy)]
pub struct UiOptions {
    pub port: Option<u16>,
    pub launch_mode: UiLaunchMode,
}

const LINUX_FALLBACK_BROWSERS: &[&str] = &[
    "brave-browser",
    "brave",
    "google-chrome-stable",
    "google-chrome",
    "chromium",
    "chromium-browser",
    "microsoft-edge-stable",
    "microsoft-edge",
    "vivaldi-stable",
    "vivaldi",
];

const MACOS_APP_BUNDLES: &[&str] = &[
    "Brave Browser.app/Contents/MacOS/Brave Browser",
    "Google Chrome.app/Contents/MacOS/Google Chrome",
    "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "Chromium.app/Contents/MacOS/Chromium",
    "Vivaldi.app/Contents/MacOS/Vivaldi",
];

const WINDOWS_APP_PATHS: &[&str] = &[
    r"BraveSoftware\Brave-Browser\Application\brave.exe",
    r"Google\Chrome\Application\chrome.exe",
    r"Microsoft\Edge\Application\msedge.exe",
];

/// Maps a Linux `.desktop` ID to matching Chromium-family binary names supporting `--app=`.
pub fn chromium_candidates_for_desktop_id(desktop_id: &str) -> &'static [&'static str] {
    let lower = desktop_id.trim().to_ascii_lowercase();
    if lower.starts_with("brave") {
        &["brave-browser", "brave"]
    } else if lower.starts_with("google-chrome") {
        &["google-chrome-stable", "google-chrome"]
    } else if lower.starts_with("chromium") {
        &["chromium", "chromium-browser"]
    } else if lower.starts_with("microsoft-edge") {
        &["microsoft-edge-stable", "microsoft-edge"]
    } else if lower.starts_with("vivaldi") {
        &["vivaldi-stable", "vivaldi"]
    } else {
        &[]
    }
}

fn find_linux_app_browser() -> Option<PathBuf> {
    let dirs = default_search_dirs();
    if let Ok(out) = Command::new("xdg-settings")
        .args(["get", "default-web-browser"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        if out.status.success() {
            let id = String::from_utf8_lossy(&out.stdout);
            for bin in chromium_candidates_for_desktop_id(&id) {
                if let Some(path) = resolve_binary_in_dirs(bin, &dirs) {
                    return Some(path);
                }
            }
        }
    }
    for bin in LINUX_FALLBACK_BROWSERS {
        if let Some(path) = resolve_binary_in_dirs(bin, &dirs) {
            return Some(path);
        }
    }
    None
}

fn find_macos_app_browser() -> Option<PathBuf> {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Ok(home) = env::var("HOME") {
        roots.push(PathBuf::from(home).join("Applications"));
    }
    for root in roots {
        for rel in MACOS_APP_BUNDLES {
            let p = root.join(rel);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

fn find_windows_app_browser() -> Option<PathBuf> {
    for var in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
        if let Ok(base) = env::var(var) {
            for rel in WINDOWS_APP_PATHS {
                let p = PathBuf::from(&base).join(rel);
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    let dirs = default_search_dirs();
    for bin in ["brave.exe", "chrome.exe", "msedge.exe"] {
        if let Some(path) = resolve_binary_in_dirs(bin, &dirs) {
            return Some(path);
        }
    }
    None
}

fn open_browser_tab(url: &str) {
    let res = if cfg!(target_os = "macos") {
        Command::new("open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    } else if cfg!(target_os = "windows") {
        Command::new("cmd")
            .args(["/c", "start", "", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    } else {
        Command::new("xdg-open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    let _ = res;
}

/// Opens `url` in a standalone chromeless app window (`--app=<url>`), falling back to a browser tab.
pub fn launch_ui(url: &str, mode: UiLaunchMode) {
    match mode {
        UiLaunchMode::NoOpen => {}
        UiLaunchMode::BrowserTab => open_browser_tab(url),
        UiLaunchMode::AppWindow => {
            let browser = if cfg!(target_os = "macos") {
                find_macos_app_browser()
            } else if cfg!(target_os = "windows") {
                find_windows_app_browser()
            } else {
                find_linux_app_browser()
            };
            if let Some(bin) = browser {
                let spawned = Command::new(bin)
                    .arg(format!("--app={url}"))
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                if spawned.is_ok() {
                    return;
                }
            }
            open_browser_tab(url);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_chromium_desktop_ids_and_rejects_firefox() {
        assert_eq!(
            chromium_candidates_for_desktop_id("brave-browser.desktop"),
            &["brave-browser", "brave"]
        );
        assert!(chromium_candidates_for_desktop_id("firefox.desktop").is_empty());
    }
}
