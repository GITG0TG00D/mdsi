use crate::domain::protocol::MimeKind;
use crate::shell::ssh::RemoteOs;

/// Returns the remote shell command to start the peer's `lan-mouse` service.
pub fn remote_start_cmd(os: RemoteOs) -> &'static str {
    match os {
        RemoteOs::Linux => "systemctl --user start lan-mouse.service",
        RemoteOs::Macos => {
            "launchctl start io.dssi.lan-mouse 2>/dev/null || \
             launchctl load -w ~/Library/LaunchAgents/io.dssi.lan-mouse.plist 2>/dev/null"
        }
    }
}

/// Returns the remote shell command to stop the peer's `lan-mouse` service.
pub fn remote_stop_cmd(os: RemoteOs) -> &'static str {
    match os {
        RemoteOs::Linux => "systemctl --user stop lan-mouse.service",
        RemoteOs::Macos => {
            "launchctl stop io.dssi.lan-mouse 2>/dev/null; \
             pkill -x lan-mouse 2>/dev/null || true"
        }
    }
}

/// Returns the remote shell command to check if `lan-mouse` is active.
pub fn remote_is_active_cmd(os: RemoteOs) -> &'static str {
    match os {
        RemoteOs::Linux => "systemctl --user is-active lan-mouse.service",
        RemoteOs::Macos => "pgrep -x lan-mouse >/dev/null 2>&1 && echo active || echo inactive",
    }
}

/// Builds the remote shell script to push stdin bytes into the peer's clipboard.
pub fn remote_push_script(os: RemoteOs, mime: MimeKind) -> String {
    let mime_str = mime.as_str();
    match os {
        RemoteOs::Linux => format!(
            "umask 077; D=\"/run/user/$(id -u)\"; F=\"$D/.dssi-clip.$$\"; \
             export PATH=\"$HOME/.local/bin:$PATH\"; cat > \"$F\" && \
             W=$(ls \"$D\"/wayland-* 2>/dev/null | grep -v '\\.lock$' | sort | head -n1); \
             if [ -n \"$W\" ] && command -v wl-copy >/dev/null 2>&1; then \
               WAYLAND_DISPLAY=\"$(basename \"$W\")\" XDG_RUNTIME_DIR=\"$D\" \
               wl-copy --type '{mime_str}' < \"$F\" </dev/null >/dev/null 2>&1; \
             elif command -v xclip >/dev/null 2>&1; then \
               DISPLAY=\"${{DISPLAY:-:0}}\" xclip -selection clipboard -t '{mime_str}' -i < \"$F\" >/dev/null 2>&1; \
             elif command -v xsel >/dev/null 2>&1 && [ '{mime_str}' != 'image/png' ]; then \
               DISPLAY=\"${{DISPLAY:-:0}}\" xsel --clipboard --input < \"$F\" >/dev/null 2>&1; \
             fi; rm -f \"$F\""
        ),
        RemoteOs::Macos => match mime {
            MimeKind::TextUtf8 => {
                "umask 077; F=\"${TMPDIR:-/tmp}/.dssi-clip.$$\"; cat > \"$F\" && pbcopy < \"$F\"; rm -f \"$F\""
                    .to_string()
            }
            MimeKind::ImagePng => {
                "umask 077; F=\"${TMPDIR:-/tmp}/.dssi-clip.$$\"; cat > \"$F\" && \
                 osascript -e \"set the clipboard to (read (POSIX file \\\"$F\\\") as «class PNGf»)\" >/dev/null 2>&1; \
                 rm -f \"$F\""
                    .to_string()
            }
        },
    }
}

/// Builds the remote shell script to emit a framed clipboard payload (`EMPTY\n` or `DATA <mime> <len>\n...`).
pub fn remote_pull_script(os: RemoteOs) -> &'static str {
    match os {
        RemoteOs::Linux => {
            "umask 077; D=\"/run/user/$(id -u)\"; export PATH=\"$HOME/.local/bin:$PATH\"; \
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
               F=\"$D/.dssi-out.$$\"; wl-paste $P --no-newline --type \"$M\" > \"$F\" 2>/dev/null; \
               S=$(wc -c < \"$F\" | tr -d ' '); printf 'DATA %s %s\\n' \"$M\" \"$S\"; cat \"$F\"; rm -f \"$F\"; \
             elif command -v xclip >/dev/null 2>&1; then \
               export DISPLAY=\"${DISPLAY:-:0}\"; F=\"$D/.dssi-out.$$\"; \
               xclip -selection clipboard -o > \"$F\" 2>/dev/null; \
               S=$(wc -c < \"$F\" | tr -d ' '); \
               if [ \"$S\" = \"0\" ]; then rm -f \"$F\"; printf 'EMPTY\\n'; exit 0; fi; \
               printf 'DATA text/plain;charset=utf-8 %s\\n' \"$S\"; cat \"$F\"; rm -f \"$F\"; \
             else printf 'EMPTY\\n'; fi"
        }
        RemoteOs::Macos => {
            "umask 077; F=\"${TMPDIR:-/tmp}/.dssi-out.$$\"; \
             if command -v pngpaste >/dev/null 2>&1 && pngpaste \"$F\" 2>/dev/null; then \
               S=$(wc -c < \"$F\" | tr -d ' '); printf 'DATA image/png %s\\n' \"$S\"; cat \"$F\"; rm -f \"$F\"; exit 0; \
             fi; \
             pbpaste > \"$F\" 2>/dev/null; \
             S=$(wc -c < \"$F\" | tr -d ' '); \
             if [ \"$S\" = \"0\" ]; then rm -f \"$F\"; printf 'EMPTY\\n'; exit 0; fi; \
             printf 'DATA text/plain;charset=utf-8 %s\\n' \"$S\"; cat \"$F\"; rm -f \"$F\""
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_linux_and_macos_scripts() {
        let mac_png = remote_push_script(RemoteOs::Macos, MimeKind::ImagePng);
        assert!(mac_png.contains("osascript"));
        assert!(mac_png.contains("PNGf"));

        let lin_text = remote_push_script(RemoteOs::Linux, MimeKind::TextUtf8);
        assert!(lin_text.contains("wl-copy"));
        assert!(lin_text.contains("xclip"));
        assert!(lin_text.contains("xsel"));

        assert!(remote_start_cmd(RemoteOs::Macos).contains("launchctl"));
        assert!(remote_stop_cmd(RemoteOs::Linux).contains("systemctl --user stop"));
    }
}
