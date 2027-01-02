# MDSI Troubleshooting Guide

Every common issue formatted as **Symptom -> Why -> Fix**.

---

## 1. `mdsi: command not found`
- **Symptom:** Running `mdsi` prints `command not found`.
- **Why:** Cargo installs binaries into `~/.cargo/bin`, and `lan-mouse` often lives in `~/.local/bin`, which may not be in your shell's `PATH`.
- **Fix:**
  - **Bash / Zsh:** Add `export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"` to `~/.bashrc` or `~/.zshrc`, then run `source ~/.bashrc`.
  - **Fish:** Run `fish_add_path ~/.local/bin ~/.cargo/bin`.

---

## 2. Cursor Stops at the Screen Edge (Won't Enter Peer)
- **Symptom:** Mouse hits the monitor border and does not cross to Machine B.
- **Why:** UDP port `4242` is blocked by a firewall, `lan-mouse` DTLS certificates aren't paired yet, or `--position` doesn't match your physical monitor layout.
- **Fix:**
  1. Allow UDP `4242` on the peer:
     - **Ubuntu / Debian / Pop!_OS (`ufw`):**
       ```bash
       sudo ufw allow 4242/udp
       ```
     - **Fedora / RHEL (`firewalld`):**
       ```bash
       sudo firewall-cmd --add-port=4242/udp --permanent && sudo firewall-cmd --reload
       ```
     - **Windows (PowerShell as Administrator):**
       ```powershell
       New-NetFirewallRule -DisplayName "lan-mouse UDP 4242" -Direction Inbound -Protocol UDP -LocalPort 4242 -Action Allow
       ```
  2. Run `mdsi sync-lan-mouse` and confirm `~/.config/lan-mouse/config.toml` (or `%APPDATA%\lan-mouse\config.toml` on Windows) has both the `[[clients]]` block and the peer's DTLS fingerprint under `[authorized_fingerprints]`.
  3. Verify `mdsi status` shows `ON` and `ssh=alive`.

---

## 3. `"releasing capture: not connected"` or DTLS Fingerprint Mismatch
- **Symptom:** Live logs show `"releasing capture: not connected"` or DTLS handshake/authorization errors when your cursor touches the edge.
- **Why:** The peer's `lan-mouse` is either not running, unreachable on UDP `4242`, or does not recognize your host's DTLS certificate fingerprint in `[authorized_fingerprints]`.
- **Fix:**
  1. Watch the live logs to confirm the exact error:
     ```bash
     journalctl --user -u mdsi.service -f
     ```
  2. Confirm both machines have each other's **SHA-256 DTLS fingerprint** under `[authorized_fingerprints]` in `~/.config/lan-mouse/config.toml` (or `%APPDATA%\lan-mouse\config.toml`).
  3. Restart MDSI after updating fingerprints:
     ```bash
     mdsi off && mdsi on
     ```

---

## 4. Reading Live `lan-mouse` DTLS & Edge Logs
- **Symptom:** You want to see in real time whether `lan-mouse` is connecting, authorizing DTLS, or firing edge-enter/leave events.
- **Why:** `mdsi daemon` supervises `lan-mouse` as a child process under `systemd --user` on Linux.
- **Fix:** Follow the live unit log:
  ```bash
  journalctl --user -u mdsi.service -f
  ```
  Look for edge events (cursor entering/leaving peer IP), DTLS handshake messages, and clipboard `pushed`/`pulled` status lines.

---

## 5. Highlighted Terminal Text (`PRIMARY`) vs `Ctrl+C` / `Ctrl+Shift+C` (`CLIPBOARD`) on Linux
- **Symptom:** Highlighting text in a Linux terminal works with middle-click locally, but does not always sync on copy.
- **Why:** Linux has two separate selections:
  - **`CLIPBOARD`** — written by `Ctrl+C`, `Ctrl+Shift+C`, or `wl-copy`. Live-watched by `wl-paste --watch`.
  - **`PRIMARY`** — written just by highlighting text with the mouse. It is **not** always updated by `Ctrl+C`, so MDSI checks `PRIMARY` as a fallback when pulling back to local (tracked via `last_primary_clip.sha256` to avoid duplicate overwrites).
- **Fix:**
  - For instant live broadcast to all peers, use **`Ctrl+C`** (apps) or **`Ctrl+Shift+C`** (terminals).
  - For highlighted-only terminal text, let your cursor return across the screen edge (or run `mdsi pull --peer <name>`).

---

## 6. `wl-copy`, `wl-paste`, or `lan-mouse` Not Found Over Non-Login SSH
- **Symptom:** Commands work in your interactive terminal, but fail when MDSI invokes them over SSH.
- **Why:** Non-login SSH sessions often have a minimal `PATH` that excludes `~/.local/bin` and `~/.cargo/bin`.
- **Fix:**
  1. Test what SSH actually sees:
     ```bash
     ssh youruser@192.0.2.10 'echo "$PATH"; which wl-copy wl-paste lan-mouse'
     ```
  2. Either set explicit paths in `~/.config/mdsi/config.toml` under `[general]`:
     ```toml
     lan_mouse_bin = "/home/you/.local/bin/lan-mouse"
     wl_copy_bin = "/usr/bin/wl-copy"
     wl_paste_bin = "/usr/bin/wl-paste"
     ```
     or symlink the binaries into `/usr/local/bin` on the peer.

---

## 7. `mdsi doctor` Reports `peer_ssh` Failure
- **Symptom:** `mdsi doctor` shows `[Fail] peer_ssh`.
- **Why:** Passwordless SSH isn't set up, the SSH server isn't running on the peer, or the peer uses a custom SSH port.
- **Fix:**
  1. Test manually:
     ```bash
     ssh -o BatchMode=yes youruser@192.0.2.10 "echo OK"
     ```
  2. If SSH refuses the connection:
     - **Linux:** `sudo systemctl enable --now ssh` (or `sshd` on Fedora/Arch).
     - **macOS:** *System Settings -> General -> Sharing -> Remote Login -> ON*.
     - **Windows:** Enable *OpenSSH Server* in *Optional Features* and run `Start-Service sshd` (Admin PowerShell).
  3. If it asks for a password, run `ssh-copy-id youruser@192.0.2.10`.
  4. For a custom SSH port (e.g. `2222`), re-run `mdsi init --host youruser@192.0.2.10 --ssh-port 2222 --force`.

---

## 8. macOS Accessibility / Input Monitoring Permissions
- **Symptom:** `lan-mouse` connects to the Mac, or runs locally on macOS, but mouse movement or keystrokes do nothing.
- **Why:** macOS blocks synthetic input and global keyboard/mouse monitoring unless explicitly granted in Privacy & Security settings.
- **Fix:**
  1. Open *System Settings -> Privacy & Security*.
  2. Grant permission to `lan-mouse` (and your terminal app if launched from it) under **both**:
     - **Accessibility**
     - **Input Monitoring**
  3. Restart `lan-mouse` (`mdsi off && mdsi on`).

---

## 9. Windows OpenSSH & PowerShell Clipboard Setup
- **Symptom:** Windows peer connects slowly, SSH fails, or clipboard sync doesn't work on Windows 10/11.
- **Why:** OpenSSH Server isn't started/enabled on Windows, or `lan-mouse.exe` isn't on the system `PATH`.
- **Fix:**
  1. Open **PowerShell as Administrator** and enable OpenSSH Server:
     ```powershell
     Add-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0
     Start-Service sshd
     Set-Service -Name sshd -StartupType Automatic
     ```
  2. Allow SSH (`TCP 22`) and `lan-mouse` (`UDP 4242`) in Windows Firewall:
     ```powershell
     New-NetFirewallRule -DisplayName "lan-mouse UDP 4242" -Direction Inbound -Protocol UDP -LocalPort 4242 -Action Allow
     ```
  3. Ensure `lan-mouse.exe` is in a folder on your Windows `PATH` (e.g. `%USERPROFILE%\.local\bin`).
  4. Test built-in PowerShell clipboard locally: `Get-Clipboard` and `Set-Clipboard -Value "test"`.

---

## 10. Mouse Moves Across, But Copy & Paste Doesn't Work
- **Symptom:** Input works, clipboard does not transfer.
- **Why:** Missing clipboard tool on the peer, payload larger than `max_clipboard_bytes` (`10 MiB` default), or your password manager marked the entry `CLIPBOARD_STATE=sensitive`.
- **Fix:**
  1. Verify clipboard tools exist on **both** machines:
     - **Wayland:** `which wl-copy wl-paste`
     - **X11:** `which xclip xsel`
     - **macOS:** `pbcopy` and `pbpaste` are built in (run `brew install pngpaste` for PNG pull).
     - **Windows:** Built-in PowerShell clipboard handles text and PNG images automatically.
  2. Test manual sync to see any error directly:
     ```bash
     mdsi push --peer <name>
     mdsi pull --peer <name>
     ```
  3. For large screenshots (>10 MiB), raise `max_clipboard_bytes` in `~/.config/mdsi/config.toml` (up to `67108864` = `64 MiB`).
  4. Password managers tag secrets with `CLIPBOARD_STATE=sensitive` — MDSI skips those **on purpose** to avoid leaking passwords over the network.

---

## 11. MDSI Isn't Active After Rebooting
- **Symptom:** After reboot, pressing against the screen edge does nothing.
- **Why:** By design, MDSI defaults to **OFF** on boot so idle RAM stays at `0 MiB` and you never have accidental screen-edge barriers.
- **Fix:** Press your hotkey (`Super+Shift+K`) or run `mdsi on`. If you *want* it running automatically at every login:
  ```bash
  mdsi autostart on
  ```

---

## 12. Pop!_OS 24.04 / COSMIC Multi-Monitor Kick-Back (`"compositor released mouse"`)
- **Symptom:** Cursor crosses onto the peer monitor, but moving 1 pixel back immediately kicks you back to your PC. Logs show:
  ```text
  INFO lan_mouse::capture] client 0 acknowledged the connection!
  WARN input_capture::layer_shell] compositor released mouse
  ```
- **Why:** On COSMIC Wayland (`cosmic-comp`), `lan-mouse` falls back to a 1-pixel `Layer::Overlay` edge strip and requires `cosmic-comp` to move keyboard focus onto that strip before `lock_pointer` activates. When your previous focus was on a different monitor and the edge monitor is empty, `cosmic-comp` can leave keyboard focus unset so the pointer never locks.
- **Fix:** Upgrade to **MDSI `v0.3.4` or newer** and restart (`mdsi off && mdsi on`). MDSI detects COSMIC directly from the Wayland registry (`cosmic_*` / `zcosmic_*` globals, working even under `systemd --user` when `XDG_CURRENT_DESKTOP` is unset), manages dense Wayland object IDs with `delete_id` recycling, and automatically sends a `< 0.5 ms` transient `1x1` `Layer::Top` focus handoff over the Wayland socket so stock `lan-mouse`'s `Layer::Overlay` strip locks cleanly even when the outer monitor has zero open windows.

---

## 13. Clean Uninstallation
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
