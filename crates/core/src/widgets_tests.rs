use crate::ics_parser::{fuzz_parse_ics, parse_ics_events};
use crate::widget_manifest::{
    WidgetManifest, builtin_widget_manifests, fuzz_parse_widget_manifest,
};
use crate::widgets::{
    CivilDate, ClockSkin, WidgetKind, WidgetsConfig, format_digits, world_clock_hm_from_unix,
};

#[test]
fn four_core_widgets_config_and_manifests_roundtrip_and_validate() {
    let mut cfg = WidgetsConfig::default();
    assert!(!cfg.enabled);
    cfg.ensure_default_four("MON-1");
    assert!(cfg.enabled);
    assert_eq!(cfg.instances.len(), 4);
    assert!(cfg.validate().is_ok());

    for m in builtin_widget_manifests() {
        let toml_s = m.to_toml_string().expect("encode manifest");
        let parsed = WidgetManifest::parse_and_validate(&toml_s).expect("parse manifest");
        assert_eq!(parsed, m);
        fuzz_parse_widget_manifest(toml_s.as_bytes());
    }

    let mut bad = cfg.clone();
    bad.instances[0].opacity = 2.5;
    assert!(bad.validate().is_err());

    let mut dup = cfg;
    dup.instances[1].id = dup.instances[0].id;
    assert!(dup.validate().is_err());
    assert_eq!(ClockSkin::default(), ClockSkin::Digital);
    assert_eq!(WidgetKind::ALL.len(), 4);
}

#[test]
fn world_clock_numerals_and_civil_date_math_are_exact() {
    assert_eq!(format_digits("14:09", false), "14:09");
    assert_eq!(format_digits("14:09", true), "١٤:٠٩");

    // 2026-11-29T01:30:00Z = 1795915800
    let ts = 1_795_915_800u64;
    let d = CivilDate::from_unix_secs(ts);
    assert_eq!((d.year, d.month, d.day, d.weekday), (2026, 11, 29, 0));
    assert_eq!(d.ymd_key(), 20261129);

    let utc = world_clock_hm_from_unix(ts, 0);
    assert_eq!((utc.hour, utc.minute), (1, 30));
    let nyc = world_clock_hm_from_unix(ts, -300);
    assert_eq!((nyc.hour, nyc.minute), (20, 30));
    let riyadh = world_clock_hm_from_unix(ts, 180);
    assert_eq!((riyadh.hour, riyadh.minute), (4, 30));
}

#[test]
fn ics_parser_handles_folding_tzid_all_day_escaping_and_rejects_invalid_dates() {
    let raw = concat!(
        "BEGIN:VCALENDAR\r\n",
        "VERSION:2.0\r\n",
        "BEGIN:VEVENT\r\n",
        "SUMMARY:Sprint Review\\, Phase 3\r\n",
        "DTSTART;TZID=Africa/Cairo:20261202T143000\r\n",
        "LOCATION:Room 4\\nOnline\r\n",
        "END:VEVENT\r\n",
        "BEGIN:VEVENT\r\n",
        "SUMMARY:Folded Title \r\n",
        " Continuation\r\n",
        "DTSTART;VALUE=DATE:20261130\r\n",
        "END:VEVENT\r\n",
        "BEGIN:VEVENT\r\n",
        "SUMMARY:Invalid Feb 29 non-leap\r\n",
        "DTSTART:20260229T100000Z\r\n",
        "END:VEVENT\r\n",
        "END:VCALENDAR\r\n",
    );
    let events = parse_ics_events(raw).expect("valid ics");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].summary, "Folded Title Continuation");
    assert_eq!(events[0].display_when(), "2026-11-30");
    assert_eq!(events[1].summary, "Sprint Review, Phase 3");
    assert_eq!(events[1].display_when(), "2026-12-02 14:30");
    assert_eq!(events[1].location.as_deref(), Some("Room 4 Online"));

    fuzz_parse_ics(raw.as_bytes());
    assert!(parse_ics_events("NOT_AN_ICS").is_err());
}
