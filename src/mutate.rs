use crate::cli::MutateArgs;
use crate::config::{RbxtestConfig, load_luaurc_aliases};
use crate::project::{
    VirtualNode, build_tree_from_roots, discover_project_file, load_project_tree,
    relative_posix_path,
};
use crate::reporter::format_duration;
use crate::runner::discover_spec_files;
use crate::runtime::vm::{
    VmLimits, clear_progress_line, execute_spec_file_full, write_progress_line,
};
use anyhow::{Context, Result};
use owo_colors::OwoColorize;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use walkdir::WalkDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MutantStatus {
    Killed,
    Survived,
    CompileError,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mutant {
    pub file: String,
    pub line: usize,
    pub original: String,
    pub replacement: String,
    pub line_preview: String,
    #[serde(skip)]
    pub patched_source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MutantOutcome {
    pub file: String,
    pub line: usize,
    pub original: String,
    pub replacement: String,
    pub line_preview: String,
    pub status: MutantStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub killed_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MutationReport {
    pub total_mutants: usize,
    pub killed: usize,
    pub survived: usize,
    pub compile_errors: usize,
    pub score_percent: f64,
    pub duration_ms: f64,
    pub outcomes: Vec<MutantOutcome>,
}

pub fn execute_mutate(args: &MutateArgs) -> Result<bool> {
    let started = Instant::now();
    let scan_root = fs::canonicalize(&args.path)
        .with_context(|| format!("Target path does not exist: {}", args.path.display()))?;

    let config = RbxtestConfig::load(&scan_root)?;
    let limits = VmLimits {
        timeout_ms: args.timeout,
        max_memory_mb: args.max_memory_mb,
        strict_instances: config.strict_instances.unwrap_or(true),
    };
    let luaurc_aliases = load_luaurc_aliases(&scan_root);
    let excludes = config.effective_coverage_excludes(false);
    let explicit_project = args.project.as_deref().or(config.project.as_deref());
    let project_file = discover_project_file(&scan_root, explicit_project);
    let mut default_tree = match &project_file {
        Some(p) => Some(load_project_tree(p, &scan_root)?),
        None => None,
    };
    if !config.roots.is_empty() {
        let roots_tree = build_tree_from_roots(&config.roots, &scan_root)?;
        match &mut default_tree {
            Some(existing) => existing.merge_from(roots_tree),
            None => default_tree = Some(roots_tree),
        }
    }

    let specs = discover_spec_files(&scan_root);
    if specs.is_empty() {
        if args.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&MutationReport {
                    total_mutants: 0,
                    killed: 0,
                    survived: 0,
                    compile_errors: 0,
                    score_percent: 100.0,
                    duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                    outcomes: Vec::new(),
                })?
            );
        } else {
            println!(
                "\n {} {}",
                "rbxtest mutate".cyan().bold(),
                format!("No *.spec.luau files found under {}", scan_root.display()).yellow()
            );
        }
        return Ok(true);
    }

    let baseline_failed = specs.iter().any(|spec| {
        let rel = relative_posix_path(spec, &scan_root);
        let exec = execute_spec_file_full(
            &scan_root,
            spec,
            &rel,
            default_tree.as_ref(),
            &luaurc_aliases,
            &excludes,
            args.filter.as_deref(),
            false,
            true,
            true,
            false,
            None,
            None,
            limits,
        );
        !exec.result.is_ok()
    });

    if baseline_failed {
        anyhow::bail!(
            "Baseline tests must pass before running mutation testing (run `rbxtest` to fix failing tests first)"
        );
    }

    let source_files = discover_mutable_sources(&scan_root, args.file.as_deref());
    let mut mutants = Vec::new();
    for src in &source_files {
        let rel = relative_posix_path(src, &scan_root);
        if let Ok(content) = fs::read_to_string(src) {
            mutants.extend(generate_mutants(&rel, &content));
        }
        if mutants.len() >= args.max_mutants {
            mutants.truncate(args.max_mutants);
            break;
        }
    }

    if mutants.is_empty() {
        let empty = MutationReport {
            total_mutants: 0,
            killed: 0,
            survived: 0,
            compile_errors: 0,
            score_percent: 100.0,
            duration_ms: started.elapsed().as_secs_f64() * 1000.0,
            outcomes: Vec::new(),
        };
        if args.json {
            println!("{}", serde_json::to_string_pretty(&empty)?);
        } else {
            println!(
                "\n {} {}",
                "rbxtest mutate".cyan().bold(),
                "No mutable Luau operators found.".yellow()
            );
        }
        return Ok(true);
    }

    let is_ci = std::env::var("CI").is_ok();
    let show_progress = std::io::stderr().is_terminal() && !args.json && !is_ci;
    let total = mutants.len();
    let done_cnt = AtomicUsize::new(0);
    let killed_cnt = AtomicUsize::new(0);
    let survived_cnt = AtomicUsize::new(0);
    let progress_lock = Mutex::new(());

    let eval_all = || -> Vec<MutantOutcome> {
        mutants
            .par_iter()
            .map(|mutant| {
                let mut overrides = BTreeMap::new();
                overrides.insert(mutant.file.clone(), mutant.patched_source.clone());

                let patched_tree = default_tree.as_ref().map(|t| {
                    let mut cloned = t.clone();
                    patch_virtual_node(&mut cloned, &mutant.file, &mutant.patched_source);
                    cloned
                });

                let mut status = MutantStatus::Survived;
                let mut killed_by = None;

                for spec in &specs {
                    let rel = relative_posix_path(spec, &scan_root);
                    let exec = execute_spec_file_full(
                        &scan_root,
                        spec,
                        &rel,
                        patched_tree.as_ref(),
                        &luaurc_aliases,
                        &excludes,
                        args.filter.as_deref(),
                        false,
                        true,
                        true,
                        false,
                        Some(&overrides),
                        None,
                        limits,
                    );
                    if !exec.result.is_ok() {
                        if is_syntax_or_compile_error(&exec.result.file_error, &exec.result.cases) {
                            status = MutantStatus::CompileError;
                        } else {
                            status = MutantStatus::Killed;
                            killed_by = Some(rel);
                        }
                        break;
                    }
                }

                if show_progress {
                    let done = done_cnt.fetch_add(1, Ordering::Relaxed) + 1;
                    let k = if status == MutantStatus::Killed {
                        killed_cnt.fetch_add(1, Ordering::Relaxed) + 1
                    } else {
                        killed_cnt.load(Ordering::Relaxed)
                    };
                    let s = if status == MutantStatus::Survived {
                        survived_cnt.fetch_add(1, Ordering::Relaxed) + 1
                    } else {
                        survived_cnt.load(Ordering::Relaxed)
                    };
                    if let Ok(_g) = progress_lock.lock() {
                        write_progress_line(
                            done,
                            total,
                            &format!("{}:{}", mutant.file, mutant.line),
                            k,
                            s,
                            done,
                        );
                    }
                }

                MutantOutcome {
                    file: mutant.file.clone(),
                    line: mutant.line,
                    original: mutant.original.clone(),
                    replacement: mutant.replacement.clone(),
                    line_preview: mutant.line_preview.clone(),
                    status,
                    killed_by,
                }
            })
            .collect()
    };

    let outcomes = if let Some(j) = args.jobs {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(j.clamp(1, 256))
            .build()
            .context("Failed to initialize worker thread pool")?;
        pool.install(eval_all)
    } else {
        eval_all()
    };

    if show_progress {
        clear_progress_line();
    }

    let killed = outcomes
        .iter()
        .filter(|o| o.status == MutantStatus::Killed)
        .count();
    let survived = outcomes
        .iter()
        .filter(|o| o.status == MutantStatus::Survived)
        .count();
    let compile_errors = outcomes
        .iter()
        .filter(|o| o.status == MutantStatus::CompileError)
        .count();
    let valid_total = killed + survived;
    let score_percent = if valid_total == 0 {
        100.0
    } else {
        (killed as f64 / valid_total as f64) * 100.0
    };

    let report = MutationReport {
        total_mutants: outcomes.len(),
        killed,
        survived,
        compile_errors,
        score_percent,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        outcomes,
    };

    let threshold_ok = args
        .min_score
        .map(|min| report.score_percent + 1e-9 >= min)
        .unwrap_or(true);

    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(threshold_ok);
    }

    println!(
        "\n {} {}",
        "rbxtest mutate".cyan().bold(),
        format!(
            "{} file(s) · {} mutant(s) evaluated",
            source_files.len(),
            valid_total
        )
        .dimmed()
    );

    let survivors: Vec<&MutantOutcome> = report
        .outcomes
        .iter()
        .filter(|o| o.status == MutantStatus::Survived)
        .collect();

    if survivors.is_empty() {
        println!(
            "\n {} {}",
            " KILLED ".on_green().black().bold(),
            "Every valid mutant was caught by your tests!"
                .green()
                .bold()
        );
    } else {
        println!(
            "\n {} {}",
            " SURVIVED ".on_yellow().black().bold(),
            format!(
                "{} mutant(s) survived — tests passed even with this logic broken:",
                survivors.len()
            )
            .yellow()
        );
        for s in survivors.iter().take(25) {
            println!(
                "   {} {}:{}  {} → {}",
                "!".yellow().bold(),
                crate::diagnose::sanitize_terminal_inline(&s.file).cyan(),
                s.line.cyan(),
                s.original.red().bold(),
                s.replacement.green().bold()
            );
            println!(
                "     {} {}",
                "│".dimmed(),
                crate::diagnose::sanitize_terminal_inline(s.line_preview.trim()).dimmed()
            );
        }
        if survivors.len() > 25 {
            println!(
                "   {}",
                format!(
                    "... {} more surviving mutant(s) (use --json to inspect all)",
                    survivors.len() - 25
                )
                .dimmed()
            );
        }
    }

    let score_label = format!("{:.1}%", report.score_percent);
    let colored_score = if report.score_percent >= 80.0 {
        score_label.green().bold().to_string()
    } else if report.score_percent >= 60.0 {
        score_label.yellow().bold().to_string()
    } else {
        score_label.red().bold().to_string()
    };

    println!();
    println!("  {}  {}", "Mutation Score".dimmed(), colored_score);
    println!(
        "  {}         {} killed · {} survived{}",
        "Mutants".dimmed(),
        report.killed.green().bold(),
        if report.survived > 0 {
            report.survived.yellow().bold().to_string()
        } else {
            "0".dimmed().to_string()
        },
        if report.compile_errors > 0 {
            format!(" · {} skipped", report.compile_errors)
                .dimmed()
                .to_string()
        } else {
            String::new()
        }
    );
    println!(
        "  {}        {}",
        "Duration".dimmed(),
        format_duration(report.duration_ms).bold()
    );

    if !threshold_ok && let Some(min) = args.min_score {
        println!(
            "\n  {} {}",
            "✗".red().bold(),
            format!(
                "Mutation score threshold failed: {:.1}% < {:.1}%",
                report.score_percent, min
            )
            .red()
            .bold()
        );
    }

    Ok(threshold_ok)
}

fn is_syntax_or_compile_error(
    file_error: &Option<String>,
    cases: &[crate::reporter::TestCaseResult],
) -> bool {
    if let Some(err) = file_error
        && (err.contains("SyntaxError")
            || err.contains("syntax error")
            || err.contains("Expected "))
    {
        return true;
    }
    cases.iter().any(|c| {
        c.error
            .as_deref()
            .map(|e| e.contains("SyntaxError") || e.contains("syntax error"))
            .unwrap_or(false)
    })
}

fn patch_virtual_node(node: &mut VirtualNode, target_rel: &str, patched: &str) {
    if node.source_path.as_deref() == Some(target_rel) {
        node.source = Some(patched.to_string());
    }
    for child in &mut node.children {
        patch_virtual_node(child, target_rel, patched);
    }
}

fn discover_mutable_sources(root: &Path, file_filter: Option<&str>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let needle = file_filter.map(|s| s.to_ascii_lowercase());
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
                    | "__snapshots__"
                    | "types"
            )
        })
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        let is_luau = name.ends_with(".luau") || name.ends_with(".lua");
        if !is_luau
            || name.ends_with(".spec.luau")
            || name.ends_with(".spec.lua")
            || name.ends_with(".test.luau")
            || name.ends_with(".test.lua")
            || name.ends_with(".bench.luau")
            || name.ends_with(".bench.lua")
            || name.ends_with(".d.luau")
            || name.ends_with("TestServer.luau")
            || name.ends_with("TestServer.lua")
        {
            continue;
        }
        if let Some(n) = &needle {
            let rel = relative_posix_path(entry.path(), root).to_ascii_lowercase();
            if !rel.contains(n) {
                continue;
            }
        }
        out.push(entry.into_path());
    }
    out.sort();
    out
}

pub fn generate_mutants(rel_path: &str, source: &str) -> Vec<Mutant> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let lines: Vec<&str> = source.lines().collect();
    let mut mutants = Vec::new();

    let mut i = 0usize;
    let mut line_no = 1usize;

    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            line_no += 1;
            i += 1;
            continue;
        }

        if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
            i += 2;
            if let Some(eq_count) = match_long_bracket(bytes, i) {
                i += 2 + eq_count;
                let (next_i, added_lines) = skip_long_bracket(bytes, i, eq_count);
                line_no += added_lines;
                i = next_i;
            } else {
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            continue;
        }

        if b == b'"' || b == b'\'' || b == b'`' {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(len);
                    continue;
                }
                if bytes[i] == b'\n' {
                    line_no += 1;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }

        if let Some(eq_count) = match_long_bracket(bytes, i) {
            i += 2 + eq_count;
            let (next_i, added_lines) = skip_long_bracket(bytes, i, eq_count);
            line_no += added_lines;
            i = next_i;
            continue;
        }

        let preview = lines
            .get(line_no.saturating_sub(1))
            .copied()
            .unwrap_or("")
            .to_string();

        if i + 1 < len {
            let two = &bytes[i..i + 2];
            let pair_repl = match two {
                b"==" => Some(("==", "~=")),
                b"~=" => Some(("~=", "==")),
                b"<=" => Some(("<=", "<")),
                b">=" => Some((">=", ">")),
                _ => None,
            };
            if let Some((orig, repl)) = pair_repl {
                mutants.push(make_mutant(
                    rel_path, line_no, source, i, 2, orig, repl, preview,
                ));
                i += 2;
                continue;
            }
        }

        if (b == b'<' || b == b'>') && i > 0 && i + 1 < len {
            let prev = bytes[i - 1];
            let next = bytes[i + 1];
            if prev == b' ' && next == b' ' {
                let (orig, repl) = if b == b'<' { ("<", "<=") } else { (">", ">=") };
                mutants.push(make_mutant(
                    rel_path, line_no, source, i, 1, orig, repl, preview,
                ));
                i += 1;
                continue;
            }
        }

        if (b == b'+' || b == b'-')
            && i > 0
            && i + 1 < len
            && bytes[i - 1] == b' '
            && bytes[i + 1] == b' '
        {
            let (orig, repl) = if b == b'+' { ("+", "-") } else { ("-", "+") };
            mutants.push(make_mutant(
                rel_path, line_no, source, i, 1, orig, repl, preview,
            ));
            i += 1;
            continue;
        }

        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let prev_is_dot = start > 0 && (bytes[start - 1] == b'.' || bytes[start - 1] == b':');
            if !prev_is_dot {
                let word = &source[start..i];
                let kw_repl = match word {
                    "and" => Some(("and", "or")),
                    "or" => Some(("or", "and")),
                    "true" => Some(("true", "false")),
                    "false" => Some(("false", "true")),
                    _ => None,
                };
                if let Some((orig, repl)) = kw_repl {
                    mutants.push(make_mutant(
                        rel_path,
                        line_no,
                        source,
                        start,
                        i - start,
                        orig,
                        repl,
                        preview,
                    ));
                }
            }
            continue;
        }

        i += 1;
    }

    mutants
}

#[allow(clippy::too_many_arguments)]
fn make_mutant(
    rel_path: &str,
    line: usize,
    source: &str,
    start: usize,
    span_len: usize,
    original: &str,
    replacement: &str,
    line_preview: String,
) -> Mutant {
    let mut patched = String::with_capacity(source.len() + 2);
    patched.push_str(&source[..start]);
    patched.push_str(replacement);
    patched.push_str(&source[start + span_len..]);
    Mutant {
        file: rel_path.to_string(),
        line,
        original: original.to_string(),
        replacement: replacement.to_string(),
        line_preview,
        patched_source: patched,
    }
}

fn match_long_bracket(bytes: &[u8], pos: usize) -> Option<usize> {
    if pos >= bytes.len() || bytes[pos] != b'[' {
        return None;
    }
    let mut k = pos + 1;
    while k < bytes.len() && bytes[k] == b'=' {
        k += 1;
    }
    if k < bytes.len() && bytes[k] == b'[' {
        Some(k - pos - 1)
    } else {
        None
    }
}

fn skip_long_bracket(bytes: &[u8], mut i: usize, eq_count: usize) -> (usize, usize) {
    let len = bytes.len();
    let mut added = 0usize;
    while i < len {
        if bytes[i] == b'\n' {
            added += 1;
            i += 1;
            continue;
        }
        if bytes[i] == b']' {
            let mut k = i + 1;
            let mut eqs = 0usize;
            while k < len && bytes[k] == b'=' && eqs < eq_count {
                k += 1;
                eqs += 1;
            }
            if eqs == eq_count && k < len && bytes[k] == b']' {
                return (k + 1, added);
            }
        }
        i += 1;
    }
    (len, added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_comments_and_strings_while_mutating_code_operators() {
        let src = r#"-- true and false == 1
local msg = "a == b and true + 1"
local function canBuy(coins: number, price: number): boolean
	if coins >= price and price > 0 then
		return true
	end
	return false
end
"#;
        let mutants = generate_mutants("src/Shop.luau", src);
        let pairs: Vec<(&str, &str, usize)> = mutants
            .iter()
            .map(|m| (m.original.as_str(), m.replacement.as_str(), m.line))
            .collect();
        assert_eq!(
            pairs,
            vec![
                (">=", ">", 4),
                ("and", "or", 4),
                (">", ">=", 4),
                ("true", "false", 5),
                ("false", "true", 7),
            ]
        );
    }
}
