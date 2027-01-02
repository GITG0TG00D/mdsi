//! Minimal pure-Rust Wayland wire protocol encoder/decoder for transient
//! `wlr-layer-shell` focus pulses on COSMIC Wayland (`cosmic-comp`).

pub const WL_DISPLAY_ID: u32 = 1;
pub const WL_REGISTRY_ID: u32 = 2;
pub const INIT_SYNC_ID: u32 = 3;
pub const COMPOSITOR_ID: u32 = 4;
pub const LAYER_SHELL_ID: u32 = 5;

const ZWLR_LAYER_TOP: u32 = 2;
const KEYBOARD_INTERACTIVITY_EXCLUSIVE: u32 = 1;
const MAX_MSG_SIZE: usize = 65_536;

/// Bound global object names and versions discovered from `wl_registry`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistryGlobals {
    pub compositor: Option<(u32, u32)>,
    pub layer_shell: Option<(u32, u32)>,
    pub has_cosmic_protocol: bool,
}

/// Returns `true` for Wayland global interfaces advertised by `cosmic-comp`.
pub fn is_cosmic_global_interface(interface: &str) -> bool {
    interface.starts_with("cosmic_") || interface.starts_with("zcosmic_")
}

/// Five consecutive Wayland object IDs used for a single focus pulse cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PulseIds {
    pub surface_id: u32,
    pub region_id: u32,
    pub layer_surface_id: u32,
    pub sync_map_id: u32,
    pub sync_unmap_id: u32,
}

impl PulseIds {
    /// Allocates 5 consecutive Wayland object IDs starting at `*next_id`.
    pub fn allocate(next_id: &mut u32) -> Self {
        let base = *next_id;
        *next_id = base.saturating_add(5);
        Self {
            surface_id: base,
            region_id: base + 1,
            layer_surface_id: base + 2,
            sync_map_id: base + 3,
            sync_unmap_id: base + 4,
        }
    }
}

/// Decoded Wayland server-to-client events relevant to focus pulsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaylandWireEvent {
    RegistryGlobal {
        name: u32,
        interface: String,
        version: u32,
    },
    SyncDone {
        callback_id: u32,
    },
    DisplayError {
        object_id: u32,
        code: u32,
        message: String,
    },
    Ignored,
}

fn encode_msg(out: &mut Vec<u8>, sender_id: u32, opcode: u16, payload: &[u8]) {
    let total_len = 8usize + payload.len();
    let word1 = ((total_len as u32) << 16) | u32::from(opcode);
    out.extend_from_slice(&sender_id.to_ne_bytes());
    out.extend_from_slice(&word1.to_ne_bytes());
    out.extend_from_slice(payload);
}

fn encode_wl_str(out: &mut Vec<u8>, text: &str) {
    let raw_len = text.len() + 1;
    out.extend_from_slice(&(raw_len as u32).to_ne_bytes());
    out.extend_from_slice(text.as_bytes());
    out.push(0);
    let pad = (4 - (raw_len % 4)) % 4;
    for _ in 0..pad {
        out.push(0);
    }
}

fn read_u32_ne(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(u32::from_ne_bytes(arr))
}

fn read_wl_str(bytes: &[u8], offset: &mut usize) -> Option<String> {
    let len = read_u32_ne(bytes, *offset)? as usize;
    *offset += 4;
    if len == 0 {
        return Some(String::new());
    }
    let padded = (len + 3) & !3;
    let slice = bytes.get(*offset..*offset + len - 1)?;
    *offset += padded;
    Some(String::from_utf8_lossy(slice).into_owned())
}

/// Builds the initial `wl_display.get_registry` + `wl_display.sync` batch.
pub fn build_registry_discovery_batch() -> Vec<u8> {
    let mut out = Vec::with_capacity(24);
    encode_msg(&mut out, WL_DISPLAY_ID, 1, &WL_REGISTRY_ID.to_ne_bytes());
    encode_msg(&mut out, WL_DISPLAY_ID, 0, &INIT_SYNC_ID.to_ne_bytes());
    out
}

fn encode_bind(out: &mut Vec<u8>, name: u32, iface: &str, ver_and_id: (u32, u32)) {
    let mut payload = Vec::with_capacity(16 + iface.len() + 4);
    payload.extend_from_slice(&name.to_ne_bytes());
    encode_wl_str(&mut payload, iface);
    payload.extend_from_slice(&ver_and_id.0.to_ne_bytes());
    payload.extend_from_slice(&ver_and_id.1.to_ne_bytes());
    encode_msg(out, WL_REGISTRY_ID, 0, &payload);
}

/// Builds the `wl_registry.bind` batch for `wl_compositor` and `zwlr_layer_shell_v1`.
pub fn build_bind_globals_batch(globals: &RegistryGlobals) -> Option<Vec<u8>> {
    let (comp_name, comp_ver) = globals.compositor?;
    let (ls_name, ls_ver) = globals.layer_shell?;
    let mut out = Vec::with_capacity(96);
    encode_bind(
        &mut out,
        comp_name,
        "wl_compositor",
        (comp_ver.clamp(1, 4), COMPOSITOR_ID),
    );
    encode_bind(
        &mut out,
        ls_name,
        "zwlr_layer_shell_v1",
        (ls_ver.clamp(1, 4), LAYER_SHELL_ID),
    );
    Some(out)
}

/// Builds the transient 1x1 `Layer::Top` `Exclusive` surface map + sync batch.
pub fn build_focus_pulse_map_batch(ids: &PulseIds) -> Vec<u8> {
    let mut out = Vec::with_capacity(192);
    // wl_compositor.create_surface / create_region
    encode_msg(&mut out, COMPOSITOR_ID, 0, &ids.surface_id.to_ne_bytes());
    encode_msg(&mut out, COMPOSITOR_ID, 1, &ids.region_id.to_ne_bytes());
    // wl_surface.set_input_region(empty_region) + wl_region.destroy
    encode_msg(&mut out, ids.surface_id, 5, &ids.region_id.to_ne_bytes());
    encode_msg(&mut out, ids.region_id, 0, &[]);

    // zwlr_layer_shell_v1.get_layer_surface(id, surface, output=0, Layer::Top, "mdsi-focus")
    let mut gls = Vec::with_capacity(32);
    gls.extend_from_slice(&ids.layer_surface_id.to_ne_bytes());
    gls.extend_from_slice(&ids.surface_id.to_ne_bytes());
    gls.extend_from_slice(&0u32.to_ne_bytes());
    gls.extend_from_slice(&ZWLR_LAYER_TOP.to_ne_bytes());
    encode_wl_str(&mut gls, "mdsi-focus");
    encode_msg(&mut out, LAYER_SHELL_ID, 0, &gls);

    // set_size(1, 1), set_exclusive_zone(-1), set_keyboard_interactivity(Exclusive)
    let mut size_p = Vec::with_capacity(8);
    size_p.extend_from_slice(&1u32.to_ne_bytes());
    size_p.extend_from_slice(&1u32.to_ne_bytes());
    encode_msg(&mut out, ids.layer_surface_id, 0, &size_p);
    encode_msg(
        &mut out,
        ids.layer_surface_id,
        2,
        &(-1i32).to_ne_bytes(),
    );
    encode_msg(
        &mut out,
        ids.layer_surface_id,
        4,
        &KEYBOARD_INTERACTIVITY_EXCLUSIVE.to_ne_bytes(),
    );
    encode_msg(&mut out, ids.surface_id, 6, &[]);
    encode_msg(&mut out, WL_DISPLAY_ID, 0, &ids.sync_map_id.to_ne_bytes());
    out
}

/// Builds the destroy + sync batch to tear down a transient focus pulse surface.
pub fn build_focus_pulse_unmap_batch(ids: &PulseIds) -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    encode_msg(&mut out, ids.layer_surface_id, 7, &[]);
    encode_msg(&mut out, ids.surface_id, 0, &[]);
    encode_msg(&mut out, WL_DISPLAY_ID, 0, &ids.sync_unmap_id.to_ne_bytes());
    out
}

/// Pops and decodes the next Wayland event packet from `buf`, if a full packet is buffered.
pub fn pop_wayland_event(
    buf: &mut Vec<u8>,
    awaited_sync_id: u32,
) -> Result<Option<WaylandWireEvent>, String> {
    if buf.len() < 8 {
        return Ok(None);
    }
    let sender_id = read_u32_ne(buf, 0).ok_or_else(|| "short header".to_string())?;
    let word1 = read_u32_ne(buf, 4).ok_or_else(|| "short header".to_string())?;
    let opcode = (word1 & 0xffff) as u16;
    let size = (word1 >> 16) as usize;
    if !(8..=MAX_MSG_SIZE).contains(&size) || !size.is_multiple_of(4) {
        return Err(format!("invalid Wayland message size: {size}"));
    }
    if buf.len() < size {
        return Ok(None);
    }
    let pkt: Vec<u8> = buf.drain(0..size).collect();
    if sender_id == WL_DISPLAY_ID && opcode == 0 {
        let mut off = 8;
        let object_id = read_u32_ne(&pkt, off).unwrap_or(0);
        off += 4;
        let code = read_u32_ne(&pkt, off).unwrap_or(0);
        off += 4;
        let message = read_wl_str(&pkt, &mut off).unwrap_or_default();
        return Ok(Some(WaylandWireEvent::DisplayError {
            object_id,
            code,
            message,
        }));
    }
    if sender_id == WL_REGISTRY_ID && opcode == 0 {
        let mut off = 8;
        let name = read_u32_ne(&pkt, off).unwrap_or(0);
        off += 4;
        let interface = read_wl_str(&pkt, &mut off).unwrap_or_default();
        let version = read_u32_ne(&pkt, off).unwrap_or(0);
        return Ok(Some(WaylandWireEvent::RegistryGlobal {
            name,
            interface,
            version,
        }));
    }
    if sender_id == awaited_sync_id && opcode == 0 {
        return Ok(Some(WaylandWireEvent::SyncDone {
            callback_id: sender_id,
        }));
    }
    Ok(Some(WaylandWireEvent::Ignored))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_wl_strings_with_4_byte_padding() {
        let mut out = Vec::new();
        encode_wl_str(&mut out, "ab");
        // len = 3 (including NUL) -> 4-byte length + "ab\0\0" = 8 bytes
        assert_eq!(out.len(), 8);
        assert_eq!(read_u32_ne(&out, 0), Some(3));
        let mut off = 0;
        assert_eq!(read_wl_str(&out, &mut off).as_deref(), Some("ab"));
        assert_eq!(off, 8);
    }

    #[test]
    fn decodes_registry_global_sync_and_error() {
        let mut buf = Vec::new();
        let mut g_payload = Vec::new();
        g_payload.extend_from_slice(&43u32.to_ne_bytes());
        encode_wl_str(&mut g_payload, "zwlr_layer_shell_v1");
        g_payload.extend_from_slice(&5u32.to_ne_bytes());
        encode_msg(&mut buf, WL_REGISTRY_ID, 0, &g_payload);
        encode_msg(&mut buf, INIT_SYNC_ID, 0, &0u32.to_ne_bytes());

        let mut e_payload = Vec::new();
        e_payload.extend_from_slice(&1u32.to_ne_bytes());
        e_payload.extend_from_slice(&2u32.to_ne_bytes());
        encode_wl_str(&mut e_payload, "boom");
        encode_msg(&mut buf, WL_DISPLAY_ID, 0, &e_payload);

        assert_eq!(
            pop_wayland_event(&mut buf, INIT_SYNC_ID).ok().flatten(),
            Some(WaylandWireEvent::RegistryGlobal {
                name: 43,
                interface: "zwlr_layer_shell_v1".to_string(),
                version: 5,
            })
        );
        assert_eq!(
            pop_wayland_event(&mut buf, INIT_SYNC_ID).ok().flatten(),
            Some(WaylandWireEvent::SyncDone {
                callback_id: INIT_SYNC_ID,
            })
        );
        assert_eq!(
            pop_wayland_event(&mut buf, INIT_SYNC_ID).ok().flatten(),
            Some(WaylandWireEvent::DisplayError {
                object_id: 1,
                code: 2,
                message: "boom".to_string(),
            })
        );
        assert!(buf.is_empty());
    }

    #[test]
    fn builds_valid_bind_map_and_unmap_batches() {
        let globals = RegistryGlobals {
            compositor: Some((1, 5)),
            layer_shell: Some((43, 5)),
            has_cosmic_protocol: false,
        };
        let bind = build_bind_globals_batch(&globals);
        assert!(bind.is_some());
        assert!(build_bind_globals_batch(&RegistryGlobals::default()).is_none());

        let mut next = 10;
        let ids = PulseIds::allocate(&mut next);
        assert_eq!(ids.surface_id, 10);
        assert_eq!(ids.sync_unmap_id, 14);
        assert_eq!(next, 15);

        let map_batch = build_focus_pulse_map_batch(&ids);
        assert!(map_batch.len().is_multiple_of(4) && map_batch.len() > 64);
        let unmap_batch = build_focus_pulse_unmap_batch(&ids);
        assert_eq!(unmap_batch.len(), 28);
    }

    #[test]
    fn detects_cosmic_global_interfaces() {
        assert!(is_cosmic_global_interface("zcosmic_output_manager_v1"));
        assert!(is_cosmic_global_interface("cosmic_corner_radius_manager_v1"));
        assert!(!is_cosmic_global_interface("wl_compositor"));
        assert!(!is_cosmic_global_interface("zwlr_layer_shell_v1"));
    }
}
