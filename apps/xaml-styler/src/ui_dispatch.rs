//! Safe marshaling of `IVisualTreeService3` calls onto the host's live XAML UI thread
//! via `Windows.System.DispatcherQueue` (XAML Islands / Explorer) or `CoreDispatcher` (UWP / Start).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::System::{DispatcherQueue, DispatcherQueueHandler, DispatcherQueueTimer};
use windows::UI::Core::{CoreDispatcher, CoreDispatcherPriority, DispatchedHandler};
use windows::core::Interface;

use crate::xaml_om::{ComPtr, IXamlDiagnosticsVtbl};

/// Captured XAML UI thread dispatcher (either WinRT `DispatcherQueue` or `CoreDispatcher`).
#[derive(Clone)]
pub enum UiDispatcher {
    Queue(DispatcherQueue),
    Core(CoreDispatcher),
}

/// Thread-safe holder populated on the first `OnVisualTreeChange` callback (XAML UI thread)
/// or via `IXamlDiagnostics::GetDispatcher()` fallback.
#[derive(Default)]
pub struct UiDispatcherSlot {
    inner: Mutex<Option<UiDispatcher>>,
    settle_timer: Mutex<Option<DispatcherQueueTimer>>,
}

impl UiDispatcherSlot {
    /// Captures `DispatcherQueue::GetForCurrentThread()` when invoked from the XAML UI thread.
    pub fn capture_from_current_ui_thread(&self) {
        let Ok(mut g) = self.inner.lock() else {
            return;
        };
        if g.is_some() {
            return;
        }
        if let Ok(dq) = DispatcherQueue::GetForCurrentThread() {
            *g = Some(UiDispatcher::Queue(dq));
        }
    }

    /// Fallback capture via `IXamlDiagnostics::GetDispatcher()` (returns `CoreDispatcher` on UWP).
    pub fn capture_from_diagnostics(&self, diag: &ComPtr<IXamlDiagnosticsVtbl>) {
        let Ok(mut g) = self.inner.lock() else {
            return;
        };
        if g.is_some() {
            return;
        }
        let mut raw_disp: *mut std::ffi::c_void = std::ptr::null_mut();
        // SAFETY: Queries `IXamlDiagnostics::GetDispatcher` for `IInspectable*` (`CoreDispatcher`).
        let hr = unsafe { (diag.vtbl().GetDispatcher)(diag.as_raw(), &raw mut raw_disp) };
        if hr.is_ok() && !raw_disp.is_null() {
            // SAFETY: Transfers owned COM ref from `GetDispatcher` to `IInspectable`, then QI to `CoreDispatcher`.
            let insp = unsafe { windows::core::IInspectable::from_raw(raw_disp) };
            if let Ok(cd) = insp.cast::<CoreDispatcher>() {
                *g = Some(UiDispatcher::Core(cd));
            }
        }
    }

    /// Executes `f` synchronously on the XAML UI thread (with a bounded timeout so it never hangs).
    pub fn run_on_ui_thread<T, F>(&self, f: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let disp = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| "XAML UI dispatcher not yet captured".to_owned())?;

        let (tx, rx) = mpsc::sync_channel::<Result<T, String>>(1);
        let f_cell = Mutex::new(Some(f));

        let invoke = move || {
            let task = f_cell.lock().ok().and_then(|mut g| g.take());
            if let Some(func) = task {
                let res = catch_unwind(AssertUnwindSafe(func))
                    .map_err(|_| "panic inside XAML UI-thread callback".to_owned());
                let _ = tx.send(res);
            }
        };

        match disp {
            UiDispatcher::Queue(dq) => {
                let handler = DispatcherQueueHandler::new(move || {
                    invoke();
                    Ok(())
                });
                let queued = dq
                    .TryEnqueue(&handler)
                    .map_err(|e| format!("DispatcherQueue::TryEnqueue: {e}"))?;
                if !queued {
                    return Err("DispatcherQueue::TryEnqueue returned false".to_owned());
                }
            }
            UiDispatcher::Core(cd) => {
                let handler = DispatchedHandler::new(move || {
                    invoke();
                    Ok(())
                });
                let _ = cd
                    .RunAsync(CoreDispatcherPriority::Normal, &handler)
                    .map_err(|e| format!("CoreDispatcher::RunAsync: {e}"))?;
            }
        }

        rx.recv_timeout(Duration::from_secs(4))
            .map_err(|e| format!("XAML UI-thread dispatch timeout/closed: {e}"))?
    }

    /// Posts `f` asynchronously onto the XAML UI thread without blocking the caller (safe to call
    /// directly inside `SizeChanged` / `LayoutUpdated` event callbacks on the UI thread).
    pub fn try_enqueue_ui<F>(&self, f: F) -> bool
    where
        F: FnOnce() + Send + 'static,
    {
        let Some(disp) = self.inner.lock().ok().and_then(|g| g.clone()) else {
            return false;
        };
        let f_cell = Mutex::new(Some(f));
        let invoke = move || {
            let task = f_cell.lock().ok().and_then(|mut g| g.take());
            if let Some(func) = task {
                let _ = catch_unwind(AssertUnwindSafe(func));
            }
        };
        match disp {
            UiDispatcher::Queue(dq) => {
                let handler = DispatcherQueueHandler::new(move || {
                    invoke();
                    Ok(())
                });
                dq.TryEnqueue(&handler).unwrap_or(false)
            }
            UiDispatcher::Core(cd) => {
                let handler = DispatchedHandler::new(move || {
                    invoke();
                    Ok(())
                });
                cd.RunAsync(CoreDispatcherPriority::Normal, &handler).is_ok()
            }
        }
    }

    /// Schedules (or resets) a single non-repeating WinRT `DispatcherQueueTimer` firing ONCE after
    /// `delay` on the XAML UI thread (0% idle CPU; settles after Windows 11 spring animations finish).
    pub fn schedule_settle_once<F>(&self, delay: Duration, f: F)
    where
        F: FnOnce() + Send + 'static,
    {
        let Some(UiDispatcher::Queue(dq)) = self.inner.lock().ok().and_then(|g| g.clone()) else {
            return;
        };
        let Ok(timer) = dq.CreateTimer() else {
            return;
        };
        let ticks = (delay.as_nanos() / 100) as i64;
        if timer.SetInterval(TimeSpan { Duration: ticks }).is_err()
            || timer.SetIsRepeating(false).is_err()
        {
            return;
        }
        let f_cell = Mutex::new(Some(f));
        let handler = TypedEventHandler::<DispatcherQueueTimer, windows::core::IInspectable>::new(
            move |sender, _| {
                if let Some(t) = sender.as_ref() {
                    let _ = t.Stop();
                }
                let task = f_cell.lock().ok().and_then(|mut g| g.take());
                if let Some(func) = task {
                    let _ = catch_unwind(AssertUnwindSafe(func));
                }
                Ok(())
            },
        );
        if timer.Tick(&handler).is_err() {
            return;
        }
        if let Ok(mut slot) = self.settle_timer.lock() {
            if let Some(prev) = slot.take() {
                let _ = prev.Stop();
            }
            if timer.Start().is_ok() {
                *slot = Some(timer);
            }
        }
    }

    /// Cancels and drops any pending one-shot settle timer immediately (called on `RevertAll` / unhook).
    pub fn cancel_settle_timer(&self) {
        if let Ok(mut slot) = self.settle_timer.lock()
            && let Some(prev) = slot.take()
        {
            let _ = prev.Stop();
        }
    }
}
