//! Core widget models, 4 v1.0 widget settings, numeral/offset helpers, and `[widgets]` config (`M3`).

use serde::{Deserialize, Serialize};

use crate::appearance::{MAX_BOX_OPACITY, MIN_BOX_OPACITY};
use crate::config_reload::val_err;
use crate::error::CoreError;
use crate::ics_parser::CalendarEvent;
use crate::layout::{BoxPlacement, RectDip};
use crate::wallpaper::LocalWallTime;

/// Maximum configured widget instances (`M3`).
pub const MAX_WIDGET_INSTANCES: usize = 32;
/// Maximum world clock entries inside a Clock widget.
pub const MAX_WORLD_CLOCKS: usize = 6;
/// Maximum byte length of a Notes widget body (`16 KiB`).
pub const MAX_NOTE_BODY_BYTES: usize = 16 * 1024;

/// Stable identifier of a desktop widget instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct WidgetId(pub u64);

/// Strictly the 4 approved v1.0 built-in widget types (`docs/PLAN.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    /// Digital, analog skins, and world clocks (minute-boundary redraw unless seconds shown).
    Clock,
    /// Current date and upcoming `.ics` calendar agenda.
    DateCalendar,
    /// Persistent desktop sticky note card.
    Notes,
    /// Focus / short-break Pomodoro countdown timer.
    Pomodoro,
}

impl WidgetKind {
    /// Canonical list of all 4 v1.0 core widget kinds.
    pub const ALL: [Self; 4] = [Self::Clock, Self::DateCalendar, Self::Notes, Self::Pomodoro];

    /// Default logical surface size `(width_dip, height_dip)`.
    #[must_use]
    pub const fn default_size_dip(self) -> (f32, f32) {
        match self {
            Self::Clock => (260.0, 176.0),
            Self::DateCalendar => (260.0, 196.0),
            Self::Notes => (260.0, 196.0),
            Self::Pomodoro => (260.0, 196.0),
        }
    }
}

/// Visual skin for [`WidgetKind::Clock`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ClockSkin {
    /// Crisp large digital typography + world clock list.
    #[default]
    Digital,
    /// Clean minimal analog dial with hour and minute hands.
    AnalogMinimal,
    /// Classic analog dial with 12 hour tick marks and accent sweep.
    AnalogClassic,
}

/// Additional timezone row displayed inside a Clock widget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldClockEntry {
    /// City or zone label (`1..=48` chars).
    pub label: String,
    /// Fixed UTC offset in minutes (`-720..=840`, e.g., `+120` Cairo, `0` UTC, `-300` NYC).
    pub utc_offset_mins: i16,
}

/// Settings for [`WidgetKind::Clock`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClockWidgetSettings {
    /// Active clock face skin.
    pub skin: ClockSkin,
    /// Use 24-hour (`true`) vs 12-hour (`false`) formatting.
    pub use_24h: bool,
    /// Show seconds (`false` by default so redraws occur strictly on minute boundaries).
    pub show_seconds: bool,
    /// Render Eastern Arabic-Indic digits (`٠-٩`) regardless of UI locale.
    pub arabic_indic_digits: bool,
    /// Configured world clock entries.
    pub world_clocks: Vec<WorldClockEntry>,
}

impl Default for ClockWidgetSettings {
    fn default() -> Self {
        Self {
            skin: ClockSkin::Digital,
            use_24h: true,
            show_seconds: false,
            arabic_indic_digits: false,
            world_clocks: vec![
                WorldClockEntry {
                    label: "UTC".to_owned(),
                    utc_offset_mins: 0,
                },
                WorldClockEntry {
                    label: "Riyadh".to_owned(),
                    utc_offset_mins: 180,
                },
            ],
        }
    }
}

/// Settings for [`WidgetKind::DateCalendar`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CalendarWidgetSettings {
    /// Optional source `.ics` file path last imported by the user.
    pub ics_source_path: Option<String>,
    /// Cached parsed upcoming agenda events (`<= 64` retained in config).
    pub agenda_events: Vec<CalendarEvent>,
}

/// Settings for [`WidgetKind::Notes`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotesWidgetSettings {
    /// Card heading (`1..=64` chars).
    pub title: String,
    /// Multi-line plain text content (`<= 16 KiB`).
    pub body: String,
}

impl Default for NotesWidgetSettings {
    fn default() -> Self {
        Self {
            title: "Quick Notes".to_owned(),
            body: "- Review inbox items\n- Prepare release checklist".to_owned(),
        }
    }
}

/// Active interval phase for [`WidgetKind::Pomodoro`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PomodoroPhase {
    /// Deep-work focus interval.
    #[default]
    Focus,
    /// Rest break interval.
    ShortBreak,
}

/// Settings and persisted state for [`WidgetKind::Pomodoro`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PomodoroWidgetSettings {
    /// Focus duration in minutes (`1..=180`).
    pub focus_mins: u16,
    /// Break duration in minutes (`1..=60`).
    pub break_mins: u16,
    /// Active phase (`Focus` or `ShortBreak`).
    pub phase: PomodoroPhase,
    /// Remaining seconds in the current phase.
    pub remaining_secs: u32,
    /// Completed focus sessions counter.
    pub completed_sessions: u32,
}

impl Default for PomodoroWidgetSettings {
    fn default() -> Self {
        Self {
            focus_mins: 25,
            break_mins: 5,
            phase: PomodoroPhase::Focus,
            remaining_secs: 25 * 60,
            completed_sessions: 0,
        }
    }
}

/// Single configured widget surface instance in `[widgets]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetInstance {
    /// Unique stable widget identifier.
    pub id: WidgetId,
    /// One of the 4 core widget types.
    pub kind: WidgetKind,
    /// Whether this individual widget is visible on the desktop.
    pub enabled: bool,
    /// Whether desktop drag-repositioning is locked.
    pub pinned: bool,
    /// Surface backdrop opacity (`0.05..=1.0`).
    pub opacity: f32,
    /// Monitor-relative DIP placement.
    pub placement: BoxPlacement,
    /// Clock-specific settings.
    #[serde(default)]
    pub clock: ClockWidgetSettings,
    /// Date/Calendar-specific settings.
    #[serde(default)]
    pub calendar: CalendarWidgetSettings,
    /// Notes-specific settings.
    #[serde(default)]
    pub notes: NotesWidgetSettings,
    /// Pomodoro-specific settings.
    #[serde(default)]
    pub pomodoro: PomodoroWidgetSettings,
}

impl WidgetInstance {
    /// Creates a new default widget of `kind` at `(x_dip, y_dip)` on `monitor_id`.
    #[must_use]
    pub fn new_default(
        id: WidgetId,
        kind: WidgetKind,
        monitor_id: &str,
        x_dip: f32,
        y_dip: f32,
    ) -> Self {
        let (width_dip, height_dip) = kind.default_size_dip();
        Self {
            id,
            kind,
            enabled: true,
            pinned: false,
            opacity: 0.86,
            placement: BoxPlacement {
                monitor_id: monitor_id.to_owned(),
                rect_dip: RectDip {
                    x: x_dip,
                    y: y_dip,
                    width: width_dip,
                    height: height_dip,
                },
                ..BoxPlacement::default()
            },
            clock: ClockWidgetSettings::default(),
            calendar: CalendarWidgetSettings::default(),
            notes: NotesWidgetSettings::default(),
            pomodoro: PomodoroWidgetSettings::default(),
        }
    }

    /// Validates bounds for opacity, dimensions, world clocks, notes size, and Pomodoro intervals.
    pub fn validate(&self) -> Result<(), CoreError> {
        if !self.opacity.is_finite() || !(MIN_BOX_OPACITY..=MAX_BOX_OPACITY).contains(&self.opacity)
        {
            return Err(val_err("widgets.opacity", "must be in 0.05..=1.0"));
        }
        if !self.placement.rect_dip.width.is_finite()
            || !self.placement.rect_dip.height.is_finite()
            || self.placement.rect_dip.width < 140.0
            || self.placement.rect_dip.height < 96.0
        {
            return Err(val_err("widgets.placement", "widget size below 140x96 DIP"));
        }
        if self.clock.world_clocks.len() > MAX_WORLD_CLOCKS
            || self.clock.world_clocks.iter().any(|w| {
                w.label.trim().is_empty()
                    || w.label.len() > 48
                    || !(-720..=840).contains(&w.utc_offset_mins)
            })
        {
            return Err(val_err(
                "widgets.clock.world_clocks",
                "invalid world clock entry",
            ));
        }
        if self.notes.title.trim().is_empty()
            || self.notes.title.len() > 64
            || self.notes.body.len() > MAX_NOTE_BODY_BYTES
        {
            return Err(val_err("widgets.notes", "note title or body out of bounds"));
        }
        if !(1..=180).contains(&self.pomodoro.focus_mins)
            || !(1..=60).contains(&self.pomodoro.break_mins)
        {
            return Err(val_err("widgets.pomodoro", "durations out of bounds"));
        }
        Ok(())
    }
}

/// `[widgets]` section inside `config.toml` (`M3`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WidgetsConfig {
    /// Master switch (`false` by default -> `0` windows, `0` providers, `0` wakeups).
    pub enabled: bool,
    /// Configured widget instances.
    pub instances: Vec<WidgetInstance>,
}

impl WidgetsConfig {
    /// Validates widget instance count, unique IDs, and per-widget settings.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.instances.len() > MAX_WIDGET_INSTANCES {
            return Err(val_err("widgets.instances", "exceeds 32 widget instances"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for inst in &self.instances {
            if !seen.insert(inst.id) {
                return Err(val_err("widgets.instances", "duplicate widget id"));
            }
            inst.validate()?;
        }
        Ok(())
    }

    /// Appends a new widget of `kind` with a fresh `WidgetId`, enabling `[widgets]` if empty.
    pub fn add_widget(&mut self, kind: WidgetKind, monitor_id: &str) -> WidgetId {
        let next_id = WidgetId(
            self.instances
                .iter()
                .map(|w| w.id.0)
                .max()
                .unwrap_or(0)
                .saturating_add(1),
        );
        let idx = self.instances.len() as f32;
        let x = 64.0 + (idx % 2.0) * 276.0;
        let y = 64.0 + (idx / 2.0).floor() * 212.0;
        self.instances
            .push(WidgetInstance::new_default(next_id, kind, monitor_id, x, y));
        self.enabled = true;
        next_id
    }

    /// Seeds all 4 v1.0 core widgets (`Clock`, `DateCalendar`, `Notes`, `Pomodoro`) when empty.
    pub fn ensure_default_four(&mut self, monitor_id: &str) {
        if self.instances.is_empty() {
            for kind in WidgetKind::ALL {
                let _ = self.add_widget(kind, monitor_id);
            }
        }
        self.enabled = true;
    }
}

/// Converts ASCII digits `'0'..='9'` to Eastern Arabic-Indic `'٠'..='٩'` when `arabic_indic` is true.
#[must_use]
pub fn format_digits(input: &str, arabic_indic: bool) -> String {
    if !arabic_indic {
        return input.to_owned();
    }
    input
        .chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32(0x0660 + (c as u32 - '0' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// Computes `(hour, minute)` at `utc_offset_mins` from a UTC Unix timestamp in seconds.
#[must_use]
pub const fn world_clock_hm_from_unix(unix_secs: u64, utc_offset_mins: i16) -> LocalWallTime {
    let day_secs = 86_400i64;
    let shifted = (unix_secs % 86_400) as i64 + (utc_offset_mins as i64) * 60;
    let wrapped = ((shifted % day_secs) + day_secs) % day_secs;
    LocalWallTime {
        hour: (wrapped / 3600) as u8,
        minute: ((wrapped % 3600) / 60) as u8,
        second: (wrapped % 60) as u8,
    }
}

pub use crate::ics_parser::CivilDate;

#[cfg(test)]
#[path = "widgets_tests.rs"]
mod tests;
