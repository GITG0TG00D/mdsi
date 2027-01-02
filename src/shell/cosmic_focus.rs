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
        build_registry_discovery_batch, is_cosmic_global_interface, pop_wayland_event,
        MapPulseIds, RegistryGlobals, WaylandIdPool, WaylandWireEvent, INIT_SYNC_ID,
    };

    const IO_TIMEOUT: Duration = Duration::from_millis(200);

    struct SyncContext<'a> {
        buf: &'a mut Vec<u8>,
        id_pool: &'a mut WaylandIdPool,
        globals: Option<&'a mut RegistryGlobals>,
    }

    /// Minimal Wayland client owning a dedicated `UnixStream`.
    pub struct CosmicFocusClient {
        sock_path: PathBuf,
        stream: UnixStream,
        read_buf: Vec<u8>,
        id_pool: WaylandIdPool,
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
            let mut id_pool = WaylandIdPool::new();
            let mut globals = RegistryGlobals::default();
            let mut ctx = SyncContext {
                buf: &mut read_buf,
                id_pool: &mut id_pool,
                globals: Some(&mut globals),
            };
            wait_for_sync(&mut stream, INIT_SYNC_ID, &mut ctx)?;

            let bind = build_bind_globals_batch(&globals)?;
            stream.write_all(&bind).ok()?;
            stream.flush().ok()?;

            Some(Self {
                sock_path,
                stream,
                read_buf,
                id_pool,
                has_cosmic_protocol: globals.has_cosmic_protocol,
            })
        }

        /// Pulses a transient 1x1 `Layer::Top` `Exclusive` surface with `output = None`.
        pub fn pulse_active_output(&mut self) -> bool {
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
            let ids = MapPulseIds::allocate(&mut self.id_pool);
            let map_batch = build_focus_pulse_map_batch(&ids);
            if self.stream.write_all(&map_batch).is_err() || self.stream.flush().is_err() {
                return false;
            }
            let mut map_ctx = SyncContext {
                buf: &mut self.read_buf,
                id_pool: &mut self.id_pool,
                globals: None,
            };
            if wait_for_sync(&mut self.stream, ids.sync_map_id, &mut map_ctx).is_none() {
                return false;
            }
            let sync_unmap_id = self.id_pool.allocate();
            let unmap_batch = build_focus_pulse_unmap_batch(&ids, sync_unmap_id);
            if self.stream.write_all(&unmap_batch).is_err() || self.stream.flush().is_err() {
                return false;
            }
            let mut unmap_ctx = SyncContext {
                buf: &mut self.read_buf,
                id_pool: &mut self.id_pool,
                globals: None,
            };
            wait_for_sync(&mut self.stream, sync_unmap_id, &mut unmap_ctx).is_some()
        }
    }

    fn wait_for_sync(
        stream: &mut UnixStream,
        sync_id: u32,
        ctx: &mut SyncContext<'_>,
    ) -> Option<()> {
        let mut chunk = [0u8; 4096];
        loop {
            while let Some(ev) = pop_wayland_event(ctx.buf, sync_id).ok()? {
                match ev {
                    WaylandWireEvent::RegistryGlobal {
                        name,
                        interface,
                        version,
                    } => {
                        if let Some(ref mut g) = ctx.globals {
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
                    WaylandWireEvent::DeleteId { deleted_id } => {
                        ctx.id_pool.recycle(deleted_id);
                    }
                    WaylandWireEvent::SyncDone { callback_id } if callback_id == sync_id => {
                        return Some(());
                    }
                    WaylandWireEvent::DisplayError {
                        object_id,
                        code,
                        message,
                    } => {
                        eprintln!(
                            "[mdsi] Wayland protocol error on object {object_id} (code {code}): {message}"
                        );
                        return None;
                    }
                    WaylandWireEvent::SyncDone { .. } | WaylandWireEvent::Ignored => {}
                }
            }
            let n = stream.read(&mut chunk).ok()?;
            if n == 0 {
                return None;
            }
            let buf = &mut *ctx.buf;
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
        let xdg_var = env::var("XDG_CURRENT_DESKTOP").ok();
        let sess_var = env::var("DESKTOP_SESSION").ok();
        let env_cosmic = is_cosmic_desktop(xdg_var.as_deref(), sess_var.as_deref());
        let found_cosmic = client.is_cosmic_compositor();
        if !env_cosmic && !found_cosmic {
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
        use crate::domain::wayland_wire::{
            COMPOSITOR_ID, INIT_SYNC_ID, LAYER_SHELL_ID, WL_DISPLAY_ID, WL_REGISTRY_ID,
        };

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

        fn register_dense(store: &mut Vec<bool>, id: u32) {
            let idx = (id - 1) as usize;
            assert!(
                idx <= store.len(),
                "server rejected sparse new_id {id} (store len {})",
                store.len()
            );
            if idx == store.len() {
                store.push(true);
            } else {
                assert!(!store[idx], "duplicate active id {id}");
                store[idx] = true;
            }
        }

        fn read_next_sync_enforcing_dense_ids(
            sock: &mut UnixStream,
            buf: &mut Vec<u8>,
            store: &mut Vec<bool>,
        ) -> u32 {
            let mut tmp = [0u8; 4096];
            loop {
                while buf.len() >= 8 {
                    let id = u32::from_ne_bytes(buf[0..4].try_into().unwrap_or([0; 4]));
                    let w1 = u32::from_ne_bytes(buf[4..8].try_into().unwrap_or([0; 4]));
                    let op = (w1 & 0xffff) as u16;
                    let sz = (w1 >> 16) as usize;
                    if buf.len() < sz {
                        break;
                    }
                    let pkt: Vec<u8> = buf.drain(0..sz).collect();
                    if id == WL_DISPLAY_ID && op == 0 {
                        let sync_id =
                            u32::from_ne_bytes(pkt[8..12].try_into().unwrap_or([0; 4]));
                        register_dense(store, sync_id);
                        return sync_id;
                    }
                    if id == WL_DISPLAY_ID && op == 1 {
                        register_dense(store, WL_REGISTRY_ID);
                    } else if id == WL_REGISTRY_ID && op == 0 {
                        let new_id =
                            u32::from_ne_bytes(pkt[sz - 4..sz].try_into().unwrap_or([0; 4]));
                        register_dense(store, new_id);
                    } else if (id == COMPOSITOR_ID && (op == 0 || op == 1))
                        || (id == LAYER_SHELL_ID && op == 0)
                    {
                        let new_id =
                            u32::from_ne_bytes(pkt[8..12].try_into().unwrap_or([0; 4]));
                        register_dense(store, new_id);
                    }
                }
                let n = sock.read(&mut tmp).unwrap_or(0);
                assert!(n > 0, "unexpected EOF from client");
                buf.extend_from_slice(&tmp[..n]);
            }
        }

        #[test]
        fn pulses_against_mock_wayland_compositor() {
            let (client_sock, mut server_sock) =
                UnixStream::pair().unwrap_or_else(|e| panic!("pair: {e}"));
            let _ = server_sock.set_read_timeout(Some(Duration::from_secs(2)));

            let server = thread::spawn(move || {
                let mut in_buf = Vec::new();
                let mut store = vec![true]; // wl_display = 1

                let init_sync =
                    read_next_sync_enforcing_dense_ids(&mut server_sock, &mut in_buf, &mut store);
                assert_eq!(init_sync, INIT_SYNC_ID);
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

                for _ in 0..3 {
                    let sync_map = read_next_sync_enforcing_dense_ids(
                        &mut server_sock,
                        &mut in_buf,
                        &mut store,
                    );
                    let mut done1 = Vec::new();
                    push_msg(&mut done1, sync_map, 0, &0u32.to_ne_bytes());
                    let _ = server_sock.write_all(&done1);

                    let sync_unmap = read_next_sync_enforcing_dense_ids(
                        &mut server_sock,
                        &mut in_buf,
                        &mut store,
                    );
                    let mut done2 = Vec::new();
                    push_msg(&mut done2, sync_unmap, 0, &0u32.to_ne_bytes());
                    let _ = server_sock.write_all(&done2);
                }
            });

            let mut client = CosmicFocusClient::from_stream(PathBuf::from("mock"), client_sock)
                .unwrap_or_else(|| panic!("connect failed"));
            assert!(client.is_cosmic_compositor());
            for _ in 0..3 {
                assert!(client.pulse_active_output());
            }
            assert!(server.join().is_ok());
        }

        #[test]
        #[ignore]
        fn live_cosmic_wayland_three_consecutive_pulses() {
            let rt = env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/1000".to_string());
            let disp = env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-1".to_string());
            let sock = PathBuf::from(rt).join(disp);
            let mut client = CosmicFocusClient::connect_path(&sock)
                .unwrap_or_else(|| panic!("failed to connect to {}", sock.display()));
            assert!(client.is_cosmic_compositor());
            for i in 0..3 {
                assert!(client.pulse_active_output(), "pulse {i} failed");
            }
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
