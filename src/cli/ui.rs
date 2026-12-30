use std::path::Path;

use crate::config::MdsiConfig;
use crate::error::MdsiError;
use crate::ui::{run_ui_server, UiOptions};

/// Starts the ephemeral loopback-only visual setup UI (`mdsi ui`).
pub fn cmd_ui(
    config_path: Option<&Path>,
    cfg: &MdsiConfig,
    opts: UiOptions,
) -> Result<(), MdsiError> {
    run_ui_server(config_path, cfg, opts)
}
