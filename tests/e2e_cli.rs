use std::path::Path;
use std::process::Command;

use tempfile::tempdir;

fn sandboxed_cmd(bin: &str, base: &Path) -> Command {
    let mut cmd = Command::new(bin);
    cmd.env("HOME", base)
        .env("USERPROFILE", base)
        .env("XDG_CONFIG_HOME", base.join("xdg_config"))
        .env("XDG_RUNTIME_DIR", base.join("xdg_runtime"))
        .env("APPDATA", base.join("appdata"));
    cmd
}

#[test]
fn e2e_init_doctor_and_print_hotkeys() {
    let bin = env!("CARGO_BIN_EXE_mdsi");
    let tmp = tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
    let cfg_path = tmp.path().join("mdsi.toml");

    // 1. init rejects shell metacharacters
    let bad = sandboxed_cmd(bin, tmp.path())
        .args([
            "--config",
            cfg_path.to_str().unwrap_or(""),
            "init",
            "--host",
            "alice@192.0.2.10;id",
        ])
        .output()
        .unwrap_or_else(|e| panic!("run bad init: {e}"));
    assert!(!bad.status.success());

    // 2. doctor fails clearly when no peers are configured
    let empty_doc = sandboxed_cmd(bin, tmp.path())
        .args([
            "--config",
            cfg_path.to_str().unwrap_or(""),
            "doctor",
            "--offline",
            "--json",
        ])
        .output()
        .unwrap_or_else(|e| panic!("run empty doctor: {e}"));
    assert!(!empty_doc.status.success());
    let empty_json: serde_json::Value =
        serde_json::from_slice(&empty_doc.stdout).unwrap_or_else(|e| panic!("json: {e}"));
    assert_eq!(empty_json["overall_status"], "FAIL");

    // 3. init creates a valid multi-peer TOML config without clobbering host config
    let ok_init = sandboxed_cmd(bin, tmp.path())
        .args([
            "--config",
            cfg_path.to_str().unwrap_or(""),
            "init",
            "--host",
            "alice@192.0.2.10",
            "--name",
            "mac-mini",
            "--position",
            "left",
            "--platform",
            "macos",
            "--print-lan-mouse",
        ])
        .output()
        .unwrap_or_else(|e| panic!("run init: {e}"));
    assert!(ok_init.status.success());
    let saved = std::fs::read_to_string(&cfg_path).unwrap_or_else(|e| panic!("read cfg: {e}"));
    assert!(saved.contains("mac-mini"));
    assert!(saved.contains("192.0.2.10"));
    assert!(saved.contains("macos"));

    // 4. sync-lan-mouse writes only into sandboxed XDG_CONFIG_HOME
    let ok_sync = sandboxed_cmd(bin, tmp.path())
        .args([
            "--config",
            cfg_path.to_str().unwrap_or(""),
            "sync-lan-mouse",
        ])
        .output()
        .unwrap_or_else(|e| panic!("run sync-lan-mouse: {e}"));
    assert!(ok_sync.status.success());
    let config_root = if cfg!(windows) {
        "appdata"
    } else {
        "xdg_config"
    };
    let lm_path = tmp
        .path()
        .join(config_root)
        .join("lan-mouse")
        .join("config.toml");
    let lm_saved = std::fs::read_to_string(&lm_path).unwrap_or_else(|e| panic!("read lm: {e}"));
    assert!(lm_saved.contains("192.0.2.10"));

    // 5. install --print-hotkeys outputs snippets for major compositors
    let hk = sandboxed_cmd(bin, tmp.path())
        .args(["install", "--print-hotkeys"])
        .output()
        .unwrap_or_else(|e| panic!("run print-hotkeys: {e}"));
    assert!(hk.status.success());
    let hk_text = String::from_utf8_lossy(&hk.stdout);
    assert!(hk_text.contains("COSMIC"));
    assert!(hk_text.contains("Hyprland"));
    assert!(hk_text.contains("Sway"));

    // 6. init --help advertises --bootstrap-remote
    let help = sandboxed_cmd(bin, tmp.path())
        .args(["init", "--help"])
        .output()
        .unwrap_or_else(|e| panic!("run init --help: {e}"));
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--bootstrap-remote"));
}
