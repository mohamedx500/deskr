#![forbid(unsafe_code)]
//! On-demand `--center` Control Center UI entrypoint for `deskr`.

use deskr_anim::SpringParams;
use deskr_core::ThemeTokens;
use deskr_core::brand::PRODUCT_NAME;
use deskr_features::FeatureError;
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::PlatformError;
use deskr_ui_kit::LayoutDirection;
use thiserror::Error;

/// Errors raised by Control Center initialization or IPC sync.
#[derive(Debug, Error)]
pub enum CenterError {
    /// Feature metadata failure.
    #[error("feature failure: {0}")]
    Feature(#[from] FeatureError),
    /// Platform UI failure.
    #[error("platform failure: {0}")]
    Platform(#[from] PlatformError),
}

/// Runs the `--center` mode stub.
pub fn run(dry_run: bool) -> Result<(), CenterError> {
    let tokens = ThemeTokens::default();
    let dir = LayoutDirection::from_theme(&tokens);
    let _spring = SpringParams::default();
    tracing::info!(
        product = PRODUCT_NAME,
        ipc_version = PROTOCOL_VERSION,
        direction = ?dir,
        dry_run,
        "initialized control center mode"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_run_succeeds_in_dry_run() {
        assert!(run(true).is_ok());
    }
}
