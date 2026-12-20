# Contributing to `rbxtest`

## Requirements

- Rust stable (`rustc` 1.85+, Edition 2024)
- Node.js 20+ (if editing `editors/vscode/`)

## Checks

CI runs these on Linux, macOS, and Windows:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
node --check editors/vscode/extension.js
```

`Cargo.toml` enforces `unsafe_code = "forbid"` and denies `unwrap_used`, `expect_used`, and `panic` in `src/`.

## Adding a Roblox API or Fix

1. Update the mock under `luau/` (`datatypes.luau`, `instance.luau`, `services.luau`, `runtime.luau`).
2. Update `types/rbxtest.d.luau` if you add or change a public test or sandbox helper.
3. Add a unit test under `src/` or an integration test under `tests/`.
4. Run `cargo test --locked` and `cargo clippy --all-targets -- -D warnings`.

## Releasing

1. Bump `version` in `Cargo.toml` and `editors/vscode/package.json`, and update `CHANGELOG.md`.
2. Confirm `cargo test --locked` passes.
3. Push a version tag (`git tag v0.1.0 && git push origin main --tags`). `.github/workflows/release.yml` builds and uploads Rokit-compatible zip archives and `SHA256SUMS.txt` for all 5 targets.
