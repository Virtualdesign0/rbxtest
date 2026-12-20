use crate::cli::UiArgs;
use crate::coverage::FileCoverage;
use crate::diagnose::{
    FailureDiagnostic, FailureKind, diagnose_case, format_ai_report, format_single_ai_prompt,
};
use crate::reporter::{RunSummary, SpecFileResult, TestCaseResult, TestStatus};
use crate::runner::{ExecutionOutput, is_relevant_change, run_suite};
use anyhow::{Context, Result};
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    MouseButton, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use notify::{RecursiveMode, Watcher};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Stdout, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Failures,
    Tests,
    Coverage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusPane {
    Sidebar,
    Details,
}

#[derive(Debug, Clone)]
enum TestRow {
    FileHeader { file_idx: usize },
    Case { file_idx: usize, case_idx: usize },
}

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    fn enter() -> Result<Self> {
        enable_raw_mode().context("Failed to enable terminal raw mode")?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)
            .context("Failed to enter alternate screen")?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend).context("Failed to initialize ratatui terminal")?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            self.terminal.backend_mut(),
            DisableMouseCapture,
            LeaveAlternateScreen
        );
        let _ = self.terminal.show_cursor();
    }
}

struct App {
    args: UiArgs,
    scan_root: PathBuf,
    summary: RunSummary,
    active_tab: ActiveTab,
    focus: FocusPane,
    zoom_details: bool,
    tab_bounds: [(u16, u16); 3],
    sidebar_area: Rect,
    detail_area: Rect,
    watch_enabled: bool,
    failures_only: bool,
    filter_mode: bool,
    filter_text: String,
    test_rows: Vec<TestRow>,
    test_state: ListState,
    failure_items: Vec<FailureDiagnostic>,
    failure_state: ListState,
    cov_files: Vec<FileCoverage>,
    cov_state: ListState,
    source_cache: HashMap<String, Vec<String>>,
    detail_scroll: u16,
    highlighted_line: Option<usize>,
    status_line: String,
    last_error: Option<String>,
}

impl App {
    fn new(args: UiArgs) -> Result<Self> {
        let output = execute_for_ui(&args, args.filter.as_deref())?;
        let watch_enabled = !args.no_watch;
        let filter_text = args.filter.clone().unwrap_or_default();

        let initial_tab = if output.summary.failed > 0 {
            ActiveTab::Failures
        } else {
            ActiveTab::Tests
        };

        let mut app = Self {
            args,
            scan_root: output.scan_root,
            summary: output.summary,
            active_tab: initial_tab,
            focus: FocusPane::Sidebar,
            zoom_details: false,
            tab_bounds: [(0, 0); 3],
            sidebar_area: Rect::default(),
            detail_area: Rect::default(),
            watch_enabled,
            failures_only: false,
            filter_mode: false,
            filter_text,
            test_rows: Vec::new(),
            test_state: ListState::default(),
            failure_items: Vec::new(),
            failure_state: ListState::default(),
            cov_files: Vec::new(),
            cov_state: ListState::default(),
            source_cache: HashMap::new(),
            detail_scroll: 0,
            highlighted_line: None,
            status_line: String::new(),
            last_error: None,
        };
        app.status_line = if app.summary.failed > 0 {
            format!(
                "{} failed · ↑/↓ inspect · o open in editor · c copy AI prompt ({:.1} ms)",
                app.summary.failed, app.summary.total_duration_ms
            )
        } else {
            format!(
                "All {} tests passed ({:.1} ms)",
                app.summary.passed, app.summary.total_duration_ms
            )
        };
        app.rebuild_views();
        Ok(app)
    }

    fn copy_ai_report_to_clipboard(&mut self) {
        let (text, label) = if self.active_tab == ActiveTab::Failures
            && let Some(sel) = self.failure_state.selected()
            && let Some(diag) = self.failure_items.get(sel)
        {
            (
                format_single_ai_prompt(diag),
                "Copied AI fix prompt for selected failure",
            )
        } else if self.active_tab == ActiveTab::Tests
            && let Some(sel) = self.test_state.selected()
            && let Some(TestRow::Case { file_idx, case_idx }) = self.test_rows.get(sel)
            && self.summary.files[*file_idx].cases[*case_idx].status == TestStatus::Fail
        {
            let diag = diagnose_case(
                &self.summary.files[*file_idx],
                &self.summary.files[*file_idx].cases[*case_idx],
                &self.scan_root,
            );
            (
                format_single_ai_prompt(&diag),
                "Copied AI fix prompt for selected failure",
            )
        } else {
            (
                format_ai_report(&self.summary, &self.scan_root),
                "Copied compact AI diagnostic report",
            )
        };

        match write_to_clipboard(&text) {
            Ok(()) => {
                self.status_line = format!("{label} ({} chars)", text.len());
            }
            Err(err) => {
                self.status_line = format!("Clipboard unavailable: {err}");
            }
        }
    }

    fn open_selected_in_editor(&mut self) {
        let target: Option<(String, Option<usize>)> = match self.active_tab {
            ActiveTab::Failures => self
                .failure_state
                .selected()
                .and_then(|i| self.failure_items.get(i))
                .map(|d| {
                    (
                        d.source_file.clone().unwrap_or_else(|| d.file.clone()),
                        d.line,
                    )
                }),
            ActiveTab::Tests => self
                .test_state
                .selected()
                .and_then(|i| self.test_rows.get(i))
                .map(|row| match row {
                    TestRow::FileHeader { file_idx } => {
                        (self.summary.files[*file_idx].path.clone(), Some(1))
                    }
                    TestRow::Case { file_idx, case_idx } => {
                        let diag = diagnose_case(
                            &self.summary.files[*file_idx],
                            &self.summary.files[*file_idx].cases[*case_idx],
                            &self.scan_root,
                        );
                        (diag.source_file.unwrap_or(diag.file), diag.line)
                    }
                }),
            ActiveTab::Coverage => self
                .cov_state
                .selected()
                .and_then(|i| self.cov_files.get(i))
                .map(|f| (f.path.clone(), self.highlighted_line.or(Some(1)))),
        };

        let Some((rel, line)) = target else {
            return;
        };
        let Ok(full) = crate::project::confine_existing_path(&self.scan_root, Path::new(&rel))
        else {
            self.status_line = "Refused to open path outside workspace".to_string();
            return;
        };
        let loc = match line {
            Some(ln) => format!("{}:{ln}", full.display()),
            None => full.display().to_string(),
        };

        let launched = Command::new("code")
            .args(["-g", &loc])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .or_else(|_| {
                Command::new("cursor")
                    .args(["-g", &loc])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
            });

        match launched {
            Ok(_) => {
                self.status_line = format!("Opened {rel}:{} in editor", line.unwrap_or(1));
            }
            Err(_) => {
                self.status_line = format!("Could not launch `code`/`cursor` CLI (path: {loc})");
            }
        }
    }

    fn rerun(&mut self, custom_filter: Option<&str>, reason: &str) {
        let effective_filter = custom_filter.or(if self.filter_text.is_empty() {
            None
        } else {
            Some(self.filter_text.as_str())
        });
        match execute_for_ui(&self.args, effective_filter) {
            Ok(output) => {
                self.scan_root = output.scan_root;
                self.summary = output.summary;
                self.source_cache.clear();
                self.last_error = None;
                self.status_line = format!(
                    "{reason} · {} passed, {} failed ({:.1} ms)",
                    self.summary.passed, self.summary.failed, self.summary.total_duration_ms
                );
                self.rebuild_views();
            }
            Err(err) => {
                self.last_error = Some(format!("{err:#}"));
                self.status_line = format!("{reason} failed");
            }
        }
    }

    fn rebuild_views(&mut self) {
        let prev_fail = self.failure_state.selected().unwrap_or(0);
        let prev_test = self.test_state.selected().unwrap_or(0);
        let prev_cov_path = self
            .cov_state
            .selected()
            .and_then(|i| self.cov_files.get(i))
            .map(|f| f.path.clone());

        let needle = self.filter_text.to_ascii_lowercase();

        let mut diags: Vec<FailureDiagnostic> = self
            .summary
            .diagnostics
            .iter()
            .filter(|d| {
                if needle.is_empty() {
                    return true;
                }
                let hay = format!(
                    "{} {} {} {} {}",
                    d.file,
                    d.suite,
                    d.test_name,
                    d.message,
                    d.kind.badge()
                )
                .to_ascii_lowercase();
                hay.contains(&needle)
            })
            .cloned()
            .collect();
        diags.sort_by_key(|d| match d.kind {
            FailureKind::LoadError => 0,
            FailureKind::RuntimeError => 1,
            FailureKind::Assertion => 2,
            FailureKind::SandboxLimit => 3,
        });
        self.failure_items = diags;
        if self.failure_items.is_empty() {
            self.failure_state.select(None);
        } else {
            self.failure_state
                .select(Some(prev_fail.min(self.failure_items.len() - 1)));
        }

        self.test_rows.clear();

        for (file_idx, file) in self.summary.files.iter().enumerate() {
            let matching_cases: Vec<usize> = file
                .cases
                .iter()
                .enumerate()
                .filter(|(_, c)| {
                    if self.failures_only && c.status != TestStatus::Fail {
                        return false;
                    }
                    if needle.is_empty() {
                        return true;
                    }
                    let full = format!("{} {} {}", file.path, c.suite.join(" "), c.name)
                        .to_ascii_lowercase();
                    full.contains(&needle)
                })
                .map(|(idx, _)| idx)
                .collect();

            let file_has_err = file.file_error.is_some();
            if matching_cases.is_empty() && !file_has_err {
                continue;
            }
            if self.failures_only && file.is_ok() {
                continue;
            }

            self.test_rows.push(TestRow::FileHeader { file_idx });
            for case_idx in matching_cases {
                self.test_rows.push(TestRow::Case { file_idx, case_idx });
            }
        }

        if self.test_rows.is_empty() {
            self.test_state.select(None);
        } else {
            self.test_state
                .select(Some(prev_test.min(self.test_rows.len() - 1)));
        }

        let mut cov_list: Vec<FileCoverage> = self
            .summary
            .coverage
            .as_ref()
            .map(|c| c.files.values().cloned().collect())
            .unwrap_or_default();

        if !needle.is_empty() {
            cov_list.retain(|f| f.path.to_ascii_lowercase().contains(&needle));
        }

        cov_list.sort_by(|a, b| {
            a.line_percent()
                .partial_cmp(&b.line_percent())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.path.cmp(&b.path))
        });

        self.cov_files = cov_list;

        if self.cov_files.is_empty() {
            self.cov_state.select(None);
        } else if let Some(prev_path) = prev_cov_path
            && let Some(idx) = self.cov_files.iter().position(|f| f.path == prev_path)
        {
            self.cov_state.select(Some(idx));
        } else {
            self.cov_state.select(Some(0));
        }
    }

    fn get_source_lines(&mut self, rel_path: &str) -> Vec<String> {
        if let Some(cached) = self.source_cache.get(rel_path) {
            return cached.clone();
        }
        let Ok(full) = crate::project::confine_existing_path(&self.scan_root, Path::new(rel_path))
        else {
            return Vec::new();
        };
        let lines: Vec<String> = if fs::metadata(&full)
            .map(|m| m.is_file() && m.len() <= 16 * 1024 * 1024)
            .unwrap_or(false)
        {
            fs::read_to_string(&full)
                .map(|s| s.lines().map(sanitize_code_line).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        self.source_cache
            .insert(rel_path.to_string(), lines.clone());
        lines
    }

    fn move_selection(&mut self, delta: isize) {
        if self.focus == FocusPane::Details {
            if delta > 0 {
                self.detail_scroll = self.detail_scroll.saturating_add(delta as u16);
            } else {
                self.detail_scroll = self.detail_scroll.saturating_sub((-delta) as u16);
            }
            return;
        }

        match self.active_tab {
            ActiveTab::Failures => {
                let len = self.failure_items.len();
                if len == 0 {
                    return;
                }
                let cur = self.failure_state.selected().unwrap_or(0) as isize;
                let next = (cur + delta).clamp(0, (len - 1) as isize) as usize;
                self.failure_state.select(Some(next));
                self.detail_scroll = 0;
                self.highlighted_line = None;
            }
            ActiveTab::Tests => {
                let len = self.test_rows.len();
                if len == 0 {
                    return;
                }
                let cur = self.test_state.selected().unwrap_or(0) as isize;
                let next = (cur + delta).clamp(0, (len - 1) as isize) as usize;
                self.test_state.select(Some(next));
                self.detail_scroll = 0;
                self.highlighted_line = None;
            }
            ActiveTab::Coverage => {
                let len = self.cov_files.len();
                if len == 0 {
                    return;
                }
                let cur = self.cov_state.selected().unwrap_or(0) as isize;
                let next = (cur + delta).clamp(0, (len - 1) as isize) as usize;
                self.cov_state.select(Some(next));
                self.detail_scroll = 0;
                self.highlighted_line = None;
            }
        }
    }

    fn jump_uncovered(&mut self, forward: bool) {
        if self.active_tab != ActiveTab::Coverage {
            return;
        }
        let Some(idx) = self.cov_state.selected() else {
            return;
        };
        let Some(file) = self.cov_files.get(idx) else {
            return;
        };
        let uncovered: Vec<usize> = file
            .lines
            .iter()
            .filter_map(|(&ln, &hits)| if hits == 0 { Some(ln) } else { None })
            .collect();
        let (Some(&first_uncovered), Some(&last_uncovered)) = (uncovered.first(), uncovered.last())
        else {
            self.status_line = format!("{} is 100% covered!", file.path);
            return;
        };

        let current = self.highlighted_line.unwrap_or(0);
        let target = if forward {
            uncovered
                .iter()
                .copied()
                .find(|&ln| ln > current)
                .unwrap_or(first_uncovered)
        } else {
            uncovered
                .iter()
                .rev()
                .copied()
                .find(|&ln| ln < current)
                .unwrap_or(last_uncovered)
        };

        self.highlighted_line = Some(target);
        self.detail_scroll = target.saturating_sub(5) as u16;
        self.status_line = format!("Uncovered line {target} in {}", file.path);
    }

    fn run_selected(&mut self) {
        if self.active_tab == ActiveTab::Failures {
            if let Some(sel) = self.failure_state.selected()
                && let Some(diag) = self.failure_items.get(sel).cloned()
            {
                let spec_path = self.scan_root.join(&diag.file);
                let mut single_args = self.args.clone();
                single_args.path = spec_path;
                match execute_for_ui(&single_args, None) {
                    Ok(out) => {
                        if let Some(updated) = out.summary.files.into_iter().next()
                            && let Some(slot) = self
                                .summary
                                .files
                                .iter_mut()
                                .find(|f| f.path == updated.path)
                        {
                            *slot = updated;
                            self.recalculate_totals();
                            self.summary.diagnostics = crate::diagnose::collect_diagnostics(
                                &self.summary,
                                &self.scan_root,
                            );
                            self.status_line = format!(
                                "Reran {} ({:.1} ms)",
                                diag.file, out.summary.total_duration_ms
                            );
                            self.rebuild_views();
                        }
                    }
                    Err(e) => {
                        self.last_error = Some(format!("{e:#}"));
                    }
                }
            }
            return;
        }
        if self.active_tab != ActiveTab::Tests {
            self.rerun(None, "Reran all tests");
            return;
        }
        let Some(idx) = self.test_state.selected() else {
            self.rerun(None, "Reran all tests");
            return;
        };
        let Some(row) = self.test_rows.get(idx).cloned() else {
            return;
        };
        match row {
            TestRow::FileHeader { file_idx } => {
                if let Some(file) = self.summary.files.get(file_idx) {
                    let spec_path = self.scan_root.join(&file.path);
                    let mut single_args = self.args.clone();
                    single_args.path = spec_path;
                    match execute_for_ui(&single_args, None) {
                        Ok(out) => {
                            if let Some(updated) = out.summary.files.into_iter().next() {
                                self.summary.files[file_idx] = updated;
                                self.recalculate_totals();
                                if let (Some(dst), Some(src)) =
                                    (&mut self.summary.coverage, out.summary.coverage)
                                {
                                    dst.merge(src);
                                }
                                self.status_line = format!(
                                    "Reran {} ({:.1} ms)",
                                    self.summary.files[file_idx].path,
                                    out.summary.total_duration_ms
                                );
                                self.rebuild_views();
                            }
                        }
                        Err(e) => {
                            self.last_error = Some(format!("{e:#}"));
                        }
                    }
                }
            }
            TestRow::Case { file_idx, case_idx } => {
                if let Some(file) = self.summary.files.get(file_idx)
                    && let Some(case) = file.cases.get(case_idx)
                {
                    let name = case.name.clone();
                    self.rerun(Some(&name), &format!("Ran '{name}'"));
                }
            }
        }
    }

    fn recalculate_totals(&mut self) {
        self.summary.passed = self.summary.files.iter().map(SpecFileResult::passed).sum();
        self.summary.failed = self.summary.files.iter().map(SpecFileResult::failed).sum();
        self.summary.skipped = self.summary.files.iter().map(SpecFileResult::skipped).sum();
    }
}

fn execute_for_ui(args: &UiArgs, filter: Option<&str>) -> Result<ExecutionOutput> {
    run_suite(
        &args.path,
        args.project.as_deref(),
        filter,
        true,
        args.include_packages,
        args.jobs,
        false,
        true,
        false,
        false,
    )
}

pub fn run_tui(args: &UiArgs) -> Result<bool> {
    let mut app = App::new(args.clone())?;

    let (watch_tx, watch_rx) = mpsc::channel::<notify::Result<notify::Event>>();
    let mut watcher = {
        let tx = watch_tx.clone();
        let mut w = notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        })?;
        if app.watch_enabled {
            w.watch(&app.scan_root, RecursiveMode::Recursive)?;
        }
        Some(w)
    };
    let mut watching_registered = app.watch_enabled;

    let mut guard = TerminalGuard::enter()?;

    loop {
        guard.terminal.draw(|frame| draw_ui(frame, &mut app))?;

        if app.watch_enabled {
            let mut changed = false;
            while let Ok(res) = watch_rx.try_recv() {
                if let Ok(ev) = res
                    && is_relevant_change(&ev)
                {
                    changed = true;
                }
            }
            if changed {
                std::thread::sleep(Duration::from_millis(80));
                while watch_rx.try_recv().is_ok() {}
                app.rerun(None, "Watch triggered");
                continue;
            }
        } else {
            while watch_rx.try_recv().is_ok() {}
        }

        if !event::poll(Duration::from_millis(80))? {
            continue;
        }

        let ev = event::read()?;
        if let Event::Mouse(mouse) = ev {
            handle_mouse(&mut app, mouse);
            continue;
        }
        let Event::Key(key) = ev else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            break;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('l') {
            guard.terminal.clear()?;
            continue;
        }

        if app.filter_mode {
            match key.code {
                KeyCode::Esc => {
                    app.filter_mode = false;
                    app.filter_text.clear();
                    app.rebuild_views();
                    app.status_line = "Filter cleared".to_string();
                }
                KeyCode::Enter => {
                    app.filter_mode = false;
                    app.rebuild_views();
                }
                KeyCode::Backspace => {
                    app.filter_text.pop();
                    app.rebuild_views();
                }
                KeyCode::Char(c) => {
                    app.filter_text.push(c);
                    app.rebuild_views();
                }
                _ => {}
            }
            continue;
        }

        match key.code {
            KeyCode::Char('q') => break,
            KeyCode::Char('1') => {
                app.active_tab = ActiveTab::Failures;
                app.focus = FocusPane::Sidebar;
                app.detail_scroll = 0;
            }
            KeyCode::Char('2') => {
                app.active_tab = ActiveTab::Tests;
                app.focus = FocusPane::Sidebar;
                app.detail_scroll = 0;
            }
            KeyCode::Char('3') => {
                app.active_tab = ActiveTab::Coverage;
                app.focus = FocusPane::Sidebar;
                app.detail_scroll = 0;
            }
            KeyCode::Tab => {
                app.active_tab = match app.active_tab {
                    ActiveTab::Failures => ActiveTab::Tests,
                    ActiveTab::Tests => ActiveTab::Coverage,
                    ActiveTab::Coverage => ActiveTab::Failures,
                };
                app.focus = FocusPane::Sidebar;
                app.detail_scroll = 0;
            }
            KeyCode::Left | KeyCode::Char('h') => {
                app.focus = FocusPane::Sidebar;
            }
            KeyCode::Right | KeyCode::Char('l') => {
                app.focus = FocusPane::Details;
            }
            KeyCode::Down | KeyCode::Char('j') => app.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => app.move_selection(-1),
            KeyCode::PageDown => app.move_selection(12),
            KeyCode::PageUp => app.move_selection(-12),
            KeyCode::Char('n') => app.jump_uncovered(true),
            KeyCode::Char('p') => app.jump_uncovered(false),
            KeyCode::Char('/') => {
                app.filter_mode = true;
            }
            KeyCode::Esc => {
                if !app.filter_text.is_empty() {
                    app.filter_text.clear();
                    app.rebuild_views();
                    app.status_line = "Filter cleared".to_string();
                } else {
                    app.focus = FocusPane::Sidebar;
                }
            }
            KeyCode::Char('f') => {
                app.failures_only = !app.failures_only;
                app.rebuild_views();
                app.status_line = if app.failures_only {
                    "Showing failing tests only".to_string()
                } else {
                    "Showing all tests".to_string()
                };
            }
            KeyCode::Char('c') => {
                app.copy_ai_report_to_clipboard();
            }
            KeyCode::Char('o') => {
                app.open_selected_in_editor();
            }
            KeyCode::Char('z') => {
                app.zoom_details = !app.zoom_details;
                app.focus = if app.zoom_details {
                    FocusPane::Details
                } else {
                    FocusPane::Sidebar
                };
            }
            KeyCode::Char('r') => {
                app.rerun(None, "Reran full suite");
            }
            KeyCode::Enter => {
                app.run_selected();
            }
            KeyCode::Char('w') => {
                app.watch_enabled = !app.watch_enabled;
                if app.watch_enabled
                    && !watching_registered
                    && let Some(w) = &mut watcher
                {
                    let _ = w.watch(&app.scan_root, RecursiveMode::Recursive);
                    watching_registered = true;
                }
                app.status_line = if app.watch_enabled {
                    "Watch mode ON".to_string()
                } else {
                    "Watch mode PAUSED".to_string()
                };
            }
            _ => {}
        }
    }

    Ok(app.summary.failed == 0)
}

fn handle_mouse(app: &mut App, mouse: crossterm::event::MouseEvent) {
    let col = mouse.column;
    let row = mouse.row;
    let in_sidebar = !app.zoom_details
        && col >= app.sidebar_area.x
        && col < app.sidebar_area.x + app.sidebar_area.width
        && row >= app.sidebar_area.y
        && row < app.sidebar_area.y + app.sidebar_area.height;
    let in_detail = col >= app.detail_area.x
        && col < app.detail_area.x + app.detail_area.width
        && row >= app.detail_area.y
        && row < app.detail_area.y + app.detail_area.height;

    match mouse.kind {
        MouseEventKind::ScrollDown => {
            if in_detail {
                app.detail_scroll = app.detail_scroll.saturating_add(3);
            } else if in_sidebar {
                let prev = app.focus;
                app.focus = FocusPane::Sidebar;
                app.move_selection(2);
                app.focus = prev;
            }
        }
        MouseEventKind::ScrollUp => {
            if in_detail {
                app.detail_scroll = app.detail_scroll.saturating_sub(3);
            } else if in_sidebar {
                let prev = app.focus;
                app.focus = FocusPane::Sidebar;
                app.move_selection(-2);
                app.focus = prev;
            }
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if row == 0 {
                let tabs = [ActiveTab::Failures, ActiveTab::Tests, ActiveTab::Coverage];
                for (i, tab) in tabs.into_iter().enumerate() {
                    let (start, end) = app.tab_bounds[i];
                    if col >= start && col < end {
                        app.active_tab = tab;
                        app.detail_scroll = 0;
                        break;
                    }
                }
                return;
            }
            if in_sidebar {
                app.focus = FocusPane::Sidebar;
                if row > app.sidebar_area.y
                    && row + 1 < app.sidebar_area.y + app.sidebar_area.height
                {
                    let inner_row = (row - app.sidebar_area.y - 1) as usize;
                    match app.active_tab {
                        ActiveTab::Failures => {
                            let offset = app.failure_state.offset();
                            let idx = offset + inner_row;
                            if idx < app.failure_items.len() {
                                app.failure_state.select(Some(idx));
                                app.detail_scroll = 0;
                            }
                        }
                        ActiveTab::Tests => {
                            let offset = app.test_state.offset();
                            let idx = offset + inner_row;
                            if idx < app.test_rows.len() {
                                app.test_state.select(Some(idx));
                                app.detail_scroll = 0;
                            }
                        }
                        ActiveTab::Coverage => {
                            let offset = app.cov_state.offset();
                            let idx = offset + inner_row;
                            if idx < app.cov_files.len() {
                                app.cov_state.select(Some(idx));
                                app.detail_scroll = 0;
                            }
                        }
                    }
                }
            } else if in_detail {
                app.focus = FocusPane::Details;
            }
        }
        _ => {}
    }
}

fn draw_ui(frame: &mut ratatui::Frame, app: &mut App) {
    let area = frame.area();
    let show_gauge = app.active_tab == ActiveTab::Coverage && area.height >= 12;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(if show_gauge { 1 } else { 0 }),
            Constraint::Min(6),
            Constraint::Length(1),
        ])
        .split(area);

    draw_header(frame, chunks[0], app);
    if show_gauge {
        draw_coverage_gauge(frame, chunks[1], app);
    }

    if app.zoom_details {
        app.sidebar_area = Rect::default();
        app.detail_area = chunks[2];
        match app.active_tab {
            ActiveTab::Failures => draw_failures_detail(frame, chunks[2], app),
            ActiveTab::Tests => draw_tests_detail(frame, chunks[2], app),
            ActiveTab::Coverage => draw_coverage_source(frame, chunks[2], app),
        }
    } else {
        let main_split = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(33), Constraint::Percentage(67)])
            .split(chunks[2]);
        app.sidebar_area = main_split[0];
        app.detail_area = main_split[1];

        match app.active_tab {
            ActiveTab::Failures => {
                draw_failures_sidebar(frame, main_split[0], app);
                draw_failures_detail(frame, main_split[1], app);
            }
            ActiveTab::Tests => {
                draw_tests_sidebar(frame, main_split[0], app);
                draw_tests_detail(frame, main_split[1], app);
            }
            ActiveTab::Coverage => {
                draw_coverage_sidebar(frame, main_split[0], app);
                draw_coverage_source(frame, main_split[1], app);
            }
        }
    }

    draw_footer(frame, chunks[3], app);
}

fn draw_header(frame: &mut ratatui::Frame, area: Rect, app: &mut App) {
    let cov_pct = app
        .summary
        .coverage
        .as_ref()
        .map(|c| c.line_percent())
        .unwrap_or(0.0);

    let brand_text = " rbxtest ";
    let status_text = if app.summary.failed == 0 {
        format!(" PASS {} ", app.summary.passed)
    } else {
        format!(" FAIL {} ", app.summary.failed)
    };
    let status_span = if app.summary.failed == 0 {
        Span::styled(
            status_text.clone(),
            Style::default()
                .bg(Color::Green)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            status_text.clone(),
            Style::default()
                .bg(Color::Red)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
    };

    let tab_style = |active: bool, accent: Color| {
        if active {
            Style::default()
                .bg(accent)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        }
    };

    let t1 = format!(" [1] Failures ({}) ", app.summary.diagnostics.len());
    let t2 = format!(" [2] Tests ({}) ", app.summary.passed);
    let t3 = format!(" [3] Coverage ({cov_pct:.1}%) ");

    let mut x = area.x + brand_text.chars().count() as u16 + status_text.chars().count() as u16 + 2;
    let t1_end = x + t1.chars().count() as u16;
    app.tab_bounds[0] = (x, t1_end);
    x = t1_end + 1;
    let t2_end = x + t2.chars().count() as u16;
    app.tab_bounds[1] = (x, t2_end);
    x = t2_end + 1;
    let t3_end = x + t3.chars().count() as u16;
    app.tab_bounds[2] = (x, t3_end);

    let watch_span = if app.watch_enabled {
        Span::styled(
            " ● WATCH ",
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(" ○ PAUSED ", Style::default().fg(Color::DarkGray))
    };

    let bar = Paragraph::new(Line::from(vec![
        Span::styled(
            brand_text,
            Style::default()
                .bg(Color::Cyan)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        ),
        status_span,
        Span::raw("  "),
        Span::styled(
            t1,
            tab_style(
                app.active_tab == ActiveTab::Failures,
                if app.summary.failed > 0 {
                    Color::Red
                } else {
                    Color::Green
                },
            ),
        ),
        Span::raw(" "),
        Span::styled(
            t2,
            tab_style(app.active_tab == ActiveTab::Tests, Color::Cyan),
        ),
        Span::raw(" "),
        Span::styled(
            t3,
            tab_style(app.active_tab == ActiveTab::Coverage, Color::Yellow),
        ),
        Span::raw("  "),
        watch_span,
        Span::styled(
            format!(" {:.0}ms", app.summary.total_duration_ms),
            Style::default().fg(Color::DarkGray),
        ),
    ]))
    .style(Style::default().bg(Color::Rgb(22, 27, 34)));

    frame.render_widget(bar, area);
}

fn draw_coverage_gauge(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let (pct, covered, total, files) = match &app.summary.coverage {
        Some(c) => (
            c.line_percent(),
            c.covered_lines(),
            c.total_lines(),
            c.files.len(),
        ),
        None => (0.0, 0, 0, 0),
    };
    let color = coverage_color(pct);
    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(color).bg(Color::Rgb(30, 34, 42)))
        .ratio((pct / 100.0).clamp(0.0, 1.0))
        .label(format!(
            " Line Coverage: {pct:.2}%  ({covered}/{total} executable lines · {files} files) "
        ));
    frame.render_widget(gauge, area);
}

fn draw_failures_sidebar(frame: &mut ratatui::Frame, area: Rect, app: &mut App) {
    let border_color = if app.focus == FocusPane::Sidebar {
        Color::Cyan
    } else {
        Color::DarkGray
    };

    let compact = area.width < 40;
    let items: Vec<ListItem> = app
        .failure_items
        .iter()
        .enumerate()
        .map(|(idx, d)| {
            let (bg, fg, short_tag) = match d.kind {
                FailureKind::Assertion => (Color::Red, Color::White, "A"),
                FailureKind::LoadError => (Color::Red, Color::White, "L"),
                FailureKind::RuntimeError => (Color::Magenta, Color::White, "R"),
                FailureKind::SandboxLimit => (Color::Yellow, Color::Black, "S"),
            };
            let title = if d.suite.is_empty() {
                sanitize_inline(&d.test_name)
            } else {
                sanitize_inline(&format!("{} > {}", d.suite, d.test_name))
            };
            let badge = if compact {
                format!(" {short_tag} ")
            } else {
                format!(" {} ", d.kind.badge())
            };
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{:>2}.", idx + 1),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    badge,
                    Style::default().bg(bg).fg(fg).add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
                Span::styled(title, Style::default().fg(Color::White)),
            ]))
        })
        .collect();

    let title = format!(" Failures ({}) — ↑/↓ to inspect ", app.failure_items.len());
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .border_style(Style::default().fg(border_color)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(58, 28, 34))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    frame.render_stateful_widget(list, area, &mut app.failure_state);
}

fn draw_failures_detail(frame: &mut ratatui::Frame, area: Rect, app: &mut App) {
    let border_color = if app.focus == FocusPane::Details {
        Color::Cyan
    } else {
        Color::DarkGray
    };

    let Some(sel) = app.failure_state.selected() else {
        let ok_msg = if app.summary.failed == 0 {
            "✓ Zero failures — all tests passed!\n\nPress 2 for All Tests or 3 for Coverage."
        } else {
            "No failures match current filter. Press Esc to clear filter."
        };
        let p = Paragraph::new(ok_msg)
            .style(Style::default().fg(if app.summary.failed == 0 {
                Color::Green
            } else {
                Color::DarkGray
            }))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Failure Details ")
                    .border_style(Style::default().fg(border_color)),
            );
        frame.render_widget(p, area);
        return;
    };

    let d = app.failure_items[sel].clone();
    let (bg, fg) = match d.kind {
        FailureKind::Assertion | FailureKind::LoadError => (Color::Red, Color::White),
        FailureKind::RuntimeError => (Color::Magenta, Color::White),
        FailureKind::SandboxLimit => (Color::Yellow, Color::Black),
    };
    let loc = match (&d.source_file, d.line) {
        (Some(sf), Some(ln)) => format!("{sf}:{ln}"),
        (Some(sf), None) => sf.clone(),
        _ => d.file.clone(),
    };

    let mut lines = vec![Line::from(vec![
        Span::styled(
            format!(" {} ", d.kind.badge()),
            Style::default().bg(bg).fg(fg).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            sanitize_inline(&loc),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
    ])];
    for (idx, msg_line) in d.message.lines().take(3).enumerate() {
        let prefix = if idx == 0 { "✗ " } else { "  " };
        lines.push(Line::from(Span::styled(
            format!("{prefix}{}", sanitize_inline(msg_line)),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )));
    }

    let src_file = d.source_file.as_deref().unwrap_or(&d.file);
    let src_lines = app.get_source_lines(src_file);
    if let Some(target_line) = d.line
        && !src_lines.is_empty()
    {
        let anchor = target_line.saturating_sub(1);
        let before = if area.height < 18 { 1 } else { 2 };
        let start = anchor.saturating_sub(before);
        let end = (anchor + 10).min(src_lines.len());
        let dedented = dedent_lines(&src_lines[start..end]);
        for (offset, text) in dedented.into_iter().enumerate() {
            let ln = start + offset + 1;
            if target_line == ln {
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("▸{:>4} │ ", ln),
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        text,
                        Style::default()
                            .bg(Color::Rgb(110, 26, 32))
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
            } else {
                lines.push(Line::from(vec![
                    Span::styled(
                        format!(" {:>4} │ ", ln),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::styled(text, Style::default().fg(Color::Gray)),
                ]));
            }
        }
    } else if !d.code_frame.is_empty() {
        for fl in &d.code_frame {
            let clean = sanitize_code_line(&fl.text);
            if fl.highlight {
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("▸{:>4} │ ", fl.line),
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        clean,
                        Style::default()
                            .bg(Color::Rgb(110, 26, 32))
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
            } else {
                lines.push(Line::from(vec![
                    Span::styled(
                        format!(" {:>4} │ ", fl.line),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::styled(clean, Style::default().fg(Color::Gray)),
                ]));
            }
        }
    } else {
        lines.push(Line::from(Span::styled(
            "  (no line number reported — press o to open file)",
            Style::default().fg(Color::DarkGray),
        )));
    }

    if !d.diff_lines.is_empty() {
        lines.push(Line::from(""));
        for dl in &d.diff_lines {
            let clean = sanitize_code_line(dl);
            let style = if clean.starts_with("- ") {
                Style::default().fg(Color::Green)
            } else if clean.starts_with("+ ") {
                Style::default().fg(Color::Red)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            lines.push(Line::from(Span::styled(clean, style)));
        }
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("Test:  ", Style::default().fg(Color::DarkGray)),
        Span::styled(
            sanitize_inline(&if d.suite.is_empty() {
                d.test_name.clone()
            } else {
                format!("{} > {}", d.suite, d.test_name)
            }),
            Style::default().add_modifier(Modifier::BOLD),
        ),
    ]));
    if let Some(hint) = &d.hint {
        lines.push(Line::from(Span::styled(
            format!("Note:  {}", sanitize_inline(hint)),
            Style::default().fg(Color::Yellow),
        )));
    }
    lines.push(Line::from(vec![
        Span::styled("Rerun: ", Style::default().fg(Color::DarkGray)),
        Span::styled(
            sanitize_inline(&d.rerun_cmd),
            Style::default().fg(Color::DarkGray),
        ),
    ]));

    let zoom_label = if app.zoom_details {
        "z: split"
    } else {
        "z: zoom"
    };
    let p = Paragraph::new(lines)
        .scroll((app.detail_scroll, 0))
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(
                    " Failure #{} ({zoom_label} · o: VS Code · c: Copy AI · Enter: rerun) ",
                    sel + 1
                ))
                .border_style(Style::default().fg(border_color)),
        );
    frame.render_widget(p, area);
}

fn draw_tests_sidebar(frame: &mut ratatui::Frame, area: Rect, app: &mut App) {
    let border_color = if app.focus == FocusPane::Sidebar {
        Color::Cyan
    } else {
        Color::DarkGray
    };

    let items: Vec<ListItem> = app
        .test_rows
        .iter()
        .map(|row| match row {
            TestRow::FileHeader { file_idx } => {
                let f = &app.summary.files[*file_idx];
                let badge = if f.is_ok() {
                    Span::styled(
                        "PASS",
                        Style::default()
                            .fg(Color::Black)
                            .bg(Color::Green)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    Span::styled(
                        "FAIL",
                        Style::default()
                            .fg(Color::White)
                            .bg(Color::Red)
                            .add_modifier(Modifier::BOLD),
                    )
                };
                ListItem::new(Line::from(vec![
                    badge,
                    Span::raw(" "),
                    Span::styled(
                        f.path.clone(),
                        Style::default().add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(" ({:.1}ms)", f.duration_ms),
                        Style::default().fg(Color::DarkGray),
                    ),
                ]))
            }
            TestRow::Case { file_idx, case_idx } => {
                let c = &app.summary.files[*file_idx].cases[*case_idx];
                let (icon, color) = match c.status {
                    TestStatus::Pass => ("✓", Color::Green),
                    TestStatus::Fail => ("✗", Color::Red),
                    TestStatus::Skip => ("○", Color::Yellow),
                };
                ListItem::new(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(
                        icon,
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(" "),
                    Span::styled(
                        sanitize_inline(&c.name),
                        Style::default().fg(if c.status == TestStatus::Fail {
                            Color::Red
                        } else {
                            Color::White
                        }),
                    ),
                ]))
            }
        })
        .collect();

    let title = if app.failures_only {
        " Test Suites (FAILURES ONLY) "
    } else {
        " Test Suites "
    };

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .border_style(Style::default().fg(border_color)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(33, 52, 78))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    frame.render_stateful_widget(list, area, &mut app.test_state);
}

fn draw_tests_detail(frame: &mut ratatui::Frame, area: Rect, app: &mut App) {
    let border_color = if app.focus == FocusPane::Details {
        Color::Cyan
    } else {
        Color::DarkGray
    };

    if let Some(err) = &app.last_error {
        let p = Paragraph::new(err.as_str())
            .style(Style::default().fg(Color::Red))
            .wrap(Wrap { trim: false })
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Runner Error ")
                    .border_style(Style::default().fg(Color::Red)),
            );
        frame.render_widget(p, area);
        return;
    }

    let Some(sel) = app.test_state.selected() else {
        let empty = Paragraph::new("No matching tests. Press Esc to clear filter or r to rerun.")
            .style(Style::default().fg(Color::DarkGray))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Details ")
                    .border_style(Style::default().fg(border_color)),
            );
        frame.render_widget(empty, area);
        return;
    };

    let Some(row) = app.test_rows.get(sel).cloned() else {
        return;
    };

    match row {
        TestRow::FileHeader { file_idx } => {
            let file = app.summary.files[file_idx].clone();
            let mut lines = vec![
                Line::from(vec![
                    Span::styled("File: ", Style::default().fg(Color::DarkGray)),
                    Span::styled(
                        file.path.clone(),
                        Style::default().add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(vec![
                    Span::styled("Summary: ", Style::default().fg(Color::DarkGray)),
                    Span::styled(
                        format!("{} passed", file.passed()),
                        Style::default().fg(Color::Green),
                    ),
                    Span::raw(" · "),
                    Span::styled(
                        format!("{} failed", file.failed()),
                        Style::default().fg(if file.failed() > 0 {
                            Color::Red
                        } else {
                            Color::DarkGray
                        }),
                    ),
                    Span::raw(" · "),
                    Span::styled(
                        format!("{:.2} ms", file.duration_ms),
                        Style::default().fg(Color::Cyan),
                    ),
                ]),
                Line::from(""),
            ];
            if let Some(err) = &file.file_error {
                lines.push(Line::from(Span::styled(
                    "File Load Error:",
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                )));
                for el in err.lines() {
                    lines.push(Line::from(Span::styled(
                        el.to_string(),
                        Style::default().fg(Color::Red),
                    )));
                }
                lines.push(Line::from(""));
            }
            let src = app.get_source_lines(&file.path);
            for (idx, text) in src.iter().enumerate() {
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("{:>4} │ ", idx + 1),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::raw(text.clone()),
                ]));
            }
            let p = Paragraph::new(lines).scroll((app.detail_scroll, 0)).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!(" {} ", file.path))
                    .border_style(Style::default().fg(border_color)),
            );
            frame.render_widget(p, area);
        }
        TestRow::Case { file_idx, case_idx } => {
            let file_res = app.summary.files[file_idx].clone();
            let file_path = file_res.path.clone();
            let case: TestCaseResult = file_res.cases[case_idx].clone();
            let mut lines = vec![
                Line::from(vec![
                    Span::styled("Suite:    ", Style::default().fg(Color::DarkGray)),
                    Span::styled(case.suite.join(" > "), Style::default().fg(Color::Cyan)),
                ]),
                Line::from(vec![
                    Span::styled("Test:     ", Style::default().fg(Color::DarkGray)),
                    Span::styled(
                        case.name.clone(),
                        Style::default().add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(vec![
                    Span::styled("File:     ", Style::default().fg(Color::DarkGray)),
                    Span::raw(file_path.clone()),
                    Span::styled(
                        format!("  ({:.2} ms)", case.duration_ms),
                        Style::default().fg(Color::DarkGray),
                    ),
                ]),
                Line::from(""),
            ];

            if case.status == TestStatus::Fail {
                let diag = diagnose_case(&file_res, &case, &app.scan_root);
                let (bg, fg) = match diag.kind {
                    FailureKind::Assertion | FailureKind::LoadError => (Color::Red, Color::White),
                    FailureKind::RuntimeError => (Color::Magenta, Color::White),
                    FailureKind::SandboxLimit => (Color::Yellow, Color::Black),
                };
                let loc = match (&diag.source_file, diag.line) {
                    (Some(sf), Some(ln)) => format!("{sf}:{ln}"),
                    (Some(sf), None) => sf.clone(),
                    _ => file_path.clone(),
                };
                lines.push(Line::from(vec![
                    Span::styled(
                        format!(" {} ", diag.kind.badge()),
                        Style::default().bg(bg).fg(fg).add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(" "),
                    Span::styled(loc, Style::default().fg(Color::Cyan)),
                ]));
                for msg_line in diag.message.lines().take(3) {
                    lines.push(Line::from(Span::styled(
                        format!("  ✗ {}", sanitize_inline(msg_line)),
                        Style::default().fg(Color::Red),
                    )));
                }
                if let Some(hint) = &diag.hint {
                    lines.push(Line::from(Span::styled(
                        format!("  note: {}", sanitize_inline(hint)),
                        Style::default().fg(Color::Yellow),
                    )));
                }
                lines.push(Line::from(Span::styled(
                    format!("  rerun: {}   (press c to copy AI prompt)", diag.rerun_cmd),
                    Style::default().fg(Color::DarkGray),
                )));
                lines.push(Line::from(""));

                if !diag.code_frame.is_empty() {
                    lines.push(Line::from(Span::styled(
                        "Failing Code Frame:",
                        Style::default()
                            .fg(Color::DarkGray)
                            .add_modifier(Modifier::BOLD),
                    )));
                    for fl in &diag.code_frame {
                        if fl.highlight {
                            lines.push(Line::from(vec![
                                Span::styled(
                                    format!("▸{:>4} │ ", fl.line),
                                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                                ),
                                Span::styled(
                                    fl.text.clone(),
                                    Style::default()
                                        .bg(Color::Rgb(85, 22, 28))
                                        .fg(Color::White)
                                        .add_modifier(Modifier::BOLD),
                                ),
                            ]));
                        } else {
                            lines.push(Line::from(vec![
                                Span::styled(
                                    format!(" {:>4} │ ", fl.line),
                                    Style::default().fg(Color::DarkGray),
                                ),
                                Span::raw(fl.text.clone()),
                            ]));
                        }
                    }
                    lines.push(Line::from(""));
                }
            }

            let src = app.get_source_lines(&file_path);
            let test_line_idx = src.iter().position(|l| l.contains(&case.name)).unwrap_or(0);
            let start = test_line_idx.saturating_sub(2);
            let end = (test_line_idx + 24).min(src.len());

            lines.push(Line::from(Span::styled(
                "Spec Source:",
                Style::default()
                    .fg(Color::DarkGray)
                    .add_modifier(Modifier::BOLD),
            )));
            for (idx, line_text) in src.iter().enumerate().take(end).skip(start) {
                let is_anchor = idx == test_line_idx;
                let style = if is_anchor {
                    Style::default().bg(Color::Rgb(30, 44, 62)).fg(Color::Cyan)
                } else {
                    Style::default()
                };
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("{:>4} │ ", idx + 1),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::styled(line_text.clone(), style),
                ]));
            }

            let p = Paragraph::new(lines)
                .scroll((app.detail_scroll, 0))
                .wrap(Wrap { trim: false })
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" Test Details (Enter: run · c: copy AI prompt) ")
                        .border_style(Style::default().fg(border_color)),
                );
            frame.render_widget(p, area);
        }
    }
}

fn draw_coverage_sidebar(frame: &mut ratatui::Frame, area: Rect, app: &mut App) {
    let border_color = if app.focus == FocusPane::Sidebar {
        Color::Cyan
    } else {
        Color::DarkGray
    };

    let items: Vec<ListItem> = app
        .cov_files
        .iter()
        .map(|f| {
            let pct = f.line_percent();
            let color = coverage_color(pct);
            let filled = ((pct / 100.0) * 6.0).round() as usize;
            let bar = format!(
                "{}{}",
                "█".repeat(filled.min(6)),
                "░".repeat(6usize.saturating_sub(filled))
            );
            let short_name = f.path.rsplit('/').next().unwrap_or(&f.path);
            ListItem::new(Line::from(vec![
                Span::styled(bar, Style::default().fg(color)),
                Span::raw(" "),
                Span::styled(
                    format!("{pct:>5.1}%"),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
                Span::raw(short_name.to_string()),
                Span::styled(
                    format!(" ({}/{})", f.covered_lines(), f.total_lines()),
                    Style::default().fg(Color::DarkGray),
                ),
            ]))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Covered Files (lowest first) ")
                .border_style(Style::default().fg(border_color)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(33, 52, 78))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    frame.render_stateful_widget(list, area, &mut app.cov_state);
}

fn draw_coverage_source(frame: &mut ratatui::Frame, area: Rect, app: &mut App) {
    let border_color = if app.focus == FocusPane::Details {
        Color::Cyan
    } else {
        Color::DarkGray
    };

    let Some(idx) = app.cov_state.selected() else {
        let p = Paragraph::new("No coverage files available.")
            .style(Style::default().fg(Color::DarkGray))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Source Coverage ")
                    .border_style(Style::default().fg(border_color)),
            );
        frame.render_widget(p, area);
        return;
    };

    let file = app.cov_files[idx].clone();
    let src_lines = app.get_source_lines(&file.path);

    let mut rendered = Vec::with_capacity(src_lines.len());
    for (zero_idx, text) in src_lines.iter().enumerate() {
        let line_no = zero_idx + 1;
        let is_jumped = app.highlighted_line == Some(line_no);
        let marker = if is_jumped { "▸" } else { " " };

        let (gutter_span, code_style) = match file.lines.get(&line_no) {
            Some(&hits) if hits > 0 => (
                Span::styled(format!("{hits:>4}x │ "), Style::default().fg(Color::Green)),
                Style::default().bg(Color::Rgb(16, 40, 24)),
            ),
            Some(_) => (
                Span::styled(
                    "  0x │ ",
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                ),
                Style::default()
                    .bg(if is_jumped {
                        Color::Rgb(110, 26, 32)
                    } else {
                        Color::Rgb(62, 20, 24)
                    })
                    .fg(Color::White),
            ),
            None => (
                Span::styled("     │ ", Style::default().fg(Color::DarkGray)),
                Style::default().fg(Color::Gray),
            ),
        };

        rendered.push(Line::from(vec![
            Span::styled(
                format!("{marker}{line_no:>4} "),
                Style::default().fg(if is_jumped {
                    Color::Yellow
                } else {
                    Color::DarkGray
                }),
            ),
            gutter_span,
            Span::styled(text.clone(), code_style),
        ]));
    }

    let uncovered_count = file.total_lines().saturating_sub(file.covered_lines());
    let title = format!(
        " {} · {:.2}% ({} uncovered · n/p to jump) ",
        file.path,
        file.line_percent(),
        uncovered_count
    );

    let p = Paragraph::new(rendered)
        .scroll((app.detail_scroll, 0))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .border_style(Style::default().fg(border_color)),
        );
    frame.render_widget(p, area);
}

fn draw_footer(frame: &mut ratatui::Frame, area: Rect, app: &App) {
    let content = if app.filter_mode {
        Line::from(vec![
            Span::styled(
                " / FILTER: ",
                Style::default()
                    .bg(Color::Cyan)
                    .fg(Color::Black)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(
                format!("{}▏", app.filter_text),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "   (Enter lock · Esc clear)",
                Style::default().fg(Color::DarkGray),
            ),
        ])
    } else {
        let mut spans = match app.active_tab {
            ActiveTab::Failures => vec![
                key_badge("↑/↓"),
                Span::raw(" Select "),
                key_badge("z"),
                Span::raw(" Zoom "),
                key_badge("o"),
                Span::raw(" Editor "),
                key_badge("c"),
                Span::raw(" Copy AI "),
                key_badge("Enter"),
                Span::raw(" Rerun "),
                key_badge("/"),
                Span::raw(" Filter "),
                key_badge("Tab"),
                Span::raw(" View "),
                key_badge("q"),
                Span::raw(" Quit"),
            ],
            ActiveTab::Tests => vec![
                key_badge("↑/↓"),
                Span::raw(" Move "),
                key_badge("f"),
                Span::raw(" Fails "),
                key_badge("z"),
                Span::raw(" Zoom "),
                key_badge("o"),
                Span::raw(" Editor "),
                key_badge("Enter"),
                Span::raw(" Run "),
                key_badge("/"),
                Span::raw(" Filter "),
                key_badge("Tab"),
                Span::raw(" View "),
                key_badge("q"),
                Span::raw(" Quit"),
            ],
            ActiveTab::Coverage => vec![
                key_badge("↑/↓"),
                Span::raw(" File "),
                key_badge("n/p"),
                Span::raw(" Uncov "),
                key_badge("z"),
                Span::raw(" Zoom "),
                key_badge("o"),
                Span::raw(" Editor "),
                key_badge("/"),
                Span::raw(" Filter "),
                key_badge("Tab"),
                Span::raw(" View "),
                key_badge("q"),
                Span::raw(" Quit"),
            ],
        };
        if !app.status_line.is_empty() {
            spans.push(Span::styled(
                format!(" │ {}", sanitize_inline(&app.status_line)),
                Style::default().fg(Color::Cyan),
            ));
        }
        Line::from(spans)
    };

    let footer = Paragraph::new(content).style(Style::default().bg(Color::Rgb(22, 27, 34)));
    frame.render_widget(footer, area);
}

fn key_badge(k: &str) -> Span<'_> {
    Span::styled(
        format!(" {k} "),
        Style::default()
            .bg(Color::Rgb(42, 48, 60))
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )
}

fn coverage_color(pct: f64) -> Color {
    if pct >= 85.0 {
        Color::Green
    } else if pct >= 60.0 {
        Color::Yellow
    } else {
        Color::Red
    }
}

fn strip_ansi_sequences(raw: &str) -> String {
    crate::diagnose::strip_terminal_escapes(raw)
}

fn sanitize_code_line(raw: &str) -> String {
    let stripped = strip_ansi_sequences(raw);
    let mut out = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        if ch == '\t' {
            out.push_str("  ");
        } else if !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

fn sanitize_inline(raw: &str) -> String {
    let stripped = strip_ansi_sequences(raw);
    let mut out = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        if matches!(ch, '\t' | '\n' | '\r') {
            out.push(' ');
        } else if !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

fn dedent_lines(slice: &[String]) -> Vec<String> {
    let min_indent = slice
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.bytes().take_while(|&b| b == b' ').count())
        .min()
        .unwrap_or(0);
    slice
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                String::new()
            } else if l.len() >= min_indent {
                l[min_indent..].to_string()
            } else {
                l.clone()
            }
        })
        .collect()
}

fn write_to_clipboard(text: &str) -> Result<()> {
    let candidates: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else if cfg!(target_os = "windows") {
        &[("clip", &[])]
    } else {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    };

    for (cmd, args) in candidates {
        if let Ok(mut child) = Command::new(cmd)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().map(|s| s.success()).unwrap_or(false) {
                return Ok(());
            }
        }
    }

    anyhow::bail!("no clipboard utility found")
}
