use mdsi::config::{
    validate_config, GeneralConfig, MdsiConfig, PeerConfig, PeerPlatform, ScreenPosition,
    DEFAULT_LAN_MOUSE_PORT, DEFAULT_SSH_PORT, MAX_ALLOWED_CLIPBOARD_BYTES,
};
use mdsi::domain::env_probe::{detect_display_session, DisplaySession};
use mdsi::domain::protocol::{
    compute_clip_digest, decode_clip_frame, encode_clip_frame, select_best_mime,
    should_sync_clipboard, EdgeDebouncer, EdgeDirection, MimeKind,
};
use mdsi::domain::topology::build_mesh_topology;
use mdsi::error::MdsiError;
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #[test]
    fn prop_001_frame_roundtrip_and_bounds(
        is_png in any::<bool>(),
        payload in proptest::collection::vec(any::<u8>(), 0..2048),
    ) {
        let mime = if is_png { MimeKind::ImagePng } else { MimeKind::TextUtf8 };
        let encoded = encode_clip_frame(mime, &payload, 4096)
            .unwrap_or_else(|e| panic!("encode: {e}"));
        let decoded = decode_clip_frame(&encoded, 4096)
            .unwrap_or_else(|e| panic!("decode: {e}"));
        prop_assert_eq!(decoded, Some((mime, payload.clone())));

        if !payload.is_empty() {
            let err = encode_clip_frame(mime, &payload, payload.len() - 1);
            let is_too_large = matches!(err, Err(MdsiError::PayloadTooLarge { .. }));
            prop_assert!(is_too_large);
        }
    }

    #[test]
    fn prop_002_sha256_anti_loop_and_sensitive_skip(
        is_png in any::<bool>(),
        payload in proptest::collection::vec(any::<u8>(), 1..512),
    ) {
        let mime = if is_png { MimeKind::ImagePng } else { MimeKind::TextUtf8 };
        let digest = compute_clip_digest(mime, &payload);
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(!should_sync_clipboard(None, &payload, Some(&digest), &digest));
        prop_assert!(!should_sync_clipboard(Some("sensitive"), &payload, None, &digest));
        prop_assert!(!should_sync_clipboard(Some("nil"), &payload, None, &digest));
        prop_assert!(should_sync_clipboard(None, &payload, None, &digest));
    }

    #[test]
    fn prop_004_debouncer_suppresses_duplicates(
        debounce_ms in 10u64..1000u64,
        t1 in 0u128..1_000_000u128,
        delta in 0u64..9u64,
    ) {
        let mut d = EdgeDebouncer::new(debounce_ms);
        prop_assert!(d.allow(EdgeDirection::ReturnedLocal, t1));
        prop_assert!(!d.allow(EdgeDirection::ReturnedLocal, t1 + u128::from(delta)));
        prop_assert!(d.allow(EdgeDirection::EnteredRemote, t1 + u128::from(delta)));
    }
}

#[test]
fn prop_003_and_prop_005_mime_session_and_validation() {
    assert_eq!(
        select_best_mime(&["image/png".to_string()]),
        Some(MimeKind::ImagePng)
    );
    let tmp = tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
    assert_eq!(
        detect_display_session(tmp.path(), None, Some(":1")),
        DisplaySession::X11 {
            display: ":1".to_string()
        }
    );
    let bad_cfg = MdsiConfig {
        general: GeneralConfig {
            max_clipboard_bytes: MAX_ALLOWED_CLIPBOARD_BYTES + 1,
            ..Default::default()
        },
        peers: vec![PeerConfig {
            name: "peer1".to_string(),
            host: "192.0.2.10".to_string(),
            user: None,
            ssh_port: DEFAULT_SSH_PORT,
            lan_mouse_port: DEFAULT_LAN_MOUSE_PORT,
            position: ScreenPosition::Left,
            platform: PeerPlatform::Macos,
            enabled: true,
            ips: Vec::new(),
            ssh_identity_file: None,
            clipboard_enabled: true,
            manage_remote_service: true,
            activate_on_startup: true,
            enter_hook: None,
            grid_x: None,
            grid_y: None,
        }],
    };
    assert!(validate_config(&bad_cfg).is_err());
}

proptest! {
    #[test]
    fn prop_topology_no_duplicate_edges_or_self_loops(
        wrap_h in any::<bool>(),
        wrap_v in any::<bool>(),
        n in 1usize..=5,
    ) {
        let mut cfg = MdsiConfig {
            general: GeneralConfig {
                wrap_horizontal: wrap_h,
                wrap_vertical: wrap_v,
                ..Default::default()
            },
            peers: Vec::new(),
        };
        for i in 1..=n {
            cfg.peers.push(PeerConfig {
                name: format!("p{i}"),
                host: format!("192.0.2.{}", 10 + i),
                user: Some("dev".to_string()),
                ssh_port: DEFAULT_SSH_PORT,
                lan_mouse_port: DEFAULT_LAN_MOUSE_PORT,
                position: ScreenPosition::Right,
                platform: PeerPlatform::Linux,
                enabled: true,
                ips: vec![format!("192.0.2.{}", 10 + i)],
                ssh_identity_file: None,
                clipboard_enabled: true,
                manage_remote_service: true,
                activate_on_startup: true,
                enter_hook: None,
                grid_x: Some(i as i32),
                grid_y: Some(0),
            });
        }
        let topo = build_mesh_topology(&cfg, &["192.0.2.1".to_string()])
            .unwrap_or_else(|e| panic!("topo: {e}"));
        for (node_id, links) in &topo.links_by_node {
            let mut seen_pos = std::collections::BTreeSet::new();
            for link in links {
                prop_assert_ne!(&link.target, node_id);
                prop_assert!(seen_pos.insert(link.position.as_str()));
            }
        }
    }
}
