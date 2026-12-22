//! Checks that code sees the same behaviour in rbxtest as in Roblox. The cases are the spec
//! files in `tests/roblox`; what needs a project or a failing test is written out here.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use rbx_dom_weak::types::{CFrame, Matrix3, Vector3};
use rbx_dom_weak::{InstanceBuilder, WeakDom};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(path: &Path, arguments: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_rbxtest"))
        .args(arguments)
        .arg("--json")
        .current_dir(path)
        .output()
        .expect("run rbxtest");
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{error}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbxtest_behaviour_{name}"));
    let _ = fs::remove_dir_all(&dir);
    for (path, content) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    dir
}

fn assert_passes(report: &Value, at_least: u64) {
    assert_eq!(report["failed"], 0, "{:#}", report["diagnostics"]);
    assert!(report["passed"].as_u64() >= Some(at_least), "{report:#}");
}

/// The message of each failed test, in order.
fn failures(report: &Value) -> Vec<(String, String)> {
    let cases = report["files"][0]["cases"].as_array().unwrap();
    cases
        .iter()
        .filter(|case| case["status"] != "pass")
        .map(|case| {
            let text = |key: &str| case[key].as_str().unwrap_or_default().to_owned();
            (text("name"), text("error"))
        })
        .collect()
}

#[test]
fn spec_files_pass() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/roblox");
    let report = run(&root, &[]);
    assert_passes(&report, 81);
    assert_eq!(report["files"].as_array().unwrap().len(), 6, "{report:#}");
}

#[test]
fn errors_nobody_catches_fail_the_test() {
    let dir = project(
        "background",
        &[(
            "a.spec.luau",
            r#"
test("in a thread", function()
	task.spawn(function() error("lost in a thread") end)
end)
test("in an event handler", function()
	local event = Instance.new("BindableEvent")
	event.Event:Connect(function() error("lost in a handler") end)
	event:Fire()
end)
test("after a wait", function()
	task.delay(1, function() error("lost later") end)
	task.wait(2)
end)
test("while the clock moves", function()
	task.delay(1, function() error("lost by the clock") end)
	sandbox.Clock:Advance(2)
end)
test("waits for something that never comes", function()
	Instance.new("BindableEvent").Event:Wait()
end)
test("a clean test stays clean", function() end)
"#,
        )],
    );
    let failed = failures(&run(&dir, &[]));
    let expected = [
        ("in a thread", "lost in a thread"),
        ("in an event handler", "lost in a handler"),
        ("after a wait", "lost later"),
        ("while the clock moves", "lost by the clock"),
        ("waits for something that never comes", "Still waiting"),
    ];
    assert_eq!(failed.len(), expected.len(), "{failed:#?}");
    for ((name, error), (expected_name, text)) in failed.iter().zip(expected) {
        assert_eq!(name, expected_name);
        assert!(error.contains(text), "{name}: {error}");
    }
}

#[test]
fn a_full_heap_is_reported_as_such() {
    let dir = project(
        "heap",
        &[(
            "a.spec.luau",
            r#"
test("big strings", function()
	local t = {}
	while true do table.insert(t, string.rep("x", 1e6) .. #t) end
end)
test("small tables", function()
	local t = {}
	while true do table.insert(t, { #t, {} }) end
end)
test("the next test runs", function() end)
"#,
        )],
    );
    let failed = failures(&run(&dir, &["--max-memory-mb", "64"]));
    assert_eq!(failed.len(), 2, "{failed:#?}");
    for (name, error) in &failed {
        assert!(error.contains("memory limit exceeded"), "{name}: {error}");
    }
}

#[test]
fn type_definitions_know_every_matcher() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
    let types = read("types/rbxtest.d.luau");
    // luau-lsp rejects the whole file for this.
    assert!(!types.contains("declare type"));
    for line in read("luau/test_api.luau").lines() {
        if let Some(rest) = line.trim().strip_prefix("function matchers.") {
            let name = rest.split('(').next().unwrap();
            assert!(types.contains(&format!("\t{name}: (")), "{name}");
        }
    }
}

#[test]
fn jest_mocks_replace_modules() {
    let dir = project(
        "jest_modules",
        &[
            (
                "default.project.json",
                r#"{ "name": "jest", "tree": { "$className": "DataModel", "ReplicatedStorage": { "$path": "src" } } }"#,
            ),
            ("src/Prices.luau", "return { sword = 100 }"),
            (
                "src/Shop.luau",
                "local Prices = require(script.Parent.Prices)\nreturn { cost = function(item) return Prices[item] end }",
            ),
            (
                "src/__tests__/Shop.test.luau",
                r#"
local JestGlobals = require(script.Parent.JestGlobals)
local it, expect, jest = JestGlobals.it, JestGlobals.expect, JestGlobals.jest
local Source = script.Parent.Parent

it("uses the mocked module", function()
	jest.mock(Source.Prices, function() return { sword = 1 } end)
	jest.resetModules()
	expect(require(Source.Shop).cost("sword")).toBe(1)
	expect(jest.requireActual(Source.Prices).sword).toBe(100)
	jest.unmock(Source.Prices)
	jest.resetModules()
	expect(require(Source.Shop).cost("sword")).toBe(100)
end)
"#,
            ),
            (
                "src/__tests__/JestGlobals.luau",
                "error('the installed package must not run')",
            ),
            // Not for Jest, so not for rbxtest either.
            ("src/other.test.luau", "error('another runner')"),
        ],
    );
    let report = run(&dir, &[]);
    assert_passes(&report, 1);
    assert_eq!(report["files"].as_array().unwrap().len(), 1, "{report:#}");
}

#[test]
fn chaos_reports_keys_that_a_data_store_drops() {
    let spec = r#"
test.chaos("mixed", {
	runs = 3, faults = false, SWITCH
	start = function()
		local store = game:GetService("DataStoreService"):GetDataStore("Data")
		game:GetService("Players").PlayerAdded:Connect(function(player)
			store:SetAsync(tostring(player.UserId), { "sword", "shield", coins = 5 })
		end)
	end,
	check = function() end,
})
"#;
    let on = project("dropped", &[("a.spec.luau", &spec.replace("SWITCH", ""))]);
    let failed = failures(&run(&on, &[]));
    assert_eq!(failed.len(), 1);
    assert!(failed[0].1.contains("value.coins is lost"), "{failed:#?}");

    let off = spec.replace("SWITCH", "lostUpdates = false,");
    let off = project("dropped_off", &[("a.spec.luau", &off)]);
    assert_passes(&run(&off, &[]), 1);
}

#[test]
fn unknown_members_can_be_allowed() {
    let spec = r#"
test("newer than rbxtest", function()
	local part: any = Instance.new("Part")
	expect(part.BrandNewProperty).toBeNil()
	part.BrandNewProperty = 5
	expect(part.BrandNewProperty).toBe(5)
	expect((Enum.Material :: any).BrandNewItem.Name).toBe("BrandNewItem")
	expect((Vector3.one :: any).BrandNewMember).toBeNil()
	expect(Instance.new("BrandNewClass" :: any).ClassName).toBe("BrandNewClass")
end)
"#;
    let strict = project("strict", &[("a.spec.luau", spec)]);
    assert!(
        failures(&run(&strict, &[]))[0]
            .1
            .contains("is not a valid member of Part")
    );
    let loose = project(
        "loose",
        &[
            ("a.spec.luau", spec),
            ("rbxtest.toml", "strict_instances = false\n"),
        ],
    );
    assert_passes(&run(&loose, &[]), 1);
}

#[test]
fn projects_keep_typed_values() {
    let dir = project(
        "typed",
        &[
            (
                "default.project.json",
                r#"{
	// Rojo allows comments and trailing commas.
	"name": "typed",
	"tree": {
		"$className": "DataModel",
		"Workspace": {
			"Door": {
				"$className": "Part",
				"$properties": {
					"Size": [2, 4, 6],
					"Color": [1, 0, 0],
					"Material": "Ice",
					"Anchored": true,
				},
			},
			"Kit": { "$path": "kit.rbxm" },
		},
		"ReplicatedStorage": { "$path": "src" },
	},
}"#,
            ),
            (
                ".luaurc",
                "{\n\t// where the code is\n\t\"aliases\": { \"code\": \"src\", },\n}",
            ),
            ("src/Shop.luau", "return { price = 5 }"),
            (
                "src/Shop.spec.luau",
                r#"
return function()
	it("reads the project tree", function()
		expect(require("@code/Shop").price).to.equal(5)
		local door = workspace.Door
		expect(door.Size).to.equal(Vector3.new(2, 4, 6))
		expect(door.Color).to.equal(Color3.new(1, 0, 0))
		expect(door.Material).to.equal(Enum.Material.Ice)
		expect(door.Anchored).to.equal(true)
	end)
	it("reads the model file", function()
		local kit = workspace.Kit
		expect(kit.PrimaryPart).to.equal(kit.Root)
		expect(kit.Root.Position).to.equal(Vector3.new(1, 2, 3))
		expect(kit.Root.CFrame.LookVector:FuzzyEq(-Vector3.xAxis, 1e-5)).to.equal(true)
	end)
end
"#,
            ),
        ],
    );
    let quarter_turn = Matrix3::new(
        Vector3::new(0.0, 0.0, 1.0),
        Vector3::new(0.0, 1.0, 0.0),
        Vector3::new(-1.0, 0.0, 0.0),
    );
    let root = InstanceBuilder::new("Part")
        .with_name("Root")
        .with_property(
            "CFrame",
            CFrame::new(Vector3::new(1.0, 2.0, 3.0), quarter_turn),
        );
    let kit = InstanceBuilder::new("Model")
        .with_name("Kit")
        .with_property("PrimaryPart", root.referent())
        .with_child(root);
    let dom = WeakDom::new(InstanceBuilder::new("DataModel").with_child(kit));
    let file = fs::File::create(dir.join("kit.rbxm")).unwrap();
    rbx_binary::to_writer(file, &dom, dom.root().children()).unwrap();

    assert_passes(&run(&dir, &[]), 2);
}
