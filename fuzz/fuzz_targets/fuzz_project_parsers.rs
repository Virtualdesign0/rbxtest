#![no_main]

use libfuzzer_sys::fuzz_target;
use rbxtest::config::RbxtestConfig;
use rbxtest::project::dom::load_dom_bytes;
use rbxtest::project::rojo::parse_rojo_json_str;
use std::path::Path;

fuzz_target!(|data: &[u8]| {
    let _ = load_dom_bytes(data, "rbxl", "fuzz.rbxl");
    let _ = load_dom_bytes(data, "rbxm", "fuzz.rbxm");
    let _ = load_dom_bytes(data, "rbxlx", "fuzz.rbxlx");
    let _ = load_dom_bytes(data, "rbxmx", "fuzz.rbxmx");
    if let Ok(text) = std::str::from_utf8(data) {
        let root = Path::new(".");
        let _ = parse_rojo_json_str(text, root, root);
        let _ = toml::from_str::<RbxtestConfig>(text);
    }
});
