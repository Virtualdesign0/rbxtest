use crate::cli::{InitArgs, RunArgs};
use crate::cloud::run_hybrid_cloud;
use crate::config::{CloudConfig, RbxtestConfig, load_luaurc_aliases};
use crate::coverage::{CoverageReport, lcov, report as coverage_report};
use crate::diagnose::{collect_diagnostics, format_ai_report};
use crate::project::{
    DomScriptEntry, build_tree_from_roots, discover_dom_cmdr_modules, discover_dom_spec_modules,
    discover_project_file, is_dom_file, load_project_tree, relative_posix_path,
};
use crate::reporter::{
    FlakyCaseReport, FlakySummary, RunSummary, TestStatus, print_github_annotations,
    print_run_summary, write_junit_xml,
};
use crate::runtime::vm::{
    CmdrTestEntry, SpecExecution, VmLimits, clear_progress_line, execute_cmdr_batch_with_seed,
    execute_spec_file_full, execute_spec_source_full, write_progress_line,
};
use anyhow::{Context, Result};
use notify::{Event, EventKind, RecursiveMode, Watcher};
use owo_colors::OwoColorize;
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn generate_run_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5EED_CAFE_BABE_1234);
    let pid = u64::from(std::process::id());
    splitmix64(nanos ^ pid.rotate_left(17))
}

#[derive(Debug, Clone)]
enum SpecTarget {
    Disk(PathBuf),
    Dom(DomScriptEntry),
}

fn shuffle_targets(items: &mut [SpecTarget], seed: u64) {
    let mut state = seed;
    let len = items.len();
    for i in (1..len).rev() {
        state = splitmix64(state);
        let j = (state as usize) % (i + 1);
        items.swap(i, j);
    }
}

pub struct ExecutionOutput {
    pub scan_root: PathBuf,
    pub project_label: Option<String>,
    pub summary: RunSummary,
    pub min_coverage: Option<f64>,
    pub cloud_config: Option<CloudConfig>,
}

#[derive(Debug, Clone, Default)]
pub struct SuiteOptions {
    pub project: Option<PathBuf>,
    pub filter: Option<String>,
    pub collect_coverage: bool,
    pub include_packages: bool,
    pub jobs: Option<usize>,
    pub bail: bool,
    pub quiet_print: bool,
    pub show_progress: bool,
    pub update_snapshots: bool,
    pub repeat: usize,
    pub shuffle: bool,
    pub seed: Option<u64>,
    pub timeout_override: Option<u64>,
    pub max_memory_mb_override: Option<u64>,
}

#[allow(clippy::too_many_arguments)]
pub fn run_suite(
    path: &Path,
    project: Option<&Path>,
    filter: Option<&str>,
    collect_coverage: bool,
    include_packages: bool,
    jobs: Option<usize>,
    bail: bool,
    quiet_print: bool,
    show_progress: bool,
    update_snapshots: bool,
) -> Result<ExecutionOutput> {
    run_suite_with_options(
        path,
        &SuiteOptions {
            project: project.map(Path::to_path_buf),
            filter: filter.map(str::to_string),
            collect_coverage,
            include_packages,
            jobs,
            bail,
            quiet_print,
            show_progress,
            update_snapshots,
            repeat: 1,
            shuffle: false,
            seed: None,
            timeout_override: None,
            max_memory_mb_override: None,
        },
    )
}

pub fn run_suite_with_options(path: &Path, opts: &SuiteOptions) -> Result<ExecutionOutput> {
    let started = Instant::now();
    let workspace_root = fs::canonicalize(path)
        .with_context(|| format!("Target path does not exist: {}", path.display()))?;

    let (scan_root, single_spec, target_dom_file) = if workspace_root.is_file() {
        if is_dom_file(&workspace_root) {
            let root = workspace_root
                .parent()
                .unwrap_or(Path::new("."))
                .to_path_buf();
            (root, None, Some(workspace_root.clone()))
        } else {
            let root = find_project_root_for_file(&workspace_root);
            (root, Some(workspace_root.clone()), None)
        }
    } else {
        (workspace_root.clone(), None, None)
    };
    let target_is_dom = target_dom_file.is_some();

    let config = if target_is_dom {
        crate::config::RbxtestConfig::default()
    } else {
        RbxtestConfig::load(&scan_root)?
    };
    let limits = VmLimits::from_sources(
        opts.timeout_override,
        config.timeout_ms,
        opts.max_memory_mb_override,
        config.max_memory_mb,
    )
    .with_strict_instances(config.strict_instances);
    let luaurc_aliases = if target_is_dom {
        BTreeMap::new()
    } else {
        load_luaurc_aliases(&scan_root)
    };
    let coverage_excludes = config.effective_coverage_excludes(opts.include_packages);

    let explicit_project = target_dom_file
        .as_deref()
        .or(opts.project.as_deref())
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

    let project_label = if let Some(pf) = &project_file {
        Some(relative_posix_path(pf, &scan_root))
    } else if !config.roots.is_empty() {
        Some("rbxtest.toml roots".to_string())
    } else {
        None
    };

    let collect_coverage = opts.collect_coverage || config.min_coverage.is_some();

    let (base_specs, cmdr_tests) =
        match single_spec {
            Some(p) => {
                let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if is_cmdr_test_server_filename(fname) {
                    (Vec::new(), vec![make_cmdr_entry(&p, &scan_root)])
                } else {
                    (vec![SpecTarget::Disk(p)], Vec::new())
                }
            }
            None if target_is_dom => {
                let dom_specs = default_tree
                    .as_ref()
                    .map(discover_dom_spec_modules)
                    .unwrap_or_default()
                    .into_iter()
                    .map(SpecTarget::Dom)
                    .collect();
                let dom_cmdr = default_tree
                    .as_ref()
                    .map(discover_dom_cmdr_modules)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| CmdrTestEntry {
                        path: e.path,
                        def_path: e.def_path,
                        name: e.name,
                    })
                    .collect();
                (dom_specs, dom_cmdr)
            }
            None => {
                let mut specs: Vec<SpecTarget> = discover_spec_files(&scan_root)
                    .into_iter()
                    .map(SpecTarget::Disk)
                    .collect();
                let mut cmdr = discover_cmdr_test_files(&scan_root);
                if let Some(tree) = &default_tree {
                    specs.extend(
                        discover_dom_spec_modules(tree)
                            .into_iter()
                            .map(SpecTarget::Dom),
                    );
                    cmdr.extend(discover_dom_cmdr_modules(tree).into_iter().map(|e| {
                        CmdrTestEntry {
                            path: e.path,
                            def_path: e.def_path,
                            name: e.name,
                        }
                    }));
                }
                (specs, cmdr)
            }
        };

    let repeats = opts.repeat.clamp(1, 1000);
    let use_shuffle = opts.shuffle || opts.seed.is_some();
    let base_seed = if use_shuffle {
        Some(opts.seed.unwrap_or_else(generate_run_seed))
    } else {
        None
    };

    if base_specs.is_empty() && cmdr_tests.is_empty() {
        return Ok(ExecutionOutput {
            scan_root,
            project_label,
            summary: RunSummary {
                files: Vec::new(),
                total_duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                passed: 0,
                failed: 0,
                skipped: 0,
                diagnostics: Vec::new(),
                coverage: if collect_coverage {
                    Some(CoverageReport::default())
                } else {
                    None
                },
                flakiness: None,
            },
            min_coverage: config.min_coverage,
            cloud_config: config.cloud,
        });
    }

    let mut merged_coverage = CoverageReport::default();
    let mut final_files = Vec::new();
    let mut final_passed = 0usize;
    let mut final_failed = 0usize;
    let mut final_skipped = 0usize;
    let mut kept_failing_run = false;
    type CaseKey = (String, Vec<String>, String);
    type CaseTally = (usize, usize, Option<String>);
    let mut case_stats: BTreeMap<CaseKey, CaseTally> = BTreeMap::new();

    for iter_idx in 0..repeats {
        let mut specs = base_specs.clone();
        let iter_seed_u64 = base_seed.map(|s| splitmix64(s.wrapping_add(iter_idx as u64)));
        let iter_seed_u32 = iter_seed_u64.map(|s| (s & 0xFFFF_FFFF) as u32);
        if let Some(s) = iter_seed_u64 {
            shuffle_targets(&mut specs, s);
        }

        let done_counter = AtomicUsize::new(0);
        let pass_counter = AtomicUsize::new(0);
        let fail_counter = AtomicUsize::new(0);
        let progress_lock = Mutex::new(());
        let total_specs = specs.len();

        let execute_all = || -> Vec<SpecExecution> {
            specs
                .par_iter()
                .map(|spec_target| {
                    let (rel, exec) = match spec_target {
                        SpecTarget::Disk(spec_path) => {
                            let rel = relative_posix_path(spec_path, &scan_root);
                            let exec = execute_spec_file_full(
                                &scan_root,
                                spec_path,
                                &rel,
                                default_tree.as_ref(),
                                &luaurc_aliases,
                                &coverage_excludes,
                                opts.filter.as_deref(),
                                collect_coverage,
                                opts.bail,
                                opts.quiet_print,
                                opts.update_snapshots,
                                None,
                                iter_seed_u32,
                                limits,
                            );
                            (rel, exec)
                        }
                        SpecTarget::Dom(entry) => {
                            let rel = entry.source_path.clone();
                            let exec = execute_spec_source_full(
                                &scan_root,
                                &rel,
                                &entry.source,
                                default_tree.as_ref(),
                                &luaurc_aliases,
                                &coverage_excludes,
                                opts.filter.as_deref(),
                                collect_coverage,
                                opts.bail,
                                opts.quiet_print,
                                opts.update_snapshots,
                                None,
                                iter_seed_u32,
                                limits,
                            );
                            (rel, exec)
                        }
                    };
                    if opts.show_progress && iter_idx == 0 {
                        let done = done_counter.fetch_add(1, Ordering::Relaxed) + 1;
                        let p = pass_counter.fetch_add(exec.result.passed(), Ordering::Relaxed)
                            + exec.result.passed();
                        let f = fail_counter.fetch_add(exec.result.failed(), Ordering::Relaxed)
                            + exec.result.failed();
                        if let Ok(_guard) = progress_lock.lock() {
                            write_progress_line(done, total_specs, &rel, p, f, done);
                        }
                    }
                    exec
                })
                .collect()
        };

        let executions = if specs.is_empty() {
            Vec::new()
        } else if let Some(j) = opts.jobs {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(j.clamp(1, 256))
                .build()
                .context("Failed to initialize worker thread pool")?;
            pool.install(execute_all)
        } else {
            execute_all()
        };
        if opts.show_progress && iter_idx == 0 && !specs.is_empty() {
            clear_progress_line();
        }

        let mut files = Vec::with_capacity(executions.len() + cmdr_tests.len());
        let mut passed = 0usize;
        let mut failed = 0usize;
        let mut skipped = 0usize;

        for exec in executions {
            passed += exec.result.passed();
            failed += exec.result.failed();
            skipped += exec.result.skipped();
            if collect_coverage {
                merged_coverage.merge(exec.coverage);
            }
            files.push(exec.result);
        }

        if !cmdr_tests.is_empty() {
            let batch = execute_cmdr_batch_with_seed(
                &scan_root,
                &cmdr_tests,
                default_tree.as_ref(),
                config.server_bootstrap.as_deref(),
                &luaurc_aliases,
                &coverage_excludes,
                opts.filter.as_deref(),
                collect_coverage,
                opts.bail,
                opts.quiet_print,
                opts.show_progress && iter_idx == 0,
                iter_seed_u32,
                limits,
            );
            if collect_coverage {
                merged_coverage.merge(batch.coverage);
            }
            for res in batch.results {
                passed += res.passed();
                failed += res.failed();
                skipped += res.skipped();
                files.push(res);
            }
        }

        files.sort_by(|a, b| a.path.cmp(&b.path));

        if repeats > 1 {
            for f in &files {
                for c in &f.cases {
                    let key = (f.path.clone(), c.suite.clone(), c.name.clone());
                    let entry = case_stats.entry(key).or_insert((0, 0, None));
                    match c.status {
                        TestStatus::Pass => entry.0 += 1,
                        TestStatus::Fail => {
                            entry.1 += 1;
                            if entry.2.is_none() {
                                entry.2 = c.error.clone();
                            }
                        }
                        TestStatus::Skip => {}
                    }
                }
            }
        }

        if iter_idx == 0 || (failed > 0 && !kept_failing_run) {
            if failed > 0 {
                kept_failing_run = true;
            }
            final_files = files;
            final_passed = passed;
            final_failed = failed;
            final_skipped = skipped;
        }
    }

    let flakiness = if repeats > 1 || use_shuffle {
        let mut flaky_cases = Vec::new();
        let mut consistent_failures = 0usize;
        if repeats > 1 {
            for ((file, suite, name), (passes, failures, sample_error)) in case_stats {
                if passes > 0 && failures > 0 {
                    flaky_cases.push(FlakyCaseReport {
                        file,
                        suite,
                        name,
                        passes,
                        failures,
                        runs: passes + failures,
                        sample_error,
                    });
                } else if passes == 0 && failures > 0 {
                    consistent_failures += 1;
                }
            }
        }
        Some(FlakySummary {
            repeats,
            shuffled: use_shuffle,
            seed: base_seed,
            flaky_cases,
            consistent_failures,
        })
    } else {
        None
    };

    let mut summary = RunSummary {
        files: final_files,
        total_duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        passed: final_passed,
        failed: final_failed,
        skipped: final_skipped,
        diagnostics: Vec::new(),
        coverage: if collect_coverage {
            Some(merged_coverage)
        } else {
            None
        },
        flakiness,
    };
    summary.diagnostics = collect_diagnostics(&summary, &scan_root);

    Ok(ExecutionOutput {
        scan_root,
        project_label,
        summary,
        min_coverage: config.min_coverage,
        cloud_config: config.cloud,
    })
}

pub fn execute_run(args: &RunArgs) -> Result<bool> {
    if args.watch {
        run_watch_loop(args)?;
        return Ok(true);
    }
    run_once(args)
}

fn run_once(args: &RunArgs) -> Result<bool> {
    let collect_coverage = args.coverage || args.min_coverage.is_some() || args.lcov.is_some();
    let (target_path, effective_filter) = args.resolve_target();
    let is_ci = std::env::var("CI").is_ok();
    let show_progress = std::io::stderr().is_terminal() && !args.json && !args.ai && !is_ci;

    let output = run_suite_with_options(
        &target_path,
        &SuiteOptions {
            project: args.project.clone(),
            filter: effective_filter.clone(),
            collect_coverage,
            include_packages: args.include_packages,
            jobs: args.jobs,
            bail: args.bail,
            quiet_print: !args.verbose || args.json || args.ai,
            show_progress,
            update_snapshots: args.update_snapshots,
            repeat: args.repeat,
            shuffle: args.shuffle,
            seed: args.seed,
            timeout_override: args.timeout,
            max_memory_mb_override: args.max_memory_mb,
        },
    )?;

    let scan_root = &output.scan_root;
    let summary = &output.summary;
    let min_coverage = args.min_coverage.or(output.min_coverage);

    if summary.files.is_empty() {
        if args.json {
            println!("{}", serde_json::to_string_pretty(summary)?);
        } else {
            println!(
                "\n {} {}",
                "rbxtest".cyan().bold(),
                format!("No test files found under {}", scan_root.display()).yellow()
            );
            println!(
                "   {}",
                "Searched for: *.spec.luau, *.spec.lua, *.test.luau with JestGlobals, *TestServer.luau, and *.spec/*TestServer ModuleScripts inside .rbxl/.rbxlx/.rbxm/.rbxmx".dimmed()
            );
            println!(
                "   {} {}",
                "Tip:".dimmed(),
                "run `rbxtest init` to scaffold a starter test suite".cyan()
            );
        }
        return Ok(true);
    }

    if let Some(junit_path) = &args.junit {
        let full = resolve_output_path(scan_root, junit_path);
        write_junit_xml(summary, &full)?;
    }

    if let Some(html_path) = &args.html {
        let full = resolve_output_path(scan_root, html_path);
        crate::html_report::write_test_html_report(summary, scan_root, &full)?;
    }

    let mut coverage_ok = true;
    let mut coverage_pct: Option<f64> = None;

    if let Some(cov) = &summary.coverage {
        coverage_pct = Some(cov.line_percent());
        if let Some(threshold) = min_coverage
            && cov.line_percent() + 1e-9 < threshold
        {
            coverage_ok = false;
        }
        if let Some(lcov_path) = &args.lcov {
            let full = resolve_output_path(scan_root, lcov_path);
            lcov::write_lcov(cov, &full)?;
        }
    }

    let emit_gha =
        args.github_annotations || std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true");

    if args.ai && args.json {
        let compact = serde_json::json!({
            "status": if summary.failed == 0 && coverage_ok { "pass" } else { "fail" },
            "files_total": summary.files.len(),
            "files_passed": summary.files.iter().filter(|f| f.is_ok()).count(),
            "passed": summary.passed,
            "failed": summary.failed,
            "skipped": summary.skipped,
            "duration_ms": summary.total_duration_ms,
            "coverage_percent": coverage_pct,
            "diagnostics": summary.diagnostics,
        });
        println!("{}", serde_json::to_string_pretty(&compact)?);
    } else if args.ai {
        print!("{}", format_ai_report(summary, scan_root));
    } else if args.json {
        println!("{}", serde_json::to_string_pretty(summary)?);
    } else {
        let filter_tag = effective_filter
            .as_deref()
            .map(|f| format!(" · filter '{f}'"))
            .unwrap_or_default();
        if let Some(label) = &output.project_label {
            println!(
                " {} {}",
                "rbxtest".cyan().bold(),
                format!("{label} · {} suite(s){filter_tag}", summary.files.len()).dimmed()
            );
        } else {
            println!(
                " {} {}",
                "rbxtest".cyan().bold(),
                format!("{} suite(s){filter_tag}", summary.files.len()).dimmed()
            );
        }
        print_run_summary(summary, args.failures_only, args.show_sandbox, args.verbose);
        if emit_gha && summary.failed > 0 {
            print_github_annotations(summary);
        }
        if let Some(cov) = &summary.coverage {
            coverage_report::print_terminal_report(cov, args.verbose);
            if let Some(lcov_path) = &args.lcov {
                println!(
                    "\n  {} {}",
                    "LCOV".dimmed(),
                    resolve_output_path(scan_root, lcov_path).display()
                );
            }
        }
        if let Some(junit_path) = &args.junit {
            println!(
                "  {} {}",
                "JUnit".dimmed(),
                resolve_output_path(scan_root, junit_path).display()
            );
        }
        if let Some(html_path) = &args.html {
            println!(
                "  {} {}",
                "HTML".dimmed(),
                resolve_output_path(scan_root, html_path).display()
            );
        }
        if !coverage_ok && let (Some(actual), Some(threshold)) = (coverage_pct, min_coverage) {
            let msg = format!(
                "Coverage threshold failed: {:.2}% < {:.2}%",
                actual, threshold
            );
            println!("\n  {} {}", "✗".red().bold(), msg.red().bold());
            if emit_gha {
                println!("::error title=Coverage Threshold::{msg}");
            }
        }
    }

    let mut cloud_ok = true;
    if args.cloud || args.cloud_dry_run {
        cloud_ok = run_hybrid_cloud(
            scan_root,
            summary,
            output.cloud_config.as_ref(),
            args.universe_id,
            args.place_id,
            args.cloud_dry_run,
            args.json,
        )?;
    }

    let flaky_ok = summary
        .flakiness
        .as_ref()
        .map(|f| f.flaky_cases.is_empty() && f.consistent_failures == 0)
        .unwrap_or(true);

    Ok(summary.failed == 0 && coverage_ok && cloud_ok && flaky_ok)
}

fn run_watch_loop(args: &RunArgs) -> Result<()> {
    let (target_path, _) = args.resolve_target();
    let watch_root = fs::canonicalize(&target_path)
        .with_context(|| format!("Watch path does not exist: {}", target_path.display()))?;

    let _ = run_once(args);
    println!(
        "\n{}",
        format!(
            "Watching {} for changes (Ctrl+C to stop)...",
            watch_root.display()
        )
        .cyan()
    );

    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher = notify::recommended_watcher(move |res| {
        let _ = tx.send(res);
    })?;
    let watch_single_file = watch_root.is_file();
    let watch_dir = if watch_single_file {
        watch_root.parent().unwrap_or(Path::new(".")).to_path_buf()
    } else {
        watch_root.clone()
    };
    let watch_mode = if watch_single_file {
        RecursiveMode::NonRecursive
    } else {
        RecursiveMode::Recursive
    };
    let target_file_name = watch_root.file_name().map(std::ffi::OsStr::to_os_string);
    watcher.watch(&watch_dir, watch_mode)?;

    loop {
        let event = match rx.recv() {
            Ok(Ok(ev)) => ev,
            Ok(Err(_)) => continue,
            Err(_) => break,
        };

        let matched = if watch_single_file {
            is_relevant_change(&event)
                && event
                    .paths
                    .iter()
                    .any(|p| p.file_name() == target_file_name.as_deref())
        } else {
            is_relevant_change(&event)
        };
        if !matched {
            continue;
        }

        std::thread::sleep(Duration::from_millis(120));
        while rx.try_recv().is_ok() {}

        print!("\x1B[2J\x1B[1;1H");
        let _ = run_once(args);
        println!("\n{}", "Watching for changes (Ctrl+C to stop)...".cyan());
    }

    Ok(())
}

pub fn is_relevant_change(event: &Event) -> bool {
    let relevant_kind = matches!(
        event.kind,
        EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
    );
    if !relevant_kind {
        return false;
    }
    event.paths.iter().any(|p| {
        if p.components().any(|c| {
            matches!(
                c,
                std::path::Component::Normal(name)
                    if name == "target" || name == ".git" || name == "coverage" || name == "reports"
            )
        }) {
            return false;
        }
        matches!(
            p.extension().and_then(|e| e.to_str()),
            Some("luau" | "lua" | "json" | "rbxl" | "rbxlx" | "rbxm" | "rbxmx")
        )
    })
}

pub(crate) fn discover_spec_files(root: &Path) -> Vec<PathBuf> {
    let mut specs = Vec::new();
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
        let is_test = name.ends_with(".test.luau") || name.ends_with(".test.lua");
        if name.ends_with(".spec.luau")
            || name.ends_with(".spec.lua")
            || (is_test && std::fs::read_to_string(entry.path()).is_ok_and(|s| is_jest_test(&s)))
        {
            specs.push(entry.into_path());
        }
    }
    specs.sort();
    specs
}

/// Other test runners also use `.test` files, so only those written for Jest-Lua count.
pub(crate) fn is_jest_test(source: &str) -> bool {
    source.contains("JestGlobals")
}

fn is_cmdr_test_server_filename(name: &str) -> bool {
    name.ends_with("TestServer.luau") || name.ends_with("TestServer.lua")
}

fn make_cmdr_entry(path: &Path, root: &Path) -> CmdrTestEntry {
    let rel = relative_posix_path(path, root);
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let stem = fname
        .strip_suffix("Server.luau")
        .or_else(|| fname.strip_suffix("Server.lua"))
        .unwrap_or(fname);

    let def_path = path.parent().and_then(|dir| {
        for ext in ["luau", "lua"] {
            let candidate = dir.join(format!("{stem}.{ext}"));
            if candidate.is_file() {
                return Some(relative_posix_path(&candidate, root));
            }
        }
        None
    });

    CmdrTestEntry {
        path: rel,
        def_path,
        name: stem.to_string(),
    }
}

pub(crate) fn discover_cmdr_test_files(root: &Path) -> Vec<CmdrTestEntry> {
    let mut entries = Vec::new();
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
        if is_cmdr_test_server_filename(&name) {
            entries.push(make_cmdr_entry(entry.path(), root));
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    entries
}

fn find_project_root_for_file(file: &Path) -> PathBuf {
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

fn resolve_output_path(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

pub fn execute_init(args: &InitArgs) -> Result<()> {
    const TYPE_DEFS: &str = include_str!("../types/rbxtest.d.luau");

    let target_dir = args.path.join("tests");
    fs::create_dir_all(&target_dir)?;
    let spec_file = target_dir.join("example.spec.luau");
    if !spec_file.exists() {
        let template = r#"--!strict
describe("Roblox Sandbox Example", function()
	test("handles fake players and virtual clock", function()
		local Players = sandbox.Players
		local joinedName: string? = nil

		Players.PlayerAdded:Connect(function(player)
			joinedName = player.Name
		end)

		local player = Players:Add("Builder", 42)
		expect(joinedName).toBe("Builder")
		expect(player.UserId).toBe(42)

		local fired = false
		task.delay(30, function()
			fired = true
		end)

		sandbox.Clock:Advance(29)
		expect(fired).toBe(false)

		sandbox.Clock:Advance(1)
		expect(fired).toBe(true)
	end)
end)
"#;
        fs::write(&spec_file, template)?;
        println!("{} Created {}", "✓".green().bold(), spec_file.display());
    } else {
        println!("{} Kept existing {}", "○".yellow(), spec_file.display());
    }

    let types_dir = args.path.join("types");
    fs::create_dir_all(&types_dir)?;
    let defs_file = types_dir.join("rbxtest.d.luau");
    if !defs_file.exists() {
        fs::write(&defs_file, TYPE_DEFS)?;
        println!("{} Created {}", "✓".green().bold(), defs_file.display());
    } else {
        println!("{} Kept existing {}", "○".yellow(), defs_file.display());
    }

    let luaurc_file = args.path.join(".luaurc");
    if !luaurc_file.exists() {
        fs::write(&luaurc_file, "{\n  \"languageMode\": \"strict\"\n}\n")?;
        println!("{} Created {}", "✓".green().bold(), luaurc_file.display());
    }

    let vscode_dir = args.path.join(".vscode");
    fs::create_dir_all(&vscode_dir)?;
    let tasks_file = vscode_dir.join("tasks.json");
    if !tasks_file.exists() {
        let tasks_json = r#"{
  "version": "2.0.0",
  "tasks": [
    {
      "label": "rbxtest: Run Tests",
      "type": "shell",
      "command": "rbxtest",
      "group": {
        "kind": "test",
        "isDefault": true
      },
      "presentation": {
        "reveal": "always",
        "panel": "shared",
        "clear": true
      }
    },
    {
      "label": "rbxtest: Watch Tests",
      "type": "shell",
      "command": "rbxtest --watch",
      "group": "test",
      "presentation": {
        "reveal": "always",
        "panel": "dedicated",
        "clear": true
      }
    },
    {
      "label": "rbxtest: Run Benchmarks",
      "type": "shell",
      "command": "rbxtest bench",
      "group": "test",
      "presentation": {
        "reveal": "always",
        "panel": "shared",
        "clear": true
      }
    },
    {
      "label": "rbxtest: Interactive TUI Dashboard",
      "type": "shell",
      "command": "rbxtest ui",
      "group": "test",
      "presentation": {
        "reveal": "always",
        "panel": "dedicated",
        "clear": true
      }
    }
  ]
}
"#;
        fs::write(&tasks_file, tasks_json)?;
        println!("{} Created {}", "✓".green().bold(), tasks_file.display());
    } else {
        println!("{} Kept existing {}", "○".yellow(), tasks_file.display());
    }

    let settings_file = vscode_dir.join("settings.json");
    if !settings_file.exists() {
        let settings_json = "{\n  \"luau-lsp.types.definitionFiles\": { \"@rbxtest\": \"types/rbxtest.d.luau\" }\n}\n";
        fs::write(&settings_file, settings_json)?;
        println!("{} Created {}", "✓".green().bold(), settings_file.display());
    }

    Ok(())
}
