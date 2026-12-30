# MDSI — Multi Desktop, Single Input

**One mouse, one keyboard, and one shared clipboard across unlimited Linux, macOS, and Windows desktops — with `0 MiB` of background RAM when turned off.**

MDSI wraps [`lan-mouse`](https://github.com/feschber/lan-mouse) with simple `on` / `off` / `toggle` controls and fast, bidirectional **text + PNG screenshot** clipboard sync over SSH.

- **OFF = `0 MiB` RAM / `0%` CPU** — stops local and remote `lan-mouse` services, closes SSH sockets, and completely removes screen-edge capture barriers until you turn it back on.
- **No `ARG_MAX` limits, no cold-SSH lag** — streams raw bytes over a persistent SSH `ControlMaster` socket (`<15 ms` copy/paste).
- **Safe by default** — SHA-256 anti-loop deduplication, password-manager `CLIPBOARD_STATE=sensitive` skip protection, `10 MiB` payload limit, and strict shell-metacharacter validation.
- **Unlimited desktops (`[[peers]]`)** — connect 2, 3, 5, or 10+ desktops in one config with `mdsi peer list|enable|disable|remove`, automatic `lan-mouse` `config.toml` sync (preserving `[authorized_fingerprints]`), multi-IP fallback, custom SSH keys/ports, and per-peer toggles (`clipboard_enabled`, `manage_remote_service`, `enter_hook`).
- **Works across Linux, macOS, & Windows** — Linux Wayland (`wl-clipboard`), Linux X11 (`xclip`/`xsel`), macOS (`pbcopy`/`pbpaste`/`osascript`/`pngpaste` + `launchctl`), and **Windows 10/11** (OpenSSH + PowerShell `Set-Clipboard`/`System.Windows.Forms.Clipboard` + `schtasks`).

---

## Multi-Desktop Desk Topology

MDSI lets you arrange any number of computers around your main desktop using `left`, `right`, `top`, or `bottom`:

```mermaid
flowchart TB
    TOP["win-pc (Windows 10/11)\n192.0.2.30\nposition = \"top\""]
    LEFT["mac-mini (macOS)\n192.0.2.20\nposition = \"left\""]
    CENTER["Main Desktop (Host)\nLinux / macOS / Windows\nRuns mdsi daemon"]
    RIGHT["linux-box (Linux)\n192.0.2.10\nposition = \"right\""]
    BOTTOM["laptop-desk (Linux)\n192.0.2.40\nposition = \"bottom\""]

    CENTER <-->|"UDP 4242 + SSH"| TOP
    CENTER <-->|"UDP 4242 + SSH"| LEFT
    CENTER <-->|"UDP 4242 + SSH"| RIGHT
    CENTER <-->|"UDP 4242 + SSH"| BOTTOM
```

---

## Supported Setups

| Role | Operating System | Display / Clipboard Tools | Service Manager |
| :--- | :--- | :--- | :--- |
| **Machine A** (main host) | Linux, macOS, or Windows 10/11 | `wl-clipboard`/`xclip` (Linux), `pbcopy`/`pbpaste`/`osascript`/`pngpaste` (macOS), PowerShell clipboard (Windows) | `systemd --user` / `launchctl` (`io.mdsi.controller`) / `schtasks` (`MDSI-Controller`) |
| **Machine B..N** (unlimited peers) | Linux (COSMIC, GNOME, KDE, Hyprland, Sway, X11) | `wl-clipboard` or `xclip`/`xsel` | `systemd --user` |
| **Machine B..N** (Mac) | macOS | Built-in `pbcopy`/`pbpaste`/`osascript` (optional `pngpaste`) | `launchctl` (`io.mdsi.lan-mouse`) |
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

**macOS (using [Homebrew](https://brew.sh)):**
```bash
brew install lan-mouse
# Optional (faster PNG pull from Mac -> Linux):
brew install pngpaste
```
On macOS, also enable **System Settings -> General -> Sharing -> Remote Login** so SSH works.

**Windows 10/11:**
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
   - On Windows (PowerShell): `(Get-NetIPAddress -AddressFamily IPv4).IPAddress`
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

`lan-mouse` encrypts your mouse and keyboard stream using **DTLS certificates**. You only have to open port `4242/udp` and pair the two machines **once**. After that, MDSI keeps `lan-mouse`'s `config.toml` in sync while **preserving your trusted fingerprints**.

#### 4A. Open UDP Port `4242` on Every Peer Firewall

Run the command for **each peer's operating system**:

- **Linux — Ubuntu / Debian / Pop!_OS (`ufw`):**
  ```bash
  sudo ufw allow 4242/udp
  sudo ufw status
  ```
- **Linux — Fedora / RHEL (`firewalld`):**
  ```bash
  sudo firewall-cmd --add-port=4242/udp --permanent
  sudo firewall-cmd --reload
  sudo firewall-cmd --list-ports
  ```
- **macOS (Application Firewall):**
  - Open *System Settings -> Network -> Firewall -> Options...*
  - If the firewall is enabled, allow `lan-mouse` to accept incoming connections.
  - Or via Terminal (replace the path with `which lan-mouse`):
    ```bash
    sudo /usr/libexec/ApplicationFirewall/socketfilterfw --add "$(which lan-mouse)"
    sudo /usr/libexec/ApplicationFirewall/socketfilterfw --unblockapp "$(which lan-mouse)"
    ```
- **Windows 10/11 (PowerShell as Administrator):**
  ```powershell
  New-NetFirewallRule `
    -DisplayName "lan-mouse UDP 4242" `
    -Direction Inbound `
    -Protocol UDP `
    -LocalPort 4242 `
    -Action Allow
  ```

#### 4B. Pair DTLS Fingerprints (Desktop UI *or* Headless SSH)

Each machine generates a unique DTLS certificate the first time `lan-mouse` runs. Each machine must trust the other machine's fingerprint.

**Option 1 — Desktop UI (easiest when you have a screen):**
1. Run `lan-mouse` on **both** Machine A and Machine B.
2. Copy Machine A's certificate fingerprint shown in the UI, paste/authorize it on Machine B.
3. Copy Machine B's certificate fingerprint, paste/authorize it on Machine A.
4. Close both windows — MDSI will manage them from now on.

**Option 2 — Headless / SSH (no UI required):**
1. Print each machine's fingerprint (run `lan-mouse daemon` briefly if no certificate exists yet):
   ```bash
   # On Machine A:
   lan-mouse cli list-fingerprints
   # On Machine B (or over SSH):
   ssh youruser@192.0.2.10 "lan-mouse cli list-fingerprints"
   ```
   *(If your `lan-mouse` build uses a different subcommand, run `lan-mouse cli --help` or inspect `~/.config/lan-mouse/lan-mouse.pem` with `openssl x509 -in ~/.config/lan-mouse/lan-mouse.pem -noout -fingerprint -sha256`.)*
2. Add the **other** machine's fingerprint to `[authorized_fingerprints]` in `lan-mouse`'s config file:
   - **Linux / macOS:** `~/.config/lan-mouse/config.toml`
   - **Windows:** `%APPDATA%\lan-mouse\config.toml`

Example `~/.config/lan-mouse/config.toml` (Linux / macOS):
```toml
[authorized_fingerprints]
"AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99" = "linux-box"

[[clients]]
hostname = "192.0.2.10"
port = 4242
position = "right"
activate_on_startup = true
```

Example `%APPDATA%\lan-mouse\config.toml` (Windows):
```toml
[authorized_fingerprints]
"11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00" = "main-desktop"

[[clients]]
hostname = "192.0.2.1"
port = 4242
position = "left"
activate_on_startup = true
```

> **Safe to re-sync:** When you run `mdsi sync-lan-mouse` (or whenever `auto_sync_lan_mouse_config = true`), MDSI only updates the `[[clients]]` entries derived from your enabled `[[peers]]` and **never deletes** your `[authorized_fingerprints]` table.

---

### Step 5: Initialize, Check, & Install MDSI on Machine A

Replace `youruser@192.0.2.10` with Machine B's real user and IP, and choose which side of your desk Machine B sits on (`left`, `right`, `top`, or `bottom`):

```bash
# 1. Create ~/.config/mdsi/config.toml and install the disabled-by-default service on Machine B
mdsi init --host youruser@192.0.2.10 --position right --print-lan-mouse --bootstrap-remote

# 2. Verify everything works (checks config, display session, binaries, and SSH!)
mdsi doctor

# 3. Install the local MDSI service on Machine A (defaults to OFF at boot)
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

## Onboarding Additional Peers (Multi-Machine)

You can add unlimited desktops across Linux, macOS, and Windows:

```bash
# 1. Add each peer with a unique --name and desk --position
mdsi init --name linux-box --host dev@192.0.2.10 --position right --platform linux --bootstrap-remote
mdsi init --name mac-mini  --host dev@192.0.2.20 --position left  --platform macos --bootstrap-remote
mdsi init --name win-pc    --host dev@192.0.2.30 --position top   --platform windows

# 2. Inspect all configured peers
mdsi peer list
mdsi peer list --json

# 3. Enable, disable, or remove a peer at any time
mdsi peer disable win-pc
mdsi peer enable win-pc
mdsi peer remove win-pc

# 4. Sync enabled [[peers]] into lan-mouse's config.toml (preserves [authorized_fingerprints])
mdsi sync-lan-mouse
```

See [examples/mdsi.toml](examples/mdsi.toml) for a fully commented config file.

---

## Everyday Command Cheat Sheet

| Command | What It Does |
| :--- | :--- |
| `mdsi toggle` | Toggle ON/OFF (great for hotkeys) |
| `mdsi on` | Start daemon, SSH mux, remote `lan-mouse`, and clipboard watchers |
| `mdsi off` | Stop everything (**`0 MiB` RAM / `0%` CPU**) |
| `mdsi status` | Show ON/OFF state, autostart, local RSS, and peer SSH status (`--json`, `--probe-remote`) |
| `mdsi push [--peer <name>]` | Manually push your clipboard to a peer |
| `mdsi pull [--peer <name>]` | Manually pull a peer's clipboard to Machine A |
| `mdsi autostart on\|off\|status` | Enable/disable starting at login (default: `off`) |
| `mdsi doctor [--offline] [--json]` | Run preflight diagnostics with `HOW TO FIX:` hints |
| `mdsi install [--autostart] [--print-hotkeys]` | Install local MDSI service and print hotkey snippets |
| `mdsi peer list\|enable\|disable\|remove` | Manage unlimited desktops (`[[peers]]`) |
| `mdsi sync-lan-mouse` | Sync enabled `[[peers]]` into `lan-mouse` `config.toml` (preserves fingerprints) |
| `mdsi uninstall` | Stop, disable, and remove the local MDSI service |

---

## Common Gotchas

| Symptom | Quick Fix |
| :--- | :--- |
| `mdsi: command not found` | Add `~/.cargo/bin` and `~/.local/bin` to your `PATH`. |
| Cursor stops at screen edge | Allow `4242/udp` on the peer and verify `lan-mouse` fingerprints are paired. |
| `peer_ssh` fails in `mdsi doctor` | Run `ssh -o BatchMode=yes user@host "echo OK"` and re-run `ssh-copy-id`. |
| Copy/paste doesn't sync | Ensure `wl-clipboard` (Wayland) or `xclip` (X11) is installed on **both** machines. |
| Highlighted text doesn't sync | On Linux, `Ctrl+C`/`Ctrl+Shift+C` writes `CLIPBOARD`; highlight-only writes `PRIMARY` (see Troubleshooting). |
| Not running after reboot | By design! MDSI defaults to OFF (`0 MiB`). Press `Super+Shift+K` or run `mdsi autostart on`. |

For detailed step-by-step fixes, see **[docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md)**.

---

## Documentation

- [Troubleshooting Guide](docs/TROUBLESHOOTING.md)
- [Architecture & Module Map (`v0.2.4`)](docs/ARCHITECTURE.md)
- [Architecture Decision Records (ADRs)](docs/adr/)
- [Sample Config (`examples/mdsi.toml`)](examples/mdsi.toml)
- [Contributing](CONTRIBUTING.md)
- [Security Policy](SECURITY.md)

## License

`Apache-2.0` — see [LICENSE](LICENSE).
