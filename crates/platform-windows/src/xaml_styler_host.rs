//! Resident `--host` coordinator for real Windows 11 XAML Taskbar & Start Menu styling
//! via isolated `deskr_xaml_styler.dll`, external `profiles.json`, and 30s 2-crash kill-switch.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use deskr_core::{
    PersonalizationConfig, ShellStyleProfiles, ShellTemplateParams, XamlCrashCircuitBreaker,
    expand_shell_preset_rules, load_shell_style_profiles, parse_windows_build_number,
    resolve_bundled_assets_dir, select_shell_profile,
};
use deskr_ipc::XamlStylerStatusInfo;
use serde_json::Value;

use crate::xaml_styler_pipe::{
    XamlPipeServer, attach_xaml_session, find_session_pids_by_name, foreground_window_pid,
    is_pid_alive, locate_xaml_styler_dll, send_xaml_json, stage_xaml_styler_dll,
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
    fn detach_cleanly(self) {
        let _ = send_xaml_json(&self.pipe, &serde_json::json!({ "cmd": "detach" }));
    }
}

/// Manages live XAML Diagnostics sessions for `explorer.exe` (Taskbar) and
/// `StartMenuExperienceHost.exe` (Start Menu) with automatic crash-loop protection.
pub struct WindowsXamlStylerHost {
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

impl WindowsXamlStylerHost {
    /// Creates an idle XAML styler host (`0` attachments until a non-default preset is selected).
    #[must_use]
    pub fn new(os_build_str: &str) -> Self {
        Self {
            os_build_num: parse_windows_build_number(os_build_str),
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
        }
    }

    /// Resets the 30s 2-crash kill-switch after explicit user re-enable.
    pub fn reset_circuit_breaker(&mut self) {
        self.crash_breaker.reset();
        self.disabled_note = None;
        self.last_warnings.clear();
        self.last_tb_retry_mono = Duration::ZERO;
        self.last_sm_retry_mono = Duration::ZERO;
    }

    /// Synchronizes Taskbar & Start Menu XAML styles against `cfg`; returns `Some(reason)` when
    /// the 30-second 2-crash Explorer/Start kill-switch trips so `--host` can persist safe-disable.
    pub fn sync(
        &mut self,
        cfg: &PersonalizationConfig,
        accent_rgb: u32,
        safe_mode: bool,
        data_dir: &Path,
        now_mono: Duration,
    ) -> Option<String> {
        if let Some(trip_reason) = self.check_attached_process_health(now_mono) {
            self.detach_all();
            self.disabled_note = Some(trip_reason.clone());
            return Some(trip_reason);
        }
        if safe_mode || !cfg.enabled || cfg.xaml_styler_safe_disabled {
            self.detach_all();
            return None;
        }
        let want_tb = cfg.wants_deskr_taskbar_surface();
        let want_sm = cfg.wants_deskr_start_menu();
        if !want_tb {
            self.detach_taskbar();
        }
        if !want_sm {
            self.detach_start_menu();
        }
        if !want_tb && !want_sm {
            return None;
        }
        if !self.ensure_ready(data_dir) {
            return None;
        }
        let params = ShellTemplateParams {
            accent_rgb: cfg.os_accent_rgb.unwrap_or(accent_rgb),
            custom_tint_rgb: cfg.taskbar_tint_rgb,
            opacity_pct: cfg.taskbar_opacity_pct,
        };
        if want_tb {
            self.sync_taskbar(cfg.taskbar_style.as_str(), params, now_mono);
        }
        if want_sm {
            self.sync_start_menu(cfg.start_menu_style.as_str(), params, now_mono);
        }
        None
    }

    /// Event-driven hook invoked on foreground/maximize, theme, display, or `TaskbarCreated` events.
    pub fn on_shell_event(&mut self, is_taskbar_created: bool) {
        if is_taskbar_created {
            self.last_tb_retry_mono = Duration::ZERO;
            self.last_sm_retry_mono = Duration::ZERO;
            if let Some(ref tb) = self.taskbar
                && !is_pid_alive(tb.pid)
            {
                self.taskbar = None;
            }
            return;
        }
        let now = Instant::now();
        if self.last_reapply_at.is_some_and(|t| now.duration_since(t) < REAPPLY_DEBOUNCE) {
            return;
        }
        self.last_reapply_at = Some(now);
        if let Some(ref tb) = self.taskbar
            && send_xaml_json(&tb.pipe, &serde_json::json!({ "cmd": "reapply_active" })).is_err()
        {
            self.taskbar = None;
        }
        if let Some(fg_pid) = foreground_window_pid() {
            if let Some(ref sm) = self.start_menu {
                if sm.pid == fg_pid
                    && send_xaml_json(&sm.pipe, &serde_json::json!({ "cmd": "reapply_active" })).is_err()
                {
                    self.start_menu = None;
                }
            } else if find_session_pids_by_name("StartMenuExperienceHost.exe").contains(&fg_pid) {
                self.last_sm_retry_mono = Duration::ZERO;
            }
        }
    }

    /// Returns live XAML styler diagnostics for `GetDiagnostics` and Control Center UI.
    #[must_use]
    pub fn status(&self, cfg: &PersonalizationConfig) -> XamlStylerStatusInfo {
        XamlStylerStatusInfo {
            attached_taskbar: self.taskbar.is_some(),
            attached_start_menu: self.start_menu.is_some(),
            active_taskbar_preset: self
                .taskbar
                .as_ref()
                .map_or_else(|| "initial_setting".to_owned(), |s| s.active_preset.clone()),
            active_start_preset: self
                .start_menu
                .as_ref()
                .map_or_else(|| "initial_setting".to_owned(), |s| s.active_preset.clone()),
            safe_disabled: cfg.xaml_styler_safe_disabled,
            disable_reason: cfg
                .xaml_styler_disable_reason
                .clone()
                .or_else(|| self.disabled_note.clone()),
            os_build_number: self.os_build_num,
            warnings: self.last_warnings.clone(),
        }
    }

    /// Cleanly detaches all active XAML styler sessions (instant lossless revert).
    pub fn detach_all(&mut self) {
        self.detach_taskbar();
        self.detach_start_menu();
    }

    fn detach_taskbar(&mut self) {
        if let Some(tb) = self.taskbar.take() {
            tb.detach_cleanly();
        }
    }

    fn detach_start_menu(&mut self) {
        if let Some(sm) = self.start_menu.take() {
            sm.detach_cleanly();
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
                self.disabled_note = Some("deskr_xaml_styler.dll not found alongside deskr.exe".to_owned());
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

    fn sync_taskbar(&mut self, preset_id: &str, params: ShellTemplateParams, now_mono: Duration) {
        let sig = format!("{preset_id}:{:06x}:{:?}:{}", params.accent_rgb, params.custom_tint_rgb, params.opacity_pct);
        if self.taskbar.as_ref().is_some_and(|s| s.applied_sig == sig) {
            return;
        }
        let Some(rules) = self.build_rules(true, preset_id, params) else {
            return;
        };
        if self.taskbar.is_none() {
            if now_mono.saturating_sub(self.last_tb_retry_mono) < ATTACH_RETRY_BACKOFF
                && self.last_tb_retry_mono != Duration::ZERO
            {
                return;
            }
            self.last_tb_retry_mono = now_mono;
            let Some(dll) = self.staged_dll.clone() else { return };
            let Some(&pid) = find_session_pids_by_name("explorer.exe").first() else { return };
            match attach_xaml_session(pid, "taskbar", &dll) {
                Ok(pipe) => {
                    let _ = send_xaml_json(&pipe, &serde_json::json!({ "cmd": "dump_tree" }));
                    self.crash_breaker.mark_active_mutation(now_mono);
                    self.taskbar = Some(AttachedShell {
                        pid,
                        pipe,
                        applied_sig: String::new(),
                        active_preset: String::new(),
                    });
                }
                Err(e) => {
                    self.record_warning(e);
                    return;
                }
            }
        }
        let Some(ref mut sess) = self.taskbar else { return };
        let cmd = serde_json::json!({ "cmd": "apply_rules", "preset_id": preset_id, "rules": rules });
        match send_xaml_json(&sess.pipe, &cmd) {
            Ok(resp) => {
                sess.applied_sig = sig;
                sess.active_preset = preset_id.to_owned();
                self.crash_breaker.mark_active_mutation(now_mono);
                self.capture_warnings(&resp);
            }
            Err(e) => {
                self.record_warning(format!("taskbar apply failed: {e}"));
                self.taskbar = None;
            }
        }
    }

    fn sync_start_menu(&mut self, preset_id: &str, params: ShellTemplateParams, now_mono: Duration) {
        let sig = format!("{preset_id}:{:06x}", params.accent_rgb);
        if self.start_menu.as_ref().is_some_and(|s| s.applied_sig == sig) {
            return;
        }
        let Some(rules) = self.build_rules(false, preset_id, params) else {
            return;
        };
        if self.start_menu.is_none() {
            if now_mono.saturating_sub(self.last_sm_retry_mono) < ATTACH_RETRY_BACKOFF
                && self.last_sm_retry_mono != Duration::ZERO
            {
                return;
            }
            self.last_sm_retry_mono = now_mono;
            let Some(dll) = self.staged_dll.clone() else { return };
            let Some(&pid) = find_session_pids_by_name("StartMenuExperienceHost.exe").first() else {
                return;
            };
            match attach_xaml_session(pid, "start_menu", &dll) {
                Ok(pipe) => {
                    let _ = send_xaml_json(&pipe, &serde_json::json!({ "cmd": "dump_tree" }));
                    self.crash_breaker.mark_active_mutation(now_mono);
                    self.start_menu = Some(AttachedShell {
                        pid,
                        pipe,
                        applied_sig: String::new(),
                        active_preset: String::new(),
                    });
                }
                Err(e) => {
                    self.record_warning(e);
                    return;
                }
            }
        }
        let Some(ref mut sess) = self.start_menu else { return };
        let cmd = serde_json::json!({ "cmd": "apply_rules", "preset_id": preset_id, "rules": rules });
        match send_xaml_json(&sess.pipe, &cmd) {
            Ok(resp) => {
                sess.applied_sig = sig;
                sess.active_preset = preset_id.to_owned();
                self.crash_breaker.mark_active_mutation(now_mono);
                self.capture_warnings(&resp);
            }
            Err(e) => {
                self.record_warning(format!("start_menu apply failed: {e}"));
                self.start_menu = None;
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
        let list = if is_taskbar {
            &profiles.taskbar_profiles
        } else {
            &profiles.start_menu_profiles
        };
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

impl Drop for WindowsXamlStylerHost {
    fn drop(&mut self) {
        self.detach_all();
    }
}
