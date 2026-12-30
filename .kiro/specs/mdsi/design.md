# Design — `mdsi` (Multi Desktop, Single Input)

Ticket: `TICKET-001` | Covers: `REQ-001`, `REQ-002`, `REQ-003`, `REQ-004`, `REQ-005`, `REQ-006`, `REQ-007`

## Architecture

```mermaid
flowchart LR
    CLI["mdsi CLI\n(on/off/toggle/init/doctor/install)"] -->|"systemd --user"| Daemon["mdsi daemon\n(src/cli/daemon.rs)"]
    Daemon -->|"supervises"| LM["lan-mouse\n(multi-peer edge events)"]
    Daemon -->|"supervises"| Watch["wl-paste --watch\n(Wayland) / manual X11"]
    Watch --> Proto["Protocol Core\n(src/domain/protocol.rs)"]
    LM --> Proto
    Proto --> Mux["Per-Peer SshMux\n(src/shell/ssh.rs)"]
    Mux -->|"Linux"| Linux["Wayland/X11 + systemd --user"]
    Mux -->|"macOS"| Mac["pbcopy/pbpaste/osascript + launchctl"]
    CLI --> Notify["Portable Notify\n(notify-send/gdbus/osascript)"]
```

## Data Flow & Sequence Diagrams

```mermaid
sequenceDiagram
    participant User as User / Hotkey
    participant D as mdsi daemon
    participant M as SshMux (per peer)
    participant P as Remote Peer (Linux / macOS)

    User->>D: mdsi on
    D->>M: ensure_master() (ConnectTimeout=3s)
    D->>P: start remote lan-mouse (systemd / launchctl)
    Note over D,P: Local clipboard changes
    D->>M: pipe_in(raw bytes -> 0700 tmpfs -> clipboard)
    Note over D,P: Cursor returns from peer N
    D->>M: exec(remote framed pull)
    M-->>D: DATA <mime> <len>\n<raw_bytes>
    D->>D: write last_clip.sha256 -> local clipboard
```

## Interfaces & Contracts

- **CLI (`src/main.rs`):** `on`, `off`, `toggle`, `status [--json] [--probe-remote]`, `push [--peer <name>]`, `pull [--peer <name>]`, `autostart <on|off|status>`, `init`, `doctor`, `install`, `uninstall`, `daemon`, `clip-event --mime <mime>`.
- **Core Modules:** `src/config/{mod,schema,validate}.rs`, `src/domain/{protocol,env_probe}.rs`, `src/shell/{ssh,remote_scripts,clipboard,notify}.rs`.

## Data Models

- `MdsiConfig { general: GeneralConfig, peers: Vec<PeerConfig> }`
- `PeerConfig { name, host, user, ssh_port, lan_mouse_port, position, platform, enabled }`
- `DisplaySession`: `Wayland { socket }`, `X11 { display }`, `Headless`
- `EdgeSignal { direction: EdgeDirection, peer_index: Option<usize> }`
- `StatusReport` (JSON): `active`, `autostart`, `display_session`, `local_rss_kib`, `peers`

## Error Handling

- `MdsiError`: `Config`, `Io`, `Command`, `Protocol`, `PayloadTooLarge`.
- `mdsi off` is idempotent and succeeds even if peers are offline.
- Transient SSH or peer errors inside `mdsi daemon` never crash the event loop.

## Correctness Properties & Unit Testing Strategy

- **PROP-001 (validates REQ-004):** `encode_clip_frame` / `decode_clip_frame` roundtrips all payloads `<= max_bytes` and rejects `> max_bytes`.
- **PROP-002 (validates REQ-005):** Matching SHA-256 digests and `CLIPBOARD_STATE=sensitive|nil` always suppress sync.
- **PROP-003 (validates REQ-004):** `select_best_mime` deterministically prefers `ImagePng` when `text/html` is absent and `TextUtf8` for rich browser text.
- **PROP-004 (validates REQ-005):** `classify_lan_mouse_log` extracts peer index `N`, and `EdgeDebouncer` suppresses duplicate events within `debounce_ms`.
- **PROP-005 (validates REQ-002, REQ-003):** `detect_display_session` ignores `.lock` files and sorts Wayland sockets; `validate_config` rejects shell metacharacters.
- **PROP-006 (validates REQ-001, REQ-006, REQ-007):** CLI integration tests verify `mdsi init`, `mdsi doctor --offline --json`, `mdsi install --print-hotkeys`, and notification fallback.
