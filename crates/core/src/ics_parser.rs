//! Memory-safe RFC 5545 `.ics` (`VCALENDAR` / `VEVENT`) agenda parser and fuzz entrypoint (`M3`).

use serde::{Deserialize, Serialize};

use crate::config_reload::val_err;
use crate::error::CoreError;

/// Maximum `.ics` file size accepted by [`parse_ics_events`] (`512 KiB`).
pub const MAX_ICS_BYTES: usize = 512 * 1024;
/// Maximum number of `VEVENT` records retained from a single `.ics` import.
pub const MAX_ICS_EVENTS: usize = 256;

/// Validated calendar event extracted from an RFC 5545 `.ics` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarEvent {
    /// Unescaped event summary/title (`1..=120` chars).
    pub summary: String,
    /// Packed `YYYYMMDD` integer (e.g., `20261129`).
    pub date_ymd: u32,
    /// Optional start `(hour, minute)` (`None` for all-day `VALUE=DATE` events).
    pub start_hm: Option<(u8, u8)>,
    /// Optional unescaped location (`<= 80` chars).
    pub location: Option<String>,
}

impl CalendarEvent {
    /// Formats a compact human-readable agenda timestamp (e.g., `"2026-11-29 14:30"` or `"2026-11-29"`).
    #[must_use]
    pub fn display_when(&self) -> String {
        let y = self.date_ymd / 10_000;
        let m = (self.date_ymd / 100) % 100;
        let d = self.date_ymd % 100;
        match self.start_hm {
            Some((hh, mm)) => format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}"),
            None => format!("{y:04}-{m:02}-{d:02}"),
        }
    }
}

/// Parses and validates `VEVENT` entries from RFC 5545 `.ics` text (`<= 512 KiB`), sorted chronologically.
pub fn parse_ics_events(raw: &str) -> Result<Vec<CalendarEvent>, CoreError> {
    if raw.len() > MAX_ICS_BYTES {
        return Err(val_err("ics", "input exceeds 512 KiB limit"));
    }
    let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    let lines = unfold_ics_lines(clean);
    if !lines
        .iter()
        .any(|l| l.trim().eq_ignore_ascii_case("BEGIN:VCALENDAR"))
    {
        return Err(val_err("ics", "missing BEGIN:VCALENDAR header"));
    }

    let mut events = Vec::new();
    let mut in_event = false;
    let mut summary: Option<String> = None;
    let mut dtstart: Option<(u32, Option<(u8, u8)>)> = None;
    let mut location: Option<String> = None;

    for line in &lines {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("BEGIN:VEVENT") {
            in_event = true;
            summary = None;
            dtstart = None;
            location = None;
            continue;
        }
        if trimmed.eq_ignore_ascii_case("END:VEVENT") {
            if in_event && let Some((date_ymd, start_hm)) = dtstart.take() {
                let title = summary
                    .take()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Untitled Event".to_owned());
                if events.len() < MAX_ICS_EVENTS {
                    events.push(CalendarEvent {
                        summary: truncate_chars(&title, 120),
                        date_ymd,
                        start_hm,
                        location: location.take().map(|l| truncate_chars(&l, 80)),
                    });
                }
            }
            in_event = false;
            continue;
        }
        if in_event {
            parse_vevent_property(trimmed, &mut summary, &mut dtstart, &mut location);
        }
    }

    events.sort_by_key(|e| (e.date_ymd, e.start_hm.unwrap_or((0, 0))));
    Ok(events)
}

fn unfold_ics_lines(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw_line in raw.lines().take(16_384) {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t'))
            && let Some(prev) = out.last_mut()
            && prev.len() + rest.len() <= 2048
        {
            prev.push_str(rest);
            continue;
        }
        out.push(truncate_chars(line, 2048));
    }
    out
}

fn parse_vevent_property(
    line: &str,
    summary: &mut Option<String>,
    dtstart: &mut Option<(u32, Option<(u8, u8)>)>,
    location: &mut Option<String>,
) {
    let Some((prop_part, val_part)) = line.split_once(':') else {
        return;
    };
    let prop_name = prop_part.split(';').next().unwrap_or(prop_part).trim();
    if prop_name.eq_ignore_ascii_case("SUMMARY") {
        *summary = Some(unescape_ics_text(val_part.trim()));
    } else if prop_name.eq_ignore_ascii_case("DTSTART") {
        if let Some(parsed) = parse_ics_datetime(val_part.trim()) {
            *dtstart = Some(parsed);
        }
    } else if prop_name.eq_ignore_ascii_case("LOCATION") {
        let loc = unescape_ics_text(val_part.trim());
        if !loc.is_empty() {
            *location = Some(loc);
        }
    }
}

fn parse_ics_datetime(raw: &str) -> Option<(u32, Option<(u8, u8)>)> {
    if raw.len() < 8 || !raw.as_bytes()[..8].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let y: u32 = raw[0..4].parse().ok()?;
    let m: u32 = raw[4..6].parse().ok()?;
    let d: u32 = raw[6..8].parse().ok()?;
    if !(1970..=2100).contains(&y) || !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
        return None;
    }
    let ymd = y * 10_000 + m * 100 + d;
    let Some(after_date) = raw.get(8..) else {
        return Some((ymd, None));
    };
    if after_date.is_empty() {
        return Some((ymd, None));
    }
    let time_str = after_date
        .strip_prefix('T')
        .or_else(|| after_date.strip_prefix('t'))?;
    if time_str.len() < 4 || !time_str.as_bytes()[..4].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let hh: u8 = time_str[0..2].parse().ok()?;
    let mm: u8 = time_str[2..4].parse().ok()?;
    if hh > 23 || mm > 59 {
        return None;
    }
    Some((ymd, Some((hh, mm))))
}

const fn days_in_month(year: u32, month: u32) -> u32 {
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

fn unescape_ics_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(esc) => out.push(esc),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_owned()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// Panic-free fuzz entrypoint for RFC 5545 `.ics` parsing (`M3`).
pub fn fuzz_parse_ics(raw: &[u8]) {
    if raw.len() <= MAX_ICS_BYTES
        && let Ok(text) = std::str::from_utf8(raw)
    {
        let _ = parse_ics_events(text);
    }
}

/// Civil Gregorian date (`year`, `month 1..=12`, `day 1..=31`, `weekday 0=Sun..=6=Sat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CivilDate {
    /// Full Gregorian year (e.g. `2026`).
    pub year: i32,
    /// Month (`1..=12`).
    pub month: u8,
    /// Day of month (`1..=31`).
    pub day: u8,
    /// Day of week (`0 = Sunday .. 6 = Saturday`).
    pub weekday: u8,
}

impl CivilDate {
    /// Converts Unix epoch seconds to UTC civil date using Hinnant's exact algorithm.
    #[must_use]
    pub const fn from_unix_secs(unix_secs: u64) -> Self {
        let days = (unix_secs / 86_400) as i64;
        let weekday = ((days + 4).rem_euclid(7)) as u8;
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u32;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = (yoe as i64) + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
        Self {
            year,
            month: m as u8,
            day: d as u8,
            weekday,
        }
    }

    /// Formats `YYYYMMDD` integer key for chronological `.ics` comparison.
    #[must_use]
    pub fn ymd_key(self) -> u32 {
        (self.year.max(0) as u32) * 10_000 + u32::from(self.month) * 100 + u32::from(self.day)
    }
}
