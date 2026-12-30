use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::cli::control::UNIT_NAME;
use crate::domain::env_probe::{
    render_hotkey_snippets, render_macos_controller_plist, render_systemd_unit,
};
use crate::error::MdsiError;

pub const MACOS_LABEL: &str = "io.mdsi.controller";
pub const WINDOWS_TASK: &str = "MDSI-Controller";

/// Options for `mdsi install`.
#[derive(Debug, Clone, Copy, Default)]
pub struct InstallOptions {
    pub autostart: bool,
    pub print_hotkeys: bool,
    pub desktop_entry: bool,
}

/// Returns the platform-appropriate path for the optional "MDSI Setup" launcher.
pub fn desktop_entry_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
        return PathBuf::from(home)
            .join("Applications")
            .join("MDSI Setup.command");
    }
    if cfg!(target_os = "windows") {
        let appdata = env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
        return PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("MDSI Setup.cmd");
    }
    let data_home = env::var("XDG_DATA_HOME").ok().filter(|s| !s.is_empty());
    let base = data_home.map(PathBuf::from).unwrap_or_else(|| {
        let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home).join(".local").join("share")
    });
    base.join("applications").join("mdsi-setup.desktop")
}

/// Installs an optional OS application-menu launcher opening `mdsi ui`.
pub fn install_desktop_entry(exe: &std::path::Path) -> Result<PathBuf, MdsiError> {
    let path = desktop_entry_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let content = if cfg!(target_os = "macos") {
        format!("#!/bin/sh\nexec \"{}\" ui\n", exe.display())
    } else if cfg!(target_os = "windows") {
        format!("@echo off\r\nstart \"\" \"{}\" ui\r\n", exe.display())
    } else {
        format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=MDSI Setup\n\
             Comment=Visual multi-desktop KVM & clipboard layout configurator (0 MiB when closed)\n\
             Exec={} ui\n\
             Icon=preferences-desktop-display\n\
             Terminal=false\n\
             Categories=Settings;HardwareSettings;Utility;\n",
            exe.display()
        )
    };
    fs::write(&path, content)?;
    #[cfg(unix)]
    if cfg!(target_os = "macos") {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o755));
    }
    Ok(path)
}

/// Removes the optional "MDSI Setup" application-menu launcher if present.
pub fn remove_desktop_entry() {
    let path = desktop_entry_path();
    if path.exists() {
        let _ = fs::remove_file(path);
    }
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

/// Returns `~/Library/LaunchAgents/io.mdsi.controller.plist`.
pub fn macos_plist_path() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{MACOS_LABEL}.plist"))
}

fn install_macos(exe: &std::path::Path, autostart: bool) -> Result<(), MdsiError> {
    let plist = macos_plist_path();
    if let Some(parent) = plist.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&plist, render_macos_controller_plist(exe, autostart))?;
    let _ = Command::new("launchctl")
        .arg("unload")
        .arg(&plist)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = Command::new("launchctl")
        .arg("load")
        .arg(&plist)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    println!("Installed {}", plist.display());
    Ok(())
}

fn install_windows(exe: &std::path::Path, autostart: bool) -> Result<(), MdsiError> {
    let tr = format!("\"{}\" daemon", exe.display());
    let mut cmd = Command::new("schtasks");
    cmd.args(["/Create", "/F", "/TN", WINDOWS_TASK]);
    if autostart {
        cmd.args(["/SC", "ONLOGON"]);
    } else {
        cmd.args(["/SC", "ONCE", "/ST", "00:00"]);
    }
    let ok = cmd
        .args(["/TR", &tr])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        return Err(MdsiError::Command(format!(
            "failed to create scheduled task {WINDOWS_TASK}"
        )));
    }
    println!("Installed scheduled task {WINDOWS_TASK}");
    Ok(())
}

/// Installs the native local controller service (`systemd --user`, `launchctl`, or `schtasks`).
pub fn cmd_install(opts: InstallOptions) -> Result<(), MdsiError> {
    let exe = env::current_exe()?;
    if opts.print_hotkeys {
        print!("{}", render_hotkey_snippets(&exe));
        return Ok(());
    }
    if opts.desktop_entry {
        let path = install_desktop_entry(&exe)?;
        println!("Installed desktop launcher {}", path.display());
        return Ok(());
    }
    if cfg!(target_os = "macos") {
        return install_macos(&exe, opts.autostart);
    }
    if cfg!(target_os = "windows") {
        return install_windows(&exe, opts.autostart);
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

/// Stops, disables, and removes the native local controller service.
pub fn cmd_uninstall() -> Result<(), MdsiError> {
    remove_desktop_entry();
    if cfg!(target_os = "macos") {
        let plist = macos_plist_path();
        let _ = Command::new("launchctl")
            .args(["stop", MACOS_LABEL])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = Command::new("launchctl")
            .arg("unload")
            .arg(&plist)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if plist.exists() {
            fs::remove_file(&plist)?;
        }
        println!("Removed {}", plist.display());
        return Ok(());
    }
    if cfg!(target_os = "windows") {
        let _ = Command::new("schtasks")
            .args(["/Delete", "/F", "/TN", WINDOWS_TASK])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        println!("Removed scheduled task {WINDOWS_TASK}");
        return Ok(());
    }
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
