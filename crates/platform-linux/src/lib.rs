#![forbid(unsafe_code)]
//! Compiling Linux stub backend for `deskr-platform` (post-v1.0 target).

use deskr_core::BoxId;
use deskr_platform::{DesktopHost, PlatformError};

/// Placeholder Linux desktop host stub returning `Unsupported` for runtime calls.
#[derive(Debug, Default)]
pub struct LinuxPlatformStub;

impl DesktopHost for LinuxPlatformStub {
    fn backend_name(&self) -> &'static str {
        "linux-stub"
    }

    fn register_box_surface(&mut self, _box_id: BoxId) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux desktop-layer surfaces are post-v1.0",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_stub_reports_unsupported() {
        let mut host = LinuxPlatformStub;
        assert_eq!(host.backend_name(), "linux-stub");
        assert!(matches!(
            host.register_box_surface(BoxId(1)),
            Err(PlatformError::Unsupported(_))
        ));
    }
}
