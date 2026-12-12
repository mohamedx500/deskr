//! Microsoft Store (MSIX) `Windows.ApplicationModel.StartupTask` integration & Startup Settings opener.

use deskr_platform::{AutostartBackend, AutostartStatus, PlatformError};
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// Task ID declared under `<desktop:StartupTask TaskId="...">` in `packaging/msix/AppxManifest.xml`.
pub const MSIX_STARTUP_TASK_ID: &str = "DeskrEngineStartupTask";

/// Queries the live MSIX `StartupTask` state synchronized with Windows Task Manager -> Startup apps.
pub fn query_msix_startup_status() -> Result<AutostartStatus, PlatformError> {
    let task = load_startup_task()?;
    let state = task
        .State()
        .map_err(|e| PlatformError::OperationFailed(format!("StartupTask::State: {e}")))?;
    Ok(map_startup_task_state(state))
}

/// Enables or disables the MSIX `StartupTask` (`RequestEnableAsync` / `Disable`).
pub fn set_msix_startup_enabled(enabled: bool) -> Result<AutostartStatus, PlatformError> {
    let task = load_startup_task()?;
    if enabled {
        let op = task
            .RequestEnableAsync()
            .map_err(|e| PlatformError::OperationFailed(format!("RequestEnableAsync: {e}")))?;
        let state = op
            .join()
            .map_err(|e| PlatformError::OperationFailed(format!("RequestEnableAsync wait: {e}")))?;
        Ok(map_startup_task_state(state))
    } else {
        task.Disable()
            .map_err(|e| PlatformError::OperationFailed(format!("StartupTask::Disable: {e}")))?;
        let state = task
            .State()
            .map_err(|e| PlatformError::OperationFailed(format!("StartupTask::State: {e}")))?;
        Ok(map_startup_task_state(state))
    }
}

/// Opens Windows Settings -> Apps -> Startup (`ms-settings:startupapps`).
pub fn open_windows_startup_settings() -> Result<(), PlatformError> {
    // SAFETY: Launches documented `ms-settings:startupapps` URI with default shell verb.
    let rc = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:startupapps"),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (rc.0 as isize) <= 32 {
        return Err(PlatformError::OperationFailed(format!(
            "ShellExecuteW(ms-settings:startupapps) returned {}",
            rc.0 as isize
        )));
    }
    Ok(())
}

fn load_startup_task() -> Result<StartupTask, PlatformError> {
    let id = HSTRING::from(MSIX_STARTUP_TASK_ID);
    let op = StartupTask::GetAsync(&id)
        .map_err(|e| PlatformError::OperationFailed(format!("StartupTask::GetAsync: {e}")))?;
    op.join()
        .map_err(|e| PlatformError::OperationFailed(format!("StartupTask::GetAsync wait: {e}")))
}

fn map_startup_task_state(state: StartupTaskState) -> AutostartStatus {
    match state {
        StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => AutostartStatus {
            enabled: true,
            disabled_by_user: false,
            disabled_by_policy: false,
            backend: AutostartBackend::MsixStartupTask,
        },
        StartupTaskState::DisabledByUser => AutostartStatus {
            enabled: false,
            disabled_by_user: true,
            disabled_by_policy: false,
            backend: AutostartBackend::MsixStartupTask,
        },
        StartupTaskState::DisabledByPolicy => AutostartStatus {
            enabled: false,
            disabled_by_user: false,
            disabled_by_policy: true,
            backend: AutostartBackend::MsixStartupTask,
        },
        _ => AutostartStatus {
            enabled: false,
            disabled_by_user: false,
            disabled_by_policy: false,
            backend: AutostartBackend::MsixStartupTask,
        },
    }
}
