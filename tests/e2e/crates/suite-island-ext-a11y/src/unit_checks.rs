use deskr_e2e_harness::SandboxEnv;

use crate::f19_phase0_checks::verify_motion_config_defaults;
use crate::helpers_json::JsonVal;

#[test]
fn json_parser_rejects_bad_surrogates_deep_nesting_leading_zeros_and_non_finite() {
    let deep = format!("{}{}", "[".repeat(5000), "]".repeat(5000));
    let invalid_cases = [
        r#""\uD800\u0041""#,
        r#""\uD800\uD800""#,
        r#""\uD800\uE000""#,
        deep.as_str(),
        "01",
        "-01",
        "1e9999",
        "-1e9999",
    ];
    for case in invalid_cases {
        assert!(
            JsonVal::parse(case).is_err(),
            "expected JSON parse error for '{case}'"
        );
    }

    assert!(JsonVal::parse("0").is_ok());
    assert!(JsonVal::parse("-0").is_ok());
    assert!(JsonVal::parse("0.5").is_ok());
    let ok_deep = format!("{}{}", "[".repeat(64), "]".repeat(64));
    assert!(JsonVal::parse(&ok_deep).is_ok());
}

#[test]
fn verify_motion_config_defaults_supports_reexport_and_inline() {
    let sb = SandboxEnv::new("motion-path-res").expect("sandbox");
    let core_src = sb.root().join("crates/core/src");
    std::fs::create_dir_all(&core_src).expect("mkdir");

    std::fs::write(
        core_src.join("model.rs"),
        "pub use crate::motion::MotionConfig;\n",
    )
    .expect("write model.rs");
    std::fs::write(
        core_src.join("motion.rs"),
        "pub const MAX_TRANSITION_MS: u16 = 400;\npub struct MotionConfig { pub transition_ms: u16, pub respect_reduce_motion: bool }\nimpl Default for MotionConfig { fn default() -> Self { Self { transition_ms: 180, respect_reduce_motion: true } } }\n",
    )
    .expect("write motion.rs");
    assert!(verify_motion_config_defaults(sb.root()).is_ok());

    std::fs::write(
        core_src.join("motion.rs"),
        "pub const MAX_TRANSITION_MS: u16 = 500;\npub struct MotionConfig {}\n",
    )
    .expect("write bad motion.rs");
    assert!(verify_motion_config_defaults(sb.root()).is_err());
}
