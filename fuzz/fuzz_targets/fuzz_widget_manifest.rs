#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    deskr_core::fuzz_parse_widget_manifest(data);
});
