//! Declarative widget manifests, layout nodes, and data-binding schemas (`M3`, `prompt.md` §5.3).

use serde::{Deserialize, Serialize};

use crate::config_reload::val_err;
use crate::error::CoreError;
use crate::widgets::WidgetKind;

/// Schema version for declarative widget manifests.
pub const WIDGET_MANIFEST_SCHEMA_VERSION: u32 = 1;
/// Hard byte cap for `widget.toml` manifest parsing (`64 KiB`).
pub const MAX_WIDGET_MANIFEST_BYTES: usize = 64 * 1024;

/// Shared demand/event-driven data provider binding declared by a widget (`prompt.md` §5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetBindingSource {
    /// Local wall-clock minute boundary (`0.017` wakeups/s).
    WallClockMinute,
    /// Opt-in local wall-clock second tick (`1.0` wakeup/s only when `show_seconds = true`).
    WallClockSecond,
    /// Imported local `.ics` calendar agenda events.
    CalendarAgenda,
    /// Persistent desktop note text.
    NoteText,
    /// Active Pomodoro countdown state (`0` wakeups when paused, `1` Hz while running).
    PomodoroCountdown,
}

/// Declarative visual layout block rendered by the single-process `D2dRenderer` (`prompt.md` §5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetLayoutNode {
    /// Card header bar with title and pin indicator.
    Header,
    /// Primary digital time and date readout.
    ClockReadout,
    /// Vector analog dial with hour/minute hands.
    AnalogDial,
    /// World clock offset rows.
    WorldClockList,
    /// Calendar day/weekday/month badge.
    CalendarHeader,
    /// Chronological `.ics` agenda rows.
    AgendaList,
    /// Multi-line sticky note body.
    NoteBody,
    /// Circular Pomodoro progress arc and remaining timer.
    PomodoroArc,
    /// Interactive control strip (`Start/Pause`, `Reset`, `Import .ics`, etc.).
    ActionRow,
}

/// Declarative `widget.toml` manifest describing a built-in core widget (`M3`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetManifest {
    /// Schema version (`1`).
    pub schema_version: u32,
    /// Stable ASCII identifier (`"deskr.clock"`, `"deskr.calendar"`, `"deskr.notes"`, `"deskr.pomodoro"`).
    pub id: String,
    /// Built-in v1.0 core widget kind.
    pub kind: WidgetKind,
    /// Human-readable title.
    pub name: String,
    /// Default width in DIPs (`140.0..=640.0`).
    pub default_width_dip: f32,
    /// Default height in DIPs (`96.0..=640.0`).
    pub default_height_dip: f32,
    /// Ref-counted data providers bound by this widget.
    pub bindings: Vec<WidgetBindingSource>,
    /// Ordered declarative layout tree nodes.
    pub layout: Vec<WidgetLayoutNode>,
}

impl WidgetManifest {
    /// Parses and validates a declarative `widget.toml` string (`<= 64 KiB`).
    pub fn parse_and_validate(raw: &str) -> Result<Self, CoreError> {
        if raw.len() > MAX_WIDGET_MANIFEST_BYTES {
            return Err(val_err("widget_manifest", "exceeds 64 KiB limit"));
        }
        let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
        let parsed: Self = toml::from_str(clean)
            .map_err(|e| CoreError::Serialization(format!("invalid widget manifest: {e}")))?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Enforces schema version, slug safety, dimensions, and non-empty declarative layout.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.schema_version != WIDGET_MANIFEST_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedSchemaVersion {
                kind: "widget_manifest",
                found: self.schema_version,
                expected: WIDGET_MANIFEST_SCHEMA_VERSION,
            });
        }
        if self.id.trim().is_empty()
            || self.id.len() > 64
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
            || self.name.trim().is_empty()
        {
            return Err(val_err("widget_manifest", "invalid id or empty name"));
        }
        if !self.default_width_dip.is_finite()
            || !self.default_height_dip.is_finite()
            || !(140.0..=640.0).contains(&self.default_width_dip)
            || !(96.0..=640.0).contains(&self.default_height_dip)
        {
            return Err(val_err(
                "widget_manifest",
                "default dimensions out of range",
            ));
        }
        if self.layout.is_empty() || self.layout.len() > 16 || self.bindings.len() > 8 {
            return Err(val_err(
                "widget_manifest",
                "layout or bindings out of bounds",
            ));
        }
        Ok(())
    }

    /// Serializes this manifest to pretty TOML.
    pub fn to_toml_string(&self) -> Result<String, CoreError> {
        self.validate()?;
        toml::to_string_pretty(self)
            .map_err(|e| CoreError::Serialization(format!("widget manifest encode: {e}")))
    }
}

fn manifest_entry(
    id: &str,
    kind: WidgetKind,
    name: &str,
    height: f32,
    bindings: &[WidgetBindingSource],
    layout: &[WidgetLayoutNode],
) -> WidgetManifest {
    WidgetManifest {
        schema_version: WIDGET_MANIFEST_SCHEMA_VERSION,
        id: id.to_owned(),
        kind,
        name: name.to_owned(),
        default_width_dip: 260.0,
        default_height_dip: height,
        bindings: bindings.to_vec(),
        layout: layout.to_vec(),
    }
}

/// Returns the 4 canonical built-in v1.0 widget manifests (`Clock`, `DateCalendar`, `Notes`, `Pomodoro`).
#[must_use]
pub fn builtin_widget_manifests() -> [WidgetManifest; 4] {
    use WidgetBindingSource as B;
    use WidgetLayoutNode as L;
    [
        manifest_entry(
            "deskr.clock",
            WidgetKind::Clock,
            "Clock",
            176.0,
            &[B::WallClockMinute],
            &[L::Header, L::ClockReadout, L::AnalogDial, L::WorldClockList],
        ),
        manifest_entry(
            "deskr.calendar",
            WidgetKind::DateCalendar,
            "Date and Calendar",
            196.0,
            &[B::WallClockMinute, B::CalendarAgenda],
            &[L::Header, L::CalendarHeader, L::AgendaList, L::ActionRow],
        ),
        manifest_entry(
            "deskr.notes",
            WidgetKind::Notes,
            "Notes",
            196.0,
            &[B::NoteText],
            &[L::Header, L::NoteBody, L::ActionRow],
        ),
        manifest_entry(
            "deskr.pomodoro",
            WidgetKind::Pomodoro,
            "Pomodoro Timer",
            196.0,
            &[B::PomodoroCountdown],
            &[L::Header, L::PomodoroArc, L::ActionRow],
        ),
    ]
}

/// Panic-free fuzz entrypoint for declarative `widget.toml` manifest parsing (`M3`).
pub fn fuzz_parse_widget_manifest(raw: &[u8]) {
    if raw.len() <= MAX_WIDGET_MANIFEST_BYTES
        && let Ok(text) = std::str::from_utf8(raw)
    {
        let _ = WidgetManifest::parse_and_validate(text);
    }
}
