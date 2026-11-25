//! Corpus replay and property-based fuzzing for `config.toml` and `motion.toml` parsers.

use deskr_core::{Config, MotionConfig, fuzz_parse_config, fuzz_parse_motion};
use proptest::prelude::*;

#[test]
fn config_and_motion_corpus_never_panic() {
    let valid_cfg = Config::default().to_toml_string().expect("default cfg");
    let valid_motion = MotionConfig::default()
        .to_toml_string()
        .expect("default motion");

    let corpus: &[&[u8]] = &[
        b"",
        b"\xEF\xBB\xBF",
        b"\xFF\xFE\x00\x01",
        valid_cfg.as_bytes(),
        valid_motion.as_bytes(),
        b"[performance]\npersistence_debounce_secs = 0\n",
        b"[performance]\npersistence_debounce_secs = 18446744073709551615\n",
        b"[appearance]\ndefault_box_opacity = nan\ndefault_away_opacity = inf\n",
        b"[springs.box_open_close]\nstiffness = nan\ndamping = -1.0\n",
        b"transition_ms = 65535\n",
        b"[[[[[[[[[[[[[[[[",
        &[b'a'; 300 * 1024],
    ];

    for sample in corpus {
        fuzz_parse_config(sample);
        fuzz_parse_motion(sample);
    }
}

proptest! {
    #[test]
    fn fuzz_parse_config_never_panics_on_arbitrary_bytes(data in prop::collection::vec(any::<u8>(), 0..4096)) {
        fuzz_parse_config(&data);
    }

    #[test]
    fn fuzz_parse_motion_never_panics_on_arbitrary_bytes(data in prop::collection::vec(any::<u8>(), 0..4096)) {
        fuzz_parse_motion(&data);
    }
}
