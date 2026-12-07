use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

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
    let mut plugins: Vec<AgyPluginInfo> = serde_json::from_str(crate::commands::strip_utf8_bom(json_text.trim()))
        .map_err(|e| format!("Failed to parse agy plugin list JSON: {}", e))?;

    // Enrich each plugin with metadata from its local plugin.json if present
    for plugin in &mut plugins {
        if let Some(ref path_str) = plugin.path {
            let manifest_path = PathBuf::from(path_str).join("plugin.json");
            if manifest_path.exists() {
                if let Ok(manifest_content) = std::fs::read_to_string(&manifest_path) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(crate::commands::strip_utf8_bom(&manifest_content)) {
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
                                .map(|s| s.to_string());
                        }
                    }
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

    let action = if enabled { "enable" } else { "disable" };
    let output = crate::process_manager::ProcessSupervisor::build_cli_command(
        &bin,
        &["plugin", action, name],
    )
    .output();

    let out = output.map_err(|e| format!("Failed to execute agy plugin {}: {}", action, e))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();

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

const AKBO_CLI_VERSION: &str = "3.6.1";

fn akbo_manifest_json() -> serde_json::Value {
    serde_json::json!({
        "name": "akbo",
        "displayName": "AKBO Knowledge Oracle & Central Memory Pool",
        "version": AKBO_CLI_VERSION,
        "description": "Hybrid AST Codebase Knowledge Graph (Incremental TS Program/TypeChecker + WASM tree-sitter), filtered 5m watched MCP graph cache + No-MCP CLI fallback (--central, search, impact, pool-sync), centralized cross-project knowledge pooling, AST-backed convention guardrails, and staged post-conversation memory consolidation ('dreaming')."
    })
}

fn akbo_on_stop_script() -> &'static str {
    r#"#!/usr/bin/env node
const fs = require('fs');
const path = require('path');
const { execSync } = require('child_process');

function allowStop() {
  // Antigravity CLI parses hook stdout via protojson; emit an empty JSON object when allowing stop.
  process.stdout.write('{}');
}

function main() {
  let rawInput = '';
  try {
    rawInput = fs.readFileSync(0, 'utf-8');
  } catch {
    allowStop();
    return;
  }

  if (!rawInput.trim()) {
    allowStop();
    return;
  }

  let payload = {};
  try {
    payload = JSON.parse(rawInput);
  } catch {
    allowStop();
    return;
  }

  // Prevent recursive stop-hook firing during continuation turns (agy uses camelCase continuationActive)
  if (payload && (payload.continuationActive || payload.continuation_active)) {
    allowStop();
    return;
  }

  const rawWorkspace = (payload.workspacePaths && payload.workspacePaths[0]) || payload.cwd;
  const resolvedPluginDir = path.resolve(__dirname, '..');
  const isSameDir = (a, b) => {
    const ra = path.resolve(a);
    const rb = path.resolve(b);
    return process.platform === 'win32' ? ra.toLowerCase() === rb.toLowerCase() : ra === rb;
  };
  if (!rawWorkspace || isSameDir(rawWorkspace, resolvedPluginDir)) {
    allowStop();
    return;
  }

  const workspacePath = rawWorkspace;
  const userHome = process.env.USERPROFILE || process.env.HOME || '';
  const configFile = path.join(userHome, '.gemini', 'config', 'akbo_pool.json');

  let centralPoolRoot = process.env.AKBO_CENTRAL_POOL_DIR || process.env.AKBO_POOL_DIR;
  let stageOnly = true;

  if (fs.existsSync(configFile)) {
    try {
      const cfg = JSON.parse(fs.readFileSync(configFile, 'utf-8'));
      if (cfg.centralPoolDir && cfg.centralPoolDir.trim()) {
        centralPoolRoot = cfg.centralPoolDir.trim();
      }
      if (cfg.stageOnly !== undefined) {
        stageOnly = Boolean(cfg.stageOnly);
      }
    } catch {}
  }

  if (!centralPoolRoot) {
    centralPoolRoot = path.join(userHome, '.akb', 'central-pool');
  }

  let projectName = path.basename(path.resolve(workspacePath));
  try {
    const gitRemote = execSync('git config --get remote.origin.url', {
      cwd: workspacePath,
      stdio: ['ignore', 'pipe', 'ignore'],
      timeout: 3000
    }).toString().trim();

    if (gitRemote) {
      const match = gitRemote.match(/\/([^\/]+?)(\.git)?$/);
      if (match && match[1]) {
        projectName = match[1];
      }
    }
  } catch {}

  const targetProjectPool = path.join(centralPoolRoot, 'projects', projectName);
  try {
    fs.mkdirSync(targetProjectPool, { recursive: true });
  } catch {}

  // Migrate any leftover workspace session files into central pool and purge workspace .akb
  try {
    const wsAkb = path.join(workspacePath, '.akb');
    if (fs.existsSync(wsAkb)) {
      const wsSessions = path.join(wsAkb, 'sessions');
      const poolSessions = path.join(targetProjectPool, '.akb', 'sessions');
      if (fs.existsSync(wsSessions)) {
        fs.mkdirSync(poolSessions, { recursive: true });
        for (const agent of fs.readdirSync(wsSessions)) {
          const srcAgent = path.join(wsSessions, agent);
          const destAgent = path.join(poolSessions, agent);
          if (!fs.statSync(srcAgent).isDirectory()) continue;
          fs.mkdirSync(destAgent, { recursive: true });
          const srcObs = path.join(srcAgent, 'observations.jsonl');
          const destObs = path.join(destAgent, 'observations.jsonl');
          if (fs.existsSync(srcObs)) {
            const srcLines = fs.readFileSync(srcObs, 'utf-8').split('\n').filter(Boolean);
            let destLines = [];
            if (fs.existsSync(destObs)) {
              destLines = fs.readFileSync(destObs, 'utf-8').split('\n').filter(Boolean);
            }
            const existingIds = new Set(destLines.map(l => {
              try { return JSON.parse(l).id; } catch { return null; }
            }).filter(Boolean));
            for (const line of srcLines) {
              try {
                const parsed = JSON.parse(line);
                if (!existingIds.has(parsed.id)) {
                  destLines.push(line);
                }
              } catch {}
            }
            fs.writeFileSync(destObs, destLines.join('\n') + '\n', 'utf8');
          }
        }
      }
      fs.rmSync(wsAkb, { recursive: true, force: true });
    }
  } catch {}

  // Mirror repo-local knowledge/ non-destructively into the central pool
  try {
    const localKDir = path.join(workspacePath, 'knowledge');
    if (fs.existsSync(localKDir) && !isSameDir(workspacePath, targetProjectPool)) {
      const poolKDir = path.join(targetProjectPool, 'knowledge');
      let hasPoolOnlyUnits = false;
      if (fs.existsSync(poolKDir)) {
        const checkPoolOnly = (dir, relBase = '') => {
          for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
            const rel = relBase ? path.join(relBase, entry.name) : entry.name;
            const fullPool = path.join(dir, entry.name);
            if (entry.isDirectory()) {
              checkPoolOnly(fullPool, rel);
            } else if (
              entry.isFile() &&
              (entry.name.endsWith('.yaml') || entry.name.endsWith('.yml')) &&
              entry.name.toLowerCase() !== 'index.yaml' &&
              !fs.existsSync(path.join(localKDir, rel))
            ) {
              hasPoolOnlyUnits = true;
            }
          }
        };
        checkPoolOnly(poolKDir);
      }

      const mirrorDir = (srcDir, destDir, relBase = '') => {
        fs.mkdirSync(destDir, { recursive: true });
        for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
          const rel = relBase ? path.join(relBase, entry.name) : entry.name;
          const srcPath = path.join(srcDir, entry.name);
          const destPath = path.join(destDir, entry.name);
          if (entry.isDirectory()) {
            mirrorDir(srcPath, destPath, rel);
            continue;
          }
          if (!entry.isFile() || (!entry.name.endsWith('.yaml') && !entry.name.endsWith('.yml'))) {
            continue;
          }
          if (rel.toLowerCase() === 'index.yaml' && fs.existsSync(destPath) && hasPoolOnlyUnits) {
            continue;
          }
          let shouldCopy = !fs.existsSync(destPath);
          if (!shouldCopy) {
            try {
              if (fs.statSync(srcPath).mtimeMs > fs.statSync(destPath).mtimeMs + 1) {
                shouldCopy = true;
              }
            } catch {
              shouldCopy = true;
            }
          }
          if (shouldCopy) {
            fs.copyFileSync(srcPath, destPath);
          }
        }
      };
      mirrorDir(localKDir, poolKDir);
    }
  } catch {}

  // Skip spawning CLI entirely if there are no pending unconsolidated observations
  let hasPendingObservations = false;
  try {
    const poolSessions = path.join(targetProjectPool, '.akb', 'sessions');
    if (fs.existsSync(poolSessions)) {
      for (const agent of fs.readdirSync(poolSessions)) {
        const obsFile = path.join(poolSessions, agent, 'observations.jsonl');
        if (!fs.existsSync(obsFile)) continue;
        const lines = fs.readFileSync(obsFile, 'utf-8').split('\n').filter(Boolean);
        for (const line of lines) {
          try {
            const parsed = JSON.parse(line);
            if (!parsed.status || parsed.status === 'recorded') {
              hasPendingObservations = true;
              break;
            }
          } catch {}
        }
        if (hasPendingObservations) break;
      }
    }
  } catch {}

  if (!hasPendingObservations) {
    allowStop();
    return;
  }

  // Run dreaming exclusively in targetProjectPool
  try {
    const stageArg = stageOnly ? ' --stage-only' : ' --auto-approve';
    const PINNED_PKG = 'akbo-cli@3.6.1';
    let runner = `npx -y ${PINNED_PKG}`;

    try {
      const pkgJsonPath = path.join(workspacePath, 'package.json');
      const localCli = path.join(workspacePath, 'dist', 'cli.js');
      if (fs.existsSync(pkgJsonPath) && fs.existsSync(localCli)) {
        const pkg = JSON.parse(fs.readFileSync(pkgJsonPath, 'utf-8'));
        if (pkg && pkg.name === 'akbo-cli') {
          runner = `"${process.execPath}" "${localCli}"`;
        }
      }
    } catch {}

    if (runner.startsWith('npx')) {
      const pluginLocalCli = path.join(resolvedPluginDir, 'node_modules', 'akbo-cli', 'dist', 'cli.js');
      if (fs.existsSync(pluginLocalCli)) {
        runner = `"${process.execPath}" "${pluginLocalCli}"`;
      }
    }

    if (runner.startsWith('npx')) {
      try {
        const checkCmd = process.platform === 'win32' ? 'where akbo' : 'which akbo';
        execSync(checkCmd, { stdio: 'ignore', timeout: 2000 });
        runner = 'akbo';
      } catch {}
    }

    const cmd = `${runner} dream "${workspacePath}" --pool "${targetProjectPool}"${stageArg} --json`;

    execSync(cmd, {
      cwd: workspacePath,
      stdio: ['ignore', 'pipe', 'pipe'],
      timeout: 30000,
      env: { ...process.env, AKBO_POOL_DIR: targetProjectPool }
    });

    // Ensure workspace remains unpolluted (clean any stray .akb created during dream)
    try {
      const wsAkb = path.join(workspacePath, '.akb');
      if (fs.existsSync(wsAkb)) {
        fs.rmSync(wsAkb, { recursive: true, force: true });
      }
    } catch {}
  } catch (err) {
    console.error('[akbo-central-pool-sync] dream deferred:', err && err.message ? err.message : String(err));
  }

  allowStop();
}

main();
"#
}

fn akbo_on_session_start_script() -> &'static str {
    r#"#!/usr/bin/env node
const fs = require('fs');
const path = require('path');
const { execFileSync, execSync } = require('child_process');

function emitEmpty() {
  process.stdout.write('{}');
}

function isSameDir(a, b) {
  const ra = path.resolve(a);
  const rb = path.resolve(b);
  return process.platform === 'win32' ? ra.toLowerCase() === rb.toLowerCase() : ra === rb;
}

function resolveProjectName(targetDir) {
  const absTarget = path.resolve(targetDir);
  let projectName = path.basename(absTarget);
  if (fs.existsSync(absTarget)) {
    try {
      const gitRemote = execSync('git config --get remote.origin.url', {
        cwd: absTarget,
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 2000
      }).toString().trim();
      if (gitRemote) {
        const match = gitRemote.match(/[:\/]([^\/:]+?)(\.git)?$/);
        if (match && match[1]) return match[1];
      }
    } catch {}
    try {
      const topLevel = execSync('git rev-parse --show-toplevel', {
        cwd: absTarget,
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 2000
      }).toString().trim();
      if (topLevel) {
        const topBase = path.basename(path.resolve(topLevel));
        if (topBase) projectName = topBase;
      }
    } catch {}
  }
  return projectName && projectName !== '.' && projectName !== '..' ? projectName : 'root';
}

function quickMirrorLocalKnowledge(targetDir, targetPoolDir) {
  try {
    const localKDir = path.join(targetDir, 'knowledge');
    if (!fs.existsSync(localKDir) || isSameDir(targetDir, targetPoolDir)) return;
    const poolKDir = path.join(targetPoolDir, 'knowledge');
    let hasPoolOnlyUnits = false;
    if (fs.existsSync(poolKDir)) {
      const scanPool = (dir, relBase = '') => {
        for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
          const rel = relBase ? path.join(relBase, entry.name) : entry.name;
          const full = path.join(dir, entry.name);
          if (entry.isDirectory()) scanPool(full, rel);
          else if (
            entry.isFile() &&
            (entry.name.endsWith('.yaml') || entry.name.endsWith('.yml')) &&
            entry.name.toLowerCase() !== 'index.yaml' &&
            !fs.existsSync(path.join(localKDir, rel))
          ) {
            hasPoolOnlyUnits = true;
          }
        }
      };
      scanPool(poolKDir);
    }
    const mirror = (srcDir, destDir, relBase = '') => {
      fs.mkdirSync(destDir, { recursive: true });
      for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
        const rel = relBase ? path.join(relBase, entry.name) : entry.name;
        const srcPath = path.join(srcDir, entry.name);
        const destPath = path.join(destDir, entry.name);
        if (entry.isDirectory()) {
          mirror(srcPath, destPath, rel);
          continue;
        }
        if (!entry.isFile() || (!entry.name.endsWith('.yaml') && !entry.name.endsWith('.yml'))) continue;
        if (rel.toLowerCase() === 'index.yaml' && fs.existsSync(destPath) && hasPoolOnlyUnits) continue;
        let shouldCopy = !fs.existsSync(destPath);
        if (!shouldCopy) {
          try {
            if (fs.statSync(srcPath).mtimeMs > fs.statSync(destPath).mtimeMs + 1) shouldCopy = true;
          } catch {
            shouldCopy = true;
          }
        }
        if (shouldCopy) fs.copyFileSync(srcPath, destPath);
      }
    };
    mirror(localKDir, poolKDir);
  } catch {}
}

function main() {
  let rawInput = '';
  try {
    rawInput = fs.readFileSync(0, 'utf-8');
  } catch {
    emitEmpty();
    return;
  }

  if (!rawInput.trim()) {
    emitEmpty();
    return;
  }

  let payload = {};
  try {
    payload = JSON.parse(rawInput);
  } catch {
    emitEmpty();
    return;
  }

  const rawWorkspace = (payload.workspacePaths && payload.workspacePaths[0]) || payload.cwd;
  const resolvedPluginDir = path.resolve(process.env.PLUGIN_ROOT || path.join(__dirname, '..'));
  if (!rawWorkspace || isSameDir(rawWorkspace, resolvedPluginDir) || !fs.existsSync(rawWorkspace)) {
    emitEmpty();
    return;
  }

  const workspacePath = path.resolve(rawWorkspace);
  const cliWrapper = path.join(resolvedPluginDir, 'cli.cjs');

  // Resolve local/global akbo-cli synchronously without ever calling npx during SessionStart
  let localCliEntry = null;
  try {
    const pkgPath = path.join(workspacePath, 'package.json');
    const wsCli = path.join(workspacePath, 'dist', 'cli.js');
    if (fs.existsSync(pkgPath) && fs.existsSync(wsCli)) {
      const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf-8'));
      if (pkg && pkg.name === 'akbo-cli') localCliEntry = wsCli;
    }
  } catch {}

  if (!localCliEntry) {
    const pluginCli = path.join(resolvedPluginDir, 'node_modules', 'akbo-cli', 'dist', 'cli.js');
    if (fs.existsSync(pluginCli)) localCliEntry = pluginCli;
  }

  let globalBin = null;
  if (!localCliEntry) {
    try {
      const checkCmd = process.platform === 'win32' ? 'where akbo' : 'which akbo';
      const out = execSync(checkCmd, { stdio: ['ignore', 'pipe', 'ignore'], timeout: 2000 }).toString().trim();
      if (out) globalBin = out.split(/\r?\n/)[0].trim();
    } catch {}
  }

  const env = { ...process.env, AKBO_DISALLOW_DIRS: resolvedPluginDir };
  let syncSummary = null;

  if (localCliEntry) {
    try {
      const out = execFileSync(process.execPath, [localCliEntry, 'pool-sync', workspacePath, '-j'], {
        cwd: workspacePath,
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 5000,
        env
      }).toString().trim();
      syncSummary = JSON.parse(out);
    } catch {}
  } else if (globalBin) {
    try {
      const out = execSync(`akbo pool-sync "${workspacePath}" -j`, {
        cwd: workspacePath,
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 5000,
        env
      }).toString().trim();
      syncSummary = JSON.parse(out);
    } catch {}
  } else {
    // Fast pure-Node fallback mirror without spawning npx
    const userHome = process.env.USERPROFILE || process.env.HOME || '';
    const cfgPath = path.join(userHome, '.gemini', 'config', 'akbo_pool.json');
    let centralRoot = process.env.AKBO_CENTRAL_POOL_DIR || '';
    if (!centralRoot && fs.existsSync(cfgPath)) {
      try {
        const cfg = JSON.parse(fs.readFileSync(cfgPath, 'utf-8').replace(/^\uFEFF/, ''));
        if (cfg.centralPoolDir && cfg.centralPoolDir.trim()) centralRoot = cfg.centralPoolDir.trim();
      } catch {}
    }
    if (!centralRoot) centralRoot = path.join(userHome, '.akb', 'central-pool');
    const targetPool = path.join(path.resolve(centralRoot), 'projects', resolveProjectName(workspacePath));
    quickMirrorLocalKnowledge(workspacePath, targetPool);
    syncSummary = { poolDir: targetPool, writable: true, offlineBinaryMissing: true };
  }

  const poolNote = syncSummary && syncSummary.poolDir
    ? ` (pool: ${syncSummary.poolDir}, writable: ${syncSummary.writable !== false}${syncSummary.writable === false && syncSummary.writeError ? ` [${syncSummary.writeError}]` : ''})`
    : '';
  const offlineHint = syncSummary && syncSummary.offlineBinaryMissing
    ? ' Note: install akbo-cli@3.6.1 locally in Plugins -> AKBO for offline speed.'
    : '';

  const message =
    `AKBO CLI fallback: node "${cliWrapper}" <cmd> "${workspacePath}"${poolNote}. ` +
    `Use akbo_* MCP tools if present; otherwise activate skill "akbo" (skills/akbo/SKILL.md).${offlineHint}`;

  process.stdout.write(JSON.stringify({
    injectSteps: [
      {
        systemMessage: {
          systemMessage: message
        }
      }
    ]
  }));
}

try {
  main();
} catch {
  emitEmpty();
}
"#
}

fn akbo_rules_markdown() -> &'static str {
    r#"---
trigger: always_on
description: AKBO Central Knowledge Pool rules for codebase graph lookups, invariants, and out-of-band dreaming.
---

# 🧠 AKBO Centralized Knowledge & Memory Rules

## 0. Transport Mode (MCP vs. No-MCP CLI Fallback)
- Use `akbo_*` MCP tools whenever they are present in your active toolset.
- If `akbo_*` MCP tools are absent (for example, blocked by corporate/BAIC license policy), activate/read the `akbo` skill (`skills/akbo/SKILL.md`) and execute the equivalent `akbo` CLI commands via `node "<pluginDir>/cli.cjs"` (or `akbo ... --central`).

## 1. Pre-Execution Grounding
- Before proposing code modifications, investigating unfamiliar project architectures, or querying dependencies, pass the active project workspace root as `dir` when calling `akbo_context`, `akbo_search`, or `akbo_list_invariants` to retrieve the project's Codebase Knowledge Graph (CKG) and approved architectural constraints with 0 token waste (`akbo_context` returns compact file-level context from the warm MCP graph cache by default; pass `scope: "symbol"` or `hops: 1` when symbol call/import edges are needed).
- Never perform speculative raw file grepping if high-level architectural standards exist in the central knowledge pool.

## 2. Project Analysis & Baseline Knowledge Onboarding
- `akbo_harvest` only scans deterministic code topology into `.akb/caches/` (0 LLM tokens); it does **not** create Knowledge Units (`knowledge/*.yaml`, `index.yaml`).
- When a repository already has a tracked repo-local `knowledge/` folder, `mcp.cjs` and `on-stop.cjs` mirror it non-destructively into `~/.akb/central-pool/projects/<project>/knowledge/`, and `akbo_list_invariants` reports the resolved source (`local`, `pool`, or `local+pool`). Never delete or overwrite the repository's own `knowledge/` files.
- When analyzing, documenting, or onboarding a project—especially when `akbo_list_invariants` returns empty (`[]`), no `knowledge/index.yaml` exists yet, or units only exist locally (`source: "local"`) without a central pool entry—run `akbo_harvest` with `dir`, inspect key manifests/modules, and persist baseline Knowledge Units into the central pool via `akbo_upsert_units` (passing `dir`, and optional `pool` if targeting an explicit pool directory):
  - Standard units (`architecture_standard`, `development_standard`, `product_rule`): require `id` (e.g. `ARCH-SYS-001`), `type`, `title`, `domain` (`architecture` | `development` | `product`), `status` (`"approved"`), `applies_to` (`string[]`), `rule`, `do` (`string[]`, min 1), `dont` (`string[]`, min 1), `reason`.
  - Decision units (`architecture_decision`): require `id` (e.g. `ADR-001`), `type` (`"architecture_decision"`), `title`, `domain` (`"decisions"`), `status` (`"approved"`), `decision`, `context`, `applies_to` (`string[]`).

## 3. Out-of-Band Observation Recording
- Whenever you encounter an undocumented convention, resolve a tricky bug, or identify a runtime trap, immediately call `akbo_record_observation` using its exact schema parameters:
  - `topic`: Target subsystem, endpoint, file, or library (required)
  - `finding`: Concrete technical insight, trap, or bug workaround (required)
  - `reproducible_fix`: Actionable do/dont solution or pattern to adhere to (optional)
  - `associated_files`: Relevant relative file paths involved (optional)
- Do not write extensive runbooks into conversation replies; the Stop hook runs `akbo dream` in the central pool (`--stage-only` writes proposals to `.akb/staged/` unless `stageOnly: false` is enabled or approved via `akbo_dream`).

## 4. Runtime Guardrails
- Before making significant modifications to core files or schemas, call `akbo_guard` to verify that proposed changes do not violate active `dont:` directives or deprecated standards.

## 5. Central Pool Isolation (Zero Workspace Pollution)
- All session observations (`.akb/sessions/`), Codebase Knowledge Graph caches (`.akb/caches/`), and durable knowledge units (`knowledge/`, `ADR-xxx.yaml`, `index.yaml`) reside exclusively in the external Central Knowledge Pool (`~/.akb/central-pool/projects/<project>/`).
- Never create or write `.akb/` folders or ephemeral session caches directly into the active project workspace.
"#
}

fn akbo_mcp_script() -> &'static str {
    r#"#!/usr/bin/env node
const fs = require('fs');
const path = require('path');
const { spawn, execSync } = require('child_process');

function samePath(a, b) {
  const ra = path.resolve(a);
  const rb = path.resolve(b);
  return process.platform === 'win32' ? ra.toLowerCase() === rb.toLowerCase() : ra === rb;
}

const rawEnvWorkspace =
  (process.env.WORKSPACE_DIR && process.env.WORKSPACE_DIR.trim()) ||
  (process.env.PROJECT_DIR && process.env.PROJECT_DIR.trim()) ||
  '';
const resolvedPluginDir = path.resolve(__dirname);
const resolvedCwd = path.resolve(process.cwd());
const workspacePath = rawEnvWorkspace ? path.resolve(rawEnvWorkspace) : resolvedCwd;
const isPluginFallback = !rawEnvWorkspace && samePath(workspacePath, resolvedPluginDir);

const userHome = process.env.USERPROFILE || process.env.HOME || '';
const configFile = path.join(userHome, '.gemini', 'config', 'akbo_pool.json');

let centralPoolRoot = process.env.AKBO_CENTRAL_POOL_DIR || '';
if (!centralPoolRoot && !isPluginFallback && process.env.AKBO_POOL_DIR && process.env.AKBO_POOL_DIR.trim()) {
  centralPoolRoot = process.env.AKBO_POOL_DIR.trim();
}
if (fs.existsSync(configFile)) {
  try {
    const cfg = JSON.parse(fs.readFileSync(configFile, 'utf-8'));
    if (cfg.centralPoolDir && cfg.centralPoolDir.trim()) {
      centralPoolRoot = cfg.centralPoolDir.trim();
    }
  } catch {}
}

if (!centralPoolRoot) {
  centralPoolRoot = path.join(userHome, '.akb', 'central-pool');
}
centralPoolRoot = path.resolve(centralPoolRoot);

const projectPoolCache = new Map();

function resolveProjectName(targetDir) {
  const absTarget = path.resolve(targetDir);
  let projectName = path.basename(absTarget);

  if (fs.existsSync(absTarget)) {
    try {
      const gitRemote = execSync('git config --get remote.origin.url', {
        cwd: absTarget,
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 3000
      }).toString().trim();

      if (gitRemote) {
        const match = gitRemote.match(/[:\/]([^\/:]+?)(\.git)?$/);
        if (match && match[1]) {
          return match[1];
        }
      }
    } catch {}

    try {
      const topLevel = execSync('git rev-parse --show-toplevel', {
        cwd: absTarget,
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 3000
      }).toString().trim();

      if (topLevel) {
        const topBase = path.basename(path.resolve(topLevel));
        if (topBase) {
          projectName = topBase;
        }
      }
    } catch {}
  }

  return projectName && projectName !== '.' && projectName !== '..' ? projectName : 'root';
}

function migrateWorkspaceAkb(targetDir, targetProjectPool) {
  try {
    const wsAkb = path.join(targetDir, '.akb');
    if (fs.existsSync(wsAkb)) {
      const wsSessions = path.join(wsAkb, 'sessions');
      const poolSessions = path.join(targetProjectPool, '.akb', 'sessions');
      if (fs.existsSync(wsSessions)) {
        fs.mkdirSync(poolSessions, { recursive: true });
        for (const agent of fs.readdirSync(wsSessions)) {
          const srcAgentDir = path.join(wsSessions, agent);
          const destAgentDir = path.join(poolSessions, agent);
          if (!fs.statSync(srcAgentDir).isDirectory()) continue;
          fs.mkdirSync(destAgentDir, { recursive: true });
          const srcObs = path.join(srcAgentDir, 'observations.jsonl');
          const destObs = path.join(destAgentDir, 'observations.jsonl');
          if (fs.existsSync(srcObs)) {
            const srcLines = fs.readFileSync(srcObs, 'utf-8').split('\n').filter(Boolean);
            let destLines = [];
            if (fs.existsSync(destObs)) {
              destLines = fs.readFileSync(destObs, 'utf-8').split('\n').filter(Boolean);
            }
            const existingIds = new Set(destLines.map(l => {
              try { return JSON.parse(l).id; } catch { return null; }
            }).filter(Boolean));
            for (const line of srcLines) {
              try {
                const parsed = JSON.parse(line);
                if (!existingIds.has(parsed.id)) {
                  destLines.push(line);
                }
              } catch {}
            }
            fs.writeFileSync(destObs, destLines.join('\n') + '\n', 'utf8');
          }
        }
      }
      fs.rmSync(wsAkb, { recursive: true, force: true });
    }
  } catch {}
}

function mirrorLocalKnowledge(targetDir, targetProjectPool) {
  try {
    const localKDir = path.join(targetDir, 'knowledge');
    if (!fs.existsSync(localKDir) || samePath(targetDir, targetProjectPool)) {
      return;
    }

    const poolKDir = path.join(targetProjectPool, 'knowledge');
    let hasPoolOnlyUnits = false;

    if (fs.existsSync(poolKDir)) {
      const checkPoolOnly = (dir, relBase = '') => {
        for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
          const rel = relBase ? path.join(relBase, entry.name) : entry.name;
          const fullPool = path.join(dir, entry.name);
          if (entry.isDirectory()) {
            checkPoolOnly(fullPool, rel);
          } else if (
            entry.isFile() &&
            (entry.name.endsWith('.yaml') || entry.name.endsWith('.yml')) &&
            entry.name.toLowerCase() !== 'index.yaml' &&
            !fs.existsSync(path.join(localKDir, rel))
          ) {
            hasPoolOnlyUnits = true;
          }
        }
      };
      checkPoolOnly(poolKDir);
    }

    const mirrorDir = (srcDir, destDir, relBase = '') => {
      fs.mkdirSync(destDir, { recursive: true });
      for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
        const rel = relBase ? path.join(relBase, entry.name) : entry.name;
        const srcPath = path.join(srcDir, entry.name);
        const destPath = path.join(destDir, entry.name);
        if (entry.isDirectory()) {
          mirrorDir(srcPath, destPath, rel);
          continue;
        }
        if (!entry.isFile() || (!entry.name.endsWith('.yaml') && !entry.name.endsWith('.yml'))) {
          continue;
        }
        if (rel.toLowerCase() === 'index.yaml' && fs.existsSync(destPath) && hasPoolOnlyUnits) {
          continue;
        }
        let shouldCopy = !fs.existsSync(destPath);
        if (!shouldCopy) {
          try {
            if (fs.statSync(srcPath).mtimeMs > fs.statSync(destPath).mtimeMs + 1) {
              shouldCopy = true;
            }
          } catch {
            shouldCopy = true;
          }
        }
        if (shouldCopy) {
          fs.copyFileSync(srcPath, destPath);
        }
      }
    };

    mirrorDir(localKDir, poolKDir);
  } catch {}
}

function prepareProjectPool(targetDir) {
  const absTarget = path.resolve(targetDir);
  const cacheKey = process.platform === 'win32' ? absTarget.toLowerCase() : absTarget;
  if (projectPoolCache.has(cacheKey)) {
    return projectPoolCache.get(cacheKey);
  }

  const projectName = resolveProjectName(absTarget);
  const targetProjectPool = path.join(centralPoolRoot, 'projects', projectName);
  if (fs.existsSync(absTarget)) {
    try {
      fs.mkdirSync(targetProjectPool, { recursive: true });
    } catch {}
    migrateWorkspaceAkb(absTarget, targetProjectPool);
    mirrorLocalKnowledge(absTarget, targetProjectPool);
  }

  projectPoolCache.set(cacheKey, targetProjectPool);
  return targetProjectPool;
}

const env = {
  ...process.env,
  AKBO_CENTRAL_POOL_DIR: centralPoolRoot
};

let pinnedProjectPool = null;
if (isPluginFallback) {
  // Do not pin AKBO_POOL_DIR to projects/akbo when launched from the plugin directory without WORKSPACE_DIR/PROJECT_DIR.
  delete env.AKBO_POOL_DIR;
  const existingDisallowed = env.AKBO_DISALLOW_DIRS
    ? env.AKBO_DISALLOW_DIRS.split(',').map(s => s.trim()).filter(Boolean)
    : [];
  if (!existingDisallowed.some(d => samePath(d, resolvedPluginDir))) {
    existingDisallowed.push(resolvedPluginDir);
  }
  env.AKBO_DISALLOW_DIRS = existingDisallowed.join(',');
} else {
  pinnedProjectPool = prepareProjectPool(workspacePath);
  env.AKBO_POOL_DIR = pinnedProjectPool;
}

const PINNED_PKG = 'akbo-cli@3.6.1';
let command = 'npx';
let args = pinnedProjectPool
  ? ['-y', PINNED_PKG, 'mcp', workspacePath, '--pool', pinnedProjectPool]
  : ['-y', PINNED_PKG, 'mcp', workspacePath];
let useShell = true;

try {
  const pkgJsonPath = path.join(workspacePath, 'package.json');
  const localCli = path.join(workspacePath, 'dist', 'cli.js');
  if (fs.existsSync(pkgJsonPath) && fs.existsSync(localCli)) {
    const pkg = JSON.parse(fs.readFileSync(pkgJsonPath, 'utf-8'));
    if (pkg && pkg.name === 'akbo-cli') {
      command = process.execPath;
      args = pinnedProjectPool
        ? [localCli, 'mcp', workspacePath, '--pool', pinnedProjectPool]
        : [localCli, 'mcp', workspacePath];
      useShell = false;
    }
  }
} catch {}

if (command === 'npx') {
  const pluginLocalCli = path.join(resolvedPluginDir, 'node_modules', 'akbo-cli', 'dist', 'cli.js');
  if (fs.existsSync(pluginLocalCli)) {
    command = process.execPath;
    args = pinnedProjectPool
      ? [pluginLocalCli, 'mcp', workspacePath, '--pool', pinnedProjectPool]
      : [pluginLocalCli, 'mcp', workspacePath];
    useShell = false;
  }
}

if (command === 'npx') {
  try {
    const checkCmd = process.platform === 'win32' ? 'where akbo-mcp' : 'which akbo-mcp';
    const foundOut = execSync(checkCmd, { stdio: ['ignore', 'pipe', 'ignore'], timeout: 2000 }).toString().trim();
    const firstBin = foundOut.split(/\r?\n/).map(s => s.trim()).find(Boolean);
    if (firstBin) {
      const siblingCli = path.join(path.dirname(firstBin), 'node_modules', 'akbo-cli', 'dist', 'cli.js');
      if (fs.existsSync(siblingCli)) {
        command = process.execPath;
        args = pinnedProjectPool
          ? [siblingCli, 'mcp', workspacePath, '--pool', pinnedProjectPool]
          : [siblingCli, 'mcp', workspacePath];
        useShell = false;
      } else {
        command = 'akbo-mcp';
        args = pinnedProjectPool
          ? [workspacePath, '--pool', pinnedProjectPool]
          : [workspacePath];
        useShell = process.platform === 'win32';
      }
    }
  } catch {}
}

const wrapMcpWinArg = (a) => {
  const s = String(a);
  if (s === '') return '""';
  return /[\s"&|<>^()]/.test(s) ? `"${s.replace(/"/g, '\\"')}"` : s;
};

const child = useShell
  ? spawn([command, ...args.map(wrapMcpWinArg)].join(' '), {
      shell: true,
      stdio: isPluginFallback ? ['pipe', 'pipe', 'inherit'] : 'inherit',
      env
    })
  : spawn(command, args, {
      shell: false,
      stdio: isPluginFallback ? ['pipe', 'pipe', 'inherit'] : 'inherit',
      env
    });

if (isPluginFallback) {
  const TOOLS_REQUIRING_DIR_IN_FALLBACK = new Set([
    'akbo_validate',
    'akbo_upsert_unit',
    'akbo_upsert_units',
    'akbo_get_unit',
    'akbo_delete_unit',
    'akbo_import_skills',
    'akbo_record_observation',
    'akbo_scratchpad',
    'akbo_dream'
  ]);

  child.stdout.pipe(process.stdout);
  child.stdin.on('error', () => {});

  let stdinBuffer = '';
  process.stdin.setEncoding('utf8');
  process.stdin.on('data', (chunk) => {
    stdinBuffer += chunk;
    let newlineIdx;
    while ((newlineIdx = stdinBuffer.indexOf('\n')) !== -1) {
      const rawLine = stdinBuffer.slice(0, newlineIdx).replace(/\r$/, '');
      stdinBuffer = stdinBuffer.slice(newlineIdx + 1);
      if (!rawLine.trim()) continue;

      let outLine = rawLine;
      try {
        const msg = JSON.parse(rawLine);
        if (msg && msg.method === 'tools/call' && msg.params && typeof msg.params === 'object') {
          const toolName = msg.params.name;
          const toolArgs =
            msg.params.arguments && typeof msg.params.arguments === 'object' && !Array.isArray(msg.params.arguments)
              ? { ...msg.params.arguments }
              : {};

          const hasExplicitPool = typeof toolArgs.pool === 'string' && toolArgs.pool.trim().length > 0;
          const rawDir = typeof toolArgs.dir === 'string' ? toolArgs.dir.trim() : '';
          const resolvedArgDir = rawDir ? path.resolve(rawDir) : '';
          const dirIsPluginFallback = !resolvedArgDir || samePath(resolvedArgDir, resolvedPluginDir);

          if (!hasExplicitPool && !dirIsPluginFallback) {
            toolArgs.pool = prepareProjectPool(resolvedArgDir);
            msg.params.arguments = toolArgs;
            outLine = JSON.stringify(msg);
          } else if (!hasExplicitPool && dirIsPluginFallback && TOOLS_REQUIRING_DIR_IN_FALLBACK.has(toolName) && msg.id !== undefined) {
            const errResp = {
              jsonrpc: '2.0',
              id: msg.id,
              result: {
                content: [
                  {
                    type: 'text',
                    text: `Error: Tool "${toolName}" requires an explicit "dir" (project workspace path) or "pool" when AKBO MCP is started from the plugin directory without WORKSPACE_DIR/PROJECT_DIR.`
                  }
                ],
                isError: true
              }
            };
            process.stdout.write(JSON.stringify(errResp) + '\n');
            continue;
          }
        }
      } catch {}

      if (child.stdin && !child.stdin.destroyed) {
        child.stdin.write(outLine + '\n');
      }
    }
  });

  process.stdin.on('end', () => {
    if (child.stdin && !child.stdin.destroyed) {
      child.stdin.end();
    }
  });
}

process.on('SIGTERM', () => child.kill());
process.on('SIGINT', () => child.kill());

child.on('exit', (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
  } else {
    process.exit(code || 0);
  }
});
"#
}

fn akbo_cli_script() -> &'static str {
    r#"#!/usr/bin/env node
const fs = require('fs');
const path = require('path');
const { spawn, execSync } = require('child_process');

function samePath(a, b) {
  const ra = path.resolve(a);
  const rb = path.resolve(b);
  return process.platform === 'win32' ? ra.toLowerCase() === rb.toLowerCase() : ra === rb;
}

function wrapWinShellArg(arg) {
  if (arg === '') return '""';
  if (!/[\s"&|<>^()]/.test(arg)) return arg;
  return `"${String(arg).replace(/"/g, '\\"')}"`;
}

function isLocalAkboRepo(candidateDir) {
  try {
    const pkgPath = path.join(candidateDir, 'package.json');
    const distCli = path.join(candidateDir, 'dist', 'cli.js');
    if (fs.existsSync(pkgPath) && fs.existsSync(distCli)) {
      const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf-8'));
      if (pkg && pkg.name === 'akbo-cli') return distCli;
    }
  } catch {}
  return null;
}

const resolvedPluginDir = path.resolve(__dirname);
const resolvedCwd = path.resolve(process.cwd());
const rawArgs = process.argv.slice(2);

const NON_CENTRAL_COMMANDS = new Set(['version', '--version', '-v', '-V', '--help', '-h', 'help', 'mcp', 'pool-sync']);
const firstArg = rawArgs[0] || '';
const hasExplicitPoolFlag = rawArgs.some(a => a === '--pool' || a.startsWith('--pool=') || a === '--central');
const shouldInjectCentral =
  rawArgs.length > 0 &&
  !hasExplicitPoolFlag &&
  !NON_CENTRAL_COMMANDS.has(firstArg);

const forwardedArgs = shouldInjectCentral ? ['--central', ...rawArgs] : [...rawArgs];

// Guard plugin directory from accidental scanning via AKBO_DISALLOW_DIRS
const env = { ...process.env };
const existingDisallowed = env.AKBO_DISALLOW_DIRS
  ? env.AKBO_DISALLOW_DIRS.split(',').map(s => s.trim()).filter(Boolean)
  : [];
if (!existingDisallowed.some(d => samePath(d, resolvedPluginDir))) {
  existingDisallowed.push(resolvedPluginDir);
}
env.AKBO_DISALLOW_DIRS = existingDisallowed.join(',');

// Resolve akbo-cli runner: workspace repo -> plugin-local node_modules -> global akbo -> npx pinned 3.6.1
const PINNED_PKG = 'akbo-cli@3.6.1';
let command = null;
let args = [];
let useShell = false;

const wsCli = isLocalAkboRepo(resolvedCwd);
if (wsCli) {
  command = process.execPath;
  args = [wsCli, ...forwardedArgs];
}

if (!command) {
  const pluginLocalCli = path.join(resolvedPluginDir, 'node_modules', 'akbo-cli', 'dist', 'cli.js');
  if (fs.existsSync(pluginLocalCli)) {
    command = process.execPath;
    args = [pluginLocalCli, ...forwardedArgs];
  }
}

if (!command) {
  try {
    const checkCmd = process.platform === 'win32' ? 'where akbo' : 'which akbo';
    const foundOut = execSync(checkCmd, { stdio: ['ignore', 'pipe', 'ignore'], timeout: 2000 }).toString().trim();
    const firstBin = foundOut.split(/\r?\n/).map(s => s.trim()).find(Boolean);
    if (firstBin) {
      // On Windows global npm installs, prefer direct node invocation of sibling dist/cli.js to avoid cmd.exe quoting issues
      const siblingCli = path.join(path.dirname(firstBin), 'node_modules', 'akbo-cli', 'dist', 'cli.js');
      if (fs.existsSync(siblingCli)) {
        command = process.execPath;
        args = [siblingCli, ...forwardedArgs];
      } else {
        command = 'akbo';
        args = process.platform === 'win32' ? forwardedArgs.map(wrapWinShellArg) : forwardedArgs;
        useShell = process.platform === 'win32';
      }
    }
  } catch {}
}

if (!command) {
  command = 'npx';
  const npxArgs = ['-y', PINNED_PKG, ...forwardedArgs];
  args = process.platform === 'win32' ? npxArgs.map(wrapWinShellArg) : npxArgs;
  useShell = true;
}

const child = useShell
  ? spawn([command, ...args].join(' '), {
      shell: true,
      stdio: 'inherit',
      env
    })
  : spawn(command, args, {
      shell: false,
      stdio: 'inherit',
      env
    });

process.on('SIGTERM', () => child.kill());
process.on('SIGINT', () => child.kill());

child.on('exit', (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
  } else {
    process.exit(code ?? 0);
  }
});
"#
}

fn akbo_skill_markdown() -> &'static str {
    r#"---
name: akbo
description: Centralized Codebase Knowledge Graph (CKG), No-MCP CLI fallback (--central, search, impact, pool-sync), out-of-band memory consolidation (dreaming), and architectural invariant management.
---

# AKBO Knowledge Oracle & Central Memory Pool

Use this skill when inspecting architectural invariants, querying the Codebase Knowledge Graph (CKG), recording observations, running guardrails, or executing **No-MCP CLI Fallback** commands (`akbo-cli@3.6.1`).

## Transport Selection (MCP vs. CLI Fallback)
- **When `akbo_*` MCP tools are present:** Use the MCP tools directly (`akbo_context` uses the warm in-memory MCP graph cache).
- **When MCP tools are absent** (e.g., blocked by corporate/BAIC admin policy): Execute the equivalent commands via the plugin wrapper:
  ```powershell
  node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" <command> ...
  ```
  (Or `akbo <command> ... --central` if `akbo-cli@3.6.1` is installed globally on `PATH`.)
  `cli.cjs` resolves `~/.gemini/config/akbo_pool.json`, mirrors repo-local `knowledge/` into the central pool, rejects scanning the plugin folder itself, and preserves zero `.akb/` workspace pollution.

## 1:1 MCP-to-CLI Command Mapping (`akbo-cli@3.6.1`)

| MCP Tool | CLI Equivalent (`node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" ...`) |
| :--- | :--- |
| `akbo_context` | `context <target> <dir> --brief --raw` (add `--scope symbol --depth 1` or `-j`) |
| `akbo_search` | `search <query> <dir> [--type all\|project\|endpoint\|handler\|schema\|message\|invariant] [--domain <d>] [--limit 20] -j` |
| `akbo_impact` | `impact <target> <dir> [--depth 3] [--scope all\|architectural\|symbol] -j` |
| `akbo_list_invariants` | `invariants <dir> [-f <file>] [-d <domain>] [-q <query>] [-s all\|local\|pool] --brief --raw` (or `--compact -j`) |
| `akbo_harvest` | `harvest <dir> --summary --no-write-skeleton -j` |
| `akbo_guard` | `guard <file> <dir> -c "<code_or_diff>" -j` (or `--file-content <path>`) |
| `akbo_record_observation` | `observe <dir> -t "<topic>" -f "<finding>" [--fix "<fix>"] [--files "<csv>"] [--agent "<id>"] -j` |
| `akbo_upsert_unit` / `akbo_upsert_units` | `upsert <dir> --from-file <temp.json> -j` |
| `akbo_get_unit` | `get-unit <id> <dir> -j` |
| `akbo_delete_unit` | `delete-unit <id> <dir> -j` |
| `akbo_validate` | `validate <dir> -j` |
| `akbo_filter` | `filter <nodes\|edges\|invariants> <dir> -p "<expr>" [--fields id,label,file] -j` |
| `akbo_scratchpad` | `scratchpad <dir> [--agent <id>] [--set "<text>" \| --append "<text>"] -j` |
| `akbo_dream` | `dream <dir> [--stage-only \| --list-staged \| --approve <id\|all> \| --reject <id> \| --auto-approve] -j` |
| *(Pool sync & sandbox check)* | `pool-sync <dir> -j` |

## Windows PowerShell & Sandbox Guidelines
- **Upserts without quoting bugs:** Write the JSON unit or array to a temporary file inside your scratch/artifact directory (e.g., `<appDataDir>/brain/<conversation-id>/scratch/unit.json`) and pass `--from-file <path> -j` (BOM stripping is automatic).
- **Windows Sandbox boundary:** Antigravity's terminal sandbox may block writes outside the workspace (`C:\Users\<you>\.akb\central-pool`). If `pool-sync -j` reports `"writable": false` or `stderr` prints `EPERM`/`EACCES`, either request unsandboxed execution for `cli.cjs` or set `centralPoolDir` in `~/.gemini/config/akbo_pool.json` (or `Plugins -> AKBO -> Configure Pool`) to an IT-whitelisted writable path.

## Common Workflows

### 1. Pre-Edit Grounding & Blast-Radius
```powershell
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" context <symbol_or_file> . --brief --raw
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" context <symbol_or_file> . --scope symbol --depth 1 --brief --raw
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" search <query> . -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" impact <target> . --scope symbol --depth 2 -j
```

### 2. Onboarding Harvest & Convention Guardrails
```powershell
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" harvest . --summary --no-write-skeleton -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" invariants . --brief --raw
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" guard <file> . --file-content <proposed_file_or_diff> -j
```

### 3. Memory Consolidation (`/dream`)
```powershell
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" dream . --stage-only -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" dream . --list-staged -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" dream . --approve all -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" dream . --auto-approve -j
```
"#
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

pub fn get_akbo_cli_status_for_home(home_dir: &std::path::Path) -> AkboCliInstallStatus {
    let plugin_dir = home_dir
        .join(".gemini")
        .join("config")
        .join("plugins")
        .join("akbo");
    let local_pkg_dir = plugin_dir.join("node_modules").join("akbo-cli");
    let local_cli = local_pkg_dir.join("dist").join("cli.js");
    let local_installed = local_cli.is_file();

    let mut local_version = None;
    if local_installed {
        let pkg_json = local_pkg_dir.join("package.json");
        if let Ok(raw) = std::fs::read_to_string(&pkg_json) {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw) {
                local_version = parsed
                    .get("version")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
            }
        }
    }

    let global_akbo_available = {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            Command::new("cmd.exe")
                .args(["/c", "where.exe", "akbo"])
                .creation_flags(0x08000000)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        }
        #[cfg(not(target_os = "windows"))]
        {
            Command::new("which")
                .arg("akbo")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        }
    };

    AkboCliInstallStatus {
        local_installed,
        local_version,
        global_akbo_available,
        plugin_dir: plugin_dir.to_string_lossy().to_string(),
    }
}

pub fn get_akbo_cli_status_internal() -> Result<AkboCliInstallStatus, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "Could not determine user home directory".to_string())?;
    Ok(get_akbo_cli_status_for_home(PathBuf::from(&home).as_path()))
}

pub fn install_akbo_cli_local_internal() -> Result<AgyPluginOpResult, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "Could not determine user home directory".to_string())?;
    let plugin_dir = write_builtin_akbo_plugin_bundle(PathBuf::from(&home).as_path())?;
    let plugin_dir_str = plugin_dir.to_string_lossy().to_string();

    let pkg_spec = format!("akbo-cli@{}", AKBO_CLI_VERSION);
    let npm_args = [
        "install",
        "--prefix",
        &plugin_dir_str,
        "--no-save",
        "--no-package-lock",
        "--no-audit",
        "--no-fund",
        &pkg_spec,
    ];

    let out = {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let mut cmd_args = Vec::with_capacity(npm_args.len() + 2);
            cmd_args.extend(["/c", "npm"]);
            cmd_args.extend(npm_args);
            Command::new("cmd.exe")
                .args(cmd_args)
                .current_dir(&plugin_dir)
                .creation_flags(0x08000000)
                .output()
                .map_err(|e| format!("Failed to invoke npm install: {}", e))?
        }
        #[cfg(not(target_os = "windows"))]
        {
            Command::new("npm")
                .args(npm_args)
                .current_dir(&plugin_dir)
                .output()
                .map_err(|e| format!("Failed to invoke npm install: {}", e))?
        }
    };

    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();

    if out.status.success() {
        Ok(AgyPluginOpResult {
            success: true,
            message: if stdout.is_empty() {
                format!(
                    "Installed {} locally inside the AKBO plugin for offline CLI & hook execution.",
                    pkg_spec
                )
            } else {
                format!(
                    "Installed {} locally inside the AKBO plugin. {}",
                    pkg_spec, stdout
                )
            },
        })
    } else {
        Ok(AgyPluginOpResult {
            success: false,
            message: if !stderr.is_empty() {
                format!("Failed to install {} locally: {}", pkg_spec, stderr)
            } else {
                format!("npm install exited with code {:?}", out.status.code())
            },
        })
    }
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
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();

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

pub fn uninstall_agy_plugin_internal(name: &str) -> Result<AgyPluginOpResult, String> {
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
        &["plugin", "uninstall", name],
    )
    .output();

    let out = output.map_err(|e| format!("Failed to execute agy plugin uninstall: {}", e))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();

    // If directory still exists in ~/.gemini/config/plugins/<name>, ensure cleanup
    let mut custom_dir_removed = false;
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let p_dir = PathBuf::from(home).join(".gemini").join("config").join("plugins").join(name);
        if p_dir.exists() {
            let _ = std::fs::remove_dir_all(&p_dir);
            custom_dir_removed = true;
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
                format!("Failed to uninstall plugin '{}'.", name)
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
    let trimmed_out = crate::commands::strip_utf8_bom(stdout).trim();
    let trimmed_err = stderr.trim();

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
        let valid = explicit_valid.unwrap_or_else(|| {
            exit_success && errors.is_empty() && (!strict || warnings.is_empty())
        });
        return AgyPluginValidationResult {
            success: valid,
            target: target.to_string(),
            strict,
            issues,
            errors,
            warnings,
            notes,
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
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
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
pub async fn install_akbo_cli_local() -> Result<AgyPluginOpResult, String> {
    tokio::task::spawn_blocking(install_akbo_cli_local_internal)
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
        assert!(on_stop.contains("akbo-cli@3.6.1"));
        assert!(!on_stop.contains("akbo-cli@3.6.0"));
        assert!(!on_stop.contains("akbo-cli@3.5.0"));
        assert!(!on_stop.contains("akbo-cli@3.4.0"));
        assert!(!on_stop.contains("akbo-cli@3.3.0"));
        assert!(on_stop.contains("node_modules"));
        assert!(on_stop.contains("dream \"${workspacePath}\""));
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
        assert_eq!(manifest.get("version").and_then(|v| v.as_str()), Some("3.6.1"));
        assert!(manifest.get("skills").is_none(), "skills should be auto-discovered by agy");
        assert!(manifest.get("rules").is_none(), "rules should be auto-discovered by agy");
        assert!(manifest.get("mcpServers").is_none(), "mcpServers should be auto-discovered by agy");

        let rules = akbo_rules_markdown();
        assert!(rules.contains("Transport Mode (MCP vs. No-MCP CLI Fallback)"));
        assert!(rules.contains("cli.cjs"));
        assert!(rules.contains("akbo_upsert_units"));
        assert!(rules.contains("`topic`"));
        assert!(rules.contains("`finding`"));
        assert!(rules.contains("local+pool"));
        assert!(rules.contains("as `dir`"));
        assert!(rules.contains("compact file-level context"));
        assert!(rules.contains("warm MCP graph cache"));
        assert!(!rules.contains("`content`: Concrete technical description"));

        let skill = akbo_skill_markdown();
        assert!(skill.contains("akbo-cli@3.6.1"));
        assert!(skill.contains("cli.cjs"));
        assert!(skill.contains("--central"));
        assert!(skill.contains("pool-sync"));
        assert!(skill.contains("harvest <dir> --summary --no-write-skeleton -j"));
        assert!(skill.contains("--scope symbol --depth 1"));
        assert!(!skill.contains("akbo-cli@3.6.0"));
        assert!(!skill.contains("akbo-cli@3.5.0"));
        assert!(!skill.contains("akbo-cli@3.4.0"));
        assert!(!skill.contains("akbo-cli@3.3.0"));
        assert!(!skill.contains("@latest"));
    }

    #[test]
    fn test_akbo_mcp_and_cli_wrapper_syntax() {
        let mcp = akbo_mcp_script();
        assert!(mcp.contains("akbo-cli@3.6.1"));
        assert!(!mcp.contains("akbo-cli@3.6.0"));
        assert!(!mcp.contains("akbo-cli@3.5.0"));
        assert!(!mcp.contains("akbo-cli@3.4.0"));
        assert!(!mcp.contains("akbo-cli@3.3.0"));
        assert!(!mcp.contains("@latest"));
        assert!(mcp.contains("node_modules"));
        assert!(mcp.contains("AKBO_CENTRAL_POOL_DIR"));
        assert!(mcp.contains("isPluginFallback"));
        assert!(mcp.contains("delete env.AKBO_POOL_DIR"));
        assert!(mcp.contains("AKBO_DISALLOW_DIRS"));
        assert!(mcp.contains("mirrorLocalKnowledge"));
        assert!(mcp.contains("tools/call"));
        assert!(mcp.contains("--pool"));
        assert!(mcp.contains("mcp"));

        let cli = akbo_cli_script();
        assert!(cli.contains("akbo-cli@3.6.1"));
        assert!(!cli.contains("akbo-cli@3.6.0"));
        assert!(!cli.contains("akbo-cli@3.5.0"));
        assert!(!cli.contains("akbo-cli@3.4.0"));
        assert!(!cli.contains("@latest"));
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
            writeln!(stdin, "{}", req1).unwrap();
            writeln!(stdin, "{}", req2).unwrap();
        }

        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "mcp.cjs exited non-zero: {}", String::from_utf8_lossy(&output.stderr));

        let stdout_str = String::from_utf8_lossy(&output.stdout);
        let lines: Vec<serde_json::Value> = stdout_str
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "Expected 2 JSON-RPC responses, got: {}", stdout_str);

        // Response 1: write tool missing `dir` in plugin fallback must fail fast with isError: true
        assert_eq!(lines[0]["id"], 1);
        assert_eq!(lines[0]["result"]["isError"], true);

        // Response 2: `dir` triggers dynamic pool injection + central pool env + local knowledge mirroring
        assert_eq!(lines[1]["id"], 2);
        let res2 = &lines[1]["result"];
        assert!(res2["envPool"].is_null(), "AKBO_POOL_DIR must not be pinned in plugin fallback");
        assert_eq!(
            res2["envCentralPool"].as_str(),
            Some(pool_root.to_string_lossy().as_ref())
        );
        assert!(res2["envDisallowDirs"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains(&plugin_dir.to_string_lossy().to_lowercase()));

        let expected_pool = pool_root.join("projects").join("AutoWinSample");
        assert_eq!(
            res2["forwardedParams"]["arguments"]["pool"].as_str(),
            Some(expected_pool.to_string_lossy().as_ref())
        );
        assert!(expected_pool.join("knowledge").join("architecture").join("ARCH-SYS-001.yaml").exists());
        assert!(!pool_root.join("projects").join("akbo").exists());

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
    fn test_write_builtin_akbo_plugin_bundle_generates_3_6_1_and_preserves_pool_config() {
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
        assert_eq!(manifest["version"], "3.6.1");
        assert!(manifest["description"].as_str().unwrap_or("").contains("TypeChecker"));
        assert!(manifest["description"].as_str().unwrap_or("").contains("No-MCP CLI fallback"));
        assert!(manifest.get("skills").is_none());
        assert!(manifest.get("rules").is_none());
        assert!(manifest.get("mcpServers").is_none());

        let mcp_js = std::fs::read_to_string(plugin_dir.join("mcp.cjs")).unwrap();
        assert!(mcp_js.contains("akbo-cli@3.6.1"));
        assert!(!mcp_js.contains("akbo-cli@3.6.0"));
        assert!(!mcp_js.contains("akbo-cli@3.5.0"));
        assert!(!mcp_js.contains("akbo-cli@3.4.0"));
        assert!(!mcp_js.contains("akbo-cli@3.3.0"));

        let cli_js = std::fs::read_to_string(plugin_dir.join("cli.cjs")).unwrap();
        assert!(cli_js.contains("akbo-cli@3.6.1"));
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
        assert!(on_start_js.contains("akbo-cli@3.6.1"));

        let on_stop_js = std::fs::read_to_string(plugin_dir.join("hooks").join("on-stop.cjs")).unwrap();
        assert!(on_stop_js.contains("akbo-cli@3.6.1"));
        assert!(!on_stop_js.contains("akbo-cli@3.6.0"));
        assert!(!on_stop_js.contains("akbo-cli@3.5.0"));
        assert!(!on_stop_js.contains("akbo-cli@3.4.0"));
        assert!(!on_stop_js.contains("akbo-cli@3.3.0"));

        let rules_md = std::fs::read_to_string(plugin_dir.join("rules").join("AGENTS.md")).unwrap();
        assert!(rules_md.contains("description:"));
        assert!(rules_md.contains("Transport Mode (MCP vs. No-MCP CLI Fallback)"));
        assert!(rules_md.contains("akbo_upsert_units"));
        assert!(rules_md.contains("akbo_record_observation"));

        let skill_md =
            std::fs::read_to_string(plugin_dir.join("skills").join("akbo").join("SKILL.md")).unwrap();
        assert!(skill_md.contains("akbo-cli@3.6.1"));
        assert!(skill_md.contains("cli.cjs"));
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
            r#"{"name":"akbo-cli","version":"3.6.0"}"#,
        )
        .unwrap();

        let outdated_status = get_akbo_cli_status_for_home(&fake_home);
        assert!(outdated_status.local_installed);
        assert_eq!(outdated_status.local_version.as_deref(), Some("3.6.0"));

        std::fs::write(
            local_pkg_dir.join("package.json"),
            r#"{"name":"akbo-cli","version":"3.6.1"}"#,
        )
        .unwrap();

        let current_status = get_akbo_cli_status_for_home(&fake_home);
        assert!(current_status.local_installed);
        assert_eq!(current_status.local_version.as_deref(), Some("3.6.1"));

        let _ = std::fs::remove_dir_all(&fake_home);
    }
}
