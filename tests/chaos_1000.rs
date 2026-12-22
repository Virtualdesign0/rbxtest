#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rbxtest"))
}

fn fresh_temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbxtest_chaos1k_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn chaos_350_roblox_datatypes_instances_services_and_scheduler_fuzz() {
    let dir = fresh_temp("350_sandbox_fuzz");
    fs::write(
        dir.join("sandbox_chaos_350.spec.luau"),
        r##"--!strict
describe("350+ Sandbox Chaos Scenarios", function()
	test("120 degenerate & randomized Datatype operations (CFrame, Vector3, Color3, Random, DateTime)", function()
		local state = 0x13579BDF
		local function nextNum()
			state = bit32.bxor(state, bit32.lshift(state, 13))
			state = bit32.bxor(state, bit32.rshift(state, 17))
			state = bit32.bxor(state, bit32.lshift(state, 5))
			return state / 4294967296
		end

		local edgeVecs = {
			Vector3.zero,
			Vector3.one,
			Vector3.new(0, 1, 0),
			Vector3.new(0, -1, 0),
			Vector3.new(1e-12, 0, 0),
			Vector3.new(1e6, -1e6, 0.5),
			Vector3.new(-0, 0, 0),
		}

		for i = 1, 60 do
			local a = edgeVecs[((i - 1) % #edgeVecs) + 1]
			local b = edgeVecs[((i * 3) % #edgeVecs) + 1]
			local cf = CFrame.lookAt(a, b)
			if a == b then
				expect(cf.LookVector.Magnitude).toBeCloseTo(1, 3)
			end
			local inv = cf:Inverse()
			local _ = cf * inv
			local axis, angle = cf:ToAxisAngle()
			expect(typeof(axis)).toBe("Vector3")
			expect(type(angle)).toBe("number")
			local rebuilt = CFrame.fromAxisAngle(a, (nextNum() - 0.5) * 20)
			local lerped = cf:Lerp(rebuilt, nextNum())
			expect(typeof(lerped)).toBe("CFrame")
			local rx, ry, rz = lerped:ToOrientation()
			expect(type(rx) == "number" and type(ry) == "number" and type(rz) == "number").toBe(true)
			local _ = CFrame.fromEulerAnglesYXZ(rx, ry, rz)
		end

		local hexCases = { "", "#", "FFF", "FFFFFF", "#ff00aa", "ZZZZZZ", "#1234567890", "000000" }
		for i = 1, 30 do
			local hex = hexCases[((i - 1) % #hexCases) + 1]
			local isValid = hex == "FFF" or hex == "FFFFFF" or hex == "#ff00aa" or hex == "000000"
			local ok, c = pcall(Color3.fromHex, hex)
			expect(ok).toBe(isValid)
			if ok then
				expect(typeof(c)).toBe("Color3")
				expect(#c:ToHex()).toBe(6)
			end
			local hsv = Color3.fromHSV(nextNum() * 3 - 1, nextNum(), nextNum())
			expect(typeof(hsv)).toBe("Color3")
		end

		local seedCases: { any } = { 0, -1, 1, 999999, 0 / 0, math.huge, -math.huge, nil }
		for i = 1, 30 do
			local s = seedCases[((i - 1) % #seedCases) + 1]
			local rng = Random.new(s)
			local iv = rng:NextInteger(-50, 50)
			expect(iv >= -50 and iv <= 50).toBe(true)
			expect(rng:NextInteger(7, 7)).toBe(7)
			local fv = rng:NextNumber(0, 1)
			expect(fv >= 0 and fv <= 1).toBe(true)
		end

		local isoCases = { "", "not-a-date", "2026-12-20T14:00:00Z", "9999-99-99T99:99:99Z" }
		for _, iso in ipairs(isoCases) do
			local dt = DateTime.fromIsoDate(iso)
			if dt ~= nil then
				expect(type(dt:ToIsoDate())).toBe("string")
			end
		end
		expect(DateTime.fromIsoDate("9999-99-99T99:99:99Z")).toBeNil()
		expect(DateTime.fromIsoDate("2025-02-29T00:00:00Z")).toBeNil()
		for _, iso in ipairs({
			"1969-12-31T23:59:59Z",
			"1970-01-01T00:00:00Z",
			"2000-02-29T12:30:45Z",
			"2026-12-31T23:59:59Z",
			"3500-03-01T00:00:00Z",
		}) do
			expect(DateTime.fromIsoDate(iso):ToIsoDate()).toBe(iso)
		end
		local before1970 = DateTime.fromUnixTimestamp(-1):ToUniversalTime()
		expect(before1970.Year).toBe(1969)
		expect(before1970.Second).toBe(59)
		expect(typeof(DateTime.fromUnixTimestamp(0))).toBe("DateTime")
		expect(typeof(DateTime.fromUnixTimestamp("1700000000" :: any))).toBe("DateTime")
		expect(typeof(DateTime.fromUnixTimestamp("invalid" :: any))).toBe("DateTime")
	end)

	test("120 Instance, Signal re-entrancy, Destroy, Clone, Archivable & Humanoid chaos scenarios", function()
		local Players = game:GetService("Players")
		local CollectionService = game:GetService("CollectionService")

		for i = 1, 40 do
			local root = Instance.new("Folder")
			root.Name = "Root_" .. i
			local seenAdded = 0
			local seenRemoved = 0
			local conn1
			conn1 = root.DescendantAdded:Connect(function()
				seenAdded += 1
				if seenAdded == 2 then
					conn1:Disconnect()
				end
			end)
			root.DescendantAdded:Connect(function(d)
				if d.Name == "SelfDestruct" then
					d:Destroy()
				end
			end)
			root.DescendantRemoving:Connect(function()
				seenRemoved += 1
			end)

			local m = Instance.new("Model")
			local p1 = Instance.new("Part", m)
			p1.Name = "Keep"
			local p2 = Instance.new("Part", m)
			p2.Name = "NoClone"
			p2.Archivable = false
			CollectionService:AddTag(p1, "ChaosTag_" .. i)
			m.Parent = root

			expect(seenAdded >= 2).toBe(true)
			local cloned = m:Clone()
			expect(cloned:FindFirstChild("Keep")).toBeDefined()
			expect(cloned:FindFirstChild("NoClone")).toBeNil()

			local bomb = Instance.new("Part")
			bomb.Name = "SelfDestruct"
			bomb.Parent = root
			expect(bomb.Parent).toBeNil()
			expect(function()
				bomb.Parent = root
			end).toThrow("locked")

			-- Only instances in the game are listed.
			expect(#CollectionService:GetTagged("ChaosTag_" .. i)).toBe(0)
			root.Parent = workspace
			cloned.Parent = workspace
			expect(#CollectionService:GetTagged("ChaosTag_" .. i)).toBe(2)
			root:Destroy()
			expect(#CollectionService:GetTagged("ChaosTag_" .. i)).toBe(1)
			cloned:Destroy()
			expect(#CollectionService:GetTagged("ChaosTag_" .. i)).toBe(0)
			expect(seenRemoved >= 1).toBe(true)
		end

		for i = 1, 40 do
			local npc = Instance.new("Model")
			local hum = Instance.new("Humanoid", npc)
			local tool = Instance.new("Tool")
			tool.Name = "NpcSword_" .. i
			hum:EquipTool(tool)
			expect(tool.Parent).toBe(npc)
			hum:UnequipTools()
			expect(tool.Parent).toBeNil()

			local re = Instance.new("RemoteEvent")
			local gotA, gotB, gotC
			re.OnServerEvent:Connect(function(_p, a, b, c)
				gotA, gotB, gotC = a, b, c
			end)
			re:FireFromClient(nil, "first", nil, "third")
			expect(gotA).toBe("first")
			expect(gotB).toBeNil()
			expect(gotC).toBe("third")
		end

		for i = 1, 40 do
			local p = Players:Add("Stress_" .. i, 50000 + i)
			local char = p:SpawnCharacter()
			local hum = char:FindFirstChildOfClass("Humanoid")
			local t1 = Instance.new("Tool")
			local t2 = Instance.new("Tool")
			hum:EquipTool(t1)
			hum:EquipTool(t2)
			expect(t1.Parent).toBe(p.Backpack)
			expect(t2.Parent).toBe(char)
			Players:Remove(p)
		end
	end)

	test("110 Scheduler, Virtual Clock, DataStore, MemoryStore & HttpService pattern chaos scenarios", function()
		local DS = game:GetService("DataStoreService")
		local MS = game:GetService("MemoryStoreService")
		local Http = game:GetService("HttpService")

		local firedCount = 0
		for i = 1, 40 do
			local co = task.delay(i * 0.01, function()
				firedCount += 1
			end)
			if i % 4 == 0 then
				task.cancel(co)
				task.cancel(co)
			end
		end
		task.delay(-5, function()
			firedCount += 1
		end)
		task.delay(0, function()
			firedCount += 1
		end)
		sandbox.Clock:Advance(1)
		expect(firedCount).toBe(32)

		local map = MS:GetSortedMap("TTLBoundary")
		for i = 1, 35 do
			map:SetAsync("k" .. i, i, 1.0)
		end
		sandbox.Clock:Advance(0.5)
		expect(map:GetAsync("k1")).toBe(1)
		sandbox.Clock:Advance(0.5)
		expect(map:GetAsync("k1")).toBeNil()

		local nastyUrls = {
			"https://api.game.dev/v1/user-123?foo=a+b&bar=[test]",
			"https://hooks.slack.com/services/T00/B00/XXX%20%25(ok)",
			"https://cdn.example.org/assets/file.v2(1).json",
		}
		Http:ClearMocks()
		Http:MockRoute("https://api.game.dev/ok", { ok = true })
		Http:MockRoute("https://api.game.dev/unbalanced?q=[broken", { broken = true })
		expect(Http:JSONDecode(Http:GetAsync("https://api.game.dev/ok")).ok).toBe(true)

		for i = 1, 35 do
			local url = nastyUrls[((i - 1) % #nastyUrls) + 1]
			Http:ClearMocks()
			Http:MockRoute("https://other.invalid/path?q=[unbalanced", { nope = true })
			Http:MockRoute(url, { seq = i })
			local res = Http:JSONDecode(Http:GetAsync(url))
			expect(res.seq).toBe(i)
		end

		DS:Clear()
		DS:SimulateOutage(3)
		local errs = 0
		for _ = 1, 5 do
			local ok = pcall(function()
				DS:GetDataStore("Chaos"):SetAsync("x", 1)
			end)
			if not ok then
				errs += 1
			end
		end
		expect(errs).toBe(3)
	end)
end)"##,
    )
    .unwrap();

    let out = Command::new(bin_path())
        .arg(&dir)
        .arg("--json")
        .output()
        .expect("run 350 sandbox chaos");
    assert!(
        out.status.success(),
        "350 sandbox chaos failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["passed"].as_u64(), Some(3));
    assert_eq!(parsed["failed"].as_u64(), Some(0));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn chaos_250_snapshot_roundtrip_escaping_and_diff_fuzz() {
    let dir = fresh_temp("250_snapshot_fuzz");
    fs::write(
        dir.join("snap_fuzz.spec.luau"),
        r#"--!strict
describe("250 Snapshot Round-Trip Chaos", function()
	test("round-trips 250 adversarial payloads containing brackets, quotes, nulls, sparse tables & Roblox types", function()
		local nastyStrings = {
			"",
			"simple",
			'quotes "inside" string',
			"backslashes \\ \\\\ \\n",
			"long bracket ]] close",
			"nested ]=] and ]==] brackets",
			"multiline\nline2\nline3",
			"tabs\tand\rcarriage",
			"null\0byte\0here",
			"türkçe çğıöşü 🚀🔥",
		}
		for i = 1, 250 do
			local s = nastyStrings[((i - 1) % #nastyStrings) + 1]
			local payload = {
				idx = i,
				text = s .. "_" .. i,
				vec = Vector3.new(i, -i * 0.5, 0),
				col = Color3.fromRGB(i % 256, (i * 7) % 256, (i * 13) % 256),
				sparse = { [1] = "a", [10] = s },
				nested = { flag = (i % 2 == 0), empty = {} },
			}
			expect(payload).toMatchSnapshot('case "[' .. i .. ']" \\ ]=] ')
		end
	end)

	test('parses a["b"] index key and 100-deep nested tables without corrupting snapshot file', function()
		local deep: any = { leaf = true }
		for d = 1, 100 do
			deep = { depth = d, child = deep }
		end
		expect({ key = 'a["b"]' }).toMatchSnapshot('hint["nested"] = [[')
		expect(deep).toMatchSnapshot("deep100")
	end)
end)"#,
    )
    .unwrap();

    let first = Command::new(bin_path())
        .arg(&dir)
        .arg("--json")
        // Writes new snapshots, which rbxtest refuses to do in CI.
        .env_remove("CI")
        .output()
        .expect("snap fuzz write");
    assert!(
        first.status.success(),
        "snap fuzz write failed:\n{}\n{}",
        String::from_utf8_lossy(&first.stdout),
        String::from_utf8_lossy(&first.stderr)
    );

    let second = Command::new(bin_path())
        .arg(&dir)
        .arg("--json")
        .output()
        .expect("snap fuzz verify");
    assert!(
        second.status.success(),
        "snap fuzz round-trip verify failed:\n{}\n{}",
        String::from_utf8_lossy(&second.stdout),
        String::from_utf8_lossy(&second.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn chaos_250_mutation_tokenizer_and_unicode_fuzz() {
    let dir = fresh_temp("250_mutate_fuzz");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();

    let tricky_snippets = [
        "local x = 1 == 2 and true or false\nreturn x\n",
        "--[===[ comment == true + false ]===]\nlocal s = [[ == and or ]]\nreturn s\n",
        "local tr = 'çğıöşü == true' -- 🚀\nlocal function f(a: number): boolean return a >= 0 end\nreturn f\n",
        "local a = `hello {1 + 2} == true`\nreturn a\n",
        "local t = { [1] = true, [2] = false }\nreturn t[1] ~= t[2]\n",
        "-- unterminated comment with == and true",
        "local s = \"unterminated string == true",
        "local s = \"trailing escape \\",
        "local s = [[unterminated long bracket == false",
        "type Map<K, V> = { [K]: V }\nlocal fn: (x: number) -> boolean = function(x) return x > 0 end\nreturn fn\n",
    ];

    for i in 0..250 {
        let base = tricky_snippets[i % tricky_snippets.len()];
        let mutated_input = format!("-- seed {i}\n{base}");
        fs::write(dir.join(format!("src/mod_{i:03}.luau")), mutated_input).unwrap();
    }
    fs::write(
        dir.join("tests/smoke.spec.luau"),
        r#"describe("smoke", function() test("ok", function() expect(1).toBe(1) end) end)"#,
    )
    .unwrap();

    let out = Command::new(bin_path())
        .arg("mutate")
        .arg(&dir)
        .arg("--max-mutants")
        .arg("40")
        .arg("--json")
        .output()
        .expect("mutate 250 files fuzz");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked at"), "mutate panicked: {stderr}");
    assert!(out.status.success(), "mutate failed: {stderr}");
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid mutate json");
    assert_eq!(parsed["total_mutants"].as_u64(), Some(40));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn chaos_200_mcp_jsonrpc_and_cli_fuzz() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir.join("examples/rpg-shop");

    let mut child = Command::new(bin_path())
        .arg("mcp")
        .arg(&example_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn mcp fuzz");

    {
        let stdin = child.stdin.as_mut().unwrap();
        let weird_ids = ["1", "-99", "0", "\"str-id\"", "null", "true", "[]", "{}"];
        let weird_methods = [
            "ping",
            "initialize",
            "tools/list",
            "unknown",
            "",
            "tools/call",
            "notifications/cancelled",
        ];
        for i in 0..150 {
            let id = weird_ids[i % weird_ids.len()];
            let method = weird_methods[i % weird_methods.len()];
            let line = match i % 5 {
                0 => format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{{}}}}"#),
                1 => format!(
                    r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"bad_{i}","arguments":{{"path":"../../etc/nonexistent_{i}"}}}}}}"#
                ),
                2 => format!("{{broken_json_{i}::::"),
                3 => {
                    format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":null}}"#)
                }
                _ => format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#),
            };
            writeln!(stdin, "{line}").unwrap();
        }
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":9999,"method":"ping"}}"#).unwrap();
    }

    let out = child.wait_with_output().expect("mcp 150 fuzz wait");
    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked at"), "mcp panicked: {stderr}");
    let responses: Vec<serde_json::Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid jsonrpc response"))
        .collect();
    assert!(
        responses
            .iter()
            .any(|r| r["id"] == 9999 && r["result"].is_object()),
        "mcp must stay healthy through all 150 adversarial frames"
    );

    let cli_edge_cases: Vec<Vec<&str>> = vec![
        vec!["--nonexistent-flag-xyz"],
        vec!["/nonexistent/path/does/not/exist"],
        vec!["run", "/nonexistent/path"],
        vec!["bench", "/nonexistent/path"],
        vec!["mutate", "/nonexistent/path"],
        vec!["--min-coverage", "not-a-number"],
        vec!["--jobs", "0"],
        vec!["--help"],
        vec!["run", "--help"],
        vec!["bench", "--help"],
        vec!["mutate", "--help"],
        vec!["mcp", "--help"],
        vec!["ui", "--help"],
        vec!["init", "--help"],
        vec!["--version"],
    ];
    for args in cli_edge_cases {
        let res = Command::new(bin_path())
            .args(&args)
            .output()
            .expect("cli edge case");
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            !stderr.contains("panicked at"),
            "CLI panicked on args {args:?}: {stderr}"
        );
    }

    let dir = fresh_temp("50_parallel_failing_specs");
    for i in 1..=50 {
        fs::write(
            dir.join(format!("s_{i:02}.spec.luau")),
            format!(
                r#"describe("S{i}", function()
	test("case", function()
		expect({i}).toBe({})
	end)
end)"#,
                if i % 2 == 0 { i } else { i + 1 }
            ),
        )
        .unwrap();
    }
    let bulk = Command::new(bin_path())
        .arg(&dir)
        .arg("--json")
        .output()
        .expect("50 parallel specs");
    assert!(!bulk.status.success());
    let parsed: serde_json::Value = serde_json::from_slice(&bulk.stdout).unwrap();
    assert_eq!(parsed["passed"].as_u64(), Some(25));
    assert_eq!(parsed["failed"].as_u64(), Some(25));
    let _ = fs::remove_dir_all(&dir);
}
