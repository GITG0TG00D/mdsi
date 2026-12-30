# MDSI — Multi Desktop, Single Input

**One mouse, one keyboard, and one shared clipboard across unlimited Linux, macOS, and Windows desktops — with `0 MiB` of background RAM when turned off.**

MDSI wraps [`lan-mouse`](https://github.com/feschber/lan-mouse) with simple `on` / `off` / `toggle` controls and fast, bidirectional **text + PNG screenshot** clipboard sync over SSH.

- **OFF = `0 MiB` RAM / `0%` CPU** — stops local and remote `lan-mouse` services, closes SSH sockets, and completely removes screen-edge capture barriers until you turn it back on.
- **No `ARG_MAX` limits, no cold-SSH lag** — streams raw bytes over a persistent SSH `ControlMaster` socket (`<15 ms` copy/paste).
- **Safe by default** — SHA-256 anti-loop deduplication, password-manager `CLIPBOARD_STATE=sensitive` skip protection, `10 MiB` payload limit, and strict shell-metacharacter validation.
- **Unlimited desktops (`[[peers]]`)** — connect 2, 3, 5, or 10+ desktops in one config with `mdsi peer list|enable|disable|remove`, automatic `lan-mouse` `config.toml` sync (preserving fingerprints), multi-IP fallback, custom SSH keys/ports, and per-peer toggles (`clipboard_enabled`, `manage_remote_service`, `enter_hook`).
- **Works across Linux, macOS, & Windows** — Linux Wayland (`wl-clipboard`), Linux X11 (`xclip`/`xsel`), macOS (`pbcopy`/`pbpaste`/`osascript`/`pngpaste` + `launchctl`), and **Windows 10/11** (OpenSSH + PowerShell `Set-Clipboard`/`System.Windows.Forms.Clipboard` + `schtasks`).

```mermaid
flowchart LR
    A["Machine A\nMain Desktop\n(Linux, macOS, or Windows)"] <-->|"UDP 4242 + SSH\nMouse, Keyboard & Clipboard"| B["Peer 1\nLinux Desktop / Server"]
    A <-->|"UDP 4242 + SSH\nMouse, Keyboard & Clipboard"| C["Peer 2..N\nmacOS / Windows / Linux"]
```

---

## Supported Setups

| Role | Operating System | Display / Clipboard Tools | Service Manager |
| :--- | :--- | :--- | :--- |
| **Machine A** (main host) | Linux, macOS, or Windows 10/11 | `wl-clipboard`/`xclip` (Linux), `pbcopy`/`pbpaste`/`osascript`/`pngpaste` (macOS), PowerShell clipboard (Windows) | `systemd --user` / `launchctl` / `schtasks` |
| **Machine B..N** (unlimited peers) | Linux (COSMIC, GNOME, KDE, Hyprland, Sway, X11) | `wl-clipboard` or `xclip`/`xsel` | `systemd --user` |
| **Machine B..N** (Mac) | macOS | Built-in `pbcopy`/`pbpaste`/`osascript` (optional `pngpaste`) | `launchctl` |
| **Machine B..N** (Windows) | Windows 10/11 | Built-in PowerShell clipboard (text + PNG) | `schtasks` (`MDSI-LanMouse`) |

---

## Step-by-Step Setup From Scratch

If you have never set up a software KVM before, just follow Steps 1–6 in order.

### Step 1: Install Required Packages on Both Computers

**Ubuntu / Debian / Pop!_OS (Linux):**
```bash
sudo apt update
sudo apt install -y openssh-client openssh-server wl-clipboard xclip libnotify-bin
```
*(Install `lan-mouse` from its [GitHub releases](https://github.com/feschber/lan-mouse/releases) or via `cargo install lan-mouse` and make sure it is in `~/.local/bin` or `PATH`.)*

**Fedora (Linux):**
```bash
sudo dnf install -y openssh-clients openssh-server wl-clipboard xclip libnotify
```

**Arch Linux:**
```bash
sudo pacman -S --needed openssh wl-clipboard xclip libnotify
```

**macOS (if Machine B is a Mac, using [Homebrew](https://brew.sh)):**
```bash
brew install lan-mouse
# Optional (faster PNG pull from Mac -> Linux):
brew install pngpaste
```
On macOS, also enable **System Settings -> General -> Sharing -> Remote Login** so SSH works.

**Windows 10/11 (if Machine A or B is Windows):**
- Install `lan-mouse.exe` and make sure it is on your `PATH`.
- Built-in PowerShell handles text and PNG clipboards (no extra clipboard tool needed).
- Enable OpenSSH Client/Server via *Settings -> System -> Optional Features* if connecting over SSH.

---

### Step 2: Build & Install `mdsi` on Machine A

```bash
git clone https://github.com/GITG0TG00D/mdsi.git
cd mdsi
cargo install --path .
```

Make sure Cargo's bin folder is on your `PATH` (if `mdsi --version` says `command not found`, run this and add it to `~/.bashrc` or `~/.zshrc`):
```bash
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
mdsi --version
```

---

### Step 3: Set Up Passwordless SSH (Machine A -> Machine B)

MDSI uses SSH behind the scenes for fast, encrypted clipboard sync and turning Machine B's `lan-mouse` on/off.

1. **Find Machine B's IP address:**
   - On Linux: `hostname -I` (use the first address, e.g. `192.0.2.10`)
   - On macOS: `ipconfig getifaddr en0`
2. **Create an SSH key on Machine A (skip if you already have one):**
   ```bash
   ssh-keygen -t ed25519
   ```
3. **Copy your key to Machine B:**
   ```bash
   ssh-copy-id youruser@192.0.2.10
   ```
4. **Verify it connects without asking for a password:**
   ```bash
   ssh -o BatchMode=yes youruser@192.0.2.10 "echo OK"
   ```
   If it prints `OK`, you're good.

---

### Step 4: Pair `lan-mouse` Once & Open UDP Port `4242`

`lan-mouse` encrypts your mouse/keyboard stream using DTLS certificates. You only have to pair the two machines **once**:

1. **Allow UDP port `4242` through Machine B's firewall** (if enabled):
   - Ubuntu / Debian / Pop!_OS (`ufw`):
     ```bash
     sudo ufw allow 4242/udp
     ```
   - Fedora (`firewalld`):
     ```bash
     sudo firewall-cmd --add-port=4242/udp --permanent && sudo firewall-cmd --reload
     ```
2. **Authorize fingerprints once:** Run `lan-mouse` on both machines briefly (or use `lan-mouse cli authorize-key <fingerprint>`) so each machine trusts the other's certificate. Once authorized, close them — MDSI will manage them from here on out.

---

### Step 5: Initialize, Check, & Install MDSI on Machine A

Replace `youruser@192.0.2.10` with Machine B's real user and IP, and choose which side of your desk Machine B sits on (`left`, `right`, `top`, or `bottom`):

```bash
# 1. Create ~/.config/mdsi/config.toml and install the disabled-by-default service on Machine B
mdsi init --host youruser@192.0.2.10 --position right --print-lan-mouse --bootstrap-remote

# 2. Verify everything works (checks config, display session, binaries, and SSH!)
mdsi doctor

# 3. Install ~/.config/systemd/user/mdsi.service on Machine A (defaults to OFF at boot)
mdsi install
```

Healthy `mdsi doctor` output looks like:
```text
[Pass] config_validation: valid config with 1 enabled peer(s)
[Pass] display_session: Wayland session detected (wayland-1)
[Pass] lan_mouse_binary: found /home/you/.local/bin/lan-mouse
[Pass] clipboard_tools: wl-copy and wl-paste found
[Pass] peer_ssh: youruser@192.0.2.10 reachable (Linux)
```
If anything says `[Fail]`, `mdsi doctor` prints an exact **`HOW TO FIX:`** line right beneath it.

---

### Step 6: Bind a Toggle Shortcut (`Super+Shift+K`)

`mdsi install` prints copy-paste hotkey configs for your desktop. Here's where to put them:

- **Pop!_OS COSMIC:** `~/.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom`
  ```ron
  (modifiers: [Super, Shift], key: "k"): Spawn("/home/you/.local/bin/mdsi toggle"),
  ```
- **Hyprland (`~/.config/hypr/hyprland.conf`):**
  ```conf
  bind = SUPER SHIFT, K, exec, mdsi toggle
  ```
- **Sway (`~/.config/sway/config`):**
  ```conf
  bindsym $mod+Shift+k exec mdsi toggle
  ```
- **GNOME (Ubuntu / Fedora):** *Settings -> Keyboard -> View and Customize Shortcuts -> Custom Shortcuts -> `+`* -> Command: `mdsi toggle`, Shortcut: `Super+Shift+K`.
- **KDE Plasma:** *System Settings -> Keyboard -> Shortcuts -> Add New -> Command or Script* -> `mdsi toggle`, Shortcut: `Meta+Shift+K`.

---

## Everyday Command Cheat Sheet

| Command | What It Does |
| :--- | :--- |
| `mdsi toggle` | Toggle ON/OFF (great for hotkeys) |
| `mdsi on` | Start daemon, SSH mux, remote `lan-mouse`, and clipboard watchers |
| `mdsi off` | Stop everything (**`0 MiB` RAM / `0%` CPU**) |
| `mdsi status` | Show ON/OFF state, autostart, local RSS, and peer SSH status (`--json` supported) |
| `mdsi push` | Manually push your clipboard to Machine B (`--peer <name>` for multi-peer) |
| `mdsi pull` | Manually pull Machine B's clipboard to Machine A (`--peer <name>`) |
| `mdsi autostart on\|off\|status` | Enable/disable starting at login (default: `off`) |
| `mdsi doctor [--offline] [--json]` | Run preflight diagnostics with `HOW TO FIX:` hints |
| `mdsi install [--autostart] [--print-hotkeys]` | Install `mdsi.service` and print hotkey snippets |
| `mdsi peer list\|enable\|disable\|remove` | Manage unlimited desktops (`[[peers]]`) and auto-sync `lan-mouse` |
| `mdsi sync-lan-mouse` | Sync enabled `[[peers]]` into `lan-mouse`'s `config.toml` (preserves fingerprints) |
| `mdsi uninstall` | Stop, disable, and remove `mdsi.service` |

---

## Multi-Machine Example

Want a Linux server on your right **and** a Mac mini on your left? Just add multiple `[[peers]]` entries in `~/.config/mdsi/config.toml` (or run `mdsi init` twice with different `--name` flags):

```bash
mdsi init --name linux-box --host dev@192.0.2.10 --position right --platform linux
mdsi init --name mac-mini  --host dev@192.0.2.20 --position left  --platform macos
```

See [examples/mdsi.toml](examples/mdsi.toml) for a fully commented config file.

---

## Common Gotchas

| Symptom | Quick Fix |
| :--- | :--- |
| `mdsi: command not found` | Add `~/.cargo/bin` and `~/.local/bin` to your `PATH`. |
| Cursor stops at screen edge | Allow `4242/udp` on Machine B and verify `lan-mouse` fingerprints are paired. |
| `peer_ssh` fails in `mdsi doctor` | Run `ssh -o BatchMode=yes user@host "echo OK"` and re-run `ssh-copy-id`. |
| Copy/paste doesn't sync | Ensure `wl-clipboard` (Wayland) or `xclip` (X11) is installed on **both** machines. |
| Not running after reboot | By design! MDSI defaults to OFF (`0 MiB`). Press `Super+Shift+K` or run `mdsi autostart on`. |

For detailed step-by-step fixes, see **[docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md)**.

---

## Documentation

- [Troubleshooting Guide](docs/TROUBLESHOOTING.md)
- [Architecture & Module Map](docs/ARCHITECTURE.md)
- [Architecture Decision Records (ADRs)](docs/adr/)
- [Sample Config (`examples/mdsi.toml`)](examples/mdsi.toml)
- [Contributing](CONTRIBUTING.md)
- [Security Policy](SECURITY.md)

## License

`Apache-2.0` — see [LICENSE](LICENSE).
