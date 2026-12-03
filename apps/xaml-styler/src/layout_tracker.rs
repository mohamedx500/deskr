//! Zero-polling WinRT `SizeChanged` + `LayoutUpdated` event-driven geometry tracker for
//! auto-fitting floating taskbar pills (`Bubbles`, `Dock-like`) with lossless token cleanup.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use windows::core::{GUID, HRESULT};

use crate::xaml_om::{
    ComPtr, EventRegistrationToken, IID_IAGILEOBJECT, IID_IEVENTHANDLER_INSPECTABLE,
    IID_IFRAMEWORKELEMENT, IID_ISIZECHANGEDEVENTHANDLER, IID_IUNKNOWN, IFrameworkElementVtbl,
    IUnknownVtbl, IXamlDiagnosticsVtbl, InstanceHandle, WinRtDelegateVtbl, query_interface,
};

const E_NOINTERFACE: HRESULT = HRESULT(-2147467262_i32); // 0x80004002
const S_OK: HRESULT = HRESULT(0);

/// Which WinRT `IFrameworkElement` event a subscription is bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventSubKind {
    SizeChanged,
    LayoutUpdated,
}

struct EventSubscription {
    handle: InstanceHandle,
    kind: EventSubKind,
    element: ComPtr<IFrameworkElementVtbl>,
    token: EventRegistrationToken,
}

/// Manages active WinRT `SizeChanged` and `LayoutUpdated` event tokens on the XAML UI thread.
pub struct DynamicLayoutTracker {
    active: AtomicBool,
    recalc_queued: AtomicBool,
    recalc_runs: AtomicU64,
    subscriptions: Mutex<Vec<EventSubscription>>,
}

impl Default for DynamicLayoutTracker {
    fn default() -> Self {
        Self {
            active: AtomicBool::new(false),
            recalc_queued: AtomicBool::new(false),
            recalc_runs: AtomicU64::new(0),
            subscriptions: Mutex::new(Vec::new()),
        }
    }
}

impl DynamicLayoutTracker {
    /// Returns the number of live registered WinRT event tokens (guaranteed `0` after `unhook_all`).
    pub fn active_subscription_count(&self) -> usize {
        self.subscriptions.lock().map(|s| s.len()).unwrap_or(0)
    }

    /// Returns total coalesced dynamic pill recalculations executed (for diagnostics & tests).
    pub fn recalc_runs(&self) -> u64 {
        self.recalc_runs.load(Ordering::Acquire)
    }

    /// Coalesces rapid `SizeChanged` / `LayoutUpdated` / `OnVisualTreeChange` triggers to at most
    /// ONE `DispatcherQueue` pass per frame.
    pub fn request_recalc<F>(&self, enqueue_ui: F)
    where
        F: FnOnce() -> bool,
    {
        if !self.active.load(Ordering::Acquire) {
            return;
        }
        if self
            .recalc_queued
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        if !enqueue_ui() {
            self.recalc_queued.store(false, Ordering::Release);
        }
    }

    /// Marks a queued UI-thread recalculation as entered and returns `true` if still active.
    pub fn begin_recalc_pass(&self) -> bool {
        self.recalc_queued.store(false, Ordering::Release);
        if !self.active.load(Ordering::Acquire) {
            return false;
        }
        self.recalc_runs.fetch_add(1, Ordering::Relaxed);
        true
    }

    /// Synchronizes WinRT event subscriptions on the XAML UI thread so every `(handle, kind)` in
    /// `targets` has exactly one registered handler, removing any obsolete ones cleanly.
    pub fn sync_subscriptions(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        targets: &[(InstanceHandle, EventSubKind)],
        on_event: Arc<dyn Fn() + Send + Sync + 'static>,
    ) {
        if targets.is_empty() {
            self.unhook_all();
            return;
        }

        let mut subs = match self.subscriptions.lock() {
            Ok(g) => g,
            Err(_) => return,
        };

        // 1. Unregister any stale subscriptions not in `targets`.
        let mut i = 0;
        while i < subs.len() {
            if !targets.contains(&(subs[i].handle, subs[i].kind)) {
                let removed = subs.swap_remove(i);
                unregister_subscription(removed);
            } else {
                i += 1;
            }
        }

        // 2. Register missing subscriptions on the XAML UI thread.
        for &(handle, kind) in targets {
            if subs.iter().any(|s| s.handle == handle && s.kind == kind) {
                continue;
            }
            if let Some(sub) = register_subscription(diag, handle, kind, Arc::clone(&on_event)) {
                subs.push(sub);
            }
        }

        self.active.store(!subs.is_empty(), Ordering::Release);
    }

    /// Unregisters EVERY WinRT `SizeChanged` and `LayoutUpdated` event token and releases all COM
    /// references immediately (MUST be called on the XAML UI thread on `RevertAll` or teardown).
    pub fn unhook_all(&self) {
        self.active.store(false, Ordering::Release);
        self.recalc_queued.store(false, Ordering::Release);
        let drained: Vec<EventSubscription> = match self.subscriptions.lock() {
            Ok(mut g) => std::mem::take(&mut *g),
            Err(_) => return,
        };
        for sub in drained {
            unregister_subscription(sub);
        }
    }
}

fn register_subscription(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    kind: EventSubKind,
    on_event: Arc<dyn Fn() + Send + Sync + 'static>,
) -> Option<EventSubscription> {
    let mut raw_insp: *mut c_void = std::ptr::null_mut();
    // SAFETY: Resolves live XAML object for `handle` on the XAML UI thread.
    let hr = unsafe {
        (diag.vtbl().GetIInspectableFromHandle)(diag.as_raw(), handle, &raw mut raw_insp)
    };
    if !hr.is_ok() || raw_insp.is_null() {
        return None;
    }
    // SAFETY: Takes ownership of returned `IInspectable` COM ref.
    let insp = unsafe { ComPtr::<IUnknownVtbl>::from_raw(raw_insp) }?;
    // SAFETY: Standard COM `QueryInterface` for `Windows.UI.Xaml.IFrameworkElement`.
    let fe: ComPtr<IFrameworkElementVtbl> =
        unsafe { query_interface(insp.as_raw(), &IID_IFRAMEWORKELEMENT) }.ok()?;

    let handler_iid = match kind {
        EventSubKind::SizeChanged => IID_ISIZECHANGEDEVENTHANDLER,
        EventSubKind::LayoutUpdated => IID_IEVENTHANDLER_INSPECTABLE,
    };
    let delegate = ComEventDelegate::create(handler_iid, on_event);
    let mut token = EventRegistrationToken::default();

    // SAFETY: Calls verified `IFrameworkElement` slot 47 (`add_SizeChanged`) or slot 49
    // (`add_LayoutUpdated`) with a valid COM delegate matching `handler_iid` on the XAML UI thread.
    let ahr = match kind {
        EventSubKind::SizeChanged => unsafe {
            (fe.vtbl().add_SizeChanged)(fe.as_raw(), delegate.as_raw(), &raw mut token)
        },
        EventSubKind::LayoutUpdated => unsafe {
            (fe.vtbl().add_LayoutUpdated)(fe.as_raw(), delegate.as_raw(), &raw mut token)
        },
    };
    // Drop our temporary local ref (`WinRT` holds its own AddRef'd ref until `remove_*`).
    drop(delegate);

    if ahr.is_ok() && token.value != 0 {
        Some(EventSubscription {
            handle,
            kind,
            element: fe,
            token,
        })
    } else {
        None
    }
}

fn unregister_subscription(sub: EventSubscription) {
    // SAFETY: Calls verified `IFrameworkElement` slot 48 (`remove_SizeChanged`) or slot 50
    // (`remove_LayoutUpdated`) with the exact token returned by `add_*` on the XAML UI thread.
    let _ = match sub.kind {
        EventSubKind::SizeChanged => unsafe {
            (sub.element.vtbl().remove_SizeChanged)(sub.element.as_raw(), sub.token)
        },
        EventSubKind::LayoutUpdated => unsafe {
            (sub.element.vtbl().remove_LayoutUpdated)(sub.element.as_raw(), sub.token)
        },
    };
    drop(sub.element);
}

#[repr(C)]
struct ComEventDelegate {
    vtbl: &'static WinRtDelegateVtbl,
    ref_count: AtomicU32,
    handler_iid: GUID,
    on_event: Arc<dyn Fn() + Send + Sync + 'static>,
}

static DELEGATE_VTBL: WinRtDelegateVtbl = WinRtDelegateVtbl {
    base: IUnknownVtbl {
        QueryInterface: delegate_qi,
        AddRef: delegate_add_ref,
        Release: delegate_release,
    },
    Invoke: delegate_invoke,
};

impl ComEventDelegate {
    fn create(
        handler_iid: GUID,
        on_event: Arc<dyn Fn() + Send + Sync + 'static>,
    ) -> ComPtr<WinRtDelegateVtbl> {
        let boxed = Box::new(Self {
            vtbl: &DELEGATE_VTBL,
            ref_count: AtomicU32::new(1),
            handler_iid,
            on_event,
        });
        let raw = Box::into_raw(boxed).cast::<c_void>();
        // SAFETY: Newly allocated valid `ComEventDelegate` with `ref_count == 1`.
        unsafe { ComPtr::from_raw(raw) }.unwrap_or_else(|| unreachable!())
    }
}

unsafe extern "system" fn delegate_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() || this.is_null() {
        return HRESULT(-2147467261_i32); // E_POINTER
    }
    // SAFETY: `this` is a live `ComEventDelegate` pointer and `riid`/`ppv` are valid out-pointers.
    unsafe {
        *ppv = std::ptr::null_mut();
        let me = &*this.cast::<ComEventDelegate>();
        let iid = *riid;
        if iid == IID_IUNKNOWN || iid == me.handler_iid || iid == IID_IAGILEOBJECT {
            me.ref_count.fetch_add(1, Ordering::Relaxed);
            *ppv = this;
            S_OK
        } else {
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn delegate_add_ref(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` is a live `ComEventDelegate` pointer.
    unsafe {
        let me = &*this.cast::<ComEventDelegate>();
        me.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }
}

unsafe extern "system" fn delegate_release(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` is a live `ComEventDelegate` pointer allocated via `Box::into_raw`.
    unsafe {
        let me = &*this.cast::<ComEventDelegate>();
        let prev = me.ref_count.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this.cast::<ComEventDelegate>()));
            0
        } else {
            prev.saturating_sub(1)
        }
    }
}

unsafe extern "system" fn delegate_invoke(
    this: *mut c_void,
    _sender: *mut c_void,
    _args: *mut c_void,
) -> HRESULT {
    if this.is_null() {
        return S_OK;
    }
    // SAFETY: `this` is a live `ComEventDelegate` while WinRT invokes it.
    let cb = unsafe { Arc::clone(&(*this.cast::<ComEventDelegate>()).on_event) };
    let _ = catch_unwind(AssertUnwindSafe(move || cb()));
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_coalesces_requests_and_clears_on_unhook() {
        let tracker = DynamicLayoutTracker::default();
        assert_eq!(tracker.active_subscription_count(), 0);
        // Inactive tracker drops requests cleanly.
        let calls = Arc::new(AtomicU32::new(0));
        let c1 = Arc::clone(&calls);
        tracker.request_recalc(move || {
            c1.fetch_add(1, Ordering::Relaxed);
            true
        });
        assert_eq!(calls.load(Ordering::Relaxed), 0);

        // Once active, multiple rapid requests coalesce into ONE enqueue until `begin_recalc_pass`.
        tracker.active.store(true, Ordering::Release);
        for _ in 0..10 {
            let c = Arc::clone(&calls);
            tracker.request_recalc(move || {
                c.fetch_add(1, Ordering::Relaxed);
                true
            });
        }
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(tracker.begin_recalc_pass());
        assert_eq!(tracker.recalc_runs(), 1);

        // Next pass can enqueue again.
        let c2 = Arc::clone(&calls);
        tracker.request_recalc(move || {
            c2.fetch_add(1, Ordering::Relaxed);
            true
        });
        assert_eq!(calls.load(Ordering::Relaxed), 2);

        // Unhook resets active flag and cancels pending state.
        tracker.unhook_all();
        assert!(!tracker.begin_recalc_pass());
        assert_eq!(tracker.active_subscription_count(), 0);
    }

    #[test]
    fn com_delegate_refcount_and_qi_lifecycle() {
        let fired = Arc::new(AtomicU32::new(0));
        let f = Arc::clone(&fired);
        let ptr = ComEventDelegate::create(
            IID_ISIZECHANGEDEVENTHANDLER,
            Arc::new(move || {
                f.fetch_add(1, Ordering::Relaxed);
            }),
        );
        // SAFETY: Tests QI, Invoke, and Release on our local COM delegate.
        unsafe {
            let iid = IID_ISIZECHANGEDEVENTHANDLER;
            let mut out: *mut c_void = std::ptr::null_mut();
            let hr = (ptr.vtbl().base.QueryInterface)(
                ptr.as_raw(),
                &raw const iid,
                &raw mut out,
            );
            assert!(hr.is_ok() && !out.is_null());
            let ihr = (ptr.vtbl().Invoke)(out, std::ptr::null_mut(), std::ptr::null_mut());
            assert!(ihr.is_ok());
            assert_eq!(fired.load(Ordering::Relaxed), 1);
            let rem = (ptr.vtbl().base.Release)(out);
            assert_eq!(rem, 1);
        }
        drop(ptr);
    }
}
