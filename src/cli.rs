use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "rbxtest",
    version,
    about = "Fast headless Roblox Luau test runner with deterministic time, LCOV coverage & AI diagnostics",
    long_about = "Fast headless Roblox Luau test runner with deterministic virtual time, native LCOV coverage, and AI-ready diagnostics.\n\nExamples:\n  rbxtest                  Run all tests in the current project\n  rbxtest Shop             Run only tests matching 'Shop'\n  rbxtest -w               Watch files and rerun automatically\n  rbxtest --coverage       Run with native Luau VM line coverage\n  rbxtest --ai             Print compact Markdown report for AI assistants\n  rbxtest ui               Launch the interactive full-screen dashboard",
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    #[command(flatten)]
    pub run: RunArgs,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(about = "Run tests in the terminal (same as calling `rbxtest` directly)")]
    Run(RunArgs),
    #[command(about = "Open the interactive full-screen TUI dashboard")]
    Ui(UiArgs),
    #[command(
        about = "Run Luau microbenchmarks with ops/sec, p50/p99 latency, and GC allocation stats"
    )]
    Bench(BenchArgs),
    #[command(
        about = "Run parallel mutation testing on Luau source files to measure real test suite strength"
    )]
    Mutate(MutateArgs),
    #[command(about = "Run as a Model Context Protocol (MCP) stdio server for AI coding agents")]
    Mcp(McpArgs),
    #[command(about = "Inspect project configuration, Luau LSP types, and test discovery health")]
    Doctor(DoctorArgs),
    #[command(about = "Generate shell tab-completion scripts (zsh, bash, fish, powershell)")]
    Completions(CompletionsArgs),
    #[command(about = "Scaffold a starter test spec, Luau LSP types, and VS Code tasks")]
    Init(InitArgs),
}

#[derive(Debug, clap::Args, Clone)]
pub struct RunArgs {
    #[arg(
        value_name = "PATH_OR_FILTER",
        help = "File/folder path OR test name filter (e.g. `rbxtest Poll` or `rbxtest examples/rpg-shop`)"
    )]
    pub target: Option<String>,

    #[arg(
        short,
        long,
        help = "Path to a Rojo project file (auto-detected if omitted)"
    )]
    pub project: Option<PathBuf>,

    #[arg(
        short,
        long,
        help = "Only run tests whose file, suite, or name contains this text"
    )]
    pub filter: Option<String>,

    #[arg(
        short = 'c',
        long,
        help = "Collect native Luau VM line & function coverage"
    )]
    pub coverage: bool,

    #[arg(
        long,
        help = "Fail if total line coverage is below this percentage (e.g. 80)"
    )]
    pub min_coverage: Option<f64>,

    #[arg(long, help = "Include vendored Packages/ in coverage statistics")]
    pub include_packages: bool,

    #[arg(long, help = "Write LCOV coverage report to this file")]
    pub lcov: Option<PathBuf>,

    #[arg(long, help = "Write JUnit XML report to this file")]
    pub junit: Option<PathBuf>,

    #[arg(
        long,
        help = "Write self-contained interactive HTML report to this file"
    )]
    pub html: Option<PathBuf>,

    #[arg(long, help = "Emit GitHub Actions ::error workflow annotations")]
    pub github_annotations: bool,

    #[arg(
        short,
        long,
        help = "Watch .luau/.json files and rerun automatically on save"
    )]
    pub watch: bool,

    #[arg(short, long, help = "Number of parallel worker threads")]
    pub jobs: Option<usize>,

    #[arg(long, help = "Output full results as JSON")]
    pub json: bool,

    #[arg(
        long,
        help = "Output a compact Markdown report optimized for AI assistants"
    )]
    pub ai: bool,

    #[arg(
        short = 'F',
        long,
        help = "Collapse passing tests and show only failures"
    )]
    pub failures_only: bool,

    #[arg(long, help = "Expand Studio-only sandbox limitation details")]
    pub show_sandbox: bool,

    #[arg(
        short,
        long,
        help = "Show passing tests, Lua print() output, and full coverage tables"
    )]
    pub verbose: bool,

    #[arg(long, help = "Stop after the first failing test")]
    pub bail: bool,

    #[arg(
        long,
        value_name = "MS",
        help = "Per-test wall-clock budget that kills infinite loops (default 30000, 0 disables)"
    )]
    pub timeout: Option<u64>,

    #[arg(
        long,
        value_name = "MB",
        help = "Per-test Luau heap memory limit that stops memory bombs (default 512, 0 disables)"
    )]
    pub max_memory_mb: Option<u64>,

    #[arg(
        long,
        default_value_t = 1,
        value_name = "N",
        help = "Repeat the test suite N times to detect flaky tests"
    )]
    pub repeat: usize,

    #[arg(
        long,
        help = "Randomize spec file and test case execution order to catch hidden state coupling"
    )]
    pub shuffle: bool,

    #[arg(
        long,
        value_name = "SEED",
        help = "Deterministic RNG seed for --shuffle (printed for exact replay)"
    )]
    pub seed: Option<u64>,

    #[arg(
        short = 'u',
        long = "update",
        help = "Update stored snapshot files (.snap)"
    )]
    pub update_snapshots: bool,

    #[arg(
        long,
        help = "Dispatch Studio-only [SANDBOX] tests to Roblox Open Cloud Luau Execution v2"
    )]
    pub cloud: bool,

    #[arg(
        long,
        help = "Preview the Open Cloud v2 hybrid dispatch plan without making network requests"
    )]
    pub cloud_dry_run: bool,

    #[arg(long, help = "Roblox Universe ID for --cloud hybrid execution")]
    pub universe_id: Option<u64>,

    #[arg(long, help = "Roblox Place ID for --cloud hybrid execution")]
    pub place_id: Option<u64>,
}

impl RunArgs {
    pub fn resolve_target(&self) -> (PathBuf, Option<String>) {
        match &self.target {
            None => (PathBuf::from("."), self.filter.clone()),
            Some(raw) => {
                let candidate = PathBuf::from(raw);
                if candidate.exists()
                    || raw == "."
                    || raw == ".."
                    || raw.contains('/')
                    || raw.contains('\\')
                    || raw.ends_with(".luau")
                    || raw.ends_with(".lua")
                    || raw.ends_with(".rbxl")
                    || raw.ends_with(".rbxlx")
                    || raw.ends_with(".rbxm")
                    || raw.ends_with(".rbxmx")
                {
                    (candidate, self.filter.clone())
                } else {
                    let effective_filter = self.filter.clone().or_else(|| Some(raw.clone()));
                    (PathBuf::from("."), effective_filter)
                }
            }
        }
    }
}

#[derive(Debug, clap::Args, Clone)]
pub struct UiArgs {
    #[arg(default_value = ".", help = "Directory or spec file to watch and test")]
    pub path: PathBuf,

    #[arg(
        short,
        long,
        help = "Path to a Rojo project file (auto-detected if omitted)"
    )]
    pub project: Option<PathBuf>,

    #[arg(short, long, help = "Only run tests matching this substring")]
    pub filter: Option<String>,

    #[arg(long, help = "Include vendored Packages/ in coverage")]
    pub include_packages: bool,

    #[arg(short, long, help = "Number of parallel worker threads")]
    pub jobs: Option<usize>,

    #[arg(long, help = "Start without file watching enabled")]
    pub no_watch: bool,
}

#[derive(Debug, clap::Args, Clone)]
pub struct BenchArgs {
    #[arg(
        value_name = "PATH_OR_FILTER",
        help = "File/folder path OR benchmark name filter (e.g. `rbxtest bench Sort`)"
    )]
    pub target: Option<String>,

    #[arg(
        short,
        long,
        help = "Path to a Rojo project file (auto-detected if omitted)"
    )]
    pub project: Option<PathBuf>,

    #[arg(
        short,
        long,
        help = "Only run benchmarks whose file, suite, or name contains this text"
    )]
    pub filter: Option<String>,

    #[arg(
        long,
        default_value_t = 200,
        help = "Target sampling duration per benchmark in milliseconds"
    )]
    pub time_ms: u64,

    #[arg(
        long,
        help = "Fixed number of measured iterations per benchmark (overrides --time-ms)"
    )]
    pub iterations: Option<usize>,

    #[arg(long, help = "Save benchmark results as a JSON baseline file")]
    pub save: Option<PathBuf>,

    #[arg(
        long,
        help = "Compare results against a previously saved JSON baseline file"
    )]
    pub compare: Option<PathBuf>,

    #[arg(
        long,
        default_value_t = 15.0,
        help = "Fail if any benchmark regresses by more than this percentage vs baseline"
    )]
    pub threshold: f64,

    #[arg(long, help = "Output benchmark results as JSON")]
    pub json: bool,

    #[arg(long, help = "Write self-contained interactive HTML benchmark report")]
    pub html: Option<PathBuf>,
}

impl BenchArgs {
    pub fn resolve_target(&self) -> (PathBuf, Option<String>) {
        match &self.target {
            None => (PathBuf::from("."), self.filter.clone()),
            Some(raw) => {
                let candidate = PathBuf::from(raw);
                if candidate.exists()
                    || raw == "."
                    || raw == ".."
                    || raw.contains('/')
                    || raw.contains('\\')
                    || raw.ends_with(".luau")
                    || raw.ends_with(".lua")
                    || raw.ends_with(".rbxl")
                    || raw.ends_with(".rbxlx")
                    || raw.ends_with(".rbxm")
                    || raw.ends_with(".rbxmx")
                {
                    (candidate, self.filter.clone())
                } else {
                    let effective_filter = self.filter.clone().or_else(|| Some(raw.clone()));
                    (PathBuf::from("."), effective_filter)
                }
            }
        }
    }
}

#[derive(Debug, clap::Args, Clone)]
pub struct MutateArgs {
    #[arg(default_value = ".", help = "Project directory to mutate and test")]
    pub path: PathBuf,

    #[arg(
        short,
        long,
        help = "Path to a Rojo project file (auto-detected if omitted)"
    )]
    pub project: Option<PathBuf>,

    #[arg(
        short = 'f',
        long,
        help = "Only mutate source files whose path contains this substring"
    )]
    pub file: Option<String>,

    #[arg(long, help = "Only run tests matching this filter against mutants")]
    pub filter: Option<String>,

    #[arg(
        long,
        default_value_t = 100,
        help = "Maximum number of mutants to evaluate"
    )]
    pub max_mutants: usize,

    #[arg(
        long,
        help = "Fail if mutation score percentage is below this threshold (e.g. 75)"
    )]
    pub min_score: Option<f64>,

    #[arg(short, long, help = "Number of parallel worker threads")]
    pub jobs: Option<usize>,

    #[arg(
        long,
        value_name = "MS",
        default_value_t = 5_000,
        help = "Per-test budget for each mutant; a mutant that loops forever is killed by timeout"
    )]
    pub timeout: u64,

    #[arg(
        long,
        value_name = "MB",
        default_value_t = 256,
        help = "Per-test Luau heap limit for each mutant; memory-bomb mutants are killed cleanly"
    )]
    pub max_memory_mb: u64,

    #[arg(long, help = "Output mutation report as JSON")]
    pub json: bool,
}

#[derive(Debug, clap::Args, Clone)]
pub struct McpArgs {
    #[arg(
        default_value = ".",
        help = "Default workspace root for MCP tool calls"
    )]
    pub path: PathBuf,
}

#[derive(Debug, clap::Args, Clone)]
pub struct DoctorArgs {
    #[arg(default_value = ".", help = "Project directory to inspect")]
    pub path: PathBuf,

    #[arg(long, help = "Output health report as JSON")]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum ShellKind {
    Zsh,
    Bash,
    Fish,
    Powershell,
}

#[derive(Debug, clap::Args, Clone)]
pub struct CompletionsArgs {
    #[arg(value_enum, help = "Target shell: zsh, bash, fish, or powershell")]
    pub shell: ShellKind,
}

#[derive(Debug, clap::Args, Clone)]
pub struct InitArgs {
    #[arg(default_value = ".", help = "Target directory to initialize")]
    pub path: PathBuf,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_nonexistent_token_as_filter_and_paths_as_target() {
        let args = RunArgs {
            target: Some("ShopService".to_string()),
            project: None,
            filter: None,
            coverage: false,
            min_coverage: None,
            include_packages: false,
            lcov: None,
            junit: None,
            github_annotations: false,
            watch: false,
            jobs: None,
            json: false,
            ai: false,
            failures_only: false,
            show_sandbox: false,
            verbose: false,
            bail: false,
            timeout: None,
            max_memory_mb: None,
            repeat: 1,
            shuffle: false,
            seed: None,
            html: None,
            update_snapshots: false,
            cloud: false,
            cloud_dry_run: false,
            universe_id: None,
            place_id: None,
        };
        let (path, filter) = args.resolve_target();
        assert_eq!(path, PathBuf::from("."));
        assert_eq!(filter.as_deref(), Some("ShopService"));

        let mut file_args = args.clone();
        file_args.target = Some("tests/Shop.spec.luau".to_string());
        let (file_path, file_filter) = file_args.resolve_target();
        assert_eq!(file_path, PathBuf::from("tests/Shop.spec.luau"));
        assert_eq!(file_filter, None);
    }
}
