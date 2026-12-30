use serde::{Deserialize, Serialize};

pub const DEFAULT_SSH_CONNECT_TIMEOUT_SECS: u64 = 3;
pub const DEFAULT_MAX_CLIPBOARD_BYTES: usize = 10_485_760;
pub const MAX_ALLOWED_CLIPBOARD_BYTES: usize = 67_108_864;
pub const DEFAULT_EDGE_DEBOUNCE_MS: u64 = 250;
pub const DEFAULT_SSH_PORT: u16 = 22;
pub const DEFAULT_LAN_MOUSE_PORT: u16 = 4242;

/// Root configuration for `mdsi` (`$XDG_CONFIG_HOME/mdsi/config.toml`).
///
/// Supports an unbounded number of remote desktops in `[[peers]]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MdsiConfig {
    pub general: GeneralConfig,
    pub peers: Vec<PeerConfig>,
}

/// Global runtime options shared across all configured peers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub ssh_connect_timeout_secs: u64,
    pub max_clipboard_bytes: usize,
    pub edge_debounce_ms: u64,
    pub notify: bool,
    pub listen_port: u16,
    pub release_bind: Vec<String>,
    pub auto_sync_lan_mouse_config: bool,
    pub lan_mouse_config_path: Option<String>,
    pub broadcast_clipboard: bool,
    pub wrap_horizontal: bool,
    pub wrap_vertical: bool,
    pub host_name: Option<String>,
    pub host_ips: Vec<String>,
    pub lan_mouse_bin: Option<String>,
    pub wl_copy_bin: Option<String>,
    pub wl_paste_bin: Option<String>,
    pub xclip_bin: Option<String>,
    pub xsel_bin: Option<String>,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            ssh_connect_timeout_secs: DEFAULT_SSH_CONNECT_TIMEOUT_SECS,
            max_clipboard_bytes: DEFAULT_MAX_CLIPBOARD_BYTES,
            edge_debounce_ms: DEFAULT_EDGE_DEBOUNCE_MS,
            notify: true,
            listen_port: DEFAULT_LAN_MOUSE_PORT,
            release_bind: Vec::new(),
            auto_sync_lan_mouse_config: true,
            lan_mouse_config_path: None,
            broadcast_clipboard: true,
            wrap_horizontal: false,
            wrap_vertical: false,
            host_name: None,
            host_ips: Vec::new(),
            lan_mouse_bin: None,
            wl_copy_bin: None,
            wl_paste_bin: None,
            xclip_bin: None,
            xsel_bin: None,
        }
    }
}

/// Edge position of a remote peer relative to the primary display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ScreenPosition {
    Left,
    #[default]
    Right,
    Top,
    Bottom,
}

impl ScreenPosition {
    /// Returns the lowercase config string for this screen position.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }

    /// Parses a screen position string (`left`, `right`, `top`, `bottom`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "top" => Some(Self::Top),
            "bottom" => Some(Self::Bottom),
            _ => None,
        }
    }
}

/// Operating system hint for a remote peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PeerPlatform {
    #[default]
    Auto,
    Linux,
    Macos,
    Windows,
}

impl PeerPlatform {
    /// Returns the lowercase config string for this platform hint.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Windows => "windows",
        }
    }

    /// Parses a platform hint string (`auto`, `linux`, `macos`, `windows`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "linux" => Some(Self::Linux),
            "macos" | "darwin" | "mac" => Some(Self::Macos),
            "windows" | "win" | "win32" => Some(Self::Windows),
            _ => None,
        }
    }
}

fn default_ssh_port() -> u16 {
    DEFAULT_SSH_PORT
}

fn default_lan_mouse_port() -> u16 {
    DEFAULT_LAN_MOUSE_PORT
}

fn default_true() -> bool {
    true
}

/// Configuration for a single remote peer (`[[peers]]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerConfig {
    pub name: String,
    pub host: String,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default = "default_ssh_port")]
    pub ssh_port: u16,
    #[serde(default = "default_lan_mouse_port")]
    pub lan_mouse_port: u16,
    #[serde(default)]
    pub position: ScreenPosition,
    #[serde(default)]
    pub platform: PeerPlatform,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub ips: Vec<String>,
    #[serde(default)]
    pub ssh_identity_file: Option<String>,
    #[serde(default = "default_true")]
    pub clipboard_enabled: bool,
    #[serde(default = "default_true")]
    pub manage_remote_service: bool,
    #[serde(default = "default_true")]
    pub activate_on_startup: bool,
    #[serde(default)]
    pub enter_hook: Option<String>,
    #[serde(default)]
    pub grid_x: Option<i32>,
    #[serde(default)]
    pub grid_y: Option<i32>,
}

/// Maps a `(x, y)` offset from `(0, 0)` to its dominant cardinal screen edge.
pub fn cardinal_from_coords(x: i32, y: i32) -> ScreenPosition {
    if x.abs() >= y.abs() {
        if x >= 0 {
            ScreenPosition::Right
        } else {
            ScreenPosition::Left
        }
    } else if y >= 0 {
        ScreenPosition::Bottom
    } else {
        ScreenPosition::Top
    }
}

impl PeerConfig {
    /// Returns the SSH target string (`user@host` when `user` is set, otherwise `host`).
    pub fn ssh_target(&self) -> String {
        match &self.user {
            Some(u) if !u.is_empty() => format!("{u}@{}", self.host),
            _ => self.host.clone(),
        }
    }

    /// Returns configured fallback IPs, defaulting to `[self.host]` when empty.
    pub fn effective_ips(&self) -> Vec<String> {
        if self.ips.is_empty() {
            vec![self.host.clone()]
        } else {
            self.ips.clone()
        }
    }
}
