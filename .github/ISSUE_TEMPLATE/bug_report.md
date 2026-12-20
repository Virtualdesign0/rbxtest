---
name: Bug Report
about: Report a crash, sandbox discrepancy, or unexpected test behavior
title: "[Bug]: "
labels: bug
---

## Summary

Describe what happened vs. what happens in real Roblox Studio.

## Reproduction

Minimal `.spec.luau` or command that reproduces the issue:

```luau
--!strict
describe("repro", function()
	test("fails unexpectedly", function()

	end)
end)
```

## Environment

- `rbxtest --version`:
- OS (macOS / Linux / Windows):
- Project layout (Rojo / Pesde / `rbxtest.toml` / `.rbxl`):
