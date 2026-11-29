//! Shared UI-thread RawInput coordinator between `LifecycleMonitor` and `WindowsCursorOverlay`.
//! Ensures `UserIdle` input wakeup and cursor spotlight/ripple never clobber `RIDEV_INPUTSINK`.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, mpsc};

use deskr_platform::DesktopLifecycleEvent;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::{
    RAWINPUTDEVICE, RIDEV_INPUTSINK, RIDEV_REMOVE, RegisterRawInputDevices,
};

static LIFECYCLE_HWND: AtomicIsize = AtomicIsize::new(0);
static OVERLAY_MOUSE_HWND: AtomicIsize = AtomicIsize::new(0);
static IDLE_WAKEUP_ARMED: AtomicBool = AtomicBool::new(false);

type IdleSink = (
    mpsc::Sender<DesktopLifecycleEvent>,
    Option<Arc<dyn Fn() + Send + Sync>>,
);

thread_local! {
    static IDLE_SINK: RefCell<Option<IdleSink>> = const { RefCell::new(None) };
}

pub(crate) fn set_lifecycle_sink(
    hwnd: HWND,
    tx: mpsc::Sender<DesktopLifecycleEvent>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
) {
    LIFECYCLE_HWND.store(hwnd.0 as isize, Ordering::Release);
    IDLE_SINK.with(|cell| *cell.borrow_mut() = Some((tx, wakeup)));
}

pub(crate) fn clear_lifecycle_sink() {
    set_user_idle_wakeup_armed(false);
    LIFECYCLE_HWND.store(0, Ordering::Release);
    IDLE_SINK.with(|cell| *cell.borrow_mut() = None);
}

pub(crate) fn set_overlay_mouse_hwnd(hwnd: HWND) {
    OVERLAY_MOUSE_HWND.store(hwnd.0 as isize, Ordering::Release);
}

pub(crate) fn clear_overlay_mouse_hwnd() {
    OVERLAY_MOUSE_HWND.store(0, Ordering::Release);
    let lc = LIFECYCLE_HWND.load(Ordering::Acquire);
    if IDLE_WAKEUP_ARMED.load(Ordering::Acquire) && lc != 0 {
        let _ = register_raw_dev(HWND(lc as *mut c_void), 0x02, true);
    }
}

pub(crate) fn is_user_idle_wakeup_armed() -> bool {
    IDLE_WAKEUP_ARMED.load(Ordering::Acquire)
}

/// Arms or disarms zero-hook `RIDEV_INPUTSINK` wakeup strictly while paused on `UserIdle`.
pub(crate) fn set_user_idle_wakeup_armed(armed: bool) {
    let prev = IDLE_WAKEUP_ARMED.swap(armed, Ordering::AcqRel);
    if prev == armed {
        return;
    }
    let lc_raw = LIFECYCLE_HWND.load(Ordering::Acquire);
    if lc_raw == 0 {
        return;
    }
    let lc_hwnd = HWND(lc_raw as *mut c_void);
    let overlay_owns_mouse = OVERLAY_MOUSE_HWND.load(Ordering::Acquire) != 0;
    if armed {
        let _ = register_raw_dev(lc_hwnd, 0x06, true);
        if !overlay_owns_mouse {
            let _ = register_raw_dev(lc_hwnd, 0x02, true);
        }
    } else {
        let _ = register_raw_dev(lc_hwnd, 0x06, false);
        if !overlay_owns_mouse {
            let _ = register_raw_dev(lc_hwnd, 0x02, false);
        }
    }
}

/// Disarms `UserIdle` RawInput immediately and emits `UserActivityResumed` once.
pub(crate) fn trigger_user_activity_resumed() {
    if !IDLE_WAKEUP_ARMED.load(Ordering::Acquire) {
        return;
    }
    set_user_idle_wakeup_armed(false);
    IDLE_SINK.with(|cell| {
        if let Some((tx, wake)) = cell.borrow().as_ref()
            && tx.send(DesktopLifecycleEvent::UserActivityResumed).is_ok()
            && let Some(w) = wake
        {
            w();
        }
    });
}

fn register_raw_dev(hwnd: HWND, usage: u16, enable: bool) -> bool {
    let dev = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: usage,
        dwFlags: if enable {
            RIDEV_INPUTSINK
        } else {
            RIDEV_REMOVE
        },
        hwndTarget: if enable { hwnd } else { HWND::default() },
    };
    let cb = std::mem::size_of::<RAWINPUTDEVICE>() as u32;
    // SAFETY: Documented user-mode Raw Input subscription (`0` hooks, `0` injection).
    unsafe { RegisterRawInputDevices(std::slice::from_ref(&dev), cb) }.is_ok()
}
