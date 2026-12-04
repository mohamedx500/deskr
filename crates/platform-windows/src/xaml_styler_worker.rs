//! Dedicated zero-idle-CPU latest-wins worker thread owning live `deskr_xaml_styler.dll` sessions.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use deskr_core::{
    ShellStyleProfiles, ShellTemplateParams, XamlCrashCircuitBreaker, expand_shell_preset_rules,
    load_shell_style_profiles, resolve_bundled_assets_dir, select_shell_profile,
};
use deskr_ipc::XamlStylerStatusInfo;
use serde_json::Value;

use crate::win32_raii::OwnedEvent;
use crate::xaml_styler_host::{PendingXamlTarget, XamlWorkerShared, wait_for_next_batch};
use crate::xaml_styler_pipe::{
    XAML_CMD_TIMEOUT_MS, XAML_DETACH_TIMEOUT_MS, XamlPipeServer, attach_xaml_session,
    find_session_pids_by_name, foreground_window_pid, is_pid_alive, locate_xaml_styler_dll,
    send_xaml_json, stage_xaml_styler_dll,
};

const REAPPLY_DEBOUNCE: Duration = Duration::from_millis(160);
const ATTACH_RETRY_BACKOFF: Duration = Duration::from_secs(3);

struct AttachedShell {
    pid: u32,
    pipe: XamlPipeServer,
    applied_sig: String,
    active_preset: String,
}

impl AttachedShell {
    fn send(&self, cmd: &Value, cancel: Option<&OwnedEvent>) -> Result<Value, String> {
        send_xaml_json(&self.pipe, cmd, XAML_CMD_TIMEOUT_MS, cancel)
    }

    fn detach_cleanly(self) {
        // Bounded short timeout without shutdown cancel so Explorer cleanly reverts taskbar on exit.
        let _ = send_xaml_json(&self.pipe, &serde_json::json!({ "cmd": "detach" }), XAML_DETACH_TIMEOUT_MS, None);
    }
}

struct WorkerState {
    os_build_num: u32,
    staged_dll: Option<PathBuf>,
    profiles: Option<ShellStyleProfiles>,
    taskbar: Option<AttachedShell>,
    start_menu: Option<AttachedShell>,
    crash_breaker: XamlCrashCircuitBreaker,
    last_warnings: Vec<String>,
    last_reapply_at: Option<Instant>,
    last_tb_retry_mono: Duration,
    last_sm_retry_mono: Duration,
    disabled_note: Option<String>,
}

pub(crate) fn run_xaml_worker_loop(shared: Arc<XamlWorkerShared>) {
    let mut st = WorkerState {
        os_build_num: shared.os_build_num,
        staged_dll: None,
        profiles: None,
        taskbar: None,
        start_menu: None,
        crash_breaker: XamlCrashCircuitBreaker::default(),
        last_warnings: Vec::new(),
        last_reapply_at: None,
        last_tb_retry_mono: Duration::ZERO,
        last_sm_retry_mono: Duration::ZERO,
        disabled_note: None,
    };
    let mut last_target: Option<PendingXamlTarget> = None;

    loop {
        let cmd = wait_for_next_batch(&shared);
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
            last_target = Some(target.clone());
            if let Some(reason) = st.apply_target(&shared, &target) {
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
    if let Ok(mut snap) = shared.snapshot.lock() {
        snap.status = XamlStylerStatusInfo {
            attached_taskbar: st.taskbar.is_some(),
            attached_start_menu: st.start_menu.is_some(),
            active_taskbar_preset: st
                .taskbar
                .as_ref()
                .map_or_else(|| "initial_setting".to_owned(), |s| s.active_preset.clone()),
            active_start_preset: st
                .start_menu
                .as_ref()
                .map_or_else(|| "initial_setting".to_owned(), |s| s.active_preset.clone()),
            safe_disabled: trip.is_some(),
            disable_reason: trip.clone().or_else(|| st.disabled_note.clone()),
            os_build_number: st.os_build_num,
            warnings: st.last_warnings.clone(),
        };
        if trip.is_some() {
            snap.trip_reason = trip;
        }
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

    fn revert_shell_in_place(slot: &mut Option<AttachedShell>, cancel: Option<&OwnedEvent>) {
        if let Some(ref mut sess) = *slot && sess.active_preset != "initial_setting" {
            if sess.send(&serde_json::json!({ "cmd": "revert_all" }), cancel).is_ok() {
                sess.active_preset = "initial_setting".to_owned();
                sess.applied_sig.clear();
            } else {
                *slot = None;
            }
        }
    }

    fn handle_taskbar_created(&mut self) {
        self.last_tb_retry_mono = Duration::ZERO;
        self.last_sm_retry_mono = Duration::ZERO;
        if let Some(ref tb) = self.taskbar && !is_pid_alive(tb.pid) {
            self.taskbar = None;
        }
    }

    fn handle_shell_reapply(&mut self, cancel: Option<&OwnedEvent>) {
        let now = Instant::now();
        if self.last_reapply_at.is_some_and(|t| now.duration_since(t) < REAPPLY_DEBOUNCE) {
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
        if target.safe_mode || target.safe_disabled {
            self.detach_all();
            return None;
        }
        // Keep session warm in 0%-CPU idle standby on `Initial Setting` or disabled state via `RevertAll`
        // (100% lossless native restore with zero detach/reattach race on subsequent theme clicks!).
        if !target.enabled || !target.want_tb {
            Self::revert_shell_in_place(&mut self.taskbar, cancel);
        }
        if !target.enabled || !target.want_sm {
            Self::revert_shell_in_place(&mut self.start_menu, cancel);
        }
        if !target.enabled || (!target.want_tb && !target.want_sm) || !self.ensure_ready(&target.data_dir) {
            return None;
        }
        if target.generation < shared.latest_gen.load(Ordering::Acquire) {
            return None;
        }
        let params = ShellTemplateParams {
            accent_rgb: target.accent_rgb,
            custom_tint_rgb: target.custom_tint_rgb,
            opacity_pct: target.opacity_pct,
        };
        if target.want_tb {
            self.sync_shell(true, target.generation, &target.tb_preset, params, target.now_mono, cancel);
        }
        if target.want_sm && target.generation >= shared.latest_gen.load(Ordering::Acquire) {
            self.sync_shell(false, target.generation, &target.sm_preset, params, target.now_mono, cancel);
        }
        None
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
        if let Some(ref tb) = self.taskbar && !is_pid_alive(tb.pid) {
            self.taskbar = None;
            if let Some(reason) = self.crash_breaker.record_restart("explorer.exe", now_mono) {
                return Some(reason);
            }
        }
        if let Some(ref sm) = self.start_menu && !is_pid_alive(sm.pid) {
            self.start_menu = None;
            if let Some(reason) = self.crash_breaker.record_restart("StartMenuExperienceHost.exe", now_mono) {
                return Some(reason);
            }
        }
        None
    }

    fn sync_shell(
        &mut self,
        is_taskbar: bool,
        generation: u64,
        preset_id: &str,
        params: ShellTemplateParams,
        now_mono: Duration,
        cancel: Option<&OwnedEvent>,
    ) {
        let sig = if is_taskbar {
            format!("{preset_id}:{:06x}:{:?}:{}", params.accent_rgb, params.custom_tint_rgb, params.opacity_pct)
        } else {
            format!("{preset_id}:{:06x}", params.accent_rgb)
        };
        let already_same = if is_taskbar { &self.taskbar } else { &self.start_menu }
            .as_ref()
            .is_some_and(|s| s.applied_sig == sig);
        if already_same { return; }
        let Some(rules) = self.build_rules(is_taskbar, preset_id, params) else { return; };
        if !self.ensure_shell_attached(is_taskbar, now_mono, cancel) { return; }
        let slot = if is_taskbar { &mut self.taskbar } else { &mut self.start_menu };
        let Some(ref mut sess) = *slot else { return };
        let cmd = serde_json::json!({
            "cmd": "apply_rules",
            "generation": generation,
            "preset_id": preset_id,
            "rules": rules
        });
        match sess.send(&cmd, cancel) {
            Ok(resp) => {
                sess.applied_sig = sig;
                sess.active_preset = preset_id.to_owned();
                self.crash_breaker.mark_active_mutation(now_mono);
                self.capture_warnings(&resp);
            }
            Err(e) => {
                let kind = if is_taskbar { "taskbar" } else { "start_menu" };
                *slot = None;
                self.record_warning(format!("{kind} apply failed: {e}"));
            }
        }
    }

    fn ensure_shell_attached(
        &mut self,
        is_taskbar: bool,
        now_mono: Duration,
        cancel: Option<&OwnedEvent>,
    ) -> bool {
        let is_attached = if is_taskbar { self.taskbar.is_some() } else { self.start_menu.is_some() };
        if is_attached {
            return true;
        }
        let last_retry = if is_taskbar { &mut self.last_tb_retry_mono } else { &mut self.last_sm_retry_mono };
        if now_mono.saturating_sub(*last_retry) < ATTACH_RETRY_BACKOFF && *last_retry != Duration::ZERO {
            return false;
        }
        *last_retry = now_mono;
        let Some(dll) = self.staged_dll.clone() else { return false };
        let (exe, kind) = if is_taskbar {
            ("explorer.exe", "taskbar")
        } else {
            ("StartMenuExperienceHost.exe", "start_menu")
        };
        let Some(&pid) = find_session_pids_by_name(exe).first() else { return false };
        match attach_xaml_session(pid, kind, &dll, cancel) {
            Ok(pipe) => {
                self.crash_breaker.mark_active_mutation(now_mono);
                let attached = Some(AttachedShell {
                    pid,
                    pipe,
                    applied_sig: String::new(),
                    active_preset: "initial_setting".to_owned(),
                });
                if is_taskbar { self.taskbar = attached; } else { self.start_menu = attached; }
                true
            }
            Err(e) => {
                self.record_warning(e);
                false
            }
        }
    }

    fn build_rules(
        &self,
        is_taskbar: bool,
        preset_id: &str,
        params: ShellTemplateParams,
    ) -> Option<Value> {
        let profiles = self.profiles.as_ref()?;
        let list = if is_taskbar { &profiles.taskbar_profiles } else { &profiles.start_menu_profiles };
        let prof = select_shell_profile(list, self.os_build_num)?;
        let preset = prof.presets.iter().find(|p| p.id == preset_id)?;
        let expanded = expand_shell_preset_rules(preset, params);
        serde_json::to_value(expanded).ok()
    }

    fn capture_warnings(&mut self, resp: &Value) {
        self.last_warnings.clear();
        if let Some(arr) = resp.get("warnings").and_then(Value::as_array) {
            for w in arr.iter().filter_map(Value::as_str).take(12) {
                self.last_warnings.push(w.to_owned());
            }
        }
    }

    fn record_warning(&mut self, msg: String) {
        tracing::warn!(warning = %msg, "xaml styler warning");
        if self.last_warnings.len() >= 12 {
            self.last_warnings.remove(0);
        }
        self.last_warnings.push(msg);
    }
}
