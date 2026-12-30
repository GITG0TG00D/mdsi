# Brainstorm Brief — `dssi`

- **Ticket:** `TICKET-001`
- **Spec Slug:** `dssi`
- **Workflow Variant:** `quick-spec`

## Bounded Contexts
1. **Config & Validation (`src/config/`):** Multi-peer `[[peers]]` TOML schema and shell-safe validation.
2. **Protocol Core (`src/domain/protocol.rs`):** MIME selection, SHA-256 anti-loop dedup, framed transfer, multi-peer `lan-mouse` log parsing, and debouncing.
3. **Environment Probe & Templates (`src/domain/env_probe.rs`):** Dynamic UID, `PATH`, Wayland/X11 session detection, and unit/hotkey template rendering.
4. **Cross-Platform Shell (`src/shell/` & `src/cli/`):** Per-peer SSH `ControlMaster`, Linux Wayland/X11 & macOS clipboard/lifecycle scripts, portable notifications, and onboarding commands (`init`, `doctor`, `install`, `uninstall`).
