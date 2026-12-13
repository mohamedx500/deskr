use crate::cursor_builtin::builtin_vector_svg_for_role;
use crate::cursor_format::{CursorFormatKind, fuzz_parse_cursor, validate_cursor_bytes};
use crate::cursor_svg::{fuzz_parse_svg_cursor, parse_svg_cursor, rasterize_svg_to_cur};
use crate::cursors::{
    CursorConfig, CursorPackManifest, CursorRasterEntry, CursorRasterJobSpec, CursorRole,
    CursorSnapshot,
};
use crate::journal::StateJournal;

#[test]
fn all_seventeen_cursor_roles_rasterize_from_svg_into_valid_multi_dpi_cur() {
    assert_eq!(CursorRole::ALL.len(), 17);
    let cfg = CursorConfig::default();
    let sizes = cfg.dpi_raster_sizes();
    assert_eq!(sizes, [32, 40, 48, 64]);

    for role in CursorRole::ALL {
        assert_eq!(CursorRole::from_name(role.key_name()), Some(role));
        assert_eq!(CursorRole::from_name(role.reg_value_name()), Some(role));
        let svg = builtin_vector_svg_for_role(role, 0x0078D4);
        let doc = parse_svg_cursor(&svg).expect("parse builtin svg");
        let cur_bytes =
            rasterize_svg_to_cur(&doc, &sizes, role.default_hotspot_norm()).expect("rasterize");
        let meta = validate_cursor_bytes(&cur_bytes).expect("valid .cur");
        assert_eq!(meta.kind, CursorFormatKind::Cur);
        assert_eq!(meta.frame_count, 4);
        assert_eq!(meta.primary_width, 32);
        assert_eq!(meta.primary_height, 32);
        let non_zero_pixels = cur_bytes[70 + 40..70 + 40 + 32 * 32 * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0)
            .count();
        assert!(non_zero_pixels > 12, "role {role:?} drew empty cursor");
    }
}

#[test]
fn ani_container_and_malformed_cursor_validation_roundtrip() {
    let svg = builtin_vector_svg_for_role(CursorRole::Arrow, 0x0078D4);
    let doc = parse_svg_cursor(&svg).expect("svg");
    let frame_cur = rasterize_svg_to_cur(&doc, &[32], (0.125, 0.1)).expect("cur");

    // Build minimal valid RIFF ACON (.ani) wrapping `frame_cur`
    let mut anih = [0u8; 36];
    anih[0..4].copy_from_slice(&36u32.to_le_bytes());
    anih[4..8].copy_from_slice(&1u32.to_le_bytes());
    anih[8..12].copy_from_slice(&1u32.to_le_bytes());
    let mut list_body = Vec::from(*b"framicon");
    list_body.extend_from_slice(&(frame_cur.len() as u32).to_le_bytes());
    list_body.extend_from_slice(&frame_cur);
    if list_body.len() % 2 == 1 {
        list_body.push(0);
    }

    let mut riff_body = Vec::from(*b"ACONanih");
    riff_body.extend_from_slice(&36u32.to_le_bytes());
    riff_body.extend_from_slice(&anih);
    riff_body.extend_from_slice(b"LIST");
    riff_body.extend_from_slice(&(list_body.len() as u32).to_le_bytes());
    riff_body.extend_from_slice(&list_body);

    let mut ani = Vec::from(*b"RIFF");
    ani.extend_from_slice(&(riff_body.len() as u32).to_le_bytes());
    ani.extend_from_slice(&riff_body);

    let meta = validate_cursor_bytes(&ani).expect("valid .ani");
    assert_eq!(meta.kind, CursorFormatKind::Ani);
    assert_eq!(meta.frame_count, 1);

    // Reject truncated, wrong type (.ico at top level), or bogus chunks
    assert!(validate_cursor_bytes(b"short").is_err());
    let mut ico = frame_cur.clone();
    ico[2] = 1;
    assert!(validate_cursor_bytes(&ico).is_err());
    fuzz_parse_cursor(&ani[..24]);
    fuzz_parse_svg_cursor(b"<svg viewBox='0 0 0 0'><polygon points='NaN'/></svg>");
}

#[test]
fn cursor_config_pack_manifest_job_spec_and_journal_recovery_validate() {
    let mut cfg = CursorConfig {
        size_px: 12,
        ..CursorConfig::default()
    };
    assert!(cfg.validate().is_err());
    cfg.size_px = 48;
    cfg.per_role_overrides
        .insert("arrow".into(), "C:\\pack\\arrow.cur".into());
    assert!(cfg.validate().is_ok());

    let mut roles = std::collections::BTreeMap::new();
    roles.insert("arrow".to_owned(), "arrow.svg".to_owned());
    let manifest = CursorPackManifest {
        schema_version: 1,
        id: "clean_pack".into(),
        name: "Clean Pack".into(),
        author: "deskr".into(),
        license: "MIT OR Apache-2.0".into(),
        roles,
    };
    let toml_str = manifest.to_toml_string().expect("encode pack.toml");
    assert_eq!(
        CursorPackManifest::parse_and_validate(&toml_str).expect("decode pack.toml"),
        manifest
    );

    let spec = CursorRasterJobSpec {
        sizes_px: vec![32, 48],
        entries: vec![CursorRasterEntry {
            svg_path: "a.svg".into(),
            out_cur_path: "a.cur".into(),
            hotspot_norm: (0.1, 0.1),
        }],
    };
    let spec_json = spec.to_json_string().expect("job json");
    assert_eq!(
        CursorRasterJobSpec::from_json_str(&spec_json).expect("decode job"),
        spec
    );

    let mut journal = StateJournal::new(1, 99, 1000);
    journal.cursors = Some(CursorSnapshot {
        modified_by_deskr: true,
        ..CursorSnapshot::default()
    });
    assert!(journal.needs_recovery());
}

#[test]
fn per_app_cursor_profiles_validate_and_resolve_case_insensitively() {
    use crate::cursor_profiles::resolve_pack_for_process;
    let mut cfg = CursorConfig {
        active_pack: "deskr_vector".into(),
        ..CursorConfig::default()
    };
    cfg.per_app_profiles
        .insert("Code.exe".into(), "dev_pack".into());
    assert!(cfg.validate().is_ok());

    assert_eq!(
        resolve_pack_for_process(&cfg, Some(r"C:\Program Files\VSCode\code.exe")),
        "dev_pack"
    );
    assert_eq!(
        resolve_pack_for_process(&cfg, Some("/opt/vscode/Code.exe")),
        "dev_pack"
    );
    assert_eq!(
        resolve_pack_for_process(&cfg, Some("notepad.exe")),
        "deskr_vector"
    );
    assert_eq!(resolve_pack_for_process(&cfg, None), "deskr_vector");

    let mut bad = cfg.clone();
    bad.per_app_profiles
        .insert(r"sub\code.exe".into(), "dev_pack".into());
    assert!(bad.validate().is_err());
}
