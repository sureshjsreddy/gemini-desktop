use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct AgyPluginHookEntry {
    pub event: String,
    pub command: String,
    #[serde(rename = "hookName", default, skip_serializing_if = "Option::is_none")]
    pub hook_name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawAgyPluginHook {
    Entry(AgyPluginHookEntry),
    Name(#[allow(dead_code)] String),
}

fn deserialize_plugin_hooks<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<AgyPluginHookEntry>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw: Option<Vec<RawAgyPluginHook>> = Option::deserialize(deserializer)?;
    let Some(items) = raw else {
        return Ok(None);
    };
    let entries: Vec<AgyPluginHookEntry> = items
        .into_iter()
        .filter_map(|item| match item {
            RawAgyPluginHook::Entry(entry) => Some(entry),
            // `agy plugin list --json` emits hook group names as strings (e.g. "akbo-central-pool-sync");
            // full command entries are enriched from hooks.json via `parse_plugin_hooks_json`.
            RawAgyPluginHook::Name(_) => None,
        })
        .collect();
    if entries.is_empty() {
        Ok(None)
    } else {
        Ok(Some(entries))
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgyPluginInfo {
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(rename = "displayName", default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub skills: Option<Vec<String>>,
    #[serde(default)]
    pub rules: Option<Vec<String>>,
    #[serde(rename = "mcpServers", default)]
    pub mcp_servers: Option<Vec<String>>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default, deserialize_with = "deserialize_plugin_hooks")]
    pub hooks: Option<Vec<AgyPluginHookEntry>>,
    #[serde(rename = "needsReview", default)]
    pub needs_review: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AkboPoolConfig {
    #[serde(rename = "centralPoolDir")]
    pub central_pool_dir: String,
    #[serde(rename = "stageOnly")]
    pub stage_only: bool,
    #[serde(rename = "cliOnlyMode", default)]
    pub cli_only_mode: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AkboCliInstallStatus {
    pub local_installed: bool,
    pub local_version: Option<String>,
    pub global_akbo_available: bool,
    pub plugin_dir: String,
    #[serde(default)]
    pub standalone_installed: bool,
    #[serde(default)]
    pub standalone_version: Option<String>,
    #[serde(default)]
    pub standalone_dir: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgyPluginOpResult {
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CreateCustomPluginRequest {
    pub name: String,
    #[serde(rename = "displayName", default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(rename = "includeSkill", default)]
    pub include_skill: bool,
    #[serde(rename = "skillName", default)]
    pub skill_name: Option<String>,
    #[serde(rename = "includeMcp", default)]
    pub include_mcp: bool,
    #[serde(rename = "includeRules", default)]
    pub include_rules: bool,
    #[serde(rename = "includeAgent", default)]
    pub include_agent: bool,
    #[serde(rename = "agentName", default)]
    pub agent_name: Option<String>,
}

fn sanitize_plugin_name(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// Returns `true` when `candidate` resolves (following symlinks/junctions) inside `root`.
pub fn is_path_confined_to_root(candidate: &std::path::Path, root: &std::path::Path) -> bool {
    let (Ok(canon_root), Ok(canon_cand)) = (std::fs::canonicalize(root), std::fs::canonicalize(candidate)) else {
        return false;
    };
    canon_cand.starts_with(&canon_root)
}

/// Validates a plugin `logo` URL, allowing only `https://` URLs with a valid host,
/// no embedded credentials, and no whitespace or control characters (`agy 1.6.1`).
pub fn sanitize_plugin_logo_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("https://") {
        return None;
    }
    let rest = &trimmed["https://".len()..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = if authority.starts_with('[') {
        authority.split(']').next().unwrap_or("").trim_start_matches('[')
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.is_empty() {
        return None;
    }
    Some(trimmed.to_string())
}

fn push_hook_items_from_array(
    out: &mut Vec<AgyPluginHookEntry>,
    event: &str,
    arr: &[serde_json::Value],
    hook_name: Option<&str>,
) {
    for item in arr {
        if let Some(cmd) = item.get("command").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
            out.push(AgyPluginHookEntry {
                event: event.to_string(),
                command: cmd.to_string(),
                hook_name: hook_name.map(|s| s.to_string()),
            });
        } else if let Some(nested) = item.get("hooks").and_then(|v| v.as_array()) {
            push_hook_items_from_array(out, event, nested, hook_name);
        }
    }
}

/// Parses read-only hook commands from a plugin's `hooks.json` or `hooks/hooks.json`
/// (supporting both named-group Antigravity and Agent Plugins 1.1.0 portable formats).
pub fn parse_plugin_hooks_json(plugin_dir: &std::path::Path) -> Vec<AgyPluginHookEntry> {
    let candidates = [
        plugin_dir.join("hooks.json"),
        plugin_dir.join("hooks").join("hooks.json"),
    ];
    let mut entries = Vec::new();
    for path in candidates {
        if !path.is_file() || !is_path_confined_to_root(&path, plugin_dir) {
            continue;
        }
        let Ok(content) = crate::commands::read_file_with_retry(&path) else {
            continue;
        };
        let Ok(val) = crate::commands::parse_jsonc_value(&content) else {
            continue;
        };
        let Some(root_obj) = val.as_object() else {
            continue;
        };
        // Portable Agent Plugins 1.1.0 wrapper: { "hooks": { "PreToolUse": [ ... ] } }
        if let Some(hooks_obj) = root_obj.get("hooks").and_then(|v| v.as_object()) {
            for (event, ev_val) in hooks_obj {
                if let Some(arr) = ev_val.as_array() {
                    push_hook_items_from_array(&mut entries, event, arr, None);
                }
            }
            continue;
        }
        for (key, group_val) in root_obj {
            if let Some(arr) = group_val.as_array() {
                push_hook_items_from_array(&mut entries, key, arr, None);
            } else if let Some(group_obj) = group_val.as_object() {
                if group_obj.get("enabled").and_then(|v| v.as_bool()) == Some(false) {
                    continue;
                }
                for (event, ev_val) in group_obj {
                    if let Some(arr) = ev_val.as_array() {
                        push_hook_items_from_array(&mut entries, event, arr, Some(key.as_str()));
                    }
                }
            }
        }
        if !entries.is_empty() {
            break;
        }
    }
    entries
}

pub fn parse_agy_plugin_list_json(raw: &str) -> Result<Vec<AgyPluginInfo>, String> {
    serde_json::from_str(crate::commands::strip_utf8_bom(raw.trim()))
        .map_err(|e| format!("Failed to parse agy plugin list JSON: {}", e))
}

pub fn list_agy_plugins_internal() -> Result<Vec<AgyPluginInfo>, String> {
    let bin = match crate::process_manager::find_agy_executable() {
        Some(p) => p,
        None => return Ok(Vec::new()),
    };

    let output = crate::process_manager::ProcessSupervisor::build_cli_command(
        &bin,
        &["plugin", "list", "--json"],
    )
    .output();

    let out = output.map_err(|e| format!("Failed to execute agy plugin list: {}", e))?;

    if !out.status.success() {
        let err_text = String::from_utf8_lossy(&out.stderr);
        return Err(format!("agy plugin list exited with error: {}", err_text));
    }

    let json_text = String::from_utf8_lossy(&out.stdout);
    let mut plugins = parse_agy_plugin_list_json(&json_text)?;

    // Enrich each plugin with JSONC-safe metadata & read-only hook inspection confined to plugin root
    for plugin in &mut plugins {
        plugin.logo = plugin.logo.as_deref().and_then(sanitize_plugin_logo_url);
        if let Some(ref path_str) = plugin.path {
            let plugin_dir = PathBuf::from(path_str);
            let manifest_path = plugin_dir.join("plugin.json");
            if manifest_path.is_file() && is_path_confined_to_root(&manifest_path, &plugin_dir) {
                if let Ok(manifest_content) = crate::commands::read_file_with_retry(&manifest_path) {
                    if let Ok(val) = crate::commands::parse_jsonc_value(&manifest_content) {
                        if plugin.display_name.is_none() {
                            plugin.display_name = val.get("displayName")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                        }
                        if plugin.description.is_none() {
                            plugin.description = val.get("description")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                        }
                        if plugin.version.is_none() {
                            plugin.version = val.get("version")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                        }
                        if plugin.logo.is_none() {
                            plugin.logo = val.get("logo")
                                .and_then(|v| v.as_str())
                                .and_then(sanitize_plugin_logo_url);
                        }
                    }
                }
            }
            if plugin.hooks.as_deref().unwrap_or_default().is_empty() {
                let parsed_hooks = parse_plugin_hooks_json(&plugin_dir);
                if !parsed_hooks.is_empty() {
                    plugin.hooks = Some(parsed_hooks);
                }
            }
        }
    }

    Ok(plugins)
}

pub fn toggle_agy_plugin_internal(name: &str, enabled: bool) -> Result<AgyPluginOpResult, String> {
    let bin = match crate::process_manager::find_agy_executable() {
        Some(p) => p,
        None => {
            return Ok(AgyPluginOpResult {
                success: false,
                message: "Antigravity CLI (agy) executable not found.".to_string(),
            });
        }
    };

    let trimmed_name = name.trim();
    if !is_safe_plugin_target_identifier(trimmed_name) {
        return Err(format!("Invalid plugin name: {}", name));
    }

    let action = if enabled { "enable" } else { "disable" };
    let output = crate::process_manager::ProcessSupervisor::build_cli_command(
        &bin,
        &["plugin", action, trimmed_name],
    )
    .output();

    let out = output.map_err(|e| format!("Failed to execute agy plugin {}: {}", action, e))?;
    let stdout = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stdout))
        .trim()
        .to_string();
    let stderr = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stderr))
        .trim()
        .to_string();

    if out.status.success() {
        Ok(AgyPluginOpResult {
            success: true,
            message: if stdout.is_empty() {
                format!("Plugin '{}' {}d successfully.", name, action)
            } else {
                stdout
            },
        })
    } else {
        Ok(AgyPluginOpResult {
            success: false,
            message: if stderr.is_empty() {
                format!("Failed to {} plugin '{}'.", action, name)
            } else {
                stderr
            },
        })
    }
}

pub fn get_akbo_pool_config_internal() -> Result<AkboPoolConfig, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let config_file = PathBuf::from(&home).join(".gemini").join("config").join("akbo_pool.json");
    let default_pool = PathBuf::from(&home).join(".akb").join("central-pool").to_string_lossy().to_string();

    if config_file.exists() {
        if let Ok(content) = std::fs::read_to_string(&config_file) {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(crate::commands::strip_utf8_bom(&content)) {
                let pool_dir = parsed.get("centralPoolDir")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&default_pool)
                    .to_string();
                let stage_only = parsed.get("stageOnly")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let cli_only_mode = parsed.get("cliOnlyMode")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                return Ok(AkboPoolConfig {
                    central_pool_dir: pool_dir,
                    stage_only,
                    cli_only_mode,
                });
            }
        }
    }

    Ok(AkboPoolConfig {
        central_pool_dir: default_pool,
        stage_only: true,
        cli_only_mode: false,
    })
}

fn sync_akbo_mcp_config_file(plugin_dir: &std::path::Path, cli_only_mode: bool) -> Result<(), String> {
    let mcp_path = plugin_dir.join("mcp_config.json");
    if cli_only_mode {
        if mcp_path.exists() {
            std::fs::remove_file(&mcp_path)
                .map_err(|e| format!("Failed to remove mcp_config.json in CLI-only mode: {}", e))?;
        }
        return Ok(());
    }

    let mcp = serde_json::json!({
        "mcpServers": {
            "akbo": {
                "command": "node",
                "args": ["mcp.cjs"]
            }
        }
    });
    let mcp_str = serde_json::to_string_pretty(&mcp)
        .map_err(|e| format!("Failed to serialize mcp_config.json: {}", e))?;
    std::fs::write(&mcp_path, mcp_str)
        .map_err(|e| format!("Failed to write mcp_config.json: {}", e))
}

pub fn save_akbo_pool_config_internal(config: &AkboPoolConfig) -> Result<AgyPluginOpResult, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "Could not determine user home directory".to_string())?;
    let home_path = PathBuf::from(&home);
    let config_dir = home_path.join(".gemini").join("config");
    let _ = std::fs::create_dir_all(&config_dir);
    let config_file = config_dir.join("akbo_pool.json");

    let payload = serde_json::json!({
        "centralPoolDir": config.central_pool_dir,
        "stageOnly": config.stage_only,
        "cliOnlyMode": config.cli_only_mode
    });

    let json_str = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Failed to serialize akbo pool config: {}", e))?;
    std::fs::write(&config_file, json_str)
        .map_err(|e| format!("Failed to write akbo pool config: {}", e))?;

    let plugin_dir = config_dir.join("plugins").join("akbo");
    if plugin_dir.is_dir() {
        sync_akbo_mcp_config_file(&plugin_dir, config.cli_only_mode)?;
    }

    Ok(AgyPluginOpResult {
        success: true,
        message: "AKBO central knowledge pool configuration saved successfully.".to_string(),
    })
}

pub const AKBO_CLI_VERSION: &str = "4.0.0";

pub fn read_akbo_pkg_version(pkg_dir: &std::path::Path) -> Option<String> {
    if !pkg_dir.join("dist").join("cli.js").is_file() {
        return None;
    }
    let raw = std::fs::read_to_string(pkg_dir.join("package.json")).ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
    parsed
        .get("version")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

pub fn is_akbo_cli_outdated(installed: &str, target: &str) -> bool {
    let parse_ver = |v: &str| -> Option<(u64, u64, u64)> {
        let core = v.trim().trim_start_matches('v').split('-').next()?;
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
        let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
        Some((major, minor, patch))
    };
    match (parse_ver(installed), parse_ver(target)) {
        (Some(cur), Some(req)) => cur < req,
        _ => false,
    }
}

pub fn run_npm_install_akbo_cli(
    prefix_dir: &std::path::Path,
    job_assigner: Option<crate::process_manager::JobAssigner>,
    target_label: &str,
) -> Result<AgyPluginOpResult, String> {
    std::fs::create_dir_all(prefix_dir)
        .map_err(|e| format!("Failed to create target directory {:?}: {}", prefix_dir, e))?;
    let prefix_str = prefix_dir.to_string_lossy().to_string();
    let pkg_spec = format!("akbo-cli@{}", AKBO_CLI_VERSION);
    let npm_args = [
        "install",
        "--prefix",
        &prefix_str,
        "--no-save",
        "--no-package-lock",
        "--no-audit",
        "--no-fund",
        &pkg_spec,
    ];
    let npm_bin = crate::process_manager::find_binary_by_name("npm").unwrap_or_else(|| {
        PathBuf::from(if cfg!(target_os = "windows") { "npm.cmd" } else { "npm" })
    });
    let mut cmd = crate::process_manager::ProcessSupervisor::build_cli_command(&npm_bin, &npm_args);
    cmd.current_dir(prefix_dir);
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    let exec = crate::commands::headless_ai::run_command_supervised(
        job_assigner,
        cmd,
        None,
        std::time::Duration::from_secs(180),
        "npm install akbo-cli",
    )?;

    let stdout = crate::commands::strip_ansi_and_control_chars(&exec.stdout)
        .trim()
        .to_string();
    let stderr = crate::commands::strip_ansi_and_control_chars(&exec.stderr)
        .trim()
        .to_string();

    if exec.success {
        crate::process_manager::invalidate_cli_path_cache();
        Ok(AgyPluginOpResult {
            success: true,
            message: if stdout.is_empty() {
                format!("Installed {} {}.", pkg_spec, target_label)
            } else {
                format!("Installed {} {}. {}", pkg_spec, target_label, stdout)
            },
        })
    } else {
        Ok(AgyPluginOpResult {
            success: false,
            message: if !stderr.is_empty() {
                format!("Failed to install {} {}: {}", pkg_spec, target_label, stderr)
            } else {
                format!("npm install exited with code {:?}", exec.status_code)
            },
        })
    }
}

fn akbo_manifest_json() -> serde_json::Value {
    serde_json::json!({
        "name": "akbo",
        "displayName": "AKBO Knowledge Oracle & Central Memory Pool",
        "version": AKBO_CLI_VERSION,
        "description": "Embedded SQLite+FTS5 Codebase Knowledge Graph (node:sqlite), git-based incremental invalidation, fail-fast large-repo guard, --no-refresh read-only lookups, parallel WASM tree-sitter harvesting, lean always-on pointer + <5ms Stop hook (.pending), and No-MCP CLI fallback (--central, search, impact, pool-sync)."
    })
}

fn akbo_on_stop_script() -> &'static str {
    include_str!("../../resources/akbo/on-stop.cjs")
}

fn akbo_on_session_start_script() -> &'static str {
    include_str!("../../resources/akbo/on-session-start.cjs")
}

fn akbo_rules_markdown() -> &'static str {
    include_str!("../../resources/akbo/akbo-rules.md")
}

fn akbo_mcp_script() -> &'static str {
    include_str!("../../resources/akbo/mcp.cjs")
}

fn akbo_cli_script() -> &'static str {
    include_str!("../../resources/akbo/cli.cjs")
}

fn akbo_skill_markdown() -> &'static str {
    include_str!("../../resources/akbo/SKILL.md")
}

fn write_builtin_akbo_plugin_bundle(home_dir: &std::path::Path) -> Result<PathBuf, String> {
    let plugin_dir = home_dir
        .join(".gemini")
        .join("config")
        .join("plugins")
        .join("akbo");

    std::fs::create_dir_all(&plugin_dir)
        .map_err(|e| format!("Failed to create plugin directory {:?}: {}", plugin_dir, e))?;

    // Determine cliOnlyMode from home_dir/.gemini/config/akbo_pool.json if present
    let pool_config_dir = home_dir.join(".gemini").join("config");
    let pool_config_file = pool_config_dir.join("akbo_pool.json");
    let mut cli_only_mode = false;
    if pool_config_file.exists() {
        if let Ok(content) = std::fs::read_to_string(&pool_config_file) {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(crate::commands::strip_utf8_bom(&content)) {
                cli_only_mode = parsed.get("cliOnlyMode").and_then(|v| v.as_bool()).unwrap_or(false);
            }
        }
    }

    // 1. plugin.json (metadata only; skills, rules, hooks, and mcp_config are auto-discovered by agy)
    let manifest = akbo_manifest_json();
    let manifest_str = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("Failed to serialize plugin.json: {}", e))?;
    std::fs::write(plugin_dir.join("plugin.json"), manifest_str)
        .map_err(|e| format!("Failed to write plugin.json: {}", e))?;

    // 2. mcp.cjs & cli.cjs launchers
    std::fs::write(plugin_dir.join("mcp.cjs"), akbo_mcp_script())
        .map_err(|e| format!("Failed to write mcp.cjs: {}", e))?;
    std::fs::write(plugin_dir.join("cli.cjs"), akbo_cli_script())
        .map_err(|e| format!("Failed to write cli.cjs: {}", e))?;

    // 3. mcp_config.json (omitted when cliOnlyMode is true to eliminate preload noise under BAIC blocks)
    sync_akbo_mcp_config_file(&plugin_dir, cli_only_mode)?;

    // 4. hooks.json (SessionStart + Stop)
    let hooks = serde_json::json!({
        "akbo-central-pool-sync": {
            "enabled": true,
            "SessionStart": [
                {
                    "type": "command",
                    "command": "node ./hooks/on-session-start.cjs",
                    "timeout": 10
                }
            ],
            "Stop": [
                {
                    "type": "command",
                    "command": "node ./hooks/on-stop.cjs",
                    "timeout": 45
                }
            ]
        }
    });
    let hooks_str = serde_json::to_string_pretty(&hooks)
        .map_err(|e| format!("Failed to serialize hooks.json: {}", e))?;
    std::fs::write(plugin_dir.join("hooks.json"), hooks_str)
        .map_err(|e| format!("Failed to write hooks.json: {}", e))?;

    // 5. hooks/on-session-start.cjs & hooks/on-stop.cjs
    let hooks_dir = plugin_dir.join("hooks");
    std::fs::create_dir_all(&hooks_dir)
        .map_err(|e| format!("Failed to create hooks directory: {}", e))?;
    std::fs::write(hooks_dir.join("on-session-start.cjs"), akbo_on_session_start_script())
        .map_err(|e| format!("Failed to write on-session-start.cjs: {}", e))?;
    std::fs::write(hooks_dir.join("on-stop.cjs"), akbo_on_stop_script())
        .map_err(|e| format!("Failed to write on-stop.cjs: {}", e))?;

    // 6. rules/AGENTS.md
    let rules_dir = plugin_dir.join("rules");
    std::fs::create_dir_all(&rules_dir)
        .map_err(|e| format!("Failed to create rules directory: {}", e))?;
    std::fs::write(rules_dir.join("AGENTS.md"), akbo_rules_markdown())
        .map_err(|e| format!("Failed to write rules/AGENTS.md: {}", e))?;

    // 7. skills/akbo/SKILL.md
    let skill_dir = plugin_dir.join("skills").join("akbo");
    std::fs::create_dir_all(&skill_dir)
        .map_err(|e| format!("Failed to create skills directory: {}", e))?;
    std::fs::write(skill_dir.join("SKILL.md"), akbo_skill_markdown())
        .map_err(|e| format!("Failed to write skills/akbo/SKILL.md: {}", e))?;

    // 8. Ensure ~/.gemini/config/akbo_pool.json exists with stageOnly: true, cliOnlyMode: false by default
    let _ = std::fs::create_dir_all(&pool_config_dir);
    if !pool_config_file.exists() {
        let default_pool = home_dir.join(".akb").join("central-pool").to_string_lossy().to_string();
        let pool_payload = serde_json::json!({
            "centralPoolDir": default_pool,
            "stageOnly": true,
            "cliOnlyMode": false
        });
        if let Ok(pool_json) = serde_json::to_string_pretty(&pool_payload) {
            let _ = std::fs::write(&pool_config_file, pool_json);
        }
    }

    Ok(plugin_dir)
}

pub fn get_akbo_cli_status_for_roots(
    home_dir: &std::path::Path,
    standalone_tools_root: Option<&std::path::Path>,
) -> AkboCliInstallStatus {
    let plugin_dir = home_dir
        .join(".gemini")
        .join("config")
        .join("plugins")
        .join("akbo");
    let local_pkg_dir = plugin_dir.join("node_modules").join("akbo-cli");
    let local_cli = local_pkg_dir.join("dist").join("cli.js");
    let local_installed = local_cli.is_file();
    let local_version = read_akbo_pkg_version(&local_pkg_dir);

    let (standalone_installed, standalone_version, standalone_dir) = match standalone_tools_root {
        Some(tools_root) => {
            let standalone_prefix = tools_root.join("akbo-cli");
            let pkg_dir = standalone_prefix.join("node_modules").join("akbo-cli");
            let cli_js = pkg_dir.join("dist").join("cli.js");
            let installed = cli_js.is_file();
            let ver = read_akbo_pkg_version(&pkg_dir);
            (installed, ver, standalone_prefix.to_string_lossy().to_string())
        }
        None => (false, None, String::new()),
    };

    let global_akbo_available = crate::process_manager::find_binary_by_name("akbo").is_some();

    AkboCliInstallStatus {
        local_installed,
        local_version,
        global_akbo_available,
        plugin_dir: plugin_dir.to_string_lossy().to_string(),
        standalone_installed,
        standalone_version,
        standalone_dir,
    }
}

#[cfg(test)]
pub fn get_akbo_cli_status_for_home(home_dir: &std::path::Path) -> AkboCliInstallStatus {
    get_akbo_cli_status_for_roots(home_dir, None)
}

pub fn get_akbo_cli_status_internal() -> Result<AkboCliInstallStatus, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "Could not determine user home directory".to_string())?;
    let standalone_root = crate::commands::power_tools::local_tools_root_dir();
    Ok(get_akbo_cli_status_for_roots(
        PathBuf::from(&home).as_path(),
        Some(&standalone_root),
    ))
}

pub fn install_akbo_cli_local_internal(
    job_assigner: Option<crate::process_manager::JobAssigner>,
) -> Result<AgyPluginOpResult, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "Could not determine user home directory".to_string())?;
    let plugin_dir = write_builtin_akbo_plugin_bundle(PathBuf::from(&home).as_path())?;
    run_npm_install_akbo_cli(
        &plugin_dir,
        job_assigner,
        "locally inside the AKBO plugin for offline CLI & hook execution",
    )
}

pub fn install_builtin_akbo_plugin() -> Result<AgyPluginOpResult, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "Could not determine user home directory".to_string())?;

    write_builtin_akbo_plugin_bundle(PathBuf::from(&home).as_path())?;

    // Enable plugin
    let _ = toggle_agy_plugin_internal("akbo", true);

    Ok(AgyPluginOpResult {
        success: true,
        message: "AKBO Knowledge Oracle & Central Memory Pool plugin installed and enabled successfully.".to_string(),
    })
}

pub fn install_agy_plugin_internal(target: &str) -> Result<AgyPluginOpResult, String> {
    if target.trim().eq_ignore_ascii_case("akbo") {
        return install_builtin_akbo_plugin();
    }

    let bin = match crate::process_manager::find_agy_executable() {
        Some(p) => p,
        None => {
            return Ok(AgyPluginOpResult {
                success: false,
                message: "Antigravity CLI (agy) executable not found.".to_string(),
            });
        }
    };

    let output = crate::process_manager::ProcessSupervisor::build_cli_command(
        &bin,
        &["plugin", "install", target],
    )
    .output();

    let out = output.map_err(|e| format!("Failed to execute agy plugin install: {}", e))?;
    let stdout = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stdout))
        .trim()
        .to_string();
    let stderr = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stderr))
        .trim()
        .to_string();

    if out.status.success() {
        Ok(AgyPluginOpResult {
            success: true,
            message: if stdout.is_empty() {
                format!("Plugin '{}' installed successfully.", target)
            } else {
                stdout
            },
        })
    } else {
        Ok(AgyPluginOpResult {
            success: false,
            message: if stderr.is_empty() {
                format!("Failed to install plugin '{}'.", target)
            } else {
                stderr
            },
        })
    }
}

fn is_safe_plugin_dir_name(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty()
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains(':')
        && !trimmed.contains('\0')
        && !trimmed.contains("..")
}

/// Validates a plain plugin directory name (`my-plugin`) or `<plugin>@<marketplace>` selector.
fn is_safe_plugin_target_identifier(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.chars().any(|c| c.is_whitespace()) {
        return false;
    }
    if let Some((plugin_part, mp_part)) = trimmed.split_once('@') {
        !mp_part.contains('@')
            && is_safe_plugin_dir_name(plugin_part)
            && is_safe_plugin_dir_name(mp_part)
    } else {
        is_safe_plugin_dir_name(trimmed)
    }
}

pub fn uninstall_agy_plugin_internal(name: &str) -> Result<AgyPluginOpResult, String> {
    let trimmed_name = name.trim();
    if !is_safe_plugin_target_identifier(trimmed_name) {
        return Err(format!("Invalid plugin name for uninstall: {}", name));
    }

    let bin = match crate::process_manager::find_agy_executable() {
        Some(p) => p,
        None => {
            return Ok(AgyPluginOpResult {
                success: false,
                message: "Antigravity CLI (agy) executable not found.".to_string(),
            });
        }
    };

    let output = crate::process_manager::ProcessSupervisor::build_cli_command(
        &bin,
        &["plugin", "uninstall", trimmed_name],
    )
    .output();

    let out = output.map_err(|e| format!("Failed to execute agy plugin uninstall: {}", e))?;
    let stdout = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stdout))
        .trim()
        .to_string();
    let stderr = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stderr))
        .trim()
        .to_string();

    // Only clean local custom folder ~/.gemini/config/plugins/<name> when not @marketplace-qualified
    let mut custom_dir_removed = false;
    if !trimmed_name.contains('@') && is_safe_plugin_dir_name(trimmed_name) {
        if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
            let plugins_root = PathBuf::from(home).join(".gemini").join("config").join("plugins");
            let p_dir = plugins_root.join(trimmed_name);
            if p_dir.parent() == Some(plugins_root.as_path()) && p_dir.is_dir() {
                custom_dir_removed = std::fs::remove_dir_all(&p_dir).is_ok();
            }
        }
    }

    if out.status.success() || custom_dir_removed {
        Ok(AgyPluginOpResult {
            success: true,
            message: if stdout.is_empty() {
                format!("Plugin '{}' uninstalled successfully.", name)
            } else {
                stdout
            },
        })
    } else {
        Ok(AgyPluginOpResult {
            success: false,
            message: if stderr.is_empty() {
                if stdout.is_empty() {
                    format!("Failed to uninstall plugin '{}'.", name)
                } else {
                    stdout
                }
            } else {
                stderr
            },
        })
    }
}

pub fn create_custom_plugin_in_home(
    req: &CreateCustomPluginRequest,
    home_dir: &std::path::Path,
    enable_via_cli: bool,
) -> Result<AgyPluginOpResult, String> {
    let clean_name = sanitize_plugin_name(&req.name);
    if clean_name.is_empty() {
        return Err("Plugin name cannot be empty".to_string());
    }

    let plugin_dir = home_dir
        .join(".gemini")
        .join("config")
        .join("plugins")
        .join(&clean_name);

    if plugin_dir.exists() {
        return Err(format!("Plugin directory already exists: {:?}", plugin_dir));
    }

    std::fs::create_dir_all(&plugin_dir)
        .map_err(|e| format!("Failed to create plugin directory {:?}: {}", plugin_dir, e))?;

    let display_name = req.display_name.as_deref().unwrap_or(&clean_name);
    let description = req.description.as_deref().unwrap_or("Custom Antigravity plugin created with Gemini Desktop");

    // 1. Write plugin.json
    let manifest = serde_json::json!({
        "name": clean_name,
        "displayName": display_name,
        "version": "0.1.0",
        "description": description
    });

    let manifest_str = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("Failed to serialize plugin.json: {}", e))?;
    std::fs::write(plugin_dir.join("plugin.json"), manifest_str)
        .map_err(|e| format!("Failed to write plugin.json: {}", e))?;

    // 2. Write README.md
    let readme = format!("# {}\n\n{}\n\nCreated with Gemini Desktop Plugin Studio.\n", display_name, description);
    let _ = std::fs::write(plugin_dir.join("README.md"), readme);

    // 3. Include Skill if requested
    if req.include_skill {
        let skill_id = req.skill_name.as_deref().unwrap_or("custom-workflow");
        let clean_skill_id = sanitize_plugin_name(skill_id);
        let skill_dir = plugin_dir.join("skills").join(&clean_skill_id);
        let _ = std::fs::create_dir_all(&skill_dir);

        let skill_content = format!(
            "---\nname: {}\ndescription: {}\n---\n\n# {}\n\nInstructions and multi-step workflows for the agent.\n",
            clean_skill_id, description, display_name
        );
        let _ = std::fs::write(skill_dir.join("SKILL.md"), skill_content);
    }

    // 4. Include MCP configuration if requested
    if req.include_mcp {
        let mcp_content = serde_json::json!({
            "mcpServers": {}
        });
        if let Ok(mcp_str) = serde_json::to_string_pretty(&mcp_content) {
            let _ = std::fs::write(plugin_dir.join("mcp_config.json"), mcp_str);
        }
    }

    // 5. Include Agent Rules if requested
    if req.include_rules {
        let rules_dir = plugin_dir.join("rules");
        let _ = std::fs::create_dir_all(&rules_dir);
        let safe_desc = description.replace('\n', " ").trim().to_string();
        let rules_content = format!(
            "---\ntrigger: always_on\ndescription: {}\n---\n\n# Directives & Rules for {}\n\n- Adhere to project guidelines and security standards.\n",
            safe_desc, display_name
        );
        let _ = std::fs::write(rules_dir.join("AGENTS.md"), rules_content);
    }

    // 6. Include Specialist Agent if requested
    if req.include_agent {
        let agent_id = req.agent_name.as_deref().unwrap_or("assistant");
        let clean_agent_id = sanitize_plugin_name(agent_id);
        let agents_dir = plugin_dir.join("agents");
        let _ = std::fs::create_dir_all(&agents_dir);

        let agent_content = format!(
            "---\nname: {}\ndescription: Specialized subagent for {}\n---\n\nYou are a specialized assistant for {}.\n",
            clean_agent_id, display_name, display_name
        );
        let _ = std::fs::write(agents_dir.join(format!("{}.md", clean_agent_id)), agent_content);
    }

    if enable_via_cli {
        let _ = toggle_agy_plugin_internal(&clean_name, true);
    }

    Ok(AgyPluginOpResult {
        success: true,
        message: format!("Plugin '{}' created and enabled successfully at {:?}", clean_name, plugin_dir),
    })
}

pub fn create_custom_plugin_internal(req: &CreateCustomPluginRequest) -> Result<AgyPluginOpResult, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "Could not determine user home directory".to_string())?;
    create_custom_plugin_in_home(req, std::path::Path::new(&home), true)
}

// Tauri IPC Command wrappers

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AgyPluginComponentCounts {
    pub agents: u64,
    pub hooks: u64,
    pub mcp_servers: u64,
    pub rules: u64,
    pub sidecars: u64,
    pub skills: u64,
    pub themes: u64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AgyPluginValidationResult {
    pub success: bool,
    pub target: String,
    pub strict: bool,
    pub issues: Vec<String>,
    #[serde(default)]
    pub errors: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub agent_plugins_spec: Option<bool>,
    #[serde(default)]
    pub components: Option<AgyPluginComponentCounts>,
    pub raw_output: String,
}

fn push_unique(target: &mut Vec<String>, val: String) {
    if !target.iter().any(|existing| existing == &val) {
        target.push(val);
    }
}

pub fn parse_plugin_validation_output(
    target: &str,
    strict: bool,
    exit_success: bool,
    stdout: &str,
    stderr: &str,
) -> AgyPluginValidationResult {
    let clean_out = crate::commands::strip_ansi_and_control_chars(stdout);
    let clean_err = crate::commands::strip_ansi_and_control_chars(stderr);
    let trimmed_out = crate::commands::strip_utf8_bom(&clean_out).trim();
    let trimmed_err = clean_err.trim();

    if let Ok(json_val) = serde_json::from_str::<serde_json::Value>(trimmed_out) {
        let mut issues = Vec::new();
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let mut notes = Vec::new();

        for (key, default_sev) in [
            ("findings", "warning"),
            ("issues", "issue"),
            ("errors", "error"),
            ("warnings", "warning"),
            ("notes", "note"),
        ] {
            if let Some(arr) = json_val.get(key).and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        let s_trim = s.trim();
                        if !s_trim.is_empty() {
                            let formatted = format!("[{}] {}", default_sev, s_trim);
                            push_unique(&mut issues, formatted.clone());
                            match default_sev {
                                "error" => push_unique(&mut errors, formatted),
                                "warning" => push_unique(&mut warnings, formatted),
                                "note" => push_unique(&mut notes, formatted),
                                _ => {}
                            }
                        }
                    } else if let Some(msg) = item.get("message").and_then(|v| v.as_str()) {
                        let sev_raw = item
                            .get("severity")
                            .or_else(|| item.get("level"))
                            .and_then(|v| v.as_str())
                            .unwrap_or(default_sev)
                            .trim()
                            .to_lowercase();
                        let file_part = item
                            .get("file")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|f| !f.is_empty())
                            .map(|f| format!(" ({})", f))
                            .unwrap_or_default();
                        let formatted = format!("[{}]{} {}", sev_raw, file_part, msg.trim());
                        push_unique(&mut issues, formatted.clone());
                        match sev_raw.as_str() {
                            "error" | "fatal" => push_unique(&mut errors, formatted),
                            "warning" | "warn" => push_unique(&mut warnings, formatted),
                            "note" | "info" => push_unique(&mut notes, formatted),
                            _ => {}
                        }
                    }
                }
            }
        }

        let explicit_valid = json_val
            .get("valid")
            .or_else(|| json_val.get("success"))
            .and_then(|v| v.as_bool());
        let agent_plugins_spec = json_val.get("agentPluginsSpec").and_then(|v| v.as_bool());
        let components = json_val
            .get("components")
            .and_then(|v| serde_json::from_value::<AgyPluginComponentCounts>(v.clone()).ok());
        let valid = explicit_valid
            .unwrap_or(exit_success && errors.is_empty() && (!strict || warnings.is_empty()));
        return AgyPluginValidationResult {
            success: valid,
            target: target.to_string(),
            strict,
            issues,
            errors,
            warnings,
            notes,
            agent_plugins_spec,
            components,
            raw_output: trimmed_out.to_string(),
        };
    }

    let combined = match (trimmed_out.is_empty(), trimmed_err.is_empty()) {
        (false, false) => format!("{}\n{}", trimmed_out, trimmed_err),
        (false, true) => trimmed_out.to_string(),
        (true, false) => trimmed_err.to_string(),
        (true, true) => if exit_success { "Plugin validation passed.".to_string() } else { "Validation failed.".to_string() },
    };

    let mut issues = Vec::new();
    let mut errors = Vec::new();
    if !exit_success {
        for line in combined.lines().map(str::trim).filter(|l| !l.is_empty()) {
            issues.push(line.to_string());
            errors.push(line.to_string());
        }
    }

    AgyPluginValidationResult {
        success: exit_success,
        target: target.to_string(),
        strict,
        issues,
        errors,
        warnings: Vec::new(),
        notes: Vec::new(),
        agent_plugins_spec: None,
        components: None,
        raw_output: combined,
    }
}

fn find_agy_bin() -> Result<PathBuf, String> {
    crate::process_manager::find_agy_executable()
        .ok_or_else(|| "Antigravity CLI (agy) executable not found on PATH.".to_string())
}

pub fn validate_agy_plugin_internal(target: &str, strict: bool) -> Result<AgyPluginValidationResult, String> {
    let trimmed_target = target.trim();
    if trimmed_target.is_empty() {
        return Err("Plugin name or path cannot be empty.".to_string());
    }
    let agy_bin = find_agy_bin()?;
    let mut args = vec!["plugin", "validate", trimmed_target, "--json"];
    if strict {
        args.push("--strict");
    }

    let out = crate::process_manager::ProcessSupervisor::build_cli_command(&agy_bin, &args)
        .output()
        .map_err(|e| format!("Failed to execute agy plugin validate: {}", e))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    Ok(parse_plugin_validation_output(trimmed_target, strict, out.status.success(), &stdout, &stderr))
}

pub fn import_claude_plugins_via_agy_internal(force: bool) -> Result<AgyPluginOpResult, String> {
    let agy_bin = find_agy_bin()?;
    let args: Vec<&str> = if force {
        vec!["plugin", "import", "claude", "--force"]
    } else {
        vec!["plugin", "import", "claude"]
    };
    let out = crate::process_manager::ProcessSupervisor::build_cli_command(&agy_bin, &args)
        .output()
        .map_err(|e| format!("Failed to execute agy plugin import claude: {}", e))?;
    let stdout = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stdout))
        .trim()
        .to_string();
    let stderr = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stderr))
        .trim()
        .to_string();
    if out.status.success() {
        Ok(AgyPluginOpResult {
            success: true,
            message: if stdout.is_empty() {
                "Claude Code plugins imported successfully.".to_string()
            } else {
                stdout
            },
        })
    } else {
        Ok(AgyPluginOpResult {
            success: false,
            message: if !stderr.is_empty() { stderr } else { format!("Import exited with code {:?}", out.status.code()) },
        })
    }
}

#[tauri::command]
pub async fn list_agy_plugins() -> Result<Vec<AgyPluginInfo>, String> {
    tokio::task::spawn_blocking(list_agy_plugins_internal)
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn toggle_agy_plugin(name: String, enabled: bool) -> Result<AgyPluginOpResult, String> {
    tokio::task::spawn_blocking(move || toggle_agy_plugin_internal(&name, enabled))
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn install_agy_plugin(target: String) -> Result<AgyPluginOpResult, String> {
    tokio::task::spawn_blocking(move || install_agy_plugin_internal(&target))
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn uninstall_agy_plugin(name: String) -> Result<AgyPluginOpResult, String> {
    tokio::task::spawn_blocking(move || uninstall_agy_plugin_internal(&name))
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn create_custom_plugin(req: CreateCustomPluginRequest) -> Result<AgyPluginOpResult, String> {
    tokio::task::spawn_blocking(move || create_custom_plugin_internal(&req))
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn validate_agy_plugin(target: String, strict: Option<bool>) -> Result<AgyPluginValidationResult, String> {
    let is_strict = strict.unwrap_or(false);
    tokio::task::spawn_blocking(move || validate_agy_plugin_internal(&target, is_strict))
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn import_claude_plugins_via_agy(force: Option<bool>) -> Result<AgyPluginOpResult, String> {
    let use_force = force.unwrap_or(false);
    tokio::task::spawn_blocking(move || import_claude_plugins_via_agy_internal(use_force))
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn get_akbo_pool_config() -> Result<AkboPoolConfig, String> {
    tokio::task::spawn_blocking(get_akbo_pool_config_internal)
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn save_akbo_pool_config(config: AkboPoolConfig) -> Result<AgyPluginOpResult, String> {
    tokio::task::spawn_blocking(move || save_akbo_pool_config_internal(&config))
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn get_akbo_cli_status() -> Result<AkboCliInstallStatus, String> {
    tokio::task::spawn_blocking(get_akbo_cli_status_internal)
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn install_akbo_cli_local(
    state: tauri::State<'_, crate::AppState>,
) -> Result<AgyPluginOpResult, String> {
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || install_akbo_cli_local_internal(Some(job_assigner)))
        .await
        .map_err(|e| format!("Task execution error: {}", e))?
}

#[tauri::command]
pub async fn open_plugin_directory(plugin_path: String) -> Result<(), String> {
    let path = PathBuf::from(&plugin_path);
    if !path.exists() {
        return Err(format!("Directory does not exist: {}", plugin_path));
    }

    #[cfg(target_os = "windows")]
    Command::new("explorer.exe")
        .arg(&plugin_path)
        .spawn()
        .map_err(|e| format!("Failed to open directory in Explorer: {}", e))?;

    #[cfg(not(target_os = "windows"))]
    Command::new("xdg-open")
        .arg(&plugin_path)
        .spawn()
        .map_err(|e| format!("Failed to open directory: {}", e))?;

    Ok(())
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GeminiExtensionInfo {
    pub name: String,
    pub version: Option<String>,
    pub description: Option<String>,
    pub path: String,
    pub scope: String,
    pub is_symlink: bool,
    pub context_file_name: Option<String>,
    pub mcp_servers: Vec<String>,
    pub has_hooks: bool,
    pub exclude_tools_count: usize,
}

pub fn collect_gemini_extensions_for_dirs(
    workspace_path: Option<&std::path::Path>,
    home_dir: Option<&std::path::Path>,
) -> Vec<GeminiExtensionInfo> {
    let mut scan_roots: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Some(ws) = workspace_path {
        scan_roots.push((ws.join(".gemini").join("extensions"), "workspace"));
    }
    if let Some(home) = home_dir {
        scan_roots.push((home.join(".gemini").join("extensions"), "global"));
    }

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (root, scope) in scan_roots {
        if !root.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let ext_dir = entry.path();
            if !ext_dir.is_dir() {
                continue;
            }
            let manifest = ext_dir.join("gemini-extension.json");
            if !manifest.is_file() {
                continue;
            }
            let is_symlink = std::fs::symlink_metadata(&ext_dir)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            let folder_name = ext_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("extension")
                .to_string();

            let parsed = std::fs::read_to_string(&manifest)
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(crate::commands::strip_utf8_bom(&s)).ok())
                .unwrap_or_else(|| serde_json::json!({}));

            let name = parsed
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&folder_name)
                .to_string();

            let dedup_key = format!("{}:{}", scope, name.to_ascii_lowercase());
            if !seen.insert(dedup_key) {
                continue;
            }

            let version = parsed
                .get("version")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let description = parsed
                .get("description")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let context_file_name = parsed
                .get("contextFileName")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            let mut mcp_servers: Vec<String> = parsed
                .get("mcpServers")
                .and_then(|v| v.as_object())
                .map(|obj| obj.keys().cloned().collect())
                .unwrap_or_default();
            mcp_servers.sort();

            let has_hooks = parsed.get("hooks").is_some()
                || ext_dir.join("hooks").join("hooks.json").is_file()
                || ext_dir.join("hooks.json").is_file();
            let exclude_tools_count = parsed
                .get("excludeTools")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);

            out.push(GeminiExtensionInfo {
                name,
                version,
                description,
                path: ext_dir.to_string_lossy().to_string(),
                scope: scope.to_string(),
                is_symlink,
                context_file_name,
                mcp_servers,
                has_hooks,
                exclude_tools_count,
            });
        }
    }

    out.sort_by(|a, b| a.scope.cmp(&b.scope).then(a.name.cmp(&b.name)));
    out
}

#[tauri::command]
pub async fn list_gemini_extensions(workspace_path: Option<String>) -> Result<Vec<GeminiExtensionInfo>, String> {
    tokio::task::spawn_blocking(move || {
        let ws = workspace_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let home = crate::engines::resolve_home_dir().ok();
        Ok(collect_gemini_extensions_for_dirs(ws.as_deref(), home.as_deref()))
    })
    .await
    .map_err(|e| format!("Failed to scan Gemini CLI extensions: {}", e))?
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AkboStagedProposal {
    pub id: String,
    pub target_unit_id: String,
    pub domain: String,
    pub action: String,
    pub title: String,
    pub proposed_rule: String,
    pub reason: String,
    pub timestamp: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AkboStagedListResult {
    pub akbo_available: bool,
    pub proposals: Vec<AkboStagedProposal>,
    pub workspace_path: String,
}

pub fn is_safe_akbo_proposal_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 160 || trimmed.starts_with('-') || trimmed.contains("..") {
        return false;
    }
    trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub fn parse_akbo_staged_proposals_json(val: &serde_json::Value) -> Vec<AkboStagedProposal> {
    let items: &[serde_json::Value] = if let Some(arr) = val.as_array() {
        arr.as_slice()
    } else if let Some(arr) = val.get("staged").and_then(|v| v.as_array()) {
        arr.as_slice()
    } else if let Some(arr) = val.get("proposals").and_then(|v| v.as_array()) {
        arr.as_slice()
    } else {
        &[]
    };

    items
        .iter()
        .filter_map(|item| {
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())?
                .to_string();
            let target_unit_id = item
                .get("targetUnitId")
                .or_else(|| item.get("unitId"))
                .and_then(|v| v.as_str())
                .unwrap_or(&id)
                .to_string();
            let domain = item
                .get("domain")
                .and_then(|v| v.as_str())
                .unwrap_or("decisions")
                .to_string();
            let action = item
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("upsert")
                .to_string();
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or(&target_unit_id)
                .to_string();
            let proposed_rule = item
                .get("proposed_decision")
                .or_else(|| item.get("proposed_rule"))
                .or_else(|| item.get("rule"))
                .or_else(|| item.get("decision"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let reason = item
                .get("reason")
                .or_else(|| item.get("context"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let timestamp = item
                .get("timestamp")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let status = item
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("staged")
                .to_string();

            Some(AkboStagedProposal {
                id,
                target_unit_id,
                domain,
                action,
                title,
                proposed_rule,
                reason,
                timestamp,
                status,
            })
        })
        .collect()
}

#[tauri::command]
pub async fn list_akbo_staged_proposals(
    state: tauri::State<'_, crate::AppState>,
    workspace_path: String,
) -> Result<AkboStagedListResult, String> {
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let trimmed_ws = workspace_path.trim().to_string();
        let ws_path = PathBuf::from(&trimmed_ws);
        if !ws_path.is_dir() {
            return Err(format!("Workspace directory does not exist: {}", trimmed_ws));
        }

        let Ok(runner) = crate::commands::headless_ai::resolve_akbo_runner() else {
            return Ok(AkboStagedListResult {
                akbo_available: false,
                proposals: Vec::new(),
                workspace_path: trimmed_ws,
            });
        };

        let cmd = runner.build_command(&["dream", "--list-staged", "-j"], &ws_path);
        let exec = crate::commands::headless_ai::run_command_supervised(
            Some(job_assigner),
            cmd,
            None,
            std::time::Duration::from_secs(20),
            "akbo dream --list-staged",
        )?;

        let proposals = crate::commands::headless_ai::extract_json_value_from_text(&exec.stdout)
            .map(|val| parse_akbo_staged_proposals_json(&val))
            .unwrap_or_default();

        Ok(AkboStagedListResult {
            akbo_available: true,
            proposals,
            workspace_path: trimmed_ws,
        })
    })
    .await
    .map_err(|e| format!("Failed to list staged AKBO proposals: {}", e))?
}

#[tauri::command]
pub async fn resolve_akbo_staged_proposal(
    state: tauri::State<'_, crate::AppState>,
    workspace_path: String,
    proposal_id: String,
    approve: bool,
) -> Result<AgyPluginOpResult, String> {
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let trimmed_ws = workspace_path.trim().to_string();
        let ws_path = PathBuf::from(&trimmed_ws);
        if !ws_path.is_dir() {
            return Err(format!("Workspace directory does not exist: {}", trimmed_ws));
        }
        let clean_id = proposal_id.trim().to_string();
        if !is_safe_akbo_proposal_id(&clean_id) {
            return Err("Invalid staged proposal identifier.".to_string());
        }
        if !approve && clean_id.eq_ignore_ascii_case("all") {
            return Err("Bulk reject is not supported; reject proposals individually.".to_string());
        }

        let runner = crate::commands::headless_ai::resolve_akbo_runner()?;
        let flag = if approve { "--approve" } else { "--reject" };
        let cmd = runner.build_command(&["dream", flag, &clean_id, "-j"], &ws_path);
        let exec = crate::commands::headless_ai::run_command_supervised(
            Some(job_assigner),
            cmd,
            None,
            std::time::Duration::from_secs(20),
            "akbo dream resolve",
        )?;

        if exec.success {
            let verb = if approve { "Approved" } else { "Rejected" };
            Ok(AgyPluginOpResult {
                success: true,
                message: format!("{} staged memory proposal '{}'.", verb, clean_id),
            })
        } else {
            let detail = if exec.stderr.trim().is_empty() {
                exec.stdout.trim().to_string()
            } else {
                exec.stderr.trim().to_string()
            };
            Ok(AgyPluginOpResult {
                success: false,
                message: format!("Failed to update staged proposal '{}': {}", clean_id, detail),
            })
        }
    })
    .await
    .map_err(|e| format!("Failed to resolve staged AKBO proposal: {}", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_plugin_name() {
        assert_eq!(sanitize_plugin_name("My Plugin!"), "my-plugin");
        assert_eq!(sanitize_plugin_name("---test_123---"), "test_123");
        assert_eq!(sanitize_plugin_name("data-science"), "data-science");
    }

    #[test]
    fn test_create_and_validate_custom_plugin_structure() {
        let temp_dir = std::env::temp_dir().join(format!("test_agy_plugin_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let req = CreateCustomPluginRequest {
            name: "test-plugin".to_string(),
            display_name: Some("Test Plugin".to_string()),
            description: Some("A test plugin description".to_string()),
            include_skill: true,
            skill_name: Some("data-analysis".to_string()),
            include_mcp: true,
            include_rules: true,
            include_agent: true,
            agent_name: Some("analyzer".to_string()),
        };

        let op = create_custom_plugin_in_home(&req, &temp_dir, false).unwrap();
        assert!(op.success);

        let plugin_dir = temp_dir.join(".gemini").join("config").join("plugins").join("test-plugin");
        assert!(plugin_dir.join("plugin.json").exists());
        assert!(plugin_dir.join("skills").join("data-analysis").join("SKILL.md").exists());
        assert!(plugin_dir.join("mcp_config.json").exists());
        assert!(plugin_dir.join("agents").join("analyzer.md").exists());
        let rules_md = std::fs::read_to_string(plugin_dir.join("rules").join("AGENTS.md")).unwrap();
        assert!(rules_md.contains("description: A test plugin description"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_akbo_pool_config_serialization() {
        let config = AkboPoolConfig {
            central_pool_dir: r"C:\Data\KnowledgePool".to_string(),
            stage_only: false,
            cli_only_mode: true,
        };
        let serialized = serde_json::to_string(&config).unwrap();
        assert!(serialized.contains("centralPoolDir"));
        assert!(serialized.contains("stageOnly"));
        assert!(serialized.contains("cliOnlyMode"));

        let deserialized: AkboPoolConfig = serde_json::from_str(&serialized).unwrap();
        assert_eq!(deserialized.central_pool_dir, r"C:\Data\KnowledgePool");
        assert!(!deserialized.stage_only);
        assert!(deserialized.cli_only_mode);

        // Backwards compatibility when legacy akbo_pool.json omits cliOnlyMode
        let legacy: AkboPoolConfig = serde_json::from_str(
            r#"{"centralPoolDir": "C:\\LegacyPool", "stageOnly": true}"#,
        )
        .unwrap();
        assert!(!legacy.cli_only_mode);
    }

    #[test]
    fn test_akbo_pool_config_defaults() {
        let config = get_akbo_pool_config_internal().unwrap();
        assert!(!config.central_pool_dir.is_empty());
    }

    #[test]
    fn test_akbo_on_stop_script_syntax() {
        let on_stop = akbo_on_stop_script();
        assert!(on_stop.contains("akbo-cli@4.0.0"));
        assert!(!on_stop.contains("akbo-cli@3.7.0"));
        assert!(!on_stop.contains("akbo-cli@3.6.1"));
        assert!(!on_stop.contains("akbo-cli@3.6.0"));
        assert!(!on_stop.contains("akbo-cli@3.5.0"));
        assert!(!on_stop.contains("akbo-cli@3.4.0"));
        assert!(!on_stop.contains("akbo-cli@3.3.0"));
        assert!(on_stop.contains("node_modules"));
        assert!(on_stop.contains("execFileSync"));
        assert!(on_stop.contains("['dream', workspacePath, '--pool', targetProjectPool"));
        assert!(on_stop.contains("AKBO_DISALLOW_DIRS"));
        assert!(on_stop.contains("resolveProjectNameFast"));
        assert!(on_stop.contains(".pending"));
        assert!(on_stop.contains("hasPendingObservationsFast"));
        assert!(on_stop.contains("\\uFEFF"));
        assert!(on_stop.contains("payload.continuationActive || payload.continuation_active"));
        assert!(on_stop.contains("process.stdout.write('{}')"));
        assert!(on_stop.contains("isSameDir(rawWorkspace, resolvedPluginDir)"));
        assert!(on_stop.contains("mirrorDir(localKDir, poolKDir)"));
        assert!(!on_stop.contains("status:"));
        assert!(!on_stop.contains("--targetDir"));
        assert!(!on_stop.contains("--transcriptFiles"));
        assert!(!on_stop.contains("akbo-cli@latest"));
    }

    #[test]
    fn test_akbo_manifest_and_rules_contracts() {
        let manifest = akbo_manifest_json();
        assert_eq!(manifest.get("name").and_then(|v| v.as_str()), Some("akbo"));
        assert_eq!(manifest.get("version").and_then(|v| v.as_str()), Some("4.0.0"));
        assert!(manifest.get("skills").is_none(), "skills should be auto-discovered by agy");
        assert!(manifest.get("rules").is_none(), "rules should be auto-discovered by agy");
        assert!(manifest.get("mcpServers").is_none(), "mcpServers should be auto-discovered by agy");

        let rules = akbo_rules_markdown();
        assert!(rules.contains("description:"));
        assert!(rules.contains("cli.cjs"));
        assert!(rules.contains("indexed"));
        assert!(rules.contains("--no-refresh"));
        assert!(rules.contains("akbo_record_observation"));
        assert!(rules.len() < 1200, "always_on rules/AGENTS.md should stay a slim pointer");
        assert!(!rules.contains("`content`: Concrete technical description"));

        let skill = akbo_skill_markdown();
        assert!(skill.contains("akbo-cli@4.0.0"));
        assert!(skill.contains("cli.cjs"));
        assert!(skill.contains("--central"));
        assert!(skill.contains("pool-sync"));
        assert!(skill.contains("--no-refresh"));
        assert!(skill.contains("--path <subfolder>"));
        assert!(skill.contains("--max-files"));
        assert!(skill.contains(".pending"));
        assert!(skill.contains("akbo_upsert_units"));
        assert!(skill.contains("check <dir> --staged -j"));
        assert!(skill.contains("init-hooks <dir> [--pool <path>]"));
        assert!(skill.contains("harvest <dir> --summary --no-write-skeleton"));
        assert!(skill.contains("--scope symbol --depth 1"));
        assert!(!skill.contains("akbo-cli@3.7.0"));
        assert!(!skill.contains("akbo-cli@3.6.1"));
        assert!(!skill.contains("akbo-cli@3.6.0"));
        assert!(!skill.contains("akbo-cli@3.5.0"));
        assert!(!skill.contains("akbo-cli@3.4.0"));
        assert!(!skill.contains("akbo-cli@3.3.0"));
        assert!(!skill.contains("@latest"));
    }

    #[test]
    fn test_akbo_mcp_and_cli_wrapper_syntax() {
        let mcp = akbo_mcp_script();
        assert!(mcp.contains("akbo-cli@4.0.0"));
        assert!(!mcp.contains("akbo-cli@3.7.0"));
        assert!(!mcp.contains("akbo-cli@3.6.1"));
        assert!(!mcp.contains("akbo-cli@3.6.0"));
        assert!(!mcp.contains("akbo-cli@3.5.0"));
        assert!(!mcp.contains("akbo-cli@3.4.0"));
        assert!(!mcp.contains("akbo-cli@3.3.0"));
        assert!(!mcp.contains("@latest"));
        assert!(mcp.contains("execFileSync"));
        assert!(mcp.contains("\\uFEFF"));
        assert!(mcp.contains("node_modules"));
        assert!(mcp.contains("AKBO_CENTRAL_POOL_DIR"));
        assert!(mcp.contains("isPluginFallback"));
        assert!(mcp.contains("delete env.AKBO_POOL_DIR"));
        assert!(mcp.contains("AKBO_DISALLOW_DIRS"));
        assert!(mcp.contains("mirrorLocalKnowledge"));
        assert!(mcp.contains("akbo_list_invariants"));
        assert!(mcp.contains("akbo_guard"));
        assert!(mcp.contains("akbo_filter"));
        assert!(mcp.contains("tools/call"));
        assert!(mcp.contains("--pool"));
        assert!(mcp.contains("mcp"));

        let cli = akbo_cli_script();
        assert!(cli.contains("akbo-cli@4.0.0"));
        assert!(!cli.contains("akbo-cli@3.7.0"));
        assert!(!cli.contains("akbo-cli@3.6.1"));
        assert!(!cli.contains("akbo-cli@3.6.0"));
        assert!(!cli.contains("akbo-cli@3.5.0"));
        assert!(!cli.contains("akbo-cli@3.4.0"));
        assert!(!cli.contains("@latest"));
        assert!(cli.contains("execFileSync"));
        assert!(cli.contains("node_modules"));
        assert!(cli.contains("AKBO_DISALLOW_DIRS"));
        assert!(cli.contains("'--central'"));
    }

    #[test]
    fn test_akbo_scripts_node_syntax_and_hooks_fallback_mirroring() {
        let tmp_root = std::env::temp_dir().join(format!(
            "gemini_desktop_akbo_on_stop_test_{}",
            uuid::Uuid::new_v4()
        ));
        let plugin_dir = tmp_root.join("plugin-akbo");
        let hooks_dir = plugin_dir.join("hooks");
        let fake_home = tmp_root.join("home");
        let repo_dir = tmp_root.join("SampleAutoWin");
        let pool_root = fake_home.join(".akb").join("central-pool");

        std::fs::create_dir_all(&hooks_dir).unwrap();
        std::fs::create_dir_all(&fake_home).unwrap();
        std::fs::create_dir_all(repo_dir.join("knowledge").join("architecture")).unwrap();

        let mcp_path = plugin_dir.join("mcp.cjs");
        let cli_path = plugin_dir.join("cli.cjs");
        let on_stop_path = hooks_dir.join("on-stop.cjs");
        let on_start_path = hooks_dir.join("on-session-start.cjs");
        std::fs::write(&mcp_path, akbo_mcp_script()).unwrap();
        std::fs::write(&cli_path, akbo_cli_script()).unwrap();
        std::fs::write(&on_stop_path, akbo_on_stop_script()).unwrap();
        std::fs::write(&on_start_path, akbo_on_session_start_script()).unwrap();

        // Verify Node syntax of all generated scripts
        for script_path in [&mcp_path, &cli_path, &on_stop_path, &on_start_path] {
            let check = std::process::Command::new("node")
                .arg("--check")
                .arg(script_path)
                .output()
                .expect("node must be available to syntax-check generated AKBO scripts");
            assert!(
                check.status.success(),
                "node --check failed for {:?}: {}",
                script_path,
                String::from_utf8_lossy(&check.stderr)
            );
        }

        // Write a repo-local unit and index.yaml
        let unit_path = repo_dir.join("knowledge").join("architecture").join("ARCH-TEST-001.yaml");
        let index_path = repo_dir.join("knowledge").join("index.yaml");
        std::fs::write(&unit_path, "id: ARCH-TEST-001\nrule: Keep local knowledge intact.\n").unwrap();
        std::fs::write(&index_path, "system_name: SampleAutoWin\nknowledge_units_count: 1\n").unwrap();

        // 1. Empty payload / fallback dir must emit {} and NOT create projects/plugin-akbo
        for hook_script in [&on_stop_path, &on_start_path] {
            let mut child_empty = std::process::Command::new("node")
                .arg(hook_script)
                .current_dir(&plugin_dir)
                .env("USERPROFILE", &fake_home)
                .env("HOME", &fake_home)
                .env("PLUGIN_ROOT", &plugin_dir)
                .env_remove("AKBO_POOL_DIR")
                .env_remove("AKBO_CENTRAL_POOL_DIR")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            {
                use std::io::Write;
                child_empty.stdin.as_mut().unwrap().write_all(b"{}").unwrap();
            }
            let out_empty = child_empty.wait_with_output().unwrap();
            assert!(out_empty.status.success());
            assert_eq!(String::from_utf8_lossy(&out_empty.stdout).trim(), "{}");
            assert!(!pool_root.join("projects").join("plugin-akbo").exists());
        }

        // 2. SessionStart workspace payload mirrors knowledge/ on turn 1 and emits valid protojson injectSteps
        let payload = serde_json::json!({
            "workspacePaths": [repo_dir.to_string_lossy().to_string()]
        })
        .to_string();
        let mut child_start = std::process::Command::new("node")
            .arg(&on_start_path)
            .current_dir(&plugin_dir)
            .env("USERPROFILE", &fake_home)
            .env("HOME", &fake_home)
            .env("PLUGIN_ROOT", &plugin_dir)
            .env_remove("AKBO_POOL_DIR")
            .env_remove("AKBO_CENTRAL_POOL_DIR")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            child_start.stdin.as_mut().unwrap().write_all(payload.as_bytes()).unwrap();
        }
        let out_start = child_start.wait_with_output().unwrap();
        assert!(out_start.status.success());
        let start_json: serde_json::Value =
            serde_json::from_str(String::from_utf8_lossy(&out_start.stdout).trim()).unwrap();
        let injected_msg = start_json["injectSteps"][0]["systemMessage"]["systemMessage"]
            .as_str()
            .unwrap_or("");
        assert!(injected_msg.contains("cli.cjs"));
        assert!(injected_msg.contains("SampleAutoWin"));

        // 2b. on-stop.cjs fast no-op leaves empty pool untouched (no .akb created)
        let idle_repo = tmp_root.join("IdleNoOpRepo");
        std::fs::create_dir_all(&idle_repo).unwrap();
        let idle_payload = serde_json::json!({
            "workspacePaths": [idle_repo.to_string_lossy().to_string()]
        })
        .to_string();
        let mut child_idle = std::process::Command::new("node")
            .arg(&on_stop_path)
            .current_dir(&plugin_dir)
            .env("USERPROFILE", &fake_home)
            .env("HOME", &fake_home)
            .env_remove("AKBO_POOL_DIR")
            .env_remove("AKBO_CENTRAL_POOL_DIR")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            child_idle.stdin.as_mut().unwrap().write_all(idle_payload.as_bytes()).unwrap();
        }
        let out_idle = child_idle.wait_with_output().unwrap();
        assert!(out_idle.status.success());
        assert_eq!(String::from_utf8_lossy(&out_idle.stdout).trim(), "{}");
        assert!(!pool_root.join("projects").join("IdleNoOpRepo").join(".akb").exists());

        let mirrored_pool = pool_root.join("projects").join("SampleAutoWin");
        assert!(mirrored_pool.join("knowledge").join("architecture").join("ARCH-TEST-001.yaml").exists());
        assert!(mirrored_pool.join("knowledge").join("index.yaml").exists());
        assert!(unit_path.exists(), "repo-local knowledge file must remain intact");

        // 3. Stop hook runs safely and emits {}
        let mut child_mirror = std::process::Command::new("node")
            .arg(&on_stop_path)
            .current_dir(&plugin_dir)
            .env("USERPROFILE", &fake_home)
            .env("HOME", &fake_home)
            .env_remove("AKBO_POOL_DIR")
            .env_remove("AKBO_CENTRAL_POOL_DIR")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            child_mirror.stdin.as_mut().unwrap().write_all(payload.as_bytes()).unwrap();
        }
        let out_mirror = child_mirror.wait_with_output().unwrap();
        assert!(out_mirror.status.success());
        assert_eq!(String::from_utf8_lossy(&out_mirror.stdout).trim(), "{}");

        // 4. cli.cjs prefers plugin-local node_modules/akbo-cli/dist/cli.js and injects --central + AKBO_DISALLOW_DIRS
        let local_cli_dir = plugin_dir.join("node_modules").join("akbo-cli").join("dist");
        std::fs::create_dir_all(&local_cli_dir).unwrap();
        std::fs::write(
            local_cli_dir.join("cli.js"),
            r#"console.log(JSON.stringify({
  argv: process.argv.slice(2),
  disallow: process.env.AKBO_DISALLOW_DIRS || ""
}));
"#,
        )
        .unwrap();
        let cli_out = std::process::Command::new("node")
            .arg(&cli_path)
            .args(["search", "InvoiceService", &repo_dir.to_string_lossy(), "-j"])
            .current_dir(&repo_dir)
            .output()
            .unwrap();
        assert!(cli_out.status.success(), "cli.cjs failed: {}", String::from_utf8_lossy(&cli_out.stderr));
        let cli_json: serde_json::Value =
            serde_json::from_str(String::from_utf8_lossy(&cli_out.stdout).trim()).unwrap();
        let argv = cli_json["argv"].as_array().unwrap();
        assert_eq!(argv[0], "--central");
        assert_eq!(argv[1], "search");
        assert!(cli_json["disallow"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains(&plugin_dir.to_string_lossy().to_lowercase()));

        // cli.cjs skips injecting --central for non-central commands (pool-sync) or when --pool/--central is already supplied
        let pool_sync_out = std::process::Command::new("node")
            .arg(&cli_path)
            .args(["pool-sync", &repo_dir.to_string_lossy(), "-j"])
            .current_dir(&repo_dir)
            .output()
            .unwrap();
        assert!(pool_sync_out.status.success());
        let pool_sync_json: serde_json::Value =
            serde_json::from_str(String::from_utf8_lossy(&pool_sync_out.stdout).trim()).unwrap();
        assert_eq!(pool_sync_json["argv"][0], "pool-sync");

        let explicit_pool_out = std::process::Command::new("node")
            .arg(&cli_path)
            .args(["invariants", &repo_dir.to_string_lossy(), "--pool", "C:\\CustomPool"])
            .current_dir(&repo_dir)
            .output()
            .unwrap();
        assert!(explicit_pool_out.status.success());
        let explicit_pool_json: serde_json::Value =
            serde_json::from_str(String::from_utf8_lossy(&explicit_pool_out.stdout).trim()).unwrap();
        assert_eq!(explicit_pool_json["argv"][0], "invariants");

        // 5. on-stop.cjs strips UTF-8 BOM from akbo_pool.json and invokes dream safely via plugin-local node_modules/akbo-cli/dist/cli.js
        let config_dir = fake_home.join(".gemini").join("config");
        std::fs::create_dir_all(&config_dir).unwrap();
        let custom_pool_root = tmp_root.join("BomCustomPool");
        let bom_pool_json = format!(
            "\u{FEFF}{{\"centralPoolDir\": {}, \"stageOnly\": false}}",
            serde_json::to_string(&custom_pool_root.to_string_lossy()).unwrap()
        );
        std::fs::write(config_dir.join("akbo_pool.json"), bom_pool_json).unwrap();
        let custom_obs_dir = custom_pool_root
            .join("projects")
            .join("SampleAutoWin")
            .join(".akb")
            .join("sessions")
            .join("agent-1");
        std::fs::create_dir_all(&custom_obs_dir).unwrap();
        std::fs::write(
            custom_obs_dir.join("observations.jsonl"),
            r#"{"id":"obs-1","topic":"auth","finding":"check token","status":"recorded"}"#,
        )
        .unwrap();
        let dream_capture_path = tmp_root.join("dream_capture.json");
        std::fs::write(
            local_cli_dir.join("cli.js"),
            format!(
                "require('fs').writeFileSync({}, JSON.stringify({{ argv: process.argv.slice(2), disallow: process.env.AKBO_DISALLOW_DIRS || '' }}));\n",
                serde_json::to_string(&dream_capture_path.to_string_lossy()).unwrap()
            ),
        )
        .unwrap();
        let mut child_dream = std::process::Command::new("node")
            .arg(&on_stop_path)
            .current_dir(&plugin_dir)
            .env("USERPROFILE", &fake_home)
            .env("HOME", &fake_home)
            .env_remove("AKBO_POOL_DIR")
            .env_remove("AKBO_CENTRAL_POOL_DIR")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            child_dream.stdin.as_mut().unwrap().write_all(payload.as_bytes()).unwrap();
        }
        let out_dream = child_dream.wait_with_output().unwrap();
        assert!(out_dream.status.success());
        assert_eq!(String::from_utf8_lossy(&out_dream.stdout).trim(), "{}");
        let dream_capture: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&dream_capture_path).unwrap()).unwrap();
        let dream_argv = dream_capture["argv"].as_array().unwrap();
        assert_eq!(dream_argv[0], "dream");
        assert_eq!(dream_argv[4], "--auto-approve");
        assert!(dream_capture["disallow"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains(&plugin_dir.to_string_lossy().to_lowercase()));

        // 5b. on-session-start.cjs preserves pre-existing AKBO_DISALLOW_DIRS when invoking pool-sync via execFileSync
        let pool_sync_capture_path = tmp_root.join("pool_sync_capture.json");
        std::fs::write(
            local_cli_dir.join("cli.js"),
            format!(
                "require('fs').writeFileSync({}, JSON.stringify({{ argv: process.argv.slice(2), disallow: process.env.AKBO_DISALLOW_DIRS || '' }}));\nconsole.log(JSON.stringify({{ poolDir: 'C:\\\\Pool', writable: true, indexed: false, indexedFiles: 0, invariantsCount: 3 }}));\n",
                serde_json::to_string(&pool_sync_capture_path.to_string_lossy()).unwrap()
            ),
        )
        .unwrap();
        let mut child_start_preserve = std::process::Command::new("node")
            .arg(&on_start_path)
            .current_dir(&plugin_dir)
            .env("USERPROFILE", &fake_home)
            .env("HOME", &fake_home)
            .env("PLUGIN_ROOT", &plugin_dir)
            .env("AKBO_DISALLOW_DIRS", "C:\\ExistingDisallowed")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            child_start_preserve.stdin.as_mut().unwrap().write_all(payload.as_bytes()).unwrap();
        }
        let out_start_preserve = child_start_preserve.wait_with_output().unwrap();
        assert!(out_start_preserve.status.success());
        let ps_capture: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&pool_sync_capture_path).unwrap()).unwrap();
        assert_eq!(ps_capture["argv"][0], "pool-sync");
        let ps_disallow = ps_capture["disallow"].as_str().unwrap_or("");
        assert!(ps_disallow.contains("C:\\ExistingDisallowed"));
        assert!(ps_disallow.to_lowercase().contains(&plugin_dir.to_string_lossy().to_lowercase()));
        let ps_msg_json: serde_json::Value =
            serde_json::from_str(String::from_utf8_lossy(&out_start_preserve.stdout).trim()).unwrap();
        let ps_msg = ps_msg_json["injectSteps"][0]["systemMessage"]["systemMessage"]
            .as_str()
            .unwrap_or("");
        assert!(ps_msg.contains("indexed: false"));
        assert!(ps_msg.contains("invariants: 3"));

        // 5c. on-stop.cjs detects `.pending` marker directly via pure-JS .git/config resolution
        let git_repo = tmp_root.join("PureGitRepo");
        std::fs::create_dir_all(git_repo.join(".git")).unwrap();
        std::fs::write(
            git_repo.join(".git").join("config"),
            "[remote \"origin\"]\n\turl = https://github.com/org/PureOriginName.git\n",
        )
        .unwrap();
        let git_sessions_dir = custom_pool_root
            .join("projects")
            .join("PureOriginName")
            .join(".akb")
            .join("sessions");
        std::fs::create_dir_all(&git_sessions_dir).unwrap();
        std::fs::write(git_sessions_dir.join(".pending"), "1\n").unwrap();
        let git_capture_path = tmp_root.join("git_dream_capture.json");
        std::fs::write(
            local_cli_dir.join("cli.js"),
            format!(
                "require('fs').writeFileSync({}, JSON.stringify({{ argv: process.argv.slice(2) }}));\n",
                serde_json::to_string(&git_capture_path.to_string_lossy()).unwrap()
            ),
        )
        .unwrap();
        let git_payload = serde_json::json!({
            "workspacePaths": [git_repo.to_string_lossy().to_string()]
        })
        .to_string();
        let mut child_git = std::process::Command::new("node")
            .arg(&on_stop_path)
            .current_dir(&plugin_dir)
            .env("USERPROFILE", &fake_home)
            .env("HOME", &fake_home)
            .env_remove("AKBO_POOL_DIR")
            .env_remove("AKBO_CENTRAL_POOL_DIR")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            child_git.stdin.as_mut().unwrap().write_all(git_payload.as_bytes()).unwrap();
        }
        let out_git = child_git.wait_with_output().unwrap();
        assert!(out_git.status.success());
        assert_eq!(String::from_utf8_lossy(&out_git.stdout).trim(), "{}");
        let git_capture: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&git_capture_path).unwrap()).unwrap();
        assert_eq!(git_capture["argv"][0], "dream");
        assert!(git_capture["argv"][3].as_str().unwrap_or("").contains("PureOriginName"));

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn test_akbo_mcp_script_fallback_routing_and_error_guards() {
        let tmp_root = std::env::temp_dir().join(format!(
            "gemini_desktop_akbo_mcp_fallback_test_{}",
            uuid::Uuid::new_v4()
        ));
        let plugin_dir = tmp_root.join("akbo");
        let fake_home = tmp_root.join("home");
        let bin_dir = tmp_root.join("bin");
        let repo_dir = tmp_root.join("AutoWinSample");
        let pool_root = fake_home.join(".akb").join("central-pool");

        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::create_dir_all(&fake_home).unwrap();
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::create_dir_all(repo_dir.join("knowledge").join("architecture")).unwrap();
        std::fs::write(
            repo_dir.join("knowledge").join("architecture").join("ARCH-SYS-001.yaml"),
            "id: ARCH-SYS-001\nrule: Sample rule.\n",
        )
        .unwrap();

        let mcp_path = plugin_dir.join("mcp.cjs");
        std::fs::write(&mcp_path, akbo_mcp_script()).unwrap();

        // Write a BOM-prefixed akbo_pool.json so mcp.cjs BOM-stripping config load is verified at runtime
        let custom_bom_pool_root = tmp_root.join("BomMcpCentralPool");
        let fake_cfg_dir = fake_home.join(".gemini").join("config");
        std::fs::create_dir_all(&fake_cfg_dir).unwrap();
        std::fs::write(
            fake_cfg_dir.join("akbo_pool.json"),
            format!(
                "\u{FEFF}{{\"centralPoolDir\": {}, \"stageOnly\": true}}",
                serde_json::to_string(&custom_bom_pool_root.to_string_lossy()).unwrap()
            ),
        )
        .unwrap();
        let effective_pool_root = custom_bom_pool_root;

        // Create a deterministic mock `akbo-mcp` binary on PATH that echoes received args/env/tools-call JSON
        let mock_server_js = bin_dir.join("mock_akbo_mcp.cjs");
        std::fs::write(
            &mock_server_js,
            r#"let buf = '';
process.stdin.setEncoding('utf8');
process.stdin.on('data', (chunk) => {
  buf += chunk;
  let idx;
  while ((idx = buf.indexOf('\n')) !== -1) {
    const line = buf.slice(0, idx).replace(/\r$/, '');
    buf = buf.slice(idx + 1);
    if (!line.trim()) continue;
    const msg = JSON.parse(line);
    process.stdout.write(JSON.stringify({
      jsonrpc: '2.0',
      id: msg.id ?? null,
      result: {
        envPool: process.env.AKBO_POOL_DIR ?? null,
        envCentralPool: process.env.AKBO_CENTRAL_POOL_DIR ?? null,
        envDisallowDirs: process.env.AKBO_DISALLOW_DIRS ?? null,
        forwardedMethod: msg.method,
        forwardedParams: msg.params ?? null
      }
    }) + '\n');
  }
});
"#,
        )
        .unwrap();

        #[cfg(windows)]
        {
            let shim = bin_dir.join("akbo-mcp.cmd");
            std::fs::write(
                &shim,
                format!("@echo off\r\nnode \"{}\" %*\r\n", mock_server_js.to_string_lossy()),
            )
            .unwrap();
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let shim = bin_dir.join("akbo-mcp");
            std::fs::write(
                &shim,
                format!("#!/usr/bin/env sh\nexec node \"{}\" \"$@\"\n", mock_server_js.to_string_lossy()),
            )
            .unwrap();
            let mut perms = std::fs::metadata(&shim).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&shim, perms).unwrap();
        }

        let orig_path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![bin_dir.clone()];
        paths.extend(std::env::split_paths(&orig_path));
        let test_path = std::env::join_paths(paths).unwrap();

        let mut child = std::process::Command::new("node")
            .arg(&mcp_path)
            .current_dir(&plugin_dir)
            .env("PATH", &test_path)
            .env("USERPROFILE", &fake_home)
            .env("HOME", &fake_home)
            .env_remove("WORKSPACE_DIR")
            .env_remove("PROJECT_DIR")
            .env_remove("AKBO_POOL_DIR")
            .env_remove("AKBO_CENTRAL_POOL_DIR")
            .env_remove("AKBO_DISALLOW_DIRS")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();

        {
            use std::io::Write;
            let stdin = child.stdin.as_mut().unwrap();
            let req1 = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "akbo_upsert_units", "arguments": { "units": [] } }
            })
            .to_string();
            let req2 = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "akbo_harvest",
                    "arguments": { "dir": repo_dir.to_string_lossy().to_string() }
                }
            })
            .to_string();
            let req3 = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "akbo_list_invariants",
                    "arguments": { "pool": effective_pool_root.to_string_lossy().to_string() }
                }
            })
            .to_string();
            let req4 = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "akbo_guard",
                    "arguments": { "file": "src/main.rs", "content": "fn main() {}" }
                }
            })
            .to_string();
            writeln!(stdin, "{}", req1).unwrap();
            writeln!(stdin, "{}", req2).unwrap();
            writeln!(stdin, "{}", req3).unwrap();
            writeln!(stdin, "{}", req4).unwrap();
        }

        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "mcp.cjs exited non-zero: {}", String::from_utf8_lossy(&output.stderr));

        let stdout_str = String::from_utf8_lossy(&output.stdout);
        let lines: Vec<serde_json::Value> = stdout_str
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 4, "Expected 4 JSON-RPC responses, got: {}", stdout_str);

        // Match JSON-RPC responses by `id` (local validation errors emit immediately while forwarded calls round-trip via child stdout)
        let resp1 = lines.iter().find(|r| r["id"] == 1).expect("Response for id=1");
        let resp2 = lines.iter().find(|r| r["id"] == 2).expect("Response for id=2");
        let resp3 = lines.iter().find(|r| r["id"] == 3).expect("Response for id=3");
        let resp4 = lines.iter().find(|r| r["id"] == 4).expect("Response for id=4");

        // Response 1, 3, 4: write, invariant, and guard tools missing `dir` in plugin fallback must fail fast with isError: true
        assert_eq!(resp1["result"]["isError"], true);
        assert_eq!(resp3["result"]["isError"], true);
        assert_eq!(resp4["result"]["isError"], true);

        // Response 2: `dir` triggers dynamic pool injection + BOM-stripped central pool env + local knowledge mirroring
        let res2 = &resp2["result"];
        assert!(res2["envPool"].is_null(), "AKBO_POOL_DIR must not be pinned in plugin fallback");
        assert_eq!(
            res2["envCentralPool"].as_str(),
            Some(effective_pool_root.to_string_lossy().as_ref())
        );
        assert!(res2["envDisallowDirs"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains(&plugin_dir.to_string_lossy().to_lowercase()));

        let expected_pool = effective_pool_root.join("projects").join("AutoWinSample");
        assert_eq!(
            res2["forwardedParams"]["arguments"]["pool"].as_str(),
            Some(expected_pool.to_string_lossy().as_ref())
        );
        assert!(expected_pool.join("knowledge").join("architecture").join("ARCH-SYS-001.yaml").exists());
        assert!(!effective_pool_root.join("projects").join("akbo").exists());
        assert!(!pool_root.exists());

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn test_parse_plugin_validation_output() {
        let ok_json = r#"{"valid": true, "issues": []}"#;
        let ok_res = parse_plugin_validation_output("akbo", true, true, ok_json, "");
        assert!(ok_res.success);
        assert!(ok_res.issues.is_empty());

        let bad_json = "\u{FEFF}{\"valid\": false, \"issues\": [{\"severity\": \"error\", \"message\": \"plugin name must be kebab-case\"}]}";
        let bad_res = parse_plugin_validation_output("bad_name", false, false, bad_json, "");
        assert!(!bad_res.success);
        assert_eq!(bad_res.issues.len(), 1);
        assert!(bad_res.issues[0].contains("kebab-case"));

        // agy 1.5.25 real `findings` array + multi-array errors & warnings together
        let findings_json = r#"{
            "name": "android-cli-plugin",
            "findings": [
                { "severity": "warning", "file": "skills/SKILL.md", "message": "body is 24455 bytes" },
                { "severity": "error", "file": "mcp.json", "message": "mcp_<plugin>_<server>_ prefix exceeds 64 chars" }
            ]
        }"#;
        let findings_res = parse_plugin_validation_output("android-cli-plugin", false, true, findings_json, "");
        assert!(!findings_res.success);
        assert_eq!(findings_res.errors.len(), 1);
        assert_eq!(findings_res.warnings.len(), 1);
        assert_eq!(findings_res.issues.len(), 2);
        assert!(findings_res.issues[0].contains("(skills/SKILL.md)"));

        let multi_arr_json = r#"{
            "errors": [{"message": "Missing manifest name"}],
            "warnings": [{"message": "MCP prefix leaves only 6 chars for tool names"}]
        }"#;
        let multi_res = parse_plugin_validation_output("custom", false, false, multi_arr_json, "");
        assert_eq!(multi_res.errors.len(), 1);
        assert_eq!(multi_res.warnings.len(), 1);
        assert_eq!(multi_res.issues.len(), 2);

        // Warning-only findings pass non-strict, fail --strict
        let warn_only_json = r#"{"findings": [{"severity": "warning", "message": "unused field"}]}"#;
        assert!(parse_plugin_validation_output("p", false, true, warn_only_json, "").success);
        assert!(!parse_plugin_validation_output("p", true, true, warn_only_json, "").success);
    }

    #[test]
    fn test_write_builtin_akbo_plugin_bundle_generates_3_7_0_and_preserves_pool_config() {
        let fake_home = std::env::temp_dir().join(format!(
            "gemini_desktop_akbo_bundle_test_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&fake_home).unwrap();

        let plugin_dir = write_builtin_akbo_plugin_bundle(&fake_home).unwrap();
        assert_eq!(
            plugin_dir,
            fake_home.join(".gemini").join("config").join("plugins").join("akbo")
        );

        let manifest_raw = std::fs::read_to_string(plugin_dir.join("plugin.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap();
        assert_eq!(manifest["name"], "akbo");
        assert_eq!(manifest["version"], "4.0.0");
        assert!(manifest["description"].as_str().unwrap_or("").contains("SQLite+FTS5"));
        assert!(manifest["description"].as_str().unwrap_or("").contains("No-MCP CLI fallback"));
        assert!(manifest.get("skills").is_none());
        assert!(manifest.get("rules").is_none());
        assert!(manifest.get("mcpServers").is_none());

        let mcp_js = std::fs::read_to_string(plugin_dir.join("mcp.cjs")).unwrap();
        assert!(mcp_js.contains("akbo-cli@4.0.0"));
        assert!(!mcp_js.contains("akbo-cli@3.7.0"));
        assert!(!mcp_js.contains("akbo-cli@3.6.1"));
        assert!(!mcp_js.contains("akbo-cli@3.6.0"));
        assert!(!mcp_js.contains("akbo-cli@3.5.0"));
        assert!(!mcp_js.contains("akbo-cli@3.4.0"));
        assert!(!mcp_js.contains("akbo-cli@3.3.0"));

        let cli_js = std::fs::read_to_string(plugin_dir.join("cli.cjs")).unwrap();
        assert!(cli_js.contains("akbo-cli@4.0.0"));
        assert!(!cli_js.contains("akbo-cli@3.7.0"));
        assert!(!cli_js.contains("akbo-cli@3.6.1"));
        assert!(!cli_js.contains("akbo-cli@3.6.0"));
        assert!(!cli_js.contains("akbo-cli@3.5.0"));
        assert!(!cli_js.contains("akbo-cli@3.4.0"));
        assert!(cli_js.contains("'--central'"));

        let mcp_cfg: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(plugin_dir.join("mcp_config.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(mcp_cfg["mcpServers"]["akbo"]["command"], "node");
        assert_eq!(mcp_cfg["mcpServers"]["akbo"]["args"][0], "mcp.cjs");

        let hooks_cfg: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(plugin_dir.join("hooks.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            hooks_cfg["akbo-central-pool-sync"]["SessionStart"][0]["command"],
            "node ./hooks/on-session-start.cjs"
        );
        assert_eq!(
            hooks_cfg["akbo-central-pool-sync"]["Stop"][0]["command"],
            "node ./hooks/on-stop.cjs"
        );

        let on_start_js = std::fs::read_to_string(plugin_dir.join("hooks").join("on-session-start.cjs")).unwrap();
        assert!(on_start_js.contains("pool-sync"));
        assert!(on_start_js.contains("indexed"));
        assert!(on_start_js.contains("akbo-cli@4.0.0"));
        assert!(!on_start_js.contains("akbo-cli@3.7.0"));
        assert!(!on_start_js.contains("akbo-cli@3.6.1"));

        let on_stop_js = std::fs::read_to_string(plugin_dir.join("hooks").join("on-stop.cjs")).unwrap();
        assert!(on_stop_js.contains("akbo-cli@4.0.0"));
        assert!(on_stop_js.contains(".pending"));
        assert!(!on_stop_js.contains("akbo-cli@3.7.0"));
        assert!(!on_stop_js.contains("akbo-cli@3.6.1"));
        assert!(!on_stop_js.contains("akbo-cli@3.6.0"));
        assert!(!on_stop_js.contains("akbo-cli@3.5.0"));
        assert!(!on_stop_js.contains("akbo-cli@3.4.0"));
        assert!(!on_stop_js.contains("akbo-cli@3.3.0"));

        let rules_md = std::fs::read_to_string(plugin_dir.join("rules").join("AGENTS.md")).unwrap();
        assert!(rules_md.contains("description:"));
        assert!(rules_md.contains("indexed"));
        assert!(rules_md.contains("akbo_record_observation"));
        assert!(rules_md.len() < 1200);

        let skill_md =
            std::fs::read_to_string(plugin_dir.join("skills").join("akbo").join("SKILL.md")).unwrap();
        assert!(skill_md.contains("akbo-cli@4.0.0"));
        assert!(skill_md.contains("cli.cjs"));
        assert!(skill_md.contains("akbo_upsert_units"));
        assert!(!skill_md.contains("akbo-cli@3.7.0"));
        assert!(!skill_md.contains("akbo-cli@3.6.0"));
        assert!(!skill_md.contains("akbo-cli@3.5.0"));
        assert!(!skill_md.contains("akbo-cli@3.4.0"));
        assert!(!skill_md.contains("akbo-cli@3.3.0"));

        // Default akbo_pool.json created with stageOnly: true and cliOnlyMode: false
        let pool_cfg_path = fake_home.join(".gemini").join("config").join("akbo_pool.json");
        let pool_cfg: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&pool_cfg_path).unwrap()).unwrap();
        assert_eq!(pool_cfg["stageOnly"], true);
        assert_eq!(pool_cfg["cliOnlyMode"], false);

        // Repair / Update preserves custom akbo_pool.json settings & honors cliOnlyMode by omitting mcp_config.json
        let custom_cfg = serde_json::json!({
            "centralPoolDir": "C:\\CustomPool",
            "stageOnly": false,
            "cliOnlyMode": true
        });
        std::fs::write(&pool_cfg_path, serde_json::to_string_pretty(&custom_cfg).unwrap()).unwrap();
        write_builtin_akbo_plugin_bundle(&fake_home).unwrap();
        let preserved_cfg: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&pool_cfg_path).unwrap()).unwrap();
        assert_eq!(preserved_cfg["centralPoolDir"], "C:\\CustomPool");
        assert_eq!(preserved_cfg["stageOnly"], false);
        assert_eq!(preserved_cfg["cliOnlyMode"], true);
        assert!(!plugin_dir.join("mcp_config.json").exists(), "mcp_config.json must be omitted in cliOnlyMode");

        // Turning cliOnlyMode back off restores mcp_config.json
        sync_akbo_mcp_config_file(&plugin_dir, false).unwrap();
        assert!(plugin_dir.join("mcp_config.json").exists());

        let _ = std::fs::remove_dir_all(&fake_home);
    }

    #[test]
    fn test_get_akbo_cli_status_for_home_detects_local_version() {
        let fake_home = std::env::temp_dir().join(format!(
            "gemini_desktop_akbo_status_test_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&fake_home).unwrap();

        let empty_status = get_akbo_cli_status_for_home(&fake_home);
        assert!(!empty_status.local_installed);
        assert!(empty_status.local_version.is_none());
        assert!(empty_status.plugin_dir.contains("akbo"));

        let local_pkg_dir = fake_home
            .join(".gemini")
            .join("config")
            .join("plugins")
            .join("akbo")
            .join("node_modules")
            .join("akbo-cli");
        std::fs::create_dir_all(local_pkg_dir.join("dist")).unwrap();
        std::fs::write(local_pkg_dir.join("dist").join("cli.js"), "console.log('ok');\n").unwrap();
        std::fs::write(
            local_pkg_dir.join("package.json"),
            r#"{"name":"akbo-cli","version":"3.6.1"}"#,
        )
        .unwrap();

        let outdated_status = get_akbo_cli_status_for_home(&fake_home);
        assert!(outdated_status.local_installed);
        assert_eq!(outdated_status.local_version.as_deref(), Some("3.6.1"));

        std::fs::write(
            local_pkg_dir.join("package.json"),
            r#"{"name":"akbo-cli","version":"4.0.0"}"#,
        )
        .unwrap();

        let current_status = get_akbo_cli_status_for_home(&fake_home);
        assert!(current_status.local_installed);
        assert_eq!(current_status.local_version.as_deref(), Some("4.0.0"));

        let _ = std::fs::remove_dir_all(&fake_home);
    }

    #[test]
    fn test_uninstall_plugin_rejects_traversal_names() {
        assert!(uninstall_agy_plugin_internal("..").is_err());
        assert!(uninstall_agy_plugin_internal("../../Windows").is_err());
        assert!(uninstall_agy_plugin_internal("foo/bar").is_err());
        assert!(uninstall_agy_plugin_internal("foo\\bar").is_err());
        assert!(uninstall_agy_plugin_internal("   ").is_err());
        assert!(uninstall_agy_plugin_internal("foo@../bar").is_err());
        assert!(uninstall_agy_plugin_internal("foo@bar@baz").is_err());
        assert!(is_safe_plugin_target_identifier("my-plugin"));
        assert!(is_safe_plugin_target_identifier("my-plugin@antigravity-plugins-official"));
        assert!(!is_safe_plugin_target_identifier("my-plugin@"));
        assert!(!is_safe_plugin_target_identifier("@marketplace"));

        let parsed = parse_plugin_validation_output(
            "demo@official",
            true,
            true,
            "\x1b[33m{\"warnings\":[\"Missing license\"]}\x1b[0m",
            "",
        );
        assert!(!parsed.success);
        assert_eq!(parsed.warnings, vec!["[warning] Missing license"]);
    }

    #[test]
    fn test_collect_gemini_extensions_for_dirs() {
        let tmp = std::env::temp_dir().join(format!("gemini_ext_scan_{}", uuid::Uuid::new_v4()));
        let home = tmp.join("home");
        let ext_dir = home.join(".gemini").join("extensions").join("nanobanana");
        std::fs::create_dir_all(ext_dir.join("hooks")).unwrap();
        std::fs::write(
            ext_dir.join("gemini-extension.json"),
            serde_json::json!({
                "name": "nanobanana",
                "version": "1.2.0",
                "description": "Image generation extension",
                "contextFileName": "GEMINI.md",
                "mcpServers": { "nanobanana_mcp": { "command": "node" } },
                "excludeTools": ["run_shell_command"]
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(ext_dir.join("hooks").join("hooks.json"), "{}").unwrap();

        let exts = collect_gemini_extensions_for_dirs(None, Some(&home));
        assert_eq!(exts.len(), 1);
        assert_eq!(exts[0].name, "nanobanana");
        assert_eq!(exts[0].version.as_deref(), Some("1.2.0"));
        assert_eq!(exts[0].mcp_servers, vec!["nanobanana_mcp".to_string()]);
        assert!(exts[0].has_hooks);
        assert_eq!(exts[0].exclude_tools_count, 1);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_akbo_staged_proposals_parser_and_id_guard() {
        assert!(is_safe_akbo_proposal_id("staged-ADR-WINGET-0ACD-mxqa74v8"));
        assert!(is_safe_akbo_proposal_id("all"));
        assert!(!is_safe_akbo_proposal_id(""));
        assert!(!is_safe_akbo_proposal_id("../secret"));
        assert!(!is_safe_akbo_proposal_id("--flag"));
        assert!(!is_safe_akbo_proposal_id("a/b"));

        let payload = serde_json::json!([
            {
                "id": "staged-1",
                "targetUnitId": "ADR-001",
                "domain": "decisions",
                "action": "record_decision",
                "title": "Keep config clean",
                "proposed_decision": "Use central pool",
                "reason": "Avoid dirtying git",
                "timestamp": "2026-12-16T15:00:00Z",
                "status": "staged"
            }
        ]);
        let parsed = parse_akbo_staged_proposals_json(&payload);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "staged-1");
        assert_eq!(parsed[0].target_unit_id, "ADR-001");
        assert_eq!(parsed[0].proposed_rule, "Use central pool");
    }

    #[test]
    fn test_akbo_cli_standalone_status_and_outdated_semver() {
        assert!(is_akbo_cli_outdated("3.7.0", "4.0.0"));
        assert!(is_akbo_cli_outdated("v3.9.9", "4.0.0"));
        assert!(!is_akbo_cli_outdated("4.0.0", "4.0.0"));
        assert!(!is_akbo_cli_outdated("4.1.0", "4.0.0"));

        let tmp = std::env::temp_dir().join(format!(
            "gemini_akbo_roots_test_{}",
            uuid::Uuid::new_v4()
        ));
        let fake_home = tmp.join("home");
        let tools_root = tmp.join("tools");
        let standalone_pkg = tools_root.join("akbo-cli").join("node_modules").join("akbo-cli");
        std::fs::create_dir_all(standalone_pkg.join("dist")).unwrap();
        std::fs::create_dir_all(&fake_home).unwrap();
        std::fs::write(standalone_pkg.join("dist").join("cli.js"), "// ok").unwrap();
        std::fs::write(
            standalone_pkg.join("package.json"),
            r#"{"name":"akbo-cli","version":"4.0.0"}"#,
        )
        .unwrap();

        let status = get_akbo_cli_status_for_roots(&fake_home, Some(&tools_root));
        assert!(status.standalone_installed);
        assert_eq!(status.standalone_version.as_deref(), Some("4.0.0"));
        assert!(!status.local_installed);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_sanitize_plugin_logo_url_and_hooks_jsonc_parsing() {
        assert_eq!(
            sanitize_plugin_logo_url("https://example.com/logo.png").as_deref(),
            Some("https://example.com/logo.png")
        );
        assert_eq!(sanitize_plugin_logo_url("http://example.com/logo.png"), None);
        assert_eq!(sanitize_plugin_logo_url("file:///C:/logo.png"), None);
        assert_eq!(sanitize_plugin_logo_url("data:image/png;base64,abc"), None);
        assert_eq!(sanitize_plugin_logo_url("javascript:alert(1)"), None);
        assert_eq!(sanitize_plugin_logo_url("/relative/logo.png"), None);
        assert_eq!(sanitize_plugin_logo_url("https://user:pass@example.com/logo.png"), None);
        assert_eq!(sanitize_plugin_logo_url("https://example.com/a b.png"), None);

        let tmp = std::env::temp_dir().join(format!("gemini_plugin_hooks_{}", uuid::Uuid::new_v4()));
        let plugin_dir = tmp.join("demo");
        std::fs::create_dir_all(plugin_dir.join("hooks")).unwrap();
        // Agent Plugins 1.1.0 portable hooks.json with JSONC comments and trailing comma
        std::fs::write(
            plugin_dir.join("hooks").join("hooks.json"),
            r#"{
              // portable hooks
              "hooks": {
                "PreToolUse": [
                  {
                    "hooks": [
                      { "command": "node ./check.cjs", },
                    ],
                  },
                ],
              },
            }"#,
        )
        .unwrap();
        let hooks = parse_plugin_hooks_json(&plugin_dir);
        assert_eq!(hooks.len(), 1);
        assert_eq!(hooks[0].event, "PreToolUse");
        assert_eq!(hooks[0].command, "node ./check.cjs");

        let outside = tmp.join("outside.json");
        std::fs::write(&outside, "{}").unwrap();
        assert!(!is_path_confined_to_root(&outside, &plugin_dir));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_parse_plugin_validation_output_components_and_themes() {
        let json_out = r#"{
            "dir": "C:/plugins/my-theme",
            "manifest": "plugin.json",
            "name": "my-theme",
            "agentPluginsSpec": true,
            "components": {
                "agents": 1,
                "hooks": 1,
                "mcpServers": 2,
                "rules": 1,
                "sidecars": 0,
                "skills": 3,
                "themes": 2
            },
            "findings": [
                {
                    "severity": "error",
                    "file": "auth.json",
                    "message": "unknown field \"extra\""
                },
                {
                    "severity": "warning",
                    "file": "themes/dark.json",
                    "message": "invalid color token"
                }
            ]
        }"#;
        let parsed = parse_plugin_validation_output("my-theme", false, false, json_out, "");
        assert!(!parsed.success);
        assert_eq!(parsed.agent_plugins_spec, Some(true));
        let comps = parsed.components.expect("expected components");
        assert_eq!(comps.skills, 3);
        assert_eq!(comps.themes, 2);
        assert_eq!(comps.mcp_servers, 2);
        assert_eq!(parsed.errors.len(), 1);
        assert!(parsed.errors[0].contains("auth.json"));
        assert_eq!(parsed.warnings.len(), 1);
        assert!(parsed.warnings[0].contains("themes/dark.json"));
    }

    #[test]
    fn test_parse_agy_plugin_list_json_accepts_string_hook_names_and_entries() {
        let json_out = "\u{FEFF}[
          {
            \"name\": \"akbo\",
            \"enabled\": true,
            \"version\": \"4.0.0\",
            \"path\": \"C:\\\\Users\\\\demo\\\\.gemini\\\\config\\\\plugins\\\\akbo\",
            \"skills\": [\"akbo\"],
            \"rules\": [\"AGENTS.md\"],
            \"hooks\": [\"akbo-central-pool-sync\"]
          },
          {
            \"name\": \"structured-plugin\",
            \"enabled\": false,
            \"hooks\": [
              \"group-name\",
              {
                \"event\": \"SessionStart\",
                \"command\": \"node ./hooks/start.cjs\",
                \"hookName\": \"group-name\"
              }
            ]
          },
          {
            \"name\": \"null-hooks\",
            \"enabled\": true,
            \"hooks\": null
          }
        ]";

        let plugins = parse_agy_plugin_list_json(json_out).expect("should parse agy plugin list JSON");
        assert_eq!(plugins.len(), 3);
        assert_eq!(plugins[0].name, "akbo");
        assert!(plugins[0].hooks.is_none(), "string hook names defer to hooks.json enrichment");

        let structured_hooks = plugins[1].hooks.as_ref().expect("structured hook entry should be kept");
        assert_eq!(structured_hooks.len(), 1);
        assert_eq!(structured_hooks[0].event, "SessionStart");
        assert_eq!(structured_hooks[0].command, "node ./hooks/start.cjs");
        assert_eq!(structured_hooks[0].hook_name.as_deref(), Some("group-name"));

        assert!(plugins[2].hooks.is_none());

        assert!(parse_agy_plugin_list_json(r#"[{"name":"bad","enabled":true,"hooks":123}]"#).is_err());

        // End-to-end check: enrich a plugin whose agy JSON listed a string hook name from hooks.json
        let tmp = std::env::temp_dir().join(format!("gemini_akbo_list_enrich_{}", uuid::Uuid::new_v4()));
        let plugin_dir = write_builtin_akbo_plugin_bundle(&tmp).unwrap();
        let single_json = serde_json::json!([{
            "name": "akbo",
            "enabled": true,
            "version": "4.0.0",
            "path": plugin_dir.to_string_lossy(),
            "hooks": ["akbo-central-pool-sync"]
        }])
        .to_string();
        let mut enriched = parse_agy_plugin_list_json(&single_json).unwrap();
        assert!(enriched[0].hooks.is_none());
        let parsed_hooks = parse_plugin_hooks_json(&plugin_dir);
        assert_eq!(parsed_hooks.len(), 2);
        enriched[0].hooks = Some(parsed_hooks);
        assert_eq!(enriched[0].hooks.as_ref().unwrap()[0].hook_name.as_deref(), Some("akbo-central-pool-sync"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
