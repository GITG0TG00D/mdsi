use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::cli::control::UNIT_NAME;
use crate::domain::env_probe::{render_hotkey_snippets, render_systemd_unit};
use crate::error::MdsiError;

/// Options for `mdsi install`.
#[derive(Debug, Clone, Copy, Default)]
pub struct InstallOptions {
    pub autostart: bool,
    pub print_hotkeys: bool,
}

fn unit_file_path() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg)
                .join("systemd")
                .join("user")
                .join(UNIT_NAME);
        }
    }
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".config")
        .join("systemd")
        .join("user")
        .join(UNIT_NAME)
}

/// Installs `~/.config/systemd/user/mdsi.service` and optionally prints hotkey snippets.
pub fn cmd_install(opts: InstallOptions) -> Result<(), MdsiError> {
    let exe = env::current_exe()?;
    if opts.print_hotkeys {
        print!("{}", render_hotkey_snippets(&exe));
        return Ok(());
    }
    let unit_path = unit_file_path();
    if let Some(parent) = unit_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&unit_path, render_systemd_unit(&exe))?;
    let _ = Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if opts.autostart {
        let _ = Command::new("systemctl")
            .args(["--user", "enable", UNIT_NAME])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    println!("Installed {}", unit_path.display());
    println!("\n{}", render_hotkey_snippets(&exe));
    Ok(())
}

/// Stops, disables, and removes `~/.config/systemd/user/mdsi.service`.
pub fn cmd_uninstall() -> Result<(), MdsiError> {
    let _ = Command::new("systemctl")
        .args(["--user", "disable", "--now", UNIT_NAME])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let unit_path = unit_file_path();
    if unit_path.exists() {
        fs::remove_file(&unit_path)?;
    }
    let _ = Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    println!("Removed {}", unit_path.display());
    Ok(())
}
