# ADR 0001: Zero-Idle Daemon Lifecycle

- **Status:** Accepted
- **Date:** 2026-12-29

## Context
Software KVM daemons that run 24/7 consume background RAM and leave invisible screen-edge capture barriers active even when the secondary machine is asleep or unused.

## Decision
MDSI defaults to **OFF** at login (`mdsi.service` disabled until enabled via `mdsi autostart on`). When `mdsi off` runs, all local child processes (`lan-mouse`, `wl-paste --watch`), remote `lan-mouse` services, and SSH `ControlMaster` sockets are stopped cleanly so idle RAM drops to `0 MiB`.

## Consequences
- **Positive:** Zero idle overhead and zero accidental cursor jumps when working single-machine.
- **Negative:** Users toggle MDSI on (`Super+Shift+K` or `mdsi on`) when starting dual-machine work (or opt into `mdsi autostart on`).
