//! Minimal pure-Rust Wayland wire protocol encoder/decoder for transient
//! `wlr-layer-shell` focus pulses on COSMIC Wayland (`cosmic-comp`).

pub const WL_DISPLAY_ID: u32 = 1;
pub const WL_REGISTRY_ID: u32 = 2;
pub const INIT_SYNC_ID: u32 = 3;
pub const COMPOSITOR_ID: u32 = 4;
pub const LAYER_SHELL_ID: u32 = 5;
pub const FIRST_DYNAMIC_ID: u32 = 6;

const ZWLR_LAYER_TOP: u32 = 2;
const KEYBOARD_INTERACTIVITY_EXCLUSIVE: u32 = 1;
const MAX_MSG_SIZE: usize = 65_536;

/// Bound global object names and versions discovered from `wl_registry`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistryGlobals {
    pub(crate) compositor: Option<(u32, u32)>,
    pub(crate) layer_shell: Option<(u32, u32)>,
    pub(crate) has_cosmic_protocol: bool,
}

/// Returns `true` for Wayland global interfaces advertised by `cosmic-comp`.
pub fn is_cosmic_global_interface(interface: &str) -> bool {
    interface.starts_with("cosmic_") || interface.starts_with("zcosmic_")
}

/// Dense client-side Wayland object ID pool satisfying `wayland-backend`'s
/// `insert_in_at` invariant (`id - 1 <= store.len()`).
#[derive(Debug, Clone)]
pub struct WaylandIdPool {
    next_id: u32,
    free_ids: Vec<u32>,
}

impl Default for WaylandIdPool {
    fn default() -> Self {
        Self::new()
    }
}

impl WaylandIdPool {
    pub fn new() -> Self {
        Self {
            next_id: FIRST_DYNAMIC_ID,
            free_ids: Vec::new(),
        }
    }

    /// Allocates a recycled ID if available, otherwise the next dense ID.
    pub fn allocate(&mut self) -> u32 {
        if let Some(id) = self.free_ids.pop() {
            return id;
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Recycles a server-confirmed deleted dynamic ID back into the pool.
    pub fn recycle(&mut self, deleted_id: u32) {
        if deleted_id >= FIRST_DYNAMIC_ID && !self.free_ids.contains(&deleted_id) {
            self.free_ids.push(deleted_id);
        }
    }

    /// Returns the high-water mark for the next unallocated fresh ID.
    pub fn high_water_id(&self) -> u32 {
        self.next_id
    }
}

/// Four Wayland object IDs used for mapping a single transient pulse surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapPulseIds {
    pub(crate) surface_id: u32,
    pub(crate) region_id: u32,
    pub(crate) layer_surface_id: u32,
    pub(crate) sync_map_id: u32,
}

impl MapPulseIds {
    /// Allocates IDs in the exact sequential order they appear on the wire.
    pub fn allocate(pool: &mut WaylandIdPool) -> Self {
        let surface_id = pool.allocate();
        let region_id = pool.allocate();
        let layer_surface_id = pool.allocate();
        let sync_map_id = pool.allocate();
        Self {
            surface_id,
            region_id,
            layer_surface_id,
            sync_map_id,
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
    DeleteId {
        deleted_id: u32,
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
pub fn build_focus_pulse_map_batch(ids: &MapPulseIds) -> Vec<u8> {
    let mut out = Vec::with_capacity(192);
    encode_msg(&mut out, COMPOSITOR_ID, 0, &ids.surface_id.to_ne_bytes());
    encode_msg(&mut out, COMPOSITOR_ID, 1, &ids.region_id.to_ne_bytes());
    encode_msg(&mut out, ids.surface_id, 5, &ids.region_id.to_ne_bytes());
    encode_msg(&mut out, ids.region_id, 0, &[]);

    let mut gls = Vec::with_capacity(32);
    gls.extend_from_slice(&ids.layer_surface_id.to_ne_bytes());
    gls.extend_from_slice(&ids.surface_id.to_ne_bytes());
    gls.extend_from_slice(&0u32.to_ne_bytes());
    gls.extend_from_slice(&ZWLR_LAYER_TOP.to_ne_bytes());
    encode_wl_str(&mut gls, "mdsi-focus");
    encode_msg(&mut out, LAYER_SHELL_ID, 0, &gls);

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
pub fn build_focus_pulse_unmap_batch(ids: &MapPulseIds, sync_unmap_id: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    encode_msg(&mut out, ids.layer_surface_id, 7, &[]);
    encode_msg(&mut out, ids.surface_id, 0, &[]);
    encode_msg(&mut out, WL_DISPLAY_ID, 0, &sync_unmap_id.to_ne_bytes());
    out
}

fn decode_display_event(opcode: u16, pkt: &[u8]) -> WaylandWireEvent {
    if opcode == 0 {
        let mut off = 8;
        let object_id = read_u32_ne(pkt, off).unwrap_or(0);
        off += 4;
        let code = read_u32_ne(pkt, off).unwrap_or(0);
        off += 4;
        let message = read_wl_str(pkt, &mut off).unwrap_or_default();
        return WaylandWireEvent::DisplayError {
            object_id,
            code,
            message,
        };
    }
    if opcode == 1 {
        let deleted_id = read_u32_ne(pkt, 8).unwrap_or(0);
        return WaylandWireEvent::DeleteId { deleted_id };
    }
    WaylandWireEvent::Ignored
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
    if sender_id == WL_DISPLAY_ID {
        return Ok(Some(decode_display_event(opcode, &pkt)));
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
        assert_eq!(out.len(), 8);
        assert_eq!(read_u32_ne(&out, 0), Some(3));
        let mut off = 0;
        assert_eq!(read_wl_str(&out, &mut off).as_deref(), Some("ab"));
        assert_eq!(off, 8);
    }

    #[test]
    fn decodes_registry_global_sync_delete_id_and_error() {
        let mut buf = Vec::new();
        let mut g_payload = Vec::new();
        g_payload.extend_from_slice(&43u32.to_ne_bytes());
        encode_wl_str(&mut g_payload, "zwlr_layer_shell_v1");
        g_payload.extend_from_slice(&5u32.to_ne_bytes());
        encode_msg(&mut buf, WL_REGISTRY_ID, 0, &g_payload);
        encode_msg(&mut buf, INIT_SYNC_ID, 0, &0u32.to_ne_bytes());
        encode_msg(&mut buf, WL_DISPLAY_ID, 1, &6u32.to_ne_bytes());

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
            Some(WaylandWireEvent::DeleteId { deleted_id: 6 })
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
    fn dense_id_pool_starts_at_6_and_recycles_within_bounds() {
        let mut pool = WaylandIdPool::new();
        let mut store: Vec<bool> = vec![true; 5]; // IDs 1..=5 already bound

        for _ in 0..50 {
            let ids = MapPulseIds::allocate(&mut pool);
            for id in [
                ids.surface_id,
                ids.region_id,
                ids.layer_surface_id,
                ids.sync_map_id,
            ] {
                let idx = (id - 1) as usize;
                assert!(idx <= store.len(), "gap in Wayland object ID {id}");
                if idx == store.len() {
                    store.push(true);
                } else {
                    assert!(!store[idx], "double-allocated ID {id}");
                    store[idx] = true;
                }
            }
            let sync_unmap = pool.allocate();
            let idx = (sync_unmap - 1) as usize;
            assert!(idx <= store.len());
            if idx == store.len() {
                store.push(true);
            } else {
                store[idx] = true;
            }
            for dead in [
                ids.surface_id,
                ids.region_id,
                ids.layer_surface_id,
                ids.sync_map_id,
                sync_unmap,
            ] {
                store[(dead - 1) as usize] = false;
                pool.recycle(dead);
            }
        }
        assert!(pool.high_water_id() <= 11);
    }

    #[test]
    fn builds_valid_bind_map_and_unmap_batches() {
        let globals = RegistryGlobals {
            compositor: Some((1, 5)),
            layer_shell: Some((43, 5)),
            has_cosmic_protocol: false,
        };
        assert!(build_bind_globals_batch(&globals).is_some());
        assert!(build_bind_globals_batch(&RegistryGlobals::default()).is_none());

        let mut pool = WaylandIdPool::new();
        let ids = MapPulseIds::allocate(&mut pool);
        assert_eq!(ids.surface_id, 6);
        assert_eq!(ids.sync_map_id, 9);
        let sync_unmap = pool.allocate();
        assert_eq!(sync_unmap, 10);

        let map_batch = build_focus_pulse_map_batch(&ids);
        assert!(map_batch.len().is_multiple_of(4) && map_batch.len() > 64);
        let unmap_batch = build_focus_pulse_unmap_batch(&ids, sync_unmap);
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
