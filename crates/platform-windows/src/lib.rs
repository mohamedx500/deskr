//! Windows platform backend for `deskr`.
//!
//! This crate is the exclusive boundary for Win32, COM, and WinRT integration.
//! Every `unsafe` block introduced in subsequent spikes and phases must document
//! invariants with a `// SAFETY:` comment behind a safe wrapper API, and any
//! `SetWinEventHook` usage must strictly specify `WINEVENT_OUTOFCONTEXT`.

use deskr_core::BoxId;
use deskr_core::brand::PRODUCT_NAME;
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::{DesktopHost, PlatformError};

/// Windows desktop host placeholder prior to Spike S1 (M0.2).
#[derive(Debug, Default)]
pub struct WindowsPlatformStub;

impl WindowsPlatformStub {
    /// Returns the expected Windows named-pipe endpoint prefix for diagnostics.
    #[must_use]
    pub fn pipe_endpoint(&self, sid: &str) -> String {
        deskr_core::brand::pipe_name(sid, PROTOCOL_VERSION)
    }

    /// Returns the product identifier bound to this platform adapter.
    #[must_use]
    pub const fn product_name(&self) -> &'static str {
        PRODUCT_NAME
    }
}

impl DesktopHost for WindowsPlatformStub {
    fn backend_name(&self) -> &'static str {
        "windows-stub"
    }

    fn register_box_surface(&mut self, _box_id: BoxId) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_stub_formats_pipe_and_registers_box() {
        let mut host = WindowsPlatformStub;
        assert_eq!(host.backend_name(), "windows-stub");
        assert_eq!(host.product_name(), "deskr");
        assert_eq!(
            host.pipe_endpoint("S-1-5-21-1"),
            r"\\.\pipe\deskr-S-1-5-21-1-v1"
        );
        assert!(host.register_box_surface(BoxId(7)).is_ok());
    }
}
