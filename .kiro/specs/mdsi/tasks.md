# Tasks — `mdsi` (Multi Desktop, Single Input)

Spec: `#spec:mdsi`

### TASK-001: Implement Crate Scaffold, Errors, and Multi-Peer Config
- **Status**: [x] completed
- **Required**: true
- **Depends On**: none
- **Wave**: 1
- **Requirements**: REQ-001, REQ-003
- **Target Files**: Cargo.toml, src/lib.rs, src/error.rs, src/config/mod.rs, src/config/schema.rs, src/config/validate.rs
- **Clean-Context Agent Prompt**: Using #spec:mdsi (`requirements.md` REQ-001/REQ-003 and `design.md` Data Models), create `Cargo.toml`, `src/lib.rs` (`#![forbid(unsafe_code)]`, `#![deny(clippy::unwrap_used, clippy::expect_used)]`), `src/error.rs`, and `src/config/{mod,schema,validate}.rs` with multi-peer `[[peers]]` TOML schema and shell-safe validation.
- **Verification Command**: `cargo test --lib config`
- **Acceptance Checks**: Multi-peer defaults, empty-peer init support, and shell-metacharacter rejection pass unit tests.

### TASK-002: Implement Pure Protocol Core and Environment Probe/Templates
- **Status**: [x] completed
- **Required**: true
- **Depends On**: TASK-001
- **Wave**: 2
- **Requirements**: REQ-002, REQ-004, REQ-005
- **Target Files**: src/domain/mod.rs, src/domain/protocol.rs, src/domain/env_probe.rs
- **Clean-Context Agent Prompt**: Using #spec:mdsi (`requirements.md` REQ-002/REQ-004/REQ-005 and `design.md` Interfaces), implement MIME selection, SHA-256 anti-loop dedup, framing, multi-peer `EdgeSignal` log classification, `EdgeDebouncer`, dynamic UID/PATH/Wayland/X11 discovery, and unit/hotkey template renderers.
- **Verification Command**: `cargo test --lib domain`
- **Acceptance Checks**: All pure core unit tests pass with zero warnings.

### TASK-003: Implement SSH Mux, Cross-Platform Remote Scripts, Clipboard, and Notifications
- **Status**: [x] completed
- **Required**: true
- **Depends On**: TASK-002
- **Wave**: 3
- **Requirements**: REQ-003, REQ-004, REQ-005, REQ-007
- **Target Files**: src/shell/mod.rs, src/shell/ssh.rs, src/shell/remote_scripts.rs, src/shell/clipboard.rs, src/shell/notify.rs
- **Clean-Context Agent Prompt**: Using #spec:mdsi (`requirements.md` REQ-003/REQ-004/REQ-005/REQ-007), implement per-peer `SshMux`, Linux (Wayland/X11 + `systemd --user`) and macOS (`pbcopy`/`pbpaste`/`osascript` + `launchctl`) remote script builders, local Wayland/X11 clipboard I/O, and `notify-send`/`gdbus`/`osascript` notifications.
- **Verification Command**: `cargo check --lib`
- **Acceptance Checks**: Shell modules compile cleanly with zero warnings.

### TASK-004: Implement Daemon Supervisor and Full CLI (`init`, `doctor`, `install`, `control`)
- **Status**: [x] completed
- **Required**: true
- **Depends On**: TASK-003
- **Wave**: 4
- **Requirements**: REQ-001, REQ-006, REQ-007
- **Target Files**: src/cli/mod.rs, src/cli/control.rs, src/cli/daemon.rs, src/cli/init.rs, src/cli/doctor.rs, src/cli/install.rs, src/main.rs
- **Clean-Context Agent Prompt**: Using #spec:mdsi (`requirements.md` REQ-001/REQ-006/REQ-007 and `design.md` Interfaces), implement `mdsi daemon`, `mdsi on|off|toggle|status|push|pull|autostart`, `mdsi init`, `mdsi doctor`, `mdsi install|uninstall`, and `src/main.rs`.
- **Verification Command**: `cargo clippy --all-targets --all-features -- -D warnings`
- **Acceptance Checks**: Binary `mdsi` compiles with zero clippy warnings.

### TASK-005: Add Property-Based Tests, CLI E2E Tests, OSS Docs, and ADRs
- **Status**: [x] completed
- **Required**: true
- **Depends On**: TASK-004
- **Wave**: 5
- **Requirements**: REQ-001, REQ-002, REQ-003, REQ-004, REQ-005, REQ-006, REQ-007
- **Target Files**: tests/pbt_core.rs, tests/e2e_cli.rs, README.md, CONTRIBUTING.md, SECURITY.md, LICENSE, examples/mdsi.toml, .github/workflows/ci.yml, docs/ARCHITECTURE.md
- **Clean-Context Agent Prompt**: Using #spec:mdsi (`design.md` Correctness Properties PROP-001..PROP-006), implement `tests/pbt_core.rs`, `tests/e2e_cli.rs`, OSS governance files, `examples/mdsi.toml`, CI workflow, and `docs/ARCHITECTURE.md`.
- **Verification Command**: `cargo test --all-targets`
- **Acceptance Checks**: All unit, property-based, and CLI integration tests pass with zero warnings.
