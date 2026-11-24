#![forbid(unsafe_code)]
//! Platform abstraction traits implemented by OS-specific backends.

use deskr_core::BoxId;
use thiserror::Error;

/// Errors returned by platform backend implementations.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PlatformError {
    /// Requested capability is not implemented on the current platform.
    #[error("platform capability unavailable: {0}")]
    Unsupported(&'static str),
    /// Underlying OS call failed with a contextual message.
    #[error("platform operation failed: {0}")]
    OperationFailed(String),
}

/// Abstract host integration for desktop surfaces and icon visibility restoration.
pub trait DesktopHost {
    /// Returns the name of the active platform backend.
    fn backend_name(&self) -> &'static str;

    /// Ensures a box surface slot is registered with the host integration layer.
    fn register_box_surface(&mut self, box_id: BoxId) -> Result<(), PlatformError>;
}

/// Abstract journaled state restorer used by `--guard` and `--restore-defaults`.
pub trait JournalStore {
    /// Restores all journaled OS desktop and cursor settings to their pre-launch values.
    fn restore_defaults(&self) -> Result<(), PlatformError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHost;

    impl DesktopHost for MockHost {
        fn backend_name(&self) -> &'static str {
            "mock"
        }

        fn register_box_surface(&mut self, _box_id: BoxId) -> Result<(), PlatformError> {
            Ok(())
        }
    }

    #[test]
    fn mock_host_registers_box_surface() {
        let mut host = MockHost;
        assert_eq!(host.backend_name(), "mock");
        assert!(host.register_box_surface(BoxId(1)).is_ok());
    }
}
