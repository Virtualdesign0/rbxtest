pub mod lcov;
pub mod report;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FunctionCoverage {
    pub name: String,
    pub line_defined: usize,
    pub hits: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileCoverage {
    pub path: String,
    pub lines: BTreeMap<usize, u64>,
    pub functions: BTreeMap<String, FunctionCoverage>,
}

impl FileCoverage {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            lines: BTreeMap::new(),
            functions: BTreeMap::new(),
        }
    }

    pub fn record_line(&mut self, line: usize, hits: u64) {
        let entry = self.lines.entry(line).or_insert(0);
        *entry = entry.saturating_add(hits);
    }

    pub fn record_function(&mut self, line_defined: usize, name: String, hits: u64) {
        let key = format!("{line_defined:06}:{name}");
        let entry = self
            .functions
            .entry(key)
            .or_insert_with(|| FunctionCoverage {
                name,
                line_defined,
                hits: 0,
            });
        entry.hits = entry.hits.saturating_add(hits);
    }

    pub fn total_lines(&self) -> usize {
        self.lines.len()
    }

    pub fn covered_lines(&self) -> usize {
        self.lines.values().filter(|&&count| count > 0).count()
    }

    pub fn line_percent(&self) -> f64 {
        let total = self.total_lines();
        if total == 0 {
            100.0
        } else {
            (self.covered_lines() as f64 / total as f64) * 100.0
        }
    }

    pub fn uncovered_ranges(&self) -> Vec<(usize, usize)> {
        let mut ranges = Vec::new();
        let mut start: Option<usize> = None;
        let mut prev: usize = 0;

        for (&line, &hits) in &self.lines {
            if hits == 0 {
                match start {
                    None => {
                        start = Some(line);
                        prev = line;
                    }
                    Some(_) if line == prev + 1 => {
                        prev = line;
                    }
                    Some(s) => {
                        ranges.push((s, prev));
                        start = Some(line);
                        prev = line;
                    }
                }
            } else if let Some(s) = start.take() {
                ranges.push((s, prev));
            }
        }
        if let Some(s) = start {
            ranges.push((s, prev));
        }
        ranges
    }

    pub fn merge_from(&mut self, other: &FileCoverage) {
        for (&line, &hits) in &other.lines {
            self.record_line(line, hits);
        }
        for func in other.functions.values() {
            self.record_function(func.line_defined, func.name.clone(), func.hits);
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CoverageReport {
    pub files: BTreeMap<String, FileCoverage>,
}

impl CoverageReport {
    pub fn merge_file(&mut self, file: FileCoverage) {
        let entry = self
            .files
            .entry(file.path.clone())
            .or_insert_with(|| FileCoverage::new(file.path.clone()));
        entry.merge_from(&file);
    }

    pub fn merge(&mut self, other: CoverageReport) {
        for (_, file) in other.files {
            self.merge_file(file);
        }
    }

    pub fn total_lines(&self) -> usize {
        self.files.values().map(FileCoverage::total_lines).sum()
    }

    pub fn covered_lines(&self) -> usize {
        self.files.values().map(FileCoverage::covered_lines).sum()
    }

    pub fn line_percent(&self) -> f64 {
        let total = self.total_lines();
        if total == 0 {
            100.0
        } else {
            (self.covered_lines() as f64 / total as f64) * 100.0
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn merges_line_and_function_hits_across_vms() {
        let mut f1 = FileCoverage::new("src/Shop.luau".to_string());
        f1.record_line(1, 2);
        f1.record_line(2, 0);
        f1.record_line(3, 0);
        f1.record_function(1, "Buy".to_string(), 2);

        let mut f2 = FileCoverage::new("src/Shop.luau".to_string());
        f2.record_line(1, 3);
        f2.record_line(2, 1);
        f2.record_line(3, 0);
        f2.record_function(1, "Buy".to_string(), 1);

        let mut report = CoverageReport::default();
        report.merge_file(f1);
        report.merge_file(f2);

        let merged = report.files.get("src/Shop.luau").unwrap();
        assert_eq!(merged.lines.get(&1), Some(&5));
        assert_eq!(merged.lines.get(&2), Some(&1));
        assert_eq!(merged.lines.get(&3), Some(&0));
        assert_eq!(merged.covered_lines(), 2);
        assert_eq!(merged.total_lines(), 3);
        assert_eq!(merged.uncovered_ranges(), vec![(3, 3)]);
    }

    #[test]
    fn groups_contiguous_uncovered_line_ranges() {
        let mut file = FileCoverage::new("src/Math.luau".to_string());
        for ln in [1, 2, 3, 5, 6, 9] {
            file.record_line(ln, 0);
        }
        file.record_line(4, 1);
        file.record_line(7, 2);
        assert_eq!(file.uncovered_ranges(), vec![(1, 3), (5, 6), (9, 9)]);
    }

    #[test]
    fn empty_coverage_report_is_100_percent() {
        let report = CoverageReport::default();
        assert_eq!(report.total_lines(), 0);
        assert!((report.line_percent() - 100.0).abs() < f64::EPSILON);
    }
}
