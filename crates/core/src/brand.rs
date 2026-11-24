//! Centralized product branding and IPC naming constants.

/// Canonical product identifier used in paths, IPC pipes, and CLI metadata.
pub const PRODUCT_NAME: &str = "deskr";

/// Human-facing product display name.
pub const PRODUCT_DISPLAY_NAME: &str = "deskr";

/// File extension for exported theme bundles.
pub const THEME_EXTENSION: &str = "deskrtheme";

/// File extension for packaged extension bundles.
pub const EXT_EXTENSION: &str = "deskrext";

/// Windows named-pipe prefix before the user SID and protocol version.
pub const PIPE_PREFIX: &str = r"\\.\pipe\";

/// Builds the per-user versioned named-pipe path for the given user SID.
#[must_use]
pub fn pipe_name(sid: &str, protocol_version: u32) -> String {
    format!("{PIPE_PREFIX}{PRODUCT_NAME}-{sid}-v{protocol_version}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_name_uses_central_product_name() {
        let pipe = pipe_name("S-1-5-21-1000", 1);
        assert_eq!(pipe, r"\\.\pipe\deskr-S-1-5-21-1000-v1");
        assert!(pipe.contains(PRODUCT_NAME));
    }
}
