//! Dedicated zero-idle-CPU latest-wins worker thread owning live `deskr_xaml_styler.dll` sessions.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use deskr_core::{
    ShellStyleProfiles, ShellTemplateParams, XamlCrashCircuitBreaker,
    apply_start_menu_folder_morph_overrides, expand_shell_preset_rules, load_shell_style_profiles,
    resolve_bundled_assets_dir, select_shell_profile_candidates,
};
use deskr_ipc::XamlStylerStatusInfo;
use serde_json::Value;

use crate::win32_raii::OwnedEvent;
use crate::xaml_styler_host::{PendingXamlTarget, XamlWorkerShared, wait_for_next_batch};
use crate::xaml_styler_pipe::{
    XAML_CMD_TIMEOUT_MS, XAML_DETACH_TIMEOUT_MS, XamlPipeServer, attach_xaml_session,
    find_session_pids_by_name, foreground_window_pid, is_pid_alive, is_transient_attach_error,
    is_xaml_error_response, locate_xaml_styler_dll, send_xaml_json, stage_xaml_styler_dll,
    validate_apply_response,
};

const REAPPLY_DEBOUNCE: Duration = Duration::from_millis(160);
const ATTACH_RETRY_BACKOFF: Duration = Duration::from_secs(3);
const PENDING_RETRY_INTERVAL: Duration = Duration::from_millis(500);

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

#[derive(Default)]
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
    tb_retry_attempts: u8,
    resolved_start_profile: Option<String>,
    disabled_note: Option<String>,
}

pub(crate) fn run_xaml_worker_loop(shared: Arc<XamlWorkerShared>) {
    let mut st = WorkerState { os_build_num: shared.os_build_num, ..Default::default() };
    let mut last_target: Option<PendingXamlTarget> = None;
    let worker_boot = Instant::now();

    loop {
        let (cmd, timed_out) = wait_for_next_batch(&shared, st.pending_retry_delay(last_target.as_ref()));
        if cmd.shutdown { st.detach_all(); break; }
        if cmd.reset_breaker { st.reset_circuit_breaker(); }
        if cmd.taskbar_created { st.handle_taskbar_created(); }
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
                && target.want_sm && st.start_menu.is_none() && st.last_sm_retry_mono == Duration::ZERO
            {
                let _ = st.apply_target(&shared, target);
            }
        }
        publish_snapshot(&shared, &st, None);
    }
}

fn publish_snapshot(shared: &XamlWorkerShared, st: &WorkerState, trip: Option<String>) {
    if let Ok(mut snap) = shared.snapshot.lock() {
        let preset_of = |s: &Option<AttachedShell>| {
            s.as_ref().map_or_else(|| "initial_setting".to_owned(), |a| a.active_preset.clone())
        };
        snap.status = XamlStylerStatusInfo {
            attached_taskbar: st.taskbar.is_some(),
            attached_start_menu: st.start_menu.is_some(),
            active_taskbar_preset: preset_of(&st.taskbar),
            active_start_preset: preset_of(&st.start_menu),
            safe_disabled: trip.is_some(),
            disable_reason: trip.clone().or_else(|| st.disabled_note.clone()),
            os_build_number: st.os_build_num,
            warnings: st.last_warnings.clone(),
        };
        if trip.is_some() { snap.trip_reason = trip; }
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
        if let Some(tb) = self.taskbar.take() { tb.detach_cleanly(); }
        if let Some(sm) = self.start_menu.take() { sm.detach_cleanly(); }
    }

    fn pending_retry_delay(&self, last_target: Option<&PendingXamlTarget>) -> Option<Duration> {
        let target = last_target?;
        if target.safe_mode || target.safe_disabled || !target.enabled || self.tb_retry_attempts >= 8 {
            return None;
        }
        let tb_p = tb_params(target);
        let sm_p = sm_params(target);
        let tb_pending = target.want_tb
            && self.taskbar.as_ref().is_none_or(|s| s.applied_sig != shell_sig(true, &target.tb_preset, tb_p, false));
        let sm_pending = target.want_sm
            && self.start_menu.as_ref().is_none_or(|s| s.applied_sig != shell_sig(false, &target.sm_preset, sm_p, target.sm_folder_morph));
        (tb_pending || sm_pending).then_some(if self.tb_retry_attempts >= 3 {
            ATTACH_RETRY_BACKOFF
        } else {
            PENDING_RETRY_INTERVAL
        })
    }

    fn revert_shell_in_place(slot: &mut Option<AttachedShell>, cancel: Option<&OwnedEvent>) {
        if let Some(ref mut sess) = *slot && sess.active_preset != "initial_setting" {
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

    fn apply_target(&mut self, shared: &XamlWorkerShared, target: &PendingXamlTarget) -> Option<String> {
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
        // Keep session warm in 0%-CPU idle standby on `Initial Setting` via `RevertAll`
        // (lossless native restore with zero detach/reattach race on subsequent clicks).
        if !target.enabled || !target.want_tb { Self::revert_shell_in_place(&mut self.taskbar, cancel); }
        if !target.enabled || !target.want_sm { Self::revert_shell_in_place(&mut self.start_menu, cancel); }
        if !target.enabled || (!target.want_tb && !target.want_sm) || !self.ensure_ready(&target.data_dir) {
            return None;
        }
        if target.generation < shared.latest_gen.load(Ordering::Acquire) { return None; }
        if target.want_tb {
            self.sync_shell(true, target.generation, &target.tb_preset, tb_params(target), false, target.now_mono, cancel);
        }
        if target.want_sm && target.generation >= shared.latest_gen.load(Ordering::Acquire) {
            self.sync_shell(false, target.generation, &target.sm_preset, sm_params(target), target.sm_folder_morph, target.now_mono, cancel);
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

    #[allow(clippy::too_many_arguments)]
    fn sync_shell(
        &mut self, is_taskbar: bool, generation: u64, preset_id: &str,
        params: ShellTemplateParams, folder_morph: bool, now_mono: Duration, cancel: Option<&OwnedEvent>,
    ) {
        let sig = shell_sig(is_taskbar, preset_id, params, folder_morph);
        let cur = if is_taskbar { &self.taskbar } else { &self.start_menu };
        if cur.as_ref().is_some_and(|s| s.applied_sig == sig) { return; }
        let candidates = self.build_candidate_rules(is_taskbar, preset_id, params, folder_morph);
        if candidates.is_empty() || !self.ensure_shell_attached(is_taskbar, now_mono, cancel) { return; }
        let kind = if is_taskbar { "taskbar" } else { "start_menu" };
        let mut last_err: Option<String> = None;
        for (profile_id, rules) in candidates {
            let rules_len = rules.as_array().map_or(0, Vec::len);
            let cmd = serde_json::json!({ "cmd": "apply_rules", "generation": generation, "preset_id": preset_id, "rules": rules });
            let slot = if is_taskbar { &mut self.taskbar } else { &mut self.start_menu };
            let Some(ref mut sess) = *slot else { return };
            match sess.send(&cmd, cancel) {
                Ok(resp) => match validate_apply_response(&resp, rules_len) {
                    Ok(()) => {
                        sess.applied_sig = sig;
                        sess.active_preset = preset_id.to_owned();
                        if !is_taskbar { self.resolved_start_profile = Some(profile_id); }
                        self.crash_breaker.mark_active_mutation(now_mono);
                        self.capture_warnings(&resp);
                        return;
                    }
                    Err(reason) => last_err = Some(format!("{kind} apply incomplete: {reason}")),
                },
                Err(e) => { *slot = None; self.record_warning(format!("{kind} apply failed: {e}")); return; }
            }
        }
        if let Some(err) = last_err { self.record_warning(err); }
    }

    fn ensure_shell_attached(&mut self, is_taskbar: bool, now_mono: Duration, cancel: Option<&OwnedEvent>) -> bool {
        if if is_taskbar { self.taskbar.is_some() } else { self.start_menu.is_some() } {
            return true;
        }
        let last_retry = if is_taskbar { &mut self.last_tb_retry_mono } else { &mut self.last_sm_retry_mono };
        if now_mono.saturating_sub(*last_retry) < ATTACH_RETRY_BACKOFF && *last_retry != Duration::ZERO {
            return false;
        }
        *last_retry = now_mono;
        let Some(dll) = self.staged_dll.clone() else { return false };
        let (exe, kind) = if is_taskbar { ("explorer.exe", "taskbar") } else { ("StartMenuExperienceHost.exe", "start_menu") };
        let Some(&pid) = find_session_pids_by_name(exe).first() else { return false };
        match attach_xaml_session(pid, kind, &dll, cancel) {
            Ok(pipe) => {
                self.crash_breaker.mark_active_mutation(now_mono);
                let attached = Some(AttachedShell {
                    pid, pipe, applied_sig: String::new(), active_preset: "initial_setting".to_owned(),
                });
                if is_taskbar { self.taskbar = attached; } else { self.start_menu = attached; }
                true
            }
            Err(e) if !is_taskbar && is_transient_attach_error(&e) => {
                tracing::debug!(reason = %e, "Start Menu XAML host awaiting first open");
                false
            }
            Err(e) => { self.record_warning(e); false }
        }
    }

    fn build_candidate_rules(
        &self, is_taskbar: bool, preset_id: &str, params: ShellTemplateParams, folder_morph: bool,
    ) -> Vec<(String, Value)> {
        let Some(profiles) = self.profiles.as_ref() else { return Vec::new() };
        let list = if is_taskbar { &profiles.taskbar_profiles } else { &profiles.start_menu_profiles };
        let mut ordered = select_shell_profile_candidates(list, self.os_build_num);
        if !is_taskbar && let Some(ref resolved) = self.resolved_start_profile
            && let Some(pos) = ordered.iter().position(|p| &p.id == resolved)
        {
            let matched = ordered.remove(pos);
            ordered.insert(0, matched);
        }
        ordered.into_iter().filter_map(|prof| {
            let preset = prof.presets.iter().find(|p| p.id == preset_id)?;
            let mut expanded = expand_shell_preset_rules(preset, params);
            if !is_taskbar && folder_morph && preset_id != "initial_setting" && prof.id.contains("blended_flex") {
                apply_start_menu_folder_morph_overrides(&mut expanded);
            }
            serde_json::to_value(expanded).ok().map(|v| (prof.id.clone(), v))
        }).collect()
    }

    fn capture_warnings(&mut self, resp: &Value) {
        self.last_warnings.clear();
        if let Some(arr) = resp.get("warnings").and_then(Value::as_array) {
            self.last_warnings.extend(arr.iter().filter_map(Value::as_str).take(12).map(str::to_owned));
        }
    }

    fn record_warning(&mut self, msg: String) {
        tracing::warn!(warning = %msg, "xaml styler warning");
        if self.last_warnings.len() >= 12 { self.last_warnings.remove(0); }
        self.last_warnings.push(msg);
    }
}

fn tb_params(t: &PendingXamlTarget) -> ShellTemplateParams {
    ShellTemplateParams { accent_rgb: t.accent_rgb, custom_tint_rgb: t.custom_tint_rgb, opacity_pct: t.opacity_pct }
}

fn sm_params(t: &PendingXamlTarget) -> ShellTemplateParams {
    ShellTemplateParams { accent_rgb: t.accent_rgb, custom_tint_rgb: t.sm_custom_tint_rgb, opacity_pct: t.sm_opacity_pct }
}

fn shell_sig(is_taskbar: bool, preset_id: &str, params: ShellTemplateParams, morph: bool) -> String {
    if is_taskbar {
        format!("{preset_id}:{:06x}:{:?}:{}", params.accent_rgb, params.custom_tint_rgb, params.opacity_pct)
    } else {
        format!("{preset_id}:{:06x}:{:?}:{}:{morph}", params.accent_rgb, params.custom_tint_rgb, params.opacity_pct)
    }
}
