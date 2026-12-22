#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rbxtest"))
}

fn fresh_temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbxtest_chaos_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn chaos_broken_pipe_never_panics() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples/rpg-shop");

    for extra_args in [
        vec!["--coverage"],
        vec!["--json", "--coverage"],
        vec!["--ai"],
    ] {
        let mut child = Command::new(bin_path())
            .arg(&example_dir)
            .args(&extra_args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn rbxtest");

        if let Some(mut out) = child.stdout.take() {
            let mut one = [0u8; 1];
            let _ = out.read(&mut one);
            drop(out);
        }

        let mut stderr = String::new();
        if let Some(mut err) = child.stderr.take() {
            let _ = err.read_to_string(&mut stderr);
        }
        let _ = child.wait();

        assert!(
            !stderr.contains("panicked at") && !stderr.contains("RUST_BACKTRACE"),
            "rbxtest panicked on broken pipe for args {extra_args:?}: {stderr}"
        );
    }
}

#[test]
fn chaos_circular_tables_and_extreme_floats_never_crash_or_hang() {
    let dir = fresh_temp("circular_and_floats");
    fs::write(
        dir.join("circular.spec.luau"),
        r#"describe("Chaos Circular & Floats", function()
	test("handles circular tables in toEqual without stack overflow", function()
		local a: any = { x = 1 }
		a.selfRef = a
		local b: any = { x = 2 }
		b.selfRef = b
		expect(function()
			expect(a).toEqual(b)
		end).toThrow()
	end)

	test("handles identical circular tables in toEqual without infinite recursion", function()
		local a: any = { x = 1 }
		a.selfRef = a
		local b: any = { x = 1 }
		b.selfRef = b
		expect(a).toEqual(b)
	end)

	test("handles circular tables in snapshot, DataStore, and formatValue", function()
		local a: any = { label = "loop" }
		a.me = a
		expect(a).toMatchSnapshot()

		local DS = game:GetService("DataStoreService")
		local store = DS:GetDataStore("Loops")
		store:SetAsync("k", a)
		local got = store:GetAsync("k")
		expect(got.label).toBe("loop")
	end)

	test("handles NaN, +Inf, -Inf, and -0 in snapshots and fuzzing", function()
		expect({
			nanVal = 0 / 0,
			posInf = math.huge,
			negInf = -math.huge,
			negZero = -0,
		}).toMatchSnapshot()
	end)

	test.prop("exploitNumber generator runs cleanly across NaN and Inf", arb.exploitNumber(), function(n)
		expect(type(n)).toBe("number")
	end, { runs = 40, seed = 7 })
end)"#,
    )
    .unwrap();

    let out = Command::new(bin_path())
        .arg(&dir)
        .arg("--json")
        // Writes new snapshots, which rbxtest refuses to do in CI.
        .env_remove("CI")
        .output()
        .expect("run circular chaos");
    assert!(
        out.status.success(),
        "circular chaos failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&out.stdout).expect("json must stay valid");
    assert_eq!(parsed["passed"].as_u64(), Some(5));
    assert_eq!(parsed["failed"].as_u64(), Some(0));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn chaos_hostile_error_payloads_and_ansi_injection() {
    let dir = fresh_temp("hostile_errors");
    fs::write(
        dir.join("hostile.spec.luau"),
        r#"describe("Hostile Errors", function()
	test("throws nil", function()
		error(nil)
	end)
	test("throws table payload", function()
		error({ code = 500, reason = "boom" })
	end)
	test("throws numeric NaN", function()
		error(0 / 0)
	end)
	test("throws raw ANSI escape and control chars", function()
		error("\27[31mFAKE\0\t\r\nLINE2")
	end)
end)"#,
    )
    .unwrap();

    for flags in [vec!["--json"], vec!["--ai"], vec!["--ai", "--json"], vec![]] {
        let out = Command::new(bin_path())
            .arg(&dir)
            .args(&flags)
            .output()
            .expect("run hostile errors");
        assert!(!out.status.success());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !stderr.contains("panicked at"),
            "panicked on flags {flags:?}: {stderr}"
        );
        if flags.contains(&"--json") {
            let parsed: serde_json::Value =
                serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
                    panic!(
                        "invalid JSON for {flags:?}: {e}\nraw: {}",
                        String::from_utf8_lossy(&out.stdout)
                    )
                });
            assert_eq!(parsed["failed"].as_u64(), Some(4));
        }
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn chaos_corrupt_files_bom_binary_circular_require_and_unicode_paths() {
    let dir = fresh_temp("corrupt_files");

    fs::write(dir.join("empty.spec.luau"), "").unwrap();
    fs::write(dir.join("comments_only.spec.luau"), "-- nothing here\n").unwrap();
    fs::write(
        dir.join("syntax_broken.spec.luau"),
        "describe('x', function(\n",
    )
    .unwrap();
    fs::write(
        dir.join("non_utf8.spec.luau"),
        [0xFFu8, 0xFE, 0x00, 0x80, 0x90],
    )
    .unwrap();

    let bom_dir = dir.join("türkçe klasör 🚀");
    fs::create_dir_all(&bom_dir).unwrap();
    let mut bom_spec = vec![0xEFu8, 0xBB, 0xBF];
    bom_spec.extend_from_slice(
        br#"describe("Unicode & BOM", function()
	test("runs cleanly with BOM and unicode path", function()
		expect(2 + 2).toBe(4)
	end)
end)"#,
    );
    fs::write(bom_dir.join("bom_öçşiğü.spec.luau"), bom_spec).unwrap();

    fs::write(
        dir.join("A.luau"),
        "local B = require('./B')\nreturn { B = B }\n",
    )
    .unwrap();
    fs::write(
        dir.join("B.luau"),
        "local A = require('./A')\nreturn { A = A }\n",
    )
    .unwrap();
    fs::write(
        dir.join("circular_req.spec.luau"),
        r#"describe("Circular Require", function()
	test("detects circular require gracefully", function()
		expect(function()
			require("./A")
		end).toThrow("Circular require")
	end)
end)"#,
    )
    .unwrap();

    fs::write(dir.join(".luaurc"), "{ broken json !!!").unwrap();
    fs::write(dir.join("pesde.toml"), "[[[ broken toml").unwrap();

    let out = Command::new(bin_path())
        .arg(&dir)
        .arg("--json")
        .output()
        .expect("run corrupt files chaos");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked at"), "panicked: {stderr}");
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "corrupt files produced invalid JSON: {e}\n{}",
            String::from_utf8_lossy(&out.stdout)
        )
    });
    assert_eq!(
        parsed["passed"].as_u64(),
        Some(2),
        "BOM+unicode AND circular require tests should both pass: {parsed}"
    );
    assert!(parsed["failed"].as_u64().unwrap() >= 2);

    let bad_toml_dir = fresh_temp("bad_rbxtest_toml");
    fs::write(bad_toml_dir.join("rbxtest.toml"), "min_coverage = [broken").unwrap();
    let bad_toml = Command::new(bin_path())
        .arg(&bad_toml_dir)
        .output()
        .expect("run bad toml");
    assert!(!bad_toml.status.success());
    assert!(String::from_utf8_lossy(&bad_toml.stderr).contains("Invalid TOML"));

    let bad_rojo_dir = fresh_temp("bad_rojo_json");
    fs::write(bad_rojo_dir.join("default.project.json"), "{ invalid json").unwrap();
    let bad_rojo = Command::new(bin_path())
        .arg(&bad_rojo_dir)
        .output()
        .expect("run bad rojo");
    assert!(!bad_rojo.status.success());
    assert!(!String::from_utf8_lossy(&bad_rojo.stderr).contains("panicked at"));

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&bad_toml_dir);
    let _ = fs::remove_dir_all(&bad_rojo_dir);
}

#[test]
fn chaos_infinite_bombs_stack_overflow_and_giant_tables() {
    let dir = fresh_temp("resource_bombs");
    fs::write(
        dir.join("bombs.spec.luau"),
        r#"describe("Resource Bombs", function()
	test("catches infinite task.defer loop cleanly", function()
		local function bomb()
			task.defer(bomb)
		end
		task.defer(bomb)
		expect(function()
			sandbox.Clock:Advance(1)
		end).toThrow("Infinite task.defer")
	end)

	test("catches stack overflow recursion cleanly", function()
		local function dive(n)
			return dive(n + 1)
		end
		expect(function()
			dive(1)
		end).toThrow()
	end)

	test("diffs giant 3000-key tables without hanging or OOM", function()
		local a = {}
		local b = {}
		for i = 1, 3000 do
			a["k" .. i] = i
			b["k" .. i] = i
		end
		b["k1500"] = 999999
		expect(function()
			expect(a).toEqual(b)
		end).toThrow("Mismatch")
	end)
end)"#,
    )
    .unwrap();

    let out = Command::new(bin_path())
        .arg(&dir)
        .arg("--json")
        .output()
        .expect("run resource bombs");
    assert!(
        out.status.success(),
        "resource bombs failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(parsed["passed"].as_u64(), Some(3));
    assert_eq!(parsed["failed"].as_u64(), Some(0));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn chaos_mcp_server_survives_adversarial_garbage_inputs() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples/rpg-shop");

    let mut child = Command::new(bin_path())
        .arg("mcp")
        .arg(&example_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn mcp");

    {
        let stdin = child.stdin.as_mut().unwrap();
        let huge_garbage = "x".repeat(65536);
        let inputs = vec![
            "".to_string(),
            "   \t  ".to_string(),
            "not json at all".to_string(),
            huge_garbage,
            "null".to_string(),
            "[1,2,3]".to_string(),
            r#"{"jsonrpc":"2.0","id":1,"method":"does/not/exist"}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"no_such_tool","arguments":{}}}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"run_tests","arguments":{"path":"/nonexistent/path/xyz","filter":12345,"coverage":"yes"}}}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":4,"method":"ping"}"#.to_string(),
        ];
        for line in inputs {
            writeln!(stdin, "{line}").unwrap();
        }
    }

    let out = child.wait_with_output().expect("mcp wait");
    assert!(out.status.success(), "mcp crashed: {:?}", out.status);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked at"), "mcp panicked: {stderr}");

    let responses: Vec<serde_json::Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).expect("every response line must be valid JSON"))
        .collect();
    assert!(
        responses
            .iter()
            .any(|r| r["id"] == 4 && r["result"].is_object()),
        "server must remain alive and answer ping id=4 after garbage: {responses:?}"
    );
    assert!(
        responses
            .iter()
            .any(|r| r["id"] == 2 && r["result"]["isError"] == true),
        "unknown tool must return isError=true"
    );
    assert!(
        responses
            .iter()
            .any(|r| r["id"] == 3 && r["result"]["isError"] == true),
        "nonexistent path must return isError=true"
    );
}

#[test]
fn chaos_parallel_determinism_across_24_concurrent_specs() {
    let dir = fresh_temp("parallel_stress");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::write(
        dir.join("src/Calc.luau"),
        r#"--!strict
local Calc = {}
function Calc.Score(a: number, b: number): number
	if a < 0 then
		return 0
	end
	return a * 2 + b
end
return Calc
"#,
    )
    .unwrap();

    for idx in 1..=24 {
        fs::write(
            dir.join(format!("tests/worker_{idx:02}.spec.luau")),
            format!(
                r#"--!strict
local Calc = require("../src/Calc")
describe("Worker {idx}", function()
	test("isolated VM state and virtual clock", function()
		local DS = game:GetService("DataStoreService")
		local store = DS:GetDataStore("SharedName")
		expect(store:GetAsync("counter")).toBeNil()
		store:SetAsync("counter", {idx})
		expect(store:GetAsync("counter")).toBe({idx})

		local fired = false
		task.delay(5, function() fired = true end)
		sandbox.Clock:Advance(5)
		expect(fired).toBe(true)
		expect(Calc.Score({idx}, 3)).toBe({idx} * 2 + 3)
	end)
end)"#
            ),
        )
        .unwrap();
    }

    let mut seen_snapshots = Vec::new();
    for _ in 0..3 {
        let out = Command::new(bin_path())
            .arg(&dir)
            .arg("--coverage")
            .arg("--json")
            .output()
            .expect("parallel stress run");
        assert!(out.status.success());
        let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(parsed["passed"].as_u64(), Some(24));
        assert_eq!(parsed["failed"].as_u64(), Some(0));
        let calc_lines = parsed["coverage"]["files"]["src/Calc.luau"]["lines"].clone();
        seen_snapshots.push(calc_lines);
    }
    assert_eq!(seen_snapshots[0], seen_snapshots[1]);
    assert_eq!(seen_snapshots[1], seen_snapshots[2]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn chaos_mutation_testing_handles_failing_baseline_tricky_strings_and_zero_disk_writes() {
    let dir = fresh_temp("mutate_chaos");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();

    let src_content = r#"--!strict
--[=[
  comment with == and true + false
]=]
local M = {}
M.Banner = [[ == ~= <= >= and or true false ]]
function M.Double(x: number): number
	local label = `val == {x} + 1`
	if x >= 0 and label ~= "" then
		return x + x
	end
	return 0
end
return M
"#;
    let src_file = dir.join("src/M.luau");
    fs::write(&src_file, src_content).unwrap();
    fs::write(
        dir.join("tests/m.spec.luau"),
        r#"--!strict
local M = require("../src/M")
describe("M", function()
	test("doubles positive", function()
		expect(M.Double(5)).toBe(10)
		expect(M.Double(0)).toBe(0)
		expect(M.Double(-3)).toBe(0)
	end)
end)"#,
    )
    .unwrap();

    let ok_mut = Command::new(bin_path())
        .arg("mutate")
        .arg(&dir)
        .arg("--json")
        .output()
        .expect("mutate ok run");
    assert!(
        ok_mut.status.success(),
        "mutate failed: {}",
        String::from_utf8_lossy(&ok_mut.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&ok_mut.stdout).unwrap();
    assert!(parsed["total_mutants"].as_u64().unwrap() >= 3);
    assert_eq!(fs::read_to_string(&src_file).unwrap(), src_content);

    fs::write(
        dir.join("tests/m.spec.luau"),
        r#"describe("Broken", function()
	test("fails", function() expect(1).toBe(2) end)
end)"#,
    )
    .unwrap();

    let bad_base = Command::new(bin_path())
        .arg("mutate")
        .arg(&dir)
        .output()
        .expect("mutate failing baseline");
    assert!(!bad_base.status.success());
    assert!(String::from_utf8_lossy(&bad_base.stderr).contains("Baseline tests must pass"));
    assert_eq!(fs::read_to_string(&src_file).unwrap(), src_content);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn chaos_corrupt_rbxl_rbxm_and_throwing_benchmarks_never_panic() {
    let dir = fresh_temp("corrupt_dom_and_bench");
    fs::write(dir.join("broken.rbxl"), [0x00u8, 0xFF, 0x13, 0x37, 0x42]).unwrap();
    fs::write(
        dir.join("default.project.json"),
        r#"{"name":"BadDom","tree":{"$className":"DataModel","ServerStorage":{"$className":"ServerStorage","Model":{"$path":"broken.rbxl"}}}}"#,
    )
    .unwrap();
    fs::write(
        dir.join("noop.spec.luau"),
        r#"describe("noop", function() test("ok", function() end) end)"#,
    )
    .unwrap();

    let bad_dom = Command::new(bin_path())
        .arg(&dir)
        .output()
        .expect("run corrupt rbxl");
    assert!(!bad_dom.status.success());
    let stderr = String::from_utf8_lossy(&bad_dom.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "panicked on bad rbxl: {stderr}"
    );

    let bench_dir = fresh_temp("chaos_bench");
    fs::write(
        bench_dir.join("hostile.bench.luau"),
        r#"describe("Hostile Bench", function()
	bench("throws during warmup", function()
		error("kaboom warmup")
	end, { iterations = 5 })

	local count = 0
	bench("throws mid-measurement", function()
		count += 1
		if count > 20 then
			error("kaboom mid-run")
		end
	end, { warmup = 5, iterations = 30 })

	bench("sub-microsecond empty loop", function() end, { iterations = 100 })
end)"#,
    )
    .unwrap();

    let bench_out = Command::new(bin_path())
        .arg("bench")
        .arg(&bench_dir)
        .arg("--json")
        .output()
        .expect("run hostile bench");
    assert!(!bench_out.status.success());
    assert!(!String::from_utf8_lossy(&bench_out.stderr).contains("panicked at"));
    let parsed: serde_json::Value =
        serde_json::from_slice(&bench_out.stdout).expect("valid bench json even with errors");
    let list = parsed["benchmarks"].as_array().unwrap();
    assert_eq!(list.len(), 3);
    assert!(list[0]["error"].as_str().unwrap().contains("kaboom warmup"));
    assert!(
        list[1]["error"]
            .as_str()
            .unwrap()
            .contains("kaboom mid-run")
    );
    assert!(list[2]["error"].is_null());

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&bench_dir);
}
