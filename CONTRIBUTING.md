# Contributing to MDSI

Thank you for helping make **MDSI (Multi Desktop, Single Input)** simpler, lighter, and easier for humans to maintain.

## Engineering Standards
- `#![forbid(unsafe_code)]` and `#![deny(clippy::unwrap_used, clippy::expect_used)]` across all library and binary code.
- Keep functions concise and readable (`<= 65` non-blank lines, `<= 4` parameters).
- Keep pure logic in `src/domain/` and `src/config/`; keep subprocesses and I/O in `src/shell/` and `src/cli/`.

## Before Opening a PR
```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```
