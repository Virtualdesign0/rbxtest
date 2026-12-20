"use strict";

const vscode = require("vscode");
const cp = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

const EXCLUDE_GLOB =
  "**/{.git,target,node_modules,Packages,DevPackages,ServerPackages,roblox_packages,luau_packages}/**";

function resolveBinary() {
  const cfg = vscode.workspace.getConfiguration("rbxtest");
  const configured = (cfg.get("binaryPath") || "rbxtest").trim();
  const exe = process.platform === "win32" ? "rbxtest.exe" : "rbxtest";

  if (configured !== "rbxtest" && configured !== "rbxtest.exe") {
    return configured;
  }

  const home = os.homedir();
  const candidates = [
    path.join(home, ".rokit", "bin", exe),
    path.join(home, ".cargo", "bin", exe),
  ];

  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) {
      return candidate;
    }
  }
  return configured;
}

function isPathInsideRoot(root, absPath) {
  const resolvedRoot = path.resolve(root);
  const resolvedTarget = path.resolve(absPath);
  const rel = path.relative(resolvedRoot, resolvedTarget);
  return rel !== "" && !rel.startsWith("..") && !path.isAbsolute(rel);
}

function getWorkspaceRoot(uri) {
  if (uri) {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (folder) {
      return folder.uri.fsPath;
    }
  }
  const folders = vscode.workspace.workspaceFolders;
  if (folders && folders.length > 0) {
    return folders[0].uri.fsPath;
  }
  return null;
}

function toPosixRel(root, absPath) {
  return path.relative(root, absPath).split(path.sep).join("/");
}

function parseSpecStructure(text) {
  const lines = text.split(/\r?\n/);
  const entries = [];
  const describeRegex = /^\s*describe(?:\.(?:only|skip))?\s*\(\s*["']([^"']+)["']/;
  const testRegex = /^\s*(?:test|it)(?:\.(?:only|skip))?\s*\(\s*["']([^"']+)["']/;

  let currentSuite = null;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const dMatch = describeRegex.exec(line);
    if (dMatch) {
      currentSuite = dMatch[1];
      continue;
    }
    const tMatch = testRegex.exec(line);
    if (tMatch) {
      entries.push({
        suite: currentSuite,
        name: tMatch[1],
        line: i,
      });
    }
  }

  return entries;
}

function execRbxtest(binary, args, cwd) {
  return new Promise((resolve, reject) => {
    cp.execFile(
      binary,
      args,
      { cwd, maxBuffer: 32 * 1024 * 1024 },
      (err, stdout, stderr) => {
        const trimmed = (stdout || "").trim();
        if (trimmed.startsWith("{")) {
          try {
            const parsed = JSON.parse(trimmed);
            resolve(parsed);
            return;
          } catch (_) {
            // Fall through to error handling
          }
        }
        if (err) {
          const detail = (stderr || stdout || err.message || String(err)).trim();
          reject(new Error(detail));
          return;
        }
        reject(new Error("rbxtest returned empty output"));
      }
    );
  });
}

function activate(context) {
  const controller = vscode.tests.createTestController("rbxtest", "rbxtest (Luau)");
  context.subscriptions.push(controller);

  const outputChannel = vscode.window.createOutputChannel("rbxtest");
  context.subscriptions.push(outputChannel);

  const diagnosticCollection = vscode.languages.createDiagnosticCollection("rbxtest");
  context.subscriptions.push(diagnosticCollection);

  const hitDecoration = vscode.window.createTextEditorDecorationType({
    isWholeLine: true,
    backgroundColor: "rgba(63, 185, 80, 0.13)",
    borderWidth: "0 0 0 3px",
    borderStyle: "solid",
    borderColor: "#3fb950",
    overviewRulerColor: "#3fb950",
    overviewRulerLane: vscode.OverviewRulerLane.Left,
  });

  const missDecoration = vscode.window.createTextEditorDecorationType({
    isWholeLine: true,
    backgroundColor: "rgba(248, 81, 73, 0.20)",
    borderWidth: "0 0 0 3px",
    borderStyle: "solid",
    borderColor: "#f85149",
    overviewRulerColor: "#f85149",
    overviewRulerLane: vscode.OverviewRulerLane.Left,
  });

  context.subscriptions.push(hitDecoration, missDecoration);

  const statusBar = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 100);
  statusBar.command = "rbxtest.menu";
  statusBar.text = "$(beaker) rbxtest";
  statusBar.tooltip = "Click for rbxtest menu (Run tests, Open TUI, Toggle coverage)";
  statusBar.show();
  context.subscriptions.push(statusBar);

  let inlineCoverageEnabled = vscode.workspace
    .getConfiguration("rbxtest")
    .get("showInlineCoverage", true);
  const coverageByFile = new Map();
  const detailedCoverageStore = new WeakMap();
  const itemMeta = new WeakMap();
  let tuiTerminal = null;

  function applyCoverageToEditor(editor) {
    if (!editor || editor.document.uri.scheme !== "file") {
      return;
    }
    if (!inlineCoverageEnabled) {
      editor.setDecorations(hitDecoration, []);
      editor.setDecorations(missDecoration, []);
      return;
    }

    const filePath = path.resolve(editor.document.uri.fsPath);
    const fileCov = coverageByFile.get(filePath);
    if (!fileCov) {
      editor.setDecorations(hitDecoration, []);
      editor.setDecorations(missDecoration, []);
      return;
    }

    const hits = [];
    const misses = [];
    const lineCount = editor.document.lineCount;

    for (const [lineStr, count] of Object.entries(fileCov.lines || {})) {
      const zeroIdx = Number(lineStr) - 1;
      if (zeroIdx < 0 || zeroIdx >= lineCount) {
        continue;
      }
      const lineRange = editor.document.lineAt(zeroIdx).range;
      if (count > 0) {
        hits.push({
          range: lineRange,
          hoverMessage: `rbxtest coverage: executed ${count}x`,
          renderOptions: {
            after: {
              contentText: `   ✓ ${count}x`,
              color: "rgba(63, 185, 80, 0.85)",
              fontStyle: "italic",
            },
          },
        });
      } else {
        misses.push({
          range: lineRange,
          hoverMessage: "rbxtest coverage: 0x (uncovered)",
          renderOptions: {
            after: {
              contentText: "   ✗ 0x uncovered",
              color: "rgba(248, 81, 73, 0.9)",
              fontStyle: "italic",
            },
          },
        });
      }
    }

    editor.setDecorations(hitDecoration, hits);
    editor.setDecorations(missDecoration, misses);
  }

  function refreshAllEditors() {
    for (const editor of vscode.window.visibleTextEditors) {
      applyCoverageToEditor(editor);
    }
  }

  function updateStatusBar(summary) {
    let covText = "";
    if (summary.coverage && summary.coverage.files) {
      let total = 0;
      let covered = 0;
      for (const f of Object.values(summary.coverage.files)) {
        for (const hits of Object.values(f.lines || {})) {
          total += 1;
          if (hits > 0) {
            covered += 1;
          }
        }
      }
      if (total > 0) {
        const pct = ((covered / total) * 100).toFixed(1);
        covText = ` · ${pct}%`;
      }
    }

    if (summary.failed > 0) {
      statusBar.text = `$(error) rbxtest: ${summary.failed} failed${covText}`;
      statusBar.backgroundColor = new vscode.ThemeColor("statusBarItem.errorBackground");
    } else {
      statusBar.text = `$(pass) rbxtest: ${summary.passed}/${summary.passed + summary.skipped}${covText}`;
      statusBar.backgroundColor = undefined;
    }
  }

  async function indexSpecFile(uri) {
    const root = getWorkspaceRoot(uri);
    if (!root) {
      return;
    }
    const rel = toPosixRel(root, uri.fsPath);
    let content = "";
    try {
      content = await fs.promises.readFile(uri.fsPath, "utf8");
    } catch (_) {
      controller.items.delete(uri.toString());
      return;
    }

    const isCmdr = /TestServer\.luau?$/.test(rel);
    const fileItem = controller.createTestItem(uri.toString(), rel, uri);
    itemMeta.set(fileItem, { kind: isCmdr ? "cmdr" : "file", root, rel, uri });

    if (isCmdr) {
      fileItem.range = new vscode.Range(0, 0, 0, 0);
    } else {
      const cases = parseSpecStructure(content);
      for (const tc of cases) {
        const id = `${uri.toString()}::${tc.suite || ""}::${tc.name}::${tc.line}`;
        const label = tc.suite ? `${tc.suite} > ${tc.name}` : tc.name;
        const caseItem = controller.createTestItem(id, label, uri);
        caseItem.range = new vscode.Range(tc.line, 0, tc.line, 0);
        itemMeta.set(caseItem, { kind: "case", root, rel, name: tc.name, line: tc.line, uri });
        fileItem.children.add(caseItem);
      }
    }

    controller.items.add(fileItem);
  }

  async function discoverAllSpecs() {
    const [specUris, cmdrUris] = await Promise.all([
      vscode.workspace.findFiles("**/*.spec.{luau,lua}", EXCLUDE_GLOB),
      vscode.workspace.findFiles("**/*TestServer.{luau,lua}", EXCLUDE_GLOB),
    ]);
    for (const uri of [...specUris, ...cmdrUris]) {
      await indexSpecFile(uri);
    }
  }

  controller.resolveHandler = async (item) => {
    if (!item) {
      await discoverAllSpecs();
    } else if (item.uri) {
      await indexSpecFile(item.uri);
    }
  };

  async function executeRequest(request, token, withCoverage) {
    if (!vscode.workspace.isTrusted) {
      vscode.window.showWarningMessage("Trust this workspace before running rbxtest.");
      return;
    }
    const run = controller.createTestRun(request);
    try {
      if (controller.items.size === 0) {
        await discoverAllSpecs();
      }

      const targets = [];
      if (request.include && request.include.length > 0) {
        for (const item of request.include) {
          targets.push(item);
        }
      } else {
        controller.items.forEach((item) => targets.push(item));
      }

      const grouped = new Map();
      for (const item of targets) {
        const meta = itemMeta.get(item);
        if (!meta) {
          continue;
        }
        const key = meta.root;
        if (!grouped.has(key)) {
          grouped.set(key, []);
        }
        grouped.get(key).push({ item, meta });
      }

      if (grouped.size === 0) {
        const fallbackRoot = getWorkspaceRoot();
        if (fallbackRoot) {
          grouped.set(fallbackRoot, []);
        }
      }

      let lastSummary = null;

      for (const [root, entries] of grouped.entries()) {
        if (token && token.isCancellationRequested) {
          break;
        }

        const binary = resolveBinary();
        let runTarget = root;
        let filterName = null;

        if (entries.length === 1) {
          const single = entries[0].meta;
          if (single.kind === "file" || single.kind === "cmdr") {
            runTarget = single.uri.fsPath;
          } else if (single.kind === "case") {
            runTarget = single.uri.fsPath;
            filterName = single.name;
          }
        }

        const cliArgs = ["run", runTarget, "--json"];
        if (withCoverage) {
          cliArgs.push("--coverage");
        }
        if (filterName) {
          cliArgs.push("--filter", filterName);
        }

        for (const { item } of entries) {
          run.started(item);
          item.children.forEach((child) => run.started(child));
        }

        statusBar.text = "$(sync~spin) rbxtest: running...";
        let summary;
        try {
          summary = await execRbxtest(binary, cliArgs, root);
        } catch (err) {
          outputChannel.appendLine(`[rbxtest error] ${err.message}`);
          outputChannel.show(true);
          for (const { item } of entries) {
            run.errored(item, new vscode.TestMessage(err.message));
          }
          statusBar.text = "$(error) rbxtest: error";
          continue;
        }

        lastSummary = summary;

        const diagsByUri = new Map();
        for (const d of summary.diagnostics || []) {
          const targetRel = d.source_file || d.file;
          if (!targetRel) {
            continue;
          }
          const abs = path.resolve(root, targetRel);
          if (!isPathInsideRoot(root, abs)) {
            continue;
          }
          const lineIdx = Math.max(0, (d.line || 1) - 1);
          const range = new vscode.Range(lineIdx, 0, lineIdx, 200);
          const severity =
            d.kind === "sandbox_limit"
              ? vscode.DiagnosticSeverity.Warning
              : vscode.DiagnosticSeverity.Error;
          const badge = String(d.kind || "fail").toUpperCase();
          const title = d.suite ? `${d.suite} > ${d.test_name}` : d.test_name;
          const hint = d.hint ? ` (${d.hint})` : "";
          const diag = new vscode.Diagnostic(
            range,
            `[${badge}] ${title}: ${d.message}${hint}`,
            severity
          );
          diag.source = "rbxtest";
          if (!diagsByUri.has(abs)) {
            diagsByUri.set(abs, []);
          }
          diagsByUri.get(abs).push(diag);
        }

        if (entries.length !== 1) {
          diagnosticCollection.clear();
        } else {
          const singleAbs = path.resolve(entries[0].meta.uri.fsPath);
          diagnosticCollection.delete(vscode.Uri.file(singleAbs));
        }
        for (const [abs, list] of diagsByUri.entries()) {
          diagnosticCollection.set(vscode.Uri.file(abs), list);
        }

        const resultsByRel = new Map();
        for (const fileRes of summary.files || []) {
          resultsByRel.set(fileRes.path, fileRes);
        }

        controller.items.forEach((fileItem) => {
          const fMeta = itemMeta.get(fileItem);
          if (!fMeta || fMeta.root !== root) {
            return;
          }
          const fileRes = resultsByRel.get(fMeta.rel);
          if (!fileRes) {
            return;
          }
          if (fileRes.file_error) {
            run.errored(fileItem, new vscode.TestMessage(fileRes.file_error), fileRes.duration_ms);
            return;
          }

          if (fMeta.kind === "cmdr") {
            fileItem.children.replace([]);
            const diagByName = new Map();
            for (const d of summary.diagnostics || []) {
              if (d.file === fMeta.rel) {
                diagByName.set(d.test_name, d);
              }
            }
            let anyFailed = false;
            for (let idx = 0; idx < (fileRes.cases || []).length; idx++) {
              const cRes = fileRes.cases[idx];
              const diag = diagByName.get(cRes.name);
              const stepItem = controller.createTestItem(
                `${fileItem.id}::step::${idx}`,
                cRes.name,
                fMeta.uri
              );
              if (diag && diag.line) {
                const ln = Math.max(0, diag.line - 1);
                stepItem.range = new vscode.Range(ln, 0, ln, 0);
              }
              fileItem.children.add(stepItem);
              if (cRes.status === "pass") {
                run.passed(stepItem, cRes.duration_ms);
              } else if (cRes.status === "skip") {
                run.skipped(stepItem);
              } else {
                anyFailed = true;
                const badge = diag ? `[${String(diag.kind || "fail").toUpperCase()}] ` : "";
                const hint = diag && diag.hint ? `\nNote: ${diag.hint}` : "";
                const msg = new vscode.TestMessage(`${badge}${cRes.error || "Step failed"}${hint}`);
                if (diag && diag.source_file && diag.line) {
                  msg.location = new vscode.Location(
                    vscode.Uri.file(path.resolve(root, diag.source_file)),
                    new vscode.Position(Math.max(0, diag.line - 1), 0)
                  );
                }
                run.failed(stepItem, msg, cRes.duration_ms);
              }
            }
            if (!anyFailed) {
              run.passed(fileItem, fileRes.duration_ms);
            } else {
              run.failed(fileItem, new vscode.TestMessage("One or more Cmdr test steps failed"), fileRes.duration_ms);
            }
            return;
          }

          const caseMap = new Map();
          for (const c of fileRes.cases || []) {
            caseMap.set(c.name, c);
          }

          fileItem.children.forEach((caseItem) => {
            const cMeta = itemMeta.get(caseItem);
            if (!cMeta) {
              return;
            }
            const cRes = caseMap.get(cMeta.name);
            if (!cRes) {
              return;
            }
            if (cRes.status === "pass") {
              run.passed(caseItem, cRes.duration_ms);
            } else if (cRes.status === "skip") {
              run.skipped(caseItem);
            } else {
              const msg = new vscode.TestMessage(cRes.error || "Test failed");
              const lineMatch = /:(\d+):/.exec(cRes.error || "");
              const errLine = lineMatch ? Math.max(0, Number(lineMatch[1]) - 1) : cMeta.line;
              msg.location = new vscode.Location(
                cMeta.uri,
                new vscode.Position(errLine, 0)
              );
              run.failed(caseItem, msg, cRes.duration_ms);
            }
          });
        });

        if (withCoverage && summary.coverage && summary.coverage.files) {
          for (const [relPath, fileCov] of Object.entries(summary.coverage.files)) {
            const absPath = path.resolve(root, relPath);
            if (!isPathInsideRoot(root, absPath)) {
              continue;
            }
            coverageByFile.set(absPath, fileCov);

            if (typeof vscode.FileCoverage === "function" && typeof run.addCoverage === "function") {
              let covered = 0;
              let total = 0;
              const statements = [];
              for (const [lineStr, hits] of Object.entries(fileCov.lines || {})) {
                total += 1;
                if (hits > 0) {
                  covered += 1;
                }
                if (typeof vscode.StatementCoverage === "function") {
                  const pos = new vscode.Position(Math.max(0, Number(lineStr) - 1), 0);
                  statements.push(new vscode.StatementCoverage(hits, pos));
                }
              }
              const fc = new vscode.FileCoverage(
                vscode.Uri.file(absPath),
                new vscode.TestCoverageCount(covered, total)
              );
              detailedCoverageStore.set(fc, statements);
              run.addCoverage(fc);
            }
          }
          refreshAllEditors();
        }
      }

      if (lastSummary) {
        updateStatusBar(lastSummary);
      }
    } finally {
      run.end();
    }
  }

  controller.createRunProfile(
    "Run Tests",
    vscode.TestRunProfileKind.Run,
    (request, token) => executeRequest(request, token, true),
    true
  );

  const covProfile = controller.createRunProfile(
    "Run with Coverage",
    vscode.TestRunProfileKind.Coverage,
    (request, token) => executeRequest(request, token, true),
    false
  );
  covProfile.loadDetailedCoverage = async (_testRun, fileCoverage) => {
    return detailedCoverageStore.get(fileCoverage) || [];
  };

  function openInteractiveTui() {
    if (!vscode.workspace.isTrusted) {
      vscode.window.showWarningMessage("Trust this workspace before launching rbxtest ui.");
      return;
    }
    const root = getWorkspaceRoot();
    if (!root) {
      vscode.window.showWarningMessage("Open a workspace folder first to launch rbxtest ui.");
      return;
    }
    const binary = resolveBinary();
    if (tuiTerminal && tuiTerminal.exitStatus === undefined) {
      tuiTerminal.show(false);
      return;
    }
    tuiTerminal = vscode.window.createTerminal({
      name: "rbxtest ui",
      cwd: root,
      shellPath: binary,
      shellArgs: ["ui"],
    });
    tuiTerminal.show(false);
  }

  context.subscriptions.push(
    vscode.commands.registerCommand("rbxtest.runAll", async () => {
      const req = new vscode.TestRunRequest();
      await executeRequest(req, null, true);
    }),
    vscode.commands.registerCommand("rbxtest.openUi", () => {
      openInteractiveTui();
    }),
    vscode.commands.registerCommand("rbxtest.copyAiReport", async () => {
      if (!vscode.workspace.isTrusted) {
        vscode.window.showWarningMessage("Trust this workspace before running rbxtest.");
        return;
      }
      const root = getWorkspaceRoot();
      if (!root) {
        vscode.window.showWarningMessage("Open a workspace folder first.");
        return;
      }
      const binary = resolveBinary();
      statusBar.text = "$(sync~spin) rbxtest: building AI report...";
      cp.execFile(
        binary,
        ["run", root, "--ai"],
        { cwd: root, maxBuffer: 32 * 1024 * 1024 },
        async (_err, stdout, stderr) => {
          const text = (stdout || stderr || "").trim();
          if (!text) {
            vscode.window.showErrorMessage("rbxtest returned no diagnostic output.");
            statusBar.text = "$(beaker) rbxtest";
            return;
          }
          await vscode.env.clipboard.writeText(text);
          statusBar.text = "$(beaker) rbxtest";
          vscode.window.showInformationMessage(
            `Copied rbxtest AI diagnostic report (${text.length} chars) — paste directly into Claude/Cursor/OpenCode.`
          );
        }
      );
    }),
    vscode.commands.registerCommand("rbxtest.toggleCoverage", () => {
      inlineCoverageEnabled = !inlineCoverageEnabled;
      refreshAllEditors();
      vscode.window.setStatusBarMessage(
        `rbxtest inline coverage: ${inlineCoverageEnabled ? "ON" : "OFF"}`,
        2500
      );
    }),
    vscode.commands.registerCommand("rbxtest.clearCoverage", () => {
      coverageByFile.clear();
      diagnosticCollection.clear();
      refreshAllEditors();
    }),
    vscode.commands.registerCommand("rbxtest.menu", async () => {
      const picked = await vscode.window.showQuickPick(
        [
          {
            label: "$(play) Run All Tests & Coverage",
            description: "Run headless tests and update inline highlights",
            cmd: "rbxtest.runAll",
          },
          {
            label: "$(terminal) Open Interactive TUI (rbxtest ui)",
            description: "Launch full-screen ratatui test & coverage dashboard",
            cmd: "rbxtest.openUi",
          },
          {
            label: "$(sparkle) Copy AI Diagnostic Report",
            description: "Copy compact failures + code frames for Claude/Cursor/OpenCode",
            cmd: "rbxtest.copyAiReport",
          },
          {
            label: `$(eye) ${inlineCoverageEnabled ? "Hide" : "Show"} Inline Coverage Highlights`,
            description: "Toggle green/red coverage gutters inside Luau editors",
            cmd: "rbxtest.toggleCoverage",
          },
          {
            label: "$(error) Open Problems Panel (Failures List)",
            description: "Jump directly to failing lines in VS Code Problems view",
            cmd: "workbench.actions.view.problems",
          },
          {
            label: "$(beaker) Open VS Code Test Explorer",
            description: "Focus the Testing sidebar panel",
            cmd: "workbench.view.testing.focus",
          },
        ],
        { placeHolder: "rbxtest — Roblox Luau Test & Coverage" }
      );
      if (picked) {
        await vscode.commands.executeCommand(picked.cmd);
      }
    })
  );

  context.subscriptions.push(
    vscode.window.onDidChangeActiveTextEditor((editor) => applyCoverageToEditor(editor)),
    vscode.window.onDidChangeVisibleTextEditors(() => refreshAllEditors()),
    vscode.workspace.onDidSaveTextDocument(async (doc) => {
      const fsPath = doc.uri.fsPath;
      if (fsPath.endsWith(".spec.luau") || fsPath.endsWith(".spec.lua")) {
        await indexSpecFile(doc.uri);
      }
      const runOnSave = vscode.workspace
        .getConfiguration("rbxtest")
        .get("runOnSave", false);
      if (runOnSave && (fsPath.endsWith(".luau") || fsPath.endsWith(".lua"))) {
        const req = new vscode.TestRunRequest();
        await executeRequest(req, null, true);
      }
    })
  );

  const watcher = vscode.workspace.createFileSystemWatcher("**/{*.spec,*TestServer}.{luau,lua}");
  watcher.onDidCreate((uri) => indexSpecFile(uri));
  watcher.onDidChange((uri) => indexSpecFile(uri));
  watcher.onDidDelete((uri) => controller.items.delete(uri.toString()));
  context.subscriptions.push(watcher);

  discoverAllSpecs();
}

function deactivate() {}

module.exports = { activate, deactivate };
