//! Hot-reload tracker for `motion.toml`, keeping the last valid [`MotionConfig`] on error.

use crate::config_reload::fnv1a_64;
use crate::error::CoreError;
use crate::motion::MotionConfig;

/// Hot-reload state keeping the last valid [`MotionConfig`] when `motion.toml` is edited.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionHotReload {
    /// Active validated motion configuration.
    pub current: MotionConfig,
    /// 64-bit FNV-1a hash of the last applied bytes.
    pub last_hash: u64,
    /// Most recent validation or parse error message, cleared on successful reload.
    pub last_error: Option<String>,
}

impl MotionHotReload {
    /// Initializes hot-reload tracking from an active motion configuration.
    #[must_use]
    pub fn new(current: MotionConfig, raw_bytes: &[u8]) -> Self {
        Self {
            current,
            last_hash: fnv1a_64(raw_bytes),
            last_error: None,
        }
    }

    /// Attempts to parse and apply `bytes`, returning `Ok(true)` if changed and valid.
    pub fn try_reload_bytes(&mut self, bytes: &[u8]) -> Result<bool, CoreError> {
        let hash = fnv1a_64(bytes);
        if hash == self.last_hash {
            self.last_error = None;
            return Ok(false);
        }
        let text = match std::str::from_utf8(bytes) {
            Ok(s) => s,
            Err(err) => {
                let msg = format!("motion.toml is not valid UTF-8: {err}");
                self.last_error = Some(msg.clone());
                return Err(CoreError::Serialization(msg));
            }
        };
        match MotionConfig::parse_and_validate(text) {
            Ok(next) => {
                let changed = next != self.current;
                self.current = next;
                self.last_hash = hash;
                self.last_error = None;
                Ok(changed)
            }
            Err(err) => {
                self.last_error = Some(err.to_string());
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_hot_reload_keeps_last_valid_on_bad_toml() {
        let mut reload = MotionHotReload::new(MotionConfig::default(), b"");
        let valid = b"schema_version = 1\ntransition_ms = 220\n";
        assert!(reload.try_reload_bytes(valid).expect("valid reload"));
        assert_eq!(reload.current.transition_ms, 220);
        assert!(!reload.try_reload_bytes(valid).expect("same hash no-op"));

        let invalid = b"schema_version = 1\ntransition_ms = 999\n";
        assert!(reload.try_reload_bytes(invalid).is_err());
        assert_eq!(reload.current.transition_ms, 220);
        assert!(reload.last_error.is_some());
    }
}
