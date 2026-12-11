use std::io::Cursor;

use deskr_core::{BoxPlacement, CleanupScope, RectDip, SnapshotKind};

use super::*;

fn sample_ipc_frames() -> Vec<IpcEnvelope> {
    vec![
        IpcEnvelope::request(
            1,
            IpcRequest::Hello {
                client_version: PROTOCOL_VERSION,
                min_supported_version: 1,
                client_mode: ClientMode::Center,
                pid: 4242,
            },
        ),
        IpcEnvelope::response(
            1,
            IpcResponse::Welcome {
                server_version: PROTOCOL_VERSION,
                host_pid: 9001,
                safe_mode: false,
            },
        ),
        IpcEnvelope::request(
            2,
            IpcRequest::CreateBox {
                title: "Projects".into(),
                placement: BoxPlacement {
                    monitor_id: "DISPLAY1".into(),
                    rect_dip: RectDip {
                        x: 24.0,
                        y: 24.0,
                        width: 300.0,
                        height: 220.0,
                    },
                    ..BoxPlacement::default()
                },
            },
        ),
        IpcEnvelope::request(
            3,
            IpcRequest::CleanupMissingItems {
                scope: CleanupScope::AllMissing,
            },
        ),
        IpcEnvelope::response(
            4,
            IpcResponse::Snapshots(vec![SnapshotSummary {
                id: deskr_core::SnapshotId(1),
                created_epoch_secs: 1_700_000_000,
                kind: SnapshotKind::Named {
                    name: "clean".into(),
                },
                box_count: 2,
            }]),
        ),
        IpcEnvelope::event(IpcEvent::ConfigReloaded {
            locale_changed: true,
        }),
    ]
}

fn sample_safe_mode_and_diag_frames() -> Vec<IpcEnvelope> {
    vec![
        IpcEnvelope::request(5, IpcRequest::ClearSafeMode),
        IpcEnvelope::request(6, IpcRequest::GetDiagnosticReport),
        IpcEnvelope::response(
            6,
            IpcResponse::DiagnosticReport {
                text: "deskr diagnostic report".into(),
            },
        ),
        IpcEnvelope::response(
            7,
            IpcResponse::HostStatus(HostStatusInfo {
                host_pid: 9001,
                safe_mode: true,
                safe_mode_reason: Some("3 crashes in 300s".into()),
                recent_crash_count: 3,
                locale: "en".into(),
                desktop_icons_hidden: false,
                box_count: 1,
            }),
        ),
    ]
}

#[test]
fn wire_frame_round_trips_handshake_commands_and_events_over_stream() {
    let mut frames = sample_ipc_frames();
    frames.extend(sample_safe_mode_and_diag_frames());
    let mut wire = Vec::new();
    for env in &frames {
        let bytes = encode_wire_frame(env).expect("encode_wire_frame");
        assert_eq!(decode_wire_frame(&bytes).expect("decode_wire_frame"), *env);
        write_frame(&mut wire, env).expect("write_frame");
    }

    let mut cursor = Cursor::new(wire);
    for expected in &frames {
        let decoded = read_frame(&mut cursor).expect("read_frame");
        assert_eq!(&decoded, expected);
    }
}

#[test]
fn rejects_oversized_zero_length_truncated_and_version_mismatch_frames() {
    assert!(matches!(
        decode_wire_frame(&[1, 2]),
        Err(IpcError::MalformedFrame(_))
    ));

    let zero = 0u32.to_le_bytes();
    assert!(matches!(
        decode_wire_frame(&zero),
        Err(IpcError::MalformedFrame(_))
    ));

    let oversized = (MAX_FRAME_BYTES + 1).to_le_bytes();
    let mut cursor = Cursor::new(oversized.to_vec());
    assert!(matches!(
        read_frame(&mut cursor),
        Err(IpcError::FrameTooLarge(_))
    ));

    let bad_json = br#"{"version":99,"request_id":7,"payload":{"Request":"Ping"}}"#;
    let mut bad_frame = (bad_json.len() as u32).to_le_bytes().to_vec();
    bad_frame.extend_from_slice(bad_json);
    assert!(matches!(
        decode_wire_frame(&bad_frame),
        Err(IpcError::VersionMismatch(99))
    ));

    // Truncated payload length mismatch.
    bad_frame.pop();
    assert!(matches!(
        decode_wire_frame(&bad_frame),
        Err(IpcError::MalformedFrame(_))
    ));
}

#[test]
fn user_pipe_and_sddl_use_sid_and_protocol_version() {
    assert_eq!(
        user_pipe_name("S-1-5-21-42"),
        r"\\.\pipe\deskr-S-1-5-21-42-v1"
    );
    assert_eq!(user_pipe_sddl("S-1-5-21-42"), "D:(A;;GA;;;S-1-5-21-42)");
}

#[test]
fn m1_4_config_and_box_details_ipc_roundtrip() {
    use deskr_core::{BoxId, SortMode, TabId, TabSort, TabSource, TitleVisibility, ViewMode};

    let frames = vec![
        IpcEnvelope::request(10, IpcRequest::GetConfig),
        IpcEnvelope::response(10, IpcResponse::Config(Box::default())),
        IpcEnvelope::request(11, IpcRequest::UpdateConfig(Box::default())),
        IpcEnvelope::request(12, IpcRequest::GetBoxDetails(BoxId(1))),
        IpcEnvelope::response(
            12,
            IpcResponse::BoxDetails(BoxDetailsInfo {
                id: BoxId(1),
                title: "Media".into(),
                active_tab: TabId(1),
                title_visibility: TitleVisibility::Always,
                opacity: 0.85,
                away_opacity: 0.45,
                color_rgb: Some(0x1E293B),
                title_font_family: Some("Cascadia Code".into()),
                title_font_size_dip: Some(16.0),
                auto_rollup: true,
                placement: Some(BoxPlacement::default()),
                tabs: vec![TabDetailsInfo {
                    id: TabId(1),
                    name: "Pictures".into(),
                    source: TabSource::Manual,
                    sort: TabSort {
                        mode: SortMode::Name,
                        descending: false,
                    },
                    view: ViewMode::default(),
                    item_count: 3,
                }],
            }),
        ),
    ];
    for env in &frames {
        let bytes = encode_wire_frame(env).expect("encode");
        assert_eq!(decode_wire_frame(&bytes).expect("decode"), *env);
    }
}

#[test]
fn m1_4_box_and_tab_settings_ipc_roundtrip() {
    use deskr_core::{BoxId, SortMode, TabId, TabSort, TabSource, TitleVisibility, ViewMode};

    let frames = [
        IpcEnvelope::request(
            13,
            IpcRequest::UpdateBoxSettings {
                box_id: BoxId(1),
                title: "Work".into(),
                frozen: true,
                title_visibility: TitleVisibility::Mouseover,
                opacity: 0.9,
                away_opacity: 0.4,
                color_rgb: Some(0x0F3D5E),
                title_font_family: Some("Segoe UI".into()),
                title_font_size_dip: Some(18.0),
                auto_rollup: true,
            },
        ),
        IpcEnvelope::request(
            15,
            IpcRequest::RenameTab {
                box_id: BoxId(1),
                tab_id: TabId(1),
                name: "Projects".into(),
            },
        ),
        IpcEnvelope::request(
            14,
            IpcRequest::UpdateTabSettings {
                tab_id: TabId(1),
                sort: TabSort {
                    mode: SortMode::DateModified,
                    descending: true,
                },
                view: ViewMode::default(),
                source: TabSource::Manual,
            },
        ),
    ];
    for env in &frames {
        let bytes = encode_wire_frame(env).expect("encode");
        assert_eq!(decode_wire_frame(&bytes).expect("decode"), *env);
    }
}

#[test]
fn m1_4_tab_lifecycle_and_wizard_ipc_roundtrip() {
    use deskr_core::{BoxId, TabId, TabSource, ThemeMode};

    let frames = [
        IpcEnvelope::request(
            15,
            IpcRequest::AddTab {
                box_id: BoxId(1),
                name: "Docs".into(),
                source: TabSource::Manual,
            },
        ),
        IpcEnvelope::response(15, IpcResponse::TabCreated { tab_id: TabId(2) }),
        IpcEnvelope::request(
            16,
            IpcRequest::RemoveTab {
                box_id: BoxId(1),
                tab_id: TabId(2),
            },
        ),
        IpcEnvelope::request(
            17,
            IpcRequest::SetActiveTab {
                box_id: BoxId(1),
                tab_id: TabId(1),
            },
        ),
        IpcEnvelope::request(18, IpcRequest::SetBoxesVisible { visible: false }),
        IpcEnvelope::request(
            19,
            IpcRequest::ApplyFirstRunPreset {
                auto_organize: true,
                theme_mode: ThemeMode::System,
                locale: "ar".into(),
            },
        ),
    ];
    for env in &frames {
        let bytes = encode_wire_frame(env).expect("encode");
        assert_eq!(decode_wire_frame(&bytes).expect("decode"), *env);
    }
}
