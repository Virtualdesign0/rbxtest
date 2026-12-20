use crate::bench::BenchReport;
use crate::diagnose::{FailureDiagnostic, format_single_ai_prompt};
use crate::reporter::{RunSummary, TestStatus};
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

const MAX_HEATMAP_FILES: usize = 200;
const MAX_HEATMAP_LINES: usize = 2000;

#[derive(Serialize)]
struct HtmlDiagnosticPayload {
    file: String,
    suite: String,
    test_name: String,
    kind: String,
    message: String,
    source_file: Option<String>,
    line: Option<usize>,
    code_frame: Vec<HtmlCodeLine>,
    diff_lines: Vec<String>,
    hint: Option<String>,
    rerun_cmd: String,
    ai_prompt: String,
}

#[derive(Serialize)]
struct HtmlCodeLine {
    line: usize,
    text: String,
    highlight: bool,
}

#[derive(Serialize)]
struct HtmlCoverageLine {
    line: usize,
    hits: u64,
    text: String,
}

#[derive(Serialize)]
struct HtmlCoverageFile {
    path: String,
    percent: f64,
    covered_lines: usize,
    total_lines: usize,
    func_covered: usize,
    func_total: usize,
    uncovered_ranges: Vec<String>,
    source_lines: Vec<HtmlCoverageLine>,
    truncated: bool,
}

#[derive(Serialize)]
struct HtmlTestPayload {
    passed: usize,
    failed: usize,
    skipped: usize,
    total_duration_ms: f64,
    files: Vec<HtmlFileEntry>,
    diagnostics: Vec<HtmlDiagnosticPayload>,
    coverage_percent: Option<f64>,
    coverage_files: Vec<HtmlCoverageFile>,
    flakiness: Option<crate::reporter::FlakySummary>,
}

#[derive(Serialize)]
struct HtmlFileEntry {
    path: String,
    duration_ms: f64,
    file_error: Option<String>,
    passed: usize,
    failed: usize,
    skipped: usize,
    cases: Vec<HtmlCaseEntry>,
}

#[derive(Serialize)]
struct HtmlCaseEntry {
    suite: String,
    name: String,
    status: &'static str,
    duration_ms: f64,
    error: Option<String>,
}

#[derive(Serialize)]
struct HtmlBenchRow {
    file: String,
    suite: String,
    name: String,
    iterations: usize,
    ops_per_sec: f64,
    mean_us: f64,
    min_us: f64,
    p50_us: f64,
    p95_us: f64,
    p99_us: f64,
    frame_budget_pct: f64,
    alloc_bytes_per_op: f64,
    delta_pct: Option<f64>,
    error: Option<String>,
}

#[derive(Serialize)]
struct HtmlBenchPayload {
    total_duration_ms: f64,
    threshold_pct: f64,
    has_baseline: bool,
    benchmarks: Vec<HtmlBenchRow>,
}

pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn escape_json_for_script(json: &str) -> String {
    json.replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn to_html_diag(d: &FailureDiagnostic) -> HtmlDiagnosticPayload {
    HtmlDiagnosticPayload {
        file: d.file.clone(),
        suite: d.suite.clone(),
        test_name: d.test_name.clone(),
        kind: d.kind.badge().to_string(),
        message: d.message.clone(),
        source_file: d.source_file.clone(),
        line: d.line,
        code_frame: d
            .code_frame
            .iter()
            .map(|c| HtmlCodeLine {
                line: c.line,
                text: c.text.clone(),
                highlight: c.highlight,
            })
            .collect(),
        diff_lines: d.diff_lines.clone(),
        hint: d.hint.clone(),
        rerun_cmd: d.rerun_cmd.clone(),
        ai_prompt: format_single_ai_prompt(d),
    }
}

pub fn render_test_html_report(summary: &RunSummary, workspace_root: &Path) -> String {
    let files: Vec<HtmlFileEntry> = summary
        .files
        .iter()
        .map(|f| HtmlFileEntry {
            path: f.path.clone(),
            duration_ms: f.duration_ms,
            file_error: f.file_error.clone(),
            passed: f.passed(),
            failed: f.failed(),
            skipped: f.skipped(),
            cases: f
                .cases
                .iter()
                .map(|c| HtmlCaseEntry {
                    suite: c.suite.join(" > "),
                    name: c.name.clone(),
                    status: match c.status {
                        TestStatus::Pass => "pass",
                        TestStatus::Fail => "fail",
                        TestStatus::Skip => "skip",
                    },
                    duration_ms: c.duration_ms,
                    error: c.error.clone(),
                })
                .collect(),
        })
        .collect();

    let diagnostics: Vec<HtmlDiagnosticPayload> =
        summary.diagnostics.iter().map(to_html_diag).collect();

    let (coverage_percent, coverage_files) = match &summary.coverage {
        Some(cov) => {
            let mut list: Vec<HtmlCoverageFile> = cov
                .files
                .values()
                .take(MAX_HEATMAP_FILES)
                .map(|fc| {
                    let func_total = fc.functions.len();
                    let func_covered = fc.functions.values().filter(|f| f.hits > 0).count();
                    let uncovered_ranges: Vec<String> = fc
                        .uncovered_ranges()
                        .into_iter()
                        .take(12)
                        .map(|(s, e)| {
                            if s == e {
                                s.to_string()
                            } else {
                                format!("{s}-{e}")
                            }
                        })
                        .collect();
                    let mut source_lines = Vec::new();
                    let mut truncated = false;
                    let candidate = workspace_root.join(&fc.path);
                    if let Ok(safe) =
                        crate::project::confine_existing_path(workspace_root, &candidate)
                        && fs::metadata(&safe)
                            .map(|m| m.is_file() && m.len() <= 16 * 1024 * 1024)
                            .unwrap_or(false)
                        && let Ok(content) = fs::read_to_string(&safe)
                    {
                        for (idx, line_text) in content.lines().enumerate() {
                            let ln = idx + 1;
                            if ln > MAX_HEATMAP_LINES {
                                truncated = true;
                                break;
                            }
                            if let Some(&hits) = fc.lines.get(&ln) {
                                source_lines.push(HtmlCoverageLine {
                                    line: ln,
                                    hits,
                                    text: line_text.to_string(),
                                });
                            } else {
                                source_lines.push(HtmlCoverageLine {
                                    line: ln,
                                    hits: u64::MAX,
                                    text: line_text.to_string(),
                                });
                            }
                        }
                    }
                    HtmlCoverageFile {
                        path: fc.path.clone(),
                        percent: fc.line_percent(),
                        covered_lines: fc.covered_lines(),
                        total_lines: fc.total_lines(),
                        func_covered,
                        func_total,
                        uncovered_ranges,
                        source_lines,
                        truncated,
                    }
                })
                .collect();
            list.sort_by(|a, b| {
                a.percent
                    .partial_cmp(&b.percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.total_lines.cmp(&a.total_lines))
            });
            (Some(cov.line_percent()), list)
        }
        None => (None, Vec::new()),
    };

    let payload = HtmlTestPayload {
        passed: summary.passed,
        failed: summary.failed,
        skipped: summary.skipped,
        total_duration_ms: summary.total_duration_ms,
        files,
        diagnostics,
        coverage_percent,
        coverage_files,
        flakiness: summary.flakiness.clone(),
    };

    let json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
    let safe_json = escape_json_for_script(&json);
    let title = if summary.failed > 0 {
        format!(
            "rbxtest — {} failed, {} passed",
            summary.failed, summary.passed
        )
    } else {
        format!("rbxtest — {} passed", summary.passed)
    };
    let safe_title = escape_html(&title);

    TEST_REPORT_TEMPLATE
        .replace("__TITLE__", &safe_title)
        .replace("__PAYLOAD__", &safe_json)
}

pub fn write_test_html_report(
    summary: &RunSummary,
    workspace_root: &Path,
    output_path: &Path,
) -> Result<()> {
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("Could not create directory {}", parent.display()))?;
    }
    let html = render_test_html_report(summary, workspace_root);
    fs::write(output_path, html)
        .with_context(|| format!("Could not write HTML report to {}", output_path.display()))
}

pub fn render_bench_html_report(
    report: &BenchReport,
    baseline: &HashMap<String, f64>,
    threshold_pct: f64,
) -> String {
    let rows: Vec<HtmlBenchRow> = report
        .benchmarks
        .iter()
        .map(|b| {
            let key = if b.suite.is_empty() {
                format!("{}::{}", b.file, b.name)
            } else {
                format!("{}::{}::{}", b.file, b.suite.join(" > "), b.name)
            };
            let delta_pct = baseline
                .get(&key)
                .filter(|&&base| base > 0.0)
                .map(|&base| ((b.mean_us - base) / base) * 100.0);
            HtmlBenchRow {
                file: b.file.clone(),
                suite: b.suite.join(" > "),
                name: b.name.clone(),
                iterations: b.iterations,
                ops_per_sec: b.ops_per_sec,
                mean_us: b.mean_us,
                min_us: b.min_us,
                p50_us: b.p50_us,
                p95_us: b.p95_us,
                p99_us: b.p99_us,
                frame_budget_pct: b.frame_budget_pct,
                alloc_bytes_per_op: b.alloc_bytes_per_op,
                delta_pct,
                error: b.error.clone(),
            }
        })
        .collect();

    let payload = HtmlBenchPayload {
        total_duration_ms: report.total_duration_ms,
        threshold_pct,
        has_baseline: !baseline.is_empty(),
        benchmarks: rows,
    };
    let json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
    let safe_json = escape_json_for_script(&json);

    BENCH_REPORT_TEMPLATE.replace("__PAYLOAD__", &safe_json)
}

pub fn write_bench_html_report(
    report: &BenchReport,
    baseline: &HashMap<String, f64>,
    threshold_pct: f64,
    output_path: &Path,
) -> Result<()> {
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("Could not create directory {}", parent.display()))?;
    }
    let html = render_bench_html_report(report, baseline, threshold_pct);
    fs::write(output_path, html).with_context(|| {
        format!(
            "Could not write HTML benchmark report to {}",
            output_path.display()
        )
    })
}

const TEST_REPORT_TEMPLATE: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline';">
<title>__TITLE__</title>
<style>
:root { color-scheme: dark; --bg:#0d1117; --card:#161b22; --border:#30363d; --text:#e6edf3; --muted:#8b949e; --green:#3fb950; --red:#f85149; --yellow:#d29922; --purple:#bc8cff; --cyan:#58a6ff; }
* { box-sizing: border-box; }
body { margin:0; font-family: ui-sans-serif, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; background:var(--bg); color:var(--text); }
header { padding:18px 24px; border-bottom:1px solid var(--border); display:flex; align-items:center; justify-content:space-between; flex-wrap:wrap; gap:12px; background:var(--card); }
h1 { margin:0; font-size:18px; letter-spacing:0.2px; }
h1 span { color:var(--cyan); }
main { max-width:1280px; margin:0 auto; padding:20px 24px 60px; }
.kpis { display:grid; grid-template-columns:repeat(auto-fit,minmax(160px,1fr)); gap:12px; margin-bottom:20px; }
.kpi { background:var(--card); border:1px solid var(--border); border-radius:10px; padding:14px 16px; }
.kpi .label { font-size:12px; color:var(--muted); text-transform:uppercase; letter-spacing:0.5px; }
.kpi .value { font-size:24px; font-weight:700; margin-top:4px; }
.tabs { display:flex; gap:8px; margin-bottom:16px; border-bottom:1px solid var(--border); }
.tab { background:none; border:none; border-bottom:2px solid transparent; color:var(--muted); padding:10px 14px; cursor:pointer; font-size:14px; font-weight:600; }
.tab.active { color:var(--text); border-bottom-color:var(--cyan); }
.toolbar { display:flex; flex-wrap:wrap; gap:8px; margin-bottom:14px; align-items:center; }
input[type=search] { background:var(--card); border:1px solid var(--border); color:var(--text); border-radius:8px; padding:8px 12px; min-width:240px; font-size:13px; }
.chip { background:var(--card); border:1px solid var(--border); color:var(--muted); border-radius:999px; padding:5px 12px; cursor:pointer; font-size:12px; font-weight:600; }
.chip.active { background:#1f6feb33; color:var(--cyan); border-color:var(--cyan); }
.panel { display:none; }
.panel.active { display:block; }
.file-card { background:var(--card); border:1px solid var(--border); border-radius:10px; margin-bottom:10px; overflow:hidden; }
.file-head { padding:10px 14px; display:flex; align-items:center; justify-content:space-between; cursor:pointer; gap:12px; }
.file-head:hover { background:#1c2128; }
.file-cases { border-top:1px solid var(--border); display:none; }
.file-card.open .file-cases { display:block; }
.case-row { padding:7px 14px; border-bottom:1px solid #21262d; display:flex; justify-content:space-between; gap:12px; font-size:13px; }
.case-row:last-child { border-bottom:none; }
.badge { display:inline-block; padding:2px 7px; border-radius:6px; font-size:11px; font-weight:700; margin-right:6px; }
.b-pass { background:#23863633; color:var(--green); }
.b-fail { background:#da363333; color:var(--red); }
.b-skip { background:#9e6a0333; color:var(--yellow); }
.b-flaky { background:#8957e533; color:var(--purple); }
.b-sandbox { background:#9e6a0344; color:#e3b341; }
.diag { background:#12171e; border:1px solid var(--border); border-left:3px solid var(--red); border-radius:8px; padding:12px 14px; margin:8px 14px 12px; }
.diag.sandbox { border-left-color:var(--yellow); }
pre.code { background:#090c10; border:1px solid var(--border); border-radius:6px; padding:10px; overflow-x:auto; font-size:12px; line-height:1.45; margin:8px 0; font-family:ui-monospace,SFMono-Regular,Menlo,monospace; }
.hl { background:#da363333; display:block; }
.diff-add { color:var(--green); display:block; }
.diff-del { color:var(--red); display:block; }
.btn { background:#21262d; border:1px solid var(--border); color:var(--text); border-radius:6px; padding:4px 10px; font-size:12px; cursor:pointer; margin-right:6px; }
.btn:hover { background:#30363d; }
table { width:100%; border-collapse:collapse; background:var(--card); border:1px solid var(--border); border-radius:10px; overflow:hidden; font-size:13px; }
th, td { padding:9px 12px; border-bottom:1px solid #21262d; text-align:left; }
th { color:var(--muted); font-size:12px; text-transform:uppercase; cursor:pointer; background:#12171e; }
tr.cov-row:hover { background:#1c2128; cursor:pointer; }
.bar { height:8px; background:#21262d; border-radius:4px; overflow:hidden; min-width:90px; }
.bar-fill { height:100%; }
.cov-line { display:grid; grid-template-columns:46px 48px 1fr; gap:8px; padding:0 8px; font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:12px; line-height:1.45; white-space:pre; }
.cov-hit { background:#23863624; }
.cov-miss { background:#da363330; }
.slow-row { display:grid; grid-template-columns:1fr 220px 72px; gap:10px; align-items:center; padding:6px 0; border-bottom:1px solid #21262d; font-size:12px; }
.muted { color:var(--muted); }
</style>
</head>
<body>
<header>
  <h1><span>rbxtest</span> Test &amp; Coverage Report</h1>
  <div id="meta" class="muted" style="font-size:12px;"></div>
</header>
<main>
  <section id="kpis" class="kpis"></section>
  <nav class="tabs">
    <button class="tab active" data-tab="explorer">Test Explorer</button>
    <button class="tab" data-tab="coverage">Coverage Heatmap</button>
    <button class="tab" data-tab="timing">Flakiness &amp; Timing</button>
  </nav>
  <section id="panel-explorer" class="panel active">
    <div class="toolbar">
      <input type="search" id="search" placeholder="Filter files, suites, or test names...">
      <button class="chip active" data-filter="all">All</button>
      <button class="chip" data-filter="fail">Failed</button>
      <button class="chip" data-filter="pass">Passed</button>
      <button class="chip" data-filter="skip">Skipped</button>
      <button class="chip" data-filter="flaky">Flaky</button>
      <button class="chip" data-filter="sandbox">Sandbox</button>
    </div>
    <div id="files"></div>
  </section>
  <section id="panel-coverage" class="panel">
    <div id="cov-summary" class="muted" style="margin-bottom:12px;"></div>
    <div id="cov-table"></div>
    <div id="cov-viewer" style="margin-top:16px;"></div>
  </section>
  <section id="panel-timing" class="panel">
    <div id="flaky-section" style="margin-bottom:20px;"></div>
    <h3 style="margin:0 0 10px;font-size:15px;">Slowest Tests (Top 25)</h3>
    <div id="slowest"></div>
  </section>
</main>
<script id="rbxtest-data" type="application/json">__PAYLOAD__</script>
<script>
const data = JSON.parse(document.getElementById("rbxtest-data").textContent);
const esc = (s) => String(s ?? "").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;");
const fmtMs = (ms) => ms >= 1000 ? (ms/1000).toFixed(2) + "s" : ms >= 10 ? Math.round(ms) + "ms" : ms.toFixed(1) + "ms";
const flakySet = new Set((data.flakiness?.flaky_cases || []).map(c => c.file + "::" + (c.suite || []).join(" > ") + "::" + c.name));
const diagByKey = new Map();
for (const d of (data.diagnostics || [])) {
  diagByKey.set(d.file + "::" + (d.suite || "") + "::" + d.test_name, d);
}
const metaParts = [];
if (data.flakiness?.repeats > 1) metaParts.push("Repeat: " + data.flakiness.repeats + "x");
if (data.flakiness?.shuffled) metaParts.push("Shuffle seed: " + data.flakiness.seed);
document.getElementById("meta").textContent = metaParts.join(" · ") || "Single deterministic run";

const kpis = [
  { label: "Suites", value: data.files.length, color: "var(--cyan)" },
  { label: "Passed", value: data.passed, color: "var(--green)" },
  { label: "Failed", value: data.failed, color: data.failed > 0 ? "var(--red)" : "var(--muted)" },
  { label: "Skipped", value: data.skipped, color: "var(--yellow)" },
  { label: "Flaky", value: flakySet.size, color: flakySet.size > 0 ? "var(--purple)" : "var(--muted)" },
  { label: "Duration", value: fmtMs(data.total_duration_ms), color: "var(--text)" },
];
if (data.coverage_percent !== null && data.coverage_percent !== undefined) {
  const c = data.coverage_percent;
  kpis.push({ label: "Coverage", value: c.toFixed(1) + "%", color: c >= 80 ? "var(--green)" : c >= 50 ? "var(--yellow)" : "var(--red)" });
}
document.getElementById("kpis").innerHTML = kpis.map(k => `<div class="kpi"><div class="label">${esc(k.label)}</div><div class="value" style="color:${k.color}">${esc(k.value)}</div></div>`).join("");

for (const btn of document.querySelectorAll(".tab")) {
  btn.addEventListener("click", () => {
    document.querySelectorAll(".tab").forEach(b => b.classList.remove("active"));
    document.querySelectorAll(".panel").forEach(p => p.classList.remove("active"));
    btn.classList.add("active");
    document.getElementById("panel-" + btn.dataset.tab).classList.add("active");
  });
}

let activeFilter = "all";
let query = "";
function copyText(text, btn) {
  if (navigator.clipboard) navigator.clipboard.writeText(text).catch(() => {});
  const old = btn.textContent;
  btn.textContent = "Copied!";
  setTimeout(() => { btn.textContent = old; }, 1200);
}
function renderDiag(d) {
  if (!d) return "";
  const cls = d.kind === "SANDBOX" ? "diag sandbox" : "diag";
  const loc = d.source_file ? (d.source_file + (d.line ? ":" + d.line : "")) : d.file;
  let frame = "";
  if (d.code_frame && d.code_frame.length) {
    frame = `<pre class="code">` + d.code_frame.map(l => `<span class="${l.highlight ? "hl" : ""}">${String(l.line).padStart(5," ")} │ ${esc(l.text)}</span>`).join("\n") + `</pre>`;
  }
  let diff = "";
  if (d.diff_lines && d.diff_lines.length) {
    diff = `<pre class="code">` + d.diff_lines.map(l => `<span class="${l.startsWith("+") ? "diff-add" : l.startsWith("-") ? "diff-del" : ""}">${esc(l)}</span>`).join("\n") + `</pre>`;
  }
  const rerunAttr = esc(JSON.stringify(d.rerun_cmd));
  const aiAttr = esc(JSON.stringify(d.ai_prompt));
  return `<div class="${cls}"><div><span class="badge ${d.kind==="SANDBOX"?"b-sandbox":"b-fail"}">${esc(d.kind)}</span><code>${esc(loc)}</code></div><div style="margin-top:6px;color:var(--red);font-size:13px;">${esc(d.message)}</div>${frame}${diff}${d.hint ? `<div class="muted" style="font-size:12px;margin:6px 0;">${esc(d.hint)}</div>` : ""}<div style="margin-top:8px;"><button class="btn" data-copy='${rerunAttr}'>Copy Rerun</button><button class="btn" data-copy='${aiAttr}'>Copy AI Prompt</button></div></div>`;
}
function renderFiles() {
  const root = document.getElementById("files");
  const q = query.toLowerCase();
  const blocks = [];
  for (const f of data.files) {
    const matched = f.cases.filter(c => {
      const key = f.path + "::" + c.suite + "::" + c.name;
      const diag = diagByKey.get(key);
      const isFlaky = flakySet.has(key);
      const isSandbox = diag?.kind === "SANDBOX";
      if (activeFilter === "fail" && c.status !== "fail") return false;
      if (activeFilter === "pass" && c.status !== "pass") return false;
      if (activeFilter === "skip" && c.status !== "skip") return false;
      if (activeFilter === "flaky" && !isFlaky) return false;
      if (activeFilter === "sandbox" && !isSandbox) return false;
      if (q && !(f.path + " " + c.suite + " " + c.name).toLowerCase().includes(q)) return false;
      return true;
    });
    const fileDiag = diagByKey.get(f.path + "::::<file load>");
    if (!matched.length && !(fileDiag && (activeFilter === "all" || activeFilter === "fail"))) continue;
    const badge = f.failed > 0 ? `<span class="badge b-fail">FAIL ${f.failed}</span>` : `<span class="badge b-pass">PASS ${f.passed}</span>`;
    const openCls = f.failed > 0 || activeFilter !== "all" || q ? "open" : "";
    let body = fileDiag ? renderDiag(fileDiag) : "";
    for (const c of matched) {
      const key = f.path + "::" + c.suite + "::" + c.name;
      const diag = diagByKey.get(key);
      const isFlaky = flakySet.has(key);
      const b = c.status === "pass" ? `<span class="badge b-pass">PASS</span>` : c.status === "skip" ? `<span class="badge b-skip">SKIP</span>` : (diag?.kind === "SANDBOX" ? `<span class="badge b-sandbox">SANDBOX</span>` : `<span class="badge b-fail">FAIL</span>`);
      const fl = isFlaky ? `<span class="badge b-flaky">FLAKY</span>` : "";
      const full = c.suite ? c.suite + " > " + c.name : c.name;
      body += `<div class="case-row"><div>${b}${fl}${esc(full)}</div><div class="muted">${esc(fmtMs(c.duration_ms))}</div></div>` + (c.status === "fail" ? renderDiag(diag) : "");
    }
    blocks.push(`<div class="file-card ${openCls}"><div class="file-head"><div>${badge}<strong>${esc(f.path)}</strong></div><div class="muted">${esc(fmtMs(f.duration_ms))}</div></div><div class="file-cases">${body}</div></div>`);
  }
  root.innerHTML = blocks.length ? blocks.join("") : `<div class="muted">No matching test cases.</div>`;
  root.querySelectorAll(".file-head").forEach(h => h.addEventListener("click", () => h.parentElement.classList.toggle("open")));
  root.querySelectorAll("[data-copy]").forEach(btn => btn.addEventListener("click", (e) => {
    e.stopPropagation();
    copyText(JSON.parse(btn.dataset.copy), btn);
  }));
}
document.getElementById("search").addEventListener("input", (e) => { query = e.target.value; renderFiles(); });
document.querySelectorAll(".chip").forEach(ch => ch.addEventListener("click", () => {
  document.querySelectorAll(".chip").forEach(x => x.classList.remove("active"));
  ch.classList.add("active");
  activeFilter = ch.dataset.filter;
  renderFiles();
}));
renderFiles();

const covFiles = data.coverage_files || [];
if (!covFiles.length) {
  document.getElementById("cov-summary").textContent = "Run with `rbxtest --coverage --html report.html` to embed the interactive line-by-line coverage heatmap.";
} else {
  document.getElementById("cov-summary").textContent = `Showing ${covFiles.length} covered module(s). Click any row to inspect line hits.`;
  const barColor = (p) => p >= 80 ? "var(--green)" : p >= 50 ? "var(--yellow)" : "var(--red)";
  document.getElementById("cov-table").innerHTML = `<table><thead><tr><th>File</th><th>Line %</th><th>Lines</th><th>Functions</th><th>Uncovered Ranges</th></tr></thead><tbody>` +
    covFiles.map((f, i) => `<tr class="cov-row" data-idx="${i}"><td><code>${esc(f.path)}</code></td><td><div style="display:flex;align-items:center;gap:8px;"><div class="bar"><div class="bar-fill" style="width:${f.percent.toFixed(1)}%;background:${barColor(f.percent)}"></div></div><span>${f.percent.toFixed(1)}%</span></div></td><td>${f.covered_lines}/${f.total_lines}</td><td>${f.func_covered}/${f.func_total}</td><td class="muted">${esc(f.uncovered_ranges.join(", "))}</td></tr>`).join("") + `</tbody></table>`;
  document.querySelectorAll(".cov-row").forEach(row => row.addEventListener("click", () => {
    const f = covFiles[Number(row.dataset.idx)];
    const viewer = document.getElementById("cov-viewer");
    const lines = f.source_lines.map(l => {
      const untracked = l.hits >= 18446744073709551000;
      const cls = untracked ? "" : (l.hits > 0 ? "cov-hit" : "cov-miss");
      const hitTxt = untracked ? "" : (l.hits + "x");
      return `<div class="cov-line ${cls}"><span class="muted">${l.line}</span><span class="muted">${hitTxt}</span><span>${esc(l.text)}</span></div>`;
    }).join("");
    viewer.innerHTML = `<div class="file-card open"><div class="file-head"><strong>${esc(f.path)} (${f.percent.toFixed(1)}%)</strong><span class="muted">${f.truncated ? "truncated at 2000 lines" : f.source_lines.length + " lines"}</span></div><div style="overflow-x:auto;padding:8px 0;">${lines || '<div class="muted" style="padding:12px;">Source file unavailable for inline heatmap.</div>'}</div></div>`;
  }));
}

const flakyList = data.flakiness?.flaky_cases || [];
const flakyEl = document.getElementById("flaky-section");
if (flakyList.length) {
  flakyEl.innerHTML = `<h3 style="margin:0 0 10px;font-size:15px;color:var(--purple);">Flaky Tests (${flakyList.length})</h3><table><thead><tr><th>Test</th><th>File</th><th>Passed</th><th>Failed</th><th>Sample Error</th></tr></thead><tbody>` +
    flakyList.map(c => `<tr><td>${esc((c.suite || []).join(" > ") + (c.suite?.length ? " > " : "") + c.name)}</td><td><code>${esc(c.file)}</code></td><td>${c.passes}/${c.runs}</td><td>${c.failures}/${c.runs}</td><td class="muted">${esc((c.sample_error || "").split("\n")[0])}</td></tr>`).join("") + `</tbody></table>`;
} else {
  flakyEl.innerHTML = `<div class="muted" style="font-size:13px;">No flaky tests detected.</div>`;
}

const allCases = [];
for (const f of data.files) {
  for (const c of f.cases) {
    allCases.push({ label: f.path + " · " + (c.suite ? c.suite + " > " : "") + c.name, ms: c.duration_ms, status: c.status });
  }
}
allCases.sort((a, b) => b.ms - a.ms);
const top = allCases.slice(0, 25);
const maxMs = Math.max(0.01, top[0]?.ms || 0.01);
document.getElementById("slowest").innerHTML = top.map(t => `<div class="slow-row"><div>${esc(t.label)}</div><div class="bar"><div class="bar-fill" style="width:${(t.ms/maxMs*100).toFixed(1)}%;background:${t.status==="fail"?"var(--red)":"var(--cyan)"}"></div></div><div style="text-align:right;" class="muted">${esc(fmtMs(t.ms))}</div></div>`).join("");
</script>
</body>
</html>
"##;

const BENCH_REPORT_TEMPLATE: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline';">
<title>rbxtest — Benchmark Report</title>
<style>
:root { color-scheme: dark; --bg:#0d1117; --card:#161b22; --border:#30363d; --text:#e6edf3; --muted:#8b949e; --green:#3fb950; --red:#f85149; --yellow:#d29922; --cyan:#58a6ff; }
* { box-sizing: border-box; }
body { margin:0; font-family: ui-sans-serif, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; background:var(--bg); color:var(--text); }
header { padding:18px 24px; border-bottom:1px solid var(--border); background:var(--card); display:flex; justify-content:space-between; align-items:center; }
h1 { margin:0; font-size:18px; }
h1 span { color:var(--cyan); }
main { max-width:1280px; margin:0 auto; padding:20px 24px 60px; }
table { width:100%; border-collapse:collapse; background:var(--card); border:1px solid var(--border); border-radius:10px; overflow:hidden; font-size:13px; margin-bottom:24px; }
th, td { padding:9px 12px; border-bottom:1px solid #21262d; text-align:right; }
th:first-child, td:first-child { text-align:left; }
th { color:var(--muted); font-size:12px; text-transform:uppercase; background:#12171e; }
.chart-card { background:var(--card); border:1px solid var(--border); border-radius:10px; padding:16px; margin-bottom:16px; }
.row { display:grid; grid-template-columns:260px 1fr 120px; gap:12px; align-items:center; margin:8px 0; font-size:12px; }
.track { height:12px; background:#21262d; border-radius:6px; overflow:hidden; position:relative; }
.fill { height:100%; border-radius:6px; }
.muted { color:var(--muted); }
</style>
</head>
<body>
<header>
  <h1><span>rbxtest</span> Benchmark Report</h1>
  <div id="meta" class="muted" style="font-size:12px;"></div>
</header>
<main>
  <div id="table"></div>
  <div class="chart-card">
    <h3 style="margin:0 0 12px;font-size:15px;">60 FPS Frame Budget Utilization (16.67ms frame)</h3>
    <div id="budget"></div>
  </div>
  <div class="chart-card">
    <h3 style="margin:0 0 12px;font-size:15px;">Latency Percentiles (p50 vs p95 vs p99)</h3>
    <div id="latency"></div>
  </div>
</main>
<script id="bench-data" type="application/json">__PAYLOAD__</script>
<script>
const data = JSON.parse(document.getElementById("bench-data").textContent);
const esc = (s) => String(s ?? "").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;");
document.getElementById("meta").textContent = `${data.benchmarks.length} benchmark(s) · ${(data.total_duration_ms/1000).toFixed(2)}s`;
const rows = data.benchmarks;
const fmtOps = (v) => v >= 1e6 ? (v/1e6).toFixed(2) + "M/s" : v >= 1e3 ? (v/1e3).toFixed(1) + "k/s" : v.toFixed(0) + "/s";
document.getElementById("table").innerHTML = `<table><thead><tr><th>Benchmark</th><th>ops/sec</th><th>mean (µs)</th><th>p50</th><th>p95</th><th>p99</th><th>60fps %</th><th>alloc/op</th>${data.has_baseline ? "<th>Δ vs base</th>" : ""}</tr></thead><tbody>` +
  rows.map(b => {
    if (b.error) return `<tr><td>${esc((b.suite?b.suite+" > ":"")+b.name)}</td><td colspan="${data.has_baseline?8:7}" style="text-align:left;color:var(--red);">${esc(b.error)}</td></tr>`;
    const delta = b.delta_pct === null || b.delta_pct === undefined ? "" : `<td style="color:${b.delta_pct > data.threshold_pct ? "var(--red)" : b.delta_pct < -5 ? "var(--green)" : "var(--muted)"}">${b.delta_pct >= 0 ? "+" : ""}${b.delta_pct.toFixed(1)}%</td>`;
    return `<tr><td><strong>${esc((b.suite?b.suite+" > ":"")+b.name)}</strong><div class="muted" style="font-size:11px;">${esc(b.file)}</div></td><td>${fmtOps(b.ops_per_sec)}</td><td>${b.mean_us.toFixed(2)}</td><td>${b.p50_us.toFixed(2)}</td><td>${b.p95_us.toFixed(2)}</td><td>${b.p99_us.toFixed(2)}</td><td>${b.frame_budget_pct.toFixed(3)}%</td><td>${b.alloc_bytes_per_op.toFixed(0)} B</td>${delta}</tr>`;
  }).join("") + `</tbody></table>`;
const maxBudget = Math.max(0.001, ...rows.map(b => b.frame_budget_pct || 0));
document.getElementById("budget").innerHTML = rows.filter(b => !b.error).map(b => {
  const c = b.frame_budget_pct > 10 ? "var(--red)" : b.frame_budget_pct > 1 ? "var(--yellow)" : "var(--green)";
  return `<div class="row"><div>${esc((b.suite?b.suite+" > ":"")+b.name)}</div><div class="track"><div class="fill" style="width:${Math.min(100, (b.frame_budget_pct/maxBudget)*100).toFixed(1)}%;background:${c}"></div></div><div>${b.frame_budget_pct.toFixed(4)}%</div></div>`;
}).join("");
const maxP99 = Math.max(0.01, ...rows.map(b => b.p99_us || 0));
document.getElementById("latency").innerHTML = rows.filter(b => !b.error).map(b =>
  `<div class="row"><div>${esc((b.suite?b.suite+" > ":"")+b.name)}</div><div class="track"><div class="fill" style="width:${(b.p99_us/maxP99*100).toFixed(1)}%;background:#da363377;position:absolute;"></div><div class="fill" style="width:${(b.p95_us/maxP99*100).toFixed(1)}%;background:#d29922aa;position:absolute;"></div><div class="fill" style="width:${(b.p50_us/maxP99*100).toFixed(1)}%;background:var(--cyan);position:absolute;"></div></div><div class="muted">${b.p50_us.toFixed(1)} / ${b.p95_us.toFixed(1)} / ${b.p99_us.toFixed(1)} µs</div></div>`
).join("");
</script>
</body>
</html>
"##;
