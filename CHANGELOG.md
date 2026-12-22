# Changelog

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
