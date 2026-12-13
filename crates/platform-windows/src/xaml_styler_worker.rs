//! Dedicated zero-idle-CPU latest-wins worker thread owning live `deskr_xaml_styler.dll` sessions.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use deskr_core::{
    ShellStyleProfiles, XamlCrashCircuitBreaker, load_shell_style_profiles,
    resolve_bundled_assets_dir,
};
use deskr_ipc::XamlStylerStatusInfo;
use serde_json::Value;

use crate::win32_raii::OwnedEvent;
use crate::xaml_styler_host::{PendingXamlTarget, XamlWorkerShared, wait_for_next_batch};
use crate::xaml_styler_pipe::{
    XAML_CMD_TIMEOUT_MS, XAML_DETACH_TIMEOUT_MS, XamlPipeServer, is_xaml_error_response,
    send_xaml_json,
};
use crate::xaml_styler_proc::{
    find_session_pids_by_name, foreground_window_pid, is_pid_alive, locate_xaml_styler_dll,
    stage_xaml_styler_dll,
};
use crate::xaml_styler_sync::{ShellSyncReq, shell_sig, sm_params, tb_params};

const REAPPLY_DEBOUNCE: Duration = Duration::from_millis(160);
pub(crate) const ATTACH_RETRY_BACKOFF: Duration = Duration::from_secs(3);
const PENDING_RETRY_INTERVAL: Duration = Duration::from_millis(500);

pub(crate) struct AttachedShell {
    pub(crate) pid: u32,
    pub(crate) pipe: XamlPipeServer,
    pub(crate) applied_sig: String,
    pub(crate) active_preset: String,
}

impl AttachedShell {
    pub(crate) fn send(&self, cmd: &Value, cancel: Option<&OwnedEvent>) -> Result<Value, String> {
        send_xaml_json(&self.pipe, cmd, XAML_CMD_TIMEOUT_MS, cancel)
    }

    fn detach_cleanly(self) {
        // Bounded short timeout without shutdown cancel so Explorer cleanly reverts taskbar on exit.
        let _ = send_xaml_json(
            &self.pipe,
            &serde_json::json!({ "cmd": "detach" }),
            XAML_DETACH_TIMEOUT_MS,
            None,
        );
    }
}

#[derive(Default)]
pub(crate) struct WorkerState {
    pub(crate) os_build_num: u32,
    pub(crate) staged_dll: Option<PathBuf>,
    pub(crate) profiles: Option<ShellStyleProfiles>,
    pub(crate) taskbar: Option<AttachedShell>,
    pub(crate) start_menu: Option<AttachedShell>,
    pub(crate) crash_breaker: XamlCrashCircuitBreaker,
    pub(crate) last_warnings: Vec<String>,
    last_reapply_at: Option<Instant>,
    pub(crate) last_tb_retry_mono: Duration,
    pub(crate) last_sm_retry_mono: Duration,
    tb_retry_attempts: u8,
    pub(crate) resolved_start_profile: Option<String>,
    disabled_note: Option<String>,
}

pub(crate) fn run_xaml_worker_loop(shared: Arc<XamlWorkerShared>) {
    let mut st = WorkerState {
        os_build_num: shared.os_build_num,
        ..Default::default()
    };
    let mut last_target: Option<PendingXamlTarget> = None;
    let worker_boot = Instant::now();

    loop {
        let (cmd, timed_out) =
            wait_for_next_batch(&shared, st.pending_retry_delay(last_target.as_ref()));
        if cmd.shutdown {
            st.detach_all();
            break;
        }
        if cmd.reset_breaker {
            st.reset_circuit_breaker();
        }
        if cmd.taskbar_created {
            st.handle_taskbar_created();
        }
        if let Some(target) = cmd.target {
            st.tb_retry_attempts = 0;
            last_target = Some(target.clone());
            if let Some(reason) = st.apply_target(&shared, &target) {
                publish_snapshot(&shared, &st, Some(reason));
                continue;
            }
        } else if timed_out && let Some(mut retry_target) = last_target.clone() {
            st.tb_retry_attempts = st.tb_retry_attempts.saturating_add(1);
            retry_target.now_mono = retry_target.now_mono.max(worker_boot.elapsed());
            if let Some(reason) = st.apply_target(&shared, &retry_target) {
                publish_snapshot(&shared, &st, Some(reason));
                continue;
            }
        }
        if cmd.shell_reapply {
            st.handle_shell_reapply(shared.cancel_event.as_ref());
            if let Some(ref target) = last_target
                && target.want_sm
                && st.start_menu.is_none()
                && st.last_sm_retry_mono == Duration::ZERO
            {
                let _ = st.apply_target(&shared, target);
            }
        }
        publish_snapshot(&shared, &st, None);
    }
}

fn publish_snapshot(shared: &XamlWorkerShared, st: &WorkerState, trip: Option<String>) {
    let preset_of = |s: &Option<AttachedShell>| {
        s.as_ref()
            .map_or_else(|| "initial_setting".to_owned(), |a| a.active_preset.clone())
    };
    let next_status = XamlStylerStatusInfo {
        attached_taskbar: st.taskbar.is_some(),
        attached_start_menu: st.start_menu.is_some(),
        active_taskbar_preset: preset_of(&st.taskbar),
        active_start_preset: preset_of(&st.start_menu),
        safe_disabled: trip.is_some(),
        disable_reason: trip.clone().or_else(|| st.disabled_note.clone()),
        os_build_number: st.os_build_num,
        warnings: st.last_warnings.clone(),
    };
    let changed = if let Ok(mut snap) = shared.snapshot.lock() {
        let diff = snap.status != next_status || trip.is_some();
        snap.status = next_status;
        if trip.is_some() {
            snap.trip_reason = trip;
        }
        diff
    } else {
        false
    };
    if changed && let Some(ref wake) = shared.host_wakeup {
        wake();
    }
}

impl WorkerState {
    fn reset_circuit_breaker(&mut self) {
        self.crash_breaker.reset();
        self.disabled_note = None;
        self.last_warnings.clear();
        self.last_tb_retry_mono = Duration::ZERO;
        self.last_sm_retry_mono = Duration::ZERO;
    }

    fn detach_all(&mut self) {
        if let Some(tb) = self.taskbar.take() {
            tb.detach_cleanly();
        }
        if let Some(sm) = self.start_menu.take() {
            sm.detach_cleanly();
        }
    }

    fn pending_retry_delay(&self, last_target: Option<&PendingXamlTarget>) -> Option<Duration> {
        let target = last_target?;
        if target.safe_mode
            || target.safe_disabled
            || !target.enabled
            || self.tb_retry_attempts >= 8
        {
            return None;
        }
        let tb_p = tb_params(target);
        let sm_p = sm_params(target);
        let tb_pending = target.want_tb
            && self
                .taskbar
                .as_ref()
                .is_none_or(|s| s.applied_sig != shell_sig(true, &target.tb_preset, tb_p, false));
        let sm_pending = target.want_sm
            && self.start_menu.as_ref().is_none_or(|s| {
                s.applied_sig != shell_sig(false, &target.sm_preset, sm_p, target.sm_folder_morph)
            });
        (tb_pending || sm_pending).then_some(if self.tb_retry_attempts >= 3 {
            ATTACH_RETRY_BACKOFF
        } else {
            PENDING_RETRY_INTERVAL
        })
    }

    fn revert_shell_in_place(slot: &mut Option<AttachedShell>, cancel: Option<&OwnedEvent>) {
        if let Some(ref mut sess) = *slot
            && sess.active_preset != "initial_setting"
        {
            match sess.send(&serde_json::json!({ "cmd": "revert_all" }), cancel) {
                Ok(resp) if is_xaml_error_response(&resp).is_none() => {
                    sess.active_preset = "initial_setting".to_owned();
                    sess.applied_sig.clear();
                }
                Ok(_) | Err(_) => *slot = None,
            }
        }
    }

    fn handle_taskbar_created(&mut self) {
        self.last_tb_retry_mono = Duration::ZERO;
        self.last_sm_retry_mono = Duration::ZERO;
        if let Some(ref tb) = self.taskbar
            && !is_pid_alive(tb.pid)
        {
            self.taskbar = None;
        }
    }

    fn handle_shell_reapply(&mut self, cancel: Option<&OwnedEvent>) {
        let now = Instant::now();
        if self
            .last_reapply_at
            .is_some_and(|t| now.duration_since(t) < REAPPLY_DEBOUNCE)
        {
            return;
        }
        self.last_reapply_at = Some(now);
        let reapply = serde_json::json!({ "cmd": "reapply_active" });
        if let Some(ref tb) = self.taskbar
            && tb.active_preset != "initial_setting"
            && tb.send(&reapply, cancel).is_err()
        {
            self.taskbar = None;
        }
        if let Some(fg_pid) = foreground_window_pid() {
            if let Some(ref sm) = self.start_menu {
                if sm.pid == fg_pid
                    && sm.active_preset != "initial_setting"
                    && sm.send(&reapply, cancel).is_err()
                {
                    self.start_menu = None;
                }
            } else if find_session_pids_by_name("StartMenuExperienceHost.exe").contains(&fg_pid) {
                self.last_sm_retry_mono = Duration::ZERO;
            }
        }
    }

    fn apply_target(
        &mut self,
        shared: &XamlWorkerShared,
        target: &PendingXamlTarget,
    ) -> Option<String> {
        let cancel = shared.cancel_event.as_ref();
        if let Some(reason) = self.check_attached_process_health(target.now_mono) {
            self.detach_all();
            self.disabled_note = Some(reason.clone());
            return Some(reason);
        }
        if target.safe_mode {
            self.detach_all();
            self.disabled_note = Some("Paused while Deskr Safe Mode is active".to_owned());
            return None;
        }
        if target.safe_disabled {
            self.detach_all();
            return None;
        }
        // Keep session warm in 0%-CPU idle standby on `Initial Setting` via `RevertAll`
        // (lossless native restore with zero detach/reattach race on subsequent clicks).
        if !target.enabled || !target.want_tb {
            Self::revert_shell_in_place(&mut self.taskbar, cancel);
        }
        if !target.enabled || !target.want_sm {
            Self::revert_shell_in_place(&mut self.start_menu, cancel);
        }
        if !target.enabled || (!target.want_tb && !target.want_sm) {
            self.disabled_note = None;
            return None;
        }
        if !self.ensure_ready(&target.data_dir) {
            return None;
        }
        self.disabled_note = None;
        if target.generation >= shared.latest_gen.load(Ordering::Acquire) {
            self.sync_enabled_shells(shared, target, cancel);
        }
        None
    }

    fn sync_enabled_shells(
        &mut self,
        shared: &XamlWorkerShared,
        target: &PendingXamlTarget,
        cancel: Option<&OwnedEvent>,
    ) {
        if target.want_tb {
            self.sync_shell(
                ShellSyncReq {
                    is_taskbar: true,
                    generation: target.generation,
                    preset_id: &target.tb_preset,
                    params: tb_params(target),
                    folder_morph: false,
                    now_mono: target.now_mono,
                },
                cancel,
            );
        }
        if target.want_sm && target.generation >= shared.latest_gen.load(Ordering::Acquire) {
            self.sync_shell(
                ShellSyncReq {
                    is_taskbar: false,
                    generation: target.generation,
                    preset_id: &target.sm_preset,
                    params: sm_params(target),
                    folder_morph: target.sm_folder_morph,
                    now_mono: target.now_mono,
                },
                cancel,
            );
        }
    }

    fn ensure_ready(&mut self, data_dir: &Path) -> bool {
        if self.profiles.is_none() {
            let bundled = resolve_bundled_assets_dir();
            self.profiles = load_shell_style_profiles(Some(data_dir), bundled.as_deref());
            if self.profiles.is_none() {
                self.disabled_note = Some("missing assets/shell_styles/profiles.json".to_owned());
                return false;
            }
        }
        if self.staged_dll.is_none() {
            let Some(src) = locate_xaml_styler_dll() else {
                self.disabled_note =
                    Some("deskr_xaml_styler.dll not found alongside deskr.exe".to_owned());
                return false;
            };
            match stage_xaml_styler_dll(&src, data_dir) {
                Ok(p) => self.staged_dll = Some(p),
                Err(e) => {
                    self.disabled_note = Some(format!("stage deskr_xaml_styler.dll: {e}"));
                    return false;
                }
            }
        }
        true
    }

    fn check_attached_process_health(&mut self, now_mono: Duration) -> Option<String> {
        if let Some(ref tb) = self.taskbar
            && !is_pid_alive(tb.pid)
        {
            self.taskbar = None;
            if let Some(reason) = self.crash_breaker.record_restart("explorer.exe", now_mono) {
                return Some(reason);
            }
        }
        if let Some(ref sm) = self.start_menu
            && !is_pid_alive(sm.pid)
        {
            self.start_menu = None;
            if let Some(reason) = self
                .crash_breaker
                .record_restart("StartMenuExperienceHost.exe", now_mono)
            {
                return Some(reason);
            }
        }
        None
    }
}
