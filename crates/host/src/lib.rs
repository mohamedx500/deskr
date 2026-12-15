#![forbid(unsafe_code)]
//! Resident `--host` mode entrypoint, lifecycle handlers, IPC dispatch, and session self-heal.

mod autostart_sync;
pub mod catalog_sync;
pub mod cursor_sync;
pub mod event_loop;
mod event_loop_sync;
pub mod guard_process;
mod icon_safety;
mod ipc_center_handlers;
pub mod ipc_dispatch;
mod ipc_doc_handlers;
mod ipc_first_run;
mod lifecycle_adapter;
pub mod lifecycle_handlers;
pub mod session;
pub mod theme_sync;
pub mod wallpaper_sync;
pub mod widget_sync;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_lifecycle;
#[cfg(test)]
mod tests_m1_4;

use deskr_anim::SpringParams;
use deskr_core::CoreError;
use deskr_core::brand::PRODUCT_NAME;
use deskr_features::FeatureError;
use deskr_features::store::StoreError;
use deskr_ipc::{IpcError, PROTOCOL_VERSION};
use deskr_platform::{DesktopHost, PlatformError};
use deskr_ui_kit::LayoutDirection;
use thiserror::Error;

pub use catalog_sync::HostCatalogRuntime;
pub use cursor_sync::HostCursorRuntime;
pub use event_loop::{FrameWaitHint, HostLoopDriver, run_host_event_loop, step_host_once};
pub use guard_process::{GuardSpawnSpec, build_guard_args, spawn_guard_std};
pub use icon_safety::restore_native_icons_for_shutdown;
pub use ipc_dispatch::{HostRuntimeContext, dispatch_pending_ipc, handle_ipc_request};
pub use lifecycle_handlers::{HostLifecycleState, LifecycleSurfaceAdapter, handle_lifecycle_event};
pub use session::{
    SelfHealReport, begin_session, end_session, startup_self_heal, startup_self_heal_with_crashes,
};
pub use theme_sync::HostThemeRuntime;
pub use wallpaper_sync::HostWallpaperRuntime;
pub use widget_sync::HostWidgetRuntime;

/// Errors returned by the `--host` mode lifecycle.
#[derive(Debug, Error)]
pub enum HostError {
    /// Core domain validation or persistence failure.
    #[error("core failure: {0}")]
    Core(#[from] CoreError),
    /// Feature lifecycle failure.
    #[error("feature failure: {0}")]
    Feature(#[from] FeatureError),
    /// Embedded store failure.
    #[error("store failure: {0}")]
    Store(#[from] StoreError),
    /// IPC protocol failure.
    #[error("ipc failure: {0}")]
    Ipc(#[from] IpcError),
    /// Platform host failure.
    #[error("platform failure: {0}")]
    Platform(#[from] PlatformError),
}

/// Initializes `--host` metadata (and exits immediately when `dry_run` is `true` for probes).
pub fn run(host: &mut dyn DesktopHost, dry_run: bool) -> Result<(), HostError> {
    let _spring = SpringParams::default();
    let _dir = LayoutDirection::Ltr;
    tracing::info!(
        product = PRODUCT_NAME,
        backend = host.backend_name(),
        ipc_version = PROTOCOL_VERSION,
        dry_run,
        "initialized host mode"
    );
    Ok(())
}
