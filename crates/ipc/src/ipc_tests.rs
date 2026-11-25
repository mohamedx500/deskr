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
                    z_order: 0,
                    frozen: false,
                    rolled_up: false,
                    visible: true,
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
