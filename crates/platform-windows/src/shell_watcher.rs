//! Unowned shell-event watcher (`TaskbarCreated` + `WINEVENT_OUTOFCONTEXT` hooks).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, GWLP_USERDATA, GetWindowLongPtrW,
    RegisterWindowMessageW, SetWindowLongPtrW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WM_NCDESTROY, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::win32_raii::{OwnedHwnd, RegisteredClass};

static WATCHER_CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Snapshot of `WINEVENT_OUTOFCONTEXT` events observed on the current UI thread.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WinEventCounts {
    /// Total WinEvent callbacks dispatched to this thread.
    pub total: u32,
    /// `EVENT_OBJECT_CREATE` / `EVENT_OBJECT_DESTROY` callbacks.
    pub object_lifecycle: u32,
    /// `EVENT_SYSTEM_FOREGROUND` callbacks.
    pub foreground: u32,
    /// `EVENT_SYSTEM_MINIMIZEEND` callbacks.
    pub minimize_end: u32,
}

thread_local! {
    static THREAD_WIN_EVENTS: Cell<WinEventCounts> = const { Cell::new(WinEventCounts {
        total: 0,
        object_lifecycle: 0,
        foreground: 0,
        minimize_end: 0,
    }) };
}

struct WatcherState {
    taskbar_created_msg: u32,
    taskbar_created_count: Cell<u32>,
}

struct WinEventHooks(Vec<HWINEVENTHOOK>);

impl Drop for WinEventHooks {
    fn drop(&mut self) {
        for hook in self.0.drain(..) {
            // SAFETY: Each hook handle was installed on this UI thread.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
    }
}

/// Hidden unowned top-level window that survives Explorer restarts to receive `TaskbarCreated`.
pub struct ShellWatcherWindow {
    _handle: OwnedHwnd,
    state: Rc<WatcherState>,
    _hooks: WinEventHooks,
}

impl ShellWatcherWindow {
    /// Creates an unowned hidden `WS_POPUP` watcher and installs `WINEVENT_OUTOFCONTEXT` hooks.
    pub fn create() -> Result<Self, PlatformError> {
        let class_name = format!(
            "DeskrShellWatcher_{}_{}",
            std::process::id(),
            WATCHER_CLASS_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let class = RegisteredClass::register(&class_name, watcher_wndproc)?;
        // SAFETY: `"TaskbarCreated"` is a static null-terminated UTF-16 string.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        if taskbar_created_msg == 0 {
            return Err(PlatformError::OperationFailed(
                "RegisterWindowMessageW(TaskbarCreated) returned 0".into(),
            ));
        }
        let hwnd = create_watcher_hwnd(class.hinstance(), class.class_pcwstr())?;
        let state = Rc::new(WatcherState {
            taskbar_created_msg,
            taskbar_created_count: Cell::new(0),
        });
        let handle = OwnedHwnd::attach_state(hwnd, class, &state);
        let hooks = install_outofcontext_hooks()?;
        Ok(Self {
            _handle: handle,
            state,
            _hooks: hooks,
        })
    }

    /// Returns how many `TaskbarCreated` broadcasts this watcher has received.
    #[must_use]
    pub fn taskbar_created_count(&self) -> u32 {
        self.state.taskbar_created_count.get()
    }

    /// Returns the `WINEVENT_OUTOFCONTEXT` callback counts observed on this thread.
    #[must_use]
    pub fn win_event_counts(&self) -> WinEventCounts {
        THREAD_WIN_EVENTS.with(Cell::get)
    }
}

fn create_watcher_hwnd(hinstance: HINSTANCE, class_name: PCWSTR) -> Result<HWND, PlatformError> {
    // SAFETY: Unowned hidden top-level `WS_POPUP` receives `TaskbarCreated` broadcasts.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name,
            w!("deskr_shell_watcher"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance),
            None,
        )
    };
    match hwnd {
        Ok(h) if !h.0.is_null() => Ok(h),
        Ok(_) | Err(_) => Err(PlatformError::OperationFailed(
            "CreateWindowExW(ShellWatcher) failed".into(),
        )),
    }
}

fn install_outofcontext_hooks() -> Result<WinEventHooks, PlatformError> {
    let mut hooks = WinEventHooks(Vec::with_capacity(2));
    // SAFETY: `WINEVENT_OUTOFCONTEXT` delivers lifecycle events asynchronously via message loop.
    let obj_hook = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_DESTROY,
            None,
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    if obj_hook.is_invalid() {
        return Err(PlatformError::OperationFailed(
            "SetWinEventHook(EVENT_OBJECT_CREATE..DESTROY, WINEVENT_OUTOFCONTEXT) failed".into(),
        ));
    }
    hooks.0.push(obj_hook);

    // SAFETY: `WINEVENT_OUTOFCONTEXT` delivers foreground changes without DLL injection.
    let fg_hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    if fg_hook.is_invalid() {
        return Err(PlatformError::OperationFailed(
            "SetWinEventHook(EVENT_SYSTEM_FOREGROUND..MINIMIZEEND, WINEVENT_OUTOFCONTEXT) failed"
                .into(),
        ));
    }
    hooks.0.push(fg_hook);
    Ok(hooks)
}

// SAFETY: Out-of-context WinEvent callback invoked by the OS on this UI thread's message loop.
unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    THREAD_WIN_EVENTS.with(|cell| {
        let mut counts = cell.get();
        counts.total = counts.total.saturating_add(1);
        match event {
            EVENT_OBJECT_CREATE | EVENT_OBJECT_DESTROY => {
                counts.object_lifecycle = counts.object_lifecycle.saturating_add(1);
            }
            EVENT_SYSTEM_FOREGROUND => {
                counts.foreground = counts.foreground.saturating_add(1);
            }
            EVENT_SYSTEM_MINIMIZEEND => {
                counts.minimize_end = counts.minimize_end.saturating_add(1);
            }
            _ => {}
        }
        cell.set(counts);
    });
}

// SAFETY: Standard Win32 window procedure for `ShellWatcherWindow`.
unsafe extern "system" fn watcher_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        // SAFETY: Clears `GWLP_USERDATA` and reclaims the window's `Rc<WatcherState>` once.
        let ptr = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) } as *const WatcherState;
        if !ptr.is_null() {
            // SAFETY: `ptr` was stored via `Rc::into_raw` when `hwnd` was attached.
            drop(unsafe { Rc::from_raw(ptr) });
        }
        // SAFETY: Forward `WM_NCDESTROY` to default window procedure.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `GWLP_USERDATA` points to `WatcherState` while alive.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WatcherState;
    // SAFETY: Accessed via shared reference exclusively on the owning UI thread.
    if let Some(state) = unsafe { ptr.as_ref() }
        && msg == state.taskbar_created_msg
        && state.taskbar_created_msg != 0
    {
        state
            .taskbar_created_count
            .set(state.taskbar_created_count.get().saturating_add(1));
        return LRESULT(0);
    }
    // SAFETY: Default Win32 message handling.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
