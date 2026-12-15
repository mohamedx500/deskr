//! Mode-aware in-app auto-updater Tauri commands (Installed NSIS, Portable ZIP, Microsoft Store).
//!
//! Enforces strict Microsoft Store Policy 10.2.2 compliance (zero external downloads/updaters
//! in MSIX builds) and mandatory SHA-256 verification against `SHA256SUMS.txt` (or CNG-signed
//! `release-manifest.toml`) before executing any standalone upgrade handoff.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use deskr_core::MAX_UPDATE_ARTIFACT_BYTES;
use deskr_ipc::IpcRequest;
use deskr_platform::{VerifiedUpdateOutcome, check_signed_release_store_aware};
use deskr_platform_windows::package_identity::is_store_packaged;
use deskr_platform_windows::update_github_api::{
    GitHubReleaseCheck, OFFICIAL_RELEASES_PAGE_URL, fetch_github_latest_release,
    open_github_release_url, open_microsoft_store_page as open_ms_store_pdp,
};
use deskr_platform_windows::update_install::{
    UpdateInstallPlan, launch_update_handoff, resolve_standalone_install_dir,
    safe_artifact_filename,
};
use deskr_platform_windows::update_sha256sums::{
    InstallMode, MAX_SHA256SUMS_BYTES, find_sha256_for_filename, select_update_asset,
};
use deskr_platform_windows::update_winhttp::{
    UPDATE_CANCELLED_ERROR, WindowsUpdateClient, download_verified_release_artifact_cancellable,
    fetch_github_text_asset, verify_existing_file_sha256,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::commands::AppState;

/// Validated standalone release cached in Rust memory (never trusted from WebView).
#[derive(Debug, Clone)]
pub struct PendingUpdateCache {
    pub version: String,
    pub tag: String,
    pub download_url: String,
    pub artifact_filename: String,
    pub artifact_size_bytes: u64,
    pub sha256sums_url: Option<String>,
    pub pinned_sha256: Option<String>,
    pub install_mode: InstallMode,
    pub notes: String,
}

/// Live progress event emitted on `deskr://update-progress` during standalone auto-updates.
#[derive(Debug, Clone, Serialize)]
pub struct UpdateInstallProgressDto {
    pub phase: String,
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub bytes_per_sec: u64,
    pub message: String,
}

/// Serializable update check result returned to Settings / About views.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum UpdateCheckDto {
    ManagedByStore,
    OptInDisabled,
    UpToDate {
        current_version: String,
    },
    UpdateAvailable {
        version: String,
        tag: String,
        download_url: String,
        release_url: String,
        sha256: String,
        notes: String,
        verified_signed: bool,
        can_in_app_update: bool,
        install_mode: String,
        artifact_name: Option<String>,
        artifact_size_bytes: u64,
    },
}

struct ActiveFlagGuard(Arc<AtomicBool>);
impl Drop for ActiveFlagGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Checks GitHub Releases for a newer version (immediately bypassed in Microsoft Store MSIX builds).
#[tauri::command]
pub async fn check_for_updates(
    opt_in: bool,
    state: State<'_, AppState>,
) -> Result<UpdateCheckDto, String> {
    if is_store_packaged() {
        return Ok(UpdateCheckDto::ManagedByStore);
    }
    if !opt_in {
        return Ok(UpdateCheckDto::OptInDisabled);
    }
    let cache = Arc::clone(&state.verified_update);
    let is_portable = state.bridge.paths().is_portable;
    tauri::async_runtime::spawn_blocking(move || {
        run_standalone_update_check(&cache, env!("CARGO_PKG_VERSION"), is_portable)
    })
    .await
    .map_err(|e| format!("update check task failed: {e}"))?
}

/// Opens an allowlisted Deskr GitHub Releases page in the default browser (blocked in Store builds).
#[tauri::command]
pub fn open_release_page(url: String) -> Result<(), String> {
    open_github_release_url(&url).map_err(|e| e.to_string())
}

/// Opens Deskr's official Microsoft Store listing (`ms-windows-store://pdp/?ProductId=9N0F3S6QLNPH`).
#[tauri::command]
pub fn open_microsoft_store_page() -> Result<(), String> {
    open_ms_store_pdp().map_err(|e| e.to_string())
}

/// Cooperatively cancels any in-progress standalone update download.
#[tauri::command]
pub fn cancel_update_download(state: State<'_, AppState>) -> Result<(), String> {
    state.update_cancel.store(true, Ordering::Release);
    Ok(())
}

/// Downloads, SHA-256-verifies, stages, and applies the cached standalone update cleanly.
///
/// Strictly blocked in Microsoft Store MSIX builds (Store handles updates natively).
#[tauri::command]
pub async fn install_verified_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if is_store_packaged() {
        return Err("Updates are managed automatically by Microsoft Store.".to_owned());
    }
    if state.update_in_progress.swap(true, Ordering::AcqRel) {
        return Err("An update download is already in progress.".to_owned());
    }
    let active_guard = ActiveFlagGuard(Arc::clone(&state.update_in_progress));
    state.update_cancel.store(false, Ordering::Release);

    let release = state
        .verified_update
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .ok_or_else(|| "No verified update available. Run Check for Updates first.".to_owned())?;
    let paths = state.bridge.paths().clone();
    let bridge = Arc::clone(&state.bridge);
    let cancel = Arc::clone(&state.update_cancel);

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = active_guard;
        execute_verified_update_install(&app, &bridge, &paths, &release, &cancel)
    })
    .await
    .map_err(|e| format!("update install task failed: {e}"))?
}

fn clear_cache(cache: &Arc<Mutex<Option<PendingUpdateCache>>>) {
    if let Ok(mut g) = cache.lock() {
        *g = None;
    }
}

fn store_cache(cache: &Arc<Mutex<Option<PendingUpdateCache>>>, entry: PendingUpdateCache) {
    if let Ok(mut g) = cache.lock() {
        *g = Some(entry);
    }
}

fn verify_signed_manifest_dto(
    cache: &Arc<Mutex<Option<PendingUpdateCache>>>,
    current_version: &str,
    manifest_url: Option<&str>,
    fallback_release_url: &str,
    is_portable: bool,
) -> Result<UpdateCheckDto, String> {
    let outcome = check_signed_release_store_aware(
        &WindowsUpdateClient,
        is_store_packaged(),
        true,
        current_version,
        manifest_url,
        None,
    )
    .map_err(|e| format!("signed update verification failed: {e}"))?;
    match outcome {
        VerifiedUpdateOutcome::ManagedByStore => Ok(UpdateCheckDto::ManagedByStore),
        VerifiedUpdateOutcome::OptInDisabled => Ok(UpdateCheckDto::OptInDisabled),
        VerifiedUpdateOutcome::UpToDate { current_version } => {
            clear_cache(cache);
            Ok(UpdateCheckDto::UpToDate { current_version })
        }
        VerifiedUpdateOutcome::UpdateAvailable {
            version,
            tag,
            download_url,
            sha256,
            notes,
        } => {
            let mode = InstallMode::resolve(false, is_portable);
            let filename = safe_artifact_filename(&download_url, &version);
            store_cache(
                cache,
                PendingUpdateCache {
                    version: version.clone(),
                    tag: tag.clone(),
                    download_url: download_url.clone(),
                    artifact_filename: filename.clone(),
                    artifact_size_bytes: 0,
                    sha256sums_url: None,
                    pinned_sha256: Some(sha256.clone()),
                    install_mode: mode,
                    notes: notes.clone(),
                },
            );
            let release_url = if fallback_release_url.starts_with(OFFICIAL_RELEASES_PAGE_URL) {
                fallback_release_url.to_owned()
            } else {
                format!("{OFFICIAL_RELEASES_PAGE_URL}/tag/{tag}")
            };
            Ok(UpdateCheckDto::UpdateAvailable {
                version,
                tag,
                download_url,
                release_url,
                sha256,
                notes,
                verified_signed: true,
                can_in_app_update: true,
                install_mode: mode.as_str().to_owned(),
                artifact_name: Some(filename),
                artifact_size_bytes: 0,
            })
        }
    }
}

fn run_standalone_update_check(
    cache: &Arc<Mutex<Option<PendingUpdateCache>>>,
    current_version: &str,
    is_portable: bool,
) -> Result<UpdateCheckDto, String> {
    match fetch_github_latest_release(current_version) {
        Ok(GitHubReleaseCheck::ManagedByStore) => Ok(UpdateCheckDto::ManagedByStore),
        Ok(GitHubReleaseCheck::UpToDate { current_version }) => {
            clear_cache(cache);
            Ok(UpdateCheckDto::UpToDate { current_version })
        }
        Ok(GitHubReleaseCheck::UpdateAvailable {
            version,
            tag,
            release_url,
            notes,
            assets,
        }) => {
            if let Some(url) = assets.manifest_url.as_deref()
                && let Ok(dto) = verify_signed_manifest_dto(
                    cache,
                    current_version,
                    Some(url),
                    &release_url,
                    is_portable,
                )
            {
                return Ok(dto);
            }
            let mode = InstallMode::resolve(false, is_portable);
            match select_update_asset(&assets, false, is_portable) {
                Ok(Some(selected)) => {
                    store_cache(
                        cache,
                        PendingUpdateCache {
                            version: version.clone(),
                            tag: tag.clone(),
                            download_url: selected.download_url.clone(),
                            artifact_filename: selected.filename.clone(),
                            artifact_size_bytes: selected.size_bytes,
                            sha256sums_url: Some(selected.sha256sums_url),
                            pinned_sha256: None,
                            install_mode: selected.mode,
                            notes: notes.clone(),
                        },
                    );
                    Ok(UpdateCheckDto::UpdateAvailable {
                        version,
                        tag,
                        download_url: selected.download_url,
                        release_url,
                        sha256: String::new(),
                        notes,
                        verified_signed: false,
                        can_in_app_update: true,
                        install_mode: selected.mode.as_str().to_owned(),
                        artifact_name: Some(selected.filename),
                        artifact_size_bytes: selected.size_bytes,
                    })
                }
                Ok(None) => {
                    clear_cache(cache);
                    Ok(UpdateCheckDto::UpdateAvailable {
                        version,
                        tag,
                        download_url: String::new(),
                        release_url,
                        sha256: String::new(),
                        notes,
                        verified_signed: false,
                        can_in_app_update: false,
                        install_mode: mode.as_str().to_owned(),
                        artifact_name: None,
                        artifact_size_bytes: 0,
                    })
                }
                Err(err) => Err(err.to_string()),
            }
        }
        Err(api_err) => {
            let msg = api_err.to_string();
            if msg.contains("rate limit")
                && let Ok(dto) = verify_signed_manifest_dto(
                    cache,
                    current_version,
                    None,
                    OFFICIAL_RELEASES_PAGE_URL,
                    is_portable,
                )
            {
                return Ok(dto);
            }
            Err(msg)
        }
    }
}

fn emit_update_progress(
    app: &AppHandle,
    phase: &str,
    bytes: u64,
    total: u64,
    bytes_per_sec: u64,
    message: &str,
) {
    let _ = app.emit(
        "deskr://update-progress",
        UpdateInstallProgressDto {
            phase: phase.to_owned(),
            bytes_downloaded: bytes,
            total_bytes: total,
            bytes_per_sec,
            message: message.to_owned(),
        },
    );
}

fn resolve_expected_sha256(
    app: &AppHandle,
    release: &PendingUpdateCache,
    cancel: &AtomicBool,
) -> Result<String, String> {
    if let Some(ref pinned) = release.pinned_sha256 {
        return Ok(pinned.clone());
    }
    if cancel.load(Ordering::Acquire) {
        return Err(UPDATE_CANCELLED_ERROR.to_owned());
    }
    let sums_url = release.sha256sums_url.as_deref().ok_or_else(|| {
        "Release is missing SHA256SUMS.txt — cannot verify download integrity.".to_owned()
    })?;
    emit_update_progress(
        app,
        "fetching_checksums",
        0,
        release.artifact_size_bytes,
        0,
        "Fetching SHA-256 checksums...",
    );
    let sums_text = fetch_github_text_asset(sums_url, MAX_SHA256SUMS_BYTES)
        .map_err(|e| format!("Failed to fetch SHA256SUMS.txt: {e}"))?;
    if cancel.load(Ordering::Acquire) {
        return Err(UPDATE_CANCELLED_ERROR.to_owned());
    }
    find_sha256_for_filename(&sums_text, &release.artifact_filename).ok_or_else(|| {
        format!(
            "SHA256SUMS.txt does not list a verified checksum for {}.",
            release.artifact_filename
        )
    })
}

fn update_staging_dir(version: &str) -> PathBuf {
    let clean: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let suffix = if clean.is_empty() { "latest" } else { &clean };
    std::env::temp_dir().join(format!("deskr-update-{suffix}"))
}

fn execute_verified_update_install(
    app: &AppHandle,
    bridge: &Arc<crate::ipc_bridge::IpcBridge>,
    paths: &deskr_core::StoragePaths,
    release: &PendingUpdateCache,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let install_dir = resolve_standalone_install_dir().map_err(|e| e.to_string())?;
    let expected_sha256 = match resolve_expected_sha256(app, release, cancel) {
        Ok(hex) => hex,
        Err(msg) => {
            let phase = if msg == UPDATE_CANCELLED_ERROR {
                "cancelled"
            } else {
                "failed"
            };
            emit_update_progress(app, phase, 0, 0, 0, &msg);
            return Err(msg);
        }
    };

    let stage_dir = update_staging_dir(&release.version);
    let _ = fs::create_dir_all(&stage_dir);
    let file_name = safe_artifact_filename(&release.download_url, &release.version);
    let dest_path = stage_dir.join(&file_name);

    let cached_len = if dest_path.is_file() {
        emit_update_progress(
            app,
            "verifying",
            0,
            release.artifact_size_bytes,
            0,
            "Checking cached update package SHA-256...",
        );
        verify_existing_file_sha256(&dest_path, &expected_sha256, MAX_UPDATE_ARTIFACT_BYTES)
            .unwrap_or(None)
    } else {
        None
    };

    let written = if let Some(cached) = cached_len {
        emit_update_progress(
            app,
            "verifying",
            cached,
            cached,
            0,
            "Reusing verified cached update package.",
        );
        cached
    } else {
        if dest_path.exists() {
            let _ = fs::remove_file(&dest_path);
        }
        emit_update_progress(
            app,
            "downloading",
            0,
            release.artifact_size_bytes,
            0,
            "Downloading update package...",
        );

        let started_at = Instant::now();
        let mut last_emit = started_at - Duration::from_secs(1);
        let mut last_bytes = 0u64;
        let mut last_speed = 0u64;
        let advertised = release.artifact_size_bytes;

        let dl_res = download_verified_release_artifact_cancellable(
            &release.download_url,
            &expected_sha256,
            &dest_path,
            MAX_UPDATE_ARTIFACT_BYTES,
            cancel,
            &mut |written, total| {
                let elapsed = last_emit.elapsed();
                if elapsed >= Duration::from_millis(150) {
                    let secs = elapsed.as_secs_f64().max(0.05);
                    let delta = written.saturating_sub(last_bytes);
                    let instant_speed = (delta as f64 / secs) as u64;
                    last_speed = if last_speed == 0 {
                        instant_speed
                    } else {
                        (last_speed * 2 + instant_speed) / 3
                    };
                    last_bytes = written;
                    last_emit = Instant::now();
                    let effective_total = total.max(advertised).max(written);
                    emit_update_progress(
                        app,
                        "downloading",
                        written,
                        effective_total,
                        last_speed,
                        "Downloading update package...",
                    );
                }
            },
        );

        match dl_res {
            Ok(w) => {
                emit_update_progress(
                    app,
                    "verifying",
                    w,
                    w,
                    0,
                    "SHA-256 integrity verified.",
                );
                w
            }
            Err(e) => {
                let _ = fs::remove_file(dest_path.with_extension("part"));
                let msg = e.to_string();
                let phase =
                    if cancel.load(Ordering::Acquire) || msg.contains(UPDATE_CANCELLED_ERROR) {
                        "cancelled"
                    } else {
                        "failed"
                    };
                emit_update_progress(app, phase, 0, 0, 0, &msg);
                return Err(msg);
            }
        }
    };

    emit_update_progress(
        app,
        "staging",
        written,
        written,
        0,
        "Stopping Deskr Engine and preparing upgrade...",
    );

    if bridge.is_connected() {
        let _ = bridge.send(IpcRequest::Shutdown);
        std::thread::sleep(Duration::from_millis(350));
    }

    let plan = UpdateInstallPlan {
        version: release.version.clone(),
        artifact_path: dest_path,
        install_dir,
        is_portable: paths.is_portable,
        relaunch_center: true,
        wait_for_pid: Some(std::process::id()),
        cleanup_dir: Some(stage_dir),
        log_path: Some(paths.logs_dir.join("updater.log")),
        skip_relaunch: false,
    };
    if let Err(e) = launch_update_handoff(&plan) {
        let msg = e.to_string();
        emit_update_progress(app, "failed", written, written, 0, &msg);
        return Err(msg);
    }

    emit_update_progress(
        app,
        "applying",
        written,
        written,
        0,
        "Applying update and restarting Deskr...",
    );
    bridge.request_shutdown();
    let exit_app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        exit_app.exit(0);
    });
    Ok(())
}
