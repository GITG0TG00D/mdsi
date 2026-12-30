use std::path::Path;

use crate::config::MdsiConfig;
use crate::error::MdsiError;
use crate::ui::run_ui_server;

/// Starts the ephemeral loopback-only visual setup UI (`mdsi ui`).
pub fn cmd_ui(
    config_path: Option<&Path>,
    cfg: &MdsiConfig,
    port: Option<u16>,
    no_open: bool,
) -> Result<(), MdsiError> {
    run_ui_server(config_path, cfg, port, no_open)
}
