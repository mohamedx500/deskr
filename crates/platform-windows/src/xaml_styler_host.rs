//! Non-blocking latest-wins `--host` coordinator for real Windows 11 XAML Taskbar & Start Menu
//! styling via isolated `deskr_xaml_styler.dll`, external `profiles.json`, and 30s 2-crash kill-switch.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use deskr_core::{PersonalizationConfig, WindowsBuildCapabilities, parse_windows_build_number};
use deskr_ipc::XamlStylerStatusInfo;

use crate::win32_raii::OwnedEvent;
use crate::xaml_styler_worker::run_xaml_worker_loop;

/// Latest desired shell styling state submitted non-blockingly from `--host`'s main loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingXamlTarget {
    pub generation: u64,
    pub safe_mode: bool,
    pub enabled: bool,
    pub safe_disabled: bool,
    pub want_tb: bool,
    pub tb_preset: String,
    pub want_sm: bool,
    pub sm_preset: String,
    pub accent_rgb: u32,
    pub custom_tint_rgb: Option<u32>,
    pub opacity_pct: u8,
    pub sm_custom_tint_rgb: Option<u32>,
    pub sm_opacity_pct: u8,
    pub sm_folder_morph: bool,
    pub data_dir: PathBuf,
    pub now_mono: Duration,
}

#[derive(Default)]
pub(crate) struct XamlWorkerMailbox {
    pub target: Option<PendingXamlTarget>,
    pub shell_reapply: bool,
    pub taskbar_created: bool,
    pub reset_breaker: bool,
    pub shutdown: bool,
}

#[derive(Default)]
pub(crate) struct XamlWorkerSnapshot {
    pub status: XamlStylerStatusInfo,
    pub trip_reason: Option<String>,
}

pub(crate) struct XamlWorkerShared {
    pub os_build_num: u32,
    pub latest_gen: AtomicU64,
    pub mailbox: Mutex<XamlWorkerMailbox>,
    pub wake: Condvar,
    pub cancel_event: Option<OwnedEvent>,
    pub snapshot: Mutex<XamlWorkerSnapshot>,
    pub host_wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
}

pub(crate) fn wait_for_next_batch(
    shared: &XamlWorkerShared,
    retry_after: Option<Duration>,
) -> (XamlWorkerMailbox, bool) {
    let Ok(mut guard) = shared.mailbox.lock() else {
        return (
            XamlWorkerMailbox {
                shutdown: true,
                ..Default::default()
            },
            false,
        );
    };
    let mut timed_out = false;
    while !guard.shutdown
        && guard.target.is_none()
        && !guard.shell_reapply
        && !guard.taskbar_created
        && !guard.reset_breaker
    {
        if let Some(wait_dur) = retry_after {
            match shared.wake.wait_timeout(guard, wait_dur) {
                Ok((g, wr)) => {
                    guard = g;
                    if wr.timed_out() {
                        timed_out = true;
                        break;
                    }
                }
                Err(_) => {
                    return (
                        XamlWorkerMailbox {
                            shutdown: true,
                            ..Default::default()
                        },
                        false,
                    );
                }
            }
        } else {
            match shared.wake.wait(guard) {
                Ok(g) => guard = g,
                Err(_) => {
                    return (
                        XamlWorkerMailbox {
                            shutdown: true,
                            ..Default::default()
                        },
                        false,
                    );
                }
            }
        }
    }
    (std::mem::take(&mut *guard), timed_out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TargetDedupKey {
    safe_mode: bool,
    enabled: bool,
    safe_disabled: bool,
    want_tb: bool,
    tb_preset: String,
    want_sm: bool,
    sm_preset: String,
    accent_rgb: u32,
    custom_tint_rgb: Option<u32>,
    opacity_pct: u8,
    sm_custom_tint_rgb: Option<u32>,
    sm_opacity_pct: u8,
    sm_folder_morph: bool,
}

/// Non-blocking latest-wins manager delegating Named Pipe / XAML COM calls to a lazy 0%-idle worker.
pub struct WindowsXamlStylerHost {
    shared: Arc<XamlWorkerShared>,
    worker: Option<JoinHandle<()>>,
    last_key: Option<TargetDedupKey>,
    last_health_poke_mono: Duration,
}

impl WindowsXamlStylerHost {
    /// Creates an idle XAML styler handle (`0` worker threads until a non-default preset is requested).
    #[must_use]
    pub fn new(os_build_str: &str) -> Self {
        Self::with_wakeup(os_build_str, None)
    }

    /// Creates an idle XAML styler handle wired to `--host`'s wakeup notifier for instant status pushes.
    #[must_use]
    pub fn with_wakeup(
        os_build_str: &str,
        host_wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        let os_build_num = parse_windows_build_number(os_build_str);
        let caps = WindowsBuildCapabilities::from_build_number(os_build_num);
        let init_status = XamlStylerStatusInfo {
            active_taskbar_preset: "initial_setting".to_owned(),
            active_start_preset: "initial_setting".to_owned(),
            disable_reason: caps.xaml_unsupported_notice(),
            os_build_number: os_build_num,
            ..Default::default()
        };
        Self {
            shared: Arc::new(XamlWorkerShared {
                os_build_num,
                latest_gen: AtomicU64::new(0),
                mailbox: Mutex::new(XamlWorkerMailbox::default()),
                wake: Condvar::new(),
                cancel_event: OwnedEvent::new_manual_reset(false).ok(),
                snapshot: Mutex::new(XamlWorkerSnapshot {
                    status: init_status,
                    trip_reason: None,
                }),
                host_wakeup,
            }),
            worker: None,
            last_key: None,
            last_health_poke_mono: Duration::ZERO,
        }
    }

    /// Resets the 30s 2-crash kill-switch after explicit user re-enable.
    pub fn reset_circuit_breaker(&mut self) {
        self.last_key = None;
        if let Ok(mut snap) = self.shared.snapshot.lock() {
            snap.trip_reason = None;
            snap.status.safe_disabled = false;
            snap.status.disable_reason = None;
            snap.status.warnings.clear();
        }
        if let Ok(mut mb) = self.shared.mailbox.lock() {
            mb.reset_breaker = true;
            self.shared.wake.notify_one();
        }
    }

    /// Submits the latest desired XAML state without blocking `--host`'s IPC loop; returns
    /// `Some(reason)` when the 30-second 2-crash Explorer/Start kill-switch trips.
    pub fn sync(
        &mut self,
        cfg: &PersonalizationConfig,
        accent_rgb: u32,
        safe_mode: bool,
        data_dir: &Path,
        now_mono: Duration,
    ) -> Option<String> {
        if let Ok(mut snap) = self.shared.snapshot.lock()
            && let Some(reason) = snap.trip_reason.take()
        {
            return Some(reason);
        }

        let caps = WindowsBuildCapabilities::from_build_number(self.shared.os_build_num);
        if !caps.supports_xaml_taskbar && !caps.supports_xaml_start_menu {
            return None;
        }
        let key = build_dedup_key(cfg, accent_rgb, safe_mode);
        // Keep zero background threads while user remains on native Initial Setting.
        if self.worker.is_none() && !key.want_tb && !key.want_sm {
            return None;
        }
        self.ensure_worker_spawned();

        let needs_periodic_check = (key.want_tb || key.want_sm)
            && now_mono.saturating_sub(self.last_health_poke_mono) >= Duration::from_secs(3);
        if self.last_key.as_ref() == Some(&key) && !needs_periodic_check {
            return None;
        }
        self.last_key = Some(key.clone());
        self.last_health_poke_mono = now_mono;
        self.enqueue_target(key, data_dir, now_mono);
        None
    }

    fn enqueue_target(&self, key: TargetDedupKey, data_dir: &Path, now_mono: Duration) {
        let generation = self.shared.latest_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let target = PendingXamlTarget {
            generation,
            safe_mode: key.safe_mode,
            enabled: key.enabled,
            safe_disabled: key.safe_disabled,
            want_tb: key.want_tb,
            tb_preset: key.tb_preset,
            want_sm: key.want_sm,
            sm_preset: key.sm_preset,
            accent_rgb: key.accent_rgb,
            custom_tint_rgb: key.custom_tint_rgb,
            opacity_pct: key.opacity_pct,
            sm_custom_tint_rgb: key.sm_custom_tint_rgb,
            sm_opacity_pct: key.sm_opacity_pct,
            sm_folder_morph: key.sm_folder_morph,
            data_dir: data_dir.to_path_buf(),
            now_mono,
        };
        if let Ok(mut mb) = self.shared.mailbox.lock() {
            mb.target = Some(target);
            self.shared.wake.notify_one();
        }
    }

    /// Event-driven non-blocking shell state signal (`TaskbarCreated`, maximize/restore, theme/display).
    pub fn on_shell_event(&mut self, is_taskbar_created: bool) {
        if self.worker.is_none() {
            return;
        }
        if let Ok(mut mb) = self.shared.mailbox.lock() {
            if is_taskbar_created {
                mb.taskbar_created = true;
                self.last_key = None;
            } else {
                mb.shell_reapply = true;
            }
            self.shared.wake.notify_one();
        }
    }

    /// Returns latest live XAML styler diagnostics without blocking on IPC/COM.
    #[must_use]
    pub fn status(&self, cfg: &PersonalizationConfig) -> XamlStylerStatusInfo {
        let mut out = self
            .shared
            .snapshot
            .lock()
            .map(|s| s.status.clone())
            .unwrap_or_default();
        out.os_build_number = self.shared.os_build_num;
        out.safe_disabled = cfg.xaml_styler_safe_disabled || out.safe_disabled;
        if let Some(ref reason) = cfg.xaml_styler_disable_reason {
            out.disable_reason = Some(reason.clone());
        }
        out
    }

    /// Cleanly signals the worker to detach all active XAML styler sessions and waits for exit.
    pub fn detach_all(&mut self) {
        self.last_key = None;
        if let Some(ref ev) = self.shared.cancel_event {
            let _ = ev.set();
        }
        if let Some(handle) = self.worker.take() {
            if let Ok(mut mb) = self.shared.mailbox.lock() {
                mb.shutdown = true;
                self.shared.wake.notify_all();
            }
            let _ = handle.join();
        }
    }

    fn ensure_worker_spawned(&mut self) {
        if self.worker.is_some() {
            return;
        }
        if let Some(ref ev) = self.shared.cancel_event {
            let _ = ev.reset();
        }
        if let Ok(mut mb) = self.shared.mailbox.lock() {
            mb.shutdown = false;
        }
        let shared = Arc::clone(&self.shared);
        if let Ok(handle) = std::thread::Builder::new()
            .name("deskr-xaml-worker".to_owned())
            .spawn(move || run_xaml_worker_loop(shared))
        {
            self.worker = Some(handle);
        }
    }
}

impl Drop for WindowsXamlStylerHost {
    fn drop(&mut self) {
        self.detach_all();
    }
}

fn build_dedup_key(
    cfg: &PersonalizationConfig,
    accent_rgb: u32,
    safe_mode: bool,
) -> TargetDedupKey {
    let active = cfg.enabled && !safe_mode && !cfg.xaml_styler_safe_disabled;
    TargetDedupKey {
        safe_mode,
        enabled: cfg.enabled,
        safe_disabled: cfg.xaml_styler_safe_disabled,
        want_tb: active && cfg.wants_deskr_taskbar_surface(),
        tb_preset: cfg.taskbar_style.as_str().to_owned(),
        want_sm: active && cfg.wants_deskr_start_menu(),
        sm_preset: cfg.start_menu_style.as_str().to_owned(),
        accent_rgb: cfg.os_accent_rgb.unwrap_or(accent_rgb),
        custom_tint_rgb: cfg.taskbar_tint_rgb,
        opacity_pct: cfg.taskbar_opacity_pct,
        sm_custom_tint_rgb: cfg.start_menu_tint_rgb,
        sm_opacity_pct: cfg.start_menu_opacity_pct,
        sm_folder_morph: cfg.start_menu_folder_morph,
    }
}
