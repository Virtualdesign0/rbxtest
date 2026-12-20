use crate::coverage::CoverageReport;
use anyhow::{Context, Result};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

pub fn format_lcov(report: &CoverageReport) -> String {
    let mut out = String::new();
    for file in report.files.values() {
        let _ = writeln!(out, "TN:");
        let _ = writeln!(out, "SF:{}", file.path);

        for func in file.functions.values() {
            let _ = writeln!(out, "FN:{},{}", func.line_defined, func.name);
        }
        for func in file.functions.values() {
            let _ = writeln!(out, "FNDA:{},{}", func.hits, func.name);
        }
        let fnf = file.functions.len();
        let fnh = file.functions.values().filter(|f| f.hits > 0).count();
        let _ = writeln!(out, "FNF:{fnf}");
        let _ = writeln!(out, "FNH:{fnh}");

        for (line, hits) in &file.lines {
            let _ = writeln!(out, "DA:{line},{hits}");
        }
        let _ = writeln!(out, "LF:{}", file.total_lines());
        let _ = writeln!(out, "LH:{}", file.covered_lines());
        let _ = writeln!(out, "end_of_record");
    }
    out
}

pub fn write_lcov(report: &CoverageReport, output_path: &Path) -> Result<()> {
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("Could not create directory {}", parent.display()))?;
    }
    let content = format_lcov(report);
    fs::write(output_path, content)
        .with_context(|| format!("Could not write LCOV report to {}", output_path.display()))
}
