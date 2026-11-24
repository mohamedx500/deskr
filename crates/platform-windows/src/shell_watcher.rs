//! Unowned shell-event watcher (`TaskbarCreated` + `WINEVENT_OUTOFCONTEXT` hooks).

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, EVENT_OBJECT_CREATE,
    EVENT_OBJECT_DESTROY, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, GWLP_USERDATA,
    GetWindowLongPtrW, RegisterClassExW, RegisterWindowMessageW, SetWindowLongPtrW,
    UnregisterClassW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CREATE, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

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
    taskbar_created_count: u32,
}

/// Hidden unowned top-level window that survives Explorer restarts to receive `TaskbarCreated`.
pub struct ShellWatcherWindow {
    hwnd: HWND,
    class_name_w: Vec<u16>,
    hooks: Vec<HWINEVENTHOOK>,
}

impl ShellWatcherWindow {
    /// Creates an unowned hidden `WS_POPUP` watcher and installs `WINEVENT_OUTOFCONTEXT` hooks.
    pub fn create() -> Result<Self, PlatformError> {
        let class_name = format!(
            "DeskrShellWatcher_{}_{}",
            std::process::id(),
            WATCHER_CLASS_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let class_name_w: Vec<u16> = class_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `GetModuleHandleW(None)` retrieves the current process module handle.
        let hinstance = unsafe { GetModuleHandleW(None) }
            .map_err(|e| PlatformError::OperationFailed(format!("GetModuleHandleW failed: {e}")))?;

        let wc = WNDCLASSEXW {
            cbSize: u32::try_from(std::mem::size_of::<WNDCLASSEXW>())
                .map_err(|e| PlatformError::OperationFailed(format!("WNDCLASSEXW size: {e}")))?,
            lpfnWndProc: Some(watcher_wndproc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name_w.as_ptr()),
            ..Default::default()
        };
        // SAFETY: `wc` is valid and `class_name_w` is null-terminated UTF-16.
        if unsafe { RegisterClassExW(&wc) } == 0 {
            return Err(PlatformError::OperationFailed(
                "RegisterClassExW(ShellWatcher) failed".into(),
            ));
        }

        // SAFETY: `"TaskbarCreated"` is a static null-terminated UTF-16 string.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let state_ptr = Box::into_raw(Box::new(WatcherState {
            taskbar_created_msg,
            taskbar_created_count: 0,
        }));

        // SAFETY: Unowned hidden top-level `WS_POPUP` receives `TaskbarCreated` broadcasts.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(class_name_w.as_ptr()),
                w!("deskr_shell_watcher"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinstance.into()),
                Some(state_ptr.cast()),
            )
        };
        let hwnd = match hwnd {
            Ok(h) if !h.0.is_null() => h,
            Ok(_) | Err(_) => {
                // SAFETY: Reclaim `state_ptr` and unregister class on creation failure.
                let _ = unsafe { Box::from_raw(state_ptr) };
                // SAFETY: `class_name_w` was registered above.
                let _ = unsafe {
                    UnregisterClassW(PCWSTR(class_name_w.as_ptr()), Some(hinstance.into()))
                };
                return Err(PlatformError::OperationFailed(
                    "CreateWindowExW(ShellWatcher) failed".into(),
                ));
            }
        };

        let hooks = install_outofcontext_hooks()?;
        Ok(Self {
            hwnd,
            class_name_w,
            hooks,
        })
    }

    /// Returns how many `TaskbarCreated` broadcasts this watcher has received.
    #[must_use]
    pub fn taskbar_created_count(&self) -> u32 {
        // SAFETY: `GWLP_USERDATA` points to `WatcherState` until `Drop`.
        let ptr = unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) } as *const WatcherState;
        // SAFETY: Valid on this UI thread while `ShellWatcherWindow` is alive.
        unsafe { ptr.as_ref() }.map_or(0, |s| s.taskbar_created_count)
    }

    /// Returns the `WINEVENT_OUTOFCONTEXT` callback counts observed on this thread.
    #[must_use]
    pub fn win_event_counts(&self) -> WinEventCounts {
        THREAD_WIN_EVENTS.with(Cell::get)
    }
}

impl Drop for ShellWatcherWindow {
    fn drop(&mut self) {
        for hook in self.hooks.drain(..) {
            // SAFETY: Each hook handle was installed on this thread.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        // SAFETY: Read and clear `GWLP_USERDATA` before destroying `self.hwnd`.
        let ptr = unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) } as *mut WatcherState;
        // SAFETY: Prevents `wndproc` from dereferencing freed memory.
        unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
        // SAFETY: Destroy owned watcher window.
        let _ = unsafe { DestroyWindow(self.hwnd) };
        if !ptr.is_null() {
            // SAFETY: Reclaim `Box<WatcherState>`.
            let _ = unsafe { Box::from_raw(ptr) };
        }
        // SAFETY: Unregister unique class name.
        if let Ok(hinst) = unsafe { GetModuleHandleW(None) } {
            let cls = PCWSTR(self.class_name_w.as_ptr());
            // SAFETY: `self.class_name_w` was registered by `create`.
            let _ = unsafe { UnregisterClassW(cls, Some(hinst.into())) };
        }
    }
}

fn install_outofcontext_hooks() -> Result<Vec<HWINEVENTHOOK>, PlatformError> {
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
    let mut hooks = Vec::new();
    if !obj_hook.is_invalid() {
        hooks.push(obj_hook);
    }
    if !fg_hook.is_invalid() {
        hooks.push(fg_hook);
    }
    if hooks.is_empty() {
        return Err(PlatformError::OperationFailed(
            "SetWinEventHook(WINEVENT_OUTOFCONTEXT) failed".into(),
        ));
    }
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
    if msg == WM_CREATE {
        // SAFETY: `lparam` points to `CREATESTRUCTW` during `WM_CREATE`.
        let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        // SAFETY: Stores `WatcherState` pointer into `GWLP_USERDATA`.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize) };
        return LRESULT(0);
    }
    // SAFETY: `GWLP_USERDATA` points to `WatcherState` while alive.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WatcherState;
    // SAFETY: Accessed exclusively on the owning UI thread.
    if let Some(state) = unsafe { ptr.as_mut() }
        && msg == state.taskbar_created_msg
        && state.taskbar_created_msg != 0
    {
        state.taskbar_created_count = state.taskbar_created_count.saturating_add(1);
        return LRESULT(0);
    }
    // SAFETY: Default Win32 message handling.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
