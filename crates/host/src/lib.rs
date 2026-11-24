#![forbid(unsafe_code)]
//! Resident `--host` mode entrypoint for `deskr`.

use deskr_anim::SpringParams;
use deskr_core::brand::PRODUCT_NAME;
use deskr_features::FeatureError;
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::{DesktopHost, PlatformError};
use deskr_plugin_api::PLUGIN_API_VERSION;
use deskr_plugin_host::PluginHost;
use deskr_ui_kit::LayoutDirection;
use thiserror::Error;

/// Errors returned by the `--host` mode lifecycle.
#[derive(Debug, Error)]
pub enum HostError {
    /// Feature lifecycle failure.
    #[error("feature failure: {0}")]
    Feature(#[from] FeatureError),
    /// Platform host failure.
    #[error("platform failure: {0}")]
    Platform(#[from] PlatformError),
}

/// Starts the `--host` mode stub with the provided platform host adapter.
pub fn run(host: &mut dyn DesktopHost, dry_run: bool) -> Result<(), HostError> {
    let _plugins = PluginHost::default();
    let _spring = SpringParams::default();
    let _dir = LayoutDirection::Ltr;
    tracing::info!(
        product = PRODUCT_NAME,
        backend = host.backend_name(),
        ipc_version = PROTOCOL_VERSION,
        plugin_api = PLUGIN_API_VERSION,
        dry_run,
        "initialized host mode"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_core::BoxId;

    struct StubHost;

    impl DesktopHost for StubHost {
        fn backend_name(&self) -> &'static str {
            "test-host"
        }

        fn register_box_surface(&mut self, _box_id: BoxId) -> Result<(), PlatformError> {
            Ok(())
        }
    }

    #[test]
    fn host_run_succeeds_in_dry_run() {
        let mut stub = StubHost;
        assert!(run(&mut stub, true).is_ok());
    }
}
