use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use toml::value::{Array, Table, Value};

use crate::config::{MdsiConfig, ScreenPosition};
use crate::error::MdsiError;

/// Unique identifier for a desktop node in the 2D grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(tag = "kind", content = "index")]
pub enum NodeId {
    Host,
    Peer(usize),
}

/// Positioned desktop node on the 2D snap grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GridNode {
    pub id: NodeId,
    pub name: String,
    pub host: String,
    pub ips: Vec<String>,
    pub port: u16,
    pub x: i32,
    pub y: i32,
}

/// Directed neighbor edge rendered into a node's `lan-mouse` `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NeighborLink {
    pub position: ScreenPosition,
    pub target: NodeId,
    pub hostname: String,
    pub ips: Vec<String>,
    pub port: u16,
    pub is_wrap: bool,
}

/// Complete resolved 2D grid and directed edge graph across all active desktops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeshTopology {
    pub nodes: Vec<GridNode>,
    pub links_by_node: BTreeMap<NodeId, Vec<NeighborLink>>,
}

fn find_free_cell(occupied: &BTreeSet<(i32, i32)>, dir: ScreenPosition) -> (i32, i32) {
    let (dx, dy) = match dir {
        ScreenPosition::Right => (1, 0),
        ScreenPosition::Left => (-1, 0),
        ScreenPosition::Top => (0, -1),
        ScreenPosition::Bottom => (0, 1),
    };
    for step in 1..=64 {
        let cell = (dx * step, dy * step);
        if !occupied.contains(&cell) {
            return cell;
        }
    }
    (dx * 65, dy * 65)
}

/// Resolves enabled peers and the local host at `(0, 0)` onto unique grid cells.
pub fn resolve_grid_nodes(
    cfg: &MdsiConfig,
    detected_host_ips: &[String],
) -> Result<Vec<GridNode>, MdsiError> {
    let host_ips = if cfg.general.host_ips.is_empty() {
        detected_host_ips.to_vec()
    } else {
        cfg.general.host_ips.clone()
    };
    let host_name = cfg
        .general
        .host_name
        .clone()
        .unwrap_or_else(|| "this-pc".to_string());
    let host_addr = host_ips
        .first()
        .map(String::as_str)
        .unwrap_or(host_name.as_str())
        .to_string();

    let mut nodes = vec![GridNode {
        id: NodeId::Host,
        name: host_name,
        host: host_addr,
        ips: host_ips,
        port: cfg.general.listen_port,
        x: 0,
        y: 0,
    }];
    let mut occupied = BTreeSet::new();
    occupied.insert((0i32, 0i32));

    let mut deferred = Vec::new();
    for (idx, peer) in cfg.peers.iter().enumerate() {
        if !peer.enabled {
            continue;
        }
        if let (Some(x), Some(y)) = (peer.grid_x, peer.grid_y) {
            if !occupied.insert((x, y)) {
                return Err(MdsiError::Config(format!(
                    "duplicate grid cell ({x}, {y}) for peer '{}'",
                    peer.name
                )));
            }
            nodes.push(GridNode {
                id: NodeId::Peer(idx),
                name: peer.name.to_string(),
                host: peer.host.to_string(),
                ips: peer.effective_ips(),
                port: peer.lan_mouse_port,
                x,
                y,
            });
        } else {
            deferred.push((idx, peer));
        }
    }

    for (idx, peer) in deferred {
        let (x, y) = find_free_cell(&occupied, peer.position);
        occupied.insert((x, y));
        nodes.push(GridNode {
            id: NodeId::Peer(idx),
            name: peer.name.to_string(),
            host: peer.host.to_string(),
            ips: peer.effective_ips(),
            port: peer.lan_mouse_port,
            x,
            y,
        });
    }
    Ok(nodes)
}

struct LinkEdge<'a> {
    from: NodeId,
    pos: ScreenPosition,
    to: &'a GridNode,
    is_wrap: bool,
}

fn add_link(links: &mut BTreeMap<NodeId, Vec<NeighborLink>>, edge: LinkEdge<'_>) {
    let entry = links.entry(edge.from).or_default();
    if edge.from == edge.to.id
        || entry.iter().any(|l| l.position == edge.pos)
        || entry.iter().any(|l| l.target == edge.to.id)
    {
        return;
    }
    entry.push(NeighborLink {
        position: edge.pos,
        target: edge.to.id,
        hostname: edge.to.host.to_string(),
        ips: edge.to.ips.to_vec(),
        port: edge.to.port,
        is_wrap: edge.is_wrap,
    });
}

fn add_dir(
    links: &mut BTreeMap<NodeId, Vec<NeighborLink>>,
    from: NodeId,
    pos: ScreenPosition,
    to: &GridNode,
) {
    add_link(
        links,
        LinkEdge {
            from,
            pos,
            to,
            is_wrap: false,
        },
    );
}

fn add_wrap(
    links: &mut BTreeMap<NodeId, Vec<NeighborLink>>,
    from: NodeId,
    pos: ScreenPosition,
    to: &GridNode,
) {
    add_link(
        links,
        LinkEdge {
            from,
            pos,
            to,
            is_wrap: true,
        },
    );
}

fn link_horizontal_row(
    row: &[&GridNode],
    wrap: bool,
    links: &mut BTreeMap<NodeId, Vec<NeighborLink>>,
) {
    let k = row.len();
    if k < 2 {
        return;
    }
    for i in 0..(k - 1) {
        if row[i + 1].x > 0 {
            add_dir(links, row[i].id, ScreenPosition::Right, row[i + 1]);
        }
        if row[i].x < 0 {
            add_dir(links, row[i + 1].id, ScreenPosition::Left, row[i]);
        }
    }
    if wrap {
        add_wrap(links, row[k - 1].id, ScreenPosition::Right, row[0]);
        if k >= 3 {
            add_wrap(links, row[0].id, ScreenPosition::Left, row[k - 1]);
            for i in 1..k {
                add_dir(links, row[i].id, ScreenPosition::Left, row[i - 1]);
            }
            for i in 0..(k - 1) {
                add_dir(links, row[i].id, ScreenPosition::Right, row[i + 1]);
            }
        }
    }
}

fn link_vertical_col(
    col: &[&GridNode],
    wrap: bool,
    links: &mut BTreeMap<NodeId, Vec<NeighborLink>>,
) {
    let k = col.len();
    if k < 2 {
        return;
    }
    for i in 0..(k - 1) {
        if col[i + 1].y > 0 {
            add_dir(links, col[i].id, ScreenPosition::Bottom, col[i + 1]);
        }
        if col[i].y < 0 {
            add_dir(links, col[i + 1].id, ScreenPosition::Top, col[i]);
        }
    }
    if wrap {
        add_wrap(links, col[k - 1].id, ScreenPosition::Bottom, col[0]);
        if k >= 3 {
            add_wrap(links, col[0].id, ScreenPosition::Top, col[k - 1]);
            for i in 1..k {
                add_dir(links, col[i].id, ScreenPosition::Top, col[i - 1]);
            }
            for i in 0..(k - 1) {
                add_dir(links, col[i].id, ScreenPosition::Bottom, col[i + 1]);
            }
        }
    }
}

/// Computes the full multi-hop and optional wrap-around mesh topology.
pub fn build_mesh_topology(
    cfg: &MdsiConfig,
    detected_host_ips: &[String],
) -> Result<MeshTopology, MdsiError> {
    let nodes = resolve_grid_nodes(cfg, detected_host_ips)?;
    let mut links_by_node: BTreeMap<NodeId, Vec<NeighborLink>> = BTreeMap::new();
    for node in &nodes {
        links_by_node.entry(node.id).or_default();
    }

    let mut rows: BTreeMap<i32, Vec<&GridNode>> = BTreeMap::new();
    let mut cols: BTreeMap<i32, Vec<&GridNode>> = BTreeMap::new();
    for node in &nodes {
        rows.entry(node.y).or_default().push(node);
        cols.entry(node.x).or_default().push(node);
    }
    for row in rows.values_mut() {
        row.sort_by_key(|n| n.x);
        link_horizontal_row(row, cfg.general.wrap_horizontal, &mut links_by_node);
    }
    for col in cols.values_mut() {
        col.sort_by_key(|n| n.y);
        link_vertical_col(col, cfg.general.wrap_vertical, &mut links_by_node);
    }
    Ok(MeshTopology {
        nodes,
        links_by_node,
    })
}

/// Input specification for rendering a node's `lan-mouse` `config.toml`.
pub struct NodeTomlSpec<'a> {
    pub existing_toml: Option<&'a str>,
    pub listen_port: u16,
    pub release_bind: &'a [String],
    pub links: &'a [NeighborLink],
    pub authorized_fps: &'a [(String, String)],
}

/// Renders a single node's `lan-mouse` `config.toml`, preserving existing fingerprints.
pub fn render_node_lan_mouse_toml(spec: &NodeTomlSpec<'_>) -> Result<String, MdsiError> {
    let mut table: Table = match spec.existing_toml {
        Some(raw) if !raw.trim().is_empty() => toml::from_str::<Table>(raw)
            .map_err(|e| MdsiError::Config(format!("invalid lan-mouse config.toml: {e}")))?,
        _ => Table::new(),
    };
    table.insert(
        "port".to_string(),
        Value::Integer(i64::from(spec.listen_port)),
    );
    if !spec.release_bind.is_empty() {
        let arr: Array = spec
            .release_bind
            .iter()
            .map(|k| Value::String(k.to_string()))
            .collect();
        table.insert("release_bind".to_string(), Value::Array(arr));
    }

    let mut fps_table = match table.remove("authorized_fingerprints") {
        Some(Value::Table(t)) => t,
        _ => Table::new(),
    };
    for (fp, label) in spec.authorized_fps {
        if !fp.trim().is_empty() {
            fps_table.insert(
                fp.trim().to_ascii_lowercase(),
                Value::String(label.to_string()),
            );
        }
    }
    if !fps_table.is_empty() {
        table.insert(
            "authorized_fingerprints".to_string(),
            Value::Table(fps_table),
        );
    }

    let mut clients: Array = Vec::new();
    for link in spec.links {
        let mut entry = Table::new();
        entry.insert(
            "hostname".to_string(),
            Value::String(link.hostname.to_string()),
        );
        let ips: Array = if link.ips.is_empty() {
            vec![Value::String(link.hostname.to_string())]
        } else {
            link.ips
                .iter()
                .map(|ip| Value::String(ip.to_string()))
                .collect()
        };
        entry.insert("ips".to_string(), Value::Array(ips));
        entry.insert("port".to_string(), Value::Integer(i64::from(link.port)));
        entry.insert(
            "position".to_string(),
            Value::String(link.position.as_str().to_string()),
        );
        entry.insert("activate_on_startup".to_string(), Value::Boolean(true));
        clients.push(Value::Table(entry));
    }
    table.insert("clients".to_string(), Value::Array(clients));
    toml::to_string_pretty(&table).map_err(|e| MdsiError::Config(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{PeerConfig, PeerPlatform};

    fn make_peer(
        name: &str,
        host: &str,
        pos: ScreenPosition,
        gx: Option<i32>,
        gy: Option<i32>,
    ) -> PeerConfig {
        PeerConfig {
            name: name.to_string(),
            host: host.to_string(),
            user: Some("dev".to_string()),
            ssh_port: 22,
            lan_mouse_port: 4242,
            position: pos,
            platform: PeerPlatform::Linux,
            enabled: true,
            ips: vec![host.to_string()],
            ssh_identity_file: None,
            clipboard_enabled: true,
            manage_remote_service: true,
            activate_on_startup: true,
            enter_hook: None,
            grid_x: gx,
            grid_y: gy,
        }
    }

    #[test]
    fn three_node_horizontal_wrap_forms_around_the_world_ring() {
        let mut cfg = MdsiConfig::default();
        cfg.general.wrap_horizontal = true;
        cfg.peers = vec![
            make_peer("p1", "192.0.2.10", ScreenPosition::Right, Some(1), Some(0)),
            make_peer("p2", "192.0.2.20", ScreenPosition::Right, Some(2), Some(0)),
        ];
        let host_ips = vec!["192.0.2.1".to_string()];
        let topo =
            build_mesh_topology(&cfg, &host_ips).unwrap_or_else(|e| panic!("topology failed: {e}"));
        let host_links = topo
            .links_by_node
            .get(&NodeId::Host)
            .cloned()
            .unwrap_or_default();
        let p1_links = topo
            .links_by_node
            .get(&NodeId::Peer(0))
            .cloned()
            .unwrap_or_default();
        let p2_links = topo
            .links_by_node
            .get(&NodeId::Peer(1))
            .cloned()
            .unwrap_or_default();

        assert!(host_links
            .iter()
            .any(|l| l.position == ScreenPosition::Right && l.target == NodeId::Peer(0)));
        assert!(p1_links
            .iter()
            .any(|l| l.position == ScreenPosition::Right && l.target == NodeId::Peer(1)));
        assert!(p2_links
            .iter()
            .any(|l| l.position == ScreenPosition::Right && l.target == NodeId::Host && l.is_wrap));
        assert!(host_links.iter().any(|l| l.position == ScreenPosition::Left
            && l.target == NodeId::Peer(1)
            && l.is_wrap));
    }
}
