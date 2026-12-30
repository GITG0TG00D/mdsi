# ADR 0002: SSH ControlMaster Framed Clipboard Transport

- **Status:** Accepted
- **Date:** 2026-12-29

## Context
Passing clipboard data as base64 command-line arguments hits `ARG_MAX` limits on large text/images, and opening a fresh SSH connection per edge crossing adds `200-300 ms` latency.

## Decision
DSSI multiplexes clipboard transfers over a per-peer SSH `ControlMaster` socket (`$XDG_RUNTIME_DIR/dssi/ssh-<peer>.sock`) and streams raw bytes over stdin/stdout using a length-prefixed frame (`EMPTY\n` or `DATA <mime> <byte_len>\n<raw_bytes>`) backed by `umask 077` temporary files deleted immediately after copy.

## Consequences
- **Positive:** Sub-15 ms transfers, binary `image/png` support up to `max_clipboard_bytes` (`10 MiB` default), and zero shell-escaping bugs.
- **Negative:** Requires passwordless SSH key authentication between Machine A and Machine B.
