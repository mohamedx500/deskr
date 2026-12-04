//! Unowned desktop lifecycle monitor (`TaskbarCreated`, Display/Setting/Power/WTS, `WINEVENT_OUTOFCONTEXT`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

#[cfg(test)]
use deskr_platform::SettingChangeKind;
#[cfg(test)]
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
use deskr_platform::{DesktopLifecycleEvent, PlatformError};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_DESKTOPSWITCH,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART,
    EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_SWITCHEND, GWL_STYLE, GWLP_USERDATA, GetWindowLongPtrW,
    KillTimer, RegisterWindowMessageW, SetTimer, SetWindowLongPtrW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_INPUT,
    WM_NCDESTROY, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_SETTINGCHANGE, WM_TIMER,
    WM_WTSSESSION_CHANGE, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::desktop_session::{is_input_desktop_default, is_remote_session};
use crate::desktop_surface::is_window_cloaked;
use crate::lifecycle_classify::{
    PowerNotifyGuard, SETTING_KINDS, classify_power_broadcast, read_setting_string,
    send_synthetic_lifecycle_test_messages, setting_kind_bit,
};
pub use crate::lifecycle_classify::{
    classify_power_event, classify_setting_change, classify_wts_event,
};
use crate::win32_raii::{OwnedHwnd, RegisteredClass};

static MONITOR_CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);
const COALESCE_TIMER_ID: usize = 1;
const COALESCE_DELAY_MS: u32 = 100;
const COVERAGE_COALESCE_TIMER_ID: usize = 2;
const COVERAGE_COALESCE_DELAY_MS: u32 = 150;

type HookSink = (
    HWND,
    mpsc::Sender<DesktopLifecycleEvent>,
    Option<Arc<dyn Fn() + Send + Sync>>,
);

thread_local! {
    static HOOK_SENDER: RefCell<Option<HookSink>> = const { RefCell::new(None) };
}

struct MonitorState {
    taskbar_created_msg: u32,
    tx: mpsc::Sender<DesktopLifecycleEvent>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    pending_display: Cell<bool>,
    pending_settings_mask: Cell<u8>,
    wts_registered: Cell<bool>,
}

impl MonitorState {
    fn emit(&self, ev: DesktopLifecycleEvent) {
        if self.tx.send(ev).is_ok()
            && let Some(wake) = &self.wakeup
        {
            wake();
        }
    }
}

struct HookGuard(Vec<HWINEVENTHOOK>);

impl Drop for HookGuard {
    fn drop(&mut self) {
        for h in self.0.drain(..) {
            // SAFETY: Hook handles were installed on this UI thread.
            let _ = unsafe { UnhookWinEvent(h) };
        }
        HOOK_SENDER.with(|cell| *cell.borrow_mut() = None);
    }
}

/// Unowned hidden `WS_POPUP` monitor delivering all desktop/session lifecycle events to `--host`.
pub struct LifecycleMonitor {
    handle: OwnedHwnd,
    rx: mpsc::Receiver<DesktopLifecycleEvent>,
    _power: PowerNotifyGuard,
    _hooks: HookGuard,
}

impl LifecycleMonitor {
    /// Creates an unowned hidden watcher window and installs `WINEVENT_OUTOFCONTEXT` hooks.
    pub fn create(wakeup: Option<Arc<dyn Fn() + Send + Sync>>) -> Result<Self, PlatformError> {
        let class_name = format!(
            "DeskrLifecycleMon_{}_{}",
            std::process::id(),
            MONITOR_CLASS_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let class = RegisteredClass::register(&class_name, monitor_wndproc)?;
        // SAFETY: `"TaskbarCreated"` is a static null-terminated UTF-16 string.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let hwnd = create_hidden_hwnd(class.hinstance(), class.class_pcwstr())?;
        let (tx, rx) = mpsc::channel();
        let wts_flags = NOTIFY_FOR_THIS_SESSION;
        // SAFETY: Registers `hwnd` for session lock/unlock and RDP notifications.
        let wts_ok = unsafe { WTSRegisterSessionNotification(hwnd, wts_flags) }.is_ok();
        let state = Rc::new(MonitorState {
            taskbar_created_msg,
            tx: tx.clone(),
            wakeup: wakeup.clone(),
            pending_display: Cell::new(false),
            pending_settings_mask: Cell::new(0),
            wts_registered: Cell::new(wts_ok),
        });
        let power = PowerNotifyGuard::register(hwnd);
        let handle = OwnedHwnd::attach_state(hwnd, class, &state);
        crate::raw_input_coord::set_lifecycle_sink(hwnd, tx.clone(), wakeup.clone());
        let hooks = install_hooks(hwnd, tx, wakeup)?;
        Ok(Self {
            handle,
            rx,
            _power: power,
            _hooks: hooks,
        })
    }

    /// Arms or disarms zero-hook `RIDEV_INPUTSINK` wakeup strictly while paused on `UserIdle`.
    pub fn set_user_idle_input_wakeup(&self, armed: bool) {
        crate::raw_input_coord::set_user_idle_wakeup_armed(armed);
    }

    /// Returns the underlying hidden watcher `HWND` as `isize`.
    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        self.handle.hwnd().0 as isize
    }

    /// Drains all pending [`DesktopLifecycleEvent`]s without blocking.
    #[must_use]
    pub fn drain_events(&self) -> Vec<DesktopLifecycleEvent> {
        self.rx.try_iter().collect()
    }

    /// Dispatches synthetic `WM_DISPLAYCHANGE`, `WM_SETTINGCHANGE`, and power messages for testing.
    pub fn dispatch_synthetic_events_for_test(&self) {
        send_synthetic_lifecycle_test_messages(self.handle.hwnd());
    }
}

fn create_hidden_hwnd(hinstance: HINSTANCE, class_name: PCWSTR) -> Result<HWND, PlatformError> {
    // SAFETY: Unowned hidden top-level `WS_POPUP` survives Explorer restarts cleanly.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class_name, w!("deskr_lifecycle_monitor"),
            WS_POPUP, 0, 0, 0, 0, None, None, Some(hinstance), None,
        )
    };
    match hwnd {
        Ok(h) if !h.0.is_null() => Ok(h),
        Ok(_) | Err(_) => Err(PlatformError::OperationFailed(
            "CreateWindowExW(LifecycleMonitor) failed".into(),
        )),
    }
}

fn install_hooks(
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
            SetWinEventHook(min_ev, max_ev, None, Some(lifecycle_win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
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
                let _ = unsafe { SetTimer(Some(*mon_hwnd), COVERAGE_COALESCE_TIMER_ID, COVERAGE_COALESCE_DELAY_MS, None) };
            }
        });
        return;
    }
    let ev = match event {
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
        | EVENT_SYSTEM_MINIMIZEEND => {
            Some(DesktopLifecycleEvent::ForegroundOrMinimizeEnded)
        }
        _ => None,
    };
    if let Some(ev) = ev {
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

// SAFETY: Standard Win32 window procedure for `LifecycleMonitor`.
unsafe extern "system" fn monitor_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        // SAFETY: Clears `GWLP_USERDATA` and reclaims `Rc<MonitorState>` once.
        let ptr = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) } as *const MonitorState;
        if !ptr.is_null() {
            // SAFETY: `ptr` originated from `Rc::into_raw`.
            drop(unsafe { Rc::from_raw(ptr) });
        }
        // SAFETY: Forward `WM_NCDESTROY` to `DefWindowProcW`.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `GWLP_USERDATA` points to `MonitorState` while alive on this thread.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const MonitorState;
    // SAFETY: Shared `&MonitorState` is only accessed on the owning UI thread.
    if let Some(state) = unsafe { ptr.as_ref() } {
        return dispatch_monitor_msg(hwnd, msg, wparam, lparam, state);
    }
    // SAFETY: Default message processing.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn dispatch_monitor_msg(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    state: &MonitorState,
) -> LRESULT {
    if msg == state.taskbar_created_msg && state.taskbar_created_msg != 0 {
        state.emit(DesktopLifecycleEvent::TaskbarCreated);
        return LRESULT(0);
    }
    match msg {
        WM_DISPLAYCHANGE => arm_coalesce_display(hwnd, state),
        WM_SETTINGCHANGE => arm_coalesce_setting(hwnd, lparam, state),
        WM_TIMER if wparam.0 == COALESCE_TIMER_ID => flush_coalesced_timer(hwnd, state),
        WM_TIMER if wparam.0 == COVERAGE_COALESCE_TIMER_ID => flush_coverage_timer(hwnd, state),
        WM_CLOSE => { state.emit(DesktopLifecycleEvent::SessionEnding); LRESULT(0) }
        WM_POWERBROADCAST => {
            if let Some(ev) = classify_power_broadcast(wparam.0 as u32, lparam) {
                state.emit(ev);
            }
            LRESULT(1)
        }
        WM_WTSSESSION_CHANGE => {
            if let Some(ev) = classify_wts_event(wparam.0 as u32, is_remote_session()) {
                state.emit(ev);
            }
            LRESULT(0)
        }
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                state.emit(DesktopLifecycleEvent::SessionEnding);
            }
            LRESULT(0)
        }
        WM_INPUT => {
            crate::raw_input_coord::trigger_user_activity_resumed();
            LRESULT(0)
        }
        WM_DESTROY => {
            crate::raw_input_coord::clear_lifecycle_sink();
            if state.wts_registered.replace(false) {
                // SAFETY: Unregisters WTS session notifications before window destruction.
                let _ = unsafe { WTSUnRegisterSessionNotification(hwnd) };
            }
            // SAFETY: Forward `WM_DESTROY` to `DefWindowProcW`.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => {
            // SAFETY: Default message processing.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn arm_coalesce_display(hwnd: HWND, state: &MonitorState) -> LRESULT {
    state.pending_display.set(true);
    // SAFETY: Coalesces rapid display-change bursts with a one-shot 100ms timer.
    let _ = unsafe { SetTimer(Some(hwnd), COALESCE_TIMER_ID, COALESCE_DELAY_MS, None) };
    LRESULT(0)
}

fn arm_coalesce_setting(hwnd: HWND, lparam: LPARAM, state: &MonitorState) -> LRESULT {
    let name = read_setting_string(lparam);
    let bit = setting_kind_bit(classify_setting_change(name.as_deref()));
    state
        .pending_settings_mask
        .set(state.pending_settings_mask.get() | bit);
    // SAFETY: Coalesces rapid setting-change bursts with a one-shot 100ms timer.
    let _ = unsafe { SetTimer(Some(hwnd), COALESCE_TIMER_ID, COALESCE_DELAY_MS, None) };
    LRESULT(0)
}

fn flush_coverage_timer(hwnd: HWND, state: &MonitorState) -> LRESULT {
    // SAFETY: Disarms one-shot window-coverage coalescing timer so idle stays at 0 timers.
    let _ = unsafe { KillTimer(Some(hwnd), COVERAGE_COALESCE_TIMER_ID) };
    state.emit(DesktopLifecycleEvent::ForegroundOrMinimizeEnded);
    LRESULT(0)
}

fn flush_coalesced_timer(hwnd: HWND, state: &MonitorState) -> LRESULT {
    // SAFETY: Stops the one-shot coalescing timer so steady-state idle keeps 0 timers.
    let _ = unsafe { KillTimer(Some(hwnd), COALESCE_TIMER_ID) };
    if state.pending_display.replace(false) {
        state.emit(DesktopLifecycleEvent::DisplayChanged);
    }
    let mask = state.pending_settings_mask.replace(0);
    for kind in SETTING_KINDS {
        if (mask & setting_kind_bit(kind)) != 0 {
            state.emit(DesktopLifecycleEvent::SettingChanged(kind));
        }
    }
    LRESULT(0)
}

#[cfg(test)]
#[path = "lifecycle_monitor_tests.rs"]
mod tests;
