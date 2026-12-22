# Architecture

`rbxtest` is a single-binary headless execution engine for Roblox Luau projects. This file covers the main design choices, concurrency model, and trade-offs.

## 1. Overview

```text
CLI / MCP / TUI Frontends (src/cli.rs, src/mcp.rs, src/tui.rs)
                          │
                          ▼
   Project & Config Loader (src/config.rs, src/project/)
   • Rojo default.project.json  • rbxtest.toml [roots]
   • rbx_binary / rbx_xml DOM   • .luaurc + pesde.toml aliases
                          │
                          ▼
    Execution Coordinator (src/runner.rs, src/bench.rs)
    • Rayon worker pool for *.spec.luau isolation
    • Shared-boot VM for in-game Cmdr *TestServer.luau suites
                          │
                          ▼
        mlua 0.12 / Luau 748 Host Bridge (src/runtime/vm.rs)
        • lua.sandbox(true), per-run VmLimits (timeout + heap)
        • Compiler::set_coverage_level(1) + Function::coverage
        • Snapshot I/O, JSON codec, monotonic clock, GC heap
                          │
                          ▼
           Embedded Luau Sandbox (luau/*.luau via include_str!)
           • Virtual task/clock scheduler
           • DataModel, Instances, Signals, Datatypes, Services
           • Fault injection, snapshots, LCS diff, property tests
```

## 2. Per-Spec Isolated VMs (`mlua` + `rayon`)

`mlua::Lua` is `!Send` and `!Sync` because a single Luau VM holds non-atomic allocator and GC state. To run specs in parallel without shared mutable state or a global mutex:

1. The project tree (`VirtualNode`) is loaded once into an immutable `Send + Sync` Rust struct before execution starts.
2. Each `*.spec.luau` file runs on a Rayon worker thread that creates a fresh `mlua::Lua` (Luau 748) VM with `lua.sandbox(true)`, mounts the tree, runs the spec, collects coverage, and drops the VM.
3. Errors and coverage data are converted into plain owned Rust structs (`SpecFileResult`, `CoverageReport`) at the thread boundary, so the crate stays free of `unsafe`.

**Cmdr `*TestServer.luau` trade-off:** Frameworks with in-game Cmdr self-tests (for example, a 257-module game with 95 Cmdr suites) expect one `ServerLoader` boot pass followed by suites running against live server systems. `rbxtest` detects `*TestServer.luau` files and runs them in a shared booted VM through `execute_cmdr_batch`, sending progress updates back to Rust over `host.onProgress`.

## 3. Virtual Clock and Scheduler

In `luau/runtime.luau`, `task.wait`, `task.delay`, `task.defer`, `task.spawn`, `os.clock`, `os.time`, `DateTime.now`, and `workspace:GetServerTimeNow` share one virtual clock:

- **Shared epoch:** `os.time()`, `DateTime.now()`, and `workspace:GetServerTimeNow()` use the same base (`1700000000 + virtualNow`).
- **Float rounding guard:** `task.wait(duration)` checks if IEEE-754 rounding makes `wakeAt - virtualNow < duration` and adds `1e-9` when needed.
- **Re-entrant resume:** When a callback tries to resume a coroutine whose status is `normal` (which happens in libraries like ProfileStore), `resumeSafe` queues the resume onto the deferred queue instead of throwing `cannot resume normal coroutine`.
- **Async `TriggerBindToClose`:** Spawns all `game:BindToClose` handlers and steps the virtual clock in 50ms increments up to Roblox's 30-second shutdown budget until they finish.

### Roblox API data

`src/reflection.rs` reads classes, properties, defaults and enums from `rbx_reflection_database`. That crate has no methods, events or callbacks, so `scripts/update-members.py` writes those to `src/runtime/members.txt`. `luau/instance.luau` uses both for errors, defaults and conversions, and `luau/classes.luau` holds the behaviour of single classes. A spec file only pays for the classes it uses.

## 4. Native Luau VM Coverage

Instead of regex instrumentation or AST rewriting (which shifts line numbers):

1. `host.compileModule` compiles user modules with `Compiler::new().set_coverage_level(1)`.
2. Each compiled `mlua::Function` is kept in the Lua registry (`RegistryKey`) until the VM ends.
3. After execution, `Function::coverage` reads Luau's bytecode hit counters per line and function.
4. Worker `CoverageReport` maps are summed deterministically and written as standard LCOV (`SF`, `FN`, `FNDA`, `DA`, `LF`, `LH`, `end_of_record`).

## 5. Diagnostics, Diffs, and Shrinking

- **Classification (`src/diagnose.rs`):** Failures are tagged as `Assertion`, `RuntimeError`, `LoadError`, or `SandboxLimit` (Studio-only APIs like live Cmdr `Dispatcher:EvaluateAndRun` or client rendering). Separating `[SANDBOX]` makes it clear which errors are mock gaps rather than game bugs.
- **LCS diff (`luau/test_api.luau`):** `toEqual` and `toMatchSnapshot` serialize values deterministically (sorted keys, canonical Roblox datatypes) and compute a Longest Common Subsequence line diff used by the CLI, TUI, HTML report, and `--ai` output.
- **Property shrinking (`test.prop` + `arb`):** Tests edge cases (`0`, `-1`, `math.huge`, `NaN`, empty/null-byte strings) before deterministic xorshift32 samples. On failure, greedy shrinking runs up to 60 steps to report a smaller counterexample and replay seed.

## 6. Chaos Tests (`luau/chaos.luau`, `luau/cloud.luau`, `luau/limits.luau`)

- **One world, many servers:** every simulated server is a normal sandbox whose scheduler shares one clock with the others. Each timer belongs to a server. When a server dies, its timers and threads are dropped.
- **Requests have three moments:** sent, applied, answered. The cloud applies a request on its own thread, so a write lands even if its server died, and an answer can be lost after the write.
- **Seeds:** the steps come from the seed. The fate of a request comes from the seed plus server name, request name and how many times it was made, so removing one step does not reshuffle the rest.
- **`UpdateAsync` probes:** probing calls user code extra times, which can change what happens next. So a probe either ends the scenario as a failure, or the scenario restarts from its seed without that probe.
- **Shrinking:** drops steps, faults, slow requests and pauses while the same kind of failure remains.
- **Speed:** servers tick every 0.1 virtual seconds while something happens and every second while idle.

## 7. MCP Server (`src/mcp.rs`)

`rbxtest mcp` implements Model Context Protocol (`2024-11-05`) over stdio JSON-RPC 2.0 with no extra runtime dependencies:

- Tool calls (`list_tests`, `run_tests`, `get_coverage`, `run_benchmarks`) run with `quiet_print = true` and `show_progress = false` so stdout only carries JSON-RPC messages.
- Paths are confined to the server root, disabling `timeout_ms` or `max_memory_mb` via `0` is rejected, and stdin lines are bounded at 4 MiB.

## 8. Security and Parser Guards

- **Workspace confinement (`src/project/mod.rs`):** `confine_existing_path` and `confine_new_path` canonicalize roots and targets to block `..` traversal and symlink escapes. `host.resolveFile` and `host.readFile` only serve `.luau`/`.lua` files up to 16 MiB.
- **Rojo and DOM validation (`src/project/rojo.rs`, `src/project/dom.rs`):** Tracks visited directories and project files to stop symlink and circular `.project.json` loops. Pre-validates binary `.rbxl`/`.rbxm` headers and chunk sizes before calling `rbx_binary`, rejects XML `DOCTYPE`/`ENTITY` declarations and deep nesting before `rbx_xml`, and wraps DOM parsing in `catch_unwind`.
- **Open Cloud and terminal safety (`src/cloud.rs`, `src/diagnose.rs`):** Sends API keys via stdin-piped `curl --config -` using `data-raw` and `--proto =https`, validates `task_path` and restricts `api_key_env` to `ROBLOX_*`. Strips CSI/OSC escape sequences and bidi override chars from terminal output and quotes rerun commands with POSIX single quotes.

## 9. Rust Lint Rules

Configured in `Cargo.toml` and enforced in CI (`.github/workflows/ci.yml`):

- `[lints.rust] unsafe_code = "forbid"`
- `[lints.clippy] unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`, `todo = "deny"`, `unimplemented = "deny"`, `dbg_macro = "deny"`
- Embedded `types/rbxtest.d.luau` definitions ship inside the binary and are written by `rbxtest init` for `--!strict` checks with `luau-lsp`.
