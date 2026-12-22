#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Instant;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rbxtest"))
}

fn fresh_temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbxtest_chaos_ext_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_json(dir: &PathBuf, extra_args: &[&str]) -> (i32, Value, String) {
    let out = Command::new(bin_path())
        .arg(dir)
        .args(extra_args)
        .arg("--json")
        .output()
        .unwrap();
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let parsed: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!("invalid JSON ({e}) stdout={stdout} stderr={stderr}");
    });
    (code, parsed, stderr)
}

#[test]
fn chaos_vm_interrupt_kills_infinite_loops_and_pcall_escape_and_runaway_mutants() {
    let dir = fresh_temp("interrupt_loops");
    fs::write(
        dir.join("loops.spec.luau"),
        r##"
describe("Interrupt Guard", function()
	test("kills bare infinite loop", function()
		local x = 0
		while true do
			x += 1
		end
	end)

	test("runs passing test after bare loop", function()
		expect(2 + 2).toBe(4)
	end)

	test("kills pcall-wrapped infinite loop escape attempt", function()
		while true do
			pcall(function()
				while true do
				end
			end)
		end
	end)

	test("kills coroutine infinite spin", function()
		local co = coroutine.create(function()
			while true do
			end
		end)
		local ok, err = coroutine.resume(co)
		if not ok then
			error(err, 0)
		end
	end)

	describe("hook loops", function()
		local count = 0
		beforeEach(function()
			count += 1
			if count == 1 then
				while true do
				end
			end
		end)
		afterEach(function()
			if count == 2 then
				while true do
				end
			end
		end)

		test("kills beforeEach infinite loop", function()
			expect(true).toBe(true)
		end)

		test("kills afterEach infinite loop", function()
			expect(1).toBe(1)
		end)

		test("recovers cleanly on third test", function()
			expect(count).toBe(3)
		end)
	end)
end)
"##,
    )
    .unwrap();

    let started = Instant::now();
    let (code, ai_json, _) = run_json(&dir, &["--timeout", "150", "--ai"]);
    let elapsed = started.elapsed();
    assert_eq!(code, 1);
    assert!(
        elapsed.as_secs_f64() < 8.0,
        "interrupt guard took too long: {elapsed:?}"
    );
    assert_eq!(ai_json["passed"].as_u64(), Some(2));
    assert_eq!(ai_json["failed"].as_u64(), Some(5));
    let diags = ai_json["diagnostics"].as_array().unwrap();
    assert_eq!(diags.len(), 5);
    for d in diags {
        assert_eq!(
            d["kind"].as_str(),
            Some("runtime_error"),
            "timeout must be runtime_error, got {d}"
        );
        assert!(
            d["message"]
                .as_str()
                .unwrap_or("")
                .contains("rbxtest: execution timed out"),
            "missing timeout marker in {d}"
        );
    }

    let top_dir = fresh_temp("interrupt_toplevel");
    fs::write(top_dir.join("toplevel.spec.luau"), "while true do\nend\n").unwrap();
    let started_top = Instant::now();
    let (top_code, top_json, _) = run_json(&top_dir, &["--timeout", "150", "--ai"]);
    assert_eq!(top_code, 1);
    assert!(started_top.elapsed().as_secs_f64() < 5.0);
    let top_diags = top_json["diagnostics"].as_array().unwrap();
    assert_eq!(top_diags.len(), 1);
    assert_eq!(top_diags[0]["kind"].as_str(), Some("runtime_error"));

    let mut_dir = fresh_temp("interrupt_mutate");
    fs::create_dir_all(mut_dir.join("src")).unwrap();
    fs::create_dir_all(mut_dir.join("tests")).unwrap();
    fs::write(
        mut_dir.join("src/Counter.luau"),
        r##"
local Counter = {}
function Counter.SumToFive()
	local i = 0
	local total = 0
	while i < 5 do
		total = total + i
		i = i + 1
	end
	return total
end
return Counter
"##,
    )
    .unwrap();
    fs::write(
        mut_dir.join("tests/Counter.spec.luau"),
        r##"
local Counter = require("src/Counter")
describe("Counter", function()
	test("sums 0..4", function()
		expect(Counter.SumToFive()).toBe(10)
	end)
end)
"##,
    )
    .unwrap();

    let started_mut = Instant::now();
    let mut_out = Command::new(bin_path())
        .arg("mutate")
        .arg(&mut_dir)
        .args(["--timeout", "150", "--jobs", "4", "--json"])
        .output()
        .unwrap();
    let mut_elapsed = started_mut.elapsed();
    assert!(
        mut_elapsed.as_secs_f64() < 15.0,
        "mutate hung on infinite-loop mutant: {mut_elapsed:?}"
    );
    let mut_stdout = String::from_utf8_lossy(&mut_out.stdout);
    let mut_json: Value = serde_json::from_str(&mut_stdout).unwrap_or_else(|e| {
        panic!(
            "invalid mutate JSON ({e}): {mut_stdout} stderr={}",
            String::from_utf8_lossy(&mut_out.stderr)
        );
    });
    assert!(mut_json["total_mutants"].as_u64().unwrap_or(0) >= 3);
    assert!(mut_json["killed"].as_u64().unwrap_or(0) >= 3);
    assert_eq!(mut_json["compile_errors"].as_u64(), Some(0));

    let bench_dir = fresh_temp("interrupt_bench");
    fs::write(bench_dir.join("rbxtest.toml"), "timeout_ms = 150\n").unwrap();
    fs::write(
        bench_dir.join("spin.bench.luau"),
        r##"
describe("BenchLoop", function()
	bench("infinite loop bench", function()
		while true do
		end
	end, { warmup = 0, iterations = 1 })
end)
"##,
    )
    .unwrap();
    let started_bench = Instant::now();
    let bench_out = Command::new(bin_path())
        .arg("bench")
        .arg(&bench_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(started_bench.elapsed().as_secs_f64() < 5.0);
    let bench_stdout = String::from_utf8_lossy(&bench_out.stdout);
    let bench_json: Value = serde_json::from_str(&bench_stdout).unwrap_or_else(|e| {
        panic!("invalid bench JSON ({e}): {bench_stdout}");
    });
    let err_str = bench_json["benchmarks"][0]["error"].as_str().unwrap_or("");
    assert!(
        err_str.contains("rbxtest: execution timed out"),
        "got: {bench_json}"
    );

    let mut child = Command::new(bin_path())
        .arg("mcp")
        .arg(&top_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"run_tests","arguments":{{"timeout_ms":150}}}}}}"#
        )
        .unwrap();
        stdin.flush().unwrap();
    }
    let mcp_out = child.wait_with_output().unwrap();
    assert!(mcp_out.status.success());
    let mcp_text = String::from_utf8_lossy(&mcp_out.stdout);
    assert!(
        mcp_text.contains("rbxtest: execution timed out"),
        "mcp={mcp_text}"
    );
}

#[test]
fn chaos_2500_sandbox_datatypes_instances_services_scheduler_and_client_server_fuzz() {
    let dir = fresh_temp("2500_sandbox_fuzz");
    fs::write(
        dir.join("chaos_2500.spec.luau"),
        r##"
describe("2500+ Extreme Sandbox Chaos", function()
	test("600 Datatype fuzz operations", function()
		local state = 0x2468ACE1
		local function nextNum()
			state = bit32.bxor(state, bit32.lshift(state, 13))
			state = bit32.bxor(state, bit32.rshift(state, 17))
			state = bit32.bxor(state, bit32.lshift(state, 5))
			return (state % 100000) / 100000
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

		for i = 1, 150 do
			local a = edgeVecs[((i - 1) % #edgeVecs) + 1]
			local b = edgeVecs[((i * 3) % #edgeVecs) + 1]
			local cf = CFrame.lookAt(a, b)
			local inv = cf:Inverse()
			local prod = cf * inv
			-- 32-bit numbers: the error grows with the distance from the origin.
			expect(prod:FuzzyEq(CFrame.identity, 1e-2 + a.Magnitude * 1e-6)).toBe(true)
			local axis, angle = cf:ToAxisAngle()
			expect(typeof(axis)).toBe("Vector3")
			expect(type(angle)).toBe("number")
			local e1 = CFrame.fromEulerAnglesXYZ(nextNum() * 6, nextNum() * 6, nextNum() * 6)
			local e2 = CFrame.fromEulerAnglesYXZ(nextNum() * 6, nextNum() * 6, nextNum() * 6)
			local _ = cf:Lerp(e1, nextNum())
			local _ = e2:ToObjectSpace(cf)
			local _ = cf:PointToWorldSpace(a)
			local _ = cf:VectorToWorldSpace(b)
			local _ = CFrame.fromAxisAngle(a, (nextNum() - 0.5) * 20)
		end

		for i = 1, 120 do
			local a = edgeVecs[((i - 1) % #edgeVecs) + 1]
			local b = edgeVecs[((i * 5) % #edgeVecs) + 1]
			local _ = a:Dot(b)
			local _ = a:Cross(b)
			local _ = a:Lerp(b, nextNum())
			local _ = a:FuzzyEq(b, 1e-3)
			local _ = a.Unit
			local v2a = Vector2.new(nextNum() * 100 - 50, nextNum() * 100 - 50)
			local v2b = Vector2.new(nextNum() * 100 - 50, nextNum() * 100 - 50)
			expect(v2a:FuzzyEq(v2a, 1e-5)).toBe(true)
			local _ = v2a:Lerp(v2b, 0.5)
			local _ = v2a + v2b - v2a
		end

		local hexCases = { "", "#", "FFF", "FFFFFF", "#ff00aa", "ZZZZZZ", "#1234567890", "000000", "abc" }
		for i = 1, 120 do
			local hex = hexCases[((i - 1) % #hexCases) + 1]
			local digits = string.gsub(hex, "^#", "")
			local isValid = (#digits == 3 or #digits == 6) and string.find(digits, "%X") == nil
			local ok, result = pcall(Color3.fromHex, hex)
			expect(ok).toBe(isValid)
			local c = if ok then result else Color3.new()
			expect(typeof(c)).toBe("Color3")
			expect(#c:ToHex()).toBe(6)
			local hsv = Color3.fromHSV(nextNum() * 3 - 1, nextNum(), nextNum())
			local _ = c:Lerp(hsv, nextNum())
			local rgb = Color3.fromRGB(i % 256, (i * 7) % 256, (i * 13) % 256)
			expect(typeof(rgb)).toBe("Color3")
		end

		for i = 1, 110 do
			local u1 = UDim.new(nextNum(), math.floor(nextNum() * 200))
			local u2 = UDim2.new(u1, UDim.new(0, i))
			expect(typeof(u2)).toBe("UDim2")
			local rect = Rect.new(0, 0, i, i * 2)
			expect(rect.Width).toBe(i)
			local nr = NumberRange.new(0, i)
			expect(nr.Max).toBe(i)
			local _ = NumberSequence.new(0, 1)
			local _ = ColorSequence.new(Color3.new(0, 0, 0), Color3.new(1, 1, 1))
		end

		local seedCases = { 0, -1, 1, 999999, 0 / 0, math.huge, -math.huge, nil }
		local isoCases = { "", "not-a-date", "2026-12-20T14:00:00Z", "9999-99-99T99:99:99Z" }
		for i = 1, 100 do
			local rng = Random.new(seedCases[((i - 1) % #seedCases) + 1])
			local iv = rng:NextInteger(-50, 50)
			expect(iv >= -50 and iv <= 50).toBe(true)
			local fv = rng:NextNumber(0, 1)
			expect(fv >= 0 and fv <= 1).toBe(true)
			local dt = DateTime.fromIsoDate(isoCases[((i - 1) % #isoCases) + 1])
			if dt ~= nil then
				expect(type(dt:ToIsoDate())).toBe("string")
			end
			expect(typeof(DateTime.fromUnixTimestamp(i * 1000))).toBe("DateTime")
			expect(Enum.KeyCode:FromName("W")).toBe(Enum.KeyCode.W)
			expect(Enum.KeyCode:FromName("DefinitelyNotAKey")).toBeNil()
			expect(Enum.KeyCode:FromValue(-99999)).toBeNil()
		end
	end)

	test("600 Instance, Hierarchy, Humanoid, Lighting, Gui & Attachment fuzz operations", function()
		local CollectionService = game:GetService("CollectionService")
		local Lighting = game:GetService("Lighting")

		for i = 1, 120 do
			local root = Instance.new("Folder")
			root.Name = "Root_" .. i
			local seenAdd = 0
			local c1
			c1 = root.DescendantAdded:Connect(function()
				seenAdd += 1
				if seenAdd == 2 then
					c1:Disconnect()
				end
			end)
			root.Parent = workspace
			local model = Instance.new("Model")
			model.Name = "M_" .. i
			local part = Instance.new("Part")
			part.Name = "P"
			part.CFrame = CFrame.new(i, 2, -i)
			part.LocalTransparencyModifier = 0.25
			part.Parent = model
			model.PrimaryPart = part
			local att = Instance.new("Attachment")
			att.Position = Vector3.new(0, 3, 0)
			att.Parent = part
			expect(att.WorldPosition.Y).toBeCloseTo(5, 3)
			att.WorldPosition = Vector3.new(i, 10, -i)
			expect(att.Position.Y).toBeCloseTo(8, 3)
			model.Parent = root
			model:PivotTo(CFrame.new(0, 10, 0))
			expect(model:GetPivot().Position.Y).toBeCloseTo(10, 3)
			model:ScaleTo(2)
			expect(model:GetScale()).toBe(2)

			CollectionService:AddTag(part, "ChaosTag")
			expect(CollectionService:HasTag(part, "ChaosTag")).toBe(true)
			part:SetAttribute("Score", i)
			expect(part:GetAttribute("Score")).toBe(i)
			local clone = model:Clone()
			expect(clone).toBeDefined()
			clone:Destroy()

			part.Archivable = false
			expect(part:Clone()).toBeNil()

			root:Destroy()
			root:Destroy()
			local lockedOk = pcall(function()
				root.Parent = workspace
			end)
			expect(lockedOk).toBe(false)
			expect(CollectionService:HasTag(part, "ChaosTag")).toBe(false)
		end

		for i = 1, 120 do
			local hum = Instance.new("Humanoid")
			hum.MaxHealth = 100
			hum.Health = 100
			local diedCount = 0
			hum.Died:Connect(function()
				diedCount += 1
			end)
			hum:TakeDamage(-50)
			expect(hum.Health).toBe(100)
			hum:TakeDamage(0)
			expect(hum.Health).toBe(100)
			hum:TakeDamage(30)
			expect(hum.Health).toBe(70)
			hum:TakeDamage(500)
			expect(hum.Health).toBe(0)
			expect(diedCount).toBe(1)

			local god = Instance.new("Humanoid")
			god.MaxHealth = math.huge
			god.Health = math.huge
			god:TakeDamage(1e9)
			expect(god.Health > 0).toBe(true)
		end

		local clockCases = { -5, 0, 12.5, 24, 26, 100.25, 0 / 0 }
		local todCases = { "00:00:00", "23:59:59", "25:99:99", "bad" }
		for i = 1, 120 do
			Lighting.ClockTime = clockCases[((i - 1) % #clockCases) + 1]
			expect(Lighting.ClockTime >= 0 and Lighting.ClockTime < 24).toBe(true)
			expect(type(Lighting.TimeOfDay)).toBe("string")
			Lighting.TimeOfDay = todCases[((i - 1) % #todCases) + 1]
			expect(type(Lighting.TimeOfDay)).toBe("string")
		end

		for i = 1, 240 do
			local cls = ({ "Frame", "TextButton", "ImageLabel", "ScrollingFrame", "InputAction", "InputBinding", "Sound", "ParticleEmitter" })[((i - 1) % 8) + 1]
			local inst = Instance.new(cls)
			if cls == "InputAction" then
				local fired = false
				inst.Pressed:Connect(function()
					fired = true
				end)
				inst:Fire(true)
				expect(fired).toBe(true)
			elseif cls == "ParticleEmitter" then
				inst:Emit(5)
				inst:Clear()
			elseif cls == "Sound" then
				inst:Play()
				expect(inst.IsPlaying).toBe(true)
				inst:Stop()
				expect(inst.IsPlaying).toBe(false)
			elseif cls == "Frame" then
				expect(inst.AbsoluteSize.X > 0).toBe(true)
			end
			inst:Destroy()
		end
	end)

	test("600 Service & fault-injection chaos operations", function()
		local env = sandbox.create()
		local ds = env.DataStore:GetDataStore("ChaosStore")
		local ods = env.DataStore:GetOrderedDataStore("ChaosOrdered")
		local sm = env.MemoryStore:GetSortedMap("ChaosMap")
		local q = env.MemoryStore:GetQueue("ChaosQueue")

		for i = 1, 150 do
			if i % 5 == 0 then
				env.DataStore:SimulateOutage(1, "HTTP 503")
				local ok = pcall(function()
					ds:SetAsync("k" .. i, i)
				end)
				expect(ok).toBe(false)
				env.DataStore:ClearFaults()
			elseif i % 7 == 0 then
				env.DataStore:SimulateThrottle(1)
				local ok = pcall(function()
					ds:GetAsync("k" .. i)
				end)
				expect(ok).toBe(false)
				env.DataStore:ClearFaults()
			else
				ds:SetAsync("k" .. i, { n = i })
				expect(ds:GetAsync("k" .. i).n).toBe(i)
				ods:IncrementAsync("u" .. (i % 10), 1)
			end
		end
		local sorted = ods:GetSortedAsync(false, 5):GetCurrentPage()
		expect(#sorted > 0).toBe(true)

		for i = 1, 100 do
			sm:SetAsync("m" .. i, i, 2)
			q:AddAsync("q" .. i, 5)
		end
		env.Clock:Advance(3)
		expect(sm:GetAsync("m1")).toBeNil()
		local items = q:ReadAsync(5)
		expect(#items).toBe(5)

		local nastyPatterns = { "https://a.test/[bad", "(unclosed", "a%b", "x*y?", "plain" }
		for i = 1, 150 do
			local pat = nastyPatterns[((i - 1) % #nastyPatterns) + 1]
			env.HttpService:MockRoute(pat, { ok = true, i = i })
			if i % 10 == 0 then
				env.HttpService:SimulateTimeout(pat, 1)
				local ok = pcall(function()
					env.HttpService:GetAsync(pat)
				end)
				expect(ok).toBe(false)
			else
				local body = env.HttpService:GetAsync(pat)
				local parsed = env.HttpService:JSONDecode(body)
				expect(parsed.ok).toBe(true)
			end
			env.HttpService:ClearMocks()
			env.HttpService:ClearFaults()
			local g = env.HttpService:GenerateGUID(i % 2 == 0)
			expect(type(g)).toBe("string")
		end

		for i = 1, 200 do
			local topic = "t" .. (i % 5)
			local got = nil
			local c = env.MessagingService:SubscribeAsync(topic, function(msg)
				got = msg.Data
			end)
			env.MessagingService:PublishAsync(topic, i)
			expect(got).toBe(i)
			c:Disconnect()

			local p = Instance.new("Part")
			p.Parent = env.workspace
			local tw = env.game:GetService("TweenService"):Create(p, TweenInfo.new(0.2), { Transparency = 1 })
			tw:Play()
			if i % 2 == 0 then
				tw:Cancel()
				expect(tw.PlaybackState).toBe(Enum.PlaybackState.Cancelled)
			end
			p:Destroy()
		end

		local closed = false
		env.game:BindToClose(function()
			env.task.wait(0.1)
			closed = true
		end)
		env.game:TriggerBindToClose(1)
		expect(closed).toBe(true)
	end)

	test("400 Dual-context client/server and RemoteEvent operations", function()
		local env = sandbox.create()
		local p1 = env.Players:Add("Host", 1001)
		local client = env:CreateClient(p1)
		local remote = env.Instance.new("RemoteEvent")
		remote.Name = "ChaosRemote"
		remote.Parent = env.ReplicatedStorage

		local received = 0
		local lastSender = nil
		remote.OnServerEvent:Connect(function(sender, v)
			received += 1
			lastSender = sender
			expect(v).toBe(received)
		end)

		local clientRemote = client.game:GetService("ReplicatedStorage"):FindFirstChild("ChaosRemote")
		for i = 1, 200 do
			expect(client.RunService:IsClient()).toBe(true)
			expect(env.RunService:IsServer()).toBe(true)
			expect(client.Players.LocalPlayer).toBe(p1)
			clientRemote:FireServer(i)
			expect(lastSender).toBe(p1)
		end
		expect(received).toBe(200)

		for i = 1, 200 do
			local lateName = "Late_" .. i
			local holder = env.Instance.new("Folder")
			holder.Parent = env.ReplicatedStorage
			env.task.delay(0.05, function()
				local child = env.Instance.new("StringValue")
				child.Name = lateName
				child.Parent = holder
			end)
			local found = nil
			env.task.spawn(function()
				found = holder:WaitForChild(lateName, 1)
			end)
			env.Clock:Advance(0.1)
			expect(found).toBeDefined()
			if i % 10 == 0 then
				local missing = "sentinel"
				env.task.spawn(function()
					missing = holder:WaitForChild("Missing_" .. i, 0.05)
				end)
				env.Clock:Advance(0.1)
				expect(missing).toBeNil()
			end
			holder:Destroy()
		end
	end)

	test("300 Scheduler, virtual clock, and infinite defer guard operations", function()
		local env = sandbox.create()
		local order = {}
		for i = 1, 100 do
			env.task.delay(i * 0.01, function()
				table.insert(order, i)
			end)
		end
		env.Clock:Advance(2.0)
		expect(#order).toBe(100)
		expect(order[1]).toBe(1)
		expect(order[100]).toBe(100)

		local cancelled = false
		for i = 1, 100 do
			local th = env.task.delay(1, function()
				cancelled = true
			end)
			env.task.cancel(th)
		end
		env.Clock:Advance(5)
		expect(cancelled).toBe(false)

		local ticks = 0
		for i = 1, 100 do
			env.RunService:BindToRenderStep("Step_" .. i, i, function()
				ticks += 1
			end)
		end
		env.Clock:Step(1 / 60)
		expect(ticks).toBe(100)
		for i = 1, 100 do
			env.RunService:UnbindFromRenderStep("Step_" .. i)
		end

		local infiniteDeferOk = pcall(function()
			local function spin()
				env.task.defer(spin)
			end
			env.task.defer(spin)
			env.Clock:Flush()
		end)
		expect(infiniteDeferOk).toBe(false)
	end)
end)
"##,
    )
    .unwrap();

    let (code, json, stderr) = run_json(&dir, &["--timeout", "10000"]);
    assert_eq!(code, 0, "stderr={stderr} json={json}");
    assert_eq!(json["passed"].as_u64(), Some(5));
    assert_eq!(json["failed"].as_u64(), Some(0));
}

#[test]
fn chaos_1000_mutation_tokenizer_and_patcher_fuzz() {
    let dir = fresh_temp("1000_mutate_fuzz");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();

    let samples = [
        "local s = \"ğüşıöçİ🚀 == ~= <= >=\"\n",
        "local l = [===[nested [[and or true false]] + - * /]===]\n",
        "--[[ multi\nline == comment\n--]]\n",
        "local b = `interp {1 + 2} == true`\n",
        "local e = \"escaped \\\" quote + 1\"\n",
        "\u{FEFF}local bom = true\n",
        "local unclosed = [==[ never closes == true\n",
        "local trunc = \"unfinished\n",
    ];

    for i in 0..180 {
        let header = samples[i % samples.len()];
        let src = format!(
            "{header}local M = {{}}\nfunction M.f{i}(a, b)\n\tif a == b and a <= {i} then\n\t\treturn (a + b) * 2\n\telseif a ~= b or b >= 0 then\n\t\treturn a - b\n\tend\n\treturn if true then 1 else 0\nend\nreturn M\n"
        );
        fs::write(dir.join(format!("src/Mod{i}.luau")), src).unwrap();
    }

    fs::write(
        dir.join("src/Huge.luau"),
        format!(
            "local M = {{}}\nfunction M.big()\n\tlocal s = \"{}\"\n\treturn s == \"\" or true\nend\nreturn M\n",
            "x".repeat(20_000)
        ),
    )
    .unwrap();
    fs::write(dir.join("src/Empty.luau"), "").unwrap();
    fs::write(dir.join("src/Malformed.luau"), "function ((( == ~= <= >=").unwrap();

    fs::write(
        dir.join("tests/Smoke.spec.luau"),
        "describe(\"Smoke\", function()\n\ttest(\"ok\", function()\n\t\texpect(1).toBe(1)\n\tend)\nend)\n",
    )
    .unwrap();

    let out = Command::new(bin_path())
        .arg("mutate")
        .arg(&dir)
        .args([
            "--max-mutants",
            "1050",
            "--timeout",
            "150",
            "--jobs",
            "4",
            "--json",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let parsed: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!("invalid mutate JSON ({e}): stdout={stdout} stderr={stderr}");
    });
    let total = parsed["total_mutants"].as_u64().unwrap_or(0);
    assert!(
        total >= 1000,
        "expected >= 1000 generated mutants, got {total}"
    );
}

#[test]
fn chaos_1000_snapshots_diffs_and_prop_fuzz() {
    let dir = fresh_temp("1000_snap_prop");
    fs::write(
        dir.join("snap_prop.spec.luau"),
        r##"
describe("500 Snapshots & Diffs + 500 Prop Fuzz", function()
	test("250 diverse snapshot round-trips", function()
		for i = 1, 250 do
			expect({
				index = i,
				label = "item \"quoted\" \\ ğüşıöçİ \n line2",
				["]] = [[tricky_" .. i] = (i % 2 == 0),
				nested = { a = i * 0.5, b = {}, c = { i, i + 1 } },
			}):toMatchSnapshot("case_" .. i)
		end
	end)

	test("250 structural diff and cycle-safe deepEqual checks", function()
		for i = 1, 125 do
			local a = { x = i, y = { z = i + 1 } }
			local b = { x = i, y = { z = i + 2 } }
			local ok = pcall(function()
				expect(a).toEqual(b)
			end)
			expect(ok).toBe(false)
		end
		for i = 1, 125 do
			local a: any = { id = i }
			local b: any = { id = i }
			a.self = a
			b.self = b
			expect(a).toEqual(b)
			b.other = a
			a.other = b
			expect(a).toEqual(b)
		end
	end)

	test.prop("int & number invariants", {
		a = arb.int(-1000, 1000),
		b = arb.number(-100, 100),
	}, function(s)
		expect(type(s.a)).toBe("number")
		expect(s.a >= -1000 and s.a <= 1000).toBe(true)
		expect(type(s.b)).toBe("number")
	end, { runs = 150, seed = 42 })

	test.prop("exploitNumber & bool & oneOf", {
		n = arb.exploitNumber(),
		flag = arb.bool(),
		role = arb.oneOf({ "admin", "player", "guest" }),
	}, function(s)
		expect(type(s.n)).toBe("number")
		expect(type(s.flag)).toBe("boolean")
		expect(s.role == "admin" or s.role == "player" or s.role == "guest").toBe(true)
	end, { runs = 150, seed = 99 })

	test.prop("string & array & record", {
		name = arb.string(16),
		items = arb.array(arb.int(0, 50), 8),
	}, function(s)
		expect(type(s.name)).toBe("string")
		expect(#s.items <= 8).toBe(true)
	end, { runs = 200, seed = 777 })
end)
"##,
    )
    .unwrap();

    let (c1, j1, e1) = run_json(&dir, &["-u"]);
    assert_eq!(c1, 0, "snapshot write failed: {e1} {j1}");
    let (c2, j2, e2) = run_json(&dir, &[]);
    assert_eq!(c2, 0, "snapshot match failed: {e2} {j2}");
    assert_eq!(j2["passed"].as_u64(), Some(5));

    let shrink_dir = fresh_temp("prop_shrink");
    fs::write(
        shrink_dir.join("shrink.spec.luau"),
        r##"
describe("Shrink", function()
	test.prop("shrinks strictly", { x = arb.int(0, 10000) }, function(s)
		expect(s.x < 50).toBe(true)
	end, { runs = 200, seed = 12345 })
end)
"##,
    )
    .unwrap();
    let (_, sj1, _) = run_json(&shrink_dir, &["--ai"]);
    let (_, sj2, _) = run_json(&shrink_dir, &["--ai"]);
    let d1 = sj1["diagnostics"][0]["diff_lines"].clone();
    let d2 = sj2["diagnostics"][0]["diff_lines"].clone();
    assert_eq!(d1, d2, "seed replay must be deterministic");
    let joined = d1.to_string();
    assert!(
        joined.contains("50"),
        "expected shrunk counterexample 50, got {joined}"
    );
}

#[test]
fn chaos_600_mcp_cli_config_and_vm_isolation_soak() {
    let dir = fresh_temp("mcp_cli_soak");
    fs::write(
        dir.join("default.project.json"),
        "\u{FEFF}{\"name\":\"ChaosProj\",\"tree\":{\"$className\":\"DataModel\"}}",
    )
    .unwrap();
    fs::write(
        dir.join(".luaurc"),
        "\u{FEFF}{\"aliases\":{\"src\":\"src\"}}",
    )
    .unwrap();
    fs::write(dir.join("rbxtest.toml"), "\u{FEFF}timeout_ms = 5000\n").unwrap();
    fs::write(
        dir.join("hello.spec.luau"),
        "\u{FEFF}describe(\"Hello\", function()\n\ttest(\"ok\", function()\n\t\texpect(1).toBe(1)\n\tend)\nend)\n",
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
        let mut lines = vec![
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#.to_string(),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_tests","arguments":{}}}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"run_tests","arguments":{"timeout_ms":"bad"}}}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_coverage","arguments":{"limit":-5}}}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"run_benchmarks","arguments":{"path":123}}}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"no_such_tool","arguments":{}}}"#.to_string(),
            r#"{"jsonrpc":"2.0","id":8,"method":"unknown/method"}"#.to_string(),
        ];
        for i in 0..240 {
            match i % 6 {
                0 => lines.push(String::new()),
                1 => lines.push("{bad json".to_string()),
                2 => lines.push(format!(r#"{{"jsonrpc":"2.0","id":{},"method":"ping"}}"#, 100 + i)),
                3 => lines.push(format!(r#"{{"jsonrpc":"2.0","id":{},"params":[]}}"#, 100 + i)),
                4 => lines.push(format!(r#"{{"jsonrpc":"2.0","id":{},"method":"tools/call","params":{{"name":"run_tests","arguments":{{"path":"../../does_not_exist_{i}"}}}}}}"#, 100 + i)),
                _ => lines.push(format!(r#"{{"jsonrpc":"2.0","id":{},"method":"tools/call","params":{{"name":"nope_{i}","arguments":{{"big":"{}"}}}}}}"#, 100 + i, "a".repeat(2048))),
            }
        }
        for line in lines {
            writeln!(stdin, "{line}").unwrap();
        }
        stdin.flush().unwrap();
    }
    let mcp_out = child.wait_with_output().unwrap();
    assert!(mcp_out.status.success(), "mcp crashed on adversarial input");
    let reader = BufReader::new(mcp_out.stdout.as_slice());
    let mut valid_responses = 0usize;
    for line in reader.lines() {
        let l = line.unwrap();
        let v: Value = serde_json::from_str(&l).unwrap_or_else(|e| panic!("bad mcp line {l}: {e}"));
        assert_eq!(v["jsonrpc"].as_str(), Some("2.0"));
        valid_responses += 1;
    }
    assert!(
        valid_responses >= 150,
        "too few responses: {valid_responses}"
    );

    for shell in ["zsh", "bash", "fish", "powershell"] {
        let comp = Command::new(bin_path())
            .args(["completions", shell])
            .output()
            .unwrap();
        assert!(comp.status.success(), "completions {shell} failed");
        assert!(!comp.stdout.is_empty());
    }

    let doc = Command::new(bin_path())
        .args(["doctor"])
        .arg(&dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(doc.status.success());
    let _: Value = serde_json::from_slice(&doc.stdout).unwrap();

    let report_dir = fresh_temp("reports");
    let junit = report_dir.join("junit.xml");
    let lcov = report_dir.join("lcov.info");
    let (rc, rjson, rerr) = run_json(
        &dir,
        &[
            "--coverage",
            "--junit",
            junit.to_str().unwrap(),
            "--lcov",
            lcov.to_str().unwrap(),
            "--github-annotations",
            "--cloud-dry-run",
            "--jobs",
            "0",
            "--bail",
            "-F",
        ],
    );
    assert_eq!(rc, 0, "stderr={rerr} json={rjson}");
    assert!(junit.is_file());
    assert!(lcov.is_file());

    let bad_toml = fresh_temp("bad_toml");
    fs::write(bad_toml.join("rbxtest.toml"), "[[[invalid").unwrap();
    let bad_out = Command::new(bin_path()).arg(&bad_toml).output().unwrap();
    assert!(!bad_out.status.success());

    let soak_dir = fresh_temp("vm_soak_80");
    for i in 0..80 {
        fs::write(
            soak_dir.join(format!("soak_{i:02}.spec.luau")),
            format!(
                r##"
describe("Soak{i}", function()
	test("isolated globals and DataStore", function()
		expect(_G.LEAKED_BY_OTHER).toBeNil()
		_G.LEAKED_BY_OTHER = {i}
		local env = sandbox.create()
		local ds = env.DataStore:GetDataStore("Shared")
		expect(ds:GetAsync("counter")).toBeNil()
		ds:SetAsync("counter", {i})
		expect(ds:GetAsync("counter")).toBe({i})
	end)
end)
"##
            ),
        )
        .unwrap();
    }
    let (_, s1, se1) = run_json(&soak_dir, &["--coverage", "--jobs", "4"]);
    let (_, s2, se2) = run_json(&soak_dir, &["--coverage", "--jobs", "4"]);
    assert_eq!(s1["passed"].as_u64(), Some(80), "{se1}");
    assert_eq!(s2["passed"].as_u64(), Some(80), "{se2}");
    assert_eq!(s1["failed"].as_u64(), Some(0));
    assert_eq!(s2["failed"].as_u64(), Some(0));

    let seq_dir = fresh_temp("vm_soak_40_seq");
    for i in 0..40 {
        fs::write(
            seq_dir.join(format!("seq_{i:02}.spec.luau")),
            format!(
                "describe(\"Seq{i}\", function()\n\ttest(\"ok\", function()\n\t\texpect({i} + 1).toBe({})\n\tend)\nend)\n",
                i + 1
            ),
        )
        .unwrap();
    }
    let (sc, sj, _) = run_json(&seq_dir, &["--jobs", "1"]);
    assert_eq!(sc, 0);
    assert_eq!(sj["passed"].as_u64(), Some(40));
}
