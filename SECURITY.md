# Security Policy

## Threat Model & Design Invariants
- **Strict Shell Token Validation:** `peer.name`, `peer.host`, and `peer.user` only allow `[A-Za-z0-9._-]`.
- **No `ARG_MAX` or Command-Line Secrets:** Clipboard payloads stream over SSH stdin into `umask 077` temporary files inside tmpfs and are deleted immediately after transfer.
- **Sensitive Clipboard Protection:** When `CLIPBOARD_STATE` is `sensitive` or `nil` (supported by password managers), `dssi` skips transmission.
- **Bounded Payloads:** Transfers exceeding `general.max_clipboard_bytes` (default `10 MiB`) are rejected.
- **No Persistent Clipboard History:** Only a single SHA-256 digest (`last_clip.sha256`) is stored in `$XDG_RUNTIME_DIR/dssi/` (`0700`) for anti-loop deduplication.

## Reporting a Vulnerability
Please report security issues privately via GitHub Security Advisories rather than opening a public issue.
