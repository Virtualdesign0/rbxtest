use crate::bench::discover_bench_files;
use crate::cli::{CompletionsArgs, DoctorArgs, ShellKind};
use crate::config::{RbxtestConfig, load_luaurc_aliases, load_pesde_aliases};
use crate::project::{
    discover_dom_bench_modules, discover_dom_cmdr_modules, discover_dom_spec_modules,
    discover_project_file, is_dom_file, load_project_tree,
};
use crate::runner::{discover_cmdr_test_files, discover_spec_files};
use anyhow::{Context, Result};
use owo_colors::OwoColorize;
use serde::Serialize;
use std::fs;
use std::path::Path;

#[derive(Debug, Serialize)]
struct CheckItem {
    name: String,
    status: &'static str,
    detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    hint: Option<String>,
}

#[derive(Debug, Serialize)]
struct DoctorReport {
    root: String,
    version: &'static str,
    healthy: bool,
    checks: Vec<CheckItem>,
}

pub fn execute_doctor(args: &DoctorArgs) -> Result<bool> {
    let root = fs::canonicalize(&args.path)
        .with_context(|| format!("Target path does not exist: {}", args.path.display()))?;

    let mut checks = Vec::new();
    let mut warnings = 0usize;

    let config = match RbxtestConfig::load(&root) {
        Ok(cfg) => {
            if root.join("rbxtest.toml").is_file() {
                checks.push(CheckItem {
                    name: "rbxtest.toml".to_string(),
                    status: "ok",
                    detail: format!(
                        "loaded ({} root mount(s), min_coverage: {})",
                        cfg.roots.len(),
                        cfg.min_coverage
                            .map(|v| format!("{v:.1}%"))
                            .unwrap_or_else(|| "none".to_string())
                    ),
                    hint: None,
                });
            } else {
                checks.push(CheckItem {
                    name: "rbxtest.toml".to_string(),
                    status: "info",
                    detail: "not present (using zero-config defaults)".to_string(),
                    hint: None,
                });
            }
            cfg
        }
        Err(err) => {
            warnings += 1;
            checks.push(CheckItem {
                name: "rbxtest.toml".to_string(),
                status: "error",
                detail: format!("{err:#}"),
                hint: Some("Fix TOML syntax in rbxtest.toml".to_string()),
            });
            RbxtestConfig::default()
        }
    };

    match discover_project_file(&root, config.project.as_deref()) {
        Some(pf) => checks.push(CheckItem {
            name: "Project File".to_string(),
            status: "ok",
            detail: crate::project::relative_posix_path(&pf, &root),
            hint: None,
        }),
        None if !config.roots.is_empty() => checks.push(CheckItem {
            name: "Project File".to_string(),
            status: "ok",
            detail: format!("mounted via rbxtest.toml [roots] ({})", config.roots.len()),
            hint: None,
        }),
        None => {
            warnings += 1;
            checks.push(CheckItem {
                name: "Project File".to_string(),
                status: "warn",
                detail: "no default.project.json or [roots] found".to_string(),
                hint: Some("Tests can still use relative require(), or add default.project.json / rbxtest.toml [roots]".to_string()),
            });
        }
    }

    let luaurc_aliases = load_luaurc_aliases(&root);
    let pesde_aliases = load_pesde_aliases(&root);
    let has_luaurc = root.join(".luaurc").is_file();
    let has_pesde = root.join("pesde.toml").is_file();
    checks.push(CheckItem {
        name: "Aliases & Packages".to_string(),
        status: "ok",
        detail: format!(
            ".luaurc: {}, pesde.toml: {}, active aliases: {} ({} from pesde)",
            if has_luaurc { "yes" } else { "no" },
            if has_pesde { "yes" } else { "no" },
            luaurc_aliases.len(),
            pesde_aliases.len()
        ),
        hint: None,
    });

    let has_defs =
        root.join("types/rbxtest.d.luau").is_file() || root.join("rbxtest.d.luau").is_file();
    if has_defs {
        checks.push(CheckItem {
            name: "Luau LSP Types".to_string(),
            status: "ok",
            detail: "rbxtest.d.luau found for --!strict autocomplete".to_string(),
            hint: None,
        });
    } else {
        warnings += 1;
        checks.push(CheckItem {
            name: "Luau LSP Types".to_string(),
            status: "warn",
            detail: "types/rbxtest.d.luau not installed in project".to_string(),
            hint: Some("Run `rbxtest init` to add types/rbxtest.d.luau for luau-lsp".to_string()),
        });
    }

    let specs = discover_spec_files(&root);
    let cmdr = discover_cmdr_test_files(&root);
    let benches = discover_bench_files(&root);
    let (dom_specs, dom_cmdr, dom_benches) =
        match discover_project_file(&root, config.project.as_deref()) {
            Some(pf) if is_dom_file(&pf) => match load_project_tree(&pf, &root) {
                Ok(tree) => (
                    discover_dom_spec_modules(&tree).len(),
                    discover_dom_cmdr_modules(&tree).len(),
                    discover_dom_bench_modules(&tree).len(),
                ),
                Err(_) => (0, 0, 0),
            },
            _ => (0, 0, 0),
        };
    let spec_total = specs.len() + dom_specs;
    let cmdr_total = cmdr.len() + dom_cmdr;
    let bench_total = benches.len() + dom_benches;
    let total_suites = spec_total + cmdr_total;
    if total_suites > 0 {
        checks.push(CheckItem {
            name: "Discovered Suites".to_string(),
            status: "ok",
            detail: format!(
                "{spec_total} spec(s) · {cmdr_total} Cmdr TestServer · {bench_total} bench(es)"
            ),
            hint: None,
        });
    } else {
        warnings += 1;
        checks.push(CheckItem {
            name: "Discovered Suites".to_string(),
            status: "warn",
            detail: "0 test files found".to_string(),
            hint: Some("Run `rbxtest init` to create tests/example.spec.luau".to_string()),
        });
    }

    let has_cloud_key = std::env::var("ROBLOX_OPEN_CLOUD_API_KEY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    let has_env_file = has_dotenv_cloud_key(&root);
    checks.push(CheckItem {
        name: "Open Cloud (--cloud)".to_string(),
        status: if has_cloud_key || has_env_file {
            "ok"
        } else {
            "info"
        },
        detail: if has_cloud_key {
            "ROBLOX_OPEN_CLOUD_API_KEY set in environment".to_string()
        } else if has_env_file {
            "API key detected in .env".to_string()
        } else {
            "not configured (optional — only needed for --cloud Studio tests)".to_string()
        },
        hint: None,
    });

    let healthy = !checks.iter().any(|c| c.status == "error");
    let report = DoctorReport {
        root: root.display().to_string(),
        version: env!("CARGO_PKG_VERSION"),
        healthy,
        checks,
    };

    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(healthy);
    }

    println!(
        "\n {} {} {}",
        "rbxtest doctor".cyan().bold(),
        format!("v{}", report.version).dimmed(),
        format!("· {}", report.root).dimmed()
    );
    println!();

    for item in &report.checks {
        let icon = match item.status {
            "ok" => "✓".green().bold().to_string(),
            "warn" => "!".yellow().bold().to_string(),
            "error" => "✗".red().bold().to_string(),
            _ => "·".dimmed().to_string(),
        };
        println!("  {icon} {:<20} {}", item.name.bold(), item.detail);
        if let Some(hint) = &item.hint {
            println!("    {} {}", "→".cyan(), hint.dimmed());
        }
    }

    println!();
    if healthy && warnings == 0 {
        println!("  {} All checks look great!", "✓".green().bold());
    } else if healthy {
        println!(
            "  {} Ready to run ({} optional recommendation(s)).",
            "✓".green().bold(),
            warnings
        );
    } else {
        println!(
            "  {} Configuration error(s) detected above.",
            "✗".red().bold()
        );
    }

    Ok(healthy)
}

fn has_dotenv_cloud_key(root: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(root.join(".env")) else {
        return false;
    };
    raw.lines().any(|line| {
        let t = line.trim();
        !t.starts_with('#')
            && (t.starts_with("ROBLOX_OPEN_CLOUD_API_KEY=") || t.starts_with("ROBLOX_API_KEY="))
    })
}

pub fn execute_completions(args: &CompletionsArgs) -> Result<()> {
    let script = generate_completions(args.shell);
    print!("{script}");
    Ok(())
}

pub(crate) fn generate_completions(shell: ShellKind) -> &'static str {
    match shell {
        ShellKind::Zsh => ZSH_COMPLETIONS,
        ShellKind::Bash => BASH_COMPLETIONS,
        ShellKind::Fish => FISH_COMPLETIONS,
        ShellKind::Powershell => POWERSHELL_COMPLETIONS,
    }
}

const ZSH_COMPLETIONS: &str = r#"#compdef rbxtest

_rbxtest() {
  local -a commands
  commands=(
    'run:Run tests in the terminal'
    'ui:Open the interactive full-screen TUI dashboard'
    'bench:Run Luau microbenchmarks with ops/sec, p50/p99, and GC stats'
    'mutate:Run parallel mutation testing on Luau source files'
    'mcp:Run as a Model Context Protocol (MCP) stdio server'
    'doctor:Inspect project setup and diagnose configuration issues'
    'completions:Generate shell tab-completion scripts'
    'init:Scaffold starter spec, Luau LSP types, and VS Code tasks'
  )

  _arguments -C \
    '-p[Path to Rojo project file]:file:_files' \
    '--project[Path to Rojo project file]:file:_files' \
    '-f[Filter tests by substring]:filter:' \
    '--filter[Filter tests by substring]:filter:' \
    '-c[Collect native Luau VM coverage]' \
    '--coverage[Collect native Luau VM coverage]' \
    '--min-coverage[Fail below coverage threshold]:percent:' \
    '--lcov[Write LCOV file]:file:_files' \
    '--junit[Write JUnit XML file]:file:_files' \
    '--html[Write self-contained interactive HTML report]:file:_files' \
    '--timeout[Per-test wall-clock timeout in ms (0 disables)]:ms:' \
    '--max-memory-mb[Per-test Luau heap limit in MB (0 disables)]:mb:' \
    '--repeat[Repeat test suite N times to detect flaky tests]:count:' \
    '--shuffle[Randomize spec and test case order]' \
    '--seed[Deterministic RNG seed for --shuffle]:seed:' \
    '-w[Watch files and rerun on save]' \
    '--watch[Watch files and rerun on save]' \
    '-u[Update snapshot files (.snap)]' \
    '--update[Update snapshot files (.snap)]' \
    '--ai[Output compact Markdown report for AI assistants]' \
    '--json[Output results as JSON]' \
    '--cloud[Run Studio-only sandbox tests via Roblox Open Cloud]' \
    '--cloud-dry-run[Print Open Cloud execution payload without sending]' \
    '-F[Show only failing tests]' \
    '--failures-only[Show only failing tests]' \
    '--show-sandbox[Expand Studio-only sandbox limitation details]' \
    '-v[Verbose output]' \
    '--verbose[Verbose output]' \
    '--bail[Stop after first failure]' \
    '-h[Print help]' \
    '--help[Print help]' \
    '-V[Print version]' \
    '--version[Print version]' \
    '1:command:->cmds' \
    '*::arg:->args'

  case "$state" in
    cmds)
      _describe 'command' commands
      _files
      ;;
  esac
}

compdef _rbxtest rbxtest
"#;

const BASH_COMPLETIONS: &str = r#"_rbxtest_completions() {
  local cur prev commands flags
  COMPREPLY=()
  cur="${COMP_WORDS[COMP_CWORD]}"
  prev="${COMP_WORDS[COMP_CWORD-1]}"
  commands="run ui bench mutate mcp doctor completions init help"
  flags="--project --filter --coverage --min-coverage --lcov --junit --html --timeout --max-memory-mb --repeat --shuffle --seed --watch --update --ai --json --cloud --cloud-dry-run --failures-only --show-sandbox --verbose --bail --help --version"

  if [[ ${COMP_CWORD} -eq 1 ]]; then
    if [[ ${cur} == -* ]]; then
      COMPREPLY=( $(compgen -W "${flags}" -- "${cur}") )
    else
      COMPREPLY=( $(compgen -W "${commands}" -- "${cur}") )
    fi
    return 0
  fi

  if [[ ${prev} == "completions" ]]; then
    COMPREPLY=( $(compgen -W "zsh bash fish powershell" -- "${cur}") )
    return 0
  fi

  if [[ ${cur} == -* ]]; then
    COMPREPLY=( $(compgen -W "${flags}" -- "${cur}") )
  fi
}

complete -F _rbxtest_completions rbxtest
"#;

const FISH_COMPLETIONS: &str = r#"complete -c rbxtest -f
complete -c rbxtest -n "__fish_use_subcommand" -a "run" -d "Run tests in the terminal"
complete -c rbxtest -n "__fish_use_subcommand" -a "ui" -d "Open interactive TUI dashboard"
complete -c rbxtest -n "__fish_use_subcommand" -a "bench" -d "Run Luau microbenchmarks"
complete -c rbxtest -n "__fish_use_subcommand" -a "mutate" -d "Run parallel mutation testing"
complete -c rbxtest -n "__fish_use_subcommand" -a "mcp" -d "Start MCP stdio server"
complete -c rbxtest -n "__fish_use_subcommand" -a "doctor" -d "Inspect project health"
complete -c rbxtest -n "__fish_use_subcommand" -a "completions" -d "Generate shell completions"
complete -c rbxtest -n "__fish_use_subcommand" -a "init" -d "Scaffold starter spec and types"
complete -c rbxtest -n "__fish_seen_subcommand_from completions" -a "zsh bash fish powershell"
complete -c rbxtest -s c -l coverage -d "Collect native Luau VM line coverage"
complete -c rbxtest -s w -l watch -d "Watch files and rerun on save"
complete -c rbxtest -s u -l update -d "Update snapshot files (.snap)"
complete -c rbxtest -l ai -d "Compact Markdown report for AI assistants"
complete -c rbxtest -l json -d "Output JSON"
complete -c rbxtest -l cloud -d "Dispatch Studio-only tests to Roblox Open Cloud"
complete -c rbxtest -l cloud-dry-run -d "Preview Open Cloud payload without calling API"
complete -c rbxtest -l html -d "Write self-contained interactive HTML report"
complete -c rbxtest -l timeout -d "Per-test wall-clock timeout in ms (0 disables)"
complete -c rbxtest -l max-memory-mb -d "Per-test Luau heap limit in MB (0 disables)"
complete -c rbxtest -l repeat -d "Repeat test suite N times to detect flaky tests"
complete -c rbxtest -l shuffle -d "Randomize spec and test case order"
complete -c rbxtest -l seed -d "Deterministic RNG seed for --shuffle"
"#;

const POWERSHELL_COMPLETIONS: &str = r#"Register-ArgumentCompleter -Native -CommandName rbxtest -ScriptBlock {
    param($wordToComplete, $commandAst, $cursorPosition)
    $commands = @('run','ui','bench','mutate','mcp','doctor','completions','init','--coverage','--watch','--update','--ai','--json','--cloud','--cloud-dry-run','--html','--timeout','--max-memory-mb','--repeat','--shuffle','--seed','--help','--version')
    $commands | Where-Object { $_ -like "$wordToComplete*" } | ForEach-Object {
        [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_)
    }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_completion_scripts_for_all_shells() {
        let required = [
            "html",
            "timeout",
            "max-memory-mb",
            "repeat",
            "shuffle",
            "seed",
        ];
        let zsh = generate_completions(ShellKind::Zsh);
        let bash = generate_completions(ShellKind::Bash);
        let fish = generate_completions(ShellKind::Fish);
        let ps = generate_completions(ShellKind::Powershell);
        assert!(zsh.contains("#compdef rbxtest"));
        assert!(bash.contains("complete -F"));
        assert!(fish.contains("complete -c rbxtest"));
        assert!(ps.contains("Register-ArgumentCompleter"));
        for flag in required {
            assert!(zsh.contains(flag), "zsh missing {flag}");
            assert!(bash.contains(flag), "bash missing {flag}");
            assert!(fish.contains(flag), "fish missing {flag}");
            assert!(ps.contains(flag), "powershell missing {flag}");
        }
    }
}
