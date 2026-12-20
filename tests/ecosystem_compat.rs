#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use rbxtest::project::{dom::load_dom_bytes, relative_posix_path};
use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rbxtest"))
}

fn fresh_temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbxtest_eco_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn mcp_per_run_vm_limits_never_leak_across_calls() {
    let dir = fresh_temp("mcp_limits_isolation");
    fs::write(
        dir.join("tight.spec.luau"),
        r##"
describe("Tight", function()
	test("triggers memory limit when capped", function()
		local t = {}
		local i = 0
		while true do
			i += 1
			t[i] = string.rep("B", 256 * 1024) .. tostring(i)
		end
	end)
end)
"##,
    )
    .unwrap();
    fs::write(
        dir.join("normal.spec.luau"),
        r##"
describe("Normal", function()
	test("allocates 24 MB and runs fine with default limits", function()
		local chunks = {}
		for i = 1, 96 do
			chunks[i] = string.rep("C", 256 * 1024) .. tostring(i)
		end
		expect(#chunks).toBe(96)
	end)
end)
"##,
    )
    .unwrap();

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
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"run_tests","arguments":{{"filter":"tight","timeout_ms":500,"max_memory_mb":16}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"run_tests","arguments":{{"filter":"normal"}}}}}}"#
        )
        .unwrap();
        stdin.flush().unwrap();
    }

    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let lines: Vec<Value> = BufReader::new(out.stdout.as_slice())
        .lines()
        .map(|l| serde_json::from_str(&l.unwrap()).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    let r1 = lines[0]["result"]["content"][0]["text"].as_str().unwrap();
    let r2 = lines[1]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        r1.contains("rbxtest: memory limit exceeded"),
        "expected tight call to hit 16 MB limit, got:\n{r1}"
    );
    assert!(
        r2.contains("Status: PASS"),
        "expected second MCP call to use default 512 MB limit without state leak, got:\n{r2}"
    );
}

#[test]
fn ecosystem_classic_testez_bdd_project() {
    let dir = fresh_temp("testez_bdd");
    fs::create_dir_all(dir.join("src/shared")).unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::write(
        dir.join("default.project.json"),
        r#"{"name":"TestEzApp","tree":{"$className":"DataModel","ReplicatedStorage":{"$className":"ReplicatedStorage","Shared":{"$path":"src/shared"}}}}"#,
    )
    .unwrap();
    fs::write(
        dir.join("src/shared/MathUtil.luau"),
        r##"
local MathUtil = {}
function MathUtil.Lerp(a, b, t)
	return a + (b - a) * t
end
function MathUtil.Divide(a, b)
	assert(b ~= 0, "division by zero")
	return a / b
end
return MathUtil
"##,
    )
    .unwrap();
    fs::write(
        dir.join("tests/MathUtil.spec.luau"),
        r##"
return function()
	local MathUtil = require("ReplicatedStorage.Shared.MathUtil")
	describe("MathUtil (TestEZ style)", function()
		local base = 0
		beforeAll(function()
			base = 10
		end)
		beforeEach(function()
			base += 1
		end)
		afterEach(function()
			base -= 1
		end)
		it("lerps accurately", function()
			expect(MathUtil.Lerp(base, 20, 0.5)).to.be.near(15.5, 1e-4)
			expect(MathUtil.Lerp(0, 10, 1)).to.equal(10)
			expect(MathUtil.Lerp(0, 1, 0)).to.be.a("number")
		end)
		it("throws on zero divisor", function()
			expect(function()
				MathUtil.Divide(10, 0)
			end).to.throw("division by zero")
		end)
		it("supports negated matchers", function()
			expect(nil).never.to.be.ok()
			expect(false).never.toBeTruthy()
		end)
	end)
end
"##,
    )
    .unwrap();

    let out = Command::new(bin_path())
        .arg(&dir)
        .args(["--coverage", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["passed"].as_u64(), Some(3));
    assert_eq!(parsed["failed"].as_u64(), Some(0));
}

#[test]
fn ecosystem_pesde_luaurc_strict_string_require_project() {
    let dir = fresh_temp("pesde_luaurc");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("luau_packages/fmt")).unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::write(
        dir.join("pesde.toml"),
        "name = \"studio/demo\"\nversion = \"0.1.0\"\nenvironment = \"roblox\"\n",
    )
    .unwrap();
    fs::write(
        dir.join(".luaurc"),
        r#"{"languageMode":"strict","aliases":{"src":"src","fmt":"luau_packages/fmt"}}"#,
    )
    .unwrap();
    fs::write(
        dir.join("rbxtest.toml"),
        "timeout_ms = 5000\nmax_memory_mb = 64\nmin_coverage = 80\n[roots]\n\"ReplicatedStorage.Src\" = \"src\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("luau_packages/fmt/init.luau"),
        "--!strict\nreturn function(tag: string, v: number): string\n\treturn tag .. \":\" .. tostring(v)\nend\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/Badge.luau"),
        "--!strict\nlocal fmt = require(\"@fmt\")\nlocal Badge = {}\nfunction Badge.Format(level: number): string\n\treturn fmt(\"LV\", level)\nend\nreturn Badge\n",
    )
    .unwrap();
    fs::write(
        dir.join("tests/Badge.spec.luau"),
        "--!strict\nlocal Badge = require(\"@src/Badge\")\ndescribe(\"PesdeBadge\", function()\n\ttest(\"formats level with aliased package\", function()\n\t\texpect(Badge.Format(9)).toBe(\"LV:9\")\n\tend)\nend)\n",
    )
    .unwrap();

    let out = Command::new(bin_path())
        .arg(&dir)
        .args(["--coverage", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["passed"].as_u64(), Some(1));
    assert_eq!(parsed["failed"].as_u64(), Some(0));
}

#[test]
fn ecosystem_ecs_signals_async_dual_context_game() {
    let dir = fresh_temp("ecs_async_game");
    fs::write(
        dir.join("game_loop.spec.luau"),
        r##"
describe("ECS & Async Game Loop", function()
	test("simulates entities, Heartbeat, BindToRenderStep, Tween, Debris, and Client/Server", function()
		local env = sandbox.create()
		local entities = {}
		local function spawnEntity(pos)
			local e = { pos = pos, vel = Vector3.new(10, 0, 0) }
			table.insert(entities, e)
			return e
		end

		local e1 = spawnEntity(Vector3.zero)
		env.RunService.Heartbeat:Connect(function(dt)
			for _, e in ipairs(entities) do
				e.pos += e.vel * dt
			end
		end)

		local order = {}
		env.RunService:BindToRenderStep("B", 2, function()
			table.insert(order, "B")
		end)
		env.RunService:BindToRenderStep("A", 1, function()
			table.insert(order, "A")
		end)
		env.Clock:Advance(1.0, 1 / 60)
		expect(e1.pos.X).toBeCloseTo(10, 2)
		expect(order[1]).toBe("A")
		expect(order[2]).toBe("B")

		local p = env.Instance.new("Part")
		p.Parent = env.workspace
		env.CollectionService:AddTag(p, "Enemy")
		expect(#env.CollectionService:GetTagged("Enemy")).toBe(1)
		env.game:GetService("Debris"):AddItem(p, 0.5)
		env.Clock:Advance(0.6)
		expect(#env.CollectionService:GetTagged("Enemy")).toBe(0)

		local player = env.Players:Add("Pilot", 77)
		local client = env:CreateClient(player)
		local remote = env.Instance.new("RemoteEvent")
		remote.Name = "Ping"
		remote.Parent = env.ReplicatedStorage
		local gotFrom = nil
		remote.OnServerEvent:Connect(function(sender)
			gotFrom = sender
		end)
		client.game:GetService("ReplicatedStorage"):FindFirstChild("Ping"):FireServer()
		expect(gotFrom).toBe(player)
	end)
end)
"##,
    )
    .unwrap();

    let out = Command::new(bin_path())
        .arg(&dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["passed"].as_u64(), Some(1));
    assert_eq!(parsed["failed"].as_u64(), Some(0));
}

#[test]
fn ecosystem_rbxmx_dom_project_reports_and_panic_shield() {
    let dir = fresh_temp("rbxmx_project");
    let rbxmx = r#"<roblox xmlns:xmime="http://www.w3.org/2005/05/xmlmime" version="4">
	<Item class="Folder" referent="RBX0">
		<Properties>
			<string name="Name">SharedKit</string>
		</Properties>
		<Item class="ModuleScript" referent="RBX1">
			<Properties>
				<string name="Name">Adder</string>
				<ProtectedString name="Source"><![CDATA[return function(a, b) return a + b end]]></ProtectedString>
			</Properties>
		</Item>
	</Item>
</roblox>"#;
    let model_path = dir.join("kit.rbxmx");
    fs::write(&model_path, rbxmx).unwrap();
    fs::write(
        dir.join("kit.spec.luau"),
        r##"
describe("RBXMX DOM", function()
	test("requires ModuleScript hydrated from .rbxmx XML", function()
		local Adder = require("ReplicatedStorage.SharedKit.Adder")
		expect(Adder(19, 23)).toBe(42)
	end)
end)
"##,
    )
    .unwrap();

    let html = dir.join("out.html");
    let lcov = dir.join("lcov.info");
    let junit = dir.join("junit.xml");
    let out = Command::new(bin_path())
        .arg(&dir)
        .args([
            "--project",
            model_path.to_str().unwrap(),
            "--coverage",
            "--html",
            html.to_str().unwrap(),
            "--lcov",
            lcov.to_str().unwrap(),
            "--junit",
            junit.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(html.is_file());
    assert!(lcov.is_file());
    assert!(junit.is_file());

    let corrupt_header =
        b"<roblox!\x89\xff\x0d\x0a\x1a\x0a\x00\x00\xff\xff\xff\xff\xff\xff\xff\xff";
    assert!(load_dom_bytes(corrupt_header, "rbxl", "corrupt.rbxl").is_err());

    let rel = relative_posix_path(
        Path::new(r"\\?\C:\Users\dev\game\src\Shop.luau"),
        Path::new(r"\\?\C:\Users\dev\game"),
    );
    assert_eq!(rel, "src/Shop.luau");
}

#[test]
fn direct_rbxlx_place_runs_in_dom_specs_coverage_and_html_without_disk_specs() {
    let dir = fresh_temp("direct_rbxlx_specs");
    let rbxlx = r#"<roblox xmlns:xmime="http://www.w3.org/2005/05/xmlmime" version="4">
	<Item class="ServerStorage" referent="RBX0">
		<Properties><string name="Name">ServerStorage</string></Properties>
		<Item class="ModuleScript" referent="RBX1">
			<Properties>
				<string name="Name">Shop</string>
				<string name="Source">return { Buy = function(coins, price) return coins - price end }</string>
			</Properties>
		</Item>
		<Item class="ModuleScript" referent="RBX2">
			<Properties>
				<string name="Name">Shop.spec</string>
				<string name="Source"><![CDATA[
local Shop = require(script.Parent.Shop)
describe("Shop in rbxlx", function()
	test("subtracts price using script.Parent require", function()
		expect(Shop.Buy(100, 35)).toBe(65)
	end)
end)
]]></string>
			</Properties>
		</Item>
	</Item>
</roblox>"#;
    let place_path = dir.join("place.rbxlx");
    fs::write(&place_path, rbxlx).unwrap();
    let html = dir.join("report.html");

    let out = Command::new(bin_path())
        .arg(&place_path)
        .args(["--coverage", "--html", html.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["passed"], 1);
    assert_eq!(json["failed"], 0);
    assert!(json["coverage"]["files"]["place.rbxlx::ServerStorage/Shop"].is_object());
    assert!(html.is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn direct_rbxmx_model_runs_in_dom_spec_and_bench_and_formats_rerun_cmd() {
    let dir = fresh_temp("direct_rbxmx_model");
    let rbxmx = r#"<roblox xmlns:xmime="http://www.w3.org/2005/05/xmlmime" version="4">
	<Item class="Folder" referent="RBX0">
		<Properties><string name="Name">Kit</string></Properties>
		<Item class="ModuleScript" referent="RBX1">
			<Properties>
				<string name="Name">Math</string>
				<string name="Source">return { Add = function(a, b) return a + b end }</string>
			</Properties>
		</Item>
		<Item class="ModuleScript" referent="RBX2">
			<Properties>
				<string name="Name">Math.spec</string>
				<string name="Source"><![CDATA[
local Math = require(script.Parent.Math)
describe("Math", function()
	test("adds numbers", function()
		expect(Math.Add(2, 5)).toBe(7)
	end)
end)
]]></string>
			</Properties>
		</Item>
		<Item class="ModuleScript" referent="RBX3">
			<Properties>
				<string name="Name">Math.bench</string>
				<string name="Source"><![CDATA[
local Math = require(script.Parent.Math)
describe("Math bench", function()
	bench("add", function()
		Math.Add(2, 5)
	end)
end)
]]></string>
			</Properties>
		</Item>
	</Item>
</roblox>"#;
    let model_path = dir.join("kit.rbxmx");
    fs::write(&model_path, rbxmx).unwrap();

    let test_out = Command::new(bin_path()).arg(&model_path).output().unwrap();
    assert!(
        test_out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&test_out.stdout),
        String::from_utf8_lossy(&test_out.stderr)
    );

    let bench_out = Command::new(bin_path())
        .args([
            "bench",
            model_path.to_str().unwrap(),
            "--iterations",
            "10",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        bench_out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&bench_out.stdout),
        String::from_utf8_lossy(&bench_out.stderr)
    );
    let bench_json: Value = serde_json::from_slice(&bench_out.stdout).unwrap();
    assert_eq!(bench_json["benchmarks"].as_array().unwrap().len(), 1);

    let fail_rbxmx = r#"<roblox xmlns:xmime="http://www.w3.org/2005/05/xmlmime" version="4">
	<Item class="ModuleScript" referent="RBX0">
		<Properties>
			<string name="Name">Bad.spec</string>
			<string name="Source"><![CDATA[
describe("Bad", function()
	test("fails clearly", function()
		expect(1).toBe(2)
	end)
end)
]]></string>
		</Properties>
	</Item>
</roblox>"#;
    let fail_path = dir.join("failing.rbxmx");
    fs::write(&fail_path, fail_rbxmx).unwrap();
    let fail_out = Command::new(bin_path())
        .arg(&fail_path)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!fail_out.status.success());
    let fail_json: Value = serde_json::from_slice(&fail_out.stdout).unwrap();
    let rerun = fail_json["diagnostics"][0]["rerun_cmd"]
        .as_str()
        .unwrap_or("");
    assert!(
        rerun.contains("failing.rbxmx --filter"),
        "unexpected rerun_cmd={rerun}"
    );
    let _ = fs::remove_dir_all(&dir);
}
