# ADR 0003: Cross-Platform Linux and macOS Peer Adapters

- **Status:** Accepted
- **Date:** 2026-12-29

## Context
Users commonly pair a primary Linux workstation with either another Linux PC/server (Wayland or X11) or a macOS machine.

## Decision
Keep all remote OS differences isolated in `src/shell/remote_scripts.rs`:
- **Linux:** `wl-copy`/`wl-paste` on Wayland with automatic `xclip`/`xsel` X11 fallback and `systemctl --user`.
- **macOS:** `pbcopy`/`pbpaste` for text, `osascript` `«class PNGf»` / `pngpaste` for `image/png`, and `launchctl` (`~/Library/LaunchAgents/io.mdsi.lan-mouse.plist` with `RunAtLoad=false`).

## Consequences
- **Positive:** Single small binary with zero platform-specific crate bloat.
- **Negative:** Remote clipboard pull for PNG on macOS requires optional `pngpaste` (plain text works out of the box).
