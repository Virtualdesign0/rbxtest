use crate::config::CloudConfig;
use crate::diagnose::FailureKind;
use crate::reporter::RunSummary;
use anyhow::{Context, Result};
use owo_colors::OwoColorize;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const OPEN_CLOUD_BASE: &str = "https://apis.roblox.com/cloud/v2";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudExecutionPlan {
    pub endpoint: String,
    pub universe_id: u64,
    pub place_id: u64,
    pub timeout_secs: u64,
    pub sandbox_files: Vec<String>,
    pub script: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudExecutionOutcome {
    pub state: String,
    pub task_path: Option<String>,
    pub logs: Vec<String>,
    pub error: Option<String>,
    pub passed: bool,
}

pub fn build_hybrid_plan(
    summary: &RunSummary,
    universe_id: u64,
    place_id: u64,
    timeout_secs: u64,
) -> CloudExecutionPlan {
    let mut files = BTreeSet::new();
    for diag in &summary.diagnostics {
        if diag.kind == FailureKind::SandboxLimit {
            files.insert(diag.file.clone());
        }
    }
    let sandbox_files: Vec<String> = files.into_iter().collect();
    let endpoint = format!(
        "{OPEN_CLOUD_BASE}/universes/{universe_id}/places/{place_id}/luau-execution-session-tasks"
    );
    let script = build_open_cloud_script(&sandbox_files);

    CloudExecutionPlan {
        endpoint,
        universe_id,
        place_id,
        timeout_secs,
        sandbox_files,
        script,
    }
}

pub fn resolve_cloud_settings(
    workspace_root: &Path,
    cfg: Option<&CloudConfig>,
    cli_universe: Option<u64>,
    cli_place: Option<u64>,
) -> (Option<u64>, Option<u64>, Option<String>, u64) {
    let env_map = read_dotenv(workspace_root);

    let universe_id = cli_universe
        .or_else(|| cfg.and_then(|c| c.universe_id))
        .or_else(|| {
            std::env::var("ROBLOX_UNIVERSE_ID")
                .ok()
                .or_else(|| env_map.get("ROBLOX_UNIVERSE_ID").cloned())
                .and_then(|v| v.parse::<u64>().ok())
        });

    let place_id = cli_place
        .or_else(|| cfg.and_then(|c| c.place_id))
        .or_else(|| {
            std::env::var("ROBLOX_PLACE_ID")
                .ok()
                .or_else(|| env_map.get("ROBLOX_PLACE_ID").cloned())
                .and_then(|v| v.parse::<u64>().ok())
        });

    let key_var = cfg
        .and_then(|c| c.api_key_env.as_deref())
        .filter(|name| {
            name.starts_with("ROBLOX_")
                && name
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        })
        .unwrap_or("ROBLOX_OPEN_CLOUD_API_KEY");

    let api_key = std::env::var(key_var)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| env_map.get(key_var).cloned())
        .or_else(|| env_map.get("ROBLOX_API_KEY").cloned());

    let timeout_secs = cfg.and_then(|c| c.timeout_secs).unwrap_or(60).clamp(5, 300);

    (universe_id, place_id, api_key, timeout_secs)
}

pub fn run_hybrid_cloud(
    workspace_root: &Path,
    summary: &RunSummary,
    cfg: Option<&CloudConfig>,
    cli_universe: Option<u64>,
    cli_place: Option<u64>,
    dry_run: bool,
    json_output: bool,
) -> Result<bool> {
    let (universe_opt, place_opt, api_key_opt, timeout_secs) =
        resolve_cloud_settings(workspace_root, cfg, cli_universe, cli_place);

    let universe_id = universe_opt.unwrap_or(0);
    let place_id = place_opt.unwrap_or(0);
    let plan = build_hybrid_plan(summary, universe_id, place_id, timeout_secs);

    if plan.sandbox_files.is_empty() {
        if !json_output {
            println!(
                "\n {} {}",
                " CLOUD ".on_cyan().black().bold(),
                "0 Studio-only [SANDBOX] suites — nothing to dispatch to Roblox Open Cloud."
                    .green()
            );
        }
        return Ok(true);
    }

    if dry_run {
        if json_output {
            println!("{}", serde_json::to_string_pretty(&plan)?);
        } else {
            println!(
                "\n {} {}",
                " CLOUD DRY-RUN ".on_cyan().black().bold(),
                format!(
                    "{} Studio-only suite(s) queued for Roblox Open Cloud Luau Execution v2",
                    plan.sandbox_files.len()
                )
                .cyan()
            );
            println!("   {} {}", "POST".dimmed(), plan.endpoint.bold());
            for f in &plan.sandbox_files {
                println!("   {} {}", "·".cyan(), f);
            }
            println!(
                "   {} {}",
                "Key:".dimmed(),
                if api_key_opt.is_some() {
                    "detected".green().to_string()
                } else {
                    "not set (set ROBLOX_OPEN_CLOUD_API_KEY to execute live)"
                        .yellow()
                        .to_string()
                }
            );
        }
        return Ok(true);
    }

    if universe_id == 0 || place_id == 0 {
        anyhow::bail!(
            "Open Cloud --cloud requires --universe-id and --place-id (or [cloud] in rbxtest.toml / ROBLOX_UNIVERSE_ID & ROBLOX_PLACE_ID)"
        );
    }
    let Some(api_key) = api_key_opt else {
        anyhow::bail!(
            "Open Cloud API key not found (set ROBLOX_OPEN_CLOUD_API_KEY in env or .env)"
        );
    };

    let outcome = execute_open_cloud_task(&plan, &api_key)?;
    if json_output {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        let badge = if outcome.passed {
            " CLOUD PASS ".on_green().black().bold().to_string()
        } else {
            " CLOUD FAIL ".on_red().white().bold().to_string()
        };
        println!("\n {badge} state={}", outcome.state.bold());
        for line in &outcome.logs {
            println!("   {line}");
        }
        if let Some(err) = &outcome.error {
            println!("   {} {}", "✗".red().bold(), err.red());
        }
    }

    Ok(outcome.passed)
}

fn execute_open_cloud_task(
    plan: &CloudExecutionPlan,
    api_key: &str,
) -> Result<CloudExecutionOutcome> {
    let body = json!({
        "script": plan.script,
        "timeout": format!("{}s", plan.timeout_secs),
    });
    let created = curl_json(
        "POST",
        &plan.endpoint,
        api_key,
        Some(&body.to_string()),
        plan.timeout_secs.max(15),
    )?;
    let raw_task_path = created.get("path").and_then(Value::as_str);
    let Some(task_path_raw) = raw_task_path else {
        let err_msg = created
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Open Cloud did not return a task path")
            .to_string();
        return Ok(CloudExecutionOutcome {
            state: "FAILED".to_string(),
            task_path: None,
            logs: Vec::new(),
            error: Some(err_msg),
            passed: false,
        });
    };
    let task_path = validate_open_cloud_task_path(task_path_raw, plan.universe_id, plan.place_id)?;

    let poll_url = format!("{OPEN_CLOUD_BASE}/{task_path}");
    let deadline = Instant::now() + Duration::from_secs(plan.timeout_secs + 15);
    let mut final_state = "TIMEOUT".to_string();
    let mut final_err = None;
    let mut script_failed = false;
    let mut reached_terminal = false;

    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1200));
        let status_json = curl_json("GET", &poll_url, api_key, None, 30)?;
        final_state = status_json
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("UNKNOWN")
            .to_string();

        if final_state == "COMPLETE" || final_state == "FAILED" {
            reached_terminal = true;
            final_err = status_json
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .map(ToString::to_string);
            if let Some(failed_count) = status_json
                .get("output")
                .and_then(|o| o.get("results"))
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|v| v.get("failed"))
                .and_then(Value::as_u64)
                && failed_count > 0
            {
                script_failed = true;
                if final_err.is_none() {
                    final_err = Some(format!("{failed_count} Open Cloud suite(s) failed"));
                }
            }
            break;
        }
    }

    if !reached_terminal {
        final_state = "TIMEOUT".to_string();
        final_err = Some(format!(
            "Open Cloud task timed out after {}s waiting for completion",
            plan.timeout_secs + 15
        ));
    }

    let logs_url = format!("{OPEN_CLOUD_BASE}/{task_path}/logs");
    let logs = match curl_json("GET", &logs_url, api_key, None, 30) {
        Ok(val) => val
            .get("luauExecutionSessionTaskLogs")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|entry| entry.get("messages").and_then(Value::as_array))
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };

    let passed = final_state == "COMPLETE" && final_err.is_none() && !script_failed;
    Ok(CloudExecutionOutcome {
        state: final_state,
        task_path: Some(task_path.to_string()),
        logs,
        error: final_err,
        passed,
    })
}

pub fn validate_open_cloud_task_path(
    task_path: &str,
    universe_id: u64,
    place_id: u64,
) -> Result<&str> {
    let expected_prefix =
        format!("universes/{universe_id}/places/{place_id}/luau-execution-session-tasks/");
    let Some(suffix) = task_path.strip_prefix(&expected_prefix) else {
        anyhow::bail!("Open Cloud returned unexpected task path prefix");
    };
    if suffix.is_empty()
        || task_path.contains("..")
        || task_path.contains('?')
        || task_path.contains('#')
        || !task_path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/'))
    {
        anyhow::bail!("Open Cloud returned invalid task path characters");
    }
    Ok(task_path)
}

fn ensure_no_control_chars(value: &str, field: &str) -> Result<()> {
    if value
        .chars()
        .any(|c| c == '\r' || c == '\n' || c == '\0' || c.is_ascii_control())
    {
        anyhow::bail!("Invalid control character in Open Cloud {field}");
    }
    Ok(())
}

fn redact_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        text.to_string()
    } else {
        text.replace(secret, "[REDACTED]")
    }
}

pub fn escape_curl_config_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' => {}
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

pub fn build_curl_config(
    method: &str,
    url: &str,
    api_key: &str,
    body: Option<&str>,
) -> Result<String> {
    ensure_no_control_chars(method, "HTTP method")?;
    ensure_no_control_chars(url, "URL")?;
    ensure_no_control_chars(api_key, "API key")?;
    if !url.starts_with("https://apis.roblox.com/") {
        anyhow::bail!("Open Cloud request URL must target https://apis.roblox.com/");
    }
    let mut cfg = String::new();
    cfg.push_str(&format!(
        "request = \"{}\"\n",
        escape_curl_config_value(method)
    ));
    cfg.push_str(&format!("url = \"{}\"\n", escape_curl_config_value(url)));
    cfg.push_str(&format!(
        "header = \"x-api-key: {}\"\n",
        escape_curl_config_value(api_key)
    ));
    cfg.push_str("header = \"Content-Type: application/json\"\n");
    if let Some(payload) = body {
        cfg.push_str(&format!(
            "data-raw = \"{}\"\n",
            escape_curl_config_value(payload)
        ));
    }
    Ok(cfg)
}

fn curl_json(
    method: &str,
    url: &str,
    api_key: &str,
    body: Option<&str>,
    max_time_secs: u64,
) -> Result<Value> {
    let config_stdin = build_curl_config(method, url, api_key, body)?;
    let mut child = Command::new("curl")
        .args([
            "-sS",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            &max_time_secs.to_string(),
            "-w",
            "\n%{http_code}",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Failed to execute `curl` for Roblox Open Cloud request")?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(config_stdin.as_bytes())
            .context("Failed to send Open Cloud request config to curl stdin")?;
    }

    let out = child
        .wait_with_output()
        .context("Failed while waiting for curl Open Cloud response")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!(
            "curl request to Open Cloud failed: {}",
            redact_secret(&stderr, api_key)
        );
    }

    let combined = String::from_utf8_lossy(&out.stdout);
    let (raw_body, status_code) = match combined.rsplit_once('\n') {
        Some((b, code_str)) => (b, code_str.trim().parse::<u16>().unwrap_or(0)),
        None => (combined.as_ref(), 0),
    };
    if status_code >= 400 {
        anyhow::bail!(
            "Open Cloud HTTP {status_code}: {}",
            redact_secret(raw_body, api_key)
        );
    }
    serde_json::from_str(raw_body).with_context(|| {
        format!(
            "Invalid Open Cloud JSON response (HTTP {status_code}): {}",
            redact_secret(raw_body, api_key)
        )
    })
}

pub fn build_open_cloud_script(files: &[String]) -> String {
    let quoted: Vec<String> = files
        .iter()
        .map(|f| {
            let escaped = f
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\r', "")
                .replace('\n', "\\n");
            format!("\t\"{escaped}\",")
        })
        .collect();
    format!(
        "local targets = {{\n{}\n}}\n\
local HttpService = game:GetService(\"HttpService\")\n\
local Players = game:GetService(\"Players\")\n\
local ReplicatedStorage = game:GetService(\"ReplicatedStorage\")\n\
local ServerScriptService = game:GetService(\"ServerScriptService\")\n\
local ServerStorage = game:GetService(\"ServerStorage\")\n\
local function stripExt(p)\n\
\treturn (string.gsub(p, \"%.luau?$\", \"\"))\n\
end\n\
local function walkFrom(root, segments)\n\
\tlocal cur = root\n\
\tfor i = 1, #segments do\n\
\t\tif cur == nil then return nil end\n\
\t\tcur = cur:FindFirstChild(segments[i])\n\
\tend\n\
\tif cur and cur:IsA(\"ModuleScript\") then return cur end\n\
\treturn nil\n\
end\n\
local function resolveModule(relPath)\n\
\tlocal clean = string.gsub(stripExt(relPath), \"\\\\\", \"/\")\n\
\tlocal parts = {{}}\n\
\tfor seg in string.gmatch(clean, \"[^/]+\") do\n\
\t\tif seg ~= \"init\" and seg ~= \".\" then table.insert(parts, seg) end\n\
\tend\n\
\tlocal found = walkFrom(ServerStorage, parts) or walkFrom(ServerScriptService, parts) or walkFrom(ReplicatedStorage, parts)\n\
\tif found then return found end\n\
\tlocal leaf = parts[#parts]\n\
\tif leaf then\n\
\t\tfor _, svc in ipairs({{ ServerStorage, ServerScriptService, ReplicatedStorage }}) do\n\
\t\t\tlocal candidate = svc:FindFirstChild(leaf, true)\n\
\t\t\tif candidate and candidate:IsA(\"ModuleScript\") then return candidate end\n\
\t\tend\n\
\tend\n\
\treturn nil\n\
end\n\
local function runSpecHarness(fn)\n\
\tlocal specPass, specFail = 0, 0\n\
\tlocal errs = {{}}\n\
\tlocal function runCase(name, body)\n\
\t\tlocal ok, err = xpcall(body, function(e) return tostring(e) end)\n\
\t\tif ok then specPass += 1 else specFail += 1 table.insert(errs, name .. \": \" .. tostring(err)) end\n\
\tend\n\
\tlocal env = setmetatable({{\n\
\t\tdescribe = function(_, body) body() end,\n\
\t\tit = runCase,\n\
\t\ttest = runCase,\n\
\t\tbeforeEach = function() end,\n\
\t\tafterEach = function() end,\n\
\t\tbeforeAll = function(body) body() end,\n\
\t\tafterAll = function() end,\n\
\t\texpect = function(actual)\n\
\t\t\tlocal m = {{}}\n\
\t\t\tfunction m.toBe(v) if actual ~= v then error(\"expected \" .. tostring(v) .. \", got \" .. tostring(actual), 2) end end\n\
\t\t\tfunction m.toEqual(v) if actual ~= v then error(\"expected \" .. tostring(v) .. \", got \" .. tostring(actual), 2) end end\n\
\t\t\tm.to = {{ equal = m.toBe, be = {{ ok = function() if not actual then error(\"expected truthy\", 2) end end }} }}\n\
\t\t\treturn m\n\
\t\tend,\n\
\t}}, {{ __index = getfenv() }})\n\
\tsetfenv(fn, env)\n\
\tlocal ok, err = xpcall(fn, function(e) return tostring(e) end)\n\
\tif not ok then specFail += 1 table.insert(errs, tostring(err)) end\n\
\treturn specFail == 0, specPass, specFail, table.concat(errs, \" | \")\n\
end\n\
local passed, failed = 0, 0\n\
local suites = {{}}\n\
for _, path in ipairs(targets) do\n\
\tlocal mod = resolveModule(path)\n\
\tif not mod then\n\
\t\tfailed += 1\n\
\t\tprint(\"[rbxtest cloud] FAIL \" .. path .. \" — ModuleScript not found in place\")\n\
\t\ttable.insert(suites, {{ path = path, ok = false, error = \"ModuleScript not found\" }})\n\
\telse\n\
\t\tlocal reqOk, exported = xpcall(require, function(e) return tostring(e) end, mod)\n\
\t\tif not reqOk or type(exported) ~= \"function\" then\n\
\t\t\tfailed += 1\n\
\t\t\tlocal msg = if not reqOk then tostring(exported) else \"module did not return a function\"\n\
\t\t\tprint(\"[rbxtest cloud] FAIL \" .. path .. \" — \" .. msg)\n\
\t\t\ttable.insert(suites, {{ path = path, ok = false, error = msg }})\n\
\t\telseif string.match(path, \"TestServer%.luau?$\") then\n\
\t\t\tlocal src = rawget(_G, \"Source\")\n\
\t\t\tlocal dispatcher = if type(src) == \"table\" and type(src.Packages) == \"table\" and type(src.Packages.Cmdr) == \"table\" then src.Packages.Cmdr.Dispatcher else nil\n\
\t\t\tlocal ctx = {{ Executor = Players:GetPlayers()[1], Dispatcher = dispatcher, Reply = function() end, SendEvent = function() end, BroadcastEvent = function() end }}\n\
\t\t\tlocal ok, res = xpcall(exported, function(e) return tostring(e) end, ctx)\n\
\t\t\tlocal hasFail = not ok or (type(res) == \"string\" and string.find(res, \"FAIL  \", 1, true) ~= nil)\n\
\t\t\tif hasFail then\n\
\t\t\t\tfailed += 1\n\
\t\t\t\tprint(\"[rbxtest cloud] FAIL \" .. path .. \" — \" .. tostring(res))\n\
\t\t\t\ttable.insert(suites, {{ path = path, ok = false, error = tostring(res) }})\n\
\t\t\telse\n\
\t\t\t\tpassed += 1\n\
\t\t\t\tprint(\"[rbxtest cloud] PASS \" .. path)\n\
\t\t\t\ttable.insert(suites, {{ path = path, ok = true }})\n\
\t\t\tend\n\
\t\telse\n\
\t\t\tlocal ok, sp, sf, err = runSpecHarness(exported)\n\
\t\t\tif ok then\n\
\t\t\t\tpassed += 1\n\
\t\t\t\tprint(\"[rbxtest cloud] PASS \" .. path .. \" (\" .. sp .. \" passed)\")\n\
\t\t\t\ttable.insert(suites, {{ path = path, ok = true, passed = sp }})\n\
\t\t\telse\n\
\t\t\t\tfailed += 1\n\
\t\t\t\tprint(\"[rbxtest cloud] FAIL \" .. path .. \" — \" .. err)\n\
\t\t\t\ttable.insert(suites, {{ path = path, ok = false, passed = sp, failed = sf, error = err }})\n\
\t\t\tend\n\
\t\tend\n\tend\n\
end\n\
local result = {{ total = #targets, passed = passed, failed = failed, suites = suites }}\n\
print(\"[rbxtest cloud] SUMMARY \" .. HttpService:JSONEncode(result))\n\
if failed > 0 then\n\
\terror(\"[rbxtest cloud] \" .. failed .. \"/\" .. #targets .. \" suite(s) failed\", 0)\n\
end\n\
return result\n",
        quoted.join("\n")
    )
}

fn read_dotenv(workspace_root: &Path) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    let Ok(raw) = fs::read_to_string(workspace_root.join(".env")) else {
        return map;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().to_string();
            let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
            if !key.is_empty() && !val.is_empty() {
                map.insert(key, val);
            }
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnose::FailureDiagnostic;

    #[test]
    fn builds_open_cloud_v2_plan_only_for_sandbox_limited_files() {
        let summary = RunSummary {
            files: Vec::new(),
            total_duration_ms: 10.0,
            passed: 10,
            failed: 2,
            skipped: 0,
            diagnostics: vec![
                FailureDiagnostic {
                    file: "tests/RealBug.spec.luau".to_string(),
                    suite: "S".to_string(),
                    test_name: "bug".to_string(),
                    kind: FailureKind::Assertion,
                    message: "Expected 1".to_string(),
                    source_file: None,
                    line: None,
                    code_frame: Vec::new(),
                    diff_lines: Vec::new(),
                    hint: None,
                    rerun_cmd: String::new(),
                },
                FailureDiagnostic {
                    file: "Source/PollTestServer.luau".to_string(),
                    suite: "poll".to_string(),
                    test_name: "cmdr".to_string(),
                    kind: FailureKind::SandboxLimit,
                    message: "EvaluateAndRun".to_string(),
                    source_file: None,
                    line: None,
                    code_frame: Vec::new(),
                    diff_lines: Vec::new(),
                    hint: None,
                    rerun_cmd: String::new(),
                },
            ],
            coverage: None,
            flakiness: None,
        };

        let plan = build_hybrid_plan(&summary, 123456, 789012, 45);
        assert_eq!(
            plan.endpoint,
            "https://apis.roblox.com/cloud/v2/universes/123456/places/789012/luau-execution-session-tasks"
        );
        assert_eq!(plan.sandbox_files, vec!["Source/PollTestServer.luau"]);
        assert!(plan.script.contains("Source/PollTestServer.luau"));
        assert!(plan.script.contains("xpcall"));
        assert!(plan.script.contains("resolveModule"));
        assert!(plan.script.contains("SUMMARY"));
    }

    #[test]
    fn curl_config_escapes_secrets_and_prevents_directive_injection() {
        assert!(
            build_curl_config(
                "POST",
                "https://apis.roblox.com/cloud/v2/test",
                "secret\"key\ninjected = true\\end",
                Some("{\"a\":\"b\"}"),
            )
            .is_err()
        );
        assert!(build_curl_config("POST", "https://evil.example/steal", "secret", None).is_err());
        let cfg = build_curl_config(
            "POST",
            "https://apis.roblox.com/cloud/v2/test",
            "secret\"key\\end",
            Some("{\"a\":\"b\"}"),
        )
        .unwrap_or_default();
        assert!(cfg.contains("request = \"POST\""));
        assert!(cfg.contains("secret\\\"key\\\\end"));
        assert!(cfg.contains("data-raw = \"{\\\"a\\\":\\\"b\\\"}\""));
    }

    #[test]
    fn validates_open_cloud_task_path_and_api_key_env_restriction() {
        assert!(
            validate_open_cloud_task_path(
                "universes/123/places/456/luau-execution-session-tasks/abc_123-def",
                123,
                456
            )
            .is_ok()
        );
        assert!(
            validate_open_cloud_task_path(
                "universes/123/places/456/luau-execution-session-tasks/../other",
                123,
                456
            )
            .is_err()
        );
        assert!(
            validate_open_cloud_task_path(
                "universes/999/places/456/luau-execution-session-tasks/abc",
                123,
                456
            )
            .is_err()
        );
        assert!(
            validate_open_cloud_task_path(
                "universes/123/places/456/luau-execution-session-tasks/abc?x=1",
                123,
                456
            )
            .is_err()
        );

        let temp = std::env::temp_dir().join("rbxtest_unit_cloud_env_guard");
        let _ = fs::remove_dir_all(&temp);
        let _ = fs::create_dir_all(&temp);
        let _ = fs::write(temp.join(".env"), "GITHUB_TOKEN=ghp_should_not_be_used\n");
        let cfg = CloudConfig {
            universe_id: Some(1),
            place_id: Some(2),
            api_key_env: Some("GITHUB_TOKEN".to_string()),
            timeout_secs: Some(30),
        };
        let (_, _, api_key, _) = resolve_cloud_settings(&temp, Some(&cfg), None, None);
        assert!(api_key.is_none());
        let _ = fs::remove_dir_all(&temp);
    }
}
