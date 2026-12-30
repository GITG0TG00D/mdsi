# Design — `visual-ui-and-mesh` (`mdsi v0.3.0`)

## Architecture

```mermaid
flowchart LR
    UI["mdsi ui (127.0.0.1 + X-Mdsi-Token)"] --> API["src/ui/api.rs"]
    API --> Topo["src/domain/topology.rs"]
    API --> Pair["src/shell/pairing.rs"]
    Pair --> Pem["src/domain/crypto_pem.rs"]
    Pair --> SSH["src/shell/ssh.rs"]
    Daemon["mdsi daemon"] --> Clip["src/shell/clipboard.rs"]
    Clip --> SSH
```

## Data Flow & Sequence Diagrams

```mermaid
sequenceDiagram
    participant Browser as Local Browser Tab
    participant UI as mdsi ui (127.0.0.1)
    participant Mesh as topology.rs
    participant SSH as pairing.rs / SshMux
    Browser->>UI: POST /api/pair (X-Mdsi-Token)
    UI->>Mesh: build_mesh_topology(cfg, host_ips)
    Mesh-->>UI: MeshTopology + wrap edges
    UI->>SSH: Read PEMs, compute SHA-256, sync configs
    SSH-->>UI: MeshPairReport + manual_snippets
    UI-->>Browser: 200 OK JSON
    Browser->>UI: POST /api/save-and-close
    UI-->>Browser: 200 OK {"ok": true, "closed": true}
    UI->>UI: exit(0) — 0 MiB RAM
```

## Interfaces & Contracts
- **REQ-001**: `GeneralConfig` adds `wrap_horizontal`, `wrap_vertical`, `host_name`, `host_ips`. `PeerConfig` adds `grid_x: Option<i32>`, `grid_y: Option<i32>`.
- **REQ-002**: `resolve_grid_nodes(cfg: &MdsiConfig, detected_host_ips: &[String]) -> Result<Vec<GridNode>, MdsiError>`, `build_mesh_topology(cfg: &MdsiConfig, detected_host_ips: &[String]) -> Result<MeshTopology, MdsiError>`, `render_node_lan_mouse_toml(...) -> Result<String, MdsiError>`.
- **REQ-003**: `pem_sha256_fingerprint(pem: &str) -> Result<String, MdsiError>`, `pair_and_sync_mesh(cfg: &MdsiConfig, bootstrap_remote: bool, write_remote: bool) -> Result<MeshPairReport, MdsiError>`.
- **REQ-004**: `broadcast_payload_to_peers(cfg: &MdsiConfig, mime: MimeKind, payload: &[u8], skip_peer_name: Option<&str>)`.
- **REQ-005**: `run_ui(config_path: Option<&Path>, cfg: &MdsiConfig, port: Option<u16>, no_open: bool) -> Result<(), MdsiError>`.
- **REQ-006**: `install_desktop_entry(exe: &Path) -> Result<PathBuf, MdsiError>`, `remove_desktop_entry()`.

## Data Models
- `NodeId::{Host, Peer(usize)}`
- `GridNode { id, name, host, ips, port, x, y }`
- `NeighborLink { position, target, hostname, ips, port, is_wrap }`
- `MeshTopology { nodes, links_by_node }`
- `PairPeerReport`, `MeshPairReport`

## Error Handling
- Invalid coordinates, duplicate grid cells, and `(0, 0)` collisions return `MdsiError::Config`.
- Malformed PEM or Base64 inputs return `MdsiError::Protocol`.
- Unauthorized `/api/*` requests return HTTP `403 Forbidden` JSON without leaking config state.
- Oversized HTTP bodies (`> 256 KiB`) return HTTP `413 Payload Too Large`.

## Correctness Properties & Unit Testing Strategy
- `PROP-001 (validates REQ-001)`: Any peer with `grid_x`/`grid_y` outside `-32..=32`, at `(0, 0)`, or colliding with another enabled peer fails `validate_config`.
- `PROP-002 (validates REQ-002)`: For any valid grid and wrap flags, `build_mesh_topology` produces zero self-loops and at most one outgoing link per `(NodeId, ScreenPosition)`.
- `PROP-003 (validates REQ-003)`: Valid PEM certificates produce a 64-hex-digit (32-pair colon-delimited) SHA-256 fingerprint; invalid PEMs return `Err`.
- `PROP-004 (validates REQ-004)`: `broadcast_payload_to_peers` skips `skip_peer_name` to prevent echo loops.
- `PROP-005 (validates REQ-005)`: Requests to `/api/*` without the matching `X-Mdsi-Token` receive `403`, and `POST /api/save-and-close` exits with status `0`.
- `PROP-006 (validates REQ-006)`: `install_desktop_entry` writes a launcher pointing to `ui` and `remove_desktop_entry` removes it cleanly.
