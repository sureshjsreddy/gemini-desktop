use crate::commands::setup::{
    apply_agy_auth_envs, classify_agy_test_error, parse_agy_probe_json_result,
    read_auth_config_from_db,
};
use crate::commands::workspace::{
    collect_local_agent_personas, probe_directory_signals, validate_workspace_path, AgyAgentPersona,
};
use crate::commands::{
    strip_ansi_and_control_chars, strip_utf8_bom, truncate_utf8_with_ellipsis,
};
use crate::database::DbManager;
use crate::process_manager::{JobAssigner, ProcessSupervisor};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const MAX_DIGEST_CHARS: usize = 3500;
pub const AKBO_HARVEST_TIMEOUT: Duration = Duration::from_secs(20);
pub const AKBO_INVARIANTS_TIMEOUT: Duration = Duration::from_secs(8);
pub const DEFAULT_HEADLESS_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, Clone)]
pub enum AkboRunner {
    StandaloneToolsNode {
        node_bin: PathBuf,
        script_path: PathBuf,
    },
    LocalPluginNode {
        node_bin: PathBuf,
        script_path: PathBuf,
        inject_central: bool,
    },
    GlobalCli {
        binary: PathBuf,
        extra_prefix: Vec<String>,
        inject_central: bool,
    },
}

impl AkboRunner {
    pub fn source_label(&self) -> &'static str {
        match self {
            AkboRunner::StandaloneToolsNode { .. } => "standalone_cli",
            AkboRunner::LocalPluginNode { .. } => "local_plugin",
            AkboRunner::GlobalCli { .. } => "global_cli",
        }
    }

    pub fn build_command(&self, subcommand_args: &[&str], work_dir: &Path) -> Command {
        let mut args: Vec<String> = Vec::new();
        let binary: &Path = match self {
            AkboRunner::StandaloneToolsNode {
                node_bin,
                script_path,
            } => {
                args.push(script_path.to_string_lossy().to_string());
                args.push("--central".to_string());
                node_bin.as_path()
            }
            AkboRunner::LocalPluginNode {
                node_bin,
                script_path,
                inject_central,
            } => {
                args.push(script_path.to_string_lossy().to_string());
                if *inject_central {
                    args.push("--central".to_string());
                }
                node_bin.as_path()
            }
            AkboRunner::GlobalCli {
                binary,
                extra_prefix,
                inject_central,
            } => {
                args.extend(extra_prefix.iter().cloned());
                if *inject_central {
                    args.push("--central".to_string());
                }
                binary.as_path()
            }
        };
        for a in subcommand_args {
            args.push((*a).to_string());
        }
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut cmd = ProcessSupervisor::build_cli_command(binary, &arg_refs);
        cmd.current_dir(work_dir);
        cmd.env("CI", "true");
        cmd.env("AKBO_CENTRAL", "1");
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
        cmd
    }
}

pub fn resolve_node_binary() -> PathBuf {
    crate::process_manager::find_binary_by_name("node").unwrap_or_else(|| PathBuf::from("node"))
}

pub fn find_global_akbo_binary() -> Option<PathBuf> {
    crate::process_manager::find_binary_by_name("akbo")
}

pub fn resolve_akbo_runner_in_roots(
    home_dir: &Path,
    standalone_tools_root: Option<&Path>,
    global_akbo_bin: Option<PathBuf>,
) -> Result<AkboRunner, String> {
    if let Some(tools_root) = standalone_tools_root {
        let standalone_cli_js = tools_root
            .join("akbo-cli")
            .join("node_modules")
            .join("akbo-cli")
            .join("dist")
            .join("cli.js");
        if standalone_cli_js.is_file() {
            return Ok(AkboRunner::StandaloneToolsNode {
                node_bin: resolve_node_binary(),
                script_path: standalone_cli_js,
            });
        }
    }

    let plugin_dir = home_dir
        .join(".gemini")
        .join("config")
        .join("plugins")
        .join("akbo");
    let local_cli_js = plugin_dir
        .join("node_modules")
        .join("akbo-cli")
        .join("dist")
        .join("cli.js");
    let cli_cjs = plugin_dir.join("cli.cjs");

    if local_cli_js.is_file() {
        let node_bin = resolve_node_binary();
        if cli_cjs.is_file() {
            return Ok(AkboRunner::LocalPluginNode {
                node_bin,
                script_path: cli_cjs,
                inject_central: false,
            });
        }
        return Ok(AkboRunner::LocalPluginNode {
            node_bin,
            script_path: local_cli_js,
            inject_central: true,
        });
    }

    if let Some(bin_path) = global_akbo_bin {
        if let Some(parent) = bin_path.parent() {
            let sibling_cli = parent
                .join("node_modules")
                .join("akbo-cli")
                .join("dist")
                .join("cli.js");
            if sibling_cli.is_file() {
                return Ok(AkboRunner::GlobalCli {
                    binary: resolve_node_binary(),
                    extra_prefix: vec![sibling_cli.to_string_lossy().to_string()],
                    inject_central: true,
                });
            }
        }
        return Ok(AkboRunner::GlobalCli {
            binary: bin_path,
            extra_prefix: Vec::new(),
            inject_central: true,
        });
    }

    Err(
        "akbo-cli is not installed locally or on PATH. Install standalone akbo-cli in CLI Setup -> Power Tools to enable 0-token workspace analysis."
            .to_string(),
    )
}

#[cfg(test)]
pub fn resolve_akbo_runner_for_home(
    home_dir: &Path,
    global_akbo_bin: Option<PathBuf>,
) -> Result<AkboRunner, String> {
    resolve_akbo_runner_in_roots(home_dir, None, global_akbo_bin)
}

pub fn resolve_user_home_dir() -> Result<PathBuf, String> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map(PathBuf::from)
        .map_err(|_| "Could not determine user home directory.".to_string())
}

pub fn resolve_akbo_runner() -> Result<AkboRunner, String> {
    let home = resolve_user_home_dir()?;
    let standalone_root = crate::commands::power_tools::local_tools_root_dir();
    resolve_akbo_runner_in_roots(&home, Some(&standalone_root), find_global_akbo_binary())
}

pub struct ProcessExecResult {
    pub success: bool,
    pub status_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

pub fn run_command_supervised(
    supervisor: Option<JobAssigner>,
    mut cmd: Command,
    stdin_payload: Option<&str>,
    timeout: Duration,
    label: &str,
) -> Result<ProcessExecResult, String> {
    if stdin_payload.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn {}: {}", label, e))?;

    if let Some(sup) = supervisor {
        sup.assign_child(&child);
    }

    if let Some(payload) = stdin_payload {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(payload.as_bytes());
            let _ = stdin.flush();
            drop(stdin);
        }
    }

    let stdout_handle = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).to_string()
        })
    });
    let stderr_handle = child.stderr.take().map(|mut err| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).to_string()
        })
    });

    let start = Instant::now();
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    ProcessSupervisor::terminate_child(child);
                    if let Some(h) = stdout_handle {
                        let _ = h.join();
                    }
                    if let Some(h) = stderr_handle {
                        let _ = h.join();
                    }
                    return Err(format!("{} timed out after {}s.", label, timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(e) => {
                ProcessSupervisor::terminate_child(child);
                break Err(format!("Failed while waiting for {}: {}", label, e));
            }
        }
    }?;

    let stdout = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    Ok(ProcessExecResult {
        success: exit_status.success(),
        status_code: exit_status.code(),
        stdout,
        stderr,
    })
}

pub fn collect_fenced_blocks(text: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(open_idx) = rest.find("```") {
        let after_open = &rest[open_idx + 3..];
        let body_start = match after_open.find('\n') {
            Some(nl) => &after_open[nl + 1..],
            None => after_open,
        };
        if let Some(close_idx) = body_start.find("```") {
            let block = body_start[..close_idx].trim();
            if !block.is_empty() {
                blocks.push(block);
            }
            rest = &body_start[close_idx + 3..];
        } else {
            let block = body_start.trim();
            if !block.is_empty() {
                blocks.push(block);
            }
            break;
        }
    }
    blocks
}

fn score_extracted_json_candidate(val: &Value) -> u8 {
    if let Some(arr) = val.get("suggestions").and_then(|v| v.as_array()) {
        return if arr.is_empty() { 3 } else { 4 };
    }
    if let Some(arr) = val.as_array() {
        let has_agent_obj = arr
            .iter()
            .any(|item| item.get("name").is_some() && item.get("body").is_some());
        if has_agent_obj {
            return 3;
        }
        return if arr.is_empty() { 1 } else { 2 };
    }
    if val.is_object() {
        1
    } else {
        0
    }
}

fn consider_json_candidate(best: &mut Option<(u8, Value)>, val: Value) -> u8 {
    let score = score_extracted_json_candidate(&val);
    if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
        *best = Some((score, val));
    }
    best.as_ref().map(|(s, _)| *s).unwrap_or(0)
}

pub fn extract_json_value_from_text(raw: &str) -> Option<Value> {
    let cleaned = strip_ansi_and_control_chars(strip_utf8_bom(raw));
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Some(v);
    }

    let mut best: Option<(u8, Value)> = None;

    for block in collect_fenced_blocks(trimmed) {
        if let Ok(v) = serde_json::from_str::<Value>(block) {
            consider_json_candidate(&mut best, v);
        }
    }

    let mut scanned = 0usize;
    let mut parsed_until = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        if idx < parsed_until || (ch != '{' && ch != '[') {
            continue;
        }
        scanned += 1;
        if scanned > 64 {
            break;
        }
        let slice = &trimmed[idx..];
        let mut stream = serde_json::Deserializer::from_str(slice).into_iter::<Value>();
        if let Some(Ok(val)) = stream.next() {
            let consumed = stream.byte_offset();
            if consumed > 0 {
                parsed_until = idx + consumed;
            }
            if consider_json_candidate(&mut best, val) >= 4 {
                break;
            }
        }
    }

    best.map(|(_, v)| v)
}

fn push_string_list(val: Option<&Value>, limit: usize) -> Vec<String> {
    val.and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(str::trim))
                .filter(|s| !s.is_empty())
                .take(limit)
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn format_manifest_detail_line(manifest: &Value) -> Option<String> {
    let m_type = manifest.get("type").and_then(|v| v.as_str()).unwrap_or("unknown");
    let m_path = manifest.get("path").and_then(|v| v.as_str()).unwrap_or("");
    let summary = manifest.get("contentSummary");

    let mut parts: Vec<String> = Vec::new();
    if let Some(cs) = summary {
        if let Some(name) = cs.get("name").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
            parts.push(format!("name={}", name.trim()));
        }
        if let Some(kind) = cs.get("kind").and_then(|v| v.as_str()) {
            parts.push(format!("kind={}", kind));
        }
        if let Some(tf) = cs.get("targetFramework").and_then(|v| v.as_str()) {
            parts.push(format!("tfm={}", tf));
        }
        if let Some(proj_count) = cs.get("projectCount").and_then(|v| v.as_u64()) {
            parts.push(format!("projects={}", proj_count));
        }
        if let Some(pkgs) = cs.get("packageReferences").and_then(|v| v.as_array()) {
            let top: Vec<&str> = pkgs.iter().filter_map(|x| x.as_str()).take(10).collect();
            if !top.is_empty() {
                parts.push(format!("refs=[{}]", top.join(", ")));
            }
        }
        if let Some(pkgs) = cs.get("packages").and_then(|v| v.as_array()) {
            let top: Vec<&str> = pkgs.iter().filter_map(|x| x.as_str()).take(10).collect();
            if !top.is_empty() {
                parts.push(format!("pkgs=[{}]", top.join(", ")));
            }
        }
        if let Some(deps) = cs.get("dependencies").and_then(|v| v.as_array()) {
            let top: Vec<&str> = deps.iter().filter_map(|x| x.as_str()).take(10).collect();
            if !top.is_empty() {
                parts.push(format!("deps=[{}]", top.join(", ")));
            }
        }
        if let Some(scripts) = cs.get("scripts").and_then(|v| v.as_object()) {
            let script_pairs: Vec<String> = scripts
                .iter()
                .take(8)
                .filter_map(|(k, v)| {
                    v.as_str()
                        .map(|s| format!("{}: {}", k, truncate_utf8_with_ellipsis(s, 40)))
                })
                .collect();
            if !script_pairs.is_empty() {
                parts.push(format!("scripts={{{}}}", script_pairs.join("; ")));
            }
        }
    } else if let Some(name) = manifest
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        parts.push(format!("name={}", name.trim()));
    }

    if m_path.is_empty() && parts.is_empty() {
        return None;
    }
    Some(if parts.is_empty() {
        format!("- [{}] {}", m_type, m_path)
    } else {
        format!("- [{}] {} ({})", m_type, m_path, parts.join(", "))
    })
}

pub fn format_bounded_workspace_digest(
    ws_path: &Path,
    harvest_summary: &Value,
    cached_skeleton: Option<&Value>,
    invariants_raw: Option<&str>,
    existing_personas: &[AgyAgentPersona],
    focus_hint: Option<&str>,
) -> String {
    let mut sections: Vec<String> = Vec::new();
    let ws_name = ws_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace");
    sections.push(format!("Workspace: {}", ws_name));

    if let Some(focus) = focus_hint.map(str::trim).filter(|s| !s.is_empty()) {
        sections.push(format!(
            "User Focus: {}",
            truncate_utf8_with_ellipsis(focus, 240)
        ));
    }

    if let Some(topo) = harvest_summary.get("topology") {
        let total_files = topo.get("totalFiles").and_then(|v| v.as_u64()).unwrap_or(0);
        let top_dirs = push_string_list(topo.get("topLevelDirectories"), 18);
        let entry_points = push_string_list(topo.get("entryPoints"), 10);
        let mut topo_lines = vec![format!("Files: {}", total_files)];
        if !top_dirs.is_empty() {
            topo_lines.push(format!("Top Dirs: {}", top_dirs.join(", ")));
        }
        if !entry_points.is_empty() {
            topo_lines.push(format!("Entry Points: {}", entry_points.join(", ")));
        }
        if let Some(key_dirs) = topo.get("keyDirectories").and_then(|v| v.as_object()) {
            let dir_samples: Vec<String> = key_dirs
                .iter()
                .take(8)
                .filter_map(|(k, v)| {
                    let items = push_string_list(Some(v), 5);
                    if items.is_empty() {
                        None
                    } else {
                        Some(format!("{}: [{}]", k, items.join(", ")))
                    }
                })
                .collect();
            if !dir_samples.is_empty() {
                topo_lines.push(format!("Sample Subpaths: {}", dir_samples.join(" | ")));
            }
        }
        sections.push(format!("## Topology\n{}", topo_lines.join("\n")));
    }

    let rich_manifests = cached_skeleton
        .and_then(|s| s.get("manifests"))
        .and_then(|v| v.as_array());
    let summary_manifests = harvest_summary.get("manifests").and_then(|v| v.as_array());
    if let Some(m_arr) = rich_manifests.or(summary_manifests) {
        let lines: Vec<String> = m_arr
            .iter()
            .take(10)
            .filter_map(format_manifest_detail_line)
            .collect();
        if !lines.is_empty() {
            sections.push(format!("## Manifests & Tooling\n{}", lines.join("\n")));
        }
    }

    if let Some(workflows) = cached_skeleton
        .and_then(|s| s.pointer("/scriptsAndWorkflows/githubWorkflows"))
        .and_then(|v| v.as_array())
    {
        let wf: Vec<&str> = workflows.iter().filter_map(|w| w.as_str()).take(6).collect();
        if !wf.is_empty() {
            sections.push(format!("## CI Workflows\n{}", wf.join(", ")));
        }
    }

    if let Some(schemas) = harvest_summary.get("schemas").and_then(|v| v.as_array()) {
        let lines: Vec<String> = schemas
            .iter()
            .take(8)
            .filter_map(|s| {
                let s_type = s.get("type").and_then(|v| v.as_str()).unwrap_or("schema");
                let file = s.get("file").and_then(|v| v.as_str()).unwrap_or("");
                let models = push_string_list(s.get("tablesOrModels"), 8);
                if file.is_empty() && models.is_empty() {
                    None
                } else if models.is_empty() {
                    Some(format!("- [{}] {}", s_type, file))
                } else {
                    Some(format!("- [{}] {} ({})", s_type, file, models.join(", ")))
                }
            })
            .collect();
        if !lines.is_empty() {
            sections.push(format!("## Schemas / Data Layer\n{}", lines.join("\n")));
        }
    }

    if let Some(routes) = harvest_summary.get("sampleRoutes").and_then(|v| v.as_array()) {
        let lines: Vec<String> = routes
            .iter()
            .take(10)
            .filter_map(|r| {
                let kind = r.get("kind").and_then(|v| v.as_str()).unwrap_or("route");
                let file = r.get("file").and_then(|v| v.as_str()).unwrap_or("");
                let sig = r.get("signature").and_then(|v| v.as_str()).unwrap_or("");
                if sig.is_empty() && file.is_empty() {
                    None
                } else {
                    Some(format!(
                        "- [{}] {}: {}",
                        kind,
                        file,
                        truncate_utf8_with_ellipsis(sig, 90)
                    ))
                }
            })
            .collect();
        if !lines.is_empty() {
            sections.push(format!("## Sample Routes / RPCs\n{}", lines.join("\n")));
        }
    }

    if let Some(inv) = invariants_raw
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "[]")
    {
        sections.push(format!(
            "## Existing Invariants\n{}",
            truncate_utf8_with_ellipsis(inv, 550)
        ));
    }

    let custom_existing: Vec<String> = existing_personas
        .iter()
        .filter(|p| p.source != "agy")
        .take(20)
        .map(|p| {
            let desc = p
                .description
                .as_deref()
                .map(|d| truncate_utf8_with_ellipsis(d.trim(), 80))
                .unwrap_or_default();
            if desc.is_empty() {
                format!("- {} ({})", p.name, p.scope.as_deref().unwrap_or("local"))
            } else {
                format!("- {} ({}): {}", p.name, p.scope.as_deref().unwrap_or("local"), desc)
            }
        })
        .collect();
    if !custom_existing.is_empty() {
        sections.push(format!(
            "## Existing Custom Agents (Do Not Duplicate)\n{}",
            custom_existing.join("\n")
        ));
    }

    let joined = sections.join("\n\n");
    truncate_utf8_with_ellipsis(&joined, MAX_DIGEST_CHARS)
}

pub struct HarvestDigestData {
    pub digest_text: String,
    pub akbo_source: String,
    pub cache_file: Option<String>,
    pub existing_personas: Vec<AgyAgentPersona>,
}

/// Runs `akbo harvest --summary --no-write-skeleton -j` + optional `invariants` and formats a bounded digest.
pub fn collect_akbo_harvest_digest(
    job_assigner: Option<JobAssigner>,
    ws_path: &Path,
    home_dir: &Path,
    focus_hint: Option<&str>,
) -> Result<HarvestDigestData, String> {
    let standalone_root = crate::commands::power_tools::local_tools_root_dir();
    collect_akbo_harvest_digest_in_roots(
        job_assigner,
        ws_path,
        home_dir,
        Some(&standalone_root),
        find_global_akbo_binary(),
        focus_hint,
    )
}

/// Runs `akbo harvest --summary --no-write-skeleton -j` + optional `invariants` using explicit roots.
pub fn collect_akbo_harvest_digest_in_roots(
    job_assigner: Option<JobAssigner>,
    ws_path: &Path,
    home_dir: &Path,
    standalone_tools_root: Option<&Path>,
    global_akbo_bin: Option<PathBuf>,
    focus_hint: Option<&str>,
) -> Result<HarvestDigestData, String> {
    let runner = resolve_akbo_runner_in_roots(home_dir, standalone_tools_root, global_akbo_bin)?;
    let akbo_source = runner.source_label().to_string();

    let ws_arg = ws_path.to_string_lossy().to_string();
    let harvest_cmd = runner.build_command(
        &["harvest", &ws_arg, "--summary", "--no-write-skeleton", "-j"],
        ws_path,
    );
    let harvest_exec = run_command_supervised(
        job_assigner,
        harvest_cmd,
        None,
        AKBO_HARVEST_TIMEOUT,
        "akbo harvest",
    )?;

    if !harvest_exec.success && harvest_exec.stdout.trim().is_empty() {
        let err_detail = strip_ansi_and_control_chars(&harvest_exec.stderr)
            .trim()
            .to_string();
        return Err(format!(
            "akbo harvest failed (exit {:?}): {}",
            harvest_exec.status_code, err_detail
        ));
    }

    let harvest_json = extract_json_value_from_text(&harvest_exec.stdout).ok_or_else(|| {
        format!(
            "Failed to parse JSON from akbo harvest: {}",
            truncate_utf8_with_ellipsis(harvest_exec.stdout.trim(), 200)
        )
    })?;

    let cache_file = harvest_json
        .get("cacheFile")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let cached_skeleton: Option<Value> = cache_file
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str::<Value>(strip_utf8_bom(&raw)).ok())
        .and_then(|parsed| parsed.get("skeleton").cloned());

    let inv_cmd = runner.build_command(&["invariants", &ws_arg, "--brief", "--raw"], ws_path);
    let invariants_raw = run_command_supervised(
        job_assigner,
        inv_cmd,
        None,
        AKBO_INVARIANTS_TIMEOUT,
        "akbo invariants",
    )
    .ok()
    .filter(|r| r.success)
    .map(|r| strip_ansi_and_control_chars(&r.stdout));

    let existing_personas = collect_local_agent_personas(Some(ws_path), Some(home_dir));
    let digest_text = format_bounded_workspace_digest(
        ws_path,
        &harvest_json,
        cached_skeleton.as_ref(),
        invariants_raw.as_deref(),
        &existing_personas,
        focus_hint,
    );

    Ok(HarvestDigestData {
        digest_text,
        akbo_source,
        cache_file,
        existing_personas,
    })
}

/// Lightweight 0-token fallback digest when `akbo-cli` is not installed.
pub fn build_lightweight_workspace_digest(ws_path: &Path, focus_hint: Option<&str>) -> String {
    let validation = validate_workspace_path(ws_path.to_string_lossy().to_string())
        .unwrap_or_else(|_| crate::commands::workspace::WorkspacePathValidation {
            is_valid: ws_path.is_dir(),
            exists: ws_path.is_dir(),
            error_message: None,
        });
    let ws_name = ws_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace")
        .to_string();
    let probe = probe_directory_signals(ws_path, validation, ws_name.clone());

    let mut lines = vec![
        format!("Workspace: {}", ws_name),
        format!(
            "Detected Stack: {}",
            if probe.detected_stack.is_empty() {
                "General".to_string()
            } else {
                probe.detected_stack.join(", ")
            }
        ),
        format!("Has Git: {}", probe.has_git),
    ];
    if let Some(focus) = focus_hint.map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(format!("Focus: {}", truncate_utf8_with_ellipsis(focus, 240)));
    }

    if let Ok(entries) = std::fs::read_dir(ws_path) {
        let mut names: Vec<String> = entries
            .flatten()
            .take(50)
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| {
                !matches!(
                    n.to_lowercase().as_str(),
                    ".git" | "node_modules" | "target" | "bin" | "obj" | "packages" | ".venv" | "dist" | "build"
                )
            })
            .collect();
        names.sort();
        if !names.is_empty() {
            lines.push(format!("Top Entries: {}", names.into_iter().take(25).collect::<Vec<_>>().join(", ")));
        }
    }

    for manifest in ["package.json", "Cargo.toml", "pyproject.toml", "go.mod"] {
        let p = ws_path.join(manifest);
        if p.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&p) {
                lines.push(format!(
                    "## {}\n{}",
                    manifest,
                    truncate_utf8_with_ellipsis(raw.trim(), 450)
                ));
            }
        }
    }

    truncate_utf8_with_ellipsis(&lines.join("\n"), MAX_DIGEST_CHARS)
}

pub struct HeadlessRunConfig {
    pub engine_id: String,
    pub cli_bin: PathBuf,
    pub auth_cfg: crate::commands::setup::GeminiAuthConfig,
    pub db_engine_envs: Vec<(String, String)>,
    pub model_used: String,
}

pub fn prepare_headless_run_config(
    db: &DbManager,
    model_tier: Option<&str>,
    workspace_model: Option<&str>,
) -> Result<HeadlessRunConfig, String> {
    let active_engine = db
        .get_setting("active_cli_engine")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "gemini".to_string());
    let adapter = crate::engines::get_adapter(&active_engine);
    let engine_id = adapter.id().to_string();
    let engine_desc = adapter.static_descriptor();

    let cli_bin = adapter.find_executable().ok_or_else(|| {
        format!(
            "{} executable not found. Configure or install it before running AI helpers.",
            engine_desc.short_name
        )
    })?;

    let auth_cfg = read_auth_config_from_db(db)?;
    let mut db_engine_envs: Vec<(String, String)> = Vec::new();
    adapter.append_db_engine_envs(db, &mut db_engine_envs);

    let tier = model_tier.unwrap_or("fast").trim().to_lowercase();
    let model_used = if tier == "workspace" {
        workspace_model
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|ws_m| adapter.sanitize_model(ws_m))
            .filter(|m| !m.eq_ignore_ascii_case("auto") && !m.eq_ignore_ascii_case("orchestrator"))
            .unwrap_or_else(|| {
                if engine_id == "agy" {
                    "gemini-4-hydrogen-low".to_string()
                } else {
                    "gemini-3.8-flash".to_string()
                }
            })
    } else if engine_id == "agy" {
        "gemini-4-hydrogen-low".to_string()
    } else {
        "gemini-3.8-flash".to_string()
    };

    Ok(HeadlessRunConfig {
        engine_id,
        cli_bin,
        auth_cfg,
        db_engine_envs,
        model_used,
    })
}

pub fn build_agy_headless_args(prompt: &str, model: &str, timeout_secs: u64) -> Vec<String> {
    let mut args = vec!["-p".to_string(), prompt.to_string()];
    if !model.trim().is_empty() && !model.eq_ignore_ascii_case("auto") {
        args.push("--model".to_string());
        args.push(model.trim().to_string());
    }
    args.push("--disable-slash-commands".to_string());
    args.push("--print-timeout".to_string());
    args.push(format!("{}s", timeout_secs));
    args.push("--output-format".to_string());
    args.push("json".to_string());
    args
}

pub fn build_gemini_headless_command(bin: &Path, model: Option<&str>) -> Command {
    let bin_str = bin.to_string_lossy().to_lowercase();
    let is_batch = bin_str.ends_with(".cmd") || bin_str.ends_with(".bat");

    #[cfg(target_os = "windows")]
    let direct_js = if is_batch {
        bin.parent().and_then(|p| {
            let js = p
                .join("node_modules")
                .join("@google")
                .join("gemini-cli")
                .join("bundle")
                .join("gemini.js");
            if js.is_file() {
                Some(js)
            } else {
                None
            }
        })
    } else {
        None
    };
    #[cfg(not(target_os = "windows"))]
    let direct_js: Option<PathBuf> = None;

    let short_directive = "Follow the instructions and context provided via stdin.";
    let mut args = vec![
        "--skip-trust".to_string(),
        "-p".to_string(),
        short_directive.to_string(),
    ];
    if let Some(m) = model
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"))
    {
        args.push("--model".to_string());
        args.push(m.to_string());
    }
    args.push("--output-format".to_string());
    args.push("json".to_string());

    if let Some(js_path) = direct_js {
        let mut cmd = Command::new(resolve_node_binary());
        cmd.arg(js_path);
        cmd.args(&args);
        crate::process_manager::hide_window(&mut cmd);
        cmd
    } else {
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        ProcessSupervisor::build_cli_command(bin, &arg_refs)
    }
}

fn is_model_unavailable_error(stderr: &str, stdout: &str) -> bool {
    let combined = format!("{}\n{}", stderr, stdout).to_lowercase();
    combined.contains("not_found")
        || (combined.contains("model") && combined.contains("not found"))
        || combined.contains("not available on your plan")
}

pub struct HeadlessExecutionOutput {
    pub exec: ProcessExecResult,
    pub engine_id: String,
    pub model_used: String,
}

/// Runs a bounded single-turn headless prompt against the active CLI engine (`agy` or `gemini`),
/// with Win32 Job Object supervision, DB auth/engine env injection, and automatic `"auto"` fallback.
pub fn execute_single_turn_headless_prompt(
    cfg: HeadlessRunConfig,
    job_assigner: Option<JobAssigner>,
    ws_path: &Path,
    prompt: &str,
    timeout: Duration,
) -> Result<HeadlessExecutionOutput, String> {
    let adapter = crate::engines::get_adapter(&cfg.engine_id);
    adapter.prepare_workspace_trust(ws_path);
    let ws_dotenv_envs = ProcessSupervisor::collect_workspace_dotenv_envs(ws_path);

    let configure_cmd = |cmd: &mut Command| {
        cmd.current_dir(ws_path);
        if !ws_dotenv_envs.is_empty() {
            cmd.envs(&ws_dotenv_envs);
        }
        apply_agy_auth_envs(cmd, &cfg.auth_cfg);
        for (k, v) in &cfg.db_engine_envs {
            cmd.env(k, v);
        }
        cmd.env("CI", "true");
        cmd.env("PAGER", "cat");
        cmd.env("GIT_PAGER", "cat");
        cmd.env("GIT_TERMINAL_PROMPT", "0");
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
    };

    let mut model_used = cfg.model_used.clone();
    let print_secs = timeout.as_secs().saturating_sub(5).max(15);

    let exec = if cfg.engine_id == "agy" {
        let args = build_agy_headless_args(prompt, &model_used, print_secs);
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut cmd = ProcessSupervisor::build_cli_command(&cfg.cli_bin, &arg_refs);
        cmd.stdin(Stdio::null());
        configure_cmd(&mut cmd);

        let first = run_command_supervised(job_assigner, cmd, None, timeout, "agy headless")?;
        if is_model_unavailable_error(&first.stderr, &first.stdout)
            && !model_used.eq_ignore_ascii_case("auto")
        {
            model_used = "auto".to_string();
            let fb_args = build_agy_headless_args(prompt, &model_used, print_secs);
            let fb_refs: Vec<&str> = fb_args.iter().map(String::as_str).collect();
            let mut fb_cmd = ProcessSupervisor::build_cli_command(&cfg.cli_bin, &fb_refs);
            fb_cmd.stdin(Stdio::null());
            configure_cmd(&mut fb_cmd);
            run_command_supervised(job_assigner, fb_cmd, None, timeout, "agy headless")?
        } else {
            first
        }
    } else {
        let mut cmd = build_gemini_headless_command(&cfg.cli_bin, Some(&model_used));
        configure_cmd(&mut cmd);
        let first =
            run_command_supervised(job_assigner, cmd, Some(prompt), timeout, "gemini headless")?;
        if !first.success
            && is_model_unavailable_error(&first.stderr, &first.stdout)
            && !model_used.eq_ignore_ascii_case("auto")
        {
            model_used = "auto".to_string();
            let mut fb_cmd = build_gemini_headless_command(&cfg.cli_bin, None);
            configure_cmd(&mut fb_cmd);
            run_command_supervised(job_assigner, fb_cmd, Some(prompt), timeout, "gemini headless")?
        } else {
            first
        }
    };

    Ok(HeadlessExecutionOutput {
        exec,
        engine_id: cfg.engine_id,
        model_used,
    })
}

/// Unwraps plain text/markdown output from either `agy --output-format json` or `gemini --output-format json`.
pub fn unwrap_headless_response_text(exec: &ProcessExecResult) -> Result<String, String> {
    let (probe_ok, probe_err) =
        parse_agy_probe_json_result(&exec.stdout, &exec.stderr, exec.success);
    if !probe_ok {
        let msg = probe_err.unwrap_or_else(|| "Headless AI command failed".to_string());
        return Err(classify_agy_test_error(&msg));
    }

    if let Some(outer) = extract_json_value_from_text(&exec.stdout) {
        if let Some(resp) = outer
            .get("response")
            .and_then(|v| v.as_str())
            .or_else(|| outer.pointer("/result/response").and_then(|v| v.as_str()))
        {
            return Ok(strip_ansi_and_control_chars(resp).trim().to_string());
        }
    }

    let cleaned = strip_ansi_and_control_chars(&exec.stdout).trim().to_string();
    if cleaned.is_empty() {
        return Err("AI returned an empty response.".to_string());
    }
    Ok(cleaned)
}

/// Truncate `input` cleanly at a UTF-8 scalar character boundary and append `notice`.
pub fn truncate_with_notice(input: &str, max_chars: usize, notice: &str) -> String {
    if max_chars == 0 {
        return notice.to_string();
    }
    if let Some((byte_idx, _)) = input.char_indices().nth(max_chars) {
        let mut out = String::with_capacity(byte_idx + notice.len());
        out.push_str(&input[..byte_idx]);
        out.push_str(notice);
        out
    } else {
        input.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_json_value_from_text_handles_fences_and_noise() {
        let noisy = "Some preamble...\n```json\n{\"response\":\"hello\"}\n```\ntrailing notes";
        let extracted = extract_json_value_from_text(noisy).unwrap();
        assert_eq!(extracted["response"], "hello");

        let bare = r#"Here is JSON: {"ok": true, "items": [1, 2]}"#;
        let extracted2 = extract_json_value_from_text(bare).unwrap();
        assert_eq!(extracted2["ok"], true);
        assert_eq!(extracted2["items"][1], 2);

        let wrapped_results = "Warning: notice\n{\"results\":[{\"id\":\"CVE-1\"}]}";
        let extracted3 = extract_json_value_from_text(wrapped_results).unwrap();
        assert_eq!(extracted3["results"][0]["id"], "CVE-1");
    }

    #[test]
    fn test_unwrap_headless_response_text_handles_envelope_and_errors() {
        let ok_exec = ProcessExecResult {
            success: true,
            status_code: Some(0),
            stdout: r#"{"response":"  # Review\n- Looks clean.  "}"#.to_string(),
            stderr: String::new(),
        };
        let msg = unwrap_headless_response_text(&ok_exec).unwrap();
        assert_eq!(msg, "# Review\n- Looks clean.");

        let empty_exec = ProcessExecResult {
            success: true,
            status_code: Some(0),
            stdout: "   \n  ".to_string(),
            stderr: String::new(),
        };
        assert!(unwrap_headless_response_text(&empty_exec).is_err());
    }

    #[test]
    fn test_build_lightweight_workspace_digest_stays_bounded() {
        let tmp = std::env::temp_dir().join(format!("gemini_digest_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(tmp.join("src")).unwrap();
        std::fs::write(tmp.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
        std::fs::write(tmp.join("src").join("main.rs"), "fn main() {}").unwrap();

        let digest = build_lightweight_workspace_digest(&tmp, Some("focus on tests"));
        assert!(digest.contains("Cargo.toml"));
        assert!(digest.contains("focus on tests"));
        assert!(digest.len() <= MAX_DIGEST_CHARS + 200);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_truncate_with_notice_respects_utf8_boundaries() {
        let sample = "hello 🚀 world";
        let truncated = truncate_with_notice(sample, 7, "\n... [truncated]");
        assert_eq!(truncated, "hello 🚀\n... [truncated]");
        assert_eq!(truncate_with_notice(sample, 8, "\n... [truncated]"), "hello 🚀 \n... [truncated]");
        assert_eq!(truncate_with_notice("short", 10, "\n... [truncated]"), "short");
        assert_eq!(truncate_with_notice("short", 0, "[cut]"), "[cut]");
    }

    #[test]
    fn test_collect_akbo_harvest_digest_in_roots_uses_standalone_cli_without_plugin() {
        let tmp = std::env::temp_dir().join(format!(
            "gemini_standalone_harvest_{}",
            uuid::Uuid::new_v4()
        ));
        let home_dir = tmp.join("home");
        let tools_root = tmp.join("tools");
        let ws_dir = tmp.join("workspace");
        let cli_dir = tools_root
            .join("akbo-cli")
            .join("node_modules")
            .join("akbo-cli")
            .join("dist");
        std::fs::create_dir_all(&home_dir).unwrap();
        std::fs::create_dir_all(&cli_dir).unwrap();
        std::fs::create_dir_all(&ws_dir).unwrap();

        let mock_cli = cli_dir.join("cli.js");
        std::fs::write(
            &mock_cli,
            r#"const args = process.argv.slice(2);
if (args[0] !== '--central') {
  console.error('missing --central flag');
  process.exit(2);
}
const cmd = args[1];
if (cmd === 'harvest') {
  console.log(JSON.stringify({
    topology: { totalFiles: 7, topLevelDirectories: ['src'], entryPoints: ['src/main.rs'] },
    manifests: [{ type: 'rust', path: 'Cargo.toml', name: 'demo' }]
  }));
} else if (cmd === 'invariants') {
  console.log('- [ARCH-1] Keep modules clean');
} else {
  process.exit(1);
}
"#,
        )
        .unwrap();

        let digest = collect_akbo_harvest_digest_in_roots(
            None,
            &ws_dir,
            &home_dir,
            Some(&tools_root),
            None,
            Some("focus on rust"),
        )
        .expect("standalone akbo-cli should run without plugin or global PATH");

        assert_eq!(digest.akbo_source, "standalone_cli");
        assert!(digest.digest_text.contains("Cargo.toml"));
        assert!(digest.digest_text.contains("ARCH-1"));
        assert!(digest.digest_text.contains("focus on rust"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
