# MDSI Architecture

MDSI follows **Functional Core / Imperative Shell** with zero `tokio` runtime overhead and `#![forbid(unsafe_code)]`.

## Component Overview

```mermaid
flowchart LR
    CLI["mdsi CLI\n(on/off/toggle/init/doctor/install)"] -->|"systemd --user"| Daemon["mdsi daemon\n(mpsc event loop)"]
    Daemon -->|"supervises"| LM["lan-mouse\n(multi-peer edge events)"]
    Daemon -->|"supervises"| Watch["wl-paste --watch\n(Wayland) / manual X11"]
    Watch --> Proto["Protocol Core\n(src/domain/protocol.rs)"]
    LM --> Proto
    Proto --> Mux["Per-Peer SshMux\n(src/shell/ssh.rs)"]
    Mux -->|"Linux"| Linux["Wayland/X11 + systemd --user"]
    Mux -->|"macOS"| Mac["pbcopy/pbpaste/osascript + launchctl"]
    CLI --> Notify["Portable Notify\n(notify-send/gdbus/osascript)"]
```

## File-by-File Map (`src/`)

| File | Responsibility |
| :--- | :--- |
| `src/main.rs` | Compact `clap` CLI router dispatching subcommands. |
| `src/lib.rs` | Crate root enforcing `#![forbid(unsafe_code)]` and `#![deny(clippy::unwrap_used, clippy::expect_used)]`. |
| `src/error.rs` | Typed `MdsiError` enum. |
| `src/config/mod.rs` | Config loading/saving (`$XDG_CONFIG_HOME/mdsi/config.toml`) and `MDSI_*` env overrides. |
| `src/config/schema.rs` | `MdsiConfig`, `GeneralConfig`, `PeerConfig`, `ScreenPosition`, `PeerPlatform`. |
| `src/config/validate.rs` | Strict `[A-Za-z0-9._-]` shell-safety validation and numeric bounds checks. |
| `src/domain/protocol.rs` | MIME selection, SHA-256 anti-loop digesting, `sensitive` guard, framed transfer (`EMPTY\n` / `DATA <mime> <len>\n<raw>`), multi-peer `lan-mouse` log parsing, and debouncing. |
| `src/domain/env_probe.rs` | Dynamic UID, `PATH`, Wayland/X11 detection, and systemd/LaunchAgent/hotkey template rendering. |
| `src/shell/ssh.rs` | Per-peer SSH `ControlMaster` (`$XDG_RUNTIME_DIR/mdsi/ssh-<peer>.sock`). |
| `src/shell/remote_scripts.rs` | POSIX scripts for Linux (Wayland/X11 + `systemctl --user`) and macOS (`pbcopy`/`pbpaste`/`osascript`/`pngpaste` + `launchctl`). |
| `src/shell/clipboard.rs` | Local Wayland/X11 clipboard I/O and `wl-paste --watch` callback handler. |
| `src/shell/notify.rs` | Best-effort `notify-send` -> `gdbus` -> `osascript` desktop notifications. |
| `src/cli/control.rs` | `on`, `off`, `toggle`, `status [--json]`, and `autostart`. |
| `src/cli/daemon.rs` | Synchronous `mpsc`-blocked supervisor (`0.0%` idle CPU) and clean `SIGINT`/`SIGTERM` teardown. |
| `src/cli/init.rs` | `mdsi init` config writer and `--bootstrap-remote` peer unit/LaunchAgent installer. |
| `src/cli/doctor.rs` | `mdsi doctor [--offline] [--json]` preflight diagnostics with `HOW TO FIX:` guidance. |
| `src/cli/install.rs` | `mdsi install [--autostart] [--print-hotkeys]` and `mdsi uninstall`. |

## Adding a New Remote OS
1. Add a variant to `PeerPlatform` (`src/config/schema.rs`) and `RemoteOs` (`src/shell/ssh.rs`).
2. Add match arms in `src/shell/remote_scripts.rs` for start, stop, status, push, and pull.
3. Add script generation unit tests in `src/shell/remote_scripts.rs`.
