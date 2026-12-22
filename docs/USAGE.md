# Usage Guide

This guide covers how to configure `rbxtest`, write tests, control the simulated Roblox runtime, collect coverage, run benchmarks and mutation tests, and connect MCP or Open Cloud.

## 1. Project Discovery and `rbxtest.toml`

When you run `rbxtest`, it scans the target folder (or walks up from a single file) for:

- `default.project.json`, any `*.project.json`, or a `.rbxl`/`.rbxlx` file (override with `-p` / `--project`).
- `.luaurc` require aliases and `pesde.toml` package directories (`roblox_packages`, `roblox_server_packages`, `luau_packages`, `lune_packages`).
- Test files matching `*.spec.luau`, `*.spec.lua`, `*TestServer.luau`, and `*TestServer.lua`. A `*.test.luau` or `*.test.lua` file counts too if it uses `JestGlobals`.
- Benchmark files matching `*.bench.luau` and `*.bench.lua`.

All of these can be customized in `rbxtest.toml` at the project root:

```toml
project = "default.project.json"
server_bootstrap = "ServerStorage.Source.ServerLoader"
min_coverage = 80.0
coverage_exclude = ["Packages/", "DevPackages/", "ServerPackages/"]
timeout_ms = 30000
max_memory_mb = 512
strict_instances = true

[roots]
ReplicatedStorage = "src/shared"
ServerScriptService = "src/server"

[cloud]
universe_id = 123456789
place_id = 987654321
api_key_env = "ROBLOX_OPEN_CLOUD_API_KEY"
timeout_secs = 60
```

Notes:

- `roots` merges filesystem folders directly into the `DataModel` tree, which is useful for repos without a Rojo project file.
- `server_bootstrap` selects the `ServerLoader` script executed before `*TestServer.luau` Cmdr suites.
- `strict_instances = false` turns off the errors for classes, members and enum items that Roblox does not have. They then read as `nil`.
- `cloud.api_key_env` must start with `ROBLOX_` and use only uppercase letters, digits, and underscores.

### Running directly on `.rbxl` / `.rbxlx` / `.rbxm` / `.rbxmx` (no Rojo or folders)

If your game lives only in Roblox Studio, you can pass the saved place or model file directly to `rbxtest`:

```bash
rbxtest mygame.rbxl
rbxtest mygame.rbxl -w
rbxtest mygame.rbxl --coverage --html report.html
rbxtest bench mygame.rbxl
```

Inside Studio, name test modules `<Name>.spec`, Cmdr suites `<Name>TestServer`, and benchmarks `<Name>.bench` (all as `ModuleScript`s). `script` is bound to the matching `ModuleScript` instance inside the DOM, so standard `require(script.Parent.Shop)` works without changing your code. With `-w`, `rbxtest` watches only that file in its parent directory and re-runs whenever Studio saves over it with `Ctrl+S`.

## 2. Writing Tests (`*.spec.luau`)

Each spec file runs in its own isolated Luau VM with `lua.sandbox(true)`.

### Structure and hooks

```luau
--!strict
describe("Inventory", function()
	local items: { string }

	beforeAll(function()
	end)

	beforeEach(function()
		items = {}
	end)

	afterEach(function()
	end)

	afterAll(function()
	end)

	test("adds items", function()
		table.insert(items, "Sword")
		expect(items).toHaveLength(1)
		expect(items).toContain("Sword")
	end)

	it("also supports it()", function()
		expect(true).toBeTruthy()
	end)

	test.skip("skipped test", function()
	end)
end)
```

`describe.only`, `describe.skip`, `test.only`, `test.skip`, `it.only`, and `it.skip` are supported. `test.todo("name")` is a reminder that shows up as skipped, and `test.failing` passes as long as its test fails.

`test.each` runs one test for several cases:

```luau
test.each({ { 1, 2, 3 }, { 2, 3, 5 } })("%d + %d = %d", function(a, b, sum)
	expect(a + b).toBe(sum)
end)

test.each({ { item = "Sword", price = 100 } })("$item costs $price", function(case)
	expect(Shop.priceOf(case.item)).toBe(case.price)
end)
```

A test can yield. `task.wait()`, `WaitForChild` and `signal:Wait()` move the virtual clock on by themselves, so you only need `Clock:Advance` to look at a moment in between. A test that waits for something that never happens fails with "Still waiting after everything else finished".

An error in a `task.spawn` thread or in an event handler does not stop the code that started it, as in Roblox, but the test that was running fails with it.

### Matchers

| Matcher | What it checks |
| --- | --- |
| `toBe(expected)` | Strict equality (`==`). |
| `toEqual(expected)` | Deep table equality with LCS diff on mismatch. |
| `toMatchSnapshot(hint?)` | Compares against `__snapshots__/<spec>.snap`. Update with `-u` / `--update`. |
| `toStrictEqual(expected)` | Like `toEqual`, and the metatables have to be the same too. |
| `toMatchObject(expected)` | Every field of `expected` is there. Other fields are ignored. |
| `toHaveProperty(path, value?)` | A field such as `"stats.coins"` or `"items[1]"` exists, with this value if you give one. |
| `toBeNil()` / `toBeDefined()` | `actual == nil` / `actual ~= nil`. |
| `toBeTruthy()` / `toBeFalsy()` | Luau truthiness (`~= nil and ~= false`). |
| `toBeTypeOf(name)` | Checks `typeof(actual) == name` (supports Roblox types like `Vector3`, `CFrame`, `Instance`). |
| `toBeInstanceOf(class)` | `class` is the metatable of `actual`, or one that it inherits from. |
| `toBeNaN()` | `actual ~= actual`. |
| `toBeGreaterThan(n)` / `toBeGreaterThanOrEqual(n)` | Numeric `>` / `>=`. |
| `toBeLessThan(n)` / `toBeLessThanOrEqual(n)` | Numeric `<` / `<=`. |
| `toBeCloseTo(expected, precision?)` | `math.abs(actual - expected) <= 10^-(precision or 4)`. |
| `toContain(item)` | Substring match for strings, value membership for tables. |
| `toContainEqual(item)` | Like `toContain`, but compares deeply. |
| `toMatch(pattern)` | `string.match(actual, pattern) ~= nil`. |
| `toHaveLength(len)` | `#actual == len` for strings and tables. |
| `toThrow(substr?)` | Calls function via `pcall` and checks it throws (and optionally matches `substr`). |
| `toHaveBeenCalled()` | Checks a `mock.fn()` spy was called at least once. |
| `toHaveBeenCalledTimes(count)` | Checks exact call count on a `mock.fn()` spy. |
| `toHaveBeenCalledWith(...)` | Checks at least one call matched the given arguments deeply. |
| `toHaveBeenNthCalledWith(n, ...)` / `toHaveBeenLastCalledWith(...)` | The same for one call. |
| `toHaveReturned()` / `toHaveReturnedTimes(count)` | A spy returned without an error. |
| `toHaveReturnedWith(value)` / `toHaveNthReturnedWith(n, value)` / `toHaveLastReturnedWith(value)` | What a spy returned. |

Inside a value that is compared deeply you can put a rule in place of an exact value: `expect.anything()`, `expect.any("number")` (or a class), `expect.objectContaining({ ... })`, `expect.arrayContaining({ ... })`, `expect.stringContaining(text)` and `expect.stringMatching(pattern)`.

```luau
expect(profile).toEqual({ Coins = expect.any("number"), Name = "Ada" })
```

Every matcher can be inverted with `.never` or `["not"]`:

```luau
expect(value).never.toBeNil()
expect(fn)["not"].toThrow()
```

### Specs written for TestEZ or Jest-Lua

Both run as they are, without a test place and without installing the framework.

- **TestEZ:** chains such as `expect(x).to.equal(y)`, `expect(x).to.be.near(y, limit)`, `expect(x).to.be.a("string")`, `expect(x).to.be.ok()`, `expect(fn).to.throw(message)` and `expect(x).to.never.equal(y)`, `expect.extend`, the context argument of hooks and tests, `itFOCUS`, `itSKIP`, `itFIXME`, `describeFOCUS`, `describeSKIP`, `FOCUS()` and `SKIP()`. A spec can return a function.
- **Jest-Lua:** `require` of a module named `JestGlobals` gives rbxtest's own functions, even if the package is not installed. `jest.fn`, `jest.spyOn`, `jest.mock`, `jest.resetModules`, `jest.isolateModules` and `jest.requireActual` work, and the timer functions such as `jest.advanceTimersByTime` move the virtual clock. A test can take a `done` callback or return a promise. Other members of `jest` raise an error that names them.

### Mocks and spies

```luau
local spy = mock.fn(function(a: number, b: number)
	return a + b
end)

expect(spy(2, 3)).toBe(5)
expect(spy).toHaveBeenCalledTimes(1)
expect(spy).toHaveBeenCalledWith(2, 3)

spy:mockReturnValueOnce(99)
expect(spy(1, 1)).toBe(99)

spy:mockReturnValue(42)
expect(spy(0, 0)).toBe(42)

spy:mockClear()
spy:mockReset()
```

A spy also has `mockImplementation`, `mockImplementationOnce` and `mockReturnThis`. You can pass it wherever Roblox wants a function, such as `event:Connect(spy)` or `task.delay(5, spy)`.

### Property-based testing

`test.prop` tests edge values first and then runs deterministic random samples, shrinking failing inputs down to a smaller counterexample.

```luau
test.prop("abs is never negative", arb.int(-10000, 10000), function(n)
	expect(math.abs(n)).toBeGreaterThanOrEqual(0)
end, { runs = 100, seed = 42, maxShrinks = 60 })
```

Available generators under `arb`:

- `arb.int(min?, max?)`
- `arb.number(min?, max?)`
- `arb.exploitNumber()` (includes `0`, `-1`, `math.huge`, `-math.huge`, `NaN`)
- `arb.string(maxLen?)`
- `arb.bool()`
- `arb.oneOf(choices)`
- `arb.array(elem, minOrMaxLen?, maxLen?)`
- `arb.record({ field = arb... })`

### Chaos tests for player data

`test.chaos` runs your real server code on several simulated servers that share one DataStore, MemoryStore and MessagingService. Players join, leave and hop while servers crash and requests fail. Each scenario comes from a seed. A failure is shrunk to a few steps, printed as a timeline, and can be replayed.

```luau
test.chaos("coins survive server hops", {
	-- Runs on every new server. Leave it out to run every Script in ServerScriptService.
	start = function()
		require("ServerScriptService.PlayerData").Start()
	end,
	-- What players do. Picked at random.
	actions = {
		earn = function(player)
			local PlayerData = require("ServerScriptService.PlayerData")
			if PlayerData.GetProfile(player) then
				PlayerData.AddCoins(player, 10)
			end
		end,
	},
	-- Runs at the end on a healthy server that every player has joined. Optional.
	check = function(world)
		for _, player in world.players do
			local data = world:WaitUntil(function()
				return require("ServerScriptService.PlayerData").GetProfile(player)
			end)
			expect(data.Coins).toBeGreaterThanOrEqual(0)
		end
	end,
})
```

Without a `check`, the test still fails when a server overwrites another server's save it never saw. That covers `SetAsync`, `RemoveAsync` and `UpdateAsync` callbacks that ignore the old value. Ordered data stores are left out.

It also fails when a server saves a table that has both a list part and named fields, such as `{ "Sword", coins = 5 }`. Roblox keeps only the list and drops `coins` without an error. `lostUpdates = false` turns both checks off.

For `UpdateAsync`, a suspicious callback is called again with different old values to see whether its answer changes. If a callback replaces only some fields, the test fails only when a number goes back to what that server knew before. Write a `check` for anything finer.

| Option | Default | Meaning |
| --- | --- | --- |
| `servers`, `players`, `steps` | `2`, `2`, `20` | Size of one scenario. |
| `runs` | `200` | How many seeds to try. |
| `seed` | none | Replay only this scenario. |
| `faults` | all on | `false`, or a table such as `{ crash = false, errors = 0.2 }`. |
| `limits` | `true` | Roblox request limits. `0.1` leaves a tenth of the game-wide limits, as if other servers used the rest. `false` turns them off. |
| `settle` | `60` | Virtual seconds between the last server closing and `check`. |

| Fault | What happens |
| --- | --- |
| `crash` | The server disappears: no `PlayerRemoving`, no `BindToClose`. |
| `shutdown` | Normal shutdown with `BindToClose`, killed after 30 seconds. |
| `errors` | A request fails and changes nothing. |
| `lostReplies` | A write is applied, but the server gets an error. |
| `crashDuringSave` | The write is applied and the server dies before the reply. |
| `lostMessages` | A MessagingService message never arrives. |
| `slow` | A request takes up to 4 seconds longer. |

`start`, `actions` and `check` run on a simulated server, so use the globals `game`, `task` and `require` inside them. A local captured at the top of the spec file belongs to the spec, not to a server. `world.model` is an empty table for your own bookkeeping in each scenario, and `world:Saved(store, key)` reads the stored value directly.

Many save libraries lock a player's data to one server, and after a crash that lock stays until it expires. If `check` never finishes, set `settle` a little above the lock time, for example `settle = 1900` for a 30 minute lock.

A crash can always lose progress that was not saved yet. If your check counts every coin, turn `crash` and `crashDuringSave` off.

Limits follow the Roblox documentation: request budgets for the whole game, 30 waiting requests per queue, 4 MB of writes and 25 MB of reads per key and minute, and the MemoryStore and MessagingService quotas. A waiting request is lost if its server dies. `GetRequestBudgetForRequestType` and `SetRateLimitForRequestType` work. Roblox does not document how bursts are counted, so a budget starts full and refills evenly. Per-partition limits and total storage are not simulated.

Treat a failure as a lead: confirm it in Roblox before you report a bug in someone else's library.

## 3. Controlling the Roblox Sandbox

### Creating environments

- `sandbox.fromDefault()` loads the auto-discovered project tree (`default.project.json`, `rbxtest.toml` `[roots]`, or place/model file).
- `sandbox.fromRojo(path)` loads a specific Rojo JSON project file inside the workspace.
- `sandbox.fromPlace(path)` loads a `.rbxl`, `.rbxlx`, `.rbxm`, or `.rbxmx` file inside the workspace.
- `sandbox.create()` creates an empty `DataModel`.
- `sandbox.reset()` replaces the active default environment with a fresh copy.

Environment methods:

- `env:require(target)` requires a `ModuleScript` instance, dotted `DataModel` path string (`"ReplicatedStorage.Shared.Math"`), or relative/alias file path.
- `env:RunScript(target)` runs a `Script`, `LocalScript`, or `ModuleScript`.
- `env:Find(path)` looks up an instance by dotted path.
- `env:GetRemote(path)` looks up a remote instance and errors if missing.
- `env:SetContext("server" | "client")` sets the active `RunService` context.
- `env:SetPlaceInfo({ PlaceId = ..., GameId = ..., CreatorId = ... })` overrides place metadata.
- `env:CreateClient(localPlayer)` returns a client-scoped view with `RunService:IsClient() == true`, `Players.LocalPlayer == localPlayer`, and its own module cache.

### Instances

Class names, properties, defaults and enums come from Roblox's own API data. A typo is an error with the text that Roblox gives, such as `Sise is not a valid member of Part "Workspace.Part"`, and a property only takes values of its type.

Characters, tweens, teams, data stores and many other parts act as they do in a game: `humanoid.Health = 0` fires `Died`, a tween passes through the values in between, and a player who leaves takes the character along. Physics, rendering and input are not simulated. A method that rbxtest does not know says so, and the test can supply its own:

```luau
part.GetTouchingParts = function()
	return { floor }
end
```

Some values have to come from the test. Describe a product with `MarketplaceService:SetProductInfo(id, { Name = "Sword", PriceInRobux = 25 })` before code asks for it, and hand out items with `MarketplaceService:GrantGamePass(userId, passId)` or `GrantAsset(player, assetId)`. `TeleportService:GetTeleports()` lists all teleports.

### Virtual clock and players

`Clock:Now()`, `os.clock()`, `os.time()`, `DateTime.now()`, and `workspace:GetServerTimeNow()` share the same virtual clock. Two readings at the same moment differ by a microsecond, because a real clock never gives the same value twice.

```luau
local env = sandbox.fromDefault()
local player = env.Players:Add("Builder", 42)
player:SpawnCharacter()

local fired = false
task.delay(30, function()
	fired = true
end)

env.Clock:Advance(29)
expect(fired).toBe(false)

env.Clock:Advance(1)
expect(fired).toBe(true)

env.Clock:Step(1 / 60)
env.Clock:Flush()
env.Clock:Reset()
```

### Fault injection and shutdown hooks

```luau
local DS = game:GetService("DataStoreService")
DS:SimulateOutage(2)
DS:SimulateThrottle(1)
DS:SimulateLatency(0.25)
DS:SetBudget(0)

local MS = game:GetService("MemoryStoreService")
MS:SimulateOutage(1)
MS:SimulateLatency(0.1)

local Http = game:GetService("HttpService")
Http:MockRoute("https://api.example.com/status", { ok = true })
Http:SimulateTimeout("api.example.com", 1)
expect(Http:GetRequests()).toHaveLength(1)

sandbox.TriggerBindToClose(30)
```

## 4. Coverage and HTML Reports

Coverage uses Luau's bytecode hit counters directly (no source rewriting):

```bash
rbxtest --coverage
rbxtest --coverage --min-coverage 80 --lcov coverage/lcov.info
rbxtest --coverage --include-packages
rbxtest --coverage --html reports/rbxtest.html
rbxtest --junit test-results.xml --github-annotations
```

By default, vendor folders (`Packages/`, `DevPackages/`, `ServerPackages/`, `roblox_packages/`, `roblox_server_packages/`, `luau_packages/`, `lune_packages/`, `node_modules/`) are excluded. The HTML report is self-contained (zero external CDN requests, `default-src 'none'` CSP) and includes a test explorer, line-by-line coverage heatmap, flaky tests table, and slowest tests chart.

## 5. Flaky Test Detection and Resource Limits

```bash
rbxtest --repeat 5 --shuffle
rbxtest --shuffle --seed 42
rbxtest --timeout 5000 --max-memory-mb 128
```

- `--repeat N` runs the suite `N` times (`1..=1000`) and reports any test that both passed and failed across runs.
- `--shuffle` randomizes spec file order, intra-file test order, and Cmdr batch order. Pass the printed `--seed` to reproduce a failure.
- `--timeout MS` enforces a per-test CPU interrupt timeout (default `30000`, `0` disables).
- `--max-memory-mb MB` enforces a per-test Luau heap memory limit (default `512`, `0` disables).

## 6. Microbenchmarks (`*.bench.luau`)

```luau
--!strict
describe("Table utils", function()
	bench("sort 200 items", function()
		local t = table.create(200)
		for i = 1, 200 do
			t[i] = 201 - i
		end
		table.sort(t)
	end, { warmup = 10, iterations = 200 })
end)
```

Run and compare against a saved baseline:

```bash
rbxtest bench
rbxtest bench --time-ms 300 --save bench-baseline.json
rbxtest bench --compare bench-baseline.json --threshold 15
rbxtest bench --html reports/bench.html
```

Output reports `ops/sec`, `p50`, `p95`, `p99`, percentage of a 16.67ms 60 FPS frame budget, and Luau GC bytes allocated per operation.

## 7. Mutation Testing

`rbxtest mutate` flips operators (`==`/`~=`, `<=`/`<`, `>=`/`>`, `<`/`<=`, `>`/`>=`, `+`/`-`, `and`/`or`, `true`/`false`) purely in memory across parallel Rayon workers and re-runs your specs against each mutant. Your files on disk are never modified.

```bash
rbxtest mutate
rbxtest mutate --file ShopService --max-mutants 100 --min-score 75
rbxtest mutate --timeout 5000 --max-memory-mb 256 --json
```

Baseline tests must pass before mutation testing starts.

## 8. Open Cloud Hybrid Mode

For suites that hit Studio-only APIs and report `[SANDBOX]`, you can preview or dispatch just those files to Roblox Open Cloud Luau Execution v2:

```bash
rbxtest --cloud-dry-run
rbxtest --cloud --universe-id 123456789 --place-id 987654321
```

Set `ROBLOX_OPEN_CLOUD_API_KEY` in your environment or `.env` (or configure `[cloud]` in `rbxtest.toml`). Credentials are piped to `curl --config -` over stdin with `--proto =https`, never passed on the command line.

## 9. MCP Server and VS Code

Add `rbxtest` to your MCP client config (for example `.mcp.json`):

```json
{
  "mcpServers": {
    "rbxtest": {
      "command": "rbxtest",
      "args": ["mcp", "."]
    }
  }
}
```

Tools exposed over stdio JSON-RPC 2.0:

- `list_tests`: lists `*.spec.luau`, `*TestServer.luau`, and `*.bench.luau` files.
- `run_tests`: runs tests with optional `path`, `filter`, `coverage`, `update_snapshots`, `timeout_ms`, `max_memory_mb`, `repeat`, `shuffle`, and `seed`.
- `get_coverage`: returns total coverage plus lowest-coverage files and uncovered line ranges.
- `run_benchmarks`: runs benchmarks with optional `path`, `filter`, `iterations`, and `time_ms`.

MCP requests are confined to the server root, reject `timeout_ms: 0` and `max_memory_mb: 0`, and cap stdin lines at 4 MiB.

For workflows without MCP, run `rbxtest --ai` to print compact Markdown failure diagnostics with `file:line`, code frames, diffs, exact rerun commands, and separated `[SANDBOX]` markers ready to paste into or read from AI coding agents.

For the VS Code extension, see [`editors/vscode/README.md`](../editors/vscode/README.md).

## 10. CLI Reference

| Command | Purpose |
| --- | --- |
| `rbxtest [PATH_OR_FILTER]` | Run tests (same as `rbxtest run`). |
| `rbxtest ui [PATH]` | Open the full-screen terminal UI (`--no-watch` to disable watching). |
| `rbxtest bench [PATH_OR_FILTER]` | Run `*.bench.luau` benchmarks and compare baselines. |
| `rbxtest mutate [PATH]` | Run in-memory parallel mutation testing. |
| `rbxtest mcp [PATH]` | Start the MCP stdio server rooted at `PATH`. |
| `rbxtest doctor [PATH]` | Check `rbxtest.toml`, project file, aliases, types, suites, and Open Cloud key status. |
| `rbxtest completions <SHELL>` | Print completions for `zsh`, `bash`, `fish`, or `powershell`. |
| `rbxtest init [PATH]` | Create starter spec, `types/rbxtest.d.luau`, `.luaurc`, and VS Code files. |

Common flags for `run`: `-p`/`--project`, `-f`/`--filter`, `-c`/`--coverage`, `--min-coverage`, `--include-packages`, `--lcov`, `--junit`, `--html`, `--github-annotations`, `-w`/`--watch`, `-j`/`--jobs`, `--json`, `--ai`, `-F`/`--failures-only`, `--show-sandbox`, `-v`/`--verbose`, `--bail`, `--timeout`, `--max-memory-mb`, `--repeat`, `--shuffle`, `--seed`, `-u`/`--update`, `--cloud`, `--cloud-dry-run`, `--universe-id`, `--place-id`.
