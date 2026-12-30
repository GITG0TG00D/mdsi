# TICKET-001: MDSI v0.1.0 — Open-Source Software KVM & Clipboard Bridge

- **Status:** In Progress
- **License:** `Apache-2.0`
- **Target CLI:** `mdsi` (**Multi Desktop, Single Input**)

## Problem Statement
Engineers running a primary Linux workstation alongside a secondary Linux desktop/homelab or macOS machine need a lightweight software KVM that:
1. Consumes **zero idle RAM and CPU** when turned off (no always-on barriers or background listeners).
2. Supports **bidirectional text and `image/png` clipboard sync** over SSH without `ARG_MAX` limits, cold-handshake latency, or ping-pong loops.
3. Works cleanly across **Linux Wayland, Linux X11, and macOS peers** with guided onboarding (`init`, `doctor`, `install`, `uninstall`).

## Non-Goals
- Replacing `lan-mouse` with a heavy Qt/C++ GUI stack.
- Storing secrets, passwords, or clipboard history on disk.
