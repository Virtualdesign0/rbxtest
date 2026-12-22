use crate::cli::BenchArgs;
use crate::config::{RbxtestConfig, load_luaurc_aliases};
use crate::project::{
    DomScriptEntry, build_tree_from_roots, discover_dom_bench_modules, discover_project_file,
    is_dom_file, load_project_tree, relative_posix_path,
};
use crate::reporter::format_duration;
use crate::runtime::vm::{
    BenchCaseResult, BenchFileExecution, VmLimits, execute_bench_file, execute_bench_source,
};
use anyhow::{Context, Result};
use owo_colors::OwoColorize;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchReport {
    pub benchmarks: Vec<BenchCaseResult>,
    pub total_duration_ms: f64,
}

enum BenchTarget {
    Disk(PathBuf),
    Dom(DomScriptEntry),
}

pub fn execute_bench(args: &BenchArgs) -> Result<bool> {
    let started = Instant::now();
    let (target_path, effective_filter) = args.resolve_target();
    let workspace_root = fs::canonicalize(&target_path)
        .with_context(|| format!("Target path does not exist: {}", target_path.display()))?;

    let (scan_root, single_file, target_dom_file) = if workspace_root.is_file() {
        if is_dom_file(&workspace_root) {
            (
                workspace_root
                    .parent()
                    .unwrap_or(Path::new("."))
                    .to_path_buf(),
                None,
                Some(workspace_root),
            )
        } else {
            (
                find_project_root(&workspace_root),
                Some(workspace_root),
                None,
            )
        }
    } else {
        (workspace_root, None, None)
    };
    let target_is_dom = target_dom_file.is_some();

    let config = if target_is_dom {
        RbxtestConfig::default()
    } else {
        RbxtestConfig::load(&scan_root)?
    };
    let limits = VmLimits::from_sources(None, config.timeout_ms, None, config.max_memory_mb)
        .with_strict_instances(config.strict_instances);
    let luaurc_aliases = if target_is_dom {
        std::collections::BTreeMap::new()
    } else {
        load_luaurc_aliases(&scan_root)
    };
    let explicit_project = target_dom_file
        .as_deref()
        .or(args.project.as_deref())
        .or(config.project.as_deref());
    let project_file = discover_project_file(&scan_root, explicit_project);
    let mut default_tree = match &project_file {
        Some(p) => Some(load_project_tree(p, &scan_root)?),
        None => None,
    };
    if !target_is_dom && !config.roots.is_empty() {
        let roots_tree = build_tree_from_roots(&config.roots, &scan_root)?;
        match &mut default_tree {
            Some(existing) => existing.merge_from(roots_tree),
            None => default_tree = Some(roots_tree),
        }
    }

    let bench_files: Vec<BenchTarget> = match single_file {
        Some(f) => vec![BenchTarget::Disk(f)],
        None if target_is_dom => default_tree
            .as_ref()
            .map(discover_dom_bench_modules)
            .unwrap_or_default()
            .into_iter()
            .map(BenchTarget::Dom)
            .collect(),
        None => {
            let mut list: Vec<BenchTarget> = discover_bench_files(&scan_root)
                .into_iter()
                .map(BenchTarget::Disk)
                .collect();
            if let Some(tree) = &default_tree {
                list.extend(
                    discover_dom_bench_modules(tree)
                        .into_iter()
                        .map(BenchTarget::Dom),
                );
            }
            list
        }
    };

    if bench_files.is_empty() {
        if args.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&BenchReport {
                    benchmarks: Vec::new(),
                    total_duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                })?
            );
        } else {
            println!(
                "\n {} {}",
                "rbxtest bench".cyan().bold(),
                format!("No *.bench.luau files found under {}", scan_root.display()).yellow()
            );
            println!(
                "   {} {}",
                "Tip:".dimmed(),
                "create a *.bench.luau file with bench(\"name\", function() ... end)".cyan()
            );
        }
        return Ok(true);
    }

    let baseline_map: HashMap<String, f64> = if let Some(cmp_path) = &args.compare {
        let full = resolve_path(&scan_root, cmp_path);
        let raw = fs::read_to_string(&full)
            .with_context(|| format!("Could not read benchmark baseline {}", full.display()))?;
        let parsed: BenchReport = serde_json::from_str(&raw)
            .with_context(|| format!("Invalid benchmark baseline JSON in {}", full.display()))?;
        parsed
            .benchmarks
            .into_iter()
            .map(|b| (bench_key(&b), b.mean_us))
            .collect()
    } else {
        HashMap::new()
    };

    let mut file_execs: Vec<BenchFileExecution> = Vec::with_capacity(bench_files.len());
    let mut all_benches = Vec::new();
    let mut any_error = false;

    for target in &bench_files {
        let exec = match target {
            BenchTarget::Disk(bf) => {
                let rel = relative_posix_path(bf, &scan_root);
                execute_bench_file(
                    &scan_root,
                    bf,
                    &rel,
                    default_tree.as_ref(),
                    &luaurc_aliases,
                    effective_filter.as_deref(),
                    args.time_ms,
                    args.iterations,
                    limits,
                )
            }
            BenchTarget::Dom(entry) => execute_bench_source(
                &scan_root,
                &entry.source_path,
                &entry.source,
                default_tree.as_ref(),
                &luaurc_aliases,
                effective_filter.as_deref(),
                args.time_ms,
                args.iterations,
                limits,
            ),
        };
        if exec.file_error.is_some() {
            any_error = true;
        }
        for b in &exec.benchmarks {
            if b.error.is_some() {
                any_error = true;
            }
            all_benches.push(b.clone());
        }
        file_execs.push(exec);
    }

    let report = BenchReport {
        benchmarks: all_benches.clone(),
        total_duration_ms: started.elapsed().as_secs_f64() * 1000.0,
    };

    if let Some(save_path) = &args.save {
        let full = resolve_path(&scan_root, save_path);
        if let Some(parent) = full.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        fs::write(&full, serde_json::to_string_pretty(&report)?)?;
    }

    if let Some(html_path) = &args.html {
        let full = resolve_path(&scan_root, html_path);
        crate::html_report::write_bench_html_report(&report, &baseline_map, args.threshold, &full)?;
    }

    let mut regressions = 0usize;
    if !baseline_map.is_empty() {
        for b in &all_benches {
            if let Some(&base_us) = baseline_map.get(&bench_key(b))
                && base_us > 0.0
            {
                let delta_pct = ((b.mean_us - base_us) / base_us) * 100.0;
                if delta_pct > args.threshold {
                    regressions += 1;
                }
            }
        }
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(!any_error && regressions == 0);
    }

    let has_baseline = !baseline_map.is_empty();
    println!(
        "\n {} {}",
        "rbxtest bench".cyan().bold(),
        format!(
            "{} file(s) · {} benchmark(s)",
            bench_files.len(),
            all_benches.len()
        )
        .dimmed()
    );
    println!();

    let name_width = all_benches
        .iter()
        .map(|b| display_name(b).len() + 2)
        .chain(file_execs.iter().map(|f| f.path.len()))
        .max()
        .unwrap_or(28)
        .clamp(28, 52);

    if has_baseline {
        println!(
            "  {:<w$} │ {:>11} │ {:>8} │ {:>8} │ {:>8} │ {:>9} │ {}",
            "Benchmark".bold(),
            "ops/sec".bold(),
            "p50".bold(),
            "p99".bold(),
            "60fps %".bold(),
            "alloc/op".bold(),
            "vs baseline".bold(),
            w = name_width
        );
        println!(
            "  {}─┼─{}─┼─{}─┼─{}─┼─{}─┼─{}─┼─{}",
            "─".repeat(name_width),
            "─".repeat(11),
            "─".repeat(8),
            "─".repeat(8),
            "─".repeat(8),
            "─".repeat(9),
            "─".repeat(16)
        );
    } else {
        println!(
            "  {:<w$} │ {:>11} │ {:>8} │ {:>8} │ {:>8} │ {:>9}",
            "Benchmark".bold(),
            "ops/sec".bold(),
            "p50".bold(),
            "p99".bold(),
            "60fps %".bold(),
            "alloc/op".bold(),
            w = name_width
        );
        println!(
            "  {}─┼─{}─┼─{}─┼─{}─┼─{}─┼─{}",
            "─".repeat(name_width),
            "─".repeat(11),
            "─".repeat(8),
            "─".repeat(8),
            "─".repeat(8),
            "─".repeat(9)
        );
    }

    for f in &file_execs {
        if f.benchmarks.is_empty() && f.file_error.is_none() {
            continue;
        }
        println!(
            "  {}",
            crate::diagnose::sanitize_terminal_inline(&f.path)
                .cyan()
                .bold()
        );
        if let Some(err) = &f.file_error {
            println!(
                "    {} {}",
                "✗".red().bold(),
                crate::diagnose::sanitize_terminal_multiline(err).red()
            );
            continue;
        }
        for b in &f.benchmarks {
            let label = truncate_cell(
                &format!(
                    "  {}",
                    crate::diagnose::sanitize_terminal_inline(&display_name(b))
                ),
                name_width,
            );
            if let Some(err) = &b.error {
                println!(
                    "  {:<w$} │ {}",
                    label.red(),
                    crate::diagnose::sanitize_terminal_inline(err).red(),
                    w = name_width
                );
                continue;
            }
            let ops = format_ops(b.ops_per_sec);
            let p50 = format_us(b.p50_us);
            let p99 = format_us(b.p99_us);
            let budget = format!("{:>7.2}%", b.frame_budget_pct);
            let colored_budget = if b.frame_budget_pct < 5.0 {
                budget.green().to_string()
            } else if b.frame_budget_pct < 25.0 {
                budget.yellow().to_string()
            } else {
                budget.red().bold().to_string()
            };
            let alloc = format_bytes(b.alloc_bytes_per_op);

            if has_baseline {
                let cmp = match baseline_map.get(&bench_key(b)) {
                    Some(&base_us) if base_us > 0.0 => {
                        let delta = ((b.mean_us - base_us) / base_us) * 100.0;
                        if delta > args.threshold {
                            format!("+{delta:.1}% SLOWER").red().bold().to_string()
                        } else if delta < -5.0 {
                            format!("{delta:.1}% faster").green().bold().to_string()
                        } else {
                            format!("{delta:+.1}%").dimmed().to_string()
                        }
                    }
                    _ => "new".dimmed().to_string(),
                };
                println!(
                    "  {:<w$} │ {:>11} │ {:>8} │ {:>8} │ {:>8} │ {:>9} │ {}",
                    label,
                    ops.bold(),
                    p50,
                    p99.dimmed(),
                    colored_budget,
                    alloc.dimmed(),
                    cmp,
                    w = name_width
                );
            } else {
                println!(
                    "  {:<w$} │ {:>11} │ {:>8} │ {:>8} │ {:>8} │ {:>9}",
                    label,
                    ops.bold(),
                    p50,
                    p99.dimmed(),
                    colored_budget,
                    alloc.dimmed(),
                    w = name_width
                );
            }
        }
    }

    println!();
    println!(
        "  {}  {}",
        "Duration".dimmed(),
        format_duration(report.total_duration_ms).bold()
    );
    if let Some(save_path) = &args.save {
        println!(
            "  {}  {}",
            "Saved".dimmed(),
            resolve_path(&scan_root, save_path).display()
        );
    }
    if regressions > 0 {
        println!(
            "  {}  {}",
            "✗".red().bold(),
            format!(
                "{regressions} benchmark(s) regressed beyond +{:.1}% threshold",
                args.threshold
            )
            .red()
            .bold()
        );
    }

    Ok(!any_error && regressions == 0)
}

fn bench_key(b: &BenchCaseResult) -> String {
    format!("{}::{}", b.file, display_name(b))
}

fn display_name(b: &BenchCaseResult) -> String {
    if b.suite.is_empty() {
        b.name.clone()
    } else {
        format!("{} > {}", b.suite.join(" > "), b.name)
    }
}

fn format_ops(ops: f64) -> String {
    if ops >= 1_000_000.0 {
        format!("{:.2}M/s", ops / 1_000_000.0)
    } else if ops >= 1_000.0 {
        format!("{:.1}K/s", ops / 1_000.0)
    } else {
        format!("{:.1}/s", ops)
    }
}

fn format_us(us: f64) -> String {
    if us >= 1000.0 {
        format!("{:.2}ms", us / 1000.0)
    } else if us >= 10.0 {
        format!("{:.1}µs", us)
    } else {
        format!("{:.2}µs", us)
    }
}

fn format_bytes(bytes: f64) -> String {
    if bytes < 1.0 {
        "0 B".to_string()
    } else if bytes >= 1024.0 * 1024.0 {
        format!("{:.1} MB", bytes / (1024.0 * 1024.0))
    } else if bytes >= 1024.0 {
        format!("{:.1} KB", bytes / 1024.0)
    } else {
        format!("{:.0} B", bytes)
    }
}

fn truncate_cell(s: &str, max_width: usize) -> String {
    let count = s.chars().count();
    if count <= max_width {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_width.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

pub(crate) fn discover_bench_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !matches!(
                name.as_ref(),
                ".git"
                    | "target"
                    | "node_modules"
                    | "Packages"
                    | "DevPackages"
                    | "ServerPackages"
                    | "roblox_packages"
                    | "roblox_server_packages"
                    | "luau_packages"
                    | "lune_packages"
            )
        })
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if name.ends_with(".bench.luau") || name.ends_with(".bench.lua") {
            out.push(entry.into_path());
        }
    }
    out.sort();
    out
}

fn find_project_root(file: &Path) -> PathBuf {
    let mut cur = file.parent();
    while let Some(dir) = cur {
        if dir.join("default.project.json").is_file()
            || dir.join("rbxtest.toml").is_file()
            || dir.join(".git").exists()
        {
            return dir.to_path_buf();
        }
        cur = dir.parent();
    }
    file.parent().unwrap_or(Path::new(".")).to_path_buf()
}

fn resolve_path(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}
