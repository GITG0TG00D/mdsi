use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::cli::control::{cmd_off, cmd_on, cmd_toggle};
use crate::cli::doctor::{cmd_doctor, DoctorOptions};
use crate::cli::install::{desktop_entry_path, install_desktop_entry};
use crate::cli::peers::{should_auto_sync_lan_mouse, sync_lan_mouse_quiet};
use crate::config::{default_config_path, save_config, validate_config, MdsiConfig};
use crate::domain::topology::{
    build_mesh_topology, render_node_lan_mouse_toml, NodeId, NodeTomlSpec,
};
use crate::shell::pairing::{pair_and_sync_mesh, PairOptions};
use crate::ui::http::HttpRequest;

/// Mutable server state for the ephemeral setup UI session.
pub struct UiState {
    pub config_path: Option<PathBuf>,
    pub config_override_used: bool,
    pub cfg: MdsiConfig,
}

impl UiState {
    pub fn new(config_path: Option<&Path>, cfg: MdsiConfig) -> Self {
        Self {
            config_path: config_path.map(Path::to_path_buf),
            config_override_used: config_path.is_some(),
            cfg,
        }
    }

    fn effective_config_path(&self) -> PathBuf {
        self.config_path.clone().unwrap_or_else(default_config_path)
    }
}

#[derive(Serialize)]
struct StatePayload {
    ok: bool,
    config: MdsiConfig,
    config_path: String,
    desktop_entry_installed: bool,
}

fn json_err(code: u16, reason: &'static str, msg: &str) -> (u16, &'static str, String, bool) {
    let body = serde_json::json!({ "ok": false, "error": msg }).to_string();
    (code, reason, body, false)
}

fn build_manual_snippets(cfg: &MdsiConfig) -> BTreeMap<String, String> {
    let mut snippets = BTreeMap::new();
    let host_ips = cfg.general.host_ips.clone();
    if let Ok(topo) = build_mesh_topology(cfg, &host_ips) {
        let h_links = topo
            .links_by_node
            .get(&NodeId::Host)
            .cloned()
            .unwrap_or_default();
        if let Ok(t) = render_node_lan_mouse_toml(&NodeTomlSpec {
            existing_toml: None,
            listen_port: cfg.general.listen_port,
            release_bind: &cfg.general.release_bind,
            links: &h_links,
            authorized_fps: &[],
        }) {
            snippets.insert("host".to_string(), t);
        }
        for (idx, peer) in cfg.peers.iter().enumerate() {
            if !peer.enabled {
                continue;
            }
            let links = topo
                .links_by_node
                .get(&NodeId::Peer(idx))
                .cloned()
                .unwrap_or_default();
            if let Ok(t) = render_node_lan_mouse_toml(&NodeTomlSpec {
                existing_toml: None,
                listen_port: peer.lan_mouse_port,
                release_bind: &[],
                links: &links,
                authorized_fps: &[],
            }) {
                snippets.insert(peer.name.clone(), t);
            }
        }
    }
    snippets
}

fn handle_preview(req: &HttpRequest) -> (u16, &'static str, String, bool) {
    let cfg: MdsiConfig = match serde_json::from_slice(&req.body) {
        Ok(c) => c,
        Err(e) => return json_err(400, "Bad Request", &format!("invalid config JSON: {e}")),
    };
    if let Err(e) = validate_config(&cfg) {
        return json_err(400, "Bad Request", &e.to_string());
    }
    let host_ips = cfg.general.host_ips.clone();
    let topo = match build_mesh_topology(&cfg, &host_ips) {
        Ok(t) => t,
        Err(e) => return json_err(400, "Bad Request", &e.to_string()),
    };
    let manual_snippets = build_manual_snippets(&cfg);
    let body = serde_json::json!({
        "ok": true,
        "topology": topo,
        "manual_snippets": manual_snippets,
    })
    .to_string();
    (200, "OK", body, false)
}

fn save_from_body(state: &mut UiState, body: &[u8]) -> Result<(), String> {
    if !body.is_empty() {
        let parsed: MdsiConfig =
            serde_json::from_slice(body).map_err(|e| format!("invalid config JSON: {e}"))?;
        validate_config(&parsed).map_err(|e| e.to_string())?;
        state.cfg = parsed;
    }
    let target = state.effective_config_path();
    save_config(&target, &state.cfg).map_err(|e| e.to_string())?;
    let override_ref = if state.config_override_used {
        Some(target.as_path())
    } else {
        None
    };
    if should_auto_sync_lan_mouse(override_ref, &state.cfg) {
        let _ = sync_lan_mouse_quiet(&state.cfg);
    }
    Ok(())
}

fn handle_power(state: &UiState, req: &HttpRequest) -> (u16, &'static str, String, bool) {
    let val: serde_json::Value = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return json_err(400, "Bad Request", &format!("invalid JSON: {e}")),
    };
    let action = val.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let res = match action {
        "on" => cmd_on(&state.cfg).map(|()| "on"),
        "off" => cmd_off(&state.cfg).map(|()| "off"),
        "toggle" => cmd_toggle(&state.cfg).map(|()| "toggled"),
        "install_desktop_entry" => env::current_exe()
            .map_err(Into::into)
            .and_then(|exe| install_desktop_entry(&exe))
            .map(|_| "installed"),
        other => return json_err(400, "Bad Request", &format!("unknown action '{other}'")),
    };
    match res {
        Ok(msg) => (
            200,
            "OK",
            serde_json::json!({ "ok": true, "result": msg }).to_string(),
            false,
        ),
        Err(e) => json_err(500, "Internal Server Error", &e.to_string()),
    }
}

/// Dispatches authenticated `/api/*` requests for the ephemeral setup UI.
pub fn handle_api(state: &mut UiState, req: &HttpRequest) -> (u16, &'static str, String, bool) {
    let path = req.path.split('?').next().unwrap_or("/");
    match (req.method.as_str(), path) {
        ("GET", "/api/state") => {
            let payload = StatePayload {
                ok: true,
                config: state.cfg.clone(),
                config_path: state.effective_config_path().display().to_string(),
                desktop_entry_installed: desktop_entry_path().exists(),
            };
            let body = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
            (200, "OK", body, false)
        }
        ("POST", "/api/preview-topology") => handle_preview(req),
        ("POST", "/api/save") => match save_from_body(state, &req.body) {
            Ok(()) => (200, "OK", r#"{"ok":true}"#.to_string(), false),
            Err(msg) => json_err(400, "Bad Request", &msg),
        },
        ("POST", "/api/pair") => {
            if let Err(msg) = save_from_body(state, &req.body) {
                return json_err(400, "Bad Request", &msg);
            }
            match pair_and_sync_mesh(
                &state.cfg,
                PairOptions {
                    bootstrap_remote: true,
                    write_remote: true,
                },
            ) {
                Ok(report) => {
                    let body = serde_json::json!({ "ok": true, "report": report }).to_string();
                    (200, "OK", body, false)
                }
                Err(e) => json_err(500, "Internal Server Error", &e.to_string()),
            }
        }
        ("GET", "/api/doctor") => {
            let ok = cmd_doctor(
                &state.cfg,
                DoctorOptions {
                    offline: false,
                    json: true,
                },
            )
            .unwrap_or(false);
            let body = serde_json::json!({ "ok": ok }).to_string();
            (200, "OK", body, false)
        }
        ("POST", "/api/power") => handle_power(state, req),
        ("POST", "/api/save-and-close") => match save_from_body(state, &req.body) {
            Ok(()) => (200, "OK", r#"{"ok":true,"closed":true}"#.to_string(), true),
            Err(msg) => json_err(400, "Bad Request", &msg),
        },
        ("POST", "/api/close") => (200, "OK", r#"{"ok":true,"closed":true}"#.to_string(), true),
        _ => json_err(404, "Not Found", "unknown API endpoint"),
    }
}
