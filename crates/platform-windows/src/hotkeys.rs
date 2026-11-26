//! Event-driven Windows global hotkeys (`RegisterHotKey` with `MOD_NOREPEAT` + `WM_HOTKEY`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use deskr_core::{HotkeyAction, HotkeyChord};
use deskr_platform::{HostInputEvent, HotkeyHost, PlatformError};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetWindowLongPtrW, SetWindowLongPtrW,
    WM_HOTKEY, WM_NCDESTROY, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::win32_raii::{OwnedHwnd, RegisteredClass};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};

static HOTKEY_CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);

struct HotkeyWindowState {
    tx: mpsc::Sender<HostInputEvent>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    bindings: RefCell<Vec<(i32, HotkeyAction)>>,
}

/// Event-driven global hotkey host owning a dedicated hidden `WS_POPUP` message window.
pub struct WindowsHotkeyHost {
    handle: OwnedHwnd,
    state: Rc<HotkeyWindowState>,
}

impl WindowsHotkeyHost {
    /// Creates an unowned hidden hotkey window emitting [`HostInputEvent::HotkeyTriggered`].
    pub fn create(
        tx: mpsc::Sender<HostInputEvent>,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, PlatformError> {
        let class_name = format!(
            "DeskrHotkeyHost_{}_{}",
            std::process::id(),
            HOTKEY_CLASS_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let class = RegisteredClass::register(&class_name, hotkey_wndproc)?;
        let hwnd = create_hidden_hotkey_hwnd(class.hinstance(), class.class_pcwstr())?;
        let state = Rc::new(HotkeyWindowState {
            tx,
            wakeup,
            bindings: RefCell::new(Vec::new()),
        });
        let handle = OwnedHwnd::attach_state(hwnd, class, &state);
        Ok(Self { handle, state })
    }
}

impl HotkeyHost for WindowsHotkeyHost {
    fn register_hotkeys(
        &mut self,
        bindings: &[(HotkeyAction, HotkeyChord)],
    ) -> Result<(), PlatformError> {
        self.unregister_all();
        let hwnd = self.handle.hwnd();
        let mut active = self.state.bindings.borrow_mut();
        for (idx, (action, chord)) in bindings.iter().enumerate() {
            let id = (idx + 1) as i32;
            let mods = to_win32_modifiers(chord);
            // SAFETY: `hwnd` belongs to this UI thread; `MOD_NOREPEAT` avoids repeat storms.
            if unsafe { RegisterHotKey(Some(hwnd), id, mods, chord.vk) }.is_ok() {
                active.push((id, *action));
            } else {
                tracing::warn!(chord = %chord.canonical, "RegisterHotKey unavailable (already claimed)");
            }
        }
        Ok(())
    }

    fn unregister_all(&mut self) {
        let hwnd = self.handle.hwnd();
        let mut active = self.state.bindings.borrow_mut();
        for (id, _) in active.drain(..) {
            // SAFETY: Unregisters hotkey `id` previously registered on `hwnd`.
            let _ = unsafe { UnregisterHotKey(Some(hwnd), id) };
        }
    }
}

impl Drop for WindowsHotkeyHost {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

fn to_win32_modifiers(chord: &HotkeyChord) -> HOT_KEY_MODIFIERS {
    let mut m = MOD_NOREPEAT;
    if chord.modifiers.ctrl {
        m |= MOD_CONTROL;
    }
    if chord.modifiers.alt {
        m |= MOD_ALT;
    }
    if chord.modifiers.shift {
        m |= MOD_SHIFT;
    }
    if chord.modifiers.win {
        m |= MOD_WIN;
    }
    m
}

fn create_hidden_hotkey_hwnd(hinstance: HINSTANCE, cls: PCWSTR) -> Result<HWND, PlatformError> {
    // SAFETY: Hidden unowned `WS_POPUP` window solely for `WM_HOTKEY` delivery.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls,
            w!("deskr_hotkey_host"),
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
            "CreateWindowExW(HotkeyHost) failed".into(),
        )),
    }
}

// SAFETY: Standard Win32 window procedure for `WindowsHotkeyHost`.
unsafe extern "system" fn hotkey_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        // SAFETY: Clears `GWLP_USERDATA` and drops `Rc<HotkeyWindowState>` once.
        let ptr = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) } as *const HotkeyWindowState;
        if !ptr.is_null() {
            // SAFETY: `ptr` originated from `Rc::into_raw`.
            drop(unsafe { Rc::from_raw(ptr) });
        }
        // SAFETY: Forward `WM_NCDESTROY` to `DefWindowProcW`.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `GWLP_USERDATA` points to `HotkeyWindowState` on this thread.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const HotkeyWindowState;
    // SAFETY: Shared access on owning UI thread.
    let state = unsafe { ptr.as_ref() };
    if msg == WM_HOTKEY
        && let Some(state) = state
    {
        let id = wparam.0 as i32;
        if let Some((_, action)) = state.bindings.borrow().iter().find(|(k, _)| *k == id)
            && state
                .tx
                .send(HostInputEvent::HotkeyTriggered(*action))
                .is_ok()
            && let Some(wake) = &state.wakeup
        {
            wake();
        }
        return LRESULT(0);
    }
    // SAFETY: Default message processing.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
