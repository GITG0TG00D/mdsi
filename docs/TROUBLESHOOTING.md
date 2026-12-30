# MDSI Troubleshooting Guide

Every common issue formatted as **Symptom -> Why It Happens -> Exact Fix**.

---

## 1. `mdsi: command not found`
- **Why:** Cargo installs binaries into `~/.cargo/bin`, which may not be in your shell's `PATH`.
- **Fix:**
  - **Bash / Zsh:** Add `export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"` to `~/.bashrc` or `~/.zshrc`, then run `source ~/.bashrc`.
  - **Fish:** Run `fish_add_path ~/.local/bin ~/.cargo/bin`.

---

## 2. Cursor Stops at the Screen Edge (Won't Enter Machine B)
- **Why:** One of three things: UDP port `4242` is blocked by a firewall, `lan-mouse` certificates aren't paired yet, or `--position` doesn't match your physical monitor layout.
- **Fix:**
  1. On Machine B, allow UDP `4242`:
     ```bash
     # Ubuntu / Debian / Pop!_OS
     sudo ufw allow 4242/udp
     # Fedora
     sudo firewall-cmd --add-port=4242/udp --permanent && sudo firewall-cmd --reload
     ```
  2. Check that `~/.config/lan-mouse/config.toml` on Machine A has the `[[clients]]` block matching `mdsi init --print-lan-mouse` and that both machines have each other's DTLS fingerprint authorized.
  3. Verify `mdsi status` shows `ON` and `ssh=alive`.

---

## 3. `mdsi doctor` Reports `peer_ssh` Failure
- **Why:** Passwordless SSH isn't set up, SSH server isn't running on Machine B, or Machine B uses a custom SSH port.
- **Fix:**
  1. Test manually:
     ```bash
     ssh -o BatchMode=yes youruser@192.0.2.10 "echo OK"
     ```
  2. If SSH refuses the connection:
     - **Linux:** `sudo systemctl enable --now ssh` (or `sshd` on Fedora/Arch).
     - **macOS:** *System Settings -> General -> Sharing -> Remote Login -> ON*.
     - **Windows:** Enable *OpenSSH Server* in *Optional Features* and run `Start-Service sshd`.
  3. If it asks for a password, run `ssh-copy-id youruser@192.0.2.10`.
  4. For a custom SSH port (e.g. `2222`), re-run `mdsi init --host youruser@192.0.2.10 --ssh-port 2222 --force`.

---

## 4. Mouse Moves Across, But Copy & Paste Doesn't Work
- **Why:** Missing clipboard tool on Machine B, payload larger than `max_clipboard_bytes` (`10 MiB` default), or your password manager marked the entry `CLIPBOARD_STATE=sensitive`.
- **Fix:**
  1. Verify clipboard tools exist on **both** machines:
     - **Wayland:** `which wl-copy wl-paste`
     - **X11:** `which xclip xsel`
     - **macOS:** `pbcopy` and `pbpaste` are built in.
     - **Windows:** Built-in PowerShell clipboard handles text and PNG images automatically.
  2. Test manual sync to see any error directly:
     ```bash
     mdsi push
     mdsi pull
     ```
  3. For large screenshots (>10 MiB), raise `max_clipboard_bytes` in `~/.config/mdsi/config.toml` (up to `67108864` = `64 MiB`).
  4. Password managers intentionally tag copied secrets with `CLIPBOARD_STATE=sensitive` — MDSI skips those **on purpose** to avoid leaking passwords over the network.

---

## 5. Screenshots / PNG Images Don't Paste on macOS
- **Why:** macOS requires `osascript` (built-in) to write `«class PNGf»` images and optionally `pngpaste` to read PNGs back out.
- **Fix:**
  ```bash
  brew install pngpaste
  ```

---

## 6. MDSI Isn't Active After Rebooting
- **Why:** By design, MDSI defaults to **OFF** on boot so idle RAM stays at `0 MiB` and you never have accidental screen-edge barriers.
- **Fix:** Press your hotkey (`Super+Shift+K`) or run `mdsi on`. If you *want* it running automatically at every login:
  ```bash
  mdsi autostart on
  ```

---

## 7. Clean Uninstallation
- **Machine A (main PC):**
  ```bash
  mdsi off
  mdsi uninstall
  rm -rf ~/.config/mdsi
  ```
- **Machine B (Linux):**
  ```bash
  systemctl --user disable --now lan-mouse.service
  rm -f ~/.config/systemd/user/lan-mouse.service
  systemctl --user daemon-reload
  ```
- **Machine B (macOS):**
  ```bash
  launchctl unload -w ~/Library/LaunchAgents/io.mdsi.lan-mouse.plist 2>/dev/null || true
  rm -f ~/Library/LaunchAgents/io.mdsi.lan-mouse.plist
  ```
- **Machine B (Windows):**
  ```powershell
  schtasks /Delete /F /TN "MDSI-LanMouse"
  ```
