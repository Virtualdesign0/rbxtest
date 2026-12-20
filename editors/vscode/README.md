# rbxtest VS Code Extension

A zero-dependency VS Code extension for running `rbxtest` from the editor:

- **Test Explorer:** Run individual `describe()` or `test()` blocks, spec files, or the full suite from the Testing sidebar.
- **Inline coverage:** Shows covered lines in green (`✓ 12x`) and uncovered lines in red (`✗ 0x uncovered`) inside open `.luau` editors and in VS Code's native Test Coverage view.
- **Status bar menu:** Click `rbxtest` in the bottom-left status bar to run tests, toggle coverage highlights, copy an `--ai` report, or open `rbxtest ui`.

The extension requires a trusted workspace before running `rbxtest` and only resolves the binary from `~/.rokit/bin`, `~/.cargo/bin`, `PATH`, or the machine-scoped `rbxtest.binaryPath` setting.

## Local Install

```bash
ln -s "$(pwd)/editors/vscode" "$HOME/.vscode/extensions/rbxtest-vscode"
```

Reload VS Code afterward, or open `editors/vscode` and press `F5` to run an Extension Development Host.
