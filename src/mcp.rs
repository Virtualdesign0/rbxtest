use crate::bench::discover_bench_files;
use crate::cli::McpArgs;
use crate::config::{RbxtestConfig, load_luaurc_aliases};
use crate::diagnose::format_ai_report;
use crate::project::{
    build_tree_from_roots, discover_dom_bench_modules, discover_dom_cmdr_modules,
    discover_dom_spec_modules, discover_project_file, is_dom_file, load_project_tree,
    relative_posix_path,
};
use crate::runner::{
    SuiteOptions, discover_cmdr_test_files, discover_spec_files, run_suite, run_suite_with_options,
};
use crate::runtime::vm::{VmLimits, execute_bench_file, execute_bench_source};
use anyhow::Result;
use serde_json::{Value, json};
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

const PROTOCOL_VERSION: &str = "2024-11-05";
const MAX_MCP_LINE_BYTES: usize = 4 * 1024 * 1024;
const MIN_MCP_TIMEOUT_MS: u64 = 50;
const MAX_MCP_TIMEOUT_MS: u64 = 120_000;
const MIN_MCP_MEMORY_MB: u64 = 16;
const MAX_MCP_MEMORY_MB: u64 = 2_048;
const MAX_MCP_BENCH_TIME_MS: u64 = 10_000;
const MAX_MCP_BENCH_ITERATIONS: usize = 100_000;
const MAX_MCP_COVERAGE_LIMIT: usize = 500;

enum LineRead {
    Eof,
    Line(String),
    TooLong,
    InvalidUtf8,
}

fn read_bounded_line<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<LineRead> {
    let mut buf = Vec::new();
    let n = reader
        .by_ref()
        .take((max_bytes.saturating_add(1)) as u64)
        .read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(LineRead::Eof);
    }
    if buf.len() > max_bytes {
        if buf.last() != Some(&b'\n') {
            let mut discard = Vec::new();
            loop {
                discard.clear();
                let m = reader
                    .by_ref()
                    .take(65_536)
                    .read_until(b'\n', &mut discard)?;
                if m == 0 || discard.last() == Some(&b'\n') {
                    break;
                }
            }
        }
        return Ok(LineRead::TooLong);
    }
    match String::from_utf8(buf) {
        Ok(text) => Ok(LineRead::Line(text)),
        Err(_) => Ok(LineRead::InvalidUtf8),
    }
}

pub fn run_mcp_server(args: &McpArgs) -> Result<()> {
    let default_root = fs::canonicalize(&args.path).unwrap_or_else(|_| args.path.clone());
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = io::stdout().lock();

    loop {
        let line = match read_bounded_line(&mut reader, MAX_MCP_LINE_BYTES)? {
            LineRead::Eof => break,
            LineRead::TooLong => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32600, "message": format!("Request exceeds {MAX_MCP_LINE_BYTES} byte limit") }
                });
                writeln!(stdout, "{resp}")?;
                stdout.flush()?;
                continue;
            }
            LineRead::InvalidUtf8 => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": "Parse error: invalid UTF-8" }
                });
                writeln!(stdout, "{resp}")?;
                stdout.flush()?;
                continue;
            }
            LineRead::Line(text) => text,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {err}") }
                });
                writeln!(stdout, "{resp}")?;
                stdout.flush()?;
                continue;
            }
        };

        if let Some(resp) = handle_request(&req, &default_root) {
            writeln!(stdout, "{resp}")?;
            stdout.flush()?;
        }
    }

    Ok(())
}

pub fn handle_request(req: &Value, default_root: &Path) -> Option<Value> {
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let id_val = req.get("id").cloned()?;

    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0",
            "id": id_val,
            "result": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "rbxtest",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        })),
        "ping" => Some(json!({
            "jsonrpc": "2.0",
            "id": id_val,
            "result": {}
        })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": id_val,
            "result": {
                "tools": tool_definitions()
            }
        })),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let tool_result = dispatch_tool(name, &arguments, default_root);
            Some(json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "result": tool_result
            }))
        }
        _ => Some(json!({
            "jsonrpc": "2.0",
            "id": id_val,
            "error": {
                "code": -32601,
                "message": format!("Method not found: {method}")
            }
        })),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_tests",
            "description": "Discover all Luau test specs (*.spec.luau), in-game Cmdr self-tests (*TestServer.luau), and microbenchmarks (*.bench.luau) in a Roblox project.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace directory (defaults to server root)." }
                }
            }
        },
        {
            "name": "run_tests",
            "description": "Run Roblox Luau tests headlessly in rbxtest's sandbox and return structured pass/fail metrics plus AI-ready failure diagnostics with code frames and diffs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Directory or single spec file path." },
                    "filter": { "type": "string", "description": "Substring filter on file, suite, or test name." },
                    "coverage": { "type": "boolean", "description": "Collect native Luau VM line coverage (default false)." },
                    "update_snapshots": { "type": "boolean", "description": "Update .snap snapshot files on mismatch (default false)." },
                    "timeout_ms": { "type": "integer", "description": "Per-test wall-clock budget that kills infinite loops (default 30000, 0 disables)." },
                    "max_memory_mb": { "type": "integer", "description": "Per-test Luau heap memory limit in MB (default 512, 0 disables)." },
                    "repeat": { "type": "integer", "description": "Repeat the suite N times to detect flaky tests (default 1)." },
                    "shuffle": { "type": "boolean", "description": "Randomize spec file and test case order (default false)." },
                    "seed": { "type": "integer", "description": "Deterministic RNG seed for shuffle mode." }
                }
            }
        },
        {
            "name": "get_coverage",
            "description": "Collect native Luau VM line coverage and return overall percentage plus the lowest-coverage files and exact uncovered line ranges.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace directory." },
                    "filter": { "type": "string", "description": "Optional test filter." },
                    "limit": { "type": "integer", "description": "Maximum number of lowest-coverage files to return (default 15)." }
                }
            }
        },
        {
            "name": "run_benchmarks",
            "description": "Execute *.bench.luau microbenchmarks and return ops/sec, p50/p99 latency, 60 FPS frame budget percentage, and Luau GC allocations per operation.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace directory or single .bench.luau file." },
                    "filter": { "type": "string", "description": "Optional benchmark name filter." },
                    "iterations": { "type": "integer", "description": "Optional fixed iteration count per benchmark." },
                    "time_ms": { "type": "integer", "description": "Target sampling time per benchmark in ms (default 150)." }
                }
            }
        }
    ])
}

fn resolve_confined_arg_path(args: &Value, default_root: &Path) -> Result<PathBuf> {
    let candidate = match args.get("path").and_then(Value::as_str) {
        Some(p) if !p.is_empty() => {
            let pb = PathBuf::from(p);
            if pb.is_absolute() {
                pb
            } else {
                default_root.join(pb)
            }
        }
        _ => default_root.to_path_buf(),
    };
    crate::project::confine_existing_path(default_root, &candidate)
}

fn dispatch_tool(name: &str, args: &Value, default_root: &Path) -> Value {
    let outcome = match name {
        "list_tests" => tool_list_tests(args, default_root),
        "run_tests" => tool_run_tests(args, default_root),
        "get_coverage" => tool_get_coverage(args, default_root),
        "run_benchmarks" => tool_run_benchmarks(args, default_root),
        _ => Err(anyhow::anyhow!("Unknown MCP tool: {name}")),
    };

    match outcome {
        Ok(text) => json!({
            "content": [{ "type": "text", "text": text }],
            "isError": false
        }),
        Err(err) => json!({
            "content": [{ "type": "text", "text": format!("error: {err:#}") }],
            "isError": true
        }),
    }
}

fn tool_list_tests(args: &Value, default_root: &Path) -> Result<String> {
    let target = resolve_confined_arg_path(args, default_root)?;
    let (root, mut specs, mut cmdr, mut benches, project_tree) =
        if target.is_file() && is_dom_file(&target) {
            let parent = target.parent().unwrap_or(default_root).to_path_buf();
            let tree = load_project_tree(&target, &parent)?;
            (parent, Vec::new(), Vec::new(), Vec::new(), Some(tree))
        } else {
            let config = RbxtestConfig::load(&target)?;
            let pf = discover_project_file(&target, config.project.as_deref());
            let tree = match &pf {
                Some(p) => Some(load_project_tree(p, &target)?),
                None => None,
            };
            let specs: Vec<String> = discover_spec_files(&target)
                .iter()
                .map(|p| relative_posix_path(p, &target))
                .collect();
            let cmdr: Vec<String> = discover_cmdr_test_files(&target)
                .into_iter()
                .map(|e| e.path)
                .collect();
            let benches: Vec<String> = discover_bench_files(&target)
                .iter()
                .map(|p| relative_posix_path(p, &target))
                .collect();
            (target, specs, cmdr, benches, tree)
        };
    if let Some(tree) = &project_tree {
        specs.extend(
            discover_dom_spec_modules(tree)
                .into_iter()
                .map(|e| e.source_path),
        );
        cmdr.extend(discover_dom_cmdr_modules(tree).into_iter().map(|e| e.path));
        benches.extend(
            discover_dom_bench_modules(tree)
                .into_iter()
                .map(|e| e.source_path),
        );
    }

    let payload = json!({
        "root": root.display().to_string(),
        "spec_files": specs,
        "cmdr_test_files": cmdr,
        "bench_files": benches,
        "total": specs.len() + cmdr.len() + benches.len(),
    });
    Ok(serde_json::to_string_pretty(&payload)?)
}

fn tool_run_tests(args: &Value, default_root: &Path) -> Result<String> {
    let target = resolve_confined_arg_path(args, default_root)?;
    let filter = args.get("filter").and_then(Value::as_str);
    let coverage = args
        .get("coverage")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let update_snapshots = args
        .get("update_snapshots")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let repeat = args
        .get("repeat")
        .and_then(Value::as_u64)
        .map(|n| n.clamp(1, 50) as usize)
        .unwrap_or(1);
    let shuffle = args
        .get("shuffle")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let seed = args.get("seed").and_then(Value::as_u64);

    let timeout_override = match args.get("timeout_ms").and_then(Value::as_u64) {
        Some(0) => anyhow::bail!("MCP timeout_ms cannot be 0 (disabling timeout is not allowed)"),
        Some(v) => Some(v.clamp(MIN_MCP_TIMEOUT_MS, MAX_MCP_TIMEOUT_MS)),
        None => None,
    };
    let max_memory_mb_override = match args.get("max_memory_mb").and_then(Value::as_u64) {
        Some(0) => {
            anyhow::bail!("MCP max_memory_mb cannot be 0 (disabling memory limit is not allowed)")
        }
        Some(v) => Some(v.clamp(MIN_MCP_MEMORY_MB, MAX_MCP_MEMORY_MB)),
        None => None,
    };

    let output = run_suite_with_options(
        &target,
        &SuiteOptions {
            project: None,
            filter: filter.map(str::to_string),
            collect_coverage: coverage,
            include_packages: false,
            jobs: None,
            bail: false,
            quiet_print: true,
            show_progress: false,
            update_snapshots,
            repeat,
            shuffle: shuffle || seed.is_some(),
            seed,
            timeout_override,
            max_memory_mb_override,
        },
    )?;

    Ok(format_ai_report(&output.summary, &output.scan_root))
}

fn tool_get_coverage(args: &Value, default_root: &Path) -> Result<String> {
    let target = resolve_confined_arg_path(args, default_root)?;
    let filter = args.get("filter").and_then(Value::as_str);
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| n.clamp(1, MAX_MCP_COVERAGE_LIMIT as u64) as usize)
        .unwrap_or(15);

    let output = run_suite(
        &target, None, filter, true, false, None, false, true, false, false,
    )?;
    let cov = output.summary.coverage.unwrap_or_default();
    let mut files: Vec<_> = cov.files.values().collect();
    files.sort_by(|a, b| {
        a.line_percent()
            .partial_cmp(&b.line_percent())
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.total_lines().cmp(&a.total_lines()))
    });

    let lowest: Vec<Value> = files
        .into_iter()
        .take(limit)
        .map(|f| {
            let ranges: Vec<String> = f
                .uncovered_ranges()
                .into_iter()
                .take(10)
                .map(|(s, e)| {
                    if s == e {
                        s.to_string()
                    } else {
                        format!("{s}-{e}")
                    }
                })
                .collect();
            json!({
                "path": f.path,
                "percent": (f.line_percent() * 100.0).round() / 100.0,
                "covered_lines": f.covered_lines(),
                "total_lines": f.total_lines(),
                "uncovered_ranges": ranges,
            })
        })
        .collect();

    let payload = json!({
        "total_percent": (cov.line_percent() * 100.0).round() / 100.0,
        "covered_lines": cov.covered_lines(),
        "total_lines": cov.total_lines(),
        "module_count": cov.files.len(),
        "lowest_coverage_files": lowest,
    });
    Ok(serde_json::to_string_pretty(&payload)?)
}

fn tool_run_benchmarks(args: &Value, default_root: &Path) -> Result<String> {
    let canonical = resolve_confined_arg_path(args, default_root)?;
    let target_is_dom = canonical.is_file() && is_dom_file(&canonical);
    let (scan_root, files) = if canonical.is_file() {
        let root = canonical
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| default_root.to_path_buf());
        if target_is_dom {
            (root, Vec::new())
        } else {
            (root, vec![canonical.clone()])
        }
    } else {
        let list = discover_bench_files(&canonical);
        (canonical.clone(), list)
    };

    let config = if target_is_dom {
        RbxtestConfig::default()
    } else {
        RbxtestConfig::load(&scan_root)?
    };
    let limits = VmLimits::from_sources(None, config.timeout_ms, None, config.max_memory_mb)
        .with_strict_instances(config.strict_instances);
    let aliases = if target_is_dom {
        std::collections::BTreeMap::new()
    } else {
        load_luaurc_aliases(&scan_root)
    };
    let project_file = if target_is_dom {
        Some(canonical)
    } else {
        discover_project_file(&scan_root, config.project.as_deref())
    };
    let mut tree = match &project_file {
        Some(p) => Some(load_project_tree(p, &scan_root)?),
        None => None,
    };
    if !target_is_dom && !config.roots.is_empty() {
        let roots_tree = build_tree_from_roots(&config.roots, &scan_root)?;
        match &mut tree {
            Some(existing) => existing.merge_from(roots_tree),
            None => tree = Some(roots_tree),
        }
    }

    let filter = args.get("filter").and_then(Value::as_str);
    let time_ms = args
        .get("time_ms")
        .and_then(Value::as_u64)
        .map(|n| n.clamp(10, MAX_MCP_BENCH_TIME_MS))
        .unwrap_or(150);
    let iterations = args
        .get("iterations")
        .and_then(Value::as_u64)
        .map(|n| n.clamp(1, MAX_MCP_BENCH_ITERATIONS as u64) as usize);

    let mut all = Vec::new();
    for bf in &files {
        let rel = relative_posix_path(bf, &scan_root);
        let exec = execute_bench_file(
            &scan_root,
            bf,
            &rel,
            tree.as_ref(),
            &aliases,
            filter,
            time_ms,
            iterations,
            limits,
        );
        all.extend(exec.benchmarks);
    }
    if let Some(t) = &tree {
        for entry in discover_dom_bench_modules(t) {
            let exec = execute_bench_source(
                &scan_root,
                &entry.source_path,
                &entry.source,
                tree.as_ref(),
                &aliases,
                filter,
                time_ms,
                iterations,
                limits,
            );
            all.extend(exec.benchmarks);
        }
    }

    Ok(serde_json::to_string_pretty(&json!({
        "count": all.len(),
        "benchmarks": all,
    }))?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_and_tools_list_follow_protocol() {
        let root = PathBuf::from(".");
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        });
        let init_resp = handle_request(&init_req, &root).unwrap();
        assert_eq!(init_resp["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "rbxtest");

        let list_req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list"
        });
        let list_resp = handle_request(&list_req, &root).unwrap();
        let tools = list_resp["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 4);

        let notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        assert!(handle_request(&notif, &root).is_none());

        let unknown = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "unknown/method"
        });
        let err_resp = handle_request(&unknown, &root).unwrap();
        assert_eq!(err_resp["error"]["code"], -32601);
    }
}
