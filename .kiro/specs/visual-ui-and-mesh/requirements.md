# Requirements — `visual-ui-and-mesh` (`mdsi v0.3.0`)

### REQ-001: 2D Snap Grid Coordinates and Legacy Compatibility
- **User Story**: As a user with 2 or more desktops, I want to place peers on a 2D snap grid `(grid_x, grid_y)` around my host computer at `(0, 0)`, so that horizontal rows, vertical stacks, L-shapes, and star layouts remain valid and backwards-compatible with legacy `position` configs.
- **Bounded Domain**: `Config & Validation` (`src/config/schema.rs`, `src/config/validate.rs`)
- **Acceptance Criteria**:
  - WHEN a peer specifies `grid_x` or `grid_y` outside `-32..=32` THEN THE SYSTEM SHALL reject the configuration with a `MdsiError::Config` error.
  - WHEN a peer specifies `(grid_x, grid_y) = (Some(0), Some(0))` THEN THE SYSTEM SHALL reject the configuration because `(0, 0)` is reserved for the local host.
  - WHEN two enabled peers occupy the same `(x, y)` cell THEN THE SYSTEM SHALL reject the configuration with a duplicate-cell error.
  - WHEN a legacy peer omits `grid_x` or `grid_y` THEN THE SYSTEM SHALL place it in the first unoccupied cell outward from `(0, 0)` along its `ScreenPosition`.

### REQ-002: Multi-Hop Neighbor Solver and Around-the-World Wrap-Around
- **User Story**: As a user with 3 or more desktops in a row or column, I want `mdsi` to compute every machine's neighbor links automatically including optional horizontal and vertical wrap-around, so that scrolling off the rightmost edge enters the leftmost desktop cleanly without loops.
- **Bounded Domain**: `Topology Solver` (`src/domain/topology.rs`)
- **Acceptance Criteria**:
  - WHEN `build_mesh_topology` computes links for a grid THEN THE SYSTEM SHALL emit zero self-loops and at most one outgoing `NeighborLink` per `(NodeId, ScreenPosition)`.
  - WHEN `wrap_horizontal` is `true` and a row contains 2 or more nodes THEN THE SYSTEM SHALL link the rightmost node's `Right` edge back to the leftmost node with `is_wrap = true`.
  - WHEN `wrap_vertical` is `true` and a column contains 2 or more nodes THEN THE SYSTEM SHALL link the bottommost node's `Bottom` edge back to the topmost node with `is_wrap = true`.

### REQ-003: Pure-Rust PEM SHA-256 Fingerprinting and Mutual SSH Mesh Pairing
- **User Story**: As a user setting up multiple computers, I want `mdsi` to compute X.509 DTLS certificate fingerprints in pure Rust and mutually authorize them over SSH, so that I do not have to copy 64-character hex strings manually.
- **Bounded Domain**: `Crypto & Pairing` (`src/domain/crypto_pem.rs`, `src/shell/pairing.rs`)
- **Acceptance Criteria**:
  - WHEN `pem_sha256_fingerprint` receives a valid PEM certificate THEN THE SYSTEM SHALL return its lowercase colon-delimited 32-byte SHA-256 digest without invoking external binaries.
  - WHEN `pem_sha256_fingerprint` receives malformed PEM input THEN THE SYSTEM SHALL return a typed `MdsiError::Protocol` error.
  - WHEN `mdsi pair` runs against configured peers THEN THE SYSTEM SHALL preserve existing `[authorized_fingerprints]`, generate ready-to-paste `manual_snippets` for every node, and optionally write remote `lan-mouse/config.toml` over SSH.

### REQ-004: Full-Mesh Peer-to-Peer Clipboard Relay
- **User Story**: As a user moving directly from Peer 2 to Peer 3, I want clipboard changes pulled from Peer 2 to fan out to all other enabled peers when `broadcast_clipboard` is enabled, so that copy/paste works anywhere in the mesh with `0 MiB` RAM when OFF.
- **Bounded Domain**: `Clipboard & Daemon` (`src/shell/clipboard.rs`, `src/cli/daemon.rs`)
- **Acceptance Criteria**:
  - WHEN `pull_peer_to_local` fetches a new payload from a peer and `broadcast_clipboard` is `true` THEN THE SYSTEM SHALL fan that payload out to every other enabled `clipboard_enabled` peer without echoing it back to the source peer.
  - WHILE `mdsi.service` is stopped WHEN no daemon runs THEN THE SYSTEM SHALL consume `0 MiB` of background RAM and close all peer SSH log-tailing processes.

### REQ-005: Ephemeral Loopback Web Setup UI
- **User Story**: As a user who prefers dragging boxes on a visual canvas over editing TOML, I want `mdsi ui` to serve an offline embedded web setup page strictly on `127.0.0.1` protected by a one-time token and exit immediately upon Save & Close, so that setup is effortless and uses `0 B` RAM once closed.
- **Bounded Domain**: `Setup UI` (`src/ui/mod.rs`, `src/ui/http.rs`, `src/ui/api.rs`, `src/ui/page.html`, `src/cli/ui.rs`)
- **Acceptance Criteria**:
  - WHEN `mdsi ui` starts THEN THE SYSTEM SHALL bind strictly to `127.0.0.1` and require a matching random 128-bit `X-Mdsi-Token` header on every `/api/*` request, returning HTTP `403` when missing or invalid.
  - WHEN `POST /api/save-and-close` succeeds THEN THE SYSTEM SHALL persist `config.toml`, return HTTP `200`, and terminate with exit code `0`.
  - WHEN no request arrives for `900` seconds THEN THE SYSTEM SHALL exit cleanly to guarantee zero lingering background RAM.

### REQ-006: Optional Desktop App Menu Launcher
- **User Story**: As a desktop user, I want `mdsi install --desktop-entry` to register an "MDSI Setup" launcher in my OS application menu and remove it on `mdsi uninstall`, so that I can open the setup canvas without using a terminal.
- **Bounded Domain**: `Installer` (`src/cli/install.rs`)
- **Acceptance Criteria**:
  - WHEN `mdsi install --desktop-entry` runs THEN THE SYSTEM SHALL write the platform-appropriate launcher file pointing to `<exe> ui`.
  - WHEN `mdsi uninstall` runs THEN THE SYSTEM SHALL remove the installed launcher file if present.
