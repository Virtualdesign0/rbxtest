# Changelog

## Unreleased

### New

- Jest-Lua specs run as they are: `require` of `JestGlobals`, `jest.fn`, `jest.spyOn`, `jest.mock`, fake timers, `done` callbacks and promises. `*.test.luau` files that use `JestGlobals` are found too.
- TestEZ specs need no changes any more: all chains, `expect.extend`, the context argument, `FOCUS`, `SKIP`, `FIXME` and specs that return a function.
- New matchers: `toStrictEqual`, `toMatchObject`, `toHaveProperty`, `toContainEqual`, `toBeInstanceOf`, `toBeNaN`, the `toHaveReturned` family and more, plus rules such as `expect.any("number")` inside compared values. Also `test.each`, `test.todo` and `test.failing`.
- Tests can yield. `task.wait()`, `WaitForChild` and `signal:Wait()` move the virtual clock on.
- Classes, properties, defaults and enums come from Roblox's API data. Unknown members, wrong value types and unknown enum items are errors with the text Roblox gives. `strict_instances = false` in `rbxtest.toml` turns this off.
- Data types have all their methods and operators, among them `CFrame`, `SharedTable`, `Font` and `DateTime` formatting. With the same seed, `Random` gives the same numbers as in Roblox.
- Humanoids die, walk and play animations. Tweens pass through the values in between and can pause, repeat and reverse. Teams, bans, reserved servers, product info, `QueryDescendants`, `ListDataStoresAsync` and actor messages work.
- Chaos tests report a saved table whose named fields Roblox drops because it also has a list part.
- `mock.fn()` works wherever Roblox wants a function, for example in `event:Connect`.

### Changed

- An error in a `task.spawn` thread or an event handler now fails the test that was running. It used to stop the code that started the thread.
- DataStore and MemoryStore in normal tests follow the same rules as in chaos tests: limits on names, sizes and types, versions, metadata and expiry.
- When a player leaves, `PlayerRemoving` fires first, and then the character is removed.
- `MarketplaceService:GetProductInfo` needs `SetProductInfo` first.

### Fixed

- `types/rbxtest.d.luau` did not load in luau-lsp, so there was no autocomplete for `expect`, `test` and the rest. Copy the new file from this repository, or delete yours and run `rbxtest init` again.
- `rbxtest init` wrote an example test with a type error, and a VS Code setting in an old format.
- `RunService.PreAnimation`, `PreSimulation`, `PostSimulation` and `PreRender` existed but never fired. Code that depends on them, such as the Lapis save library, used to hang.
- `humanoid.Health = 0` did not fire `Died` or `HealthChanged`.
- `FindFirstChild` and `WaitForChild` did not find a child when the name was given as a number.
- Setting an instance as its own parent never ended.
- `JSONDecode` kept `null` as a special value instead of `nil`.
- Errors that rbxtest raises itself pointed at the first line of the test instead of the line that caused them.
- A full memory was sometimes reported as a cancelled test.

## 0.2.0

- `test.chaos`: runs server code on several simulated servers with shared DataStore, MemoryStore and MessagingService while servers crash, players hop and requests fail. Failures are shrunk, shown as a timeline and replayable by seed. Includes the documented request limits and finds `UpdateAsync` callbacks that ignore the old value.
- Modules are compiled once per run, so `sandbox.reset()` and `sandbox.fromDefault()` are faster.
- Fixed `expect(value):toMatchSnapshot("name")` (called with `:`), which never compared against the saved snapshot. Such snapshots get a new key, so run `rbxtest -u` once.
- Fixed a crash on Windows when the output is cut off, as in `rbxtest | head`.
- Fixed `DateTime` returning `nil` or erroring for some dates, mostly on Windows. `DateTime.fromIsoDate` now returns `nil` for impossible dates such as `2025-02-29`.

## 0.1.1

- Direct execution on `.rbxl`, `.rbxlx`, `.rbxm`, and `.rbxmx` files without Rojo or script folders on disk, discovering `*.spec`, `*TestServer`, and `*.bench` `ModuleScript`s inside the DOM with `script` bound so `require(script.Parent.Module)` works unchanged.
- Single-file `-w` watch mode for Roblox Studio `Ctrl+S` saves.
- VS Code `.vsix` packaging wired into GitHub Releases (`rbxtest-vscode-0.1.1.vsix`).
- Updated `assets/demo.svg` terminal capture and simplified prebuilt binary and Studio-only install documentation.

## 0.1.0

- Headless Rust + Luau 748 test runner using isolated `mlua` 0.12 worker VMs and Rayon parallelism.
- Project discovery for Rojo `default.project.json`, non-Rojo `[roots]` in `rbxtest.toml`, `.rbxl`/`.rbxlx`/`.rbxm`/`.rbxmx` files, Pesde packages, `.luaurc` aliases, TestEZ specs, and Cmdr `*TestServer.luau` suites.
- Deterministic virtual clock (`Clock:Advance`) shared across `task.*`, `os.clock`, `os.time`, `DateTime.now`, and `workspace:GetServerTimeNow`, plus `Players`, `DataStoreService`, `MemoryStoreService`, `RunService`, `HttpService`, `CollectionService`, `MarketplaceService`, `MessagingService`, `LogService`, `Workspace`, and `BindToClose`.
- Terminal output with progress bar, `file:line` diagnostics, grouped failures, separated `[SANDBOX]` limits, positional filters (`rbxtest Shop`), `--ai` Markdown output, and opt-in `rbxtest ui` TUI.
- Snapshot testing (`toMatchSnapshot`, `-u`) with LCS line diffs, and property-based testing (`test.prop` + `arb`) with counterexample shrinking.
- Fault injection helpers for `DataStoreService`, `MemoryStoreService`, `HttpService`, and async `TriggerBindToClose`.
- Native Luau VM line and function coverage with LCOV export and `--min-coverage` thresholds.
- Interactive self-contained HTML reports (`--html` and `bench --html`) with `default-src 'none'` CSP.
- Flaky test detection with `--repeat`, `--shuffle`, and deterministic `--seed` replay.
- `rbxtest bench` microbenchmarks (ops/sec, p50/p95/p99, 60 FPS budget %, GC alloc/op, `--save`/`--compare` gates) and in-memory parallel `rbxtest mutate` mutation testing.
- `rbxtest mcp` JSON-RPC 2.0 stdio server (`list_tests`, `run_tests`, `get_coverage`, `run_benchmarks`), `rbxtest doctor`, shell completions (`zsh`, `bash`, `fish`, `powershell`), and Open Cloud v2 hybrid dispatch (`--cloud`, `--cloud-dry-run`).
- Security hardening: `#![forbid(unsafe_code)]`, zero `.unwrap()`/`.expect()`/`panic!` in `src/`, `lua.sandbox(true)`, per-run `--timeout` and `--max-memory-mb` guards, workspace path confinement, Rojo cycle/symlink limits, binary/XML DOM validation with `catch_unwind`, MCP confinement and 4 MiB bounded stdin reader, stdin-piped Open Cloud auth with `task_path` validation and `ROBLOX_*` env restriction, POSIX single-quoted rerun commands, CSI/OSC 52 terminal sanitization, UTF-8-safe truncation, and VS Code workspace trust checks.
- CI workflows (Linux, macOS, Windows), RustSec advisory audit, Dependabot updates, `cargo-fuzz` targets, cross-platform Rokit release workflow, and a zero-dependency VS Code extension.
