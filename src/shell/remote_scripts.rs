use crate::domain::protocol::MimeKind;
use crate::shell::ssh::RemoteOs;

/// Returns the remote shell command to start the peer's `lan-mouse` service.
pub fn remote_start_cmd(os: RemoteOs) -> &'static str {
    match os {
        RemoteOs::Linux => "systemctl --user start lan-mouse.service",
        RemoteOs::Macos => {
            "launchctl start io.mdsi.lan-mouse 2>/dev/null || \
             launchctl load -w ~/Library/LaunchAgents/io.mdsi.lan-mouse.plist 2>/dev/null"
        }
        RemoteOs::Windows => "schtasks /Run /TN \"MDSI-LanMouse\" >NUL 2>&1",
    }
}

/// Returns the remote shell command to stop the peer's `lan-mouse` service.
pub fn remote_stop_cmd(os: RemoteOs) -> &'static str {
    match os {
        RemoteOs::Linux => "systemctl --user stop lan-mouse.service",
        RemoteOs::Macos => {
            "launchctl stop io.mdsi.lan-mouse 2>/dev/null; \
             pkill -x lan-mouse 2>/dev/null || true"
        }
        RemoteOs::Windows => "taskkill /IM lan-mouse.exe /F >NUL 2>&1 || exit /b 0",
    }
}

/// Returns the remote shell command to check if `lan-mouse` is active.
pub fn remote_is_active_cmd(os: RemoteOs) -> &'static str {
    match os {
        RemoteOs::Linux => "systemctl --user is-active lan-mouse.service",
        RemoteOs::Macos => "pgrep -x lan-mouse >/dev/null 2>&1 && echo active || echo inactive",
        RemoteOs::Windows => {
            "powershell -NoProfile -NonInteractive -Command \
             \"if (Get-Process lan-mouse -ErrorAction SilentlyContinue) { 'active' } else { 'inactive' }\""
        }
    }
}

/// Builds the remote shell script to push stdin bytes into the peer's clipboard.
pub fn remote_push_script(os: RemoteOs, mime: MimeKind) -> String {
    let mime_str = mime.as_str();
    match os {
        RemoteOs::Linux => format!(
            "umask 077; D=\"/run/user/$(id -u)\"; F=\"$D/.mdsi-clip.$$\"; \
             export PATH=\"$HOME/.local/bin:$PATH\"; cat > \"$F\" && \
             W=$(ls \"$D\"/wayland-* 2>/dev/null | grep -v '\\.lock$' | sort | head -n1); \
             if [ -n \"$W\" ] && command -v wl-copy >/dev/null 2>&1; then \
               WAYLAND_DISPLAY=\"$(basename \"$W\")\" XDG_RUNTIME_DIR=\"$D\" \
               wl-copy --type '{mime_str}' < \"$F\" >/dev/null 2>&1; \
             elif command -v xclip >/dev/null 2>&1; then \
               DISPLAY=\"${{DISPLAY:-:0}}\" xclip -selection clipboard -t '{mime_str}' -i < \"$F\" >/dev/null 2>&1; \
             elif command -v xsel >/dev/null 2>&1 && [ '{mime_str}' != 'image/png' ]; then \
               DISPLAY=\"${{DISPLAY:-:0}}\" xsel --clipboard --input < \"$F\" >/dev/null 2>&1; \
             fi; rm -f \"$F\""
        ),
        RemoteOs::Macos => match mime {
            MimeKind::TextUtf8 => {
                "umask 077; F=\"${TMPDIR:-/tmp}/.mdsi-clip.$$\"; cat > \"$F\" && pbcopy < \"$F\"; rm -f \"$F\""
                    .to_string()
            }
            MimeKind::ImagePng => {
                "umask 077; F=\"${TMPDIR:-/tmp}/.mdsi-clip.$$\"; cat > \"$F\" && \
                 osascript -e \"set the clipboard to (read (POSIX file \\\"$F\\\") as «class PNGf»)\" >/dev/null 2>&1; \
                 rm -f \"$F\""
                    .to_string()
            }
        },
        RemoteOs::Windows => match mime {
            MimeKind::TextUtf8 => {
                "powershell -NoProfile -NonInteractive -Command \
                 \"[Console]::InputEncoding=[Text.Encoding]::UTF8; \
                 $t=[Console]::In.ReadToEnd(); Set-Clipboard -Value $t\""
                    .to_string()
            }
            MimeKind::ImagePng => {
                "powershell -NoProfile -NonInteractive -Command \
                 \"Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
                 $ms=New-Object IO.MemoryStream; [Console]::OpenStandardInput().CopyTo($ms); \
                 $ms.Position=0; $img=[Drawing.Image]::FromStream($ms); \
                 [Windows.Forms.Clipboard]::SetImage($img); $img.Dispose(); $ms.Dispose()\""
                    .to_string()
            }
        },
    }
}

const LINUX_PULL_SCRIPT: &str = "umask 077; D=\"/run/user/$(id -u)\"; export PATH=\"$HOME/.local/bin:$PATH\"; \
             W=$(ls \"$D\"/wayland-* 2>/dev/null | grep -v '\\.lock$' | sort | head -n1); \
             if [ -n \"$W\" ] && command -v wl-paste >/dev/null 2>&1; then \
               export WAYLAND_DISPLAY=\"$(basename \"$W\")\" XDG_RUNTIME_DIR=\"$D\"; \
               T=$(wl-paste --list-types 2>/dev/null); P=\"\"; \
               if [ -z \"$T\" ]; then T=$(wl-paste --primary --list-types 2>/dev/null); P=\"--primary\"; fi; \
               M=\"\"; \
               if printf '%s\\n' \"$T\" | grep -qx 'image/png' && ! printf '%s\\n' \"$T\" | grep -qx 'text/html'; then M='image/png'; \
               elif printf '%s\\n' \"$T\" | grep -qEx 'text/plain;charset=utf-8|UTF8_STRING|text/plain|TEXT|STRING'; then M='text/plain;charset=utf-8'; \
               elif printf '%s\\n' \"$T\" | grep -qx 'image/png'; then M='image/png'; fi; \
               if [ -z \"$M\" ]; then printf 'EMPTY\\n'; exit 0; fi; \
               F=\"$D/.mdsi-out.$$\"; wl-paste $P --no-newline --type \"$M\" > \"$F\" 2>/dev/null; \
               S=$(wc -c < \"$F\" | tr -d ' '); \
               if [ \"$S\" = \"0\" ] && [ -z \"$P\" ]; then \
                 T=$(wl-paste --primary --list-types 2>/dev/null); M=\"\"; \
                 if printf '%s\\n' \"$T\" | grep -qEx 'text/plain;charset=utf-8|UTF8_STRING|text/plain|TEXT|STRING'; then M='text/plain;charset=utf-8'; fi; \
                 if [ -n \"$M\" ]; then wl-paste --primary --no-newline --type \"$M\" > \"$F\" 2>/dev/null; S=$(wc -c < \"$F\" | tr -d ' '); fi; \
               fi; \
               if [ \"$S\" = \"0\" ]; then rm -f \"$F\"; printf 'EMPTY\\n'; exit 0; fi; \
               printf 'DATA %s %s\\n' \"$M\" \"$S\"; cat \"$F\"; rm -f \"$F\"; \
             elif command -v xclip >/dev/null 2>&1; then \
               export DISPLAY=\"${DISPLAY:-:0}\"; F=\"$D/.mdsi-out.$$\"; \
               xclip -selection clipboard -o > \"$F\" 2>/dev/null; \
               S=$(wc -c < \"$F\" | tr -d ' '); \
               if [ \"$S\" = \"0\" ]; then xclip -selection primary -o > \"$F\" 2>/dev/null; S=$(wc -c < \"$F\" | tr -d ' '); fi; \
               if [ \"$S\" = \"0\" ]; then rm -f \"$F\"; printf 'EMPTY\\n'; exit 0; fi; \
               printf 'DATA text/plain;charset=utf-8 %s\\n' \"$S\"; cat \"$F\"; rm -f \"$F\"; \
             else printf 'EMPTY\\n'; fi";

const MACOS_PULL_SCRIPT: &str = "umask 077; F=\"${TMPDIR:-/tmp}/.mdsi-out.$$\"; \
             if command -v pngpaste >/dev/null 2>&1 && pngpaste \"$F\" 2>/dev/null; then \
               S=$(wc -c < \"$F\" | tr -d ' '); printf 'DATA image/png %s\\n' \"$S\"; cat \"$F\"; rm -f \"$F\"; exit 0; \
             fi; \
             pbpaste > \"$F\" 2>/dev/null; \
             S=$(wc -c < \"$F\" | tr -d ' '); \
             if [ \"$S\" = \"0\" ]; then rm -f \"$F\"; printf 'EMPTY\\n'; exit 0; fi; \
             printf 'DATA text/plain;charset=utf-8 %s\\n' \"$S\"; cat \"$F\"; rm -f \"$F\"";

const WINDOWS_PULL_SCRIPT: &str = "powershell -NoProfile -NonInteractive -Command \
             \"Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
             $out=[Console]::OpenStandardOutput(); \
             if ([Windows.Forms.Clipboard]::ContainsImage()) { \
               $img=[Windows.Forms.Clipboard]::GetImage(); $ms=New-Object IO.MemoryStream; \
               $img.Save($ms,[Drawing.Imaging.ImageFormat]::Png); $b=$ms.ToArray(); \
               $h=[Text.Encoding]::ASCII.GetBytes('DATA image/png '+$b.Length+\"`n\"); \
               $out.Write($h,0,$h.Length); $out.Write($b,0,$b.Length); \
               $img.Dispose(); $ms.Dispose(); exit 0 } \
             $t=Get-Clipboard -Raw -ErrorAction SilentlyContinue; \
             if (-not $t) { $e=[Text.Encoding]::ASCII.GetBytes(\"EMPTY`n\"); $out.Write($e,0,$e.Length); exit 0 } \
             $b=[Text.Encoding]::UTF8.GetBytes($t); \
             $h=[Text.Encoding]::ASCII.GetBytes('DATA text/plain;charset=utf-8 '+$b.Length+\"`n\"); \
             $out.Write($h,0,$h.Length); $out.Write($b,0,$b.Length)\"";

/// Builds the remote shell script to emit a framed clipboard payload (`EMPTY\n` or `DATA <mime> <len>\n...`).
pub fn remote_pull_script(os: RemoteOs) -> &'static str {
    match os {
        RemoteOs::Linux => LINUX_PULL_SCRIPT,
        RemoteOs::Macos => MACOS_PULL_SCRIPT,
        RemoteOs::Windows => WINDOWS_PULL_SCRIPT,
    }
}

/// Returns a remote shell script to pull Linux `PRIMARY` selection text as a framed payload.
pub fn remote_pull_primary_script(os: RemoteOs) -> Option<&'static str> {
    match os {
        RemoteOs::Linux => Some(
            "umask 077; D=\"/run/user/$(id -u)\"; export PATH=\"$HOME/.local/bin:$PATH\"; \
             W=$(ls \"$D\"/wayland-* 2>/dev/null | grep -v '\\.lock$' | sort | head -n1); \
             if [ -n \"$W\" ] && command -v wl-paste >/dev/null 2>&1; then \
               export WAYLAND_DISPLAY=\"$(basename \"$W\")\" XDG_RUNTIME_DIR=\"$D\"; \
               T=$(wl-paste --primary --list-types 2>/dev/null); \
               if ! printf '%s\\n' \"$T\" | grep -qEx 'text/plain;charset=utf-8|UTF8_STRING|text/plain|TEXT|STRING'; then printf 'EMPTY\\n'; exit 0; fi; \
               F=\"$D/.mdsi-pri.$$\"; wl-paste --primary --no-newline --type 'text/plain;charset=utf-8' > \"$F\" 2>/dev/null; \
               S=$(wc -c < \"$F\" | tr -d ' '); \
               if [ \"$S\" = \"0\" ]; then rm -f \"$F\"; printf 'EMPTY\\n'; exit 0; fi; \
               printf 'DATA text/plain;charset=utf-8 %s\\n' \"$S\"; cat \"$F\"; rm -f \"$F\"; \
             elif command -v xclip >/dev/null 2>&1; then \
               export DISPLAY=\"${DISPLAY:-:0}\"; F=\"$D/.mdsi-pri.$$\"; \
               xclip -selection primary -o > \"$F\" 2>/dev/null; \
               S=$(wc -c < \"$F\" | tr -d ' '); \
               if [ \"$S\" = \"0\" ]; then rm -f \"$F\"; printf 'EMPTY\\n'; exit 0; fi; \
               printf 'DATA text/plain;charset=utf-8 %s\\n' \"$S\"; cat \"$F\"; rm -f \"$F\"; \
             else printf 'EMPTY\\n'; fi",
        ),
        RemoteOs::Macos | RemoteOs::Windows => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_linux_macos_and_windows_scripts() {
        let mac_png = remote_push_script(RemoteOs::Macos, MimeKind::ImagePng);
        assert!(mac_png.contains("osascript"));
        assert!(mac_png.contains("PNGf"));

        let lin_text = remote_push_script(RemoteOs::Linux, MimeKind::TextUtf8);
        assert!(lin_text.contains("wl-copy"));
        assert!(!lin_text.contains("</dev/null"));
        assert!(lin_text.contains("xclip"));
        assert!(lin_text.contains("xsel"));

        let lin_pull = remote_pull_script(RemoteOs::Linux);
        assert!(lin_pull.contains("--primary"));
        assert!(remote_pull_primary_script(RemoteOs::Linux).is_some());
        assert!(remote_pull_primary_script(RemoteOs::Macos).is_none());

        let win_text = remote_push_script(RemoteOs::Windows, MimeKind::TextUtf8);
        assert!(win_text.contains("Set-Clipboard"));
        let win_png = remote_push_script(RemoteOs::Windows, MimeKind::ImagePng);
        assert!(win_png.contains("Windows.Forms.Clipboard"));

        assert!(remote_start_cmd(RemoteOs::Macos).contains("launchctl"));
        assert!(remote_start_cmd(RemoteOs::Windows).contains("schtasks"));
        assert!(remote_stop_cmd(RemoteOs::Linux).contains("systemctl --user stop"));
    }
}
