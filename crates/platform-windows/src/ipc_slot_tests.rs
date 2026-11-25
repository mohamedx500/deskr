use super::*;
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::security::{OwnedSecurityDescriptor, current_user_sid, hardened_user_sddl};

static SLOT_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn test_slot_pipe_w(tag: &str) -> Vec<u16> {
    let seq = SLOT_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = format!(
        r"\\.\pipe\deskr-slot-test-{tag}-{}-{seq}-v1",
        std::process::id()
    );
    name.encode_utf16().chain(std::iter::once(0)).collect()
}

fn test_slot_pipe_str(pipe_w: &[u16]) -> String {
    String::from_utf16_lossy(&pipe_w[..pipe_w.len() - 1])
}

#[test]
fn cancel_and_reset_waits_for_pending_reading_body_io() {
    let sid = current_user_sid().expect("current_user_sid");
    let sd = OwnedSecurityDescriptor::from_sddl(&hardened_user_sddl(&sid)).expect("sd");
    let pipe_w = test_slot_pipe_w("cancel");
    let pipe_name = test_slot_pipe_str(&pipe_w);
    let mut slot = PipeSlot::create(&pipe_w, &sd, true, 1).expect("PipeSlot::create");

    let client = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&pipe_name)
        .expect("client connect");
    let _ = slot.overlapped_transferred();

    // Put slot into ReadingBody with an active overlapped ReadFile pending, then reset_and_rearm.
    slot.phase = SlotPhase::ReadingBody {
        buf: vec![0u8; 4096],
        offset: 0,
    };
    assert!(slot.arm_next_read().is_ok());

    slot.reset_and_rearm(2);
    drop(client);
    assert_eq!(slot.client_id, 2);
    assert!(matches!(slot.phase, SlotPhase::Connecting));

    // Verify slot remains reusable for a subsequent client connection after cancellation.
    let mut client2 = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&pipe_name)
        .expect("second client connect");
    let _ = slot.overlapped_transferred();
    slot.phase = SlotPhase::ReadingHeader {
        buf: [0u8; 4],
        offset: 0,
    };
    assert!(slot.arm_next_read().is_ok());
    client2.write_all(&12u32.to_le_bytes()).expect("write hdr");
    slot.cancel_pending_io();
}

#[test]
fn arm_next_read_returns_err_on_disconnected_pipe() {
    let sid = current_user_sid().expect("current_user_sid");
    let sd = OwnedSecurityDescriptor::from_sddl(&hardened_user_sddl(&sid)).expect("sd");
    let pipe_w = test_slot_pipe_w("err");
    let mut slot = PipeSlot::create(&pipe_w, &sd, true, 1).expect("PipeSlot::create");

    // Pipe is still in Connecting (unconnected); ReadFile on an unconnected named pipe fails.
    slot.phase = SlotPhase::ReadingHeader {
        buf: [0u8; 4],
        offset: 0,
    };
    assert!(slot.arm_next_read().is_err());
}
