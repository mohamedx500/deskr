//! Zero-polling WinRT event + `CompositionTarget::Rendering` VSync burst tracker and critically
//! damped spring interpolator for instant, smooth auto-fitting taskbar pills (`0.00%` idle CPU).

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{GUID, HRESULT};

use crate::xaml_om::{
    ComPtr, EventRegistrationToken, ICompositionTargetStaticsVtbl, IFrameworkElementVtbl,
    IID_IAGILEOBJECT, IID_IEVENTHANDLER_INSPECTABLE, IID_IFRAMEWORKELEMENT,
    IID_ISIZECHANGEDEVENTHANDLER, IID_IUNKNOWN, IUnknownVtbl, IXamlDiagnosticsVtbl, InstanceHandle,
    WinRtDelegateVtbl, get_composition_target_statics, query_interface,
};

const E_NOINTERFACE: HRESULT = HRESULT(-2147467262_i32); // 0x80004002
const S_OK: HRESULT = HRESULT(0);

const BURST_WINDOW: Duration = Duration::from_millis(520);
const BURST_MAX_LIFETIME: Duration = Duration::from_millis(1600);
const STABLE_UNHOOK_DELAY: Duration = Duration::from_millis(150);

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

struct RenderingBurst {
    statics: ComPtr<ICompositionTargetStaticsVtbl>,
    token: EventRegistrationToken,
    started_at: Instant,
    deadline: Instant,
    last_frame_at: Instant,
    stable_since: Option<Instant>,
}

/// Critically damped spring tracking `(left, width)` smoothly across VSync frames (`60Hz–165Hz`).
#[derive(Debug, Clone, Copy)]
pub struct PillSpringState {
    pub cur_left: f64,
    pub cur_width: f64,
    pub vel_left: f64,
    pub vel_width: f64,
    pub target_left: f64,
    pub target_width: f64,
}

impl PillSpringState {
    pub fn snapped(left: f64, width: f64) -> Self {
        Self {
            cur_left: left,
            cur_width: width,
            vel_left: 0.0,
            vel_width: 0.0,
            target_left: left,
            target_width: width,
        }
    }

    /// Advances `(cur_left, cur_width)` toward `(target_left, target_width)` by `dt_secs`.
    /// Returns `(target_moved, settled)`.
    pub fn step(
        &mut self,
        target_left: f64,
        target_width: f64,
        dt_secs: f64,
        animate: bool,
    ) -> (bool, bool) {
        let target_moved = (target_left - self.target_left).abs() >= 0.4
            || (target_width - self.target_width).abs() >= 0.4;
        self.target_left = target_left;
        self.target_width = target_width;

        if !animate {
            self.cur_left = target_left;
            self.cur_width = target_width;
            self.vel_left = 0.0;
            self.vel_width = 0.0;
            return (target_moved, true);
        }

        // Critically damped spring (`stiffness = 850`, `damping = 58.3` -> zeta = 1.00, crisp zero-overshoot).
        const K: f64 = 850.0;
        const C: f64 = 58.3;
        let dt = dt_secs.clamp(0.001, 0.033);

        // Semi-implicit Euler in 2 sub-steps for rock-solid stability even at 60Hz.
        let sub_dt = dt * 0.5;
        for _ in 0..2 {
            let a_l = K * (self.target_left - self.cur_left) - C * self.vel_left;
            self.vel_left += a_l * sub_dt;
            self.cur_left += self.vel_left * sub_dt;

            let a_w = K * (self.target_width - self.cur_width) - C * self.vel_width;
            self.vel_width += a_w * sub_dt;
            self.cur_width += self.vel_width * sub_dt;
        }

        // Guard against icons clipping outside during fast expansion: keep expanded pill within
        // 35% of target immediately so icons stay smoothly cradled without a hard teleport.
        let target_right = self.target_left + self.target_width;
        let cur_right = self.cur_left + self.cur_width;
        if self.target_left < self.cur_left - 2.0 {
            self.cur_left = self
                .cur_left
                .min(self.target_left + (self.cur_left - self.target_left) * 0.65);
        }
        if target_right > cur_right + 2.0 {
            let next_right = cur_right.max(target_right - (target_right - cur_right) * 0.65);
            self.cur_width = (next_right - self.cur_left).max(40.0);
        }
        self.cur_width = self.cur_width.max(40.0);

        let dl = (self.target_left - self.cur_left).abs();
        let dw = (self.target_width - self.cur_width).abs();
        let settled =
            dl < 0.35 && dw < 0.35 && self.vel_left.abs() < 2.0 && self.vel_width.abs() < 2.0;
        if settled {
            self.cur_left = self.target_left;
            self.cur_width = self.target_width;
            self.vel_left = 0.0;
            self.vel_width = 0.0;
        }
        (target_moved, settled)
    }
}

type UiTriggerCallback = Arc<dyn Fn() + Send + Sync + 'static>;

/// Manages WinRT `SizeChanged`, `LayoutUpdated`, and burst `CompositionTarget::Rendering` tokens
/// on the XAML UI thread, guaranteeing `0.00%` idle CPU when settled or reverted.
pub struct DynamicLayoutTracker {
    active: AtomicBool,
    rendering_active: AtomicBool,
    recalc_runs: AtomicU64,
    vsync_frames_rendered: AtomicU64,
    subscriptions: Mutex<Vec<EventSubscription>>,
    burst: Mutex<Option<RenderingBurst>>,
    trigger_cb: Mutex<Option<UiTriggerCallback>>,
}

impl Default for DynamicLayoutTracker {
    fn default() -> Self {
        Self {
            active: AtomicBool::new(false),
            rendering_active: AtomicBool::new(false),
            recalc_runs: AtomicU64::new(0),
            vsync_frames_rendered: AtomicU64::new(0),
            subscriptions: Mutex::new(Vec::new()),
            burst: Mutex::new(None),
            trigger_cb: Mutex::new(None),
        }
    }
}

impl DynamicLayoutTracker {
    /// Returns live registered `SizeChanged` + `LayoutUpdated` event tokens (`0` after `unhook_all`).
    pub fn active_subscription_count(&self) -> usize {
        self.subscriptions.lock().map(|s| s.len()).unwrap_or(0)
    }

    /// Returns whether `CompositionTarget::Rendering` VSync burst is currently active (`false` when idle!).
    pub fn is_rendering_active(&self) -> bool {
        self.rendering_active.load(Ordering::Acquire)
    }

    /// Returns total layout/burst triggers processed.
    pub fn recalc_runs(&self) -> u64 {
        self.recalc_runs.load(Ordering::Acquire)
    }

    /// Returns total `CompositionTarget::Rendering` VSync frames executed.
    pub fn vsync_frames_rendered(&self) -> u64 {
        self.vsync_frames_rendered.load(Ordering::Acquire)
    }

    /// Fires the registered UI-thread burst trigger immediately (0ms delay from `OnVisualTreeChange`).
    pub fn fire_ui_trigger_now(&self) {
        if !self.active.load(Ordering::Acquire) {
            return;
        }
        let cb = self.trigger_cb.lock().ok().and_then(|g| g.clone());
        if let Some(f) = cb {
            f();
        }
    }

    /// Starts or extends a short `CompositionTarget::Rendering` VSync burst directly on the XAML UI
    /// thread (`0ms` delay; automatically unregisters once geometry settles so idle CPU = `0.00%`).
    pub fn start_or_extend_vsync_burst(&self, on_vsync_tick: UiTriggerCallback) {
        if !self.active.load(Ordering::Acquire) {
            return;
        }
        self.recalc_runs.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();
        if let Ok(mut guard) = self.burst.lock() {
            if let Some(ref mut b) = *guard {
                let capped = b.started_at + BURST_MAX_LIFETIME;
                b.deadline = (now + BURST_WINDOW).min(capped);
                b.stable_since = None;
                return;
            }
        } else {
            return;
        }

        let Some(statics) = get_composition_target_statics() else {
            on_vsync_tick();
            return;
        };

        let mut token = EventRegistrationToken::default();
        let delegate =
            ComEventDelegate::create(IID_IEVENTHANDLER_INSPECTABLE, Arc::clone(&on_vsync_tick));
        // SAFETY: Calls verified `ICompositionTargetStatics::add_Rendering` (slot 6) on XAML UI thread.
        let hr = unsafe {
            (statics.vtbl().add_Rendering)(statics.as_raw(), delegate.as_raw(), &raw mut token)
        };
        drop(delegate);

        if hr.is_ok() && token.value != 0 {
            if let Ok(mut guard) = self.burst.lock() {
                if let Some(prev) = guard.replace(RenderingBurst {
                    statics,
                    token,
                    started_at: now,
                    deadline: now + BURST_WINDOW,
                    last_frame_at: now,
                    stable_since: None,
                }) {
                    unregister_rendering(prev);
                }
                self.rendering_active.store(true, Ordering::Release);
            }
            // Execute frame #0 immediately for strict 0ms latency!
            on_vsync_tick();
        } else {
            on_vsync_tick();
        }
    }

    /// Computes frame delta `dt_secs` at the start of a `CompositionTarget::Rendering` tick.
    pub fn begin_vsync_frame(&self) -> Option<f64> {
        if !self.active.load(Ordering::Acquire) {
            return None;
        }
        let now = Instant::now();
        let mut guard = self.burst.lock().ok()?;
        let b = guard.as_mut()?;
        let dt = now
            .duration_since(b.last_frame_at)
            .as_secs_f64()
            .clamp(0.001, 0.033);
        b.last_frame_at = now;
        self.vsync_frames_rendered.fetch_add(1, Ordering::Relaxed);
        Some(dt)
    }

    /// Updates burst settle state after a VSync frame and IMMEDIATELY unregisters
    /// `CompositionTarget::Rendering` when geometry has stabilized (`0.00%` idle CPU!).
    pub fn finish_vsync_frame(&self, target_moved: bool, spring_settled: bool) {
        let now = Instant::now();
        let to_stop = if let Ok(mut guard) = self.burst.lock() {
            if let Some(ref mut b) = *guard {
                if target_moved {
                    b.stable_since = None;
                    let capped = b.started_at + BURST_MAX_LIFETIME;
                    b.deadline = (now + BURST_WINDOW).min(capped);
                    None
                } else {
                    let should_stop = if now >= b.deadline {
                        true
                    } else if spring_settled {
                        let since = *b.stable_since.get_or_insert(now);
                        now.duration_since(since) >= STABLE_UNHOOK_DELAY
                    } else {
                        b.stable_since = None;
                        false
                    };
                    if should_stop { guard.take() } else { None }
                }
            } else {
                None
            }
        } else {
            None
        };

        if let Some(done) = to_stop {
            self.rendering_active.store(false, Ordering::Release);
            unregister_rendering(done);
        }
    }

    /// Immediately stops any active `CompositionTarget::Rendering` VSync burst on the XAML UI thread.
    pub fn stop_vsync_burst(&self) {
        self.rendering_active.store(false, Ordering::Release);
        let removed = self.burst.lock().ok().and_then(|mut g| g.take());
        if let Some(b) = removed {
            unregister_rendering(b);
        }
    }

    /// Synchronizes WinRT `SizeChanged` + `LayoutUpdated` subscriptions on the XAML UI thread.
    pub fn sync_subscriptions(
        &self,
        diag: &ComPtr<IXamlDiagnosticsVtbl>,
        targets: &[(InstanceHandle, EventSubKind)],
        on_event: UiTriggerCallback,
    ) {
        if targets.is_empty() {
            self.unhook_all();
            return;
        }
        if let Ok(mut cb) = self.trigger_cb.lock() {
            *cb = Some(Arc::clone(&on_event));
        }

        let mut subs = match self.subscriptions.lock() {
            Ok(g) => g,
            Err(_) => return,
        };

        // 1. Unregister stale subscriptions not in `targets`.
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

    /// Unregisters EVERY WinRT `CompositionTarget::Rendering`, `SizeChanged`, and `LayoutUpdated`
    /// token immediately on the XAML UI thread (called on `RevertAll` or teardown).
    pub fn unhook_all(&self) {
        self.active.store(false, Ordering::Release);
        if let Ok(mut cb) = self.trigger_cb.lock() {
            *cb = None;
        }
        self.stop_vsync_burst();
        let drained: Vec<EventSubscription> = match self.subscriptions.lock() {
            Ok(mut g) => std::mem::take(&mut *g),
            Err(_) => return,
        };
        for sub in drained {
            unregister_subscription(sub);
        }
    }
}

fn unregister_rendering(b: RenderingBurst) {
    // SAFETY: Calls verified `ICompositionTargetStatics::remove_Rendering` (slot 7) on XAML UI thread.
    let _ = unsafe { (b.statics.vtbl().remove_Rendering)(b.statics.as_raw(), b.token) };
    drop(b.statics);
}

fn register_subscription(
    diag: &ComPtr<IXamlDiagnosticsVtbl>,
    handle: InstanceHandle,
    kind: EventSubKind,
    on_event: UiTriggerCallback,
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
    on_event: UiTriggerCallback,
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
    fn create(handler_iid: GUID, on_event: UiTriggerCallback) -> ComPtr<WinRtDelegateVtbl> {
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
    fn spring_converges_smoothly_without_overshoot_and_snaps_on_reduced_motion() {
        // Reduced motion snaps immediately in 1 step.
        let mut s_rm = PillSpringState::snapped(700.0, 500.0);
        let (moved, settled) = s_rm.step(580.0, 740.0, 0.016, false);
        assert!(moved && settled);
        assert!((s_rm.cur_left - 580.0).abs() < 0.01);
        assert!((s_rm.cur_width - 740.0).abs() < 0.01);

        // Animated expansion converges crisply within ~25 frames at 60Hz (~400ms) with zero overshoot.
        let mut s = PillSpringState::snapped(700.0, 500.0);
        let mut settled_at = None;
        for frame in 0..40 {
            let (_, done) = s.step(580.0, 740.0, 1.0 / 60.0, true);
            assert!(s.cur_left >= 578.0 && s.cur_width <= 742.0);
            if done {
                settled_at = Some(frame);
                break;
            }
        }
        assert!(settled_at.is_some(), "spring must settle cleanly");
        assert!((s.cur_left - 580.0).abs() < 0.01);
        assert!((s.cur_width - 740.0).abs() < 0.01);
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
            let hr = (ptr.vtbl().base.QueryInterface)(ptr.as_raw(), &raw const iid, &raw mut out);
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
