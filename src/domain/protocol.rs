use sha2::{Digest, Sha256};

use crate::error::MdsiError;

/// Supported clipboard MIME kinds for cross-platform sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MimeKind {
    ImagePng,
    TextUtf8,
}

impl MimeKind {
    /// Returns the canonical Wayland MIME type string.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ImagePng => "image/png",
            Self::TextUtf8 => "text/plain;charset=utf-8",
        }
    }

    /// Parses a canonical or plain MIME type string.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "image/png" => Some(Self::ImagePng),
            "text/plain;charset=utf-8" | "text/plain" | "UTF8_STRING" | "TEXT" | "STRING" => {
                Some(Self::TextUtf8)
            }
            _ => None,
        }
    }
}

/// Cursor edge-crossing direction emitted by `lan-mouse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeDirection {
    EnteredRemote,
    ReturnedLocal,
}

/// Parsed edge event including optional peer client index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeSignal {
    pub direction: EdgeDirection,
    pub peer_index: Option<usize>,
}

/// Selects the best MIME type from a list offered by the clipboard backend.
pub fn select_best_mime(offered: &[String]) -> Option<MimeKind> {
    let has_png = offered.iter().any(|s| s.trim() == "image/png");
    let has_html = offered.iter().any(|s| s.trim() == "text/html");
    let has_text = offered.iter().any(|s| {
        matches!(
            s.trim(),
            "text/plain;charset=utf-8" | "UTF8_STRING" | "text/plain" | "TEXT" | "STRING"
        )
    });

    if has_png && !has_html {
        Some(MimeKind::ImagePng)
    } else if has_text {
        Some(MimeKind::TextUtf8)
    } else if has_png {
        Some(MimeKind::ImagePng)
    } else {
        None
    }
}

/// Computes a lowercase hex SHA-256 digest over `(mime, payload)` for anti-loop dedup.
pub fn compute_clip_digest(mime: MimeKind, payload: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(mime.as_str().as_bytes());
    hasher.update([0u8]);
    hasher.update(payload);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Returns `true` when clipboard content should be synchronized.
pub fn should_sync_clipboard(
    clip_state_env: Option<&str>,
    payload: &[u8],
    last_digest: Option<&str>,
    current_digest: &str,
) -> bool {
    if payload.is_empty() {
        return false;
    }
    if matches!(clip_state_env, Some("nil") | Some("sensitive")) {
        return false;
    }
    last_digest != Some(current_digest)
}

/// Encodes a framed clipboard payload (`DATA <mime> <len>\n<raw_bytes>`).
pub fn encode_clip_frame(
    mime: MimeKind,
    payload: &[u8],
    max_bytes: usize,
) -> Result<Vec<u8>, MdsiError> {
    if payload.len() > max_bytes {
        return Err(MdsiError::PayloadTooLarge {
            size: payload.len(),
            max: max_bytes,
        });
    }
    let header = format!("DATA {} {}\n", mime.as_str(), payload.len());
    let mut buf = Vec::with_capacity(header.len() + payload.len());
    buf.extend_from_slice(header.as_bytes());
    buf.extend_from_slice(payload);
    Ok(buf)
}

/// Decodes a framed clipboard response (`EMPTY\n` or `DATA <mime> <len>\n<raw_bytes>`).
pub fn decode_clip_frame(
    raw: &[u8],
    max_bytes: usize,
) -> Result<Option<(MimeKind, Vec<u8>)>, MdsiError> {
    if raw == b"EMPTY\n" || raw == b"EMPTY" || raw.is_empty() {
        return Ok(None);
    }
    let Some(nl_pos) = raw.iter().position(|&b| b == b'\n') else {
        return Err(MdsiError::Protocol("missing frame header newline".into()));
    };
    let header = std::str::from_utf8(&raw[..nl_pos])
        .map_err(|_| MdsiError::Protocol("non-UTF-8 frame header".into()))?;
    let mut parts = header.split(' ');
    if parts.next() != Some("DATA") {
        return Err(MdsiError::Protocol("expected DATA header".into()));
    }
    let mime_str = parts
        .next()
        .ok_or_else(|| MdsiError::Protocol("missing MIME in frame header".into()))?;
    let mime = MimeKind::parse(mime_str)
        .ok_or_else(|| MdsiError::Protocol(format!("unsupported MIME '{mime_str}'")))?;
    let len_str = parts
        .next()
        .ok_or_else(|| MdsiError::Protocol("missing byte length in frame header".into()))?;
    let byte_len: usize = len_str
        .parse()
        .map_err(|_| MdsiError::Protocol("invalid byte length in frame header".into()))?;
    if byte_len > max_bytes {
        return Err(MdsiError::PayloadTooLarge {
            size: byte_len,
            max: max_bytes,
        });
    }
    let body = &raw[nl_pos + 1..];
    if body.len() != byte_len {
        return Err(MdsiError::Protocol(format!(
            "frame body length mismatch: header={byte_len} actual={}",
            body.len()
        )));
    }
    Ok(Some((mime, body.to_vec())))
}

fn extract_trailing_index(line: &str, marker: &str) -> Option<usize> {
    let idx = line.find(marker)?;
    let rest = line[idx + marker.len()..].trim_start();
    let token = rest.split_whitespace().next()?;
    token.parse::<usize>().ok()
}

/// Classifies a single stdout/stderr log line from `lan-mouse`.
pub fn classify_lan_mouse_log(line: &str) -> Option<EdgeSignal> {
    if line.contains("entering client") {
        return Some(EdgeSignal {
            direction: EdgeDirection::EnteredRemote,
            peer_index: extract_trailing_index(line, "entering client"),
        });
    }
    if line.contains("sending Leave event to client") {
        return Some(EdgeSignal {
            direction: EdgeDirection::ReturnedLocal,
            peer_index: extract_trailing_index(line, "sending Leave event to client"),
        });
    }
    if line.contains("releasing capture: left remote client")
        || line.contains("releasing capture: release-bind pressed")
        || line.contains("compositor released mouse")
        || line.contains("entered this device")
    {
        return Some(EdgeSignal {
            direction: EdgeDirection::ReturnedLocal,
            peer_index: None,
        });
    }
    None
}

/// Suppresses duplicate edge events fired within `debounce_ms`.
#[derive(Debug, Clone)]
pub struct EdgeDebouncer {
    debounce_ms: u128,
    last_entered_ms: Option<u128>,
    last_returned_ms: Option<u128>,
}

impl EdgeDebouncer {
    pub fn new(debounce_ms: u64) -> Self {
        Self {
            debounce_ms: u128::from(debounce_ms),
            last_entered_ms: None,
            last_returned_ms: None,
        }
    }

    pub fn allow(&mut self, direction: EdgeDirection, now_ms: u128) -> bool {
        let slot = match direction {
            EdgeDirection::EnteredRemote => &mut self.last_entered_ms,
            EdgeDirection::ReturnedLocal => &mut self.last_returned_ms,
        };
        if let Some(prev) = *slot {
            if now_ms.saturating_sub(prev) < self.debounce_ms {
                return false;
            }
        }
        *slot = Some(now_ms);
        true
    }
}

/// Coalesces `lan-mouse` log events into COSMIC focus-handoff pulse decisions.
#[derive(Debug, Clone, Default)]
pub struct CosmicFocusTrigger {
    last_pulse_ms: Option<u128>,
    suppress_ack_until_ms: Option<u128>,
}

impl CosmicFocusTrigger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Updates trigger state from a `lan-mouse` log line and returns `true` if `mdsi` should pulse.
    pub fn observe_line(&mut self, line: &str, now_ms: u128) -> bool {
        if line.contains("releasing capture: not connected")
            || line.contains("compositor released mouse")
        {
            self.last_pulse_ms = None;
            return false;
        }
        if line.contains("sending Leave event to client")
            || line.contains("releasing capture: left remote client")
            || line.contains("releasing capture: release-bind pressed")
        {
            self.suppress_ack_until_ms = Some(now_ms.saturating_add(150));
            return false;
        }
        if line.contains("entering client") {
            self.suppress_ack_until_ms = None;
            self.last_pulse_ms = Some(now_ms);
            return true;
        }
        if line.contains("acknowledged the connection") {
            if self
                .suppress_ack_until_ms
                .is_some_and(|until| now_ms <= until)
            {
                return false;
            }
            if self
                .last_pulse_ms
                .is_some_and(|prev| now_ms.saturating_sub(prev) < 50)
            {
                return false;
            }
            self.last_pulse_ms = Some(now_ms);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multi_peer_edge_signals() {
        assert_eq!(
            classify_lan_mouse_log("[INFO lan_mouse::service] entering client 2 ..."),
            Some(EdgeSignal {
                direction: EdgeDirection::EnteredRemote,
                peer_index: Some(2),
            })
        );
        assert_eq!(
            classify_lan_mouse_log("[INFO lan_mouse::capture] sending Leave event to client 1"),
            Some(EdgeSignal {
                direction: EdgeDirection::ReturnedLocal,
                peer_index: Some(1),
            })
        );
        assert_eq!(
            classify_lan_mouse_log(
                "[INFO lan_mouse::emulation] releasing capture: 192.0.2.1:4242 entered this device"
            ),
            Some(EdgeSignal {
                direction: EdgeDirection::ReturnedLocal,
                peer_index: None,
            })
        );
        assert_eq!(
            classify_lan_mouse_log(
                "[INFO lan_mouse::capture] releasing capture: release-bind pressed"
            ),
            Some(EdgeSignal {
                direction: EdgeDirection::ReturnedLocal,
                peer_index: None,
            })
        );
    }

    #[test]
    fn mime_selection_handles_png_and_rich_text() {
        let screenshot = vec!["image/png".to_string(), "text/plain".to_string()];
        assert_eq!(select_best_mime(&screenshot), Some(MimeKind::ImagePng));

        let rich = vec![
            "text/html".to_string(),
            "text/plain;charset=utf-8".to_string(),
            "image/png".to_string(),
        ];
        assert_eq!(select_best_mime(&rich), Some(MimeKind::TextUtf8));
    }

    #[test]
    fn cosmic_focus_trigger_coalesces_and_suppresses_leave_ack() {
        let mut trig = CosmicFocusTrigger::new();

        // Initial enter pulses immediately; Ack 2ms later is coalesced.
        assert!(trig.observe_line("[INFO lan_mouse::service] entering client 0 ...", 1000));
        assert!(!trig.observe_line("[INFO lan_mouse::capture] client 0 acknowledged the connection!", 1002));

        // Re-entry Ack 200ms later (after compositor released mouse) pulses.
        assert!(trig.observe_line("[INFO lan_mouse::capture] client 0 acknowledged the connection!", 1202));

        // Leave suppresses the Leave-reply Ack for 150ms.
        assert!(!trig.observe_line("[INFO lan_mouse::capture] sending Leave event to client 0", 1400));
        assert!(!trig.observe_line("[INFO lan_mouse::capture] client 0 acknowledged the connection!", 1403));

        // After the suppression window expires, Ack pulses again.
        assert!(trig.observe_line("[INFO lan_mouse::capture] client 0 acknowledged the connection!", 1600));

        // compositor released mouse resets cooldown so even an immediate retry pulses.
        assert!(!trig.observe_line("[WARN input_capture::layer_shell] compositor released mouse", 1605));
        assert!(trig.observe_line("[INFO lan_mouse::capture] client 0 acknowledged the connection!", 1610));
    }
}
