//! Debounced persistence scheduler coalescing dirty writes to `<= 1` per `>= 10s` idle.

use std::time::Duration;

use deskr_core::DesktopDocument;
use deskr_core::config::MIN_PERSISTENCE_DEBOUNCE_SECS;

use crate::store::{RedbStore, StoreError};

/// Coalesces workspace mutations so automatic writes stay within `<= 1 per >= 10s`.
#[derive(Debug, Clone)]
pub struct DebouncedPersistence {
    min_interval: Duration,
    dirty: bool,
    last_flush_at: Option<Duration>,
    flush_count: u64,
}

impl Default for DebouncedPersistence {
    fn default() -> Self {
        Self::new(Duration::from_secs(MIN_PERSISTENCE_DEBOUNCE_SECS))
    }
}

impl DebouncedPersistence {
    /// Creates a scheduler enforcing at least `MIN_PERSISTENCE_DEBOUNCE_SECS` (`10 s`).
    #[must_use]
    pub fn new(requested_interval: Duration) -> Self {
        let floor = Duration::from_secs(MIN_PERSISTENCE_DEBOUNCE_SECS);
        Self {
            min_interval: requested_interval.max(floor),
            dirty: false,
            last_flush_at: None,
            flush_count: 0,
        }
    }

    /// Updates the configured debounce interval, clamped at `>= 10 s`.
    pub fn set_interval(&mut self, requested_interval: Duration) {
        let floor = Duration::from_secs(MIN_PERSISTENCE_DEBOUNCE_SECS);
        self.min_interval = requested_interval.max(floor);
    }

    /// Returns the active minimum interval between idle flushes.
    #[must_use]
    pub const fn min_interval(&self) -> Duration {
        self.min_interval
    }

    /// Returns `true` if unpersisted edits are pending.
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Returns total committed flushes recorded by this scheduler.
    #[must_use]
    pub const fn flush_count(&self) -> u64 {
        self.flush_count
    }

    /// Marks the document dirty at logical monotonic timestamp `now`.
    pub fn mark_dirty(&mut self, now: Duration) {
        if !self.dirty && self.last_flush_at.is_none() {
            self.last_flush_at = Some(now);
        }
        self.dirty = true;
    }

    /// Flushes only if dirty and `min_interval` has elapsed since the previous flush/start.
    pub fn poll_flush(
        &mut self,
        now: Duration,
        store: &RedbStore,
        doc: &DesktopDocument,
    ) -> Result<bool, StoreError> {
        if !self.dirty {
            return Ok(false);
        }
        if let Some(last) = self.last_flush_at
            && now.saturating_sub(last) < self.min_interval
        {
            return Ok(false);
        }
        self.flush_now(now, store, doc)?;
        Ok(true)
    }

    /// Immediately persists `doc` regardless of debounce window (for clean exit / snapshots).
    pub fn flush_now(
        &mut self,
        now: Duration,
        store: &RedbStore,
        doc: &DesktopDocument,
    ) -> Result<(), StoreError> {
        store.save_document(doc)?;
        self.dirty = false;
        self.last_flush_at = Some(now);
        self.flush_count = self.flush_count.saturating_add(1);
        Ok(())
    }
}
