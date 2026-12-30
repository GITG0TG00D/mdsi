# DSSI Architecture

DSSI follows **Functional Core / Imperative Shell** with zero `tokio` runtime overhead:

- **`src/config/`** — Multi-peer `[[peers]]` TOML schema (`schema.rs`), `DSSI_*` env loading (`mod.rs`), and shell-safe validation (`validate.rs`).
- **`src/domain/`** — Pure, testable protocol logic:
  - `protocol.rs`: MIME selection (`image/png` vs `text/plain;charset=utf-8`), SHA-256 digesting, `sensitive` state skip, framed transfer (`EMPTY\n` / `DATA <mime> <len>\n<raw>`), multi-peer `lan-mouse` log classification, and edge debouncing.
  - `env_probe.rs`: Dynamic UID, `PATH`, Wayland/X11 detection, and systemd/LaunchAgent/hotkey template rendering.
- **`src/shell/`** — Side-effecting adapters:
  - `ssh.rs`: Per-peer SSH `ControlMaster` (`$XDG_RUNTIME_DIR/dssi/ssh-<peer>.sock`).
  - `remote_scripts.rs`: POSIX scripts for Linux (Wayland/X11 + `systemctl --user`) and macOS (`pbcopy`/`pbpaste`/`osascript` + `launchctl`).
  - `clipboard.rs`: Local Wayland/X11 clipboard I/O and `wl-paste --watch` handler.
  - `notify.rs`: Best-effort `notify-send` -> `gdbus` -> `osascript` notifications.
- **`src/cli/`** — `on`/`off`/`toggle`/`status`/`autostart` (`control.rs`), `mpsc`-blocked `daemon.rs`, `init.rs`, `doctor.rs`, and `install.rs`.

## Adding a New Remote OS
1. Add a variant to `PeerPlatform` (`src/config/schema.rs`) and `RemoteOs` (`src/shell/ssh.rs`).
2. Add match arms in `src/shell/remote_scripts.rs` for start, stop, status, push, and pull.
3. Cover the new script output in unit tests.
