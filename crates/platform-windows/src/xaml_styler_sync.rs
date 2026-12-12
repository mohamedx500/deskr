//! Shell session attachment, candidate profile rule expansion, and rule application for `WorkerState`.

use std::time::Duration;

use deskr_core::{
    ShellTemplateParams, apply_start_menu_folder_morph_overrides, expand_shell_preset_rules,
    select_shell_profile_candidates,
};
use serde_json::Value;

use crate::win32_raii::OwnedEvent;
use crate::xaml_styler_host::PendingXamlTarget;
use crate::xaml_styler_pipe::{
    attach_xaml_session, is_transient_attach_error, validate_apply_response,
};
use crate::xaml_styler_proc::find_session_pids_by_name;
use crate::xaml_styler_worker::{ATTACH_RETRY_BACKOFF, AttachedShell, WorkerState};

pub(crate) struct ShellSyncReq<'a> {
    pub(crate) is_taskbar: bool,
    pub(crate) generation: u64,
    pub(crate) preset_id: &'a str,
    pub(crate) params: ShellTemplateParams,
    pub(crate) folder_morph: bool,
    pub(crate) now_mono: Duration,
}

enum CandidateOutcome {
    Applied,
    Incomplete(String),
    Disconnected,
}

impl WorkerState {
    pub(crate) fn sync_shell(&mut self, req: ShellSyncReq<'_>, cancel: Option<&OwnedEvent>) {
        let sig = shell_sig(req.is_taskbar, req.preset_id, req.params, req.folder_morph);
        let cur = if req.is_taskbar {
            &self.taskbar
        } else {
            &self.start_menu
        };
        if cur.as_ref().is_some_and(|s| s.applied_sig == sig) {
            return;
        }
        let candidates =
            self.build_candidate_rules(req.is_taskbar, req.preset_id, req.params, req.folder_morph);
        if candidates.is_empty()
            || !self.ensure_shell_attached(req.is_taskbar, req.now_mono, cancel)
        {
            return;
        }
        let mut last_err: Option<String> = None;
        for (profile_id, rules) in candidates {
            match self.try_apply_candidate_rule(&req, &sig, profile_id, rules, cancel) {
                CandidateOutcome::Applied | CandidateOutcome::Disconnected => return,
                CandidateOutcome::Incomplete(err) => last_err = Some(err),
            }
        }
        if let Some(err) = last_err {
            self.record_warning(err);
        }
    }

    fn try_apply_candidate_rule(
        &mut self,
        req: &ShellSyncReq<'_>,
        sig: &str,
        profile_id: String,
        rules: Value,
        cancel: Option<&OwnedEvent>,
    ) -> CandidateOutcome {
        let kind = if req.is_taskbar {
            "taskbar"
        } else {
            "start_menu"
        };
        let rules_len = rules.as_array().map_or(0, Vec::len);
        let cmd = serde_json::json!({
            "cmd": "apply_rules",
            "generation": req.generation,
            "preset_id": req.preset_id,
            "rules": rules,
        });
        let slot = if req.is_taskbar {
            &mut self.taskbar
        } else {
            &mut self.start_menu
        };
        let Some(ref mut sess) = *slot else {
            return CandidateOutcome::Disconnected;
        };
        match sess.send(&cmd, cancel) {
            Ok(resp) => match validate_apply_response(&resp, rules_len) {
                Ok(()) => {
                    sess.applied_sig = sig.to_owned();
                    sess.active_preset = req.preset_id.to_owned();
                    if !req.is_taskbar {
                        self.resolved_start_profile = Some(profile_id);
                    }
                    self.crash_breaker.mark_active_mutation(req.now_mono);
                    self.capture_warnings(&resp);
                    CandidateOutcome::Applied
                }
                Err(reason) => {
                    CandidateOutcome::Incomplete(format!("{kind} apply incomplete: {reason}"))
                }
            },
            Err(e) => {
                *slot = None;
                self.record_warning(format!("{kind} apply failed: {e}"));
                CandidateOutcome::Disconnected
            }
        }
    }

    fn ensure_shell_attached(
        &mut self,
        is_taskbar: bool,
        now_mono: Duration,
        cancel: Option<&OwnedEvent>,
    ) -> bool {
        let already = if is_taskbar {
            self.taskbar.is_some()
        } else {
            self.start_menu.is_some()
        };
        if already {
            return true;
        }
        let last_retry = if is_taskbar {
            &mut self.last_tb_retry_mono
        } else {
            &mut self.last_sm_retry_mono
        };
        if now_mono.saturating_sub(*last_retry) < ATTACH_RETRY_BACKOFF
            && *last_retry != Duration::ZERO
        {
            return false;
        }
        *last_retry = now_mono;
        self.attach_shell_slot(is_taskbar, now_mono, cancel)
    }

    fn attach_shell_slot(
        &mut self,
        is_taskbar: bool,
        now_mono: Duration,
        cancel: Option<&OwnedEvent>,
    ) -> bool {
        let Some(dll) = self.staged_dll.clone() else {
            return false;
        };
        let (exe, kind) = if is_taskbar {
            ("explorer.exe", "taskbar")
        } else {
            ("StartMenuExperienceHost.exe", "start_menu")
        };
        let Some(&pid) = find_session_pids_by_name(exe).first() else {
            return false;
        };
        match attach_xaml_session(pid, kind, &dll, cancel) {
            Ok(pipe) => {
                self.crash_breaker.mark_active_mutation(now_mono);
                let attached = Some(AttachedShell {
                    pid,
                    pipe,
                    applied_sig: String::new(),
                    active_preset: "initial_setting".to_owned(),
                });
                if is_taskbar {
                    self.taskbar = attached;
                } else {
                    self.start_menu = attached;
                }
                true
            }
            Err(e) if !is_taskbar && is_transient_attach_error(&e) => {
                tracing::debug!(reason = %e, "Start Menu XAML host awaiting first open");
                false
            }
            Err(e) => {
                self.record_warning(e);
                false
            }
        }
    }

    fn build_candidate_rules(
        &self,
        is_taskbar: bool,
        preset_id: &str,
        params: ShellTemplateParams,
        folder_morph: bool,
    ) -> Vec<(String, Value)> {
        let Some(profiles) = self.profiles.as_ref() else {
            return Vec::new();
        };
        let list = if is_taskbar {
            &profiles.taskbar_profiles
        } else {
            &profiles.start_menu_profiles
        };
        let mut ordered = select_shell_profile_candidates(list, self.os_build_num);
        if !is_taskbar
            && let Some(ref resolved) = self.resolved_start_profile
            && let Some(pos) = ordered.iter().position(|p| &p.id == resolved)
        {
            let matched = ordered.remove(pos);
            ordered.insert(0, matched);
        }
        ordered
            .into_iter()
            .filter_map(|prof| {
                let preset = prof.presets.iter().find(|p| p.id == preset_id)?;
                let mut expanded = expand_shell_preset_rules(preset, params);
                if !is_taskbar
                    && folder_morph
                    && preset_id != "initial_setting"
                    && prof.id.contains("blended_flex")
                {
                    apply_start_menu_folder_morph_overrides(&mut expanded);
                }
                serde_json::to_value(expanded)
                    .ok()
                    .map(|v| (prof.id.clone(), v))
            })
            .collect()
    }

    fn capture_warnings(&mut self, resp: &Value) {
        self.last_warnings.clear();
        if let Some(arr) = resp.get("warnings").and_then(Value::as_array) {
            self.last_warnings.extend(
                arr.iter()
                    .filter_map(Value::as_str)
                    .take(12)
                    .map(str::to_owned),
            );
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

pub(crate) fn tb_params(t: &PendingXamlTarget) -> ShellTemplateParams {
    ShellTemplateParams {
        accent_rgb: t.accent_rgb,
        custom_tint_rgb: t.custom_tint_rgb,
        opacity_pct: t.opacity_pct,
    }
}

pub(crate) fn sm_params(t: &PendingXamlTarget) -> ShellTemplateParams {
    ShellTemplateParams {
        accent_rgb: t.accent_rgb,
        custom_tint_rgb: t.sm_custom_tint_rgb,
        opacity_pct: t.sm_opacity_pct,
    }
}

pub(crate) fn shell_sig(
    is_taskbar: bool,
    preset_id: &str,
    params: ShellTemplateParams,
    morph: bool,
) -> String {
    if is_taskbar {
        format!(
            "{preset_id}:{:06x}:{:?}:{}",
            params.accent_rgb, params.custom_tint_rgb, params.opacity_pct
        )
    } else {
        format!(
            "{preset_id}:{:06x}:{:?}:{}:{morph}",
            params.accent_rgb, params.custom_tint_rgb, params.opacity_pct
        )
    }
}
