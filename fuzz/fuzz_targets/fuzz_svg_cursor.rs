#![no_main]

use deskr_core::fuzz_parse_svg_cursor;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    fuzz_parse_svg_cursor(data);
});
