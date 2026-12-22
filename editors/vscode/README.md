# rbxtest VS Code Extension

A zero-dependency VS Code extension for running `rbxtest` from the editor:

- **Test Explorer:** Run individual `describe()` or `test()` blocks, spec files, or the full suite from the Testing sidebar.
- **Inline coverage:** Shows covered lines in green (`✓ 12x`) and uncovered lines in red (`✗ 0x uncovered`) inside open `.luau` editors and in VS Code's native Test Coverage view.
- **Status bar menu:** Click `rbxtest` in the bottom-left status bar to run tests, toggle coverage highlights, copy an `--ai` report, or open `rbxtest ui`.

The extension requires a trusted workspace before running `rbxtest` and only resolves the binary from `~/.rokit/bin`, `~/.cargo/bin`, `PATH`, or the machine-scoped `rbxtest.binaryPath` setting.

## Prerequisites

Install the `rbxtest` CLI first via the prebuilt binary from [GitHub Releases](https://github.com/Virtualdesign0/rbxtest/releases), Rokit (`rbxtest = "Virtualdesign0/rbxtest@0.3.0"`), or Cargo (`cargo install --git https://github.com/Virtualdesign0/rbxtest`).

## Install from VSIX (Recommended)

Download `rbxtest-vscode-<version>.vsix` from [GitHub Releases](https://github.com/Virtualdesign0/rbxtest/releases), then install it from the terminal:

```bash
code --install-extension rbxtest-vscode-0.3.0.vsix
```

Or in VS Code, press `Cmd+Shift+P` (macOS) / `Ctrl+Shift+P` (Windows/Linux), run `Extensions: Install from VSIX...`, and select the downloaded `.vsix` file.

## Install from Source

### macOS / Linux

```bash
git clone https://github.com/Virtualdesign0/rbxtest
ln -s "$(pwd)/rbxtest/editors/vscode" "$HOME/.vscode/extensions/rbxtest-vscode"
```

### Windows (PowerShell)

```powershell
git clone https://github.com/Virtualdesign0/rbxtest
Copy-Item -Recurse .\rbxtest\editors\vscode "$env:USERPROFILE\.vscode\extensions\rbxtest-vscode"
```

Reload VS Code afterward, or open `editors/vscode` and press `F5` to launch an Extension Development Host.
