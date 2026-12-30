# MDSI Architecture (`v0.2.4`)

This guide is written to be readable and operable decades from now without external tooling or AI assistance. Every path, struct, module, and service name matches the `v0.2.4` repository state.

---

## 1. Core Design Invariants

1. **`0 MiB` Idle RAM / `0%` CPU When OFF:** Turning MDSI off stops the local daemon, stops managed remote `lan-mouse` services, closes SSH `ControlMaster` sockets, and leaves zero background processes running.
2. **Functional Core / Imperative Shell:** Pure logic (config validation, protocol framing, SHA-256 deduplication, `lan-mouse` log parsing, config merging, environment probing) lives in `src/domain/` and `src/config/`. All process spawning, SSH, clipboard I/O, and notifications live in `src/shell/` and `src/cli/`.
3. **No `unsafe`, No Panics:** `src/lib.rs` and `src/main.rs` enforce:
   - `#![forbid(unsafe_code)]`
   - `#![deny(clippy::unwrap_used, clippy::expect_used)]`
   All fallible operations return typed `MdsiError` values.
4. **Zero Async Runtime Overhead:** MDSI uses synchronous `std::sync::mpsc` channels in `src/cli/daemon.rs` with zero `tokio` runtime overhead.
5. **Hermetic, Sandboxed E2E Tests:** Integration tests run against isolated temp directories and mock binaries without touching real `~/.config/`, live systemd units, or remote hosts.
6. **Strict Shell-Safety Validation:** `src/config/validate.rs` enforces `[A-Za-z0-9._-]` on host/user/peer identifiers and numeric bounds on ports, timeouts, and clipboard byte limits (`max_clipboard_bytes`).

---

## 2. High-Level Flows

### (a) Cursor Enters Peer -> `push_local_to_peer`

When your cursor crosses a screen edge onto a peer, `lan-mouse` logs an edge-enter event. The daemon debounces it (`edge_debounce_ms`, default `250 ms`) and pushes your local clipboard to that peer over its persistent SSH `ControlMaster` socket.

```mermaid
sequenceDiagram
    participant LM as lan-mouse (local)
    participant D as mdsi daemon
    participant C as src/shell/clipboard.rs
    participant S as SshMux (ControlMaster)
    participant P as Remote Peer

    LM->>D: stderr line: cursor entered peer (e.g. 192.0.2.10)
    D->>D: Parse peer & apply edge_debounce_ms (250 ms)
    D->>C: push_local_to_peer(cfg, peer)
    C->>C: Check CLIPBOARD_STATE=sensitive (skip if secret)
    C->>C: Read CLIPBOARD (MIME + bytes) & compute SHA-256
    alt Hash unchanged vs last pushed
        C-->>D: Ok(false) ("unchanged")
    else New payload within max_clipboard_bytes
        C->>S: Send framed DATA <mime> <len>\n<raw>
        S->>P: Execute remote push script (Wayland/X11/macOS/Windows)
        C-->>D: Ok(true) ("pushed")
    end
```

### (b) Cursor Returns Local -> `pull_peer_to_local` + Linux `PRIMARY` Fallback

When your cursor returns from a peer to the local desktop, the daemon pulls the peer's clipboard. On Linux, if `CLIPBOARD` is unchanged or empty, it checks the `PRIMARY` selection fallback using `last_primary_clip.sha256` so highlighted terminal text can still come back cleanly without re-writing duplicates.

```mermaid
sequenceDiagram
    participant LM as lan-mouse (local)
    participant D as mdsi daemon
    participant C as src/shell/clipboard.rs
    participant S as SshMux (ControlMaster)
    participant P as Remote Peer

    LM->>D: stderr line: cursor left peer / returned local
    D->>D: Debounce edge event
    D->>C: pull_peer_to_local(cfg, peer)
    C->>S: Execute remote pull script
    S->>P: Read peer CLIPBOARD (on Linux, fallback to PRIMARY if needed)
    P-->>S: EMPTY\n or DATA <mime> <len>\n<raw>
    S-->>C: Framed response
    C->>C: Compare SHA-256 against last_clip / last_primary_clip.sha256
    alt Hash unchanged or EMPTY
        C-->>D: Ok(false) ("unchanged")
    else New payload
        C->>C: Write to local clipboard (wl-copy / xclip / pbcopy / PowerShell)
        C-->>D: Ok(true) ("pulled")
    end
```

### (c) Wayland `wl-paste --watch` Live Broadcast

On Wayland, `mdsi daemon` supervises `wl-paste --watch` callbacks that invoke `mdsi clip-event --mime <mime>`. When `broadcast_clipboard = true`, new local copies are fanned out immediately to every enabled peer with `clipboard_enabled = true`.

```mermaid
flowchart LR
    User["User copies text/PNG\n(Ctrl+C / Ctrl+Shift+C)"] --> WL["wl-paste --watch"]
    WL -->|"spawns"| EV["mdsi clip-event --mime <mime>"]
    EV --> GUARD["Sensitive + Size + SHA-256\nanti-loop guard"]
    GUARD -->|"broadcast_clipboard = true"| P1["Peer 1 (linux-box)\nSshMux"]
    GUARD -->|"broadcast_clipboard = true"| P2["Peer 2 (mac-mini)\nSshMux"]
    GUARD -->|"broadcast_clipboard = true"| P3["Peer 3 (win-pc)\nSshMux"]
```

### (d) `merge_lan_mouse_config` Auto-Sync Preserving `[authorized_fingerprints]`

MDSI treats `mdsi/config.toml` as the source of truth for **which peers exist and where they sit**, while treating `lan-mouse/config.toml` as the source of truth for **DTLS trust (`[authorized_fingerprints]`)**.

```mermaid
flowchart TD
    A["~/.config/mdsi/config.toml\n(enabled [[peers]])"] --> M["merge_lan_mouse_config()\nsrc/domain/lan_mouse_sync.rs"]
    B["Existing lan-mouse config.toml\n([authorized_fingerprints] + settings)"] --> M
    M --> KEEP["Preserve [authorized_fingerprints]\nand unrelated tables verbatim"]
    M --> SYNC["Replace/update [[clients]]\nfrom enabled [[peers]]"]
    KEEP --> OUT["Updated lan-mouse config.toml\n(~/.config/lan-mouse/config.toml\nor %APPDATA%\\lan-mouse\\config.toml)"]
    SYNC --> OUT
```

---

## 3. Complete `src/` Module Map (22 Files)

| File | Responsibility |
| :--- | :--- |
| `src/main.rs` | Compact `clap` CLI router (`on`, `off`, `toggle`, `status`, `push`, `pull`, `autostart`, `init`, `doctor`, `install`, `uninstall`, `peer`, `sync-lan-mouse`, `daemon`, `clip-event`). |
| `src/lib.rs` | Crate root enforcing `#![forbid(unsafe_code)]` and `#![deny(clippy::unwrap_used, clippy::expect_used)]`. |
| `src/error.rs` | Typed `MdsiError` enum used across all modules. |
| `src/config/mod.rs` | Config loading/saving (`$XDG_CONFIG_HOME/mdsi/config.toml` or `--config <PATH>`) and `MDSI_*` env overrides. |
| `src/config/schema.rs` | `MdsiConfig`, `GeneralConfig`, `PeerConfig`, `ScreenPosition`, and `PeerPlatform` types. |
| `src/config/validate.rs` | Strict `[A-Za-z0-9._-]` shell-safety validation and numeric bounds checks. |
| `src/domain/mod.rs` | Domain module exports. |
| `src/domain/protocol.rs` | MIME selection (`MimeKind`), SHA-256 anti-loop digesting, `CLIPBOARD_STATE=sensitive` guard, framed transfer (`EMPTY\n` / `DATA <mime> <len>\n<raw>`), multi-peer `lan-mouse` log parsing, and debouncing. |
| `src/domain/env_probe.rs` | Dynamic UID, `PATH`, Wayland/X11 detection, and systemd/LaunchAgent/hotkey template rendering. |
| `src/domain/lan_mouse_sync.rs` | Pure `merge_lan_mouse_config` logic that syncs enabled `[[peers]]` into `lan-mouse` `config.toml` while preserving `[authorized_fingerprints]`. |
| `src/shell/mod.rs` | Shell module exports. |
| `src/shell/ssh.rs` | Per-peer SSH `ControlMaster` (`$XDG_RUNTIME_DIR/mdsi/ssh-<peer>.sock`) and remote OS detection. |
| `src/shell/remote_scripts.rs` | Remote script builders for Linux (Wayland/X11 + `systemctl --user`), macOS (`pbcopy`/`pbpaste`/`osascript`/`pngpaste` + `launchctl`), and Windows (PowerShell clipboard + `schtasks`). |
| `src/shell/clipboard.rs` | Local Wayland/X11/macOS/Windows clipboard I/O, `push_local_to_peer`, `pull_peer_to_local`, and `handle_watch_clip_event` (`wl-paste --watch`). |
| `src/shell/notify.rs` | Best-effort `notify-send` -> `gdbus` -> `osascript` desktop notifications. |
| `src/cli/mod.rs` | CLI module exports. |
| `src/cli/control.rs` | `on`, `off`, `toggle`, `status [--json] [--probe-remote]`, and `autostart`. |
| `src/cli/daemon.rs` | Synchronous `mpsc`-blocked supervisor (`0.0%` idle CPU) and clean `SIGINT`/`SIGTERM` teardown. |
| `src/cli/init.rs` | `mdsi init` config writer and `--bootstrap-remote` peer service installer. |
| `src/cli/doctor.rs` | `mdsi doctor [--offline] [--json]` preflight diagnostics with `HOW TO FIX:` guidance. |
| `src/cli/install.rs` | `mdsi install [--autostart] [--print-hotkeys]` and `mdsi uninstall`. |
| `src/cli/peers.rs` | `mdsi peer list\|enable\|disable\|remove` and `mdsi sync-lan-mouse`. |

---

## 4. 3-OS Host & Peer Matrix

| OS | Host Service (Local `mdsi daemon`) | Peer Service (Remote `lan-mouse`) | `lan-mouse` Config Path | Clipboard Backend |
| :--- | :--- | :--- | :--- | :--- |
| **Linux** | `systemd --user` (`mdsi.service`) | `systemd --user` (`lan-mouse.service`) | `~/.config/lan-mouse/config.toml` | `wl-copy`/`wl-paste` (Wayland), `xclip`/`xsel` (X11) |
| **macOS** | `launchctl` (`io.mdsi.controller`) | `launchctl` (`io.mdsi.lan-mouse`) | `~/.config/lan-mouse/config.toml` | `pbcopy`/`pbpaste`/`osascript` (+ optional `pngpaste`) |
| **Windows 10/11** | `schtasks` (`MDSI-Controller`) | `schtasks` (`MDSI-LanMouse`) | `%APPDATA%\lan-mouse\config.toml` | PowerShell `Set-Clipboard` / `System.Windows.Forms.Clipboard` |

---

## 5. Maintainer Playbook

### Adding a New Remote OS
1. Add a variant to `PeerPlatform` in `src/config/schema.rs` and `RemoteOs` in `src/shell/ssh.rs`.
2. Add match arms in `src/shell/remote_scripts.rs` for service start, stop, status, clipboard push, and clipboard pull.
3. Update OS detection in `src/shell/ssh.rs` and template rendering in `src/domain/env_probe.rs` (if it can also be a host).
4. Add unit tests for the generated scripts in `src/shell/remote_scripts.rs`.

### Adding a New MIME Type
1. Add a variant to `MimeKind` in `src/domain/protocol.rs` and update `MimeKind::parse` and MIME selection priority.
2. Update local read/write handling in `src/shell/clipboard.rs`.
3. Update remote read/write script branches in `src/shell/remote_scripts.rs` for Linux, macOS, and Windows.
4. Add round-trip framing and SHA-256 deduplication tests in `src/domain/protocol.rs`.
