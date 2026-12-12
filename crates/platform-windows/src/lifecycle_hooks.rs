//! Out-of-context WinEvent hooks (`WINEVENT_OUTOFCONTEXT`) feeding `LifecycleMonitor`.

use std::cell::RefCell;
use std::sync::{Arc, mpsc};

use deskr_platform::{DesktopLifecycleEvent, PlatformError};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_CLOAKED, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_UNCLOAKED,
    EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_SWITCHEND, GWL_STYLE,
    GetWindowLongPtrW, SetTimer, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WS_CHILD,
};

use crate::desktop_session::is_input_desktop_default;
use crate::desktop_surface::is_window_cloaked;
use crate::lifecycle_monitor::{COVERAGE_COALESCE_DELAY_MS, COVERAGE_COALESCE_TIMER_ID};

type HookSink = (
    HWND,
    mpsc::Sender<DesktopLifecycleEvent>,
    Option<Arc<dyn Fn() + Send + Sync>>,
);

thread_local! {
    static HOOK_SENDER: RefCell<Option<HookSink>> = const { RefCell::new(None) };
}

pub(crate) struct HookGuard(Vec<HWINEVENTHOOK>);

impl Drop for HookGuard {
    fn drop(&mut self) {
        for h in self.0.drain(..) {
            // SAFETY: Hook handles were installed on this UI thread.
            let _ = unsafe { UnhookWinEvent(h) };
        }
        HOOK_SENDER.with(|cell| *cell.borrow_mut() = None);
    }
}

pub(crate) fn install_hooks(
    monitor_hwnd: HWND,
    tx: mpsc::Sender<DesktopLifecycleEvent>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Result<HookGuard, PlatformError> {
    HOOK_SENDER.with(|cell| *cell.borrow_mut() = Some((monitor_hwnd, tx, wakeup)));
    let ranges = [
        (EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_DESKTOPSWITCH),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_HIDE, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
    ];
    let mut hooks = Vec::with_capacity(ranges.len());
    for (min_ev, max_ev) in ranges {
        // SAFETY: Strictly uses `WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS`; never injects DLLs.
        let hook = unsafe {
            SetWinEventHook(
                min_ev,
                max_ev,
                None,
                Some(lifecycle_win_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if hook.is_invalid() {
            return Err(PlatformError::OperationFailed(format!(
                "SetWinEventHook({min_ev:#x}..{max_ev:#x}, WINEVENT_OUTOFCONTEXT) failed"
            )));
        }
        hooks.push(hook);
    }
    Ok(HookGuard(hooks))
}

fn arm_coverage_coalesce_if_top_level(hwnd: HWND, id_object: i32, id_child: i32) {
    if id_object != 0 || id_child != 0 || hwnd.0.is_null() {
        return;
    }
    // SAFETY: Reads window style to skip child controls in O(1); only top-level window moves/restores/hides matter.
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
    if (style & WS_CHILD.0) != 0 {
        return;
    }
    HOOK_SENDER.with(|cell| {
        if let Some((mon_hwnd, _, _)) = cell.borrow().as_ref() {
            // SAFETY: Coalesces rapid top-level maximize/restore/hide bursts into one 150ms check (0 idle timers).
            let _ = unsafe {
                SetTimer(
                    Some(*mon_hwnd),
                    COVERAGE_COALESCE_TIMER_ID,
                    COVERAGE_COALESCE_DELAY_MS,
                    None,
                )
            };
        }
    });
}

fn classify_win_event(event: u32, hwnd: HWND) -> Option<DesktopLifecycleEvent> {
    match event {
        EVENT_SYSTEM_DESKTOPSWITCH => {
            let is_default = is_input_desktop_default().unwrap_or(false);
            Some(DesktopLifecycleEvent::DesktopSwitched {
                is_default_desktop: is_default,
            })
        }
        EVENT_OBJECT_CLOAKED | EVENT_OBJECT_UNCLOAKED if !hwnd.0.is_null() => {
            let cloaked = is_window_cloaked(hwnd).unwrap_or(event == EVENT_OBJECT_CLOAKED);
            Some(DesktopLifecycleEvent::VirtualDesktopCloakedChanged {
                hwnd: hwnd.0 as isize,
                cloaked,
            })
        }
        EVENT_SYSTEM_FOREGROUND
        | EVENT_SYSTEM_MOVESIZEEND
        | EVENT_SYSTEM_SWITCHEND
        | EVENT_SYSTEM_MINIMIZESTART
        | EVENT_SYSTEM_MINIMIZEEND => Some(DesktopLifecycleEvent::ForegroundOrMinimizeEnded),
        _ => None,
    }
}

// SAFETY: Out-of-context WinEvent callback invoked asynchronously on the UI thread message loop.
unsafe extern "system" fn lifecycle_win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if matches!(event, EVENT_OBJECT_HIDE | EVENT_OBJECT_LOCATIONCHANGE) {
        arm_coverage_coalesce_if_top_level(hwnd, id_object, id_child);
        return;
    }
    if let Some(ev) = classify_win_event(event, hwnd) {
        HOOK_SENDER.with(|cell| {
            if let Some((_, tx, wake)) = cell.borrow().as_ref()
                && tx.send(ev).is_ok()
                && let Some(w) = wake
            {
                w();
            }
        });
    }
}
