#![no_main]

use libfuzzer_sys::fuzz_target;
use rbxtest::diagnose::{classify_failure, extract_diff_and_hint, parse_lua_file_line};

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let split = text.len() / 2;
        let idx = if text.is_char_boundary(split) {
            split
        } else {
            0
        };
        let (a, b) = text.split_at(idx);
        let _ = parse_lua_file_line(text);
        let _ = extract_diff_and_hint(text);
        let _ = classify_failure(a, b);
    }
});
