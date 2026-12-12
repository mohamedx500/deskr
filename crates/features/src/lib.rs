#![forbid(unsafe_code)]
//! Unified `Feature` lifecycle contract and registry for `deskr`.

pub mod asset_library;
pub mod asset_library_live;
pub mod asset_library_verify;
pub mod box_anim;
mod box_anim_events;
mod box_anim_state;
pub mod box_interaction;
mod box_interaction_drag;
mod box_interaction_keys;
pub mod crash_store;
pub mod cursor_engine;
pub mod cursor_packs;
pub mod i18n;
pub mod icon_cache;
pub mod icon_cache_gpu;
pub mod icon_cache_sync;
pub mod icon_viewport;
pub mod icon_worker;
pub mod logging;
pub mod online_catalog_manager;
pub mod persistence;
mod portal_desktop_sync;
pub mod portal_inbox;
mod portal_inbox_apply;
mod portal_sync;
pub mod store;
pub mod store_icons;
pub mod store_migrations;
pub mod tab_sources;
mod theme_bundle_io;
pub mod theme_engine;
pub mod unboxed_grid;
pub mod unboxed_items;
pub mod unboxed_store;
pub mod wallpaper_blur;
mod wallpaper_blur_lru;
pub mod wallpaper_engine;
mod wallpaper_engine_sources;
pub mod watcher_coalescer;
mod watcher_coalescer_merge;
mod watcher_coalescer_ops;
pub mod widget_host;

#[cfg(test)]
mod store_tests;

use deskr_anim::SpringParams;
use deskr_core::{BoxId, CoreError};
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::PlatformError;
use deskr_ui_kit::LayoutDirection;
use thiserror::Error;

/// Unique identifier for a built-in feature module.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FeatureId(pub String);

/// Lifecycle state of a registered feature module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureState {
    /// Disabled; zero memory, threads, or timers allocated.
    Disabled,
    /// Initialized and running.
    Enabled,
    /// Suspended due to fullscreen, lock, or idle policy.
    Suspended,
}

/// Metadata describing a feature module's identity and resource needs.
#[derive(Debug, Clone, PartialEq)]
pub struct FeatureManifest {
    /// Unique feature identifier.
    pub id: FeatureId,
    /// Default animation parameters.
    pub motion: SpringParams,
    /// Layout flow direction.
    pub direction: LayoutDirection,
}

/// Errors raised by feature lifecycle transitions and runtime coordinators.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FeatureError {
    /// Domain state or validation failure.
    #[error("core error: {0}")]
    Core(#[from] CoreError),
    /// Underlying platform integration failure.
    #[error("platform error: {0}")]
    Platform(#[from] PlatformError),
}

/// Unified lifecycle contract implemented by every built-in capability (`prompt.md` §4).
pub trait Feature {
    /// Returns the static/declared manifest for this feature.
    fn manifest(&self) -> &FeatureManifest;

    /// Initializes resources when transitioning from disabled to enabled.
    fn init(&mut self) -> Result<(), FeatureError>;

    /// Enables the feature.
    fn enable(&mut self) -> Result<(), FeatureError>;

    /// Disables the feature and releases resources.
    fn disable(&mut self) -> Result<(), FeatureError>;

    /// Suspends timers and animations while keeping state.
    fn suspend(&mut self) -> Result<(), FeatureError>;

    /// Resumes after suspension.
    fn resume(&mut self) -> Result<(), FeatureError>;
}

/// Diagnostic snapshot referencing core/IPC/platform contract versions.
#[must_use]
pub fn contract_summary(box_id: BoxId) -> (u64, u32) {
    (box_id.0, PROTOCOL_VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyFeature {
        manifest: FeatureManifest,
        state: FeatureState,
    }

    impl Feature for DummyFeature {
        fn manifest(&self) -> &FeatureManifest {
            &self.manifest
        }

        fn init(&mut self) -> Result<(), FeatureError> {
            Ok(())
        }

        fn enable(&mut self) -> Result<(), FeatureError> {
            self.state = FeatureState::Enabled;
            Ok(())
        }

        fn disable(&mut self) -> Result<(), FeatureError> {
            self.state = FeatureState::Disabled;
            Ok(())
        }

        fn suspend(&mut self) -> Result<(), FeatureError> {
            self.state = FeatureState::Suspended;
            Ok(())
        }

        fn resume(&mut self) -> Result<(), FeatureError> {
            self.state = FeatureState::Enabled;
            Ok(())
        }
    }

    #[test]
    fn feature_lifecycle_transitions_work() {
        let mut feature = DummyFeature {
            manifest: FeatureManifest {
                id: FeatureId("deskr.boxes".to_owned()),
                motion: SpringParams::default(),
                direction: LayoutDirection::Ltr,
            },
            state: FeatureState::Disabled,
        };
        assert_eq!(feature.manifest().id.0, "deskr.boxes");
        assert!(feature.init().is_ok());
        assert!(feature.enable().is_ok());
        assert_eq!(feature.state, FeatureState::Enabled);
        assert!(feature.suspend().is_ok());
        assert_eq!(feature.state, FeatureState::Suspended);
        assert!(feature.disable().is_ok());
        assert_eq!(feature.state, FeatureState::Disabled);
        assert_eq!(contract_summary(BoxId(3)), (3, PROTOCOL_VERSION));
    }
}
