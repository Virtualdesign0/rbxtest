#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rbxtest"))
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn runs_rpg_shop_example_with_coverage_lcov_and_junit() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples/rpg-shop");
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_cov");
    let _ = std::fs::remove_dir_all(&temp_dir);
    let lcov_path = temp_dir.join("lcov.info");
    let junit_path = temp_dir.join("junit.xml");

    let output = Command::new(bin_path())
        .arg("run")
        .arg(&example_dir)
        .arg("--coverage")
        .arg("--min-coverage")
        .arg("85")
        .arg("--lcov")
        .arg(&lcov_path)
        .arg("--junit")
        .arg(&junit_path)
        .arg("--json")
        .output()
        .expect("failed to execute rbxtest");

    assert!(
        output.status.success(),
        "rbxtest failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("valid json output");
    assert_eq!(json["passed"].as_u64(), Some(12));
    assert_eq!(json["failed"].as_u64(), Some(0));

    let lcov = std::fs::read_to_string(&lcov_path).expect("lcov.info generated");
    assert!(lcov.contains("SF:src/server/ShopService.luau"));
    assert!(lcov.contains("SF:src/server/PlayerDataService.luau"));
    assert!(lcov.contains("SF:src/server/PassiveIncomeService.luau"));
    assert!(lcov.contains("end_of_record"));

    let junit = std::fs::read_to_string(&junit_path).expect("junit.xml generated");
    assert!(junit.contains("<testsuites name=\"rbxtest\" tests=\"12\" failures=\"0\""));
    assert!(junit.contains("ShopService.spec.luau"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn ui_subcommand_help_is_available() {
    let output = Command::new(bin_path())
        .arg("ui")
        .arg("--help")
        .output()
        .expect("failed to run rbxtest ui --help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--no-watch"));
}

#[test]
fn bare_command_runs_cleanly_with_positional_filter_and_coverage() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples/rpg-shop");

    let output = Command::new(bin_path())
        .current_dir(&example_dir)
        .output()
        .expect("failed to run bare rbxtest");

    assert!(output.status.success());
    let stdout = strip_ansi(&String::from_utf8_lossy(&output.stdout));
    assert!(stdout.contains("12 passed"), "got: {stdout}");

    let filtered = Command::new(bin_path())
        .current_dir(&example_dir)
        .arg("VIP")
        .output()
        .expect("failed to run positional filter rbxtest VIP");
    assert!(filtered.status.success());
    let filtered_stdout = strip_ansi(&String::from_utf8_lossy(&filtered.stdout));
    assert!(
        filtered_stdout.contains("1 passed"),
        "got: {filtered_stdout}"
    );

    let cov = Command::new(bin_path())
        .current_dir(&example_dir)
        .arg("--coverage")
        .output()
        .expect("failed to run rbxtest --coverage");
    assert!(cov.status.success());
    let cov_stdout = strip_ansi(&String::from_utf8_lossy(&cov.stdout));
    assert!(cov_stdout.contains("All files"), "got: {cov_stdout}");
}

#[test]
fn init_scaffolds_spec_and_vscode_tasks() {
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_init");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let init_out = Command::new(bin_path())
        .arg("init")
        .arg(&temp_dir)
        .output()
        .expect("failed to run rbxtest init");
    assert!(init_out.status.success());
    assert!(temp_dir.join("tests/example.spec.luau").is_file());
    assert!(temp_dir.join(".vscode/tasks.json").is_file());

    let run_out = Command::new(bin_path())
        .arg("run")
        .arg(&temp_dir)
        .output()
        .expect("failed to run generated example spec");
    assert!(run_out.status.success());
    let stdout = strip_ansi(&String::from_utf8_lossy(&run_out.stdout));
    assert!(stdout.contains("1 passed"), "got: {stdout}");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn filter_selects_matching_tests() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples/rpg-shop");

    let output = Command::new(bin_path())
        .arg("run")
        .arg(&example_dir)
        .arg("--filter")
        .arg("VIP")
        .arg("--json")
        .output()
        .expect("failed to execute rbxtest");

    assert!(output.status.success());
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("valid json output");
    assert_eq!(json["passed"].as_u64(), Some(1));
    assert_eq!(json["failed"].as_u64(), Some(0));
}

#[test]
fn returns_nonzero_and_gha_annotations_on_failure() {
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_fail");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(
        temp_dir.join("failing.spec.luau"),
        r#"describe("Failure", function()
	test("fails clearly", function()
		expect(1 + 1).toBe(3)
	end)
end)"#,
    )
    .unwrap();

    let output = Command::new(bin_path())
        .arg("run")
        .arg(&temp_dir)
        .arg("--github-annotations")
        .output()
        .expect("failed to execute rbxtest");

    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Expected 3, received 2"));
    assert!(stdout.contains("::error file=failing.spec.luau,title=Failure > fails clearly::"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn fails_when_coverage_below_min_threshold() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples/rpg-shop");

    let output = Command::new(bin_path())
        .arg("run")
        .arg(&example_dir)
        .arg("--min-coverage")
        .arg("99.5")
        .output()
        .expect("failed to execute rbxtest");

    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Coverage threshold failed"));
}

#[test]
fn supports_non_rojo_roots_luaurc_aliases_and_extended_apis() {
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_universal");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(temp_dir.join("Source/Shared")).unwrap();
    std::fs::create_dir_all(temp_dir.join("Packages/Vendor")).unwrap();
    std::fs::create_dir_all(temp_dir.join("tests")).unwrap();

    std::fs::write(
        temp_dir.join("rbxtest.toml"),
        "min_coverage = 80.0\n[roots]\n\"ServerStorage.Source\" = \"Source\"\n",
    )
    .unwrap();

    std::fs::write(
        temp_dir.join(".luaurc"),
        r#"{ "aliases": { "shared": "Source/Shared", "pkg": "Packages" } }"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("Packages/Vendor/init.luau"),
        "return { Tag = 'vendor-lib' }\n",
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("Source/Shared/Loot.luau"),
        r#"local AnalyticsService = game:GetService("AnalyticsService")
local PolicyService = game:GetService("PolicyService")

local Loot = {}

function Loot.Roll(player, seed: number)
	local policy = PolicyService:GetPolicyInfoForPlayerAsync(player)
	if policy.ArePaidRandomItemsRestricted then
		return "Restricted", DateTime.now().UnixTimestamp
	end
	local rng = Random.new(seed)
	local value = rng:NextInteger(1, 100)
	AnalyticsService:LogCustomEvent(player, "LootRoll", value)
	return value, DateTime.now().UnixTimestamp
end

return Loot
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("tests/universal.spec.luau"),
        r#"describe("Universal Compatibility", function()
	test("supports rbxtest.toml roots, .luaurc aliases, Random, DateTime, Analytics, Policy, UIS", function()
		local vendor = require("@pkg/Vendor")
		expect(vendor.Tag).toBe("vendor-lib")

		local lootFromAlias = require("@shared/Loot")
		local lootFromRoot = require(game:GetService("ServerStorage").Source.Shared.Loot)
		expect(lootFromAlias).toBeDefined()
		expect(lootFromRoot).toBeDefined()

		local Players = game:GetService("Players")
		local AnalyticsService = game:GetService("AnalyticsService")
		local PolicyService = game:GetService("PolicyService")
		local UserInputService = game:GetService("UserInputService")

		local p = Players:Add("Tester", 77)
		local r1, ts1 = lootFromRoot.Roll(p, 42)
		sandbox.Clock:Advance(86400)
		local r2, ts2 = lootFromRoot.Roll(p, 42)

		expect(r1).toBe(r2)
		expect(ts2 - ts1).toBe(86400)
		expect(AnalyticsService:GetLoggedEvents()).toHaveLength(2)

		PolicyService:SetPolicyForPlayer(p, { ArePaidRandomItemsRestricted = true })
		local restricted = lootFromRoot.Roll(p, 42)
		expect(restricted).toBe("Restricted")

		local keyHit = false
		UserInputService.InputBegan:Connect(function(input)
			if input.KeyCode == Enum.KeyCode.E then
				keyHit = true
			end
		end)
		UserInputService:PressKey(Enum.KeyCode.E)
		expect(keyHit).toBe(true)
		expect(UserInputService:IsKeyDown(Enum.KeyCode.E)).toBe(true)
		UserInputService:ReleaseKey(Enum.KeyCode.E)
		expect(UserInputService:IsKeyDown(Enum.KeyCode.E)).toBe(false)
	end)
end)
"#,
    )
    .unwrap();

    let output = Command::new(bin_path())
        .arg("run")
        .arg(&temp_dir)
        .arg("--coverage")
        .arg("--json")
        .output()
        .expect("failed to execute rbxtest");

    assert!(
        output.status.success(),
        "universal test failed: {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("valid json output");
    assert_eq!(json["passed"].as_u64(), Some(1));
    assert_eq!(json["failed"].as_u64(), Some(0));

    let cov_files = json["coverage"]["files"].as_object().unwrap();
    assert!(cov_files.contains_key("Source/Shared/Loot.luau"));
    assert!(
        !cov_files.keys().any(|k| k.starts_with("Packages/")),
        "vendored Packages/ must be excluded from coverage by default"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn supports_testez_style_specs_and_cmdr_test_server_files() {
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_testez_cmdr");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(temp_dir.join("src")).unwrap();
    std::fs::create_dir_all(temp_dir.join("tests")).unwrap();

    std::fs::write(
        temp_dir.join("default.project.json"),
        r#"{
  "name": "MixedSuite",
  "tree": {
    "$className": "DataModel",
    "ServerStorage": {
      "$className": "ServerStorage",
      "Commands": {
        "$path": "src"
      }
    }
  }
}"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("src/DemoTest.luau"),
        "return { Name = \"demo-test\", Group = \"Test\" }\n",
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("src/DemoTestServer.luau"),
        r#"return function(Context)
	assert(Context.Executor ~= nil)
	return "demo-test: 2/2 passed\nPASS  executor exists\nPASS  math works"
end
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("tests/testez.spec.luau"),
        r#"return function()
	describe("TestEZ style", function()
		it("supports .to.equal and .to.be.ok", function()
			expect(2 + 2).to.equal(4)
			expect("hi").to.be.ok()
			expect("hi").to.be.a("string")
		end)
	end)
end
"#,
    )
    .unwrap();

    let output = Command::new(bin_path())
        .arg("run")
        .arg(&temp_dir)
        .arg("--json")
        .output()
        .expect("failed to execute rbxtest");

    assert!(
        output.status.success(),
        "mixed suite failed: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("pure valid json output");
    assert_eq!(json["passed"].as_u64(), Some(3));
    assert_eq!(json["failed"].as_u64(), Some(0));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn ai_mode_produces_classified_markdown_with_code_frames() {
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_ai_mode");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(
        temp_dir.join("diag.spec.luau"),
        r#"describe("Diagnostics", function()
	test("assert mismatch", function()
		expect(10).toBe(20)
	end)
	test("sandbox missing method", function()
		local p = Instance.new("Part")
		p:SomeStudioOnlyMethod()
	end)
end)"#,
    )
    .unwrap();

    let output = Command::new(bin_path())
        .arg("run")
        .arg(&temp_dir)
        .arg("--ai")
        .output()
        .expect("failed to execute rbxtest --ai");

    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("# rbxtest AI Diagnostic Report"));
    assert!(stdout.contains("## Actionable Failures (1)"));
    assert!(stdout.contains("[ASSERT] Diagnostics > assert mismatch"));
    assert!(stdout.contains("## Headless Sandbox Limitations (1)"));
    assert!(stdout.contains("[SANDBOX] Diagnostics > sandbox missing method"));
    assert!(stdout.contains("```luau"));

    let json_out = Command::new(bin_path())
        .arg("run")
        .arg(&temp_dir)
        .arg("--ai")
        .arg("--json")
        .output()
        .expect("failed to execute rbxtest --ai --json");
    let parsed: serde_json::Value =
        serde_json::from_slice(&json_out.stdout).expect("valid compact AI JSON");
    assert_eq!(parsed["diagnostics"].as_array().map(|a| a.len()), Some(2));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn snapshot_testing_and_colored_table_diffs() {
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_snapshots");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let spec = temp_dir.join("economy.spec.luau");
    std::fs::write(
        &spec,
        r#"describe("Economy", function()
	test("matches starter profile snapshot", function()
		expect({
			Coins = 100,
			Level = 1,
			Items = { "WoodenSword", "HealthPotion" },
		}).toMatchSnapshot()
	end)
end)"#,
    )
    .unwrap();

    let first = Command::new(bin_path())
        .arg(&temp_dir)
        // Writes new snapshots, which rbxtest refuses to do in CI.
        .env_remove("CI")
        .output()
        .expect("first snapshot run");
    assert!(
        first.status.success(),
        "initial snapshot write failed: {}",
        String::from_utf8_lossy(&first.stdout)
    );
    assert!(
        temp_dir
            .join("__snapshots__/economy.spec.luau.snap")
            .is_file()
    );

    let second = Command::new(bin_path())
        .arg(&temp_dir)
        .output()
        .expect("second snapshot run");
    assert!(second.status.success());

    std::fs::write(
        &spec,
        r#"describe("Economy", function()
	test("matches starter profile snapshot", function()
		expect({
			Coins = 250,
			Level = 1,
			Items = { "WoodenSword", "HealthPotion" },
		}).toMatchSnapshot()
	end)
	test("table diff on toEqual mismatch", function()
		expect({ Coins = 90, Name = "Hero" }).toEqual({ Coins = 100, Name = "Hero" })
	end)
end)"#,
    )
    .unwrap();

    let mismatch = Command::new(bin_path())
        .arg(&temp_dir)
        .output()
        .expect("mismatch snapshot run");
    assert!(!mismatch.status.success());
    let mismatch_out = strip_ansi(&String::from_utf8_lossy(&mismatch.stdout));
    assert!(mismatch_out.contains("- Snapshot"), "got: {mismatch_out}");
    assert!(mismatch_out.contains("+ Received"), "got: {mismatch_out}");
    assert!(mismatch_out.contains("Coins = 100"), "got: {mismatch_out}");
    assert!(mismatch_out.contains("Coins = 250"), "got: {mismatch_out}");
    assert!(mismatch_out.contains("- Expected"), "got: {mismatch_out}");

    std::fs::write(
        &spec,
        r#"describe("Economy", function()
	test("matches starter profile snapshot", function()
		expect({
			Coins = 250,
			Level = 1,
			Items = { "WoodenSword", "HealthPotion" },
		}).toMatchSnapshot()
	end)
end)"#,
    )
    .unwrap();

    let updated = Command::new(bin_path())
        .arg(&temp_dir)
        .arg("-u")
        .output()
        .expect("snapshot update run");
    assert!(updated.status.success());

    let verify_updated = Command::new(bin_path())
        .arg(&temp_dir)
        .output()
        .expect("verify updated snapshot");
    assert!(verify_updated.status.success());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn fault_injection_chaos_helpers_for_datastore_http_and_bind_to_close() {
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_chaos");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    std::fs::write(
        temp_dir.join("chaos.spec.luau"),
        r#"describe("Chaos & Fault Injection", function()
	test("simulates DataStore outages, throttles, latency, and async BindToClose", function()
		local DS = game:GetService("DataStoreService")
		local store = DS:GetDataStore("Profiles")

		DS:SimulateOutage(2)
		expect(function() store:GetAsync("p1") end).toThrow("503")
		expect(function() store:SetAsync("p1", { Coins = 10 }) end).toThrow("503")
		store:SetAsync("p1", { Coins = 10 })
		expect(DS:Peek("Profiles", "p1").Coins).toBe(10)

		DS:SimulateThrottle(1)
		expect(function() store:GetAsync("p1") end).toThrow("302")

		DS:SetBudget(0)
		expect(DS:GetRequestBudgetForRequestType()).toBe(0)
		DS:ClearFaults()
		expect(DS:GetRequestBudgetForRequestType()).toBe(100)

		DS:SimulateLatency(0.25)
		local flushed = false
		game:BindToClose(function()
			store:SetAsync("shutdown", { Saved = true })
			flushed = true
		end)
		sandbox.TriggerBindToClose()
		expect(flushed).toBe(true)
		expect(DS:Peek("Profiles", "shutdown").Saved).toBe(true)
	end)

	test("mocks HttpService routes, records requests, and simulates timeouts", function()
		local Http = game:GetService("HttpService")
		Http:MockRoute("https://api.example.com/status", { ok = true, version = 2 })
		Http:SimulateTimeout("api.example.com", 1)

		expect(function()
			Http:GetAsync("https://api.example.com/status")
		end).toThrow("Timedout")

		local body = Http:GetAsync("https://api.example.com/status")
		local decoded = Http:JSONDecode(body)
		expect(decoded.ok).toBe(true)
		expect(decoded.version).toBe(2)
		expect(Http:GetRequests()).toHaveLength(2)
	end)

	test("simulates MemoryStore outages", function()
		local MS = game:GetService("MemoryStoreService")
		local m = MS:GetSortedMap("Queue")
		MS:SimulateOutage(1, "MemoryStore overloaded")
		expect(function() m:SetAsync("k", 1, 60) end).toThrow("overloaded")
		expect(m:SetAsync("k", 1, 60)).toBe(true)
	end)
end)"#,
    )
    .unwrap();

    let output = Command::new(bin_path())
        .arg(&temp_dir)
        .arg("--json")
        .output()
        .expect("chaos test run");
    assert!(
        output.status.success(),
        "chaos test failed: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    assert_eq!(parsed["passed"].as_u64(), Some(3));
    assert_eq!(parsed["failed"].as_u64(), Some(0));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn benchmark_runner_and_baseline_regression_gate() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples/rpg-shop");
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_bench");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let baseline = temp_dir.join("baseline.json");

    let run = Command::new(bin_path())
        .arg("bench")
        .arg(&example_dir)
        .arg("--iterations")
        .arg("100")
        .arg("--save")
        .arg(&baseline)
        .arg("--json")
        .output()
        .expect("failed to execute rbxtest bench");

    assert!(
        run.status.success(),
        "bench failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&run.stdout).expect("valid bench json");
    let benches = parsed["benchmarks"].as_array().expect("benchmarks array");
    assert_eq!(benches.len(), 3);
    assert!(benches[0]["ops_per_sec"].as_f64().unwrap() > 0.0);
    assert!(baseline.is_file());

    let cmp = Command::new(bin_path())
        .arg("bench")
        .arg(&example_dir)
        .arg("--iterations")
        .arg("100")
        .arg("--compare")
        .arg(&baseline)
        .arg("--threshold")
        .arg("500")
        .output()
        .expect("failed to execute rbxtest bench --compare");
    assert!(cmp.status.success());
    let cmp_out = strip_ansi(&String::from_utf8_lossy(&cmp.stdout));
    assert!(cmp_out.contains("vs baseline"), "got: {cmp_out}");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn roblox_engine_fidelity_apis() {
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_fidelity");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    std::fs::write(
        temp_dir.join("fidelity.spec.luau"),
        r#"describe("Roblox Engine Fidelity", function()
	test("Enum:FromName, CFrame.fromAxisAngle/ToAxisAngle/Rotation/Lerp, and Vector3.x/y/z", function()
		expect(Enum.DeveloperMemoryTag:FromName("LuaHeap")).toBe(Enum.DeveloperMemoryTag.LuaHeap)
		expect(Enum.DeveloperMemoryTag:FromName("NoSuchTagXYZ")).toBeNil()
		expect(Enum.KeyCode:FromName("Space")).toBe(Enum.KeyCode.Space)

		local v = Vector3.new(3, 4, 5)
		expect(v.x).toBe(3)
		expect(v.y).toBe(4)
		expect(v.z).toBe(5)

		local rot = CFrame.fromAxisAngle(Vector3.yAxis, math.pi / 2)
		local axis, angle = rot:ToAxisAngle()
		expect(axis.Y).toBeCloseTo(1, 3)
		expect(angle).toBeCloseTo(math.pi / 2, 3)

		local shifted = CFrame.new(10, 0, 0) * rot
		expect(shifted.Rotation.Position).toEqual(Vector3.zero)
		local mid = CFrame.identity:Lerp(shifted, 0.5)
		expect(mid.Position.X).toBeCloseTo(5, 3)
	end)

	test("Destroy locks Parent, Archivable controls Clone, and Humanoid unequips to Backpack", function()
		local folder = Instance.new("Folder")
		local part = Instance.new("Part", folder)
		part:Destroy()
		expect(part.Parent).toBeNil()
		expect(function() part.Parent = folder end).toThrow("locked")

		local model = Instance.new("Model")
		local keep = Instance.new("Part", model)
		keep.Name = "Keep"
		local skip = Instance.new("Part", model)
		skip.Name = "Skip"
		skip.Archivable = false
		local copy = model:Clone()
		expect(copy:FindFirstChild("Keep")).toBeDefined()
		expect(copy:FindFirstChild("Skip")).toBeNil()

		local Players = game:GetService("Players")
		local p = Players:Add("Knight", 7)
		local char = p:SpawnCharacter()
		local hum = char:FindFirstChildOfClass("Humanoid")
		local sword = Instance.new("Tool")
		sword.Name = "Sword"
		hum:EquipTool(sword)
		expect(sword.Parent).toBe(char)
		hum:UnequipTools()
		expect(sword.Parent).toBe(p.Backpack)
	end)

	test("LogService.MessageOut captures print/warn and ProximityPrompt has Triggered", function()
		local LogService = game:GetService("LogService")
		local seen = {}
		local conn = LogService.MessageOut:Connect(function(msg)
			table.insert(seen, msg)
		end)
		print("hello sandbox log")
		conn:Disconnect()
		expect(seen).toContain("hello sandbox log")

		local prompt = Instance.new("ProximityPrompt")
		local fired = false
		prompt.Triggered:Connect(function() fired = true end)
		prompt.Triggered:Fire()
		expect(fired).toBe(true)
	end)
end)"#,
    )
    .unwrap();

    let output = Command::new(bin_path())
        .arg(&temp_dir)
        .arg("--json")
        .output()
        .expect("fidelity test run");
    assert!(
        output.status.success(),
        "fidelity test failed: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    assert_eq!(parsed["passed"].as_u64(), Some(3));
    assert_eq!(parsed["failed"].as_u64(), Some(0));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn property_based_fuzzing_finds_and_shrinks_counterexamples() {
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_prop_fuzz");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    std::fs::write(
        temp_dir.join("fuzz.spec.luau"),
        r#"--!strict
describe("Property Fuzzing", function()
	test.prop("addition is commutative across ints", {
		a = arb.int(-500, 500),
		b = arb.int(-500, 500),
	}, function(s)
		expect(s.a + s.b).toBe(s.b + s.a)
	end, { runs = 50, seed = 42 })

	test.prop("catches negative quantity purchase exploit and shrinks counterexample", {
		coins = arb.int(0, 1000),
		qty = arb.int(-50, 50),
	}, function(s)
		local cost = s.qty * 10
		local after = s.coins - cost
		expect(after).toBeLessThanOrEqual(s.coins)
	end, { runs = 80, seed = 99 })
end)"#,
    )
    .unwrap();

    let output = Command::new(bin_path())
        .arg(&temp_dir)
        .output()
        .expect("failed to run prop fuzz test");
    assert!(!output.status.success());
    let stdout = strip_ansi(&String::from_utf8_lossy(&output.stdout));
    assert!(stdout.contains("1 passed"), "got: {stdout}");
    assert!(stdout.contains("Property failed"), "got: {stdout}");
    assert!(stdout.contains("Counterexample:"), "got: {stdout}");
    assert!(
        stdout.contains("qty = -1"),
        "expected shrunk qty=-1, got: {stdout}"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn mcp_stdio_server_runs_tests_coverage_and_benchmarks() {
    use std::io::Write;
    use std::process::Stdio;

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples/rpg-shop");

    let mut child = Command::new(bin_path())
        .arg("mcp")
        .arg(&example_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn rbxtest mcp");

    {
        let stdin = child.stdin.as_mut().expect("mcp stdin");
        let requests = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_tests","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"run_tests","arguments":{"coverage":true}}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_coverage","arguments":{"limit":5}}}"#,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"run_benchmarks","arguments":{"iterations":40}}}"#,
        ];
        for req in requests {
            writeln!(stdin, "{req}").expect("write mcp req");
        }
    }

    let output = child.wait_with_output().expect("wait for mcp exit");
    assert!(
        output.status.success(),
        "mcp stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<serde_json::Value> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid jsonrpc line"))
        .collect();
    assert_eq!(lines.len(), 6);
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "rbxtest");
    assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 4);

    let list_text = lines[2]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(list_text.contains("ShopService.spec.luau"));
    assert!(list_text.contains("ShopService.bench.luau"));

    let run_text = lines[3]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(run_text.contains("Status: PASS"));
    assert!(run_text.contains("12 passed"));

    let cov_text = lines[4]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(cov_text.contains("total_percent"));

    let bench_text = lines[5]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(bench_text.contains("ops_per_sec"));
}

#[test]
fn pesde_packages_and_strict_init_scaffolding() {
    let temp_dir = std::env::temp_dir().join("rbxtest_integration_pesde_init");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(temp_dir.join("luau_packages")).unwrap();

    std::fs::write(
        temp_dir.join("pesde.toml"),
        "name = \"dev/demo\"\nversion = \"0.1.0\"\n[dependencies]\nsignal_lib = { name = \"demo/signal\", version = \"^1.0.0\" }\n",
    )
    .unwrap();
    std::fs::write(
        temp_dir.join("luau_packages/signal_lib.luau"),
        "return { Ready = true }\n",
    )
    .unwrap();

    let init = Command::new(bin_path())
        .arg("init")
        .arg(&temp_dir)
        .output()
        .expect("rbxtest init failed");
    assert!(init.status.success());
    assert!(temp_dir.join("types/rbxtest.d.luau").is_file());
    assert!(temp_dir.join(".luaurc").is_file());
    assert!(temp_dir.join(".vscode/settings.json").is_file());

    let spec_src = std::fs::read_to_string(temp_dir.join("tests/example.spec.luau")).unwrap();
    assert!(spec_src.starts_with("--!strict"));

    std::fs::write(
        temp_dir.join("tests/pesde.spec.luau"),
        r#"--!strict
describe("Pesde Resolution", function()
	test("requires pesde dependency via alias", function()
		local lib = require("@signal_lib")
		expect(lib.Ready).toBe(true)
	end)
end)"#,
    )
    .unwrap();

    let run = Command::new(bin_path())
        .arg(&temp_dir)
        .arg("--json")
        .output()
        .expect("run pesde spec failed");
    assert!(
        run.status.success(),
        "pesde spec failed: {}",
        String::from_utf8_lossy(&run.stdout)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&run.stdout).expect("valid json");
    assert_eq!(parsed["passed"].as_u64(), Some(2));
    assert_eq!(parsed["failed"].as_u64(), Some(0));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn doctor_completions_and_open_cloud_dry_run_work_cleanly() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples/rpg-shop");

    let doc = Command::new(bin_path())
        .arg("doctor")
        .arg(&example_dir)
        .arg("--json")
        .output()
        .expect("rbxtest doctor failed");
    assert!(doc.status.success());
    let doc_json: serde_json::Value =
        serde_json::from_slice(&doc.stdout).expect("valid doctor json");
    assert_eq!(doc_json["healthy"], true);

    for (shell, expected) in [
        ("zsh", "#compdef rbxtest"),
        ("bash", "complete -F _rbxtest_completions rbxtest"),
        ("fish", "complete -c rbxtest"),
        ("powershell", "Register-ArgumentCompleter"),
    ] {
        let comp = Command::new(bin_path())
            .arg("completions")
            .arg(shell)
            .output()
            .expect("completions failed");
        assert!(comp.status.success());
        let text = String::from_utf8_lossy(&comp.stdout);
        assert!(text.contains(expected), "shell {shell} got: {text}");
    }

    let temp_dir = std::env::temp_dir().join("rbxtest_integration_cloud_dry");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(
        temp_dir.join("studio_only.spec.luau"),
        r#"describe("StudioOnly", function()
	test("needs live engine method", function()
		local p = Instance.new("Part")
		p:SomeStudioOnlyMethod()
	end)
end)"#,
    )
    .unwrap();

    let dry = Command::new(bin_path())
        .arg(&temp_dir)
        .arg("--cloud-dry-run")
        .arg("--universe-id")
        .arg("111222")
        .arg("--place-id")
        .arg("333444")
        .output()
        .expect("cloud dry run failed");
    let stdout = strip_ansi(&String::from_utf8_lossy(&dry.stdout));
    assert!(stdout.contains("CLOUD DRY-RUN"), "got: {stdout}");
    assert!(
        stdout.contains("universes/111222/places/333444/luau-execution-session-tasks"),
        "got: {stdout}"
    );
    assert!(stdout.contains("studio_only.spec.luau"), "got: {stdout}");

    let _ = std::fs::remove_dir_all(&temp_dir);
}
