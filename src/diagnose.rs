use crate::reporter::{RunSummary, SpecFileResult, TestCaseResult, TestStatus};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    Assertion,
    RuntimeError,
    SandboxLimit,
    LoadError,
}

impl FailureKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Assertion => "ASSERT",
            Self::RuntimeError => "RUNTIME",
            Self::SandboxLimit => "SANDBOX",
            Self::LoadError => "LOAD",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailureDiagnostic {
    pub file: String,
    pub suite: String,
    pub test_name: String,
    pub kind: FailureKind,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code_frame: Vec<CodeFrameLine>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diff_lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    pub rerun_cmd: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeFrameLine {
    pub line: usize,
    pub text: String,
    pub highlight: bool,
}

pub fn collect_diagnostics(summary: &RunSummary, workspace_root: &Path) -> Vec<FailureDiagnostic> {
    let mut out = Vec::new();
    for file in &summary.files {
        if let Some(err) = &file.file_error {
            out.push(diagnose_file_error(file, err, workspace_root));
        }
        for case in &file.cases {
            if case.status == TestStatus::Fail {
                out.push(diagnose_case(file, case, workspace_root));
            }
        }
    }
    out
}

pub fn diagnose_case(
    file: &SpecFileResult,
    case: &TestCaseResult,
    workspace_root: &Path,
) -> FailureDiagnostic {
    let raw_err = case.error.as_deref().unwrap_or("Test failed");
    let first_line = raw_err.lines().next().unwrap_or(raw_err).trim();
    let (kind, mut hint) = classify_failure(raw_err, &case.name);
    let (diff_lines, inline_hint) = extract_diff_and_hint(raw_err);
    if hint.is_none() {
        hint = inline_hint;
    }

    let (source_file, line) = locate_failure(workspace_root, &file.path, &case.name, raw_err);
    let code_frame = match (&source_file, line) {
        (Some(sf), Some(ln)) => extract_code_frame(workspace_root, sf, ln, 2),
        _ => Vec::new(),
    };

    let suite = case.suite.join(" > ");
    let rerun_cmd = build_rerun_cmd(&file.path, &case.name);

    FailureDiagnostic {
        file: file.path.clone(),
        suite,
        test_name: case.name.clone(),
        kind,
        message: first_line.to_string(),
        source_file,
        line,
        code_frame,
        diff_lines,
        hint,
        rerun_cmd,
    }
}

pub fn extract_diff_and_hint(raw_err: &str) -> (Vec<String>, Option<String>) {
    let mut diff_lines = Vec::new();
    let mut inline_hint = None;
    let mut in_diff = false;
    let mut in_chaos_report = false;

    for line in raw_err.lines().skip(1) {
        if let Some(rest) = line.strip_prefix("Hint:") {
            inline_hint = Some(rest.trim().to_string());
            continue;
        }
        if line == "Chaos report:" {
            in_chaos_report = true;
            continue;
        }
        if in_chaos_report {
            if !line.trim().is_empty() {
                diff_lines.push(line.to_string());
            }
            continue;
        }
        if line.starts_with("- Expected")
            || line.starts_with("- Snapshot")
            || line.starts_with("+ Received")
            || line.trim_start().starts_with("Counterexample:")
            || line.trim_start().starts_with("Failure:")
        {
            in_diff = true;
            diff_lines.push(line.to_string());
            continue;
        }
        if in_diff {
            if line.starts_with("- ") || line.starts_with("+ ") || line.starts_with("  ") {
                diff_lines.push(line.to_string());
            } else {
                in_diff = false;
            }
        }
    }

    (diff_lines, inline_hint)
}

fn diagnose_file_error(
    file: &SpecFileResult,
    err: &str,
    workspace_root: &Path,
) -> FailureDiagnostic {
    let first_line = err.lines().next().unwrap_or(err).trim();
    let (source_file, line) = locate_failure(workspace_root, &file.path, "", err);
    let code_frame = match (&source_file, line) {
        (Some(sf), Some(ln)) => extract_code_frame(workspace_root, sf, ln, 2),
        _ => Vec::new(),
    };
    let (kind, hint) = if err.contains(crate::runtime::vm::TIMEOUT_MARKER) {
        (
            FailureKind::RuntimeError,
            Some("Test exceeded its wall-clock CPU budget (possible infinite loop). Fix the loop or raise the limit with --timeout <ms>.".to_string()),
        )
    } else if err.contains(crate::runtime::vm::MEMORY_LIMIT_MARKER) {
        (
            FailureKind::RuntimeError,
            Some("Test exceeded its Luau heap memory limit (possible unbounded allocation or memory leak). Fix the allocation or raise with --max-memory-mb <MB>.".to_string()),
        )
    } else if is_sandbox_limitation(err, "") {
        (
            FailureKind::SandboxLimit,
            Some("Headless sandbox does not emulate this Roblox Studio API; do not alter game code just to satisfy the mock.".to_string()),
        )
    } else {
        (
            FailureKind::LoadError,
            Some(
                "Module failed while loading or compiling before test assertions ran.".to_string(),
            ),
        )
    };

    FailureDiagnostic {
        file: file.path.clone(),
        suite: String::new(),
        test_name: "<file load>".to_string(),
        kind,
        message: first_line.to_string(),
        source_file,
        line,
        code_frame,
        diff_lines: Vec::new(),
        hint,
        rerun_cmd: format!(
            "rbxtest run {}",
            shell_quote(
                file.path
                    .split_once("::")
                    .map(|(d, _)| d)
                    .unwrap_or(&file.path)
            )
        ),
    }
}

pub fn classify_failure(err: &str, test_name: &str) -> (FailureKind, Option<String>) {
    if err.contains(crate::runtime::vm::TIMEOUT_MARKER) {
        return (
            FailureKind::RuntimeError,
            Some("Test exceeded its wall-clock CPU budget (possible infinite loop). Fix the loop or raise the limit with --timeout <ms>.".to_string()),
        );
    }

    if err.contains(crate::runtime::vm::MEMORY_LIMIT_MARKER) {
        return (
            FailureKind::RuntimeError,
            Some("Test exceeded its Luau heap memory limit (possible unbounded allocation or memory leak). Fix the allocation or raise with --max-memory-mb <MB>.".to_string()),
        );
    }

    if is_sandbox_limitation(err, test_name) {
        let hint = if err.contains("EvaluateAndRun") {
            "Test invokes Cmdr's client/server Dispatcher:EvaluateAndRun, which requires a live Cmdr session in Studio."
        } else if err.contains("missing method") || err.contains("rbxtest does not simulate") {
            "Calls a Roblox engine method not mocked in the headless sandbox yet (not necessarily a bug in game code)."
        } else if err.contains("Timed out") {
            "Test waited on an async event or client reply that never fires in headless server-only mode."
        } else if test_name.contains("PlayerGui")
            || test_name.contains("client-run")
            || err.contains("ModelStreamingMode")
            || test_name.contains("streams")
            || test_name.contains("streaming")
        {
            "Depends on live Roblox Studio client rendering, StreamingEnabled, or client-side replication."
        } else {
            "Depends on a Roblox Studio/engine behavior that is outside headless sandbox simulation."
        };
        return (FailureKind::SandboxLimit, Some(hint.to_string()));
    }

    if err.contains("attempt to ")
        || err.contains("invalid argument")
        || err.contains("stack traceback")
        || err.contains("syntax error")
        || err.contains("rbxtest/runtime.luau")
    {
        return (
            FailureKind::RuntimeError,
            Some("Uncaught Luau runtime error — inspect the highlighted line and nil/type assumptions.".to_string()),
        );
    }

    (FailureKind::Assertion, None)
}

fn is_sandbox_limitation(err: &str, test_name: &str) -> bool {
    let lower_err = err.to_ascii_lowercase();
    if lower_err.contains(crate::runtime::vm::TIMEOUT_MARKER)
        || lower_err.contains(crate::runtime::vm::MEMORY_LIMIT_MARKER)
    {
        return false;
    }
    let lower_name = test_name.to_ascii_lowercase();
    lower_err.contains("attempt to call missing method")
        || lower_err.contains("rbxtest does not simulate")
        || lower_err.contains("evaluateandrun")
        || lower_err.contains("timed out after")
        || lower_err.contains("modelstreamingmode")
        || lower_err.contains("no mock response registered")
        || lower_name.contains("streams to clients")
        || lower_name.contains("never streams out")
        || lower_name.contains("client-run script")
        || lower_name.contains("developer memory tags")
}

fn is_luau_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("luau" | "lua")
    )
}

fn is_bidi_override(ch: char) -> bool {
    matches!(ch, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

pub fn strip_terminal_escapes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | 'X' | '^' | '_') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\x07' || next == '\u{009C}' {
                            break;
                        }
                        if next == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
        } else if c == '\u{009B}' {
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else if matches!(
            c,
            '\u{0090}' | '\u{0098}' | '\u{009D}' | '\u{009E}' | '\u{009F}'
        ) {
            while let Some(next) = chars.next() {
                if next == '\x07' || next == '\u{009C}' {
                    break;
                }
                if next == '\x1b' && chars.peek() == Some(&'\\') {
                    chars.next();
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn sanitize_terminal_inline(raw: &str) -> String {
    let stripped = strip_terminal_escapes(raw);
    let mut out = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        if matches!(ch, '\t' | '\n' | '\r') {
            out.push(' ');
        } else if !ch.is_control() && !is_bidi_override(ch) {
            out.push(ch);
        }
    }
    out
}

pub fn sanitize_terminal_multiline(raw: &str) -> String {
    let stripped = strip_terminal_escapes(raw);
    let mut out = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        if ch == '\t' {
            out.push_str("  ");
        } else if ch == '\n' {
            out.push('\n');
        } else if !ch.is_control() && !is_bidi_override(ch) {
            out.push(ch);
        }
    }
    out
}

fn locate_failure(
    workspace_root: &Path,
    spec_path: &str,
    test_name: &str,
    err: &str,
) -> (Option<String>, Option<usize>) {
    let spec_dom_prefix = spec_path.split_once("::").map(|(d, _)| d);
    for line in err.lines() {
        if let Some((path_part, line_no)) = parse_lua_file_line(line) {
            if path_part.starts_with("rbxtest/") {
                continue;
            }
            if let Some(dom_prefix) = spec_dom_prefix
                && let Some((err_dom, _)) = path_part.split_once("::")
                && err_dom == dom_prefix
            {
                return (Some(path_part), Some(line_no));
            }
            let normalized = normalize_rel_path(workspace_root, &path_part);
            if let Ok(safe) =
                crate::project::confine_existing_path(workspace_root, Path::new(&normalized))
                && safe.is_file()
                && is_luau_file(&safe)
            {
                return (
                    Some(crate::project::relative_posix_path(&safe, workspace_root)),
                    Some(line_no),
                );
            }
        }
    }

    if spec_dom_prefix.is_some() {
        return (Some(spec_path.to_string()), None);
    }

    if !test_name.is_empty()
        && let Ok(safe_spec) =
            crate::project::confine_existing_path(workspace_root, Path::new(spec_path))
        && safe_spec.is_file()
        && fs::metadata(&safe_spec)
            .map(|m| m.len() <= 16 * 1024 * 1024)
            .unwrap_or(false)
        && let Ok(content) = fs::read_to_string(&safe_spec)
    {
        let quoted_double = format!("\"{test_name}\"");
        let quoted_single = format!("'{test_name}'");
        for (idx, text) in content.lines().enumerate() {
            if text.contains(&quoted_double) || text.contains(&quoted_single) {
                return (Some(spec_path.to_string()), Some(idx + 1));
            }
        }
        let prefix: String = test_name.chars().take(28).collect();
        if prefix.len() >= 8 {
            for (idx, text) in content.lines().enumerate() {
                if text.contains(&prefix) {
                    return (Some(spec_path.to_string()), Some(idx + 1));
                }
            }
        }
    }

    (Some(spec_path.to_string()), None)
}

pub fn parse_lua_file_line(line: &str) -> Option<(String, usize)> {
    let trimmed = line.trim().trim_start_matches('@');
    let bytes = trimmed.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b':' {
            let after = &trimmed[i + 1..];
            let digits_end = after.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits_end > 0 {
                let before = trimmed[..i].trim();
                let next_ch = after.as_bytes().get(digits_end).copied();
                let valid_delim = matches!(next_ch, Some(b':' | b' ') | None);
                if valid_delim
                    && (before.ends_with(".luau")
                        || before.ends_with(".lua")
                        || before.contains(".rbxl::")
                        || before.contains(".rbxlx::")
                        || before.contains(".rbxm::")
                        || before.contains(".rbxmx::"))
                    && let Ok(ln) = after[..digits_end].parse::<usize>()
                {
                    let clean = before
                        .rsplit_once("error: ")
                        .map(|(_, r)| r)
                        .unwrap_or(before)
                        .trim();
                    return Some((clean.to_string(), ln));
                }
            }
        }
    }
    None
}

fn normalize_rel_path(workspace_root: &Path, candidate: &str) -> String {
    let root_raw = workspace_root.to_string_lossy().replace('\\', "/");
    let clean_raw = candidate.replace('\\', "/");
    let root_str = crate::project::strip_windows_verbatim(&root_raw).trim_end_matches('/');
    let clean = crate::project::strip_windows_verbatim(&clean_raw);
    if let Some(stripped) = clean.strip_prefix(root_str)
        && stripped.starts_with('/')
    {
        return stripped.trim_start_matches('/').to_string();
    }
    clean.to_string()
}

pub fn extract_code_frame(
    workspace_root: &Path,
    rel_path: &str,
    target_line: usize,
    context_lines: usize,
) -> Vec<CodeFrameLine> {
    let Ok(safe) = crate::project::confine_existing_path(workspace_root, Path::new(rel_path))
    else {
        return Vec::new();
    };
    if !safe.is_file()
        || !fs::metadata(&safe)
            .map(|m| m.len() <= 16 * 1024 * 1024)
            .unwrap_or(false)
    {
        return Vec::new();
    }
    let Ok(content) = fs::read_to_string(&safe) else {
        return Vec::new();
    };
    let all: Vec<&str> = content.lines().collect();
    if target_line == 0 || target_line > all.len() {
        return Vec::new();
    }
    let start = target_line.saturating_sub(context_lines).max(1);
    let end = (target_line + context_lines).min(all.len());
    let expanded: Vec<String> = (start..=end)
        .map(|ln| sanitize_code_line(all[ln - 1]))
        .collect();
    let min_indent = expanded
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.bytes().take_while(|&b| b == b' ').count())
        .min()
        .unwrap_or(0);

    let mut frame = Vec::with_capacity(expanded.len());
    for (offset, text) in expanded.into_iter().enumerate() {
        let ln = start + offset;
        let dedented = if text.len() >= min_indent && text.trim().is_empty() {
            String::new()
        } else if text.len() >= min_indent {
            text[min_indent..].to_string()
        } else {
            text
        };
        frame.push(CodeFrameLine {
            line: ln,
            text: dedented,
            highlight: ln == target_line,
        });
    }
    frame
}

fn sanitize_code_line(raw: &str) -> String {
    let stripped = strip_terminal_escapes(raw);
    let mut out = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        if ch == '\t' {
            out.push_str("  ");
        } else if !ch.is_control() && !is_bidi_override(ch) {
            out.push(ch);
        }
    }
    out
}

pub fn format_ai_report(summary: &RunSummary, workspace_root: &Path) -> String {
    let diags = collect_diagnostics(summary, workspace_root);
    let mut out = String::new();

    let total_files = summary.files.len();
    let passed_files = summary.files.iter().filter(|f| f.is_ok()).count();
    let failed_files = total_files - passed_files;

    let _ = writeln!(out, "# rbxtest AI Diagnostic Report");
    let _ = writeln!(
        out,
        "Status: {} | Files: {passed_files}/{total_files} passed ({failed_files} failed) | Steps: {} passed, {} failed, {} skipped | Duration: {:.1} ms",
        if summary.failed == 0 { "PASS" } else { "FAIL" },
        summary.passed,
        summary.failed,
        summary.skipped,
        summary.total_duration_ms
    );

    if let Some(cov) = &summary.coverage {
        let _ = writeln!(
            out,
            "Coverage: {:.2}% ({}/{} executable lines across {} modules)",
            cov.line_percent(),
            cov.covered_lines(),
            cov.total_lines(),
            cov.files.len()
        );
    }

    if diags.is_empty() {
        let _ = writeln!(out, "\nAll tests passed with 0 failures.");
        return out;
    }

    let real_failures: Vec<&FailureDiagnostic> = diags
        .iter()
        .filter(|d| d.kind != FailureKind::SandboxLimit)
        .collect();
    let sandbox_limits: Vec<&FailureDiagnostic> = diags
        .iter()
        .filter(|d| d.kind == FailureKind::SandboxLimit)
        .collect();

    let _ = writeln!(
        out,
        "Breakdown: {} actionable failure(s) (ASSERT/RUNTIME/LOAD), {} headless sandbox limitation(s) (SANDBOX)\n",
        real_failures.len(),
        sandbox_limits.len()
    );

    if !real_failures.is_empty() {
        let _ = writeln!(out, "## Actionable Failures ({})", real_failures.len());
        for (idx, d) in real_failures.iter().enumerate() {
            write_diag_markdown(&mut out, idx + 1, d);
        }
    }

    if !sandbox_limits.is_empty() {
        let _ = writeln!(
            out,
            "## Headless Sandbox Limitations ({}) — likely Studio-only, verify before editing game code",
            sandbox_limits.len()
        );
        for (idx, d) in sandbox_limits.iter().enumerate() {
            write_diag_markdown(&mut out, idx + 1, d);
        }
    }

    out
}

pub fn format_single_ai_prompt(d: &FailureDiagnostic) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Fix this failing Roblox Luau test reported by rbxtest:\n"
    );
    write_diag_markdown(&mut out, 1, d);
    out
}

fn write_diag_markdown(out: &mut String, idx: usize, d: &FailureDiagnostic) {
    let loc = match (&d.source_file, d.line) {
        (Some(sf), Some(ln)) => format!("{sf}:{ln}"),
        (Some(sf), None) => sf.clone(),
        _ => d.file.clone(),
    };
    let title = if d.suite.is_empty() {
        d.test_name.clone()
    } else {
        format!("{} > {}", d.suite, d.test_name)
    };
    let _ = writeln!(out, "### {idx}. [{}] {title}", d.kind.badge());
    let _ = writeln!(out, "- Location: `{loc}`");
    let _ = writeln!(out, "- Error: `{}`", d.message);
    if let Some(hint) = &d.hint {
        let _ = writeln!(out, "- Note: {hint}");
    }
    let _ = writeln!(out, "- Rerun: `{}`", d.rerun_cmd);
    if !d.code_frame.is_empty() {
        let _ = writeln!(out, "```luau");
        for fl in &d.code_frame {
            let marker = if fl.highlight { ">" } else { " " };
            let _ = writeln!(out, "{marker} {:>4} | {}", fl.line, fl.text);
        }
        let _ = writeln!(out, "```");
    }
    if !d.diff_lines.is_empty() {
        let _ = writeln!(out, "```diff");
        for dl in &d.diff_lines {
            let _ = writeln!(out, "{dl}");
        }
        let _ = writeln!(out, "```");
    }
    let _ = writeln!(out);
}

fn build_rerun_cmd(file_path: &str, test_name: &str) -> String {
    let target = file_path
        .split_once("::")
        .map(|(dom_file, _)| dom_file)
        .unwrap_or(file_path);
    if file_path.ends_with("TestServer.luau")
        || file_path.ends_with("TestServer.lua")
        || file_path.ends_with("TestServer")
    {
        format!("rbxtest run {}", shell_quote(target))
    } else {
        format!(
            "rbxtest run {} --filter {}",
            shell_quote(target),
            shell_quote(test_name)
        )
    }
}

pub fn shell_quote(s: &str) -> String {
    let clean = sanitize_terminal_inline(s);
    if !clean.is_empty()
        && clean.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '+' | '@' | '=')
        })
    {
        clean
    } else {
        format!("'{}'", clean.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_assertion_runtime_and_sandbox_errors() {
        assert_eq!(
            classify_failure("Expected 10, received 20", "adds coins").0,
            FailureKind::Assertion
        );
        assert_eq!(
            classify_failure("attempt to index nil with 'Coins'", "loads player").0,
            FailureKind::RuntimeError
        );
        assert_eq!(
            classify_failure(
                "attempt to index nil with 'EvaluateAndRun'",
                "finished without an error"
            )
            .0,
            FailureKind::SandboxLimit
        );
        assert_eq!(
            classify_failure(
                "attempt to call missing method 'GetScale' of table",
                "scales character"
            )
            .0,
            FailureKind::SandboxLimit
        );
    }

    #[test]
    fn extracts_diff_lines_and_inline_hints() {
        let raw = "Snapshot mismatch (Shop 1)\n- Snapshot\n+ Received\n  {\n-   Coins = 100,\n+   Coins = 250,\n  }\nHint: run `rbxtest -u` to update snapshots";
        let (diff, hint) = extract_diff_and_hint(raw);
        assert_eq!(diff.len(), 6);
        assert_eq!(diff[0], "- Snapshot");
        assert_eq!(diff[4], "+   Coins = 250,");
        assert_eq!(
            hint.as_deref(),
            Some("run `rbxtest -u` to update snapshots")
        );
    }

    #[test]
    fn keeps_every_line_of_a_chaos_report() {
        let raw = "Server A overwrote a save it never saw\nChaos report:\n  Key: Data/1\n\nTimeline (1 of 20 steps left):\n     2.0s  Server A  starts\nHint: add seed = 6";
        let (lines, hint) = extract_diff_and_hint(raw);
        assert_eq!(
            lines,
            [
                "  Key: Data/1",
                "Timeline (1 of 20 steps left):",
                "     2.0s  Server A  starts"
            ]
        );
        assert_eq!(hint.as_deref(), Some("add seed = 6"));
    }

    #[test]
    fn strips_tabs_and_control_characters_from_code_lines() {
        assert_eq!(sanitize_code_line("\t\tlocal x = 1\r"), "    local x = 1");
    }

    #[test]
    fn quotes_paths_with_spaces_for_rerun_commands() {
        assert_eq!(shell_quote("tests/shop.spec.luau"), "tests/shop.spec.luau");
        assert_eq!(
            shell_quote("tests/my shop.spec.luau"),
            "'tests/my shop.spec.luau'"
        );
        assert_eq!(shell_quote("$(id)"), "'$(id)'");
        assert_eq!(shell_quote("`whoami`"), "'`whoami`'");
        assert_eq!(shell_quote("a;b"), "'a;b'");
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
        assert_eq!(shell_quote("a\nb"), "'a b'");
    }
}
