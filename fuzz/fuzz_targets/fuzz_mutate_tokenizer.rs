#![no_main]

use libfuzzer_sys::fuzz_target;
use rbxtest::mutate::generate_mutants;

fuzz_target!(|data: &[u8]| {
    if let Ok(source) = std::str::from_utf8(data) {
        let mutants = generate_mutants("fuzz.luau", source);
        for m in mutants {
            assert!(m.line >= 1);
            assert!(!m.original.is_empty());
            assert!(!m.replacement.is_empty());
            let _ = m.patched_source.len();
        }
    }
});
