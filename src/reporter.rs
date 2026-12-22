use crate::coverage::CoverageReport;
use crate::diagnose::{
    CodeFrameLine, FailureDiagnostic, FailureKind, sanitize_terminal_inline,
    sanitize_terminal_multiline,
};
use anyhow::{Context, Result};
use owo_colors::OwoColorize;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestCaseResult {
    pub suite: Vec<String>,
    pub name: String,
    pub status: TestStatus,
    pub duration_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TestStatus {
    Pass,
    Fail,
    Skip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecFileResult {
    pub path: String,
    pub duration_ms: f64,
    pub cases: Vec<TestCaseResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_error: Option<String>,
}

impl SpecFileResult {
    pub fn passed(&self) -> usize {
        self.cases
            .iter()
            .filter(|c| c.status == TestStatus::Pass)
            .count()
    }

    pub fn failed(&self) -> usize {
        let case_fails = self
            .cases
            .iter()
            .filter(|c| c.status == TestStatus::Fail)
            .count();
        if self.file_error.is_some() {
            case_fails.max(1)
        } else {
            case_fails
        }
    }

    pub fn skipped(&self) -> usize {
        self.cases
            .iter()
            .filter(|c| c.status == TestStatus::Skip)
            .count()
    }

    pub fn is_ok(&self) -> bool {
        self.file_error.is_none() && self.cases.iter().all(|c| c.status != TestStatus::Fail)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlakyCaseReport {
    pub file: String,
    pub suite: Vec<String>,
    pub name: String,
    pub passes: usize,
    pub failures: usize,
    pub runs: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlakySummary {
    pub repeats: usize,
    pub shuffled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    pub flaky_cases: Vec<FlakyCaseReport>,
    pub consistent_failures: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSummary {
    pub files: Vec<SpecFileResult>,
    pub total_duration_ms: f64,
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<FailureDiagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<CoverageReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flakiness: Option<FlakySummary>,
}

pub fn format_duration(ms: f64) -> String {
    if ms >= 1000.0 {
        format!("{:.2}s", ms / 1000.0)
    } else if ms >= 10.0 {
        format!("{:.0}ms", ms)
    } else {
        format!("{:.1}ms", ms)
    }
}

pub fn print_run_summary(
    summary: &RunSummary,
    failures_only: bool,
    show_sandbox: bool,
    verbose: bool,
) {
    let total_steps = summary.passed + summary.failed + summary.skipped;
    let collapse_passing = failures_only || (!verbose && total_steps > 50);

    let file_pass_counts: BTreeMap<&str, (usize, usize)> = summary
        .files
        .iter()
        .map(|f| (f.path.as_str(), (f.passed(), f.failed())))
        .collect();

    println!();
    if collapse_passing {
        let ok_files = summary.files.iter().filter(|f| f.is_ok()).count();
        if ok_files > 0 {
            println!(
                " {} {} {}",
                " PASS ".on_green().black().bold(),
                format!("{ok_files}/{} suites passed cleanly", summary.files.len()).green(),
                format!("({} steps)", summary.passed).dimmed()
            );
        }
    } else {
        for file in &summary.files {
            if file.cases.is_empty() && file.file_error.is_none() {
                continue;
            }
            let badge = if file.is_ok() {
                " PASS ".on_green().black().bold().to_string()
            } else {
                " FAIL ".on_red().white().bold().to_string()
            };
            println!(
                " {badge} {} {}",
                sanitize_terminal_inline(&file.path).bold(),
                format!("({})", format_duration(file.duration_ms)).dimmed()
            );

            if let Some(err) = &file.file_error {
                println!(
                    "   {} {}",
                    "✗".red().bold(),
                    sanitize_terminal_multiline(err).red()
                );
            }

            for case in &file.cases {
                let raw_name = if case.suite.is_empty() {
                    case.name.clone()
                } else {
                    format!("{} > {}", case.suite.join(" > "), case.name)
                };
                let full_name = sanitize_terminal_inline(&raw_name);
                match case.status {
                    TestStatus::Pass => {
                        println!(
                            "   {} {} {}",
                            "✓".green().bold(),
                            full_name,
                            format!("({})", format_duration(case.duration_ms)).dimmed()
                        );
                    }
                    TestStatus::Skip => {
                        println!(
                            "   {} {} {}",
                            "○".yellow(),
                            full_name.dimmed(),
                            "(skipped)".yellow()
                        );
                    }
                    TestStatus::Fail => {
                        println!(
                            "   {} {} {}",
                            "✗".red().bold(),
                            full_name.red(),
                            format!("({})", format_duration(case.duration_ms)).dimmed()
                        );
                    }
                }
            }
        }
    }

    let actionable: Vec<&FailureDiagnostic> = summary
        .diagnostics
        .iter()
        .filter(|d| d.kind != FailureKind::SandboxLimit)
        .collect();
    let sandbox: Vec<&FailureDiagnostic> = summary
        .diagnostics
        .iter()
        .filter(|d| d.kind == FailureKind::SandboxLimit)
        .collect();

    if !actionable.is_empty() {
        let mut by_file: BTreeMap<&str, Vec<&FailureDiagnostic>> = BTreeMap::new();
        for d in &actionable {
            by_file.entry(d.file.as_str()).or_default().push(d);
        }

        for (file_path, diags) in &by_file {
            let (file_passed, _) = file_pass_counts.get(file_path).copied().unwrap_or((0, 0));
            println!(
                "\n {} {} {}",
                " FAIL ".on_red().white().bold(),
                sanitize_terminal_inline(file_path).bold(),
                format!("({} failed · {} passed)", diags.len(), file_passed).dimmed()
            );

            for d in diags {
                print_diagnostic_block(d);
            }
        }
    }

    if !sandbox.is_empty() {
        if show_sandbox || verbose {
            println!(
                "\n {} {}",
                " SANDBOX ".on_yellow().black().bold(),
                format!("{} Studio-only test(s)", sandbox.len()).yellow()
            );
            for d in &sandbox {
                print_diagnostic_block(d);
            }
        } else {
            println!(
                "\n {} {}",
                " SANDBOX ".on_yellow().black().bold(),
                format!(
                    "{} Studio-only test(s) skipped (not bugs — pass --show-sandbox to expand)",
                    sandbox.len()
                )
                .yellow()
            );
            for d in &sandbox {
                let loc = sanitize_terminal_inline(&diagnostic_loc(d));
                let msg = sanitize_terminal_inline(&clean_error_message(&d.message, &loc));
                println!("   {} {}  {}", "·".yellow(), loc.cyan(), msg.dimmed());
            }
        }
    }

    if let Some(flakiness) = &summary.flakiness {
        if !flakiness.flaky_cases.is_empty() {
            println!(
                "\n {} {}",
                " FLAKY ".on_magenta().white().bold(),
                format!(
                    "{} flaky test(s) detected across {} run(s)",
                    flakiness.flaky_cases.len(),
                    flakiness.repeats
                )
                .magenta()
                .bold()
            );
            for fc in &flakiness.flaky_cases {
                let raw_label = if fc.suite.is_empty() {
                    fc.name.clone()
                } else {
                    format!("{} > {}", fc.suite.join(" > "), fc.name)
                };
                let label = sanitize_terminal_inline(&raw_label);
                println!(
                    "   {} {} ({}) — {}/{} passed, {}/{} failed",
                    "~".magenta().bold(),
                    label.bold(),
                    sanitize_terminal_inline(&fc.file).dimmed(),
                    fc.passes,
                    fc.runs,
                    fc.failures,
                    fc.runs
                );
            }
            if let Some(seed) = flakiness.seed {
                println!("   {} rbxtest --shuffle --seed {seed}", "Replay:".dimmed());
            }
        } else if flakiness.shuffled
            && let Some(seed) = flakiness.seed
        {
            println!(
                "\n  {} {}",
                "Shuffle".dimmed(),
                format!("seed {seed} (replay with --shuffle --seed {seed})").dimmed()
            );
        }
    }

    let mut actionable_by_file: BTreeMap<&str, Vec<&FailureDiagnostic>> = BTreeMap::new();
    for d in &actionable {
        actionable_by_file
            .entry(d.file.as_str())
            .or_default()
            .push(d);
    }

    if actionable_by_file.len() > 2 {
        println!(
            "\n {}",
            format!(
                "Failed Files ({} actionable — Cmd+Click to open):",
                actionable_by_file.len()
            )
            .red()
            .bold()
        );
        for diags in actionable_by_file.values() {
            let first = diags[0];
            let loc = sanitize_terminal_inline(&diagnostic_loc(first));
            let msg = truncate_one_line(
                &sanitize_terminal_inline(&clean_error_message(&first.message, &loc)),
                64,
            );
            println!(
                "   {} {} {} {}",
                "✗".red().bold(),
                loc.cyan(),
                format!("({})", diags.len()).red().bold(),
                msg.dimmed()
            );
        }
    }

    let files_passed = summary.files.iter().filter(|f| f.is_ok()).count();
    let files_failed = summary.files.len() - files_passed;

    println!();
    println!(
        "  {}  {} passed · {} failed {}",
        "Test Files".dimmed(),
        files_passed.green().bold(),
        if files_failed > 0 {
            files_failed.red().bold().to_string()
        } else {
            "0".dimmed().to_string()
        },
        format!("({} total)", summary.files.len()).dimmed()
    );

    let mut test_parts = vec![format!("{} passed", summary.passed.green().bold())];
    if !actionable.is_empty() {
        test_parts.push(format!("{} failed", actionable.len().red().bold()));
    } else if summary.failed > 0 && sandbox.is_empty() {
        test_parts.push(format!("{} failed", summary.failed.red().bold()));
    } else if actionable.is_empty() && sandbox.is_empty() {
        test_parts.push(format!("{} failed", "0".dimmed()));
    }
    if !sandbox.is_empty() {
        test_parts.push(format!("{} sandbox", sandbox.len().yellow().bold()));
    }
    if summary.skipped > 0 {
        test_parts.push(format!("{} skipped", summary.skipped.yellow()));
    }
    println!("  {}       {}", "Tests".dimmed(), test_parts.join(" · "));
    println!(
        "  {}    {}",
        "Duration".dimmed(),
        format_duration(summary.total_duration_ms).bold()
    );

    if !actionable.is_empty() {
        let example_filter = actionable
            .first()
            .and_then(|d| {
                d.file
                    .rsplit('/')
                    .next()
                    .and_then(|n| n.strip_suffix("TestServer.luau"))
                    .or_else(|| {
                        d.file
                            .rsplit('/')
                            .next()
                            .and_then(|n| n.strip_suffix(".spec.luau"))
                    })
            })
            .unwrap_or("TestName");
        println!(
            "  {}        {} {} {} {} {}",
            "Next".dimmed(),
            format!("rbxtest {example_filter}").cyan(),
            "(1 suite)".dimmed(),
            "· rbxtest --ai".cyan(),
            "(AI report)".dimmed(),
            "· rbxtest ui".cyan()
        );
    }
}

fn print_diagnostic_block(d: &FailureDiagnostic) {
    let badge = match d.kind {
        FailureKind::Assertion => "[ASSERT]".red().bold().to_string(),
        FailureKind::RuntimeError => "[RUNTIME]".magenta().bold().to_string(),
        FailureKind::LoadError => "[LOAD]".red().bold().to_string(),
        FailureKind::SandboxLimit => "[SANDBOX]".yellow().bold().to_string(),
    };
    let raw_title = if d.suite.is_empty() {
        d.test_name.clone()
    } else {
        format!("{} > {}", d.suite, d.test_name)
    };
    let title = sanitize_terminal_inline(&raw_title);
    let loc = sanitize_terminal_inline(&diagnostic_loc(d));
    let clean_msg = sanitize_terminal_inline(&clean_error_message(&d.message, &loc));

    println!("\n   {} {}  {badge}", "✗".red().bold(), title.bold());
    println!("     {} {}", "-->".cyan().bold(), loc.cyan());

    let compact_frame = compact_code_frame(&d.code_frame);
    if compact_frame.is_empty() {
        println!("     {} {}", "│".dimmed(), clean_msg.red().bold());
    } else {
        for fl in compact_frame {
            let text = sanitize_terminal_inline(&fl.text);
            if fl.highlight {
                println!(
                    "   {} {:>4} {} {}",
                    "▸".red().bold(),
                    fl.line.red().bold(),
                    "│".red().bold(),
                    text.red().bold()
                );
                println!(
                    "          {} {} {}",
                    "│".red(),
                    "^".red().bold(),
                    clean_msg.red().bold()
                );
            } else {
                println!(
                    "     {:>4} {} {}",
                    fl.line.dimmed(),
                    "│".dimmed(),
                    text.dimmed()
                );
            }
        }
    }

    if !d.diff_lines.is_empty() {
        for dl in &d.diff_lines {
            let clean_dl = sanitize_terminal_inline(dl);
            if clean_dl.starts_with("- ") {
                println!("     {}", clean_dl.green());
            } else if clean_dl.starts_with("+ ") {
                println!("     {}", clean_dl.red());
            } else if clean_dl.trim_start().starts_with("^ ") {
                println!("     {}", clean_dl.red().bold());
            } else {
                println!("     {}", clean_dl.dimmed());
            }
        }
    }

    if let Some(hint) = &d.hint {
        println!(
            "     {} {}",
            "note:".yellow().bold(),
            sanitize_terminal_inline(hint).yellow()
        );
    }
}

fn compact_code_frame(frame: &[CodeFrameLine]) -> Vec<&CodeFrameLine> {
    if frame.len() <= 3 {
        return frame.iter().collect();
    }
    if let Some(hi_idx) = frame.iter().position(|f| f.highlight) {
        let start = hi_idx.saturating_sub(1);
        let end = (hi_idx + 2).min(frame.len());
        frame[start..end].iter().collect()
    } else {
        frame.iter().take(3).collect()
    }
}

fn diagnostic_loc(d: &FailureDiagnostic) -> String {
    match (&d.source_file, d.line) {
        (Some(sf), Some(ln)) => format!("{sf}:{ln}"),
        (Some(sf), None) => sf.clone(),
        _ => d.file.clone(),
    }
}

fn clean_error_message(msg: &str, loc: &str) -> String {
    let first_line = msg.lines().next().unwrap_or(msg).trim();
    let stripped = first_line
        .strip_prefix(&format!("{loc}: "))
        .or_else(|| first_line.strip_prefix(&format!("{loc}:")))
        .unwrap_or(first_line);

    let stripped = if let Some(rest) = stripped.strip_prefix("[string \"") {
        if let Some(end_quote) = rest.find("\"]:") {
            let after = &rest[end_quote + 3..];
            if let Some(colon) = after.find(": ") {
                after[colon + 2..].trim()
            } else {
                stripped
            }
        } else {
            stripped
        }
    } else if let Some(idx) = stripped.find(".luau:") {
        let after_ext = &stripped[idx + 6..];
        if let Some(colon) = after_ext.find(": ") {
            after_ext[colon + 2..].trim()
        } else {
            stripped
        }
    } else {
        stripped
    };

    if stripped.is_empty() {
        first_line.to_string()
    } else {
        stripped.to_string()
    }
}

fn truncate_one_line(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

pub fn print_github_annotations(summary: &RunSummary) {
    for file in &summary.files {
        if let Some(err) = &file.file_error {
            println!(
                "::error file={},title=Spec Error::{}",
                escape_gha_prop(&file.path),
                escape_gha_msg(err)
            );
        }
        for case in &file.cases {
            if case.status == TestStatus::Fail {
                let title = if case.suite.is_empty() {
                    case.name.clone()
                } else {
                    format!("{} > {}", case.suite.join(" > "), case.name)
                };
                let msg = case.error.as_deref().unwrap_or("Test failed");
                println!(
                    "::error file={},title={}::{}",
                    escape_gha_prop(&file.path),
                    escape_gha_prop(&title),
                    escape_gha_msg(msg)
                );
            }
        }
    }
}

pub fn write_junit_xml(summary: &RunSummary, output_path: &Path) -> Result<()> {
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("Could not create directory {}", parent.display()))?;
    }

    let total_tests: usize = summary.passed + summary.failed + summary.skipped;
    let total_time = summary.total_duration_ms / 1000.0;
    let mut xml = String::new();
    let _ = writeln!(xml, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(
        xml,
        "<testsuites name=\"rbxtest\" tests=\"{total_tests}\" failures=\"{}\" skipped=\"{}\" time=\"{total_time:.4}\">",
        summary.failed, summary.skipped
    );

    for file in &summary.files {
        let suite_tests = file.cases.len().max(usize::from(file.file_error.is_some()));
        let suite_time = file.duration_ms / 1000.0;
        let _ = writeln!(
            xml,
            "  <testsuite name=\"{}\" tests=\"{suite_tests}\" failures=\"{}\" skipped=\"{}\" time=\"{suite_time:.4}\">",
            escape_xml(&file.path),
            file.failed(),
            file.skipped()
        );

        if let Some(err) = &file.file_error {
            let _ = writeln!(
                xml,
                "    <testcase classname=\"{}\" name=\"&lt;file load&gt;\" time=\"{suite_time:.4}\"><failure message=\"Spec error\">{}</failure></testcase>",
                escape_xml(&file.path),
                escape_xml(err)
            );
        }

        for case in &file.cases {
            let classname = if case.suite.is_empty() {
                file.path.clone()
            } else {
                case.suite.join(" > ")
            };
            let case_time = case.duration_ms / 1000.0;
            match case.status {
                TestStatus::Pass => {
                    let _ = writeln!(
                        xml,
                        "    <testcase classname=\"{}\" name=\"{}\" time=\"{case_time:.4}\"/>",
                        escape_xml(&classname),
                        escape_xml(&case.name)
                    );
                }
                TestStatus::Skip => {
                    let _ = writeln!(
                        xml,
                        "    <testcase classname=\"{}\" name=\"{}\" time=\"0\"><skipped/></testcase>",
                        escape_xml(&classname),
                        escape_xml(&case.name)
                    );
                }
                TestStatus::Fail => {
                    let msg = case.error.as_deref().unwrap_or("Test failed");
                    let _ = writeln!(
                        xml,
                        "    <testcase classname=\"{}\" name=\"{}\" time=\"{case_time:.4}\"><failure message=\"{}\">{}</failure></testcase>",
                        escape_xml(&classname),
                        escape_xml(&case.name),
                        escape_xml(msg.lines().next().unwrap_or("Test failed")),
                        escape_xml(msg)
                    );
                }
            }
        }

        let _ = writeln!(xml, "  </testsuite>");
    }

    let _ = writeln!(xml, "</testsuites>");
    fs::write(output_path, xml)
        .with_context(|| format!("Could not write JUnit XML to {}", output_path.display()))
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn escape_gha_prop(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
        .replace(':', "%3A")
        .replace(',', "%2C")
}

fn escape_gha_msg(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_human_readable_durations() {
        assert_eq!(format_duration(0.45), "0.5ms");
        assert_eq!(format_duration(282.4), "282ms");
        assert_eq!(format_duration(6123.0), "6.12s");
    }

    #[test]
    fn strips_redundant_file_prefix_from_error_message() {
        let loc = "Source/Server/PollTestServer.luau:384";
        let raw =
            "Source/Server/PollTestServer.luau:384: attempt to index nil with 'EvaluateAndRun'";
        assert_eq!(
            clean_error_message(raw, loc),
            "attempt to index nil with 'EvaluateAndRun'"
        );
    }

    #[test]
    fn escapes_xml_and_github_annotations_safely() {
        assert_eq!(escape_xml("<a&\"b'>"), "&lt;a&amp;&quot;b&apos;&gt;");
        assert_eq!(escape_gha_msg("line1\nline2%"), "line1%0Aline2%25");
    }
}
