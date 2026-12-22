use super::json;
use crate::coverage::{CoverageReport, FileCoverage};
use crate::project::{VirtualNode, load_project_tree, relative_posix_path};
use crate::reflection::{self, Member};
use crate::reporter::{SpecFileResult, TestCaseResult, TestStatus};
use mlua::chunk::{ChunkMode, Compiler};
use mlua::{ErrorContext, Function, Lua, LuaSerdeExt, RegistryKey, Table, Value};
use owo_colors::OwoColorize;
use std::cell::RefCell;
use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

const LUAU_SIGNAL: &str = include_str!("../../luau/signal.luau");
const LUAU_DATATYPES: &str = include_str!("../../luau/datatypes.luau");
const LUAU_INSTANCE: &str = include_str!("../../luau/instance.luau");
const LUAU_SERVICES: &str = include_str!("../../luau/services.luau");
const LUAU_CLOUD: &str = include_str!("../../luau/cloud.luau");
const LUAU_LIMITS: &str = include_str!("../../luau/limits.luau");
const LUAU_CHAOS: &str = include_str!("../../luau/chaos.luau");
const LUAU_JEST: &str = include_str!("../../luau/jest.luau");
const LUAU_CLASSES: &str = include_str!("../../luau/classes.luau");
const LUAU_QUERY: &str = include_str!("../../luau/query.luau");
const LUAU_TEST_API: &str = include_str!("../../luau/test_api.luau");
const LUAU_RUNTIME: &str = include_str!("../../luau/runtime.luau");

static GUID_COUNTER: AtomicU64 = AtomicU64::new(1);

pub const DEFAULT_TEST_TIMEOUT_MS: u64 = 30_000;
const INTERRUPT_CHECK_EVERY: u32 = 1_024;
pub const TIMEOUT_MARKER: &str = "rbxtest: execution timed out";

pub const DEFAULT_MAX_MEMORY_MB: u64 = 512;
pub const MEMORY_LIMIT_MARKER: &str = "rbxtest: memory limit exceeded";
const MAX_MODULE_FILE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;

fn is_luau_extension(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("luau" | "lua")
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VmLimits {
    pub timeout_ms: u64,
    pub max_memory_mb: u64,
    /// Raise the errors Roblox raises for unknown classes, members and enum items.
    pub strict_instances: bool,
}

impl Default for VmLimits {
    fn default() -> Self {
        Self {
            timeout_ms: DEFAULT_TEST_TIMEOUT_MS,
            max_memory_mb: DEFAULT_MAX_MEMORY_MB,
            strict_instances: true,
        }
    }
}

impl VmLimits {
    pub fn from_sources(
        cli_timeout_ms: Option<u64>,
        config_timeout_ms: Option<u64>,
        cli_max_memory_mb: Option<u64>,
        config_max_memory_mb: Option<u64>,
    ) -> Self {
        Self {
            timeout_ms: cli_timeout_ms
                .or(config_timeout_ms)
                .unwrap_or(DEFAULT_TEST_TIMEOUT_MS),
            max_memory_mb: cli_max_memory_mb
                .or(config_max_memory_mb)
                .unwrap_or(DEFAULT_MAX_MEMORY_MB),
            ..Self::default()
        }
    }

    pub fn with_strict_instances(self, strict: Option<bool>) -> Self {
        Self {
            strict_instances: strict.unwrap_or(true),
            ..self
        }
    }

    pub fn max_memory_bytes(self) -> usize {
        usize::try_from(self.max_memory_mb.saturating_mul(1024 * 1024)).unwrap_or(usize::MAX)
    }
}

struct DeadlineGuard {
    deadline_nanos: AtomicU64,
    armed_ms: AtomicU64,
    mem_limit_bytes: AtomicU64,
    ticks: AtomicU32,
    expired: AtomicBool,
}

fn format_memory_limit_error(limit_bytes: usize, detail: &str) -> String {
    let mb = limit_bytes / (1024 * 1024);
    format!(
        "{MEMORY_LIMIT_MARKER} ({mb} MB limit; raise with --max-memory-mb <MB> or 0 to disable): {detail}"
    )
}

fn install_deadline_guard(lua: &Lua, started: Instant) -> Arc<DeadlineGuard> {
    let guard = Arc::new(DeadlineGuard {
        deadline_nanos: AtomicU64::new(0),
        armed_ms: AtomicU64::new(0),
        mem_limit_bytes: AtomicU64::new(0),
        ticks: AtomicU32::new(0),
        expired: AtomicBool::new(false),
    });
    let interrupt_guard = Arc::clone(&guard);
    lua.set_interrupt(move |lua_state| {
        let expired = interrupt_guard.expired.load(Ordering::Relaxed);
        if !expired {
            let tick = interrupt_guard.ticks.fetch_add(1, Ordering::Relaxed);
            if !tick.is_multiple_of(INTERRUPT_CHECK_EVERY) {
                return Ok(mlua::VmState::Continue);
            }
        }
        let mem_limit = interrupt_guard.mem_limit_bytes.load(Ordering::Relaxed);
        if mem_limit > 0 {
            let limit_usize = usize::try_from(mem_limit).unwrap_or(usize::MAX);
            if lua_state.used_memory() > limit_usize {
                interrupt_guard.expired.store(true, Ordering::Relaxed);
                return Err(mlua::Error::MemoryError(format_memory_limit_error(
                    limit_usize,
                    "heap allocation limit reached",
                )));
            }
        }
        let deadline = interrupt_guard.deadline_nanos.load(Ordering::Relaxed);
        if deadline == 0 {
            return Ok(mlua::VmState::Continue);
        }
        if !expired {
            let now = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
            if now < deadline {
                return Ok(mlua::VmState::Continue);
            }
            interrupt_guard.expired.store(true, Ordering::Relaxed);
        }
        let ms = interrupt_guard.armed_ms.load(Ordering::Relaxed);
        Err(mlua::Error::RuntimeError(format!(
            "{TIMEOUT_MARKER} after {ms}ms (possible infinite loop; raise it with --timeout <ms> or 0 to disable)"
        )))
    });
    guard
}

fn arm_deadline(guard: &DeadlineGuard, started: Instant, ms: u64) {
    guard.expired.store(false, Ordering::Relaxed);
    if ms == 0 {
        guard.deadline_nanos.store(0, Ordering::Relaxed);
        return;
    }
    let now = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
    let budget = ms.saturating_mul(1_000_000);
    guard.armed_ms.store(ms, Ordering::Relaxed);
    guard
        .deadline_nanos
        .store(now.saturating_add(budget).max(1), Ordering::Relaxed);
}

pub struct SpecExecution {
    pub result: SpecFileResult,
    pub coverage: CoverageReport,
}

#[allow(clippy::too_many_arguments)]
pub fn execute_spec_file_with_overrides(
    workspace_root: &Path,
    spec_path: &Path,
    spec_rel_path: &str,
    default_project: Option<&VirtualNode>,
    luaurc_aliases: &BTreeMap<String, String>,
    coverage_excludes: &[String],
    filter: Option<&str>,
    coverage_enabled: bool,
    bail: bool,
    quiet_print: bool,
    update_snapshots: bool,
    source_overrides: Option<&BTreeMap<String, String>>,
) -> SpecExecution {
    execute_spec_file_full(
        workspace_root,
        spec_path,
        spec_rel_path,
        default_project,
        luaurc_aliases,
        coverage_excludes,
        filter,
        coverage_enabled,
        bail,
        quiet_print,
        update_snapshots,
        source_overrides,
        None,
        VmLimits::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn execute_spec_source_full(
    workspace_root: &Path,
    spec_rel_path: &str,
    spec_source: &str,
    default_project: Option<&VirtualNode>,
    luaurc_aliases: &BTreeMap<String, String>,
    coverage_excludes: &[String],
    filter: Option<&str>,
    coverage_enabled: bool,
    bail: bool,
    quiet_print: bool,
    update_snapshots: bool,
    source_overrides: Option<&BTreeMap<String, String>>,
    shuffle_seed: Option<u32>,
    limits: VmLimits,
) -> SpecExecution {
    let started = Instant::now();
    match run_in_isolated_vm(
        workspace_root,
        spec_rel_path,
        spec_source,
        default_project,
        luaurc_aliases,
        coverage_excludes,
        filter,
        coverage_enabled,
        bail,
        quiet_print,
        update_snapshots,
        source_overrides,
        shuffle_seed,
        limits,
        started,
    ) {
        Ok(exec) => exec,
        Err(err) => {
            let err_text = match err {
                mlua::Error::MemoryError(detail) => {
                    format_memory_limit_error(limits.max_memory_bytes(), &detail)
                }
                other => other.to_string(),
            };
            SpecExecution {
                result: SpecFileResult {
                    path: spec_rel_path.to_string(),
                    duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                    cases: Vec::new(),
                    file_error: Some(err_text),
                },
                coverage: CoverageReport::default(),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn execute_spec_file_full(
    workspace_root: &Path,
    spec_path: &Path,
    spec_rel_path: &str,
    default_project: Option<&VirtualNode>,
    luaurc_aliases: &BTreeMap<String, String>,
    coverage_excludes: &[String],
    filter: Option<&str>,
    coverage_enabled: bool,
    bail: bool,
    quiet_print: bool,
    update_snapshots: bool,
    source_overrides: Option<&BTreeMap<String, String>>,
    shuffle_seed: Option<u32>,
    limits: VmLimits,
) -> SpecExecution {
    let started = Instant::now();
    let spec_source = match fs::read_to_string(spec_path) {
        Ok(s) => s,
        Err(err) => {
            return SpecExecution {
                result: SpecFileResult {
                    path: spec_rel_path.to_string(),
                    duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                    cases: Vec::new(),
                    file_error: Some(format!("Failed to read spec file: {err}")),
                },
                coverage: CoverageReport::default(),
            };
        }
    };

    execute_spec_source_full(
        workspace_root,
        spec_rel_path,
        &spec_source,
        default_project,
        luaurc_aliases,
        coverage_excludes,
        filter,
        coverage_enabled,
        bail,
        quiet_print,
        update_snapshots,
        source_overrides,
        shuffle_seed,
        limits,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn execute_spec_file(
    workspace_root: &Path,
    spec_path: &Path,
    spec_rel_path: &str,
    default_project: Option<&VirtualNode>,
    luaurc_aliases: &BTreeMap<String, String>,
    coverage_excludes: &[String],
    filter: Option<&str>,
    coverage_enabled: bool,
    bail: bool,
    quiet_print: bool,
    update_snapshots: bool,
) -> SpecExecution {
    execute_spec_file_with_overrides(
        workspace_root,
        spec_path,
        spec_rel_path,
        default_project,
        luaurc_aliases,
        coverage_excludes,
        filter,
        coverage_enabled,
        bail,
        quiet_print,
        update_snapshots,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_in_isolated_vm(
    workspace_root: &Path,
    spec_rel_path: &str,
    spec_source: &str,
    default_project: Option<&VirtualNode>,
    luaurc_aliases: &BTreeMap<String, String>,
    coverage_excludes: &[String],
    filter: Option<&str>,
    coverage_enabled: bool,
    bail: bool,
    quiet_print: bool,
    update_snapshots: bool,
    source_overrides: Option<&BTreeMap<String, String>>,
    shuffle_seed: Option<u32>,
    limits: VmLimits,
    started: Instant,
) -> mlua::Result<SpecExecution> {
    let lua = Lua::new();
    lua.sandbox(true)?;
    let tracked_chunks: Rc<RefCell<Vec<(String, RegistryKey)>>> = Rc::new(RefCell::new(Vec::new()));

    let host = build_host_bridge(
        &lua,
        workspace_root.to_path_buf(),
        coverage_enabled,
        started,
        Rc::clone(&tracked_chunks),
        source_overrides.cloned(),
        limits,
    )?;

    let embedded = load_embedded_modules(&lua)?;

    let default_tree_val = match default_project {
        Some(node) => lua.to_value(node)?,
        None => Value::Nil,
    };

    let runtime_fn: Function = lua
        .load(LUAU_RUNTIME)
        .set_name("@rbxtest/runtime.luau")
        .into_function()
        .context("Failed to compile embedded runtime.luau")?;

    let aliases_val = lua.to_value(luaurc_aliases)?;

    let controller: Table = runtime_fn
        .call((
            host,
            embedded,
            default_tree_val,
            workspace_root.to_string_lossy().to_string(),
            aliases_val,
            quiet_print,
        ))
        .context("Runtime boot failed")?;

    let run_spec: Function = controller
        .get("runSpec")
        .context("Runtime controller missing runSpec")?;

    let is_ci = std::env::var("CI").is_ok();
    let raw_report: Table = run_spec
        .call((
            spec_rel_path.to_string(),
            spec_source.to_string(),
            filter.map(|s| s.to_string()),
            bail,
            update_snapshots,
            is_ci,
            shuffle_seed.map(|s| s as f64),
        ))
        .context("Spec execution error")?;

    let file_error: Option<String> = raw_report.get("fileError")?;
    let cases_table: Table = raw_report.get("cases")?;
    let cases = parse_cases_table(cases_table)?;

    let coverage = if coverage_enabled {
        collect_vm_coverage(&lua, &tracked_chunks, coverage_excludes)
    } else {
        CoverageReport::default()
    };

    Ok(SpecExecution {
        result: SpecFileResult {
            path: spec_rel_path.to_string(),
            duration_ms: started.elapsed().as_secs_f64() * 1000.0,
            cases,
            file_error,
        },
        coverage,
    })
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CmdrTestEntry {
    pub path: String,
    #[serde(rename = "defPath")]
    pub def_path: Option<String>,
    pub name: String,
}

pub struct BatchExecution {
    pub results: Vec<SpecFileResult>,
    pub coverage: CoverageReport,
}

#[allow(clippy::too_many_arguments)]
pub fn execute_cmdr_batch(
    workspace_root: &Path,
    entries: &[CmdrTestEntry],
    default_project: Option<&VirtualNode>,
    bootstrap_path: Option<&str>,
    luaurc_aliases: &BTreeMap<String, String>,
    coverage_excludes: &[String],
    filter: Option<&str>,
    coverage_enabled: bool,
    bail: bool,
    quiet_print: bool,
    show_progress: bool,
) -> BatchExecution {
    execute_cmdr_batch_with_seed(
        workspace_root,
        entries,
        default_project,
        bootstrap_path,
        luaurc_aliases,
        coverage_excludes,
        filter,
        coverage_enabled,
        bail,
        quiet_print,
        show_progress,
        None,
        VmLimits::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn execute_cmdr_batch_with_seed(
    workspace_root: &Path,
    entries: &[CmdrTestEntry],
    default_project: Option<&VirtualNode>,
    bootstrap_path: Option<&str>,
    luaurc_aliases: &BTreeMap<String, String>,
    coverage_excludes: &[String],
    filter: Option<&str>,
    coverage_enabled: bool,
    bail: bool,
    quiet_print: bool,
    show_progress: bool,
    shuffle_seed: Option<u32>,
    limits: VmLimits,
) -> BatchExecution {
    let started = Instant::now();
    let outcome = run_cmdr_in_vm(
        workspace_root,
        entries,
        default_project,
        bootstrap_path,
        luaurc_aliases,
        coverage_excludes,
        filter,
        coverage_enabled,
        bail,
        quiet_print,
        show_progress,
        shuffle_seed,
        limits,
        started,
    );
    if show_progress {
        clear_progress_line();
    }
    match outcome {
        Ok(exec) => exec,
        Err(err) => BatchExecution {
            results: vec![SpecFileResult {
                path: "CmdrTests".to_string(),
                duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                cases: Vec::new(),
                file_error: Some(err.to_string()),
            }],
            coverage: CoverageReport::default(),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn run_cmdr_in_vm(
    workspace_root: &Path,
    entries: &[CmdrTestEntry],
    default_project: Option<&VirtualNode>,
    bootstrap_path: Option<&str>,
    luaurc_aliases: &BTreeMap<String, String>,
    coverage_excludes: &[String],
    filter: Option<&str>,
    coverage_enabled: bool,
    bail: bool,
    quiet_print: bool,
    show_progress: bool,
    shuffle_seed: Option<u32>,
    limits: VmLimits,
    started: Instant,
) -> mlua::Result<BatchExecution> {
    if show_progress {
        write_progress_line(
            0,
            entries.len(),
            &format!("booting sandbox ({} suites)...", entries.len()),
            0,
            0,
            0,
        );
    }
    let lua = Lua::new();
    lua.sandbox(true)?;
    let tracked_chunks: Rc<RefCell<Vec<(String, RegistryKey)>>> = Rc::new(RefCell::new(Vec::new()));

    let host = build_host_bridge(
        &lua,
        workspace_root.to_path_buf(),
        coverage_enabled,
        started,
        Rc::clone(&tracked_chunks),
        None,
        limits,
    )?;

    if show_progress {
        let tick = Rc::new(RefCell::new(0usize));
        let on_progress = lua.create_function(
            move |_, (done, total, label, passed, failed): (usize, usize, String, usize, usize)| {
                let mut t = tick.borrow_mut();
                *t = t.wrapping_add(1);
                write_progress_line(done, total, &label, passed, failed, *t);
                Ok(())
            },
        )?;
        host.set("onProgress", on_progress)?;
    }

    let embedded = load_embedded_modules(&lua)?;

    let default_tree_val = match default_project {
        Some(node) => lua.to_value(node)?,
        None => Value::Nil,
    };

    let runtime_fn: Function = lua
        .load(LUAU_RUNTIME)
        .set_name("@rbxtest/runtime.luau")
        .into_function()
        .context("Failed to compile embedded runtime.luau")?;

    let aliases_val = lua.to_value(luaurc_aliases)?;

    let controller: Table = runtime_fn
        .call((
            host,
            embedded,
            default_tree_val,
            workspace_root.to_string_lossy().to_string(),
            aliases_val,
            quiet_print,
        ))
        .context("Runtime boot failed")?;

    let run_cmdr: Function = controller
        .get("runCmdrBatch")
        .context("Runtime controller missing runCmdrBatch")?;

    let entries_val = lua.to_value(entries)?;
    let raw_files: Table = run_cmdr
        .call((
            entries_val,
            bootstrap_path.map(|s| s.to_string()),
            filter.map(|s| s.to_string()),
            bail,
            shuffle_seed.map(|s| s as f64),
        ))
        .context("Cmdr batch execution error")?;

    let mut results = Vec::new();
    for file_tbl in raw_files.sequence_values::<Table>() {
        let file_tbl = file_tbl?;
        let path: String = file_tbl.get("path")?;
        let duration_ms: f64 = file_tbl.get("durationMs").unwrap_or(0.0);
        let file_error: Option<String> = file_tbl.get("fileError")?;
        let cases_tbl: Table = file_tbl.get("cases")?;
        let cases = parse_cases_table(cases_tbl)?;
        results.push(SpecFileResult {
            path,
            duration_ms,
            cases,
            file_error,
        });
    }

    let coverage = if coverage_enabled {
        collect_vm_coverage(&lua, &tracked_chunks, coverage_excludes)
    } else {
        CoverageReport::default()
    };

    Ok(BatchExecution { results, coverage })
}

fn parse_cases_table(cases_table: Table) -> mlua::Result<Vec<TestCaseResult>> {
    let mut cases = Vec::new();
    for entry in cases_table.sequence_values::<Table>() {
        let entry = entry?;
        let suite_tbl: Table = entry.get("suite")?;
        let mut suite = Vec::new();
        for s in suite_tbl.sequence_values::<String>() {
            suite.push(s?);
        }
        let name: String = entry.get("name")?;
        let status_str: String = entry.get("status")?;
        let status = match status_str.as_str() {
            "pass" => TestStatus::Pass,
            "skip" => TestStatus::Skip,
            _ => TestStatus::Fail,
        };
        let duration_ms: f64 = entry.get("durationMs").unwrap_or(0.0);
        let error: Option<String> = entry.get("error")?;
        cases.push(TestCaseResult {
            suite,
            name,
            status,
            duration_ms,
            error,
        });
    }
    Ok(cases)
}

fn collect_vm_coverage(
    lua: &Lua,
    tracked_chunks: &Rc<RefCell<Vec<(String, RegistryKey)>>>,
    coverage_excludes: &[String],
) -> CoverageReport {
    let mut coverage = CoverageReport::default();
    let chunks = tracked_chunks.borrow();
    for (source_path, key) in chunks.iter() {
        if is_excluded_path(source_path, coverage_excludes) {
            continue;
        }
        if let Ok(func) = lua.registry_value::<Function>(key) {
            let mut file_cov = FileCoverage::new(source_path.clone());
            func.coverage(|info| {
                let mut fn_max_hits: u64 = 0;
                for (line_idx, &hit_val) in info.hits.iter().enumerate() {
                    if line_idx == 0 || hit_val < 0 {
                        continue;
                    }
                    let hits = hit_val as u64;
                    if hits > fn_max_hits {
                        fn_max_hits = hits;
                    }
                    file_cov.record_line(line_idx, hits);
                }
                if info.depth > 0 && info.line_defined > 0 {
                    let fn_name = info
                        .function
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| format!("anonymous@{}", info.line_defined));
                    let def_line = info.line_defined as usize;
                    let def_hits = info
                        .hits
                        .get(def_line)
                        .copied()
                        .filter(|&h| h >= 0)
                        .map(|h| h as u64)
                        .unwrap_or(fn_max_hits);
                    file_cov.record_function(def_line, fn_name, def_hits.max(fn_max_hits));
                }
            });
            if !file_cov.lines.is_empty() {
                coverage.merge_file(file_cov);
            }
        }
    }
    coverage
}

fn load_embedded_modules(lua: &Lua) -> mlua::Result<Table> {
    let embedded = lua.create_table()?;
    for (name, source) in [
        ("signal", LUAU_SIGNAL),
        ("datatypes", LUAU_DATATYPES),
        ("instance", LUAU_INSTANCE),
        ("services", LUAU_SERVICES),
        ("cloud", LUAU_CLOUD),
        ("limits", LUAU_LIMITS),
        ("chaos", LUAU_CHAOS),
        ("jest", LUAU_JEST),
        ("query", LUAU_QUERY),
        ("classes", LUAU_CLASSES),
        ("test_api", LUAU_TEST_API),
    ] {
        embedded.set(name, load_internal_module(lua, name, source)?)?;
    }
    Ok(embedded)
}

fn load_internal_module(lua: &Lua, name: &str, source: &str) -> mlua::Result<Function> {
    // Every spec file gets its own VM, so compile these large files only once per run.
    static COMPILED: Mutex<BTreeMap<String, Arc<Vec<u8>>>> = Mutex::new(BTreeMap::new());
    let mut compiled = COMPILED.lock().unwrap_or_else(PoisonError::into_inner);
    let bytecode = match compiled.get(name) {
        Some(bytecode) => Arc::clone(bytecode),
        None => {
            let bytecode = Arc::new(Compiler::new().compile(source)?);
            compiled.insert(name.to_owned(), Arc::clone(&bytecode));
            bytecode
        }
    };
    drop(compiled);
    lua.load(bytecode.as_slice())
        .set_name(format!("@rbxtest/{name}.luau"))
        .set_mode(ChunkMode::Binary)
        .into_function()
        .with_context(|_| format!("Failed to compile embedded {name}.luau"))
}

struct CachedChunk {
    source: String,
    bytecode: Rc<Vec<u8>>,
}

fn build_host_bridge(
    lua: &Lua,
    workspace_root: PathBuf,
    coverage_enabled: bool,
    started: Instant,
    tracked_chunks: Rc<RefCell<Vec<(String, RegistryKey)>>>,
    source_overrides: Option<BTreeMap<String, String>>,
    limits: VmLimits,
) -> mlua::Result<Table> {
    let host = lua.create_table()?;

    let compile_chunks = Rc::clone(&tracked_chunks);
    // Sandboxes are rebuilt often (one per simulated server), their sources rarely change.
    let bytecode_cache: RefCell<HashMap<(String, u8), CachedChunk>> = RefCell::new(HashMap::new());
    let compile_module = lua.create_function(
        move |lua, (virtual_path, source, env, track_coverage): (String, String, Table, bool)| {
            let level = if coverage_enabled && track_coverage {
                1
            } else {
                0
            };
            let chunk_name = format!("@{virtual_path}");
            let cache_key = (virtual_path.clone(), level);
            let cached = bytecode_cache
                .borrow()
                .get(&cache_key)
                .filter(|chunk| chunk.source == source)
                .map(|chunk| Rc::clone(&chunk.bytecode));
            let func = if let Some(bytecode) = cached {
                lua.load(bytecode.as_slice())
                    .set_name(chunk_name)
                    .set_mode(ChunkMode::Binary)
                    .set_environment(env)
                    .into_function()?
            } else {
                let compiler = Compiler::new().set_coverage_level(level);
                let clean_source = source.strip_prefix('\u{FEFF}').unwrap_or(&source);
                // Loading from source first keeps the usual syntax error messages.
                let func = lua
                    .load(clean_source)
                    .set_name(chunk_name)
                    .set_compiler(compiler.clone())
                    .set_environment(env)
                    .into_function()?;
                let bytecode = Rc::new(compiler.compile(clean_source)?);
                bytecode_cache
                    .borrow_mut()
                    .insert(cache_key, CachedChunk { source, bytecode });
                func
            };
            if coverage_enabled && track_coverage {
                let key = lua.create_registry_value(func.clone())?;
                compile_chunks.borrow_mut().push((virtual_path, key));
            }
            Ok(func)
        },
    )?;
    host.set("compileModule", compile_module)?;

    let project_root = workspace_root.clone();
    let load_project = lua.create_function(move |lua, rel_path: String| {
        let candidate = PathBuf::from(&rel_path);
        let full = if candidate.is_absolute() {
            candidate
        } else {
            project_root.join(candidate)
        };
        let safe = crate::project::confine_existing_path(&project_root, &full)
            .map_err(|e| mlua::Error::external(format!("{e:#}")))?;
        let tree = load_project_tree(&safe, &project_root)
            .map_err(|e| mlua::Error::external(format!("{e:#}")))?;
        lua.to_value(&tree)
    })?;
    host.set("loadProject", load_project)?;

    let resolve_root = workspace_root.clone();
    let resolve_file = lua.create_function(move |_, rel_path: String| {
        let candidates = [
            rel_path.clone(),
            format!("{rel_path}.luau"),
            format!("{rel_path}.lua"),
            format!("{rel_path}/init.luau"),
            format!("{rel_path}/init.lua"),
        ];
        for cand in candidates {
            let p = PathBuf::from(&cand);
            let full = if p.is_absolute() {
                p
            } else {
                resolve_root.join(&p)
            };
            if let Ok(safe) = crate::project::confine_existing_path(&resolve_root, &full)
                && safe.is_file()
                && is_luau_extension(&safe)
            {
                return Ok(Some(relative_posix_path(&safe, &resolve_root)));
            }
        }
        Ok(None)
    })?;
    host.set("resolveFile", resolve_file)?;

    let read_root = workspace_root.clone();
    let read_overrides = source_overrides;
    let read_file = lua.create_function(move |_, rel_path: String| {
        if let Some(overrides) = &read_overrides {
            let norm = rel_path.replace('\\', "/");
            if let Some(patched) = overrides.get(&norm) {
                return Ok(patched.clone());
            }
        }
        let candidate = PathBuf::from(&rel_path);
        let full = if candidate.is_absolute() {
            candidate
        } else {
            read_root.join(candidate)
        };
        let safe = crate::project::confine_existing_path(&read_root, &full)
            .map_err(|e| mlua::Error::external(format!("{e:#}")))?;
        if !safe.is_file() || !is_luau_extension(&safe) {
            return Err(mlua::Error::external(format!(
                "Refused to read non-Luau file: {}",
                rel_path
            )));
        }
        let meta = fs::metadata(&safe)
            .map_err(|e| mlua::Error::external(format!("Cannot stat {}: {e}", safe.display())))?;
        if meta.len() > MAX_MODULE_FILE_BYTES {
            return Err(mlua::Error::external(format!(
                "Module exceeds {} byte limit: {}",
                MAX_MODULE_FILE_BYTES, rel_path
            )));
        }
        fs::read_to_string(&safe)
            .map(|s| s.strip_prefix('\u{FEFF}').unwrap_or(&s).to_string())
            .map_err(|e| mlua::Error::external(format!("Cannot read {}: {e}", safe.display())))
    })?;
    host.set("readFile", read_file)?;

    let snap_read_root = workspace_root.clone();
    let read_snapshot = lua.create_function(move |_, spec_rel: String| {
        let snap_path = snapshot_file_for(&snap_read_root, &spec_rel)
            .map_err(|e| mlua::Error::external(format!("{e:#}")))?;
        let Ok(meta) = fs::metadata(&snap_path) else {
            return Ok(None);
        };
        if !meta.is_file() || meta.len() > MAX_SNAPSHOT_BYTES as u64 {
            return Ok(None);
        }
        match fs::read_to_string(&snap_path) {
            Ok(content) => Ok(Some(content)),
            Err(_) => Ok(None),
        }
    })?;
    host.set("readSnapshot", read_snapshot)?;

    let snap_write_root = workspace_root;
    let write_snapshot = lua.create_function(move |_, (spec_rel, content): (String, String)| {
        if content.len() > MAX_SNAPSHOT_BYTES {
            return Err(mlua::Error::external(format!(
                "Snapshot exceeds {} byte limit",
                MAX_SNAPSHOT_BYTES
            )));
        }
        let snap_path = snapshot_file_for(&snap_write_root, &spec_rel)
            .map_err(|e| mlua::Error::external(format!("{e:#}")))?;
        if let Some(parent) = snap_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                mlua::Error::external(format!(
                    "Cannot create snapshot dir {}: {e}",
                    parent.display()
                ))
            })?;
        }
        let final_snap = crate::project::confine_new_path(&snap_write_root, &snap_path)
            .map_err(|e| mlua::Error::external(format!("{e:#}")))?;
        fs::write(&final_snap, content).map_err(|e| {
            mlua::Error::external(format!(
                "Cannot write snapshot {}: {e}",
                final_snap.display()
            ))
        })?;
        Ok(())
    })?;
    host.set("writeSnapshot", write_snapshot)?;

    host.set("jsonEncode", lua.create_function(json::encode)?)?;
    host.set("jsonDecode", lua.create_function(json::decode)?)?;

    let class_info = lua.create_function(|lua, name: String| {
        let Some(ancestors) = reflection::ancestors(&name) else {
            return Ok(None);
        };
        let info = lua.create_table()?;
        info.set("ancestors", ancestors)?;
        info.set("isService", reflection::is_service(&name))?;
        info.set("isAbstract", reflection::is_abstract(&name))?;
        Ok(Some(info))
    })?;
    host.set("classInfo", class_info)?;
    host.set("strictInstances", limits.strict_instances)?;
    host.set("robloxVersion", reflection::roblox_version())?;

    // Returns the kind of the member, then the type and the default value of a property. For an old
    // name of a property the kind is "Alias", followed by the name of today.
    let class_member = lua.create_function(|lua, (class_name, name): (String, String)| {
        Ok(match reflection::member(&class_name, &name) {
            Some(Member::Property { type_name, default }) => (
                Some("Property"),
                Some(type_name),
                default.map(|value| lua.to_value(&value)).transpose()?,
            ),
            Some(Member::Alias(name)) => (Some("Alias"), Some(name.to_string()), None),
            Some(Member::Other(kind)) => (Some(kind.name()), None, None),
            None => (None, None, None),
        })
    })?;
    host.set("classMember", class_member)?;

    let enum_items = lua.create_function(|_, name: String| {
        Ok(reflection::enum_items(&name)
            .map(|items| items.into_iter().unzip::<_, _, Vec<_>, Vec<_>>())
            .map_or((None, None, None), |(names, values)| {
                let old_names: BTreeMap<_, _> =
                    reflection::old_enum_names(&name).into_iter().collect();
                (Some(names), Some(values), Some(old_names))
            }))
    })?;
    host.set("enumItems", enum_items)?;

    let enum_names = lua.create_function(|_, ()| Ok(reflection::enum_names()))?;
    host.set("enumNames", enum_names)?;

    // `Vector3` is Luau's vector type, and only the host can give a built-in type a metatable.
    let set_vector_metatable = lua.create_function(|lua, metatable: Table| {
        lua.set_type_metatable::<mlua::Vector>(Some(metatable));
        Ok(())
    })?;
    host.set("setVectorMetatable", set_vector_metatable)?;

    let split_graphemes = lua.create_function(|_, text: String| {
        Ok(text
            .grapheme_indices(true)
            .map(|(start, cluster)| start + cluster.len())
            .collect::<Vec<_>>())
    })?;
    host.set("graphemeEnds", split_graphemes)?;
    let nfc = lua.create_function(|_, text: String| Ok(text.nfc().collect::<String>()))?;
    host.set("nfcNormalize", nfc)?;
    let nfd = lua.create_function(|_, text: String| Ok(text.nfd().collect::<String>()))?;
    host.set("nfdNormalize", nfd)?;

    let brick_color = lua.create_function(|_, key: Value| {
        let color = match &key {
            Value::String(name) => reflection::brick_color_by_name(&name.to_str()?),
            Value::Integer(number) => u16::try_from(*number)
                .ok()
                .and_then(reflection::brick_color_by_number),
            Value::Number(number) => reflection::brick_color_by_number(*number as u16),
            Value::Table(rgb) => Some(reflection::nearest_brick_color(
                rgb.get(1)?,
                rgb.get(2)?,
                rgb.get(3)?,
            )),
            _ => None,
        };
        Ok(color.map_or((None, None, None), |color| {
            (Some(color.name), Some(color.number), Some(color.rgb))
        }))
    })?;
    host.set("brickColor", brick_color)?;

    let gen_guid = lua.create_function(|_, wrap_braces: Option<bool>| {
        let guid = generate_uuid_v4();
        if wrap_braces.unwrap_or(true) {
            Ok(format!("{{{guid}}}"))
        } else {
            Ok(guid)
        }
    })?;
    host.set("generateGuid", gen_guid)?;

    let now_seconds = lua.create_function(move |_, ()| Ok(started.elapsed().as_secs_f64()))?;
    host.set("nowSeconds", now_seconds)?;

    let now_nanos = lua.create_function(move |_, ()| Ok(started.elapsed().as_nanos() as f64))?;
    host.set("nowNanos", now_nanos)?;

    let mem_bytes = lua.create_function(|lua, ()| Ok(lua.used_memory() as f64))?;
    host.set("memoryBytes", mem_bytes)?;

    let gc_collect = lua.create_function(|lua, ()| {
        let _ = lua.gc_collect();
        Ok(())
    })?;
    host.set("gcCollect", gc_collect)?;

    let gc_step = lua.create_function(|lua, steps: Option<u32>| {
        let mut finished = false;
        for _ in 0..steps.unwrap_or(1).clamp(1, 64) {
            if lua.gc_step().unwrap_or(false) {
                finished = true;
                break;
            }
        }
        Ok(finished)
    })?;
    host.set("gcStep", gc_step)?;

    let guard = install_deadline_guard(lua, started);
    let run_guarded_guard = Arc::clone(&guard);
    let run_guarded =
        lua.create_function(move |lua, (func, timeout_ms): (Function, Option<f64>)| {
            let resolved = match timeout_ms {
                Some(v) if v.is_finite() && v >= 0.0 => v as u64,
                _ => limits.timeout_ms,
            };
            let mem_limit = limits.max_memory_bytes();
            let mem_limit_u64 = u64::try_from(mem_limit).unwrap_or(u64::MAX);
            arm_deadline(&run_guarded_guard, started, resolved);
            run_guarded_guard
                .mem_limit_bytes
                .store(mem_limit_u64, Ordering::Relaxed);
            if mem_limit > 0 {
                let _ = lua.set_memory_limit(mem_limit);
            }
            let outcome = func.call::<mlua::MultiValue>(());
            run_guarded_guard.deadline_nanos.store(0, Ordering::Relaxed);
            run_guarded_guard
                .mem_limit_bytes
                .store(0, Ordering::Relaxed);
            run_guarded_guard.expired.store(false, Ordering::Relaxed);
            if mem_limit > 0 {
                let _ = lua.set_memory_limit(0);
            }
            match outcome {
                Ok(values) => {
                    let mut out = mlua::MultiValue::with_capacity(values.len() + 1);
                    out.push_back(Value::Boolean(true));
                    for val in values {
                        out.push_back(val);
                    }
                    Ok(out)
                }
                Err(err) => {
                    // Test bodies run in their own thread, which turns the error into a plain message.
                    let is_oom = match &err {
                        mlua::Error::MemoryError(_) => true,
                        mlua::Error::RuntimeError(s) => {
                            s.lines().next() == Some("not enough memory")
                        }
                        _ => false,
                    };
                    if is_oom {
                        let _ = lua.gc_collect();
                    }
                    let msg = match &err {
                        mlua::Error::MemoryError(detail) => {
                            if detail.contains(MEMORY_LIMIT_MARKER) {
                                detail.clone()
                            } else {
                                format_memory_limit_error(mem_limit, detail)
                            }
                        }
                        mlua::Error::RuntimeError(s) if is_oom => {
                            format_memory_limit_error(mem_limit, s)
                        }
                        mlua::Error::RuntimeError(s) => s
                            .split_once("\nstack traceback:")
                            .map(|(head, _)| head.to_string())
                            .unwrap_or_else(|| s.clone()),
                        _ => err.to_string(),
                    };
                    let mut out = mlua::MultiValue::with_capacity(2);
                    out.push_back(Value::Boolean(false));
                    out.push_back(Value::String(lua.create_string(msg)?));
                    Ok(out)
                }
            }
        })?;
    host.set("runGuarded", run_guarded)?;
    host.set("timeoutMarker", TIMEOUT_MARKER)?;
    host.set("memoryLimitMarker", MEMORY_LIMIT_MARKER)?;

    Ok(host)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BenchCaseResult {
    pub file: String,
    pub suite: Vec<String>,
    pub name: String,
    pub iterations: usize,
    pub ops_per_sec: f64,
    pub mean_us: f64,
    pub min_us: f64,
    pub p50_us: f64,
    pub p95_us: f64,
    pub p99_us: f64,
    pub frame_budget_pct: f64,
    pub alloc_bytes_per_op: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub struct BenchFileExecution {
    pub path: String,
    pub file_error: Option<String>,
    pub benchmarks: Vec<BenchCaseResult>,
}

#[allow(clippy::too_many_arguments)]
pub fn execute_bench_source(
    workspace_root: &Path,
    bench_rel_path: &str,
    bench_source: &str,
    default_project: Option<&VirtualNode>,
    luaurc_aliases: &BTreeMap<String, String>,
    filter: Option<&str>,
    target_time_ms: u64,
    fixed_iterations: Option<usize>,
    limits: VmLimits,
) -> BenchFileExecution {
    let started = Instant::now();
    match run_bench_in_vm(
        workspace_root,
        bench_rel_path,
        bench_source,
        default_project,
        luaurc_aliases,
        filter,
        target_time_ms,
        fixed_iterations,
        limits,
        started,
    ) {
        Ok(exec) => exec,
        Err(err) => BenchFileExecution {
            path: bench_rel_path.to_string(),
            file_error: Some(err.to_string()),
            benchmarks: Vec::new(),
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn execute_bench_file(
    workspace_root: &Path,
    bench_path: &Path,
    bench_rel_path: &str,
    default_project: Option<&VirtualNode>,
    luaurc_aliases: &BTreeMap<String, String>,
    filter: Option<&str>,
    target_time_ms: u64,
    fixed_iterations: Option<usize>,
    limits: VmLimits,
) -> BenchFileExecution {
    let bench_source = match fs::read_to_string(bench_path) {
        Ok(s) => s,
        Err(err) => {
            return BenchFileExecution {
                path: bench_rel_path.to_string(),
                file_error: Some(format!("Failed to read bench file: {err}")),
                benchmarks: Vec::new(),
            };
        }
    };

    execute_bench_source(
        workspace_root,
        bench_rel_path,
        &bench_source,
        default_project,
        luaurc_aliases,
        filter,
        target_time_ms,
        fixed_iterations,
        limits,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_bench_in_vm(
    workspace_root: &Path,
    bench_rel_path: &str,
    bench_source: &str,
    default_project: Option<&VirtualNode>,
    luaurc_aliases: &BTreeMap<String, String>,
    filter: Option<&str>,
    target_time_ms: u64,
    fixed_iterations: Option<usize>,
    limits: VmLimits,
    started: Instant,
) -> mlua::Result<BenchFileExecution> {
    let lua = Lua::new();
    lua.sandbox(true)?;
    let tracked_chunks: Rc<RefCell<Vec<(String, RegistryKey)>>> = Rc::new(RefCell::new(Vec::new()));
    let host = build_host_bridge(
        &lua,
        workspace_root.to_path_buf(),
        false,
        started,
        Rc::clone(&tracked_chunks),
        None,
        limits,
    )?;

    let embedded = load_embedded_modules(&lua)?;

    let default_tree_val = match default_project {
        Some(node) => lua.to_value(node)?,
        None => Value::Nil,
    };

    let runtime_fn: Function = lua
        .load(LUAU_RUNTIME)
        .set_name("@rbxtest/runtime.luau")
        .into_function()
        .context("Failed to compile embedded runtime.luau")?;

    let aliases_val = lua.to_value(luaurc_aliases)?;

    let controller: Table = runtime_fn
        .call((
            host,
            embedded,
            default_tree_val,
            workspace_root.to_string_lossy().to_string(),
            aliases_val,
            true,
        ))
        .context("Runtime boot failed")?;

    let run_bench: Function = controller
        .get("runBench")
        .context("Runtime controller missing runBench")?;

    let raw_report: Table = run_bench
        .call((
            bench_rel_path.to_string(),
            bench_source.to_string(),
            filter.map(|s| s.to_string()),
            target_time_ms as f64,
            fixed_iterations.map(|n| n as f64),
        ))
        .context("Benchmark execution error")?;

    let file_error: Option<String> = raw_report.get("fileError")?;
    let raw_list: Table = raw_report.get("benchmarks")?;
    let mut benchmarks = Vec::new();

    for entry in raw_list.sequence_values::<Table>() {
        let entry = entry?;
        let suite_tbl: Table = entry.get("suite")?;
        let mut suite = Vec::new();
        for s in suite_tbl.sequence_values::<String>() {
            suite.push(s?);
        }
        let name: String = entry.get("name")?;
        let error: Option<String> = entry.get("error")?;
        let iterations: usize = entry.get("iterations").unwrap_or(0);
        let total_us: f64 = entry.get("totalUs").unwrap_or(0.0);
        let alloc_bytes_per_op: f64 = entry.get("allocBytesPerOp").unwrap_or(0.0);
        let samples_tbl: Table = entry.get("samplesUs")?;
        let mut samples = Vec::new();
        for v in samples_tbl.sequence_values::<f64>() {
            samples.push(v?);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let mean_us = if iterations > 0 {
            total_us / iterations as f64
        } else {
            0.0
        };
        let ops_per_sec = if mean_us > 0.0 {
            1_000_000.0 / mean_us
        } else {
            0.0
        };
        let min_us = samples.first().copied().unwrap_or(0.0);
        let p50_us = percentile(&samples, 0.50);
        let p95_us = percentile(&samples, 0.95);
        let p99_us = percentile(&samples, 0.99);
        let frame_budget_pct = (mean_us / 16_666.666_7) * 100.0;

        benchmarks.push(BenchCaseResult {
            file: bench_rel_path.to_string(),
            suite,
            name,
            iterations,
            ops_per_sec,
            mean_us,
            min_us,
            p50_us,
            p95_us,
            p99_us,
            frame_budget_pct,
            alloc_bytes_per_op,
            error,
        });
    }

    Ok(BenchFileExecution {
        path: bench_rel_path.to_string(),
        file_error,
        benchmarks,
    })
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn snapshot_file_for(workspace_root: &Path, spec_rel: &str) -> anyhow::Result<PathBuf> {
    if let Some((dom_part, inner_part)) = spec_rel.split_once("::") {
        let dom_full = crate::project::confine_new_path(workspace_root, Path::new(dom_part))?;
        let parent = dom_full.parent().unwrap_or(workspace_root);
        let safe_inner = inner_part.replace("..", "_").replace(['/', '\\', ':'], "_");
        let dom_name = dom_full
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("place");
        let snap_candidate = parent
            .join("__snapshots__")
            .join(format!("{dom_name}__{safe_inner}.snap"));
        return crate::project::confine_new_path(workspace_root, &snap_candidate);
    }
    let spec_full = crate::project::confine_new_path(workspace_root, Path::new(spec_rel))?;
    let parent = spec_full.parent().unwrap_or(workspace_root);
    let fname = spec_full
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("spec");
    let snap_candidate = parent.join("__snapshots__").join(format!("{fname}.snap"));
    crate::project::confine_new_path(workspace_root, &snap_candidate)
}

fn is_excluded_path(path: &str, excludes: &[String]) -> bool {
    excludes
        .iter()
        .any(|prefix| path.starts_with(prefix) || path.contains(&format!("/{prefix}")))
}

fn generate_uuid_v4() -> String {
    let seq = GUID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let mut h1 = RandomState::new().build_hasher();
    h1.write_u64(seq);
    h1.write_u128(nanos);
    let a = h1.finish();

    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(a.rotate_left(17) ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let b = h2.finish();

    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&a.to_le_bytes());
    bytes[8..].copy_from_slice(&b.to_le_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    format!(
        "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

pub(crate) fn write_progress_line(
    done: usize,
    total: usize,
    label: &str,
    passed: usize,
    failed: usize,
    tick: usize,
) {
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let spinner = FRAMES[tick % FRAMES.len()];
    let bar_w = 12usize;
    let filled = (done.min(total) * bar_w)
        .checked_div(total)
        .unwrap_or(0)
        .min(bar_w);
    let bar = format!(
        "{}{}",
        "█".repeat(filled).cyan(),
        "░".repeat(bar_w - filled).dimmed()
    );
    let fail_str = if failed > 0 {
        format!(" · {} {failed}", "✗".red().bold())
    } else {
        String::new()
    };
    let sanitized = crate::diagnose::sanitize_terminal_inline(label);
    let char_count = sanitized.chars().count();
    let short_label = if char_count > 36 {
        let tail: String = sanitized.chars().skip(char_count - 35).collect();
        format!("…{tail}")
    } else {
        sanitized
    };
    let mut err = io::stderr().lock();
    let _ = write!(
        err,
        "\r\x1b[2K  {} [{}] {}/{} · {} {passed}{fail_str}  {}",
        spinner.cyan().bold(),
        bar,
        done,
        total,
        "✓".green().bold(),
        short_label.dimmed()
    );
    let _ = err.flush();
}

pub(crate) fn clear_progress_line() {
    let mut err = io::stderr().lock();
    let _ = write!(err, "\r\x1b[2K");
    let _ = err.flush();
}
