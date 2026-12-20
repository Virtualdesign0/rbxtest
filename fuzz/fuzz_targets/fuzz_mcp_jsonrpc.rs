#![no_main]

use libfuzzer_sys::fuzz_target;
use rbxtest::mcp::handle_request;
use std::path::Path;

fuzz_target!(|data: &[u8]| {
    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(data) {
        if let Some(resp) = handle_request(&val, Path::new("/nonexistent_rbxtest_fuzz_root")) {
            assert_eq!(resp["jsonrpc"].as_str(), Some("2.0"));
        }
    }
});
