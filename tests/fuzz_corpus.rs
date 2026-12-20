#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use rbxtest::config::RbxtestConfig;
use rbxtest::diagnose::{classify_failure, extract_diff_and_hint, parse_lua_file_line};
use rbxtest::html_report::{escape_html, escape_json_for_script, render_test_html_report};
use rbxtest::mcp::handle_request;
use rbxtest::mutate::generate_mutants;
use rbxtest::project::dom::load_dom_bytes;
use rbxtest::project::rojo::parse_rojo_json_str;
use rbxtest::reporter::{RunSummary, SpecFileResult, TestCaseResult, TestStatus};
use std::path::Path;

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn mutate_bytes(&mut self, seed: &[u8]) -> Vec<u8> {
        let mut out = seed.to_vec();
        let ops = 1 + (self.next_u64() as usize % 4);
        for _ in 0..ops {
            let kind = self.next_u64() % 5;
            if kind == 0 && !out.is_empty() {
                let idx = self.next_u64() as usize % out.len();
                out[idx] ^= 1u8 << (self.next_u64() % 8);
            } else if kind == 1 && !out.is_empty() {
                let idx = self.next_u64() as usize % out.len();
                out.remove(idx);
            } else if kind == 2 {
                let idx = if out.is_empty() {
                    0
                } else {
                    self.next_u64() as usize % out.len()
                };
                out.insert(idx, (self.next_u64() & 0xFF) as u8);
            } else if kind == 3 && out.len() > 2 {
                let new_len = 1 + (self.next_u64() as usize % out.len());
                out.truncate(new_len);
            } else if out.len() < 1024 {
                let extra = [
                    b'"', b'\'', b'[', b']', b'=', b'-', b'\n', 0xFF, 0xC3, 0xA9, b'<', b'>',
                ];
                let pick = extra[self.next_u64() as usize % extra.len()];
                out.push(pick);
            }
        }
        out
    }
}

#[test]
fn fuzz_5000_mutate_tokenizer_mutations() {
    let seeds: [&[u8]; 6] = [
        b"local a = 1 + 2; if a == 3 and true then return a ~= 0 end",
        b"local s = [===[nested [[== ~=]] and or true false]===]",
        b"--[[ multi\nline == comment --]]\nlocal b = x <= y or z >= w",
        "local tr = \"ğüşıöçİ🚀\" + `interp {1 + 2} == 3`".as_bytes(),
        b"\xEF\xBB\xBFlocal unclosed = [==[ never closes == true",
        b"function ((( == ~= <= >= + - \"\\",
    ];
    let mut rng = Rng(0xDEAD_BEEF_CAFE_0001);
    for i in 0..5_000 {
        let base = seeds[i % seeds.len()];
        let mutated = rng.mutate_bytes(base);
        let text = String::from_utf8_lossy(&mutated);
        let mutants = generate_mutants("fuzz.luau", &text);
        for m in mutants {
            assert!(m.line >= 1);
            assert!(!m.original.is_empty());
            assert!(!m.replacement.is_empty());
            let _ = m.patched_source.len();
        }
    }
}

#[test]
fn fuzz_5000_diagnose_parser_mutations() {
    let seeds: [&[u8]; 5] = [
        b"Source/Server/Shop.luau:42: Expected 10, received 5\n- Expected\n+ Received\nHint: fix",
        b"@a/b/c.lua:1: attempt to index nil",
        "C:\\game\\ğüşıöç.luau:999999999999999999: syntax error".as_bytes(),
        b"rbxtest: execution timed out after 100ms\nstack traceback:\n\tfoo.luau:3",
        b"rbxtest: memory limit exceeded (16 MB)\n- Snapshot\n+ Received\n  x = 1",
    ];
    let mut rng = Rng(0x1234_5678_9ABC_DEF0);
    for i in 0..5_000 {
        let mutated = rng.mutate_bytes(seeds[i % seeds.len()]);
        let text = String::from_utf8_lossy(&mutated);
        let _ = parse_lua_file_line(&text);
        let _ = extract_diff_and_hint(&text);
        let mid = text.len() / 2;
        let split = if text.is_char_boundary(mid) { mid } else { 0 };
        let (a, b) = text.split_at(split);
        let _ = classify_failure(a, b);
    }
}

#[test]
fn fuzz_5000_project_dom_rojo_toml_parsers() {
    let rojo_seeds: [&[u8]; 3] = [
        br#"{"name":"Proj","tree":{"$className":"DataModel"}}"#,
        br#"{"name":"X","tree":{"$className":"Folder","A":{"$path":"missing"}}}"#,
        b"\xEF\xBB\xBFtimeout_ms = 1000\nmax_memory_mb = 64\n",
    ];
    let dom_seeds: [&[u8]; 5] = [
        b"<roblox version=\"4\"><Item class=\"Folder\"><Properties><string name=\"Name\">F</string></Properties></Item></roblox>",
        b"<roblox!\x89\xff\x0d\x0a\x1a\x0a\x00\x00\x01\x00\x00\x00\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00META\x01\x00\x00\x00",
        b"<roblox!\x89\xff\x0d\x0a\x1a\x0a\x00\x00\xff\xff\xff\xff\xff\xff\xff\xff\x00\x00\x00\x00\x00\x00\x00\x00INST\xff\xff\xff\xff",
        b"<roblox!bad\x00\xff\xfe",
        b"",
    ];
    let root = Path::new("/nonexistent_rbxtest_fuzz_root");
    let mut rng = Rng(0xCAFE_BABE_0000_2026);
    for i in 0..5_000 {
        let rmut = rng.mutate_bytes(rojo_seeds[i % rojo_seeds.len()]);
        if let Ok(text) = std::str::from_utf8(&rmut) {
            let _ = parse_rojo_json_str(text, root, root);
            let _ = toml::from_str::<RbxtestConfig>(text);
        }
        let dmut = rng.mutate_bytes(dom_seeds[i % dom_seeds.len()]);
        let _ = match i % 4 {
            0 => load_dom_bytes(&dmut, "rbxl", "fuzz.rbxl"),
            1 => load_dom_bytes(&dmut, "rbxm", "fuzz.rbxm"),
            2 => load_dom_bytes(&dmut, "rbxlx", "fuzz.rbxlx"),
            _ => load_dom_bytes(&dmut, "rbxmx", "fuzz.rbxmx"),
        };
    }
}

#[test]
fn fuzz_5000_mcp_jsonrpc_and_html_xss_escaping() {
    let mcp_seeds: [&[u8]; 4] = [
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"run_tests","arguments":{"path":123,"repeat":9999}}}"#,
        br#"{"jsonrpc":"2.0","id":null,"method":"unknown"}"#,
    ];
    let safe_root = Path::new("/nonexistent_rbxtest_fuzz_root");
    let mut rng = Rng(0xF00D_FACE_1357_2468);
    for i in 0..5_000 {
        let mutated = rng.mutate_bytes(mcp_seeds[i % mcp_seeds.len()]);
        if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&mutated)
            && let Some(resp) = handle_request(&val, safe_root)
        {
            assert_eq!(resp["jsonrpc"].as_str(), Some("2.0"));
        }
    }

    let xss = "</script><script>alert('xss')</script>&\"'";
    assert!(!escape_html(xss).contains("<script>"));
    assert!(!escape_json_for_script(xss).contains("</script>"));
    let summary = RunSummary {
        files: vec![SpecFileResult {
            path: xss.to_string(),
            duration_ms: 1.0,
            file_error: None,
            cases: vec![TestCaseResult {
                suite: vec![xss.to_string()],
                name: xss.to_string(),
                status: TestStatus::Fail,
                duration_ms: 1.0,
                error: Some(xss.to_string()),
            }],
        }],
        total_duration_ms: 1.0,
        passed: 0,
        failed: 1,
        skipped: 0,
        diagnostics: Vec::new(),
        coverage: None,
        flakiness: None,
    };
    let html = render_test_html_report(&summary, safe_root);
    assert!(!html.contains("<script>alert("));
    assert!(!html.contains("</script><script>"));
}
