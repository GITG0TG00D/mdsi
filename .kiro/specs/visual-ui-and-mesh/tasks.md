# Tasks — `visual-ui-and-mesh` (`mdsi v0.3.0`)

Spec: `#spec:visual-ui-and-mesh`

### TASK-001: Extend Config Schema and Validation for 2D Grid and Wrap Flags
- **Status**: [x] completed
- **Required**: true
- **Depends On**: none
- **Wave**: 1
- **Requirements**: REQ-001
- **Target Files**: Cargo.toml, src/config/schema.rs, src/config/validate.rs
- **Clean-Context Agent Prompt**: Using #spec:visual-ui-and-mesh (`requirements.md` REQ-001 and `design.md`), bump `Cargo.toml` to `0.3.0` and add `wrap_horizontal`, `wrap_vertical`, `host_name`, `host_ips` to `GeneralConfig` plus `grid_x`, `grid_y`, and `cardinal_from_coords` to `PeerConfig` with validation in `src/config/validate.rs`.
- **Verification Command**: `cargo test --lib config`
- **Acceptance Checks**: Out-of-bounds coords, `(0, 0)` collisions, and duplicate cells are rejected.

### TASK-002: Implement Pure 2D Topology Solver and PEM SHA-256 Fingerprinting
- **Status**: [x] completed
- **Required**: true
- **Depends On**: TASK-001
- **Wave**: 2
- **Requirements**: REQ-002, REQ-003
- **Target Files**: src/domain/mod.rs, src/domain/topology.rs, src/domain/crypto_pem.rs
- **Clean-Context Agent Prompt**: Using #spec:visual-ui-and-mesh (`requirements.md` REQ-002/REQ-003 and `design.md`), implement `src/domain/topology.rs` (`resolve_grid_nodes`, `build_mesh_topology`, `render_node_lan_mouse_toml`) and `src/domain/crypto_pem.rs` (`pem_sha256_fingerprint`) with unit tests.
- **Verification Command**: `cargo test --lib domain`
- **Acceptance Checks**: Zero self-loops, unique edge assignments, wrap-around cycle on 3-node row, and exact PEM SHA-256 output.

### TASK-003: Implement Mutual SSH Mesh Pairing, Clipboard Relay, and Desktop Entry
- **Status**: [x] completed
- **Required**: true
- **Depends On**: TASK-002
- **Wave**: 3
- **Requirements**: REQ-003, REQ-004, REQ-006
- **Target Files**: src/shell/mod.rs, src/shell/pairing.rs, src/shell/clipboard.rs, src/cli/daemon.rs, src/cli/install.rs
- **Clean-Context Agent Prompt**: Using #spec:visual-ui-and-mesh (`requirements.md` REQ-003/REQ-004/REQ-006 and `design.md`), implement `pair_and_sync_mesh`, `broadcast_payload_to_peers`, peer log tailing in `daemon.rs`, and `install_desktop_entry`/`remove_desktop_entry` in `install.rs`.
- **Verification Command**: `cargo check --lib`
- **Acceptance Checks**: All shell and CLI modules compile cleanly without warnings or `unwrap`/`expect`.

### TASK-004: Implement Ephemeral Loopback Web Setup UI and Wire CLI Commands
- **Status**: [x] completed
- **Required**: true
- **Depends On**: TASK-003
- **Wave**: 4
- **Requirements**: REQ-005, REQ-006
- **Target Files**: src/lib.rs, src/ui/mod.rs, src/ui/http.rs, src/ui/api.rs, src/ui/page.html, src/cli/mod.rs, src/cli/ui.rs, src/main.rs
- **Clean-Context Agent Prompt**: Using #spec:visual-ui-and-mesh (`requirements.md` REQ-005/REQ-006 and `design.md`), implement the strict `127.0.0.1` token-protected HTTP server, REST endpoints, embedded OLED dark HTML/SVG 2D drag-and-drop canvas, and `mdsi ui` / `mdsi pair` / `mdsi install --desktop-entry` CLI wiring.
- **Verification Command**: `cargo clippy --all-targets --all-features -- -D warnings`
- **Acceptance Checks**: Zero clippy warnings and `mdsi ui` exits cleanly on Save & Close.

### TASK-005: Add Property Tests, UI E2E Tests, and v0.3.0 Docs
- **Status**: [x] completed
- **Required**: true
- **Depends On**: TASK-004
- **Wave**: 5
- **Requirements**: REQ-001, REQ-002, REQ-003, REQ-004, REQ-005, REQ-006
- **Target Files**: tests/pbt_core.rs, tests/e2e_cli.rs, README.md, docs/ARCHITECTURE.md, docs/TROUBLESHOOTING.md, examples/mdsi.toml
- **Clean-Context Agent Prompt**: Using #spec:visual-ui-and-mesh, add `prop_topology_no_duplicate_edges_or_self_loops` in `tests/pbt_core.rs`, sandboxed `mdsi ui` E2E test in `tests/e2e_cli.rs`, and update docs for `v0.3.0` with zero personal info.
- **Verification Command**: `cargo test --all-targets`
- **Acceptance Checks**: All tests pass and privacy grep reports 0 matches.
