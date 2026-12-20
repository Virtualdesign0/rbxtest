use crate::coverage::{CoverageReport, FileCoverage};
use owo_colors::OwoColorize;

pub fn print_terminal_report(report: &CoverageReport, show_all: bool) {
    if report.files.is_empty() {
        println!("\n  {}", "No Luau module coverage data collected.".yellow());
        return;
    }

    let total_pct = report.line_percent();
    let total_covered = format!("{}/{}", report.covered_lines(), report.total_lines());
    let bar = render_bar(total_pct, 20);
    let colored_total = colorize_pct(total_pct, &format!("{total_pct:>6.2}%"), true);

    println!();
    println!(
        "  {}  {}  {}  {}",
        "Coverage".dimmed(),
        bar,
        colored_total,
        format!(
            "({} lines across {} files)",
            total_covered,
            report.files.len()
        )
        .dimmed()
    );

    let mut ordered: Vec<&FileCoverage> = report.files.values().collect();
    let truncated = !show_all && ordered.len() > 20;
    if truncated {
        ordered.sort_by(|a, b| {
            a.line_percent()
                .partial_cmp(&b.line_percent())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.total_lines().cmp(&a.total_lines()))
                .then_with(|| a.path.cmp(&b.path))
        });
    }

    let visible: Vec<&FileCoverage> = if truncated {
        ordered.iter().copied().take(12).collect()
    } else {
        ordered
    };

    let max_path = visible
        .iter()
        .map(|f| {
            crate::diagnose::sanitize_terminal_inline(&f.path)
                .chars()
                .count()
        })
        .max()
        .unwrap_or(10)
        .clamp(12, 64);

    println!();
    if truncated {
        println!(
            "  {}",
            "Lowest-coverage files (pass -v to list all files):".dimmed()
        );
    }
    println!(
        "  {:<width$} │ {:>8} │ {:>11} │ {}",
        "File".bold(),
        "% Lines".bold(),
        "Covered".bold(),
        "Uncovered Lines".bold(),
        width = max_path
    );
    println!(
        "  {}─┼─{}─┼─{}─┼─{}",
        "─".repeat(max_path),
        "─".repeat(8),
        "─".repeat(11),
        "─".repeat(24)
    );

    for file in &visible {
        let pct = file.line_percent();
        let pct_str = format!("{pct:>7.2}%");
        let covered_str = format!("{}/{}", file.covered_lines(), file.total_lines());
        let uncovered = format_uncovered(file);
        let colored_pct = colorize_pct(pct, &pct_str, false);
        let path_cell = shorten_path(&file.path, max_path);

        println!(
            "  {:<width$} │ {} │ {:>11} │ {}",
            path_cell,
            colored_pct,
            covered_str,
            uncovered.dimmed(),
            width = max_path
        );
    }

    if truncated {
        let hidden = report.files.len().saturating_sub(visible.len());
        println!(
            "  {:<width$} │ {:>8} │ {:>11} │ {}",
            format!("... {hidden} more file(s) omitted").dimmed(),
            "".dimmed(),
            "".dimmed(),
            "run with --coverage -v to show all".dimmed(),
            width = max_path
        );
    }

    println!(
        "  {}─┼─{}─┼─{}─┼─{}",
        "─".repeat(max_path),
        "─".repeat(8),
        "─".repeat(11),
        "─".repeat(24)
    );
    println!(
        "  {:<width$} │ {} │ {:>11} │",
        "All files".bold(),
        colorize_pct(total_pct, &format!("{total_pct:>7.2}%"), true),
        total_covered.bold(),
        width = max_path
    );
}

fn colorize_pct(pct: f64, label: &str, bold: bool) -> String {
    if pct >= 85.0 {
        if bold {
            label.green().bold().to_string()
        } else {
            label.green().to_string()
        }
    } else if pct >= 60.0 {
        if bold {
            label.yellow().bold().to_string()
        } else {
            label.yellow().to_string()
        }
    } else if bold {
        label.red().bold().to_string()
    } else {
        label.red().to_string()
    }
}

fn render_bar(pct: f64, width: usize) -> String {
    let filled = ((pct / 100.0) * width as f64).round() as usize;
    let filled = filled.min(width);
    let empty = width - filled;
    let full_part = "█".repeat(filled);
    let empty_part = "░".repeat(empty);
    let colored_full = if pct >= 85.0 {
        full_part.green().to_string()
    } else if pct >= 60.0 {
        full_part.yellow().to_string()
    } else {
        full_part.red().to_string()
    };
    format!("{colored_full}{}", empty_part.dimmed())
}

fn shorten_path(path: &str, max_width: usize) -> String {
    let clean = crate::diagnose::sanitize_terminal_inline(path);
    let count = clean.chars().count();
    if count <= max_width {
        clean
    } else {
        let keep = max_width.saturating_sub(1);
        let tail: String = clean.chars().skip(count - keep).collect();
        format!("…{tail}")
    }
}

fn format_uncovered(file: &FileCoverage) -> String {
    let ranges = file.uncovered_ranges();
    if ranges.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = ranges
        .into_iter()
        .take(6)
        .map(|(s, e)| {
            if s == e {
                s.to_string()
            } else {
                format!("{s}-{e}")
            }
        })
        .collect();
    parts.join(", ")
}
