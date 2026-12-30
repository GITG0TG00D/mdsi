# DSSI — Dual Setup, Single Input

**Zero-idle-RAM software KVM controller and cross-platform clipboard bridge for `lan-mouse`.**

DSSI wraps [`lan-mouse`](https://github.com/feschber/lan-mouse) with on-demand `on`/`off`/`toggle` lifecycle control and fast, bidirectional UTF-8 text + `image/png` clipboard sync over multiplexed SSH `ControlMaster` sockets.

- **OFF = `0 MiB` RAM / `0%` CPU** — stops local and remote `lan-mouse` services, closes SSH sockets, and removes screen-edge capture barriers completely.
- **Cross-platform peers** — works with **Linux Wayland** (`wl-clipboard`: COSMIC, Hyprland, Sway, KDE, GNOME), **Linux X11** (`xclip`/`xsel`), and **macOS** (`pbcopy`/`pbpaste`/`osascript`/`pngpaste` + `launchctl`).
- **Safe & fast** — SHA-256 anti-loop deduplication, `CLIPBOARD_STATE=sensitive` skip protection, `10 MiB` payload bound, and zero `ARG_MAX` limits.

## 60-Second Quickstart

```bash
# 1. Configure your first peer
dssi init --host dev@192.0.2.10 --position right --print-lan-mouse

# 2. Verify dependencies, display session, and SSH reachability
dssi doctor

# 3. Install user systemd unit (defaults to OFF on boot) and print hotkey snippets
dssi install

# 4. Toggle on/off anytime
dssi toggle
```

## CLI Reference

```text
dssi on                                  Start daemon, SSH mux, and clipboard watchers
dssi off                                 Stop everything (0 MiB idle RAM)
dssi toggle                              Toggle ON/OFF (bind to Super+Shift+K)
dssi status [--json] [--probe-remote]    Inspect status and local RSS
dssi push [--peer <NAME>]                Push local clipboard to peer
dssi pull [--peer <NAME>]                Pull peer clipboard to local machine
dssi autostart <on|off|status>           Toggle boot autostart (default: off)
dssi init --host [user@]host [OPTIONS]   Add or update a peer in config.toml
dssi doctor [--offline] [--json]         Preflight checks with HOW TO FIX hints
dssi install [--autostart] [--print-hotkeys]
dssi uninstall
```

## Documentation

- [Architecture & Module Map](docs/ARCHITECTURE.md)
- [Contributing](CONTRIBUTING.md)
- [Security Policy](SECURITY.md)
- [Sample Config](examples/dssi.toml)

## License

`Apache-2.0` — see [LICENSE](LICENSE).
