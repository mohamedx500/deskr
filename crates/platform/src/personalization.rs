//! Platform trait for documented user-mode taskbar and desktop-icon personalization (`M2.4`).

use deskr_core::{PersonalizationConfig, PersonalizationSnapshot};

use crate::PlatformError;

/// Per-user OS personalization manager (`TaskbarAl`, `ABM_SETSTATE`, `EnableTransparency`, `IconSize`).
pub trait PersonalizationManager: Send {
    /// Captures the user's current personalization settings before `deskr` mutates any value.
    fn capture_snapshot(&self) -> Result<PersonalizationSnapshot, PlatformError>;

    /// Applies user-mode taskbar and desktop-icon tweaks defined in `cfg`.
    fn apply_personalization(&mut self, cfg: &PersonalizationConfig) -> Result<(), PlatformError>;

    /// Restores a previously captured [`PersonalizationSnapshot`].
    fn restore_snapshot(&mut self, snapshot: &PersonalizationSnapshot)
    -> Result<(), PlatformError>;
}
