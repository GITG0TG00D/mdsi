# Requirements — `mdsi` (Multi Desktop, Single Input)

Ticket: `TICKET-001`

### REQ-001: Zero-Idle-Resource Lifecycle and Multi-Peer Control
- **User Story**: As a desktop user, I want to start, stop, toggle, and inspect a multi-peer software KVM with `mdsi on`, `mdsi off`, `mdsi toggle`, `mdsi status`, and `mdsi autostart`, so that turning the KVM off consumes zero idle RAM and CPU.
- **Bounded Domain**: Daemon Supervisor & CLI Control
- **Acceptance Criteria (EARS Notation)**:
  - WHEN the user invokes `mdsi on` THE SYSTEM SHALL start `mdsi.service`, establish per-peer SSH `ControlMaster` sockets for enabled peers, start remote `lan-mouse` services, and attach local clipboard watchers.
  - WHEN the user invokes `mdsi off` THE SYSTEM SHALL stop all local KVM child processes, stop remote `lan-mouse` services on enabled peers, and close all SSH `ControlMaster` sockets so local KVM RSS equals `0` KiB.
  - WHEN the user invokes `mdsi status` with `--json` THE SYSTEM SHALL emit JSON containing `active`, `autostart`, `display_session`, `local_rss_kib`, and per-peer `peers` status entries.

### REQ-002: Dynamic UID, PATH, and Wayland/X11 Session Discovery
- **User Story**: As a Linux user on any distro or compositor, I want `mdsi` to discover my UID, binary paths, and active Wayland or X11 session dynamically, so that no usernames or hardcoded paths are required.
- **Bounded Domain**: Environment Probe & Templates
- **Acceptance Criteria (EARS Notation)**:
  - WHEN `mdsi` resolves the active display session THE SYSTEM SHALL prefer a valid Wayland socket in `$XDG_RUNTIME_DIR` excluding `.lock`, fall back to `DISPLAY` for X11, and return `Headless` when neither is available.
  - WHEN `mdsi` resolves CLI tools THE SYSTEM SHALL search configured overrides first and then `PATH` directories.

### REQ-003: Per-Peer Multiplexed SSH ControlMaster Transport and Validation
- **User Story**: As a security-conscious operator, I want every remote peer to use a dedicated SSH `ControlMaster` socket and strict input validation, so that clipboard sync stays fast and immune to shell injection.
- **Bounded Domain**: Config & SSH Transport
- **Acceptance Criteria (EARS Notation)**:
  - WHEN `mdsi` loads configuration THE SYSTEM SHALL reject any `name`, `host`, or `user` containing characters outside `[A-Za-z0-9._-]`, any zero port, any `ssh_connect_timeout_secs` outside `1..=30`, and any `max_clipboard_bytes` outside `1..=67108864`.
  - WHEN `mdsi` connects to a peer THE SYSTEM SHALL multiplex commands over `$XDG_RUNTIME_DIR/mdsi/ssh-<peer>.sock` with `BatchMode=yes` and the configured `ssh_port` and `ConnectTimeout`.

### REQ-004: Cross-Platform Bidirectional Text and PNG Clipboard Sync
- **User Story**: As a multi-OS user, I want to copy and paste UTF-8 text and `image/png` images between Linux Wayland, Linux X11, and macOS peers, so that clipboard sync works regardless of peer operating system.
- **Bounded Domain**: Cross-Platform Clipboard Shell
- **Acceptance Criteria (EARS Notation)**:
  - WHEN pushing to or pulling from a Linux peer THE SYSTEM SHALL use `wl-copy`/`wl-paste` on Wayland and fall back to `xclip` or `xsel` on X11.
  - WHEN pushing to or pulling from a macOS peer THE SYSTEM SHALL use `pbcopy`/`pbpaste` for text and `osascript`/`pngpaste` for `image/png`.
  - IF a clipboard payload exceeds `max_clipboard_bytes` THEN THE SYSTEM SHALL reject the transfer with a `PayloadTooLarge` error.

### REQ-005: SHA-256 Anti-Loop Deduplication, Sensitive Guard, and Multi-Peer Routing
- **User Story**: As a user with sensitive credentials, I want duplicate clipboard events suppressed and password-manager `sensitive` entries skipped, so that clipboard sync never loops or leaks secrets.
- **Bounded Domain**: Protocol Core
- **Acceptance Criteria (EARS Notation)**:
  - WHEN the SHA-256 digest of `(mime, payload)` matches the last recorded digest THE SYSTEM SHALL suppress the transfer.
  - IF `CLIPBOARD_STATE` equals `nil` or `sensitive` THEN THE SYSTEM SHALL skip clipboard transmission.
  - WHEN `lan-mouse` emits an edge log line matching `entering client N` or `Leave event to client N` within `edge_debounce_ms` of the previous identical event THEN THE SYSTEM SHALL suppress the duplicate trigger.

### REQ-006: Guided Onboarding and Diagnostics
- **User Story**: As a first-time user, I want `mdsi init`, `mdsi doctor`, `mdsi install`, and `mdsi uninstall`, so that I can configure, diagnose, and manage my setup without hand-editing systemd units.
- **Bounded Domain**: Onboarding CLI
- **Acceptance Criteria (EARS Notation)**:
  - WHEN the user invokes `mdsi init --host <target>` THE SYSTEM SHALL parse optional `user@host`, validate tokens, and write a TOML configuration file with the requested peer.
  - WHEN the user invokes `mdsi doctor --offline --json` THE SYSTEM SHALL emit structured JSON check results with `HOW TO FIX:` remediations for every failing check.
  - WHEN the user invokes `mdsi install --print-hotkeys` THE SYSTEM SHALL output ready-to-paste hotkey snippets for COSMIC, Hyprland, Sway, KDE Plasma, and GNOME.

### REQ-007: Portable Cross-Desktop Notifications
- **User Story**: As a desktop user toggling the KVM with a hotkey, I want non-blocking status notifications on any desktop environment, so that I always know whether input sharing is ON or OFF.
- **Bounded Domain**: Notifications Shell
- **Acceptance Criteria (EARS Notation)**:
  - WHEN `notify` is enabled and the user invokes `mdsi on` or `mdsi off` THE SYSTEM SHALL attempt `notify-send`, then `gdbus`, then `osascript` on a best-effort basis without failing the command if none are present.
