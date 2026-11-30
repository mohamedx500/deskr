//! Corpus replay and property-based fuzzing for all Phase 1 and Phase 2 parsers (`config`, `motion`, `preblur`, `.cur`/`.ani`, `SVG`, `.deskrtheme`).

use std::collections::BTreeMap;

use deskr_core::{
    Config, CursorRole, DeskrThemeBundle, MotionConfig, builtin_theme_manifests,
    builtin_vector_svg_for_role, builtin_widget_manifests, fuzz_parse_config, fuzz_parse_cursor,
    fuzz_parse_deskrtheme, fuzz_parse_ics, fuzz_parse_motion, fuzz_parse_preblur_job,
    fuzz_parse_svg_cursor, fuzz_parse_update_manifest, fuzz_parse_widget_manifest,
    generate_theme_preview_svg, parse_svg_cursor, rasterize_svg_to_cur,
};
use proptest::prelude::*;

#[test]
fn phase1_and_phase2_parser_corpora_never_panic() {
    let valid_cfg = Config::default().to_toml_string().expect("default cfg");
    let valid_motion = MotionConfig::default()
        .to_toml_string()
        .expect("default motion");
    let valid_svg = builtin_vector_svg_for_role(CursorRole::Arrow, 0x0078D4);
    let doc = parse_svg_cursor(&valid_svg).expect("svg");
    let valid_cur = rasterize_svg_to_cur(&doc, &[32], (0.125, 0.1)).expect("cur");
    let m0 = builtin_theme_manifests()[0].clone();
    let mut files = BTreeMap::new();
    files.insert(m0.preview_entry.clone(), generate_theme_preview_svg(&m0));
    let valid_theme = DeskrThemeBundle {
        manifest: m0,
        files,
    }
    .to_zip_bytes()
    .expect("theme zip");

    let valid_widget = builtin_widget_manifests()[0].to_toml_string().expect("wm");

    let corpus: &[&[u8]] = &[
        b"",
        b"\xEF\xBB\xBF",
        b"\xFF\xFE\x00\x01",
        valid_cfg.as_bytes(),
        valid_motion.as_bytes(),
        valid_svg.as_bytes(),
        &valid_cur,
        &valid_theme,
        b"RIFF\xFF\xFF\xFF\x7FACONanih\x24\x00\x00\x00",
        b"PK\x03\x04\x14\x00\x00\x00\x08\x00",
        b"<svg viewBox='-1 0 NaN 0'><path d='M 1e39 -1e39 H NaN'/></svg>",
        b"[performance]\npersistence_debounce_secs = 0\n",
        b"[[[[[[[[[[[[[[[[",
        b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Test\r\nDTSTART:20261129T090000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        valid_widget.as_bytes(),
        &[b'a'; 300 * 1024],
    ];

    for sample in corpus {
        fuzz_parse_config(sample);
        fuzz_parse_motion(sample);
        fuzz_parse_preblur_job(sample);
        fuzz_parse_cursor(sample);
        fuzz_parse_svg_cursor(sample);
        fuzz_parse_deskrtheme(sample);
        fuzz_parse_ics(sample);
        fuzz_parse_widget_manifest(sample);
        fuzz_parse_update_manifest(sample);
    }
}

proptest! {
    #[test]
    fn fuzz_all_parsers_never_panic_on_arbitrary_bytes(data in prop::collection::vec(any::<u8>(), 0..4096)) {
        fuzz_parse_config(&data);
        fuzz_parse_motion(&data);
        fuzz_parse_preblur_job(&data);
        fuzz_parse_cursor(&data);
        fuzz_parse_svg_cursor(&data);
        fuzz_parse_deskrtheme(&data);
        fuzz_parse_ics(&data);
        fuzz_parse_widget_manifest(&data);
        fuzz_parse_update_manifest(&data);
    }
}
