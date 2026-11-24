#![forbid(unsafe_code)]
//! Extension runtime host and quota sandbox skeleton for `deskr`.

use deskr_core::brand::PRODUCT_NAME;
use deskr_platform::PlatformError;
use deskr_plugin_api::{ExtensionManifest, PluginApiError};
use thiserror::Error;

/// Errors raised when loading or executing sandboxed extensions.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PluginHostError {
    /// Extension manifest failed contract validation.
    #[error("manifest error: {0}")]
    Manifest(#[from] PluginApiError),
    /// Platform boundary error during extension setup.
    #[error("platform error: {0}")]
    Platform(#[from] PlatformError),
}

/// Manages validated, sandboxed extensions (runtime selected in Spike S5).
#[derive(Debug, Default)]
pub struct PluginHost {
    registered_ids: Vec<String>,
}

impl PluginHost {
    /// Validates and registers an extension manifest without launching a script VM yet.
    pub fn register(&mut self, manifest: &ExtensionManifest) -> Result<(), PluginHostError> {
        manifest.validate()?;
        self.registered_ids.push(manifest.id.clone());
        Ok(())
    }

    /// Returns the number of registered extensions.
    #[must_use]
    pub fn count(&self) -> usize {
        self.registered_ids.len()
    }

    /// Returns the host product identifier used for extension permission prompts.
    #[must_use]
    pub const fn host_product(&self) -> &'static str {
        PRODUCT_NAME
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_plugin_api::{ExtensionKind, PLUGIN_API_VERSION};

    #[test]
    fn plugin_host_validates_and_registers_extension() {
        let mut host = PluginHost::default();
        assert_eq!(host.host_product(), "deskr");
        let manifest = ExtensionManifest {
            id: "dev.deskr.clock".to_owned(),
            version: "0.1.0".to_owned(),
            api_version: PLUGIN_API_VERSION.to_owned(),
            kind: ExtensionKind::Widget,
        };
        assert!(host.register(&manifest).is_ok());
        assert_eq!(host.count(), 1);
    }
}
