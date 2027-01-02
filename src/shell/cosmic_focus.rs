//! Imperative shell client that pulses a transient 1x1 `Layer::Top` Wayland
//! surface on COSMIC (`cosmic-comp`) so `lan-mouse`'s `Layer::Overlay` edge
//! strip receives keyboard focus even on empty or unfocused monitors.

#[cfg(unix)]
mod unix {
    use std::env;
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Sender};
    use std::thread;
    use std::time::Duration;

    use crate::domain::env_probe::{is_cosmic_desktop, DisplaySession};
    use crate::domain::wayland_wire::{
        build_bind_globals_batch, build_focus_pulse_map_batch, build_focus_pulse_unmap_batch,
        build_registry_discovery_batch, is_cosmic_global_interface, pop_wayland_event, PulseIds,
        RegistryGlobals, WaylandWireEvent, INIT_SYNC_ID,
    };

    const IO_TIMEOUT: Duration = Duration::from_millis(200);
    const MAX_ID_BEFORE_RECONNECT: u32 = 500_000;

    /// Minimal Wayland client owning a dedicated `UnixStream`.
    pub struct CosmicFocusClient {
        sock_path: PathBuf,
        stream: UnixStream,
        read_buf: Vec<u8>,
        next_id: u32,
        has_cosmic_protocol: bool,
    }

    impl CosmicFocusClient {
        /// Connects to the Wayland socket at `sock_path` and binds required globals.
        pub fn connect_path(sock_path: &Path) -> Option<Self> {
            let stream = UnixStream::connect(sock_path).ok()?;
            Self::from_stream(sock_path.to_path_buf(), stream)
        }

        /// Returns `true` when the compositor advertised `cosmic_*` or `zcosmic_*` globals.
        pub fn is_cosmic_compositor(&self) -> bool {
            self.has_cosmic_protocol
        }

        fn from_stream(sock_path: PathBuf, mut stream: UnixStream) -> Option<Self> {
            let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
            let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
            let batch = build_registry_discovery_batch();
            stream.write_all(&batch).ok()?;
            stream.flush().ok()?;

            let mut read_buf = Vec::with_capacity(4096);
            let mut globals = RegistryGlobals::default();
            wait_for_sync(&mut stream, &mut read_buf, INIT_SYNC_ID, Some(&mut globals))?;

            let bind = build_bind_globals_batch(&globals)?;
            stream.write_all(&bind).ok()?;
            stream.flush().ok()?;

            Some(Self {
                sock_path,
                stream,
                read_buf,
                next_id: 10,
                has_cosmic_protocol: globals.has_cosmic_protocol,
            })
        }

        /// Pulses a transient 1x1 `Layer::Top` `Exclusive` surface with `output = None`.
        pub fn pulse_active_output(&mut self) -> bool {
            if self.next_id > MAX_ID_BEFORE_RECONNECT {
                if let Some(fresh) = Self::connect_path(&self.sock_path) {
                    *self = fresh;
                }
            }
            if self.try_pulse() {
                return true;
            }
            let Some(fresh) = Self::connect_path(&self.sock_path) else {
                return false;
            };
            *self = fresh;
            self.try_pulse()
        }

        fn try_pulse(&mut self) -> bool {
            let ids = PulseIds::allocate(&mut self.next_id);
            let map_batch = build_focus_pulse_map_batch(&ids);
            if self.stream.write_all(&map_batch).is_err() || self.stream.flush().is_err() {
                return false;
            }
            if wait_for_sync(&mut self.stream, &mut self.read_buf, ids.sync_map_id, None).is_none()
            {
                return false;
            }
            let unmap_batch = build_focus_pulse_unmap_batch(&ids);
            if self.stream.write_all(&unmap_batch).is_err() || self.stream.flush().is_err() {
                return false;
            }
            wait_for_sync(
                &mut self.stream,
                &mut self.read_buf,
                ids.sync_unmap_id,
                None,
            )
            .is_some()
        }
    }

    fn wait_for_sync(
        stream: &mut UnixStream,
        buf: &mut Vec<u8>,
        sync_id: u32,
        mut globals: Option<&mut RegistryGlobals>,
    ) -> Option<()> {
        let mut chunk = [0u8; 4096];
        loop {
            while let Some(ev) = pop_wayland_event(buf, sync_id).ok()? {
                match ev {
                    WaylandWireEvent::RegistryGlobal {
                        name,
                        interface,
                        version,
                    } => {
                        if let Some(ref mut g) = globals {
                            if is_cosmic_global_interface(&interface) {
                                g.has_cosmic_protocol = true;
                            }
                            if interface == "wl_compositor" {
                                g.compositor = Some((name, version));
                            } else if interface == "zwlr_layer_shell_v1" {
                                g.layer_shell = Some((name, version));
                            }
                        }
                    }
                    WaylandWireEvent::SyncDone { callback_id } if callback_id == sync_id => {
                        return Some(());
                    }
                    WaylandWireEvent::DisplayError { .. } => return None,
                    WaylandWireEvent::SyncDone { .. } | WaylandWireEvent::Ignored => {}
                }
            }
            let n = stream.read(&mut chunk).ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
    }

    /// Spawns a single dedicated worker thread on COSMIC Wayland sessions.
    pub fn spawn_cosmic_focus_worker(
        runtime_dir: &Path,
        session: &DisplaySession,
    ) -> Option<Sender<()>> {
        let sock_path = session.wayland_socket_path(runtime_dir)?;
        let mut client = CosmicFocusClient::connect_path(&sock_path)?;
        let xdg_desktop = env::var("XDG_CURRENT_DESKTOP").ok();
        let desktop_session = env::var("DESKTOP_SESSION").ok();
        let env_cosmic = is_cosmic_desktop(xdg_desktop.as_deref(), desktop_session.as_deref());
        if !env_cosmic && !client.is_cosmic_compositor() {
            return None;
        }
        eprintln!(
            "[mdsi] COSMIC Wayland compositor detected — multi-monitor focus handoff active"
        );
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            while rx.recv().is_ok() {
                let _ = client.pulse_active_output();
            }
        });
        Some(tx)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::domain::wayland_wire::{INIT_SYNC_ID, WL_DISPLAY_ID, WL_REGISTRY_ID};

        fn push_msg(out: &mut Vec<u8>, id: u32, op: u16, payload: &[u8]) {
            let word1 = (((8 + payload.len()) as u32) << 16) | u32::from(op);
            out.extend_from_slice(&id.to_ne_bytes());
            out.extend_from_slice(&word1.to_ne_bytes());
            out.extend_from_slice(payload);
        }

        fn push_str(out: &mut Vec<u8>, s: &str) {
            let len = s.len() + 1;
            out.extend_from_slice(&(len as u32).to_ne_bytes());
            out.extend_from_slice(s.as_bytes());
            out.push(0);
            for _ in 0..((4 - (len % 4)) % 4) {
                out.push(0);
            }
        }

        fn read_sync_id(buf: &mut Vec<u8>) -> Option<u32> {
            while buf.len() >= 8 {
                let id = u32::from_ne_bytes(buf[0..4].try_into().ok()?);
                let w1 = u32::from_ne_bytes(buf[4..8].try_into().ok()?);
                let op = (w1 & 0xffff) as u16;
                let sz = (w1 >> 16) as usize;
                if buf.len() < sz {
                    return None;
                }
                let pkt: Vec<u8> = buf.drain(0..sz).collect();
                if id == WL_DISPLAY_ID && op == 0 && pkt.len() >= 12 {
                    return u32::from_ne_bytes(pkt[8..12].try_into().ok()?).into();
                }
            }
            None
        }

        #[test]
        fn pulses_against_mock_wayland_compositor() {
            let (client_sock, mut server_sock) =
                UnixStream::pair().unwrap_or_else(|e| panic!("pair: {e}"));
            let _ = server_sock.set_read_timeout(Some(Duration::from_secs(2)));

            let server = thread::spawn(move || {
                let mut in_buf = Vec::new();
                let mut tmp = [0u8; 4096];

                // 1. Reply to registry discovery with globals + INIT_SYNC_ID done.
                let n = server_sock.read(&mut tmp).unwrap_or(0);
                in_buf.extend_from_slice(&tmp[..n]);
                assert_eq!(read_sync_id(&mut in_buf), Some(INIT_SYNC_ID));
                let mut reply = Vec::new();
                let mut g1 = Vec::new();
                g1.extend_from_slice(&1u32.to_ne_bytes());
                push_str(&mut g1, "wl_compositor");
                g1.extend_from_slice(&5u32.to_ne_bytes());
                push_msg(&mut reply, WL_REGISTRY_ID, 0, &g1);
                let mut g2 = Vec::new();
                g2.extend_from_slice(&43u32.to_ne_bytes());
                push_str(&mut g2, "zwlr_layer_shell_v1");
                g2.extend_from_slice(&5u32.to_ne_bytes());
                push_msg(&mut reply, WL_REGISTRY_ID, 0, &g2);
                let mut g3 = Vec::new();
                g3.extend_from_slice(&9u32.to_ne_bytes());
                push_str(&mut g3, "zcosmic_output_manager_v1");
                g3.extend_from_slice(&3u32.to_ne_bytes());
                push_msg(&mut reply, WL_REGISTRY_ID, 0, &g3);
                push_msg(&mut reply, INIT_SYNC_ID, 0, &0u32.to_ne_bytes());
                let _ = server_sock.write_all(&reply);

                // 2. Read bind + map batch and reply to sync_map_id.
                let sync_map = loop {
                    if let Some(id) = read_sync_id(&mut in_buf) {
                        break id;
                    }
                    let n = server_sock.read(&mut tmp).unwrap_or(0);
                    assert!(n > 0);
                    in_buf.extend_from_slice(&tmp[..n]);
                };
                let mut done1 = Vec::new();
                push_msg(&mut done1, sync_map, 0, &0u32.to_ne_bytes());
                let _ = server_sock.write_all(&done1);

                // 3. Read unmap batch and reply to sync_unmap_id.
                let sync_unmap = loop {
                    if let Some(id) = read_sync_id(&mut in_buf) {
                        break id;
                    }
                    let n = server_sock.read(&mut tmp).unwrap_or(0);
                    assert!(n > 0);
                    in_buf.extend_from_slice(&tmp[..n]);
                };
                let mut done2 = Vec::new();
                push_msg(&mut done2, sync_unmap, 0, &0u32.to_ne_bytes());
                let _ = server_sock.write_all(&done2);
            });

            let mut client = CosmicFocusClient::from_stream(PathBuf::from("mock"), client_sock)
                .unwrap_or_else(|| panic!("connect failed"));
            assert!(client.is_cosmic_compositor());
            assert!(client.pulse_active_output());
            assert!(server.join().is_ok());
        }
    }
}

#[cfg(unix)]
pub use unix::{spawn_cosmic_focus_worker, CosmicFocusClient};

#[cfg(not(unix))]
pub fn spawn_cosmic_focus_worker(
    _runtime_dir: &std::path::Path,
    _session: &crate::domain::env_probe::DisplaySession,
) -> Option<std::sync::mpsc::Sender<()>> {
    None
}
