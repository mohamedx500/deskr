//! Zero-dependency rotating `tracing::Subscriber` with live level reload and PII scrubbing.

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use deskr_core::config::{LogLevel, LoggingConfig};
use deskr_core::sanitize_pii;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Shared handle allowing live log-level updates when `ConfigHotReload` updates `[logging]`.
#[derive(Clone)]
pub struct LogLevelHandle {
    min_level: Arc<AtomicU8>,
}

impl LogLevelHandle {
    /// Updates the active minimum log severity immediately without restarting `--host`.
    pub fn set_level(&self, level: LogLevel) {
        self.min_level.store(level_to_u8(level), Ordering::Relaxed);
    }

    /// Returns the currently active minimum [`LogLevel`].
    #[must_use]
    pub fn level(&self) -> LogLevel {
        match self.min_level.load(Ordering::Relaxed) {
            2 => LogLevel::Debug,
            1 => LogLevel::Info,
            _ => LogLevel::Warn,
        }
    }
}

struct LogWriterState {
    dir: PathBuf,
    max_files: usize,
    max_bytes: u64,
    current_bytes: u64,
    file: Option<File>,
}

/// Zero-dependency rotating file `tracing::Subscriber` honoring `LoggingConfig` and PII scrubbing.
pub struct RotatingFileSubscriber {
    min_level: Arc<AtomicU8>,
    writer: Mutex<LogWriterState>,
    next_span_id: AtomicU64,
    user_profile: Option<String>,
    username: Option<String>,
    local_app_data: Option<String>,
}

impl RotatingFileSubscriber {
    /// Creates a rotating subscriber writing `deskr.log` inside `logs_dir`.
    #[must_use]
    pub fn new(logs_dir: PathBuf, cfg: &LoggingConfig) -> Self {
        let min_level = Arc::new(AtomicU8::new(level_to_u8(cfg.level)));
        let _ = fs::create_dir_all(&logs_dir);
        let log_path = logs_dir.join("deskr.log");
        let existing_len = fs::metadata(&log_path).map_or(0, |m| m.len());
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .ok();
        Self {
            min_level,
            writer: Mutex::new(LogWriterState {
                dir: logs_dir,
                max_files: cfg.max_log_files.clamp(1, 32),
                max_bytes: cfg.max_log_bytes.max(1024),
                current_bytes: existing_len,
                file,
            }),
            next_span_id: AtomicU64::new(1),
            user_profile: std::env::var("USERPROFILE").ok(),
            username: std::env::var("USERNAME").ok(),
            local_app_data: std::env::var("LOCALAPPDATA").ok(),
        }
    }

    /// Returns a live handle for updating the log threshold on config hot-reload.
    #[must_use]
    pub fn level_handle(&self) -> LogLevelHandle {
        LogLevelHandle {
            min_level: Arc::clone(&self.min_level),
        }
    }

    /// Writes a formatted sanitized line directly (used by unit tests and panic hook coordination).
    pub fn write_sanitized_line(&self, line: &str) {
        let clean = sanitize_pii(
            line,
            self.user_profile.as_deref(),
            self.username.as_deref(),
            self.local_app_data.as_deref(),
        );
        if let Ok(mut st) = self.writer.lock() {
            write_line_rotating(&mut st, &clean);
        }
    }
}

impl Subscriber for RotatingFileSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let min = self.min_level.load(Ordering::Relaxed);
        tracing_level_rank(*metadata.level()) <= min
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(self.next_span_id.fetch_add(1, Ordering::Relaxed))
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        if !self.enabled(meta) {
            return;
        }
        let mut visitor = FieldFormatter::default();
        event.record(&mut visitor);
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let line = format!(
            "[{secs}] {} {}: {}",
            meta.level(),
            meta.target(),
            visitor.buf
        );
        self.write_sanitized_line(&line);
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

#[derive(Default)]
struct FieldFormatter {
    buf: String,
}

impl Visit for FieldFormatter {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if !self.buf.is_empty() {
            self.buf.push(' ');
        }
        if field.name() == "message" {
            let _ = write!(self.buf, "{value:?}");
        } else {
            let _ = write!(self.buf, "{}={value:?}", field.name());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if !self.buf.is_empty() {
            self.buf.push(' ');
        }
        if field.name() == "message" {
            self.buf.push_str(value);
        } else {
            let _ = write!(self.buf, "{}={value}", field.name());
        }
    }
}

fn write_line_rotating(st: &mut LogWriterState, line: &str) {
    let payload_len = line.len() as u64 + 1;
    if st.current_bytes + payload_len > st.max_bytes {
        rotate_logs(st);
    }
    if st.file.is_none() {
        let path = st.dir.join("deskr.log");
        st.file = OpenOptions::new().create(true).append(true).open(path).ok();
    }
    if let Some(ref mut f) = st.file
        && writeln!(f, "{line}").is_ok()
    {
        st.current_bytes = st.current_bytes.saturating_add(payload_len);
    }
}

fn rotate_logs(st: &mut LogWriterState) {
    st.file = None;
    st.current_bytes = 0;
    let max_idx = st.max_files.saturating_sub(1);
    if max_idx == 0 {
        let _ = fs::remove_file(st.dir.join("deskr.log"));
    } else {
        let oldest = st.dir.join(format!("deskr.log.{max_idx}"));
        let _ = fs::remove_file(oldest);
        for idx in (1..max_idx).rev() {
            let src = st.dir.join(format!("deskr.log.{idx}"));
            let dst = st.dir.join(format!("deskr.log.{}", idx + 1));
            if src.exists() {
                let _ = fs::rename(src, dst);
            }
        }
        let primary = st.dir.join("deskr.log");
        if primary.exists() {
            let _ = fs::rename(&primary, st.dir.join("deskr.log.1"));
        }
    }
    st.file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(st.dir.join("deskr.log"))
        .ok();
}

/// Reads up to `max_lines` recent `WARN`/`ERROR` lines from `deskr.log` for diagnostics.
#[must_use]
pub fn read_recent_warn_error_lines(logs_dir: &Path, max_lines: usize) -> Vec<String> {
    let Ok(content) = fs::read_to_string(logs_dir.join("deskr.log")) else {
        return Vec::new();
    };
    let mut matches: Vec<String> = content
        .lines()
        .filter(|line| line.contains("WARN") || line.contains("ERROR"))
        .map(str::to_owned)
        .collect();
    if matches.len() > max_lines {
        let drain_end = matches.len() - max_lines;
        matches.drain(0..drain_end);
    }
    matches
}

const fn level_to_u8(level: LogLevel) -> u8 {
    match level {
        LogLevel::Warn => 0,
        LogLevel::Info => 1,
        LogLevel::Debug => 2,
    }
}

const fn tracing_level_rank(level: Level) -> u8 {
    match level {
        Level::ERROR | Level::WARN => 0,
        Level::INFO => 1,
        Level::DEBUG | Level::TRACE => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static LOG_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_logs_dir(label: &str) -> PathBuf {
        let seq = LOG_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "deskr_log_test_{label}_{}_{seq}",
            std::process::id()
        ))
    }

    #[test]
    fn rotates_within_max_files_and_supports_live_level_reload() {
        struct TempDirGuard(PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let guard = TempDirGuard(temp_logs_dir("rot"));
        let dir = &guard.0;
        let cfg = LoggingConfig {
            level: LogLevel::Warn,
            max_log_files: 3,
            max_log_bytes: 1024,
        };
        let sub = RotatingFileSubscriber::new(dir.clone(), &cfg);
        let handle = sub.level_handle();
        assert_eq!(handle.level(), LogLevel::Warn);
        assert!(sub.enabled(&tracing::Metadata::new(
            "t",
            "deskr",
            Level::WARN,
            None,
            None,
            None,
            tracing::field::FieldSet::new(&[], tracing::callsite::Identifier(&CALLSITE_DUMMY)),
            tracing::metadata::Kind::EVENT,
        )));

        handle.set_level(LogLevel::Debug);
        assert_eq!(handle.level(), LogLevel::Debug);

        for i in 0..45 {
            sub.write_sanitized_line(&format!(
                "[{i:02}] WARN sample message padding to exceed 1024 bytes rotation threshold cleanly"
            ));
        }

        assert!(dir.join("deskr.log").is_file());
        assert!(dir.join("deskr.log.1").is_file());
        assert!(dir.join("deskr.log.2").is_file());
        assert!(!dir.join("deskr.log.3").exists());
        assert!(!read_recent_warn_error_lines(dir, 5).is_empty());
    }

    struct DummyCallsite;
    impl tracing::Callsite for DummyCallsite {
        fn set_interest(&self, _: tracing::subscriber::Interest) {}
        fn metadata(&self) -> &Metadata<'_> {
            static META: Metadata<'static> = Metadata::new(
                "t",
                "deskr",
                Level::WARN,
                None,
                None,
                None,
                tracing::field::FieldSet::new(&[], tracing::callsite::Identifier(&CALLSITE_DUMMY)),
                tracing::metadata::Kind::EVENT,
            );
            &META
        }
    }
    static CALLSITE_DUMMY: DummyCallsite = DummyCallsite;
}
