use super::*;

#[test]
fn default_motion_round_trips_and_validates() {
    let cfg = MotionConfig::default();
    let encoded = cfg.to_toml_string().expect("serialize default motion");
    let decoded = MotionConfig::parse_and_validate(&encoded).expect("parse default motion");
    assert_eq!(decoded, cfg);
}

#[test]
fn motion_rejects_slow_transitions_and_underdamped_springs() {
    let slow = "transition_ms = 450\n";
    assert!(matches!(
        MotionConfig::parse_and_validate(slow),
        Err(CoreError::Validation {
            field: "transition_ms",
            ..
        })
    ));

    let underdamped = "[springs.box_open_close]\nstiffness = 1000.0\ndamping = 5.0\n";
    assert!(matches!(
        MotionConfig::parse_and_validate(underdamped),
        Err(CoreError::Validation {
            field: "springs.box_open_close",
            ..
        })
    ));

    let long_cross_fade = "[transitions]\ncross_fade_ms = 151\n";
    assert!(matches!(
        MotionConfig::parse_and_validate(long_cross_fade),
        Err(CoreError::Validation {
            field: "transitions.cross_fade_ms",
            ..
        })
    ));
    let ok_cross_fade = "[transitions]\ncross_fade_ms = 150\n";
    assert!(MotionConfig::parse_and_validate(ok_cross_fade).is_ok());
}
