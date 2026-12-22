# rbxtest

`rbxtest` is a headless Roblox Luau test runner written in Rust on top of embedded Luau 748 (`mlua`). It runs specs, coverage, benchmarks, mutation tests, and an MCP server from the terminal without Roblox Studio.

<p align="center">
  <img src="assets/demo.svg" alt="rbxtest terminal demo" width="880" />
</p>

## Install

`rbxtest` is a standalone CLI binary and does not require VS Code, Rust, or Rokit. The VS Code extension below is optional.

### Prebuilt Binary (No Rust or Rokit Needed)

Download the zip archive for your platform from [GitHub Releases](https://github.com/Virtualdesign0/rbxtest/releases) (for example `rbxtest-0.3.0-windows-x86_64.zip` on Windows or `rbxtest-0.3.0-macos-aarch64.zip` on Apple Silicon macOS) and extract `rbxtest.exe` or `rbxtest`.

You can run it directly against a saved Roblox Studio place file:

```bash
# Windows (PowerShell)
.\rbxtest.exe mygame.rbxl -w

# macOS / Linux
./rbxtest mygame.rbxl -w
```

### Rokit

```toml
[tools]
rbxtest = "Virtualdesign0/rbxtest@0.3.0"
```

### Cargo

```bash
cargo install --git https://github.com/Virtualdesign0/rbxtest
```

Or from a local checkout:

```bash
cargo install --path .
```

### VS Code Extension

The extension is installed separately from the CLI. Once installed, it automatically finds the Rokit or Cargo `rbxtest` binary and adds play buttons in the Testing sidebar, green/red inline coverage highlights in open `.luau` files, Problems panel errors, and a status bar menu.

Install the `rbxtest` CLI first (via prebuilt binary, Rokit, or Cargo), then download `rbxtest-vscode-<version>.vsix` from [GitHub Releases](https://github.com/Virtualdesign0/rbxtest/releases):

```bash
code --install-extension rbxtest-vscode-0.3.0.vsix
```

You can also open the Command Palette (`Cmd+Shift+P` / `Ctrl+Shift+P`) and pick `Extensions: Install from VSIX...`. See [`editors/vscode/README.md`](editors/vscode/README.md) for installing from a local clone on macOS, Linux, or Windows.

## Getting Started

### 1. Initialize a project

```bash
rbxtest init
```

This creates:

- `tests/example.spec.luau` (starter spec)
- `types/rbxtest.d.luau` (global type definitions for `luau-lsp`)
- `.luaurc` (sets `languageMode` to `strict` if missing)
- `.vscode/tasks.json` and `.vscode/settings.json`

### 2. Write a test for your module

```luau
--!strict
local env = sandbox.fromDefault()
local ShopService = env:require("ServerScriptService.ShopService")

describe("ShopService", function()
	test("gives coins on a timer", function()
		local player = env.Players:Add("Hero", 101)
		local paid = false

		task.delay(10, function()
			paid = ShopService.payout(player, 25)
		end)

		env.Clock:Advance(9)
		expect(paid).toBe(false)

		env.Clock:Advance(1)
		expect(paid).toBe(true)
	end)
end)
```

Relative string requires (`require("../src/shared/ItemCatalog")`) and `.luaurc` / Pesde aliases work as well.

### 3. Run tests

```bash
rbxtest                                        # run all tests
rbxtest Shop                                   # filter by file, suite, or test name
rbxtest -w                                     # re-run on save
rbxtest --coverage --html reports/index.html   # coverage summary + HTML report
rbxtest ui                                     # full-screen terminal UI
```

### 4. Optional `rbxtest.toml`

If your project does not use `default.project.json`, or you want custom defaults:

```toml
min_coverage = 80
timeout_ms = 30000
max_memory_mb = 512

[roots]
ReplicatedStorage = "src/shared"
ServerScriptService = "src/server"
```

See [`docs/USAGE.md`](docs/USAGE.md) for the full usage guide, matchers, sandbox API, benchmarks, mutation testing, MCP, and Open Cloud options.

### Roblox Studio without Rojo or folders

If your game lives only in Roblox Studio (no Rojo, no VS Code, no script folders):

1. Inside Studio, add a `ModuleScript` named `Shop.spec` next to your module (for example inside `ServerStorage`) and use normal `require(script.Parent.Shop)`.
2. Save the place with `File -> Save to File As...` as `mygame.rbxl` or `mygame.rbxlx`.
3. Run tests directly on that file:

```bash
rbxtest mygame.rbxl                  # run all *.spec and *TestServer ModuleScripts inside the place
rbxtest mygame.rbxl -w               # re-run automatically every time you press Ctrl+S in Studio
rbxtest bench mygame.rbxl            # run *.bench ModuleScripts inside the place
```

This also works on exported `.rbxm` and `.rbxmx` model files.

## Usage

```bash
rbxtest init                                        # create starter spec, types/rbxtest.d.luau, .luaurc, and VS Code tasks
rbxtest                                             # run all tests in the current directory
rbxtest Shop                                        # run tests matching "Shop"
rbxtest -w                                          # watch files and re-run on save
rbxtest --coverage --min-coverage 80 --lcov coverage/lcov.info
rbxtest --coverage --html reports/rbxtest.html      # self-contained HTML report with line heatmap
rbxtest -u                                          # update .snap snapshot files
rbxtest --repeat 5 --shuffle --seed 42              # check for flaky or order-dependent tests
rbxtest --timeout 5000 --max-memory-mb 128          # per-test CPU and Luau heap limits
rbxtest bench                                       # run *.bench.luau microbenchmarks
rbxtest bench --html reports/bench.html             # HTML benchmark report with 60 FPS frame budget charts
rbxtest mutate --min-score 75 --timeout 5000        # run in-memory parallel mutation tests
rbxtest mcp                                         # start the MCP stdio server
rbxtest --ai                                        # print compact Markdown failure diagnostics
rbxtest doctor                                      # check project config, aliases, types, and test discovery
rbxtest completions zsh                             # generate completions (zsh, bash, fish, powershell)
rbxtest --cloud-dry-run                             # preview Open Cloud v2 payload for Studio-only tests
rbxtest ui                                          # open the full-screen terminal UI
```

## Features

### Virtual time and Roblox runtime

Test cooldowns, daily rewards, MemoryStore TTL expiration, and retry backoff without waiting on wall-clock time. The sandbox provides `Players`, `DataStoreService`, `MemoryStoreService`, `RunService`, `HttpService`, `CollectionService`, `MarketplaceService`, `MessagingService`, `LogService`, `Workspace`, and `game:BindToClose` driven by one virtual clock. Classes, properties, defaults and enums come from Roblox's API data, so a typo in a property name fails the test.

```luau
--!strict
describe("PassiveIncomeService", function()
	test("pays 25 coins every 10 seconds across one minute", function()
		local player = sandbox.Players:Add("Hero", 101)

		sandbox.Clock:Advance(60)
		expect(player:GetAttribute("Coins")).toBe(150)
	end)
end)
```

### Snapshots and table diffs

```luau
test("matches starter profile schema", function()
	expect({
		Coins = 100,
		Level = 1,
		Items = { "WoodenSword", "HealthPotion" },
	}).toMatchSnapshot()
end)
```

Mismatches print a `file:line` location and an LCS line diff:

```text
   ✗ Economy > matches starter profile snapshot  [ASSERT]
     --> tests/economy.spec.luau:3
       2 │ test("matches starter profile snapshot", function()
   ▸   3 │   expect(profile).toMatchSnapshot()
         │   ^ Snapshot mismatch (Economy > matches starter profile snapshot 1)
       4 │ end)
     - Snapshot
     + Received
       {
     -   Coins = 100,
     +   Coins = 250,
         Level = 1,
       }
     note: run `rbxtest -u` to update snapshots
```

### Fault injection

Simulate DataStore outages, throttling, latency, HTTP timeouts, and shutdown flushes deterministically:

```luau
local DS = game:GetService("DataStoreService")
local Http = game:GetService("HttpService")

DS:SimulateOutage(2)
DS:SimulateThrottle(1)
DS:SimulateLatency(0.25)
DS:SetBudget(0)
sandbox.TriggerBindToClose()

Http:MockRoute("https://api.example.com/status", { ok = true })
Http:SimulateTimeout("api.example.com", 1)
expect(Http:GetRequests()).toHaveLength(1)
```

### Property-based testing

`test.prop` runs edge cases (`0`, `-1`, `math.huge`, `NaN`, empty strings) plus deterministic random samples from `arb` generators, then shrinks any failing input to a smaller counterexample.

```luau
test.prop("clamping keeps balance non-negative", {
	balance = arb.int(0, 10000),
	delta = arb.int(-10000, 10000),
}, function(input)
	local nextBalance = applyDelta(input.balance, input.delta)
	expect(nextBalance).toBeGreaterThanOrEqual(0)
end)
```

### Chaos tests for player data

`test.chaos` runs your real save code on several simulated servers that share one DataStore. Servers crash, players hop and requests fail in hundreds of seeded scenarios. This is what a failure looks like:

```text
Server A overwrote a save it never saw
  2.0s  Server A  Player1 joins
  2.1s  Server A  GetAsync Coins/1 -> nil
  4.0s  Server A  Player1 teleports to Server B
  4.1s  Server A  SetAsync Coins/1 <- {coins=0}
  4.9s  Server B  GetAsync Coins/1 -> {coins=0}
  5.8s  Server B  Player1 does: earn
  6.9s  Server B  Player1 teleports to Server A
  7.0s  Server B  SetAsync Coins/1 <- coins 0 -> 10
  7.2s  Server A  GetAsync Coins/1 -> {coins=0} (4 s cache)
  9.3s  Server A  SetAsync Coins/1 <- coins 10 -> 0
```

See [docs/USAGE.md](docs/USAGE.md#chaos-tests-for-player-data) for options and limits.

### Coverage and HTML reports

Line and function hit counts come from Luau's native VM compiler (`set_coverage_level(1)` and `Function::coverage`), merged across worker VMs. Export standard LCOV with `--lcov`, gate CI with `--min-coverage`, or generate a single self-contained HTML report with `--html` (test explorer, line heatmap, flakiness table, slowest tests, and `default-src 'none'` CSP).

### Flaky test detection

Use `--repeat N`, `--shuffle`, and `--seed <num>` to run suites multiple times in randomized order (file order, test order, and Cmdr batch order). When a test fails under a shuffle, `rbxtest` prints the seed so you can replay the same order locally.

### Benchmarks and mutation testing

`rbxtest bench` runs `*.bench.luau` files and reports `ops/sec`, `p50`/`p95`/`p99` latency, share of a 16.67ms 60 FPS frame budget, and Luau GC bytes per op. Save and compare baselines in CI:

```bash
rbxtest bench --save bench-baseline.json
rbxtest bench --compare bench-baseline.json --threshold 15
```

`rbxtest mutate` flips Luau operators (`>`/`>=`, `==`/`~=`, `+`/`-`, `and`/`or`, `true`/`false`) in memory across parallel Rayon workers without editing files on disk, then reports surviving mutants and your mutation score.

### AI coding agents (MCP and --ai)

`rbxtest` works directly with AI coding agents such as Claude Code, Cursor, and Windsurf on both Rojo folder projects and `.rbxl`/`.rbxlx` files.

`rbxtest mcp` speaks Model Context Protocol (`2024-11-05`) over stdio JSON-RPC 2.0 and exposes `list_tests`, `run_tests`, `get_coverage`, and `run_benchmarks`.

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

`rbxtest --ai` prints compact Markdown failure diagnostics with `file:line`, code frames, diffs, exact rerun commands, and separated `[SANDBOX]` markers so agents do not scrape ANSI output or rewrite game code for Studio-only APIs. You can also copy the `--ai` report with `c` in `rbxtest ui` or via the VS Code extension's `rbxtest: Copy AI Diagnostic Report` command.

### Sandboxing and safety

- Built with `#![forbid(unsafe_code)]` and `unwrap_used`, `expect_used`, and `panic` denied across `src/`.
- Every Luau VM runs with `lua.sandbox(true)` (frozen standard libraries) and isolated per-run `--timeout` and `--max-memory-mb` guards.
- `require`, `sandbox.fromRojo`, `sandbox.fromPlace`, Rojo `$path` (including `optional` entries), snapshots, diagnostics, HTML inline source views, and TUI editor actions are confined to the workspace root. Symlink escapes, directory/project cycles, and non-Luau reads like `.env` are rejected.
- Binary `.rbxl`/`.rbxm` headers and chunk sizes are pre-validated before `rbx_binary` decoding, and XML `.rbxlx`/`.rbxmx` inputs reject `DOCTYPE`/`ENTITY` declarations and excessive nesting.
- MCP requests are confined to the server root, reject disabled `0` timeout/memory limits, and cap stdin line reads at 4 MiB.
- Open Cloud requests send credentials through stdin-piped `curl --config -` (`data-raw`, `--proto =https`, `task_path` validation, and `ROBLOX_*` env key restriction).
- Terminal output strips CSI/OSC escape sequences and uses POSIX single quotes for rerun commands.

### Project support

- Rojo (`default.project.json`), non-Rojo `[roots]` in `rbxtest.toml`, binary and XML place/model files (`.rbxl`, `.rbxlx`, `.rbxm`, `.rbxmx`).
- Pesde (`pesde.toml`, `roblox_packages`, `luau_packages`, `lune_packages`) and `.luaurc` require aliases.
- Vitest-style `*.spec.luau`, TestEZ and Jest-Lua specs as they are, and in-game Cmdr `*TestServer.luau` suites.
- Embedded `types/rbxtest.d.luau` definitions for `--!strict` checking with `luau-lsp`.
- Optional dependency-free VS Code extension under [`editors/vscode/`](editors/vscode/README.md) with Test Explorer, inline coverage highlights, and workspace trust checks.

## Real-World Test Note

On a 257-module Roblox game using Blink 1.0, ProfileStore, Replica, and 95 Cmdr `*TestServer.luau` suites, `rbxtest` runs all 95 suites (5,818 test steps, 0 failed, 1 skipped) in about 8 seconds on macOS without Studio.

## GitHub Actions

```yaml
- name: Run Roblox Luau tests
  run: |
    rbxtest --coverage --min-coverage 80 \
      --lcov coverage/lcov.info \
      --junit test-results.xml \
      --github-annotations
```

## Architecture

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for how VM isolation, the virtual clock, bytecode coverage, diffing, MCP, and safety guards work.

## License

[MIT](LICENSE)
