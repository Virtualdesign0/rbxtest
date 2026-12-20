#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use rbxtest::cloud::{build_curl_config, validate_open_cloud_task_path};
use rbxtest::diagnose::{
    diagnose_case, sanitize_terminal_inline, shell_quote, strip_terminal_escapes,
};
use rbxtest::html_report::{render_bench_html_report, render_test_html_report};
use rbxtest::project::dom::load_dom_bytes;
use rbxtest::project::rojo::load_rojo_project;
use rbxtest::reporter::{RunSummary, SpecFileResult, TestCaseResult, TestStatus};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rbxtest"))
}

fn fresh_temp(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbxtest_sec_{label}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn require_outside_workspace_and_dotenv_blocked() {
    let base = fresh_temp("require_escape");
    let ws = base.join("workspace");
    let outside = base.join("outside");
    fs::create_dir_all(ws.join("tests")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.luau"), "return 'TOP_SECRET'").unwrap();
    fs::write(ws.join(".env"), "TOKEN=DO_NOT_READ").unwrap();
    let outside_abs = outside
        .join("secret.luau")
        .to_string_lossy()
        .replace('\\', "/");
    let spec = format!(
        r#"
describe("confinement", function()
	test("blocks absolute require outside workspace", function()
		expect(function()
			require("{outside_abs}")
		end).toThrow()
	end)
	test("blocks parent traversal require", function()
		expect(function()
			require("../../outside/secret")
		end).toThrow()
	end)
	test("blocks reading .env inside workspace", function()
		expect(function()
			require(".env")
		end).toThrow()
	end)
end)
"#
    );
    fs::write(ws.join("tests/escape.spec.luau"), spec).unwrap();

    let out = Command::new(bin_path()).arg(&ws).output().unwrap();
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn sandbox_from_rojo_and_from_place_traversal_blocked() {
    let base = fresh_temp("from_rojo_escape");
    let ws = base.join("workspace");
    let outside = base.join("outside");
    fs::create_dir_all(ws.join("tests")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(
        outside.join("default.project.json"),
        r#"{"name":"Leak","tree":{"$className":"DataModel"}}"#,
    )
    .unwrap();
    fs::write(
        outside.join("leak.rbxmx"),
        r#"<roblox version="4"><Item class="Folder"><Properties><string name="Name">L</string></Properties></Item></roblox>"#,
    )
    .unwrap();
    fs::write(
        ws.join("tests/from_escape.spec.luau"),
        r#"
describe("project loaders", function()
	test("blocks sandbox.fromRojo escaping workspace", function()
		expect(function()
			sandbox.fromRojo("../outside/default.project.json")
		end).toThrow()
	end)
	test("blocks sandbox.fromPlace escaping workspace", function()
		expect(function()
			sandbox.fromPlace("../outside/leak.rbxmx")
		end).toThrow()
	end)
end)
"#,
    )
    .unwrap();

    let out = Command::new(bin_path()).arg(&ws).output().unwrap();
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn rojo_path_traversal_optional_escape_and_circular_project_rejected() {
    let base = fresh_temp("rojo_guards");
    let ws = base.join("ws");
    let outside = base.join("outside");
    fs::create_dir_all(&ws).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "PRIVATE").unwrap();

    let traversal_proj = ws.join("traversal.project.json");
    fs::write(
        &traversal_proj,
        r#"{"name":"P","tree":{"$className":"DataModel","S":{"$path":"../outside/secret.txt"}}}"#,
    )
    .unwrap();
    assert!(load_rojo_project(&traversal_proj, &ws).is_err());

    let optional_proj = ws.join("optional.project.json");
    fs::write(
        &optional_proj,
        r#"{"name":"P","tree":{"$className":"DataModel","S":{"$path":{"optional":"../outside/secret.txt"}}}}"#,
    )
    .unwrap();
    assert!(load_rojo_project(&optional_proj, &ws).is_err());

    let proj_a = ws.join("a.project.json");
    let proj_b = ws.join("b.project.json");
    fs::write(
        &proj_a,
        r#"{"name":"A","tree":{"$className":"DataModel","B":{"$path":"b.project.json"}}}"#,
    )
    .unwrap();
    fs::write(
        &proj_b,
        r#"{"name":"B","tree":{"$className":"DataModel","A":{"$path":"a.project.json"}}}"#,
    )
    .unwrap();
    assert!(load_rojo_project(&proj_a, &ws).is_err());

    #[cfg(unix)]
    {
        let link_secret = ws.join("link_secret.txt");
        std::os::unix::fs::symlink(outside.join("secret.txt"), &link_secret).unwrap();
        let sym_proj = ws.join("sym.project.json");
        fs::write(
            &sym_proj,
            r#"{"name":"P","tree":{"$className":"DataModel","S":{"$path":"link_secret.txt"}}}"#,
        )
        .unwrap();
        assert!(load_rojo_project(&sym_proj, &ws).is_err());

        let loop_dir = ws.join("src");
        fs::create_dir_all(&loop_dir).unwrap();
        std::os::unix::fs::symlink(&loop_dir, loop_dir.join("self_loop")).unwrap();
        let loop_proj = ws.join("loop.project.json");
        fs::write(
            &loop_proj,
            r#"{"name":"P","tree":{"$className":"DataModel","Src":{"$path":"src"}}}"#,
        )
        .unwrap();
        assert!(load_rojo_project(&loop_proj, &ws).is_err());
    }

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn diagnose_confines_error_paths_and_shell_quotes_metacharacters() {
    let base = fresh_temp("diag_confine");
    let ws = base.join("ws");
    let outside = base.join("outside");
    fs::create_dir_all(&ws).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let secret_file = outside.join("secret.luau");
    fs::write(&secret_file, "local KEY = 'VERY_SECRET_VALUE'\n").unwrap();
    fs::write(ws.join("ok.spec.luau"), "return true\n").unwrap();

    let file = SpecFileResult {
        path: "ok.spec.luau".to_string(),
        duration_ms: 1.0,
        file_error: None,
        cases: vec![TestCaseResult {
            suite: vec!["S".to_string()],
            name: "test $(id) `whoami`;rm".to_string(),
            status: TestStatus::Fail,
            duration_ms: 1.0,
            error: Some(format!("{}:1: boom", secret_file.display())),
        }],
    };
    let diag = diagnose_case(&file, &file.cases[0], &ws);
    assert_eq!(diag.source_file.as_deref(), Some("ok.spec.luau"));
    assert!(
        diag.code_frame
            .iter()
            .all(|l| !l.text.contains("VERY_SECRET_VALUE"))
    );
    assert!(diag.rerun_cmd.contains("'test $(id) `whoami`;rm'"));
    assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    assert_eq!(shell_quote("foo;bar"), "'foo;bar'");

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn mcp_confines_paths_blocks_zero_limits_and_bounds_stdin_line() {
    let dir = fresh_temp("mcp_sec");
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::write(
        dir.join("tests/ok.spec.luau"),
        "describe('s', function() test('ok', function() expect(1).toBe(1) end) end)",
    )
    .unwrap();

    let mut child = Command::new(bin_path())
        .arg("mcp")
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    {
        let mut stdin = child.stdin.take().unwrap();
        let reqs = [
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_tests","arguments":{"path":".."}}}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_tests","arguments":{"path":"/"}}}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"run_tests","arguments":{"timeout_ms":0}}}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"run_tests","arguments":{"max_memory_mb":0}}}"#.to_string(),
            format!(
                r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"list_tests","arguments":{{"pad":"{}"}}}}}}"#,
                "x".repeat(5 * 1024 * 1024)
            ),
            r#"{"jsonrpc":"2.0","id":6,"method":"ping"}"#.to_string(),
        ];
        for r in reqs {
            writeln!(stdin, "{r}").unwrap();
        }
    }

    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let lines: Vec<Value> = BufReader::new(out.stdout.as_slice())
        .lines()
        .map(|l| serde_json::from_str(&l.unwrap()).unwrap())
        .collect();
    assert_eq!(lines.len(), 6);
    assert_eq!(lines[0]["result"]["isError"], true);
    assert_eq!(lines[1]["result"]["isError"], true);
    assert_eq!(lines[2]["result"]["isError"], true);
    assert_eq!(lines[3]["result"]["isError"], true);
    assert_eq!(lines[4]["error"]["code"], -32600);
    assert_eq!(lines[5]["id"], 6);
    assert_eq!(lines[5]["result"], serde_json::json!({}));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dom_xml_rejects_doctype_entity_and_deep_nesting() {
    let doctype = br#"<!DOCTYPE roblox [<!ENTITY xxe "boom">]><roblox version="4"></roblox>"#;
    assert!(load_dom_bytes(doctype, "rbxmx", "doc.rbxmx").is_err());

    let entity = br#"<roblox version="4"><!ENTITY x "y"></roblox>"#;
    assert!(load_dom_bytes(entity, "rbxlx", "ent.rbxlx").is_err());

    let mut deep = String::from(r#"<roblox version="4">"#);
    for _ in 0..300 {
        deep.push_str(r#"<Item class="Folder">"#);
    }
    for _ in 0..300 {
        deep.push_str("</Item>");
    }
    deep.push_str("</roblox>");
    assert!(load_dom_bytes(deep.as_bytes(), "rbxmx", "deep.rbxmx").is_err());
}

#[test]
fn luau_sandbox_freezes_stdlib_tables() {
    let dir = fresh_temp("luau_sandbox");
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::write(
        dir.join("tests/frozen.spec.luau"),
        r#"
describe("luau sandbox", function()
	test("prevents mutating standard library tables", function()
		expect(function()
			string.find = function()
				return nil
			end
		end).toThrow()
		expect(function()
			table.insert = function() end
		end).toThrow()
	end)
end)
"#,
    )
    .unwrap();

    let out = Command::new(bin_path()).arg(&dir).output().unwrap();
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn utf8_turkish_filename_coverage_terminal_escape_stripping_and_html_csp() {
    let dir = fresh_temp("utf8_csp");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();
    let mod_name = "şçğıöü_çok_uzun_türkçe_modül_dosyası_içeriği_örneği_modül";
    let spec_name = "şçğıöü_çok_uzun_türkçe_dosya_adı_test_suite_örneği";
    fs::write(
        dir.join(format!("src/{mod_name}.luau")),
        "return { add = function(a, b) return a + b end }\n",
    )
    .unwrap();
    fs::write(
        dir.join(format!("tests/{spec_name}.spec.luau")),
        format!(
            "local M = require('src/{mod_name}')\ndescribe('tr', function() test('ok', function() expect(M.add(2, 3)).toBe(5) end) end)\n"
        ),
    )
    .unwrap();

    let html = dir.join("report.html");
    let out = Command::new(bin_path())
        .arg(&dir)
        .args(["--coverage", "--html", html.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let html_content = fs::read_to_string(&html).unwrap();
    assert!(html_content.contains("Content-Security-Policy"));
    assert!(html_content.contains("default-src 'none'"));

    let dirty = "\x1b[31mred\x1b[0m\x1b]52;c;YWJj\x07\x1b]0;title\x1b\\\u{009B}2J\u{202E}ok";
    assert_eq!(strip_terminal_escapes(dirty), "red\u{202E}ok");
    assert_eq!(sanitize_terminal_inline(dirty), "redok");

    let summary = RunSummary {
        files: Vec::new(),
        total_duration_ms: 1.0,
        passed: 0,
        failed: 0,
        skipped: 0,
        diagnostics: Vec::new(),
        coverage: None,
        flakiness: None,
    };
    let test_html = render_test_html_report(&summary, &dir);
    assert!(test_html.contains("Content-Security-Policy"));
    let bench_html = render_bench_html_report(
        &rbxtest::bench::BenchReport {
            benchmarks: Vec::new(),
            total_duration_ms: 0.0,
        },
        &HashMap::new(),
        15.0,
    );
    assert!(bench_html.contains("Content-Security-Policy"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn open_cloud_task_path_and_curl_config_hardened() {
    assert!(
        validate_open_cloud_task_path(
            "universes/42/places/99/luau-execution-session-tasks/task-1_abc",
            42,
            99
        )
        .is_ok()
    );
    assert!(
        validate_open_cloud_task_path(
            "universes/42/places/99/luau-execution-session-tasks/../bad",
            42,
            99
        )
        .is_err()
    );
    assert!(
        build_curl_config(
            "POST",
            "https://apis.roblox.com/cloud/v2/test",
            "k\nevil = 1",
            None
        )
        .is_err()
    );
    let cfg = build_curl_config(
        "POST",
        "https://apis.roblox.com/cloud/v2/test",
        "valid_key",
        Some("{\"script\":\"@evil\"}"),
    )
    .unwrap();
    assert!(cfg.contains("data-raw = "));
}
