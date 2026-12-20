#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Instant;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rbxtest"))
}

fn fresh_temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbxtest_pro_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn memory_limit_guard_stops_bomb_and_recovers_for_next_test() {
    let dir = fresh_temp("mem_bomb");
    fs::write(
        dir.join("bomb.spec.luau"),
        r##"
describe("MemoryLimit", function()
	test("stops unbounded allocation bomb", function()
		local t = {}
		local i = 0
		while true do
			i += 1
			t[i] = string.rep("A", 256 * 1024) .. tostring(i)
		end
	end)

	test("runs cleanly after memory bomb", function()
		expect(10 + 5).toBe(15)
	end)
end)
"##,
    )
    .unwrap();

    let started = Instant::now();
    let out = Command::new(bin_path())
        .arg(&dir)
        .args([
            "--max-memory-mb",
            "16",
            "--timeout",
            "5000",
            "--ai",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        started.elapsed().as_secs_f64() < 5.0,
        "memory bomb took too long"
    );
    assert_eq!(out.status.code(), Some(1));
    let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["passed"].as_u64(), Some(1));
    assert_eq!(parsed["failed"].as_u64(), Some(1));
    let diag = &parsed["diagnostics"][0];
    assert_eq!(diag["kind"].as_str(), Some("runtime_error"));
    assert!(
        diag["message"]
            .as_str()
            .unwrap_or("")
            .contains("rbxtest: memory limit exceeded"),
        "diag={diag}"
    );

    let mut child = Command::new(bin_path())
        .arg("mcp")
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"run_tests","arguments":{{"max_memory_mb":16,"timeout_ms":5000}}}}}}"#
        )
        .unwrap();
        stdin.flush().unwrap();
    }
    let mcp_out = child.wait_with_output().unwrap();
    assert!(mcp_out.status.success());
    let mcp_stdout = String::from_utf8_lossy(&mcp_out.stdout);
    assert!(
        mcp_stdout.contains("rbxtest: memory limit exceeded"),
        "mcp={mcp_stdout}"
    );
}

#[test]
fn flaky_detector_and_deterministic_shuffle_seed_replay() {
    let dir = fresh_temp("flaky_shuffle");
    fs::write(
        dir.join("order_dep.spec.luau"),
        r##"
local state = { polluted = false }

describe("OrderCoupled", function()
	test("mutates shared state", function()
		state.polluted = true
		expect(state.polluted).toBe(true)
	end)

	test("assumes clean shared state", function()
		expect(state.polluted).toBe(false)
	end)
end)
"##,
    )
    .unwrap();

    let out = Command::new(bin_path())
        .arg(&dir)
        .args(["--repeat", "8", "--shuffle", "--seed", "20261220", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
    let flaky = parsed["flakiness"]["flaky_cases"].as_array().unwrap();
    assert!(
        !flaky.is_empty(),
        "expected flaky detector to flag order-coupled test, got {parsed}"
    );
    assert_eq!(parsed["flakiness"]["seed"].as_u64(), Some(20261220));
    assert_eq!(parsed["flakiness"]["repeats"].as_u64(), Some(8));
    assert_eq!(parsed["flakiness"]["shuffled"].as_bool(), Some(true));

    let out2 = Command::new(bin_path())
        .arg(&dir)
        .args(["--repeat", "8", "--shuffle", "--seed", "20261220", "--json"])
        .output()
        .unwrap();
    let parsed2: Value = serde_json::from_slice(&out2.stdout).unwrap();
    assert_eq!(
        parsed["flakiness"]["flaky_cases"],
        parsed2["flakiness"]["flaky_cases"]
    );

    let clean_dir = fresh_temp("flaky_clean");
    fs::write(
        clean_dir.join("clean.spec.luau"),
        r##"
describe("Clean", function()
	test("always passes", function()
		expect(3 * 3).toBe(9)
	end)
end)
"##,
    )
    .unwrap();
    let clean_out = Command::new(bin_path())
        .arg(&clean_dir)
        .args(["--repeat", "3", "--shuffle", "--seed", "7", "--json"])
        .output()
        .unwrap();
    assert_eq!(clean_out.status.code(), Some(0));
    let clean_json: Value = serde_json::from_slice(&clean_out.stdout).unwrap();
    assert_eq!(
        clean_json["flakiness"]["flaky_cases"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn html_reports_generated_for_tests_coverage_xss_and_benchmarks() {
    let dir = fresh_temp("html_reports");
    let test_html = dir.join("reports/tests.html");
    let bench_html = dir.join("reports/bench.html");
    let example_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/rpg-shop");

    let out = Command::new(bin_path())
        .arg(&example_dir)
        .args([
            "--coverage",
            "--repeat",
            "2",
            "--shuffle",
            "--seed",
            "99",
            "--html",
            test_html.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let html = fs::read_to_string(&test_html).unwrap();
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("ShopService"));
    assert!(html.contains("Coverage Heatmap"));
    assert!(html.contains("source_lines"));

    let bout = Command::new(bin_path())
        .arg("bench")
        .arg(&example_dir)
        .args(["--iterations", "15", "--html", bench_html.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        bout.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&bout.stderr)
    );
    let bhtml = fs::read_to_string(&bench_html).unwrap();
    assert!(bhtml.starts_with("<!DOCTYPE html>"));
    assert!(bhtml.contains("60 FPS Frame Budget Utilization"));
    assert!(bhtml.contains("frame_budget_pct"));

    let xss_dir = fresh_temp("html_xss");
    let xss_html = xss_dir.join("xss.html");
    fs::write(
        xss_dir.join("xss.spec.luau"),
        r##"
describe("<script>alert(1)</script>", function()
	test("</script><img src=x onerror=alert(2)>", function()
		expect("<a>").toBe("<b>")
	end)
end)
"##,
    )
    .unwrap();
    let xout = Command::new(bin_path())
        .arg(&xss_dir)
        .args(["--html", xss_html.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(xout.status.code(), Some(1));
    let xhtml = fs::read_to_string(&xss_html).unwrap();
    assert!(!xhtml.contains("<script>alert(1)</script>"));
    assert!(!xhtml.contains("</script><img"));
}
