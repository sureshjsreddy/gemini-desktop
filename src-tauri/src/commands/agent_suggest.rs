use crate::commands::headless_ai::{
    collect_akbo_harvest_digest, execute_single_turn_headless_prompt, extract_json_value_from_text,
    prepare_headless_run_config, DEFAULT_HEADLESS_TIMEOUT,
};
use crate::commands::setup::{classify_agy_test_error, parse_agy_probe_json_result};
use crate::commands::workspace::{
    has_unsafe_windows_path_segment, is_safe_agent_identifier,
    is_unsafe_windows_unc_or_device_path, validate_workspace_path,
};
use crate::commands::{
    strip_ansi_and_control_chars, truncate_utf8_with_ellipsis, AppState,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use tauri::State;

const ALLOWED_AGENT_TOOLS: &[&str] = &[
    "read_file",
    "edit_file",
    "write_file",
    "run_command",
    "manage_task",
    "search_web",
    "send_message",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedAgentDraft {
    pub name: String,
    pub description: String,
    pub rationale: String,
    pub recommended_scope: String,
    pub model: String,
    pub tools: Vec<String>,
    pub subagent: bool,
    pub main_agent: bool,
    pub command_execution_policy: Option<String>,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestWorkspaceAgentsResult {
    pub suggestions: Vec<SuggestedAgentDraft>,
    pub engine: String,
    pub model_used: String,
    pub akbo_source: String,
    pub digest_char_count: usize,
    pub digest_preview: String,
    pub existing_agents_count: usize,
    pub cache_file: Option<String>,
}

fn build_suggest_prompt(digest: &str, count: u8, existing_names: &[String]) -> String {
    let existing_line = if existing_names.is_empty() {
        "none".to_string()
    } else {
        existing_names.join(", ")
    };

    format!(
        "You are an Antigravity custom agent architect.\n\
         Task: Propose exactly {count} high-leverage, non-overlapping specialist custom agents tailored to this workspace.\n\n\
         Strict Rules:\n\
         1. Analyze ONLY the Workspace Digest below. Do NOT invoke tools, run commands, or read any files.\n\
         2. Do NOT duplicate existing agents ({existing_line}) or turn broad coding style rules into agents (focus on specialists that benefit from isolated context, restricted tools, or multi-step verification/tracing).\n\
         3. For `tools`, choose ONLY from: read_file, edit_file, write_file, run_command, manage_task, search_web, send_message.\n\
            - Read-only tracers/reviewers MUST NOT include edit_file or write_file.\n\
            - Always include send_message when subagent is true.\n\
         4. Keep each `name` lowercase kebab-case ([a-z0-9-], <= 40 chars).\n\
         5. Keep `description` <= 160 chars, `rationale` <= 140 chars referencing real stack/paths from the digest, and `body` concise (15-35 lines) pinning exact build/test commands or exclusions (e.g., bin/, obj/, packages/, target/, node_modules/) when relevant.\n\
         6. Set `recommendedScope` to \"workspace\" unless the specialist is clearly reusable across unrelated projects (\"global\").\n\
         7. Set `model` to one of: inherit, pro, flash, flash_lite.\n\
         8. Set `commandExecutionPolicy` to \"sandbox\" when run_command is granted, else null.\n\
         9. Output ONLY raw valid JSON (no markdown code fences and no surrounding prose) matching: {{\"suggestions\":[{{\"name\":\"...\",\"description\":\"...\",\"rationale\":\"...\",\"recommendedScope\":\"workspace\",\"model\":\"inherit\",\"tools\":[\"read_file\",\"send_message\"],\"subagent\":true,\"mainAgent\":false,\"commandExecutionPolicy\":null,\"body\":\"# System Prompt\\n...\"}}]}}.\n\n\
         Workspace Digest:\n{digest}",
        count = count,
        existing_line = existing_line,
        digest = digest
    )
}

fn sanitize_tool_list(raw_tools: Vec<String>, is_subagent: bool) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for t in raw_tools {
        let norm = t.trim().to_lowercase();
        if ALLOWED_AGENT_TOOLS.contains(&norm.as_str()) && seen.insert(norm.clone()) {
            clean.push(norm);
        }
    }
    if clean.is_empty() {
        clean.push("read_file".to_string());
        seen.insert("read_file".to_string());
    }
    if is_subagent && !seen.contains("send_message") {
        clean.push("send_message".to_string());
    }
    clean
}

fn normalize_agent_slug(raw: &str) -> String {
    let cleaned = strip_ansi_and_control_chars(raw).trim().to_lowercase();
    let mut slug = String::with_capacity(cleaned.len());
    let mut last_dash = false;
    for c in cleaned.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            slug.push(c);
            last_dash = false;
        } else if (c == '-' || c.is_whitespace() || c == '.' || c == '/')
            && !slug.is_empty()
            && !last_dash
        {
            slug.push('-');
            last_dash = true;
        }
    }
    while slug.ends_with('-') || slug.ends_with('_') {
        slug.pop();
    }
    if slug.len() > 64 {
        slug.truncate(64);
    }
    slug
}

pub(crate) fn parse_and_sanitize_suggestions(
    raw_stdout: &str,
    raw_stderr: &str,
    exit_success: bool,
    requested_count: usize,
    existing_names: &HashSet<String>,
) -> Result<Vec<SuggestedAgentDraft>, String> {
    let (probe_ok, probe_err) = parse_agy_probe_json_result(raw_stdout, raw_stderr, exit_success);
    if !probe_ok {
        let msg = probe_err.unwrap_or_else(|| "CLI agent suggestion failed".to_string());
        return Err(classify_agy_test_error(&msg));
    }

    let outer = extract_json_value_from_text(raw_stdout).ok_or_else(|| {
        let preview = truncate_utf8_with_ellipsis(raw_stdout.trim(), 220);
        format!("Model response did not contain valid JSON: {}", preview)
    })?;

    let has_nonempty_structured = outer
        .pointer("/structured_output/suggestions")
        .and_then(|v| v.as_array())
        .is_some_and(|a| !a.is_empty());
    let inner_val = if outer.get("suggestions").is_some() || outer.is_array() {
        outer
    } else if has_nonempty_structured {
        outer.get("structured_output").cloned().unwrap_or(outer)
    } else if let Some(resp_str) = outer
        .get("response")
        .and_then(|v| v.as_str())
        .or_else(|| outer.pointer("/result/response").and_then(|v| v.as_str()))
    {
        extract_json_value_from_text(resp_str).ok_or_else(|| {
            format!(
                "Agent suggestion response text was not valid JSON: {}",
                truncate_utf8_with_ellipsis(resp_str.trim(), 220)
            )
        })?
    } else if let Some(so) = outer.get("structured_output").cloned() {
        so
    } else {
        outer
    };

    let raw_items = if let Some(arr) = inner_val.get("suggestions").and_then(|v| v.as_array()) {
        arr
    } else if let Some(arr) = inner_val.as_array() {
        arr
    } else {
        return Err("JSON output did not contain a `suggestions` array.".to_string());
    };

    let mut drafts: Vec<SuggestedAgentDraft> = Vec::new();
    let mut seen_names: HashSet<String> = existing_names.clone();

    for item in raw_items {
        if drafts.len() >= requested_count {
            break;
        }
        let raw_name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let slug = normalize_agent_slug(raw_name);
        if !is_safe_agent_identifier(&slug) || !seen_names.insert(slug.clone()) {
            continue;
        }

        let description = strip_ansi_and_control_chars(
            item.get("description").and_then(|v| v.as_str()).unwrap_or(""),
        )
        .trim()
        .to_string();
        let body = strip_ansi_and_control_chars(
            item.get("body").and_then(|v| v.as_str()).unwrap_or(""),
        )
        .trim()
        .to_string();
        if description.is_empty() || body.is_empty() {
            continue;
        }

        let rationale = strip_ansi_and_control_chars(
            item.get("rationale")
                .and_then(|v| v.as_str())
                .unwrap_or("Tailored to workspace stack and architecture."),
        )
        .trim()
        .to_string();

        let recommended_scope = match item
            .get("recommendedScope")
            .or_else(|| item.get("recommended_scope"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_lowercase())
            .as_deref()
        {
            Some("global") => "global".to_string(),
            _ => "workspace".to_string(),
        };

        let model = match item
            .get("model")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_lowercase())
            .as_deref()
        {
            Some("pro") => "pro".to_string(),
            Some("flash") => "flash".to_string(),
            Some("flash_lite") => "flash_lite".to_string(),
            _ => "inherit".to_string(),
        };

        let subagent = item.get("subagent").and_then(|v| v.as_bool()).unwrap_or(true);
        let main_agent = item
            .get("mainAgent")
            .or_else(|| item.get("main_agent"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let raw_tools: Vec<String> = item
            .get("tools")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let tools = sanitize_tool_list(raw_tools, subagent);

        let has_run_cmd = tools.iter().any(|t| t == "run_command");
        let command_execution_policy = match item
            .get("commandExecutionPolicy")
            .or_else(|| item.get("command_execution_policy"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_lowercase())
            .as_deref()
        {
            Some("sandbox") => Some("sandbox".to_string()),
            _ if has_run_cmd => Some("sandbox".to_string()),
            _ => None,
        };

        drafts.push(SuggestedAgentDraft {
            name: slug,
            description: truncate_utf8_with_ellipsis(&description, 200),
            rationale: truncate_utf8_with_ellipsis(&rationale, 180),
            recommended_scope,
            model,
            tools,
            subagent,
            main_agent,
            command_execution_policy,
            body,
        });
    }

    if drafts.is_empty() {
        return Err("No valid, non-duplicate agent suggestions were returned.".to_string());
    }

    Ok(drafts)
}

#[tauri::command]
pub async fn suggest_workspace_agents(
    state: State<'_, AppState>,
    workspace_path: String,
    count: Option<u8>,
    focus_hint: Option<String>,
    model_tier: Option<String>,
    workspace_model: Option<String>,
) -> Result<SuggestWorkspaceAgentsResult, String> {
    let trimmed_ws = workspace_path.trim().to_string();
    if trimmed_ws.is_empty()
        || is_unsafe_windows_unc_or_device_path(&trimmed_ws)
        || has_unsafe_windows_path_segment(&trimmed_ws)
    {
        return Err("Invalid or unsafe workspace path.".to_string());
    }

    let validation = validate_workspace_path(trimmed_ws.clone())?;
    if !validation.is_valid || !validation.exists {
        return Err(validation
            .error_message
            .unwrap_or_else(|| "Workspace directory does not exist.".to_string()));
    }

    let requested_count = count.unwrap_or(3).clamp(1, 5);
    let headless_cfg = prepare_headless_run_config(
        &state.db,
        model_tier.as_deref(),
        workspace_model.as_deref(),
    )?;
    let job_assigner = state.supervisor.job_assigner();

    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&trimmed_ws);
        let home_dir = crate::commands::headless_ai::resolve_user_home_dir()?;

        let harvest = collect_akbo_harvest_digest(
            Some(job_assigner),
            &ws_path,
            &home_dir,
            focus_hint.as_deref(),
        )?;

        let existing_names: HashSet<String> = harvest
            .existing_personas
            .iter()
            .map(|p| p.name.trim().to_lowercase())
            .collect();
        let existing_list: Vec<String> = harvest
            .existing_personas
            .iter()
            .filter(|p| p.source != "agy")
            .take(20)
            .map(|p| p.name.clone())
            .collect();

        let digest_char_count = harvest.digest_text.chars().count();
        let prompt = build_suggest_prompt(&harvest.digest_text, requested_count, &existing_list);

        let output = execute_single_turn_headless_prompt(
            headless_cfg,
            Some(job_assigner),
            &ws_path,
            &prompt,
            DEFAULT_HEADLESS_TIMEOUT,
        )?;

        let suggestions = parse_and_sanitize_suggestions(
            &output.exec.stdout,
            &output.exec.stderr,
            output.exec.success,
            requested_count as usize,
            &existing_names,
        )?;

        Ok(SuggestWorkspaceAgentsResult {
            suggestions,
            engine: output.engine_id,
            model_used: output.model_used,
            akbo_source: harvest.akbo_source,
            digest_char_count,
            digest_preview: harvest.digest_text,
            existing_agents_count: existing_list.len(),
            cache_file: harvest.cache_file,
        })
    })
    .await
    .map_err(|e| format!("Failed to generate workspace agent suggestions: {}", e))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::headless_ai::{
        build_agy_headless_args, format_bounded_workspace_digest, resolve_akbo_runner_for_home,
        resolve_akbo_runner_in_roots, MAX_DIGEST_CHARS,
    };
    use crate::commands::workspace::AgyAgentPersona;

    #[test]
    fn test_resolve_akbo_runner_prefers_local_plugin_then_global_then_error() {
        let tmp = std::env::temp_dir().join(format!(
            "gemini_akbo_runner_{}",
            uuid::Uuid::new_v4()
        ));
        let plugin_dir = tmp.join(".gemini").join("config").join("plugins").join("akbo");
        let dist_dir = plugin_dir.join("node_modules").join("akbo-cli").join("dist");
        std::fs::create_dir_all(&dist_dir).unwrap();

        assert!(resolve_akbo_runner_for_home(&tmp, None).is_err());

        let fake_global = tmp.join("global").join("akbo.cmd");
        std::fs::create_dir_all(fake_global.parent().unwrap()).unwrap();
        std::fs::write(&fake_global, "@echo off").unwrap();
        let runner_global = resolve_akbo_runner_for_home(&tmp, Some(fake_global.clone())).unwrap();
        assert_eq!(runner_global.source_label(), "global_cli");

        let local_cli = dist_dir.join("cli.js");
        let cli_cjs = plugin_dir.join("cli.cjs");
        std::fs::write(&local_cli, "// cli").unwrap();
        std::fs::write(&cli_cjs, "// wrapper").unwrap();
        let runner_local = resolve_akbo_runner_for_home(&tmp, Some(fake_global.clone())).unwrap();
        assert_eq!(runner_local.source_label(), "local_plugin");

        // Standalone CLI in tools dir takes precedence cleanly with zero plugin files required
        let tools_root = tmp.join("tools");
        let standalone_dist = tools_root.join("akbo-cli").join("node_modules").join("akbo-cli").join("dist");
        std::fs::create_dir_all(&standalone_dist).unwrap();
        std::fs::write(standalone_dist.join("cli.js"), "// standalone").unwrap();
        let runner_standalone = resolve_akbo_runner_in_roots(&tmp, Some(&tools_root), Some(fake_global)).unwrap();
        assert_eq!(runner_standalone.source_label(), "standalone_cli");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_format_bounded_workspace_digest_caps_length_and_excludes_duplicates() {
        let harvest_summary = serde_json::json!({
            "topology": {
                "totalFiles": 120,
                "topLevelDirectories": ["src", "DataLayer", "WebApi"],
                "entryPoints": ["WebApi/Global.asax.cs"]
            },
            "manifests": [
                { "type": "dotnet", "path": "Erp.sln", "name": "Erp" }
            ],
            "schemas": [
                { "type": "edmx", "file": "DataLayer/ErpModel.edmx", "tablesOrModels": ["Orders", "Invoices"] }
            ],
            "sampleRoutes": [
                { "kind": "wcf", "file": "WebApi/OrderService.svc.cs", "signature": "SubmitOrder(OrderDto)" }
            ]
        });

        let cached_skeleton = serde_json::json!({
            "manifests": [
                {
                    "type": "dotnet",
                    "path": "DataLayer/DataLayer.csproj",
                    "contentSummary": {
                        "kind": "project",
                        "targetFramework": "v4.8",
                        "packageReferences": ["EntityFramework", "Newtonsoft.Json", "Unity"]
                    }
                }
            ]
        });

        let existing = vec![AgyAgentPersona {
            name: "existing-auditor".to_string(),
            description: Some("Already checks secrets".to_string()),
            source: "workspace".to_string(),
            scope: Some("workspace".to_string()),
            file_path: None,
            model: None,
            tools: vec![],
            subagent: Some(true),
            main_agent: Some(false),
            command_execution_policy: None,
            body: None,
            extra_frontmatter: None,
        }];

        let long_inv = "invariant line\n".repeat(400);
        let digest = format_bounded_workspace_digest(
            PathBuf::from("C:/repos/LegacyErp").as_path(),
            &harvest_summary,
            Some(&cached_skeleton),
            Some(&long_inv),
            &existing,
            Some("Focus on EF6 and C# 7.3 diff checks"),
        );

        assert!(digest.chars().count() <= MAX_DIGEST_CHARS);
        assert!(digest.contains("targetFramework") || digest.contains("tfm=v4.8"));
        assert!(digest.contains("EntityFramework"));
        assert!(digest.contains("Orders"));
        assert!(digest.contains("existing-auditor"));
        assert!(digest.contains("Focus on EF6"));
    }

    #[test]
    fn test_parse_and_sanitize_suggestions_filters_tools_duplicates_and_envelopes() {
        let mut existing = HashSet::new();
        existing.insert("existing-reviewer".to_string());

        let inner_json = serde_json::json!({
            "suggestions": [
                {
                    "name": "existing-reviewer",
                    "description": "Duplicate should be skipped",
                    "rationale": "dup",
                    "recommendedScope": "workspace",
                    "model": "inherit",
                    "tools": ["read_file"],
                    "subagent": true,
                    "mainAgent": false,
                    "body": "skip me"
                },
                {
                    "name": "Legacy .NET Diff Reviewer!",
                    "description": "Reviews C# 7.3 diffs for EF6 & SQL safety.",
                    "rationale": "Targets DataLayer.csproj (v4.8)",
                    "recommendedScope": "workspace",
                    "model": "pro",
                    "tools": ["read_file", "bogus_tool", "grep_search", "run_command"],
                    "subagent": true,
                    "mainAgent": false,
                    "body": "# System Prompt\nAudit C# 7.3 diffs cleanly."
                },
                {
                    "name": "bug-tracer",
                    "description": "Traces call chains read-only.",
                    "rationale": "Large WCF classes",
                    "recommendedScope": "global",
                    "model": "flash",
                    "tools": [],
                    "subagent": true,
                    "mainAgent": true,
                    "body": "# System Prompt\nTrace only."
                }
            ]
        });

        let outer_envelope = serde_json::json!({
            "status": "OK",
            "response": format!("```json\n{}\n```", inner_json.to_string())
        })
        .to_string();

        let drafts = parse_and_sanitize_suggestions(&outer_envelope, "", true, 3, &existing).unwrap();
        assert_eq!(drafts.len(), 2);
        assert_eq!(drafts[0].name, "legacy-net-diff-reviewer");
        assert_eq!(drafts[0].tools, vec!["read_file", "run_command", "send_message"]);
        assert_eq!(drafts[0].command_execution_policy.as_deref(), Some("sandbox"));
        assert_eq!(drafts[0].recommended_scope, "workspace");

        assert_eq!(drafts[1].name, "bug-tracer");
        assert_eq!(drafts[1].tools, vec!["read_file", "send_message"]);
        assert_eq!(drafts[1].recommended_scope, "global");
    }

    #[test]
    fn test_build_agy_suggest_args_never_passes_auto_model() {
        let args = build_agy_headless_args("hello", "auto", 40);
        assert!(!args.iter().any(|a| a == "--model"));
        assert!(!args.iter().any(|a| a == "--json-schema"));
        assert!(args.windows(2).any(|w| w == ["--output-format", "json"]));
    }

    #[test]
    fn test_parse_handles_concatenated_fenced_and_structured_output_envelopes() {
        let existing = HashSet::new();
        let noisy_response = "Here are suggestions:\n```json\n{\"note\":\"ignore\"}\n```\n{\"suggestions\":[{\"name\":\"rust-auditor\",\"description\":\"Audits Rust backend code.\",\"rationale\":\"Tauri IPC crate\",\"recommendedScope\":\"workspace\",\"model\":\"inherit\",\"tools\":[\"read_file\",\"send_message\"],\"subagent\":true,\"mainAgent\":false,\"body\":\"# System Prompt\\nAudit src-tauri.\"}]}\nTrailing prose.";
        let env1 = serde_json::json!({
            "status": "SUCCESS",
            "response": noisy_response,
            "structured_output": { "suggestions": [] }
        })
        .to_string();
        let parsed1 = parse_and_sanitize_suggestions(&env1, "", true, 3, &existing).unwrap();
        assert_eq!(parsed1.len(), 1);
        assert_eq!(parsed1[0].name, "rust-auditor");

        let env2 = serde_json::json!({
            "status": "SUCCESS",
            "response": "Done! Generated one specialist.",
            "structured_output": {
                "suggestions": [{
                    "name": "svelte-reviewer",
                    "description": "Checks Svelte 5 runes.",
                    "rationale": "Frontend uses runes",
                    "recommendedScope": "workspace",
                    "model": "flash",
                    "tools": ["read_file", "run_command"],
                    "subagent": true,
                    "mainAgent": false,
                    "body": "# System Prompt\nRun npm run check."
                }]
            }
        })
        .to_string();
        let parsed2 = parse_and_sanitize_suggestions(&env2, "", true, 3, &existing).unwrap();
        assert_eq!(parsed2.len(), 1);
        assert_eq!(parsed2[0].name, "svelte-reviewer");
    }
}
