use std::process::Command;

use tempfile::tempdir;

#[test]
fn e2e_init_doctor_and_print_hotkeys() {
    let bin = env!("CARGO_BIN_EXE_dssi");
    let tmp = tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
    let cfg_path = tmp.path().join("dssi.toml");

    // 1. init rejects shell metacharacters
    let bad = Command::new(bin)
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
    let empty_doc = Command::new(bin)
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

    // 3. init creates a valid multi-peer TOML config
    let ok_init = Command::new(bin)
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

    // 4. install --print-hotkeys outputs snippets for major compositors
    let hk = Command::new(bin)
        .args(["install", "--print-hotkeys"])
        .output()
        .unwrap_or_else(|e| panic!("run print-hotkeys: {e}"));
    assert!(hk.status.success());
    let hk_text = String::from_utf8_lossy(&hk.stdout);
    assert!(hk_text.contains("COSMIC"));
    assert!(hk_text.contains("Hyprland"));
    assert!(hk_text.contains("Sway"));

    // 5. init --help advertises --bootstrap-remote
    let help = Command::new(bin)
        .args(["init", "--help"])
        .output()
        .unwrap_or_else(|e| panic!("run init --help: {e}"));
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--bootstrap-remote"));
}
