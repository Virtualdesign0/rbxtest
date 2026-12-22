#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

const PROJECT: &str =
    r#"{"name":"chaos","tree":{"$className":"DataModel","ServerScriptService":{"$path":"src"}}}"#;

/// Loads with GetAsync and saves with SetAsync: loses data when a player hops servers.
const NAIVE: &str = r#"
local Players = game:GetService("Players")
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
local data = {}
local function save(player)
	if data[player] then
		pcall(function() store:SetAsync(player.UserId, data[player]) end)
	end
end
Players.PlayerAdded:Connect(function(player)
	local ok, saved = pcall(function() return store:GetAsync(player.UserId) end)
	if ok then data[player] = saved or { coins = 0 } end
end)
Players.PlayerRemoving:Connect(function(player) save(player) data[player] = nil end)
game:BindToClose(function() for _, p in Players:GetPlayers() do save(p) end end)
return { get = function(player) return data[player] end }
"#;

/// Every change goes straight through UpdateAsync, so there is nothing to lose.
const SAFE: &str = r#"
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
return {
	earn = function(player)
		return pcall(function()
			return store:UpdateAsync(player.UserId, function(old)
				local new = old or { coins = 0 }
				new.coins += 10
				return new
			end)
		end)
	end,
	read = function(player)
		local options = Instance.new("DataStoreGetOptions")
		options.UseCache = false
		local saved = store:GetAsync(player.UserId, options)
		return if saved then saved.coins else 0
	end,
}
"#;

fn run(name: &str, spec: &str) -> (bool, String) {
    let dir: PathBuf = std::env::temp_dir().join(format!("rbxtest_cluster_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("default.project.json"), PROJECT).unwrap();
    fs::write(dir.join("src/Naive.luau"), NAIVE).unwrap();
    fs::write(dir.join("src/Safe.luau"), SAFE).unwrap();
    fs::write(dir.join("data.spec.luau"), spec).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_rbxtest"))
        .arg(&dir)
        .arg("--ai")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    (out.status.success(), text)
}

const NAIVE_SPEC: &str = r#"
test.chaos("coins survive", {
	start = function() require("ServerScriptService.Naive") end,
	actions = {
		earn = function(player)
			local data = require("ServerScriptService.Naive").get(player)
			if data then data.coins += 10 end
		end,
	},
})
"#;

#[test]
fn finds_shrinks_and_replays_a_lost_save() {
    let (ok, first) = run("naive", NAIVE_SPEC);
    assert!(!ok, "a naive saver must fail:\n{first}");
    assert!(first.contains("overwrote a save it never saw"), "{first}");
    assert!(first.contains("<- lost"), "{first}");
    assert!(first.contains("teleports to Server"), "{first}");
    let steps: usize = first
        .split("Timeline (")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .and_then(|n| n.parse().ok())
        .expect("timeline header");
    assert!(steps <= 5, "expected a short scenario:\n{first}");

    let seed = first
        .split("add seed = ")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .expect("seed hint");
    let replay_spec = NAIVE_SPEC.replace("\tstart =", &format!("\tseed = {seed},\n\tstart ="));
    let (ok, replay) = run("naive_replay", &replay_spec);
    assert!(!ok);
    let timeline = |text: &str| {
        text.split("Timeline (")
            .nth(1)
            .and_then(|rest| rest.split("```").next())
            .map(str::to_string)
    };
    assert_eq!(
        timeline(&first),
        timeline(&replay),
        "a seed must replay exactly"
    );
}

#[test]
fn safe_code_passes_and_retries_after_a_lost_reply_are_caught() {
    let (ok, text) = run(
        "safe",
        r#"
test.chaos("confirmed coins are never lost", {
	start = function() require("ServerScriptService.Safe") end,
	actions = {
		earn = function(player, _, world)
			if require("ServerScriptService.Safe").earn(player) then
				world.model[player.UserId] = (world.model[player.UserId] or 0) + 10
			end
		end,
	},
	check = function(world)
		for _, player in world.players do
			local coins = require("ServerScriptService.Safe").read(player)
			expect(coins).toBeGreaterThanOrEqual(world.model[player.UserId] or 0)
		end
	end,
})
"#,
    );
    assert!(ok, "false alarm on safe code:\n{text}");

    let (ok, text) = run(
        "double_grant",
        r#"
test.chaos("a retried purchase pays once", {
	faults = { crash = false, crashDuringSave = false },
	start = function() require("ServerScriptService.Safe") end,
	actions = {
		buy = function(player, _, world)
			world.model[player.UserId] = (world.model[player.UserId] or 0) + 10
			while not require("ServerScriptService.Safe").earn(player) do
				task.wait(1)
			end
		end,
	},
	check = function(world)
		for _, player in world.players do
			local coins = require("ServerScriptService.Safe").read(player)
			expect(coins).toBeLessThanOrEqual(world.model[player.UserId] or 0)
		end
	end,
})
"#,
    );
    assert!(
        !ok,
        "a blind retry pays twice when a reply is lost:\n{text}"
    );
    assert!(
        text.contains("the write was applied, but the server got an error back"),
        "{text}"
    );
}

#[test]
fn cloud_follows_the_documented_rules() {
    let (ok, text) = run(
        "cloud_rules",
        r#"
local function rule(name, check)
	test.chaos(name, { runs = 1, steps = 1, faults = false, check = check })
end

rule("GetAsync is cached for 4 seconds and UseCache = false skips it", function()
	local store = game:GetService("DataStoreService"):GetDataStore("Cache")
	store:SetAsync("k", 1)
	expect(store:GetAsync("k")).toBe(1)
	local other = game:GetService("DataStoreService"):GetDataStore("Cache")
	expect(other).toBe(store)
	expect(store:GetAsync("missing")).toBeNil()
	local before = os.clock()
	store:GetAsync("k")
	-- Reading the clock itself moves it by a microsecond.
	expect(os.clock() - before).toBeLessThan(0.001)
	local options = Instance.new("DataStoreGetOptions")
	options.UseCache = false
	store:GetAsync("k", options)
	expect(os.clock() - before).toBeGreaterThan(0.001)
	task.wait(5)
	before = os.clock()
	store:GetAsync("k")
	expect(os.clock() - before).toBeGreaterThan(0.001)
end)

rule("UpdateAsync retries conflicts, cancels on nil and refuses to yield", function()
	local store = game:GetService("DataStoreService"):GetDataStore("Update")
	local done = 0
	for _ = 1, 5 do
		task.spawn(function()
			store:UpdateAsync("n", function(old) return (old or 0) + 1 end)
			done += 1
		end)
	end
	repeat task.wait() until done == 5
	expect(store:GetAsync("n")).toBe(5)
	expect(store:UpdateAsync("n", function() return nil end)).toBeNil()
	expect(store:GetAsync("n")).toBe(5)
	expect(function()
		store:UpdateAsync("n", function(old) task.wait(1) return old end)
	end).toThrow("must not yield")
end)

rule("values, metadata, versions and key listing", function()
	local store = game:GetService("DataStoreService"):GetDataStore("Misc")
	expect(function() store:SetAsync("bad", { part = Instance.new("Folder") }) end).toThrow("Cannot store")
	expect(function() store:SetAsync("bad", { fn = function() end }) end).toThrow("Cannot store")
	expect(function() store:SetAsync(string.rep("k", 51), 1) end).toThrow("50 character")
	local v1 = store:SetAsync("a", 1, { 7 })
	store:SetAsync("a", 2)
	expect(store:GetVersionAsync("a", v1)).toBe(1)
	local _, info = store:GetVersionAsync("a", v1)
	expect(info:GetUserIds()).toEqual({ 7 })
	expect(store:RemoveAsync("a")).toBe(2)
	expect(store:GetAsync("a")).toBeNil()
	store:SetAsync("b", 1)
	local names = {}
	for _, key in store:ListKeysAsync(nil, 50, nil, true):GetCurrentPage() do table.insert(names, key.KeyName) end
	expect(names).toEqual({ "b" })
	expect(store:IncrementAsync("count", 5)).toBe(5)
end)

rule("MemoryStore expires, sorts and hides read queue items", function()
	local MemoryStore = game:GetService("MemoryStoreService")
	local map = MemoryStore:GetSortedMap("Scores")
	map:SetAsync("low", "x", 60, 1)
	map:SetAsync("high", "y", 60, 9)
	local top = map:GetRangeAsync(Enum.SortDirection.Descending, 1)
	expect(top[1].key).toBe("high")
	local hash = MemoryStore:GetHashMap("Hash")
	hash:SetAsync("k", 1, 5)
	expect(hash:GetAsync("k")).toBe(1)
	task.wait(6)
	expect(hash:GetAsync("k")).toBeNil()

	local queue = MemoryStore:GetQueue("Jobs", 10)
	queue:AddAsync("normal", 600)
	queue:AddAsync("urgent", 600, 5)
	local items = queue:ReadAsync(1, false, 0)
	expect(items).toEqual({ "urgent" })
	local rest, id = queue:ReadAsync(5, false, 0)
	expect(rest).toEqual({ "normal" })
	queue:RemoveAsync(id)
	task.wait(11)
	expect((queue:ReadAsync(5, false, 0))).toEqual({ "urgent" })
end)

local heard = {}
test.chaos("messages reach every other server", {
	faults = false,
	runs = 30,
	start = function(server)
		game:GetService("MessagingService"):SubscribeAsync("news", function(message)
			heard[message.Data.from .. ">" .. server.Name] = true
		end)
	end,
	actions = {
		publish = function(_, server)
			game:GetService("MessagingService"):PublishAsync("news", { from = server.Name })
		end,
	},
})
test("messages crossed servers", function()
	expect(heard["Server A>Server B"]).toBe(true)
	expect(heard["Server B>Server A"]).toBe(true)
end)
"#,
    );
    assert!(ok, "{text}");
}

#[test]
fn explains_wrong_usage_instead_of_passing_silently() {
    let cases = [
        (
            "typo",
            r#"test.chaos("x", { action = {} })"#,
            "unknown option 'action'",
        ),
        (
            "fault",
            r#"test.chaos("x", { faults = { explode = true } })"#,
            "Unknown fault 'explode'",
        ),
        (
            "idle",
            r#"test.chaos("x", { runs = 5 , start = function() end })"#,
            "checked nothing",
        ),
        (
            "bug",
            r#"test.chaos("x", { start = function() local n = nil; n.x = 1 end })"#,
            "already errors with no faults",
        ),
        (
            "captured",
            r#"local wait = task.wait
test.chaos("x", { start = function() wait(1) end })"#,
            "belongs to the spec file",
        ),
    ];
    std::thread::scope(|scope| {
        for (name, spec, expected) in cases {
            scope.spawn(move || {
                let (ok, text) = run(&format!("usage_{name}"), spec);
                assert!(!ok, "{name} should fail");
                assert!(
                    text.contains(expected),
                    "{name}: missing {expected:?} in\n{text}"
                );
            });
        }
    });
}

/// Loads with GetAsync, then saves its own copy through UpdateAsync.
fn update_saver(callback: &str) -> String {
    format!(
        r#"
local function get(player) return _G.data and _G.data[player] end
test.chaos("coins survive", {{
	runs = 300,
	start = function()
		_G.data = {{}}
		local Players = game:GetService("Players")
		local store = game:GetService("DataStoreService"):GetDataStore("Coins")
		local function save(player)
			local data = _G.data[player]
			if data then
				pcall(function() store:UpdateAsync(player.UserId, {callback}) end)
			end
		end
		Players.PlayerAdded:Connect(function(player)
			local ok, saved = pcall(function() return store:GetAsync(player.UserId) end)
			if ok then _G.data[player] = saved or {{ coins = 0, gems = 0 }} end
		end)
		Players.PlayerRemoving:Connect(function(player) save(player) _G.data[player] = nil end)
		game:BindToClose(function() for _, p in Players:GetPlayers() do save(p) end end)
	end,
	actions = {{
		earn = function(player) if get(player) then get(player).coins += 10 end end,
	}},
}})
"#
    )
}

#[test]
fn update_async_that_ignores_the_old_value_is_caught() {
    for (name, callback) in [
        ("whole", "function() return data end"),
        (
            "one_field",
            "function(old) old = old or { gems = 0 } old.coins = data.coins return old end",
        ),
    ] {
        let (ok, text) = run(&format!("update_{name}"), &update_saver(callback));
        assert!(!ok, "{name} must be caught:\n{text}");
        assert!(
            text.contains("whose callback ignores the old value"),
            "{name}:\n{text}"
        );
    }
}

#[test]
fn update_async_that_uses_the_old_value_is_not_blamed() {
    std::thread::scope(|scope| {
        for (name, callback) in [
            (
                "highest",
                "function(old) if old and old.coins >= data.coins then return nil end return data end",
            ),
            (
                "max",
                "function(old) return { coins = math.max(old and old.coins or 0, data.coins), gems = 0 } end",
            ),
            (
                "add",
                "function(old) old = old or { coins = 0, gems = 0 } old.coins += 1 return old end",
            ),
            (
                "last_server",
                "function(old) old = old or { coins = 0 } old.server = game.JobId old.at = os.time() return old end",
            ),
        ] {
            scope.spawn(move || {
                let (ok, text) = run(&format!("update_ok_{name}"), &update_saver(callback));
                assert!(ok, "false alarm on {name}:\n{text}");
            });
        }
    });
}

#[test]
fn request_limits_follow_the_documentation() {
    let (ok, text) = run(
        "limits",
        r#"
local function rule(name, check, limits)
	test.chaos(name, { runs = 1, steps = 1, faults = false, limits = limits, check = check })
end
local function flood(count, fn)
	local done, errors = 0, {}
	for i = 1, count do
		task.spawn(function()
			local ok, err = pcall(fn, i)
			done += 1
			if not ok then table.insert(errors, err) end
		end)
	end
	return function() return done == count end, errors
end
local function writes(errors)
	local store = game:GetService("DataStoreService"):GetDataStore("Flood")
	return flood(500, function(i) store:SetAsync("k" .. i, i) end)
end

rule("a flood fills the budget, then the queue of 30, then drops", function(world)
	local finished, errors = writes()
	world:WaitUntil(finished, 300)
	-- 300 + 2 players * 20 = 340 go at once, 30 wait, 130 are dropped.
	expect(#errors).toBe(130)
	expect(errors[1]).toMatch("^302")
	expect(world:Now()).toBeGreaterThan(70)
end)

rule("limits = false removes them", function(world)
	local finished, errors = writes()
	world:WaitUntil(finished, 300)
	expect(#errors).toBe(0)
end, false)

rule("budgets can be read and lowered per server", function(world)
	local Data = game:GetService("DataStoreService")
	local store = Data:GetDataStore("Budget")
	local Write = Enum.DataStoreRequestType.StandardWrite
	local before = Data:GetRequestBudgetForRequestType(Write)
	expect(before).toBeGreaterThan(300)
	Data:SetRateLimitForRequestType(Write, 2, 0)
	expect(Data:GetRequestBudgetForRequestType(Write)).toBe(2)
	local started = os.clock()
	for i = 1, 3 do store:SetAsync("k" .. i, i) end
	expect(os.clock() - started).toBeGreaterThan(20)
	expect(function() Data:SetRateLimitForRequestType(Write, 1, 999) end).toThrow("perPlayerLimit")
	expect(function() Data:SetRateLimitForRequestType(Enum.DataStoreRequestType.UpdateAsync, 1, 1) end).toThrow("does not accept")
end)

rule("one key takes 4 MB of writes per minute", function()
	local store = game:GetService("DataStoreService"):GetDataStore("Big")
	local big = string.rep("x", 1500 * 1024)
	local started = os.clock()
	store:SetAsync("k", big)
	store:SetAsync("k", big)
	expect(os.clock() - started).toBeLessThan(10)
	store:SetAsync("k", big)
	expect(os.clock() - started).toBeGreaterThan(55)
	store:SetAsync("other", 1)
end)

rule("memory store quotas", function(world)
	local map = game:GetService("MemoryStoreService"):GetHashMap("Quota")
	expect(function() map:SetAsync("k", string.rep("x", 33 * 1024), 60) end).toThrow("ItemValueSizeTooLarge")
	map:SetAsync("a", string.rep("x", 31 * 1024), 60)
	map:SetAsync("b", string.rep("x", 31 * 1024), 60)
	expect(function() map:SetAsync("c", string.rep("x", 31 * 1024), 60) end).toThrow("TotalMemoryOverLimit")
	map:SetAsync("a", 1, 60)
	map:SetAsync("c", string.rep("x", 31 * 1024), 60)
	local finished, errors = flood(1500, function() map:GetAsync("a") end)
	world:WaitUntil(finished, 60)
	expect(#errors).toBeGreaterThan(200)
	expect(errors[1]).toMatch("TotalRequestsOverLimit")
end)

rule("messaging quotas", function()
	local Messaging = game:GetService("MessagingService")
	local connections = {}
	for i = 1, 36 do connections[i] = Messaging:SubscribeAsync("t" .. i, function() end) end
	expect(function() Messaging:SubscribeAsync("one too many", function() end) end).toThrow("subscription limit")
	connections[1]:Disconnect()
	Messaging:SubscribeAsync("fits again", function() end)
	expect(function() Messaging:PublishAsync("", 1) end).toThrow("1 to 80")
end)

-- A server that saves in a loop has no budget left for the save that matters.
test.chaos("throttled saves die with their server", {
	runs = 1,
	steps = 1,
	players = 1,
	faults = false,
	settle = 120,
	start = function(server, world)
		if server.Name == "Server Final" then return end
		local store = game:GetService("DataStoreService"):GetDataStore("Loop")
		game:GetService("DataStoreService"):SetRateLimitForRequestType(Enum.DataStoreRequestType.StandardWrite, 1, 0)
		game:BindToClose(function()
			for i = 1, 10 do
				task.spawn(function() store:SetAsync("k" .. i, i) end)
			end
			task.wait(60)
		end)
	end,
	check = function(world)
		expect(world:Saved("Loop", "k1")).toBe(1)
		expect(world:Saved("Loop", "k9")).toBeNil()
	end,
})
"#,
    );
    assert!(ok, "{text}");
}

#[test]
fn every_frame_signal_fires_in_order_and_on_simulated_servers() {
    let (passed, report) = run(
        "frame_signals",
        r#"
local RunService = game:GetService("RunService")
test("order within one frame", function()
	local order = {}
	for _, name in { "Heartbeat", "PostSimulation", "PreSimulation", "Stepped", "PreAnimation" } do
		RunService[name]:Connect(function() table.insert(order, name) end)
	end
	sandbox.Clock:Step(1 / 60)
	expect(table.concat(order, " ")).toBe("PreAnimation Stepped PreSimulation PostSimulation Heartbeat")
end)
for _, name in { "PreAnimation", "PreSimulation", "PostSimulation", "PreRender", "RenderStepped" } do
	test(name .. " alone makes the clock run frames", function()
		sandbox.reset()
		local count = 0
		game:GetService("RunService")[name]:Connect(function() count += 1 end)
		sandbox.Clock:Advance(1)
		expect(count > 50).toBe(true)
	end)
end
-- Some save libraries send their requests from PostSimulation.
test.chaos("a save queue driven by PostSimulation works", {
	runs = 10,
	faults = false,
	start = function()
		local waiting = {}
		game:GetService("Players").PlayerAdded:Connect(function(player) table.insert(waiting, player) end)
		game:GetService("RunService").PostSimulation:Connect(function()
			local player = table.remove(waiting)
			if player then require("ServerScriptService.Safe").earn(player) end
		end)
	end,
	actions = { idle = function() end },
	check = function(world)
		for _, player in world.players do
			world:WaitUntil(function() return require("ServerScriptService.Safe").read(player) > 0 end, 30)
		end
	end,
})
"#,
    );
    assert!(passed, "{report}");
}
