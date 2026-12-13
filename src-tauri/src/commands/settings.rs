use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::State;
use crate::AppState;

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ChatCompressionConfig {
    pub enabled: bool,
    pub context_percentage_threshold: f64,
}

impl Default for ChatCompressionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            context_percentage_threshold: 0.75,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileFilteringConfig {
    pub respect_git_ignore: bool,
    pub respect_gemini_ignore: bool,
}

impl Default for FileFilteringConfig {
    fn default() -> Self {
        Self {
            respect_git_ignore: true,
            respect_gemini_ignore: true,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SessionRetentionConfig {
    pub enabled: bool,
    pub max_age: String,
    pub max_count: Option<u64>,
}

impl Default for SessionRetentionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_age: "30d".to_string(),
            max_count: Some(50),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GlobalCliSettings {
    pub file_path: String,
    pub chat_compression: ChatCompressionConfig,
    pub max_session_turns: i64,
    #[serde(default)]
    pub request_timeout_ms: Option<u64>,
    pub file_filtering: FileFilteringConfig,
    pub session_retention: SessionRetentionConfig,
    pub raw_json: String,
    #[serde(default)]
    pub agy_agent_mode: Option<String>,
    #[serde(default)]
    pub show_thinking: Option<bool>,
    #[serde(default)]
    pub orchestrator: Option<serde_json::Value>,
    #[serde(default)]
    pub agy_auto_compact_override: Option<String>,
    #[serde(default)]
    pub agy_disable_embedded_ripgrep: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SaveGlobalCliSettingsPayload {
    pub chat_compression: Option<ChatCompressionConfig>,
    pub max_session_turns: Option<i64>,
    #[serde(default)]
    pub request_timeout_ms: Option<i64>,
    pub file_filtering: Option<FileFilteringConfig>,
    pub session_retention: Option<SessionRetentionConfig>,
    pub raw_json: Option<String>,
    #[serde(default)]
    pub agy_agent_mode: Option<String>,
    #[serde(default)]
    pub show_thinking: Option<bool>,
    #[serde(default)]
    pub orchestrator: Option<serde_json::Value>,
    #[serde(default)]
    pub agy_auto_compact_override: Option<String>,
    #[serde(default)]
    pub agy_disable_embedded_ripgrep: Option<bool>,
}

pub fn get_global_settings_path(engine: Option<&str>) -> Result<PathBuf, String> {
    crate::engines::get_adapter(engine.unwrap_or("gemini")).resolve_settings_path()
}

#[tauri::command]
pub async fn get_global_cli_settings(
    state: State<'_, AppState>,
) -> Result<GlobalCliSettings, String> {
    let engine = state.db.get_setting("active_cli_engine").ok().flatten().unwrap_or_else(|| "gemini".to_string());
    let file_path = get_global_settings_path(Some(&engine))?;
    let path_str = file_path.to_string_lossy().to_string();

    let agy_auto_compact_override = state
        .db
        .get_setting("agy_auto_compact_override")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty());
    let agy_disable_embedded_ripgrep = state
        .db
        .get_setting("agy_disable_embedded_ripgrep")
        .ok()
        .flatten()
        .map(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"));

    if !tokio::fs::try_exists(&file_path).await.unwrap_or(false) {
        let default_raw = crate::engines::get_adapter(&engine)
            .default_global_settings_json()
            .to_string();
        return Ok(GlobalCliSettings {
            file_path: path_str,
            chat_compression: ChatCompressionConfig::default(),
            max_session_turns: -1,
            request_timeout_ms: None,
            file_filtering: FileFilteringConfig::default(),
            session_retention: SessionRetentionConfig::default(),
            raw_json: default_raw,
            agy_agent_mode: if engine == "agy" { Some("auto".to_string()) } else { None },
            show_thinking: if engine == "agy" { Some(true) } else { None },
            orchestrator: None,
            agy_auto_compact_override,
            agy_disable_embedded_ripgrep,
        });
    }

    let path_str_clone = path_str.clone();
    let content = tokio::task::spawn_blocking(move || {
        std::fs::read_to_string(&file_path)
            .map_err(|e| format!("Failed to read settings file {}: {}", path_str_clone, e))
    })
    .await
    .map_err(|e| format!("Settings read task failed: {}", e))??;

    let parsed: serde_json::Value = serde_json::from_str(crate::commands::strip_utf8_bom(&content))
        .unwrap_or_else(|_| serde_json::json!({}));

    // Extract chatCompression
    let compression_val = parsed.pointer("/model/chatCompression");
    let chat_compression = ChatCompressionConfig {
        enabled: compression_val
            .and_then(|v| v.get("enabled"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        context_percentage_threshold: compression_val
            .and_then(|v| v.get("contextPercentageThreshold"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.75),
    };

    // Extract maxSessionTurns
    let max_session_turns = parsed.pointer("/model/maxSessionTurns")
        .and_then(|v| v.as_i64())
        .unwrap_or(-1);

    // Extract model.requestTimeoutMs (overrides CLI 60s headers timeout / scales 300s bodyTimeout)
    let request_timeout_ms = extract_request_timeout_ms(&parsed);

    // Extract fileFiltering
    let filtering_val = parsed.pointer("/context/fileFiltering");
    let file_filtering = FileFilteringConfig {
        respect_git_ignore: filtering_val
            .and_then(|v| v.get("respectGitIgnore"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        respect_gemini_ignore: filtering_val
            .and_then(|v| v.get("respectGeminiIgnore"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
    };

    // Extract sessionRetention
    let retention_val = parsed.pointer("/general/sessionRetention");
    let session_retention = SessionRetentionConfig {
        enabled: retention_val
            .and_then(|v| v.get("enabled"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        max_age: retention_val
            .and_then(|v| v.get("maxAge"))
            .and_then(|v| v.as_str())
            .unwrap_or("30d")
            .to_string(),
        max_count: retention_val
            .and_then(|v| v.get("maxCount"))
            .and_then(|v| v.as_u64()),
    };

    let agy_agent_mode = parsed
        .get("agentMode")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let show_thinking = parsed.get("showThinking").and_then(|v| v.as_bool());
    let orchestrator = parsed.get("orchestrator").cloned();

    Ok(GlobalCliSettings {
        file_path: path_str,
        chat_compression,
        max_session_turns,
        request_timeout_ms,
        file_filtering,
        session_retention,
        raw_json: content,
        agy_agent_mode,
        show_thinking,
        orchestrator,
        agy_auto_compact_override,
        agy_disable_embedded_ripgrep,
    })
}

/// Extracts optional `model.requestTimeoutMs` from parsed CLI settings JSON, ignoring zero/invalid values.
pub fn extract_request_timeout_ms(parsed: &serde_json::Value) -> Option<u64> {
    parsed
        .pointer("/model/requestTimeoutMs")
        .and_then(|v| v.as_u64())
        .filter(|&ms| ms > 0)
}

/// Applies Gemini CLI structured fields (`chatCompression`, `maxSessionTurns`, `requestTimeoutMs`,
/// `fileFiltering`, `sessionRetention`) onto a parsed `settings.json` object.
/// Passing `request_timeout_ms: Some(n)` with `n <= 0` clears `model.requestTimeoutMs` back to CLI default.
pub fn apply_gemini_structured_settings(
    target_json: &mut serde_json::Value,
    payload: &SaveGlobalCliSettingsPayload,
) {
    if let Some(ref comp) = payload.chat_compression {
        ensure_object(target_json, "model");
        if let Some(model_obj) = target_json.get_mut("model").and_then(|v| v.as_object_mut()) {
            model_obj.insert("chatCompression".to_string(), serde_json::json!({
                "enabled": comp.enabled,
                "contextPercentageThreshold": comp.context_percentage_threshold
            }));
        }
    }

    if let Some(turns) = payload.max_session_turns {
        ensure_object(target_json, "model");
        if let Some(model_obj) = target_json.get_mut("model").and_then(|v| v.as_object_mut()) {
            model_obj.insert("maxSessionTurns".to_string(), serde_json::json!(turns));
        }
    }

    if let Some(timeout_ms) = payload.request_timeout_ms {
        if timeout_ms > 0 {
            ensure_object(target_json, "model");
            if let Some(model_obj) = target_json.get_mut("model").and_then(|v| v.as_object_mut()) {
                model_obj.insert("requestTimeoutMs".to_string(), serde_json::json!(timeout_ms as u64));
            }
        } else if let Some(model_obj) = target_json.get_mut("model").and_then(|v| v.as_object_mut()) {
            model_obj.remove("requestTimeoutMs");
        }
    }

    if let Some(ref filt) = payload.file_filtering {
        ensure_object(target_json, "context");
        if let Some(ctx_obj) = target_json.get_mut("context").and_then(|v| v.as_object_mut()) {
            ctx_obj.insert("fileFiltering".to_string(), serde_json::json!({
                "respectGitIgnore": filt.respect_git_ignore,
                "respectGeminiIgnore": filt.respect_gemini_ignore
            }));
        }
    }

    if let Some(ref ret) = payload.session_retention {
        ensure_object(target_json, "general");
        if let Some(gen_obj) = target_json.get_mut("general").and_then(|v| v.as_object_mut()) {
            let mut ret_val = serde_json::json!({
                "enabled": ret.enabled,
                "maxAge": ret.max_age
            });
            if let Some(count) = ret.max_count {
                if let Some(m) = ret_val.as_object_mut() {
                    m.insert("maxCount".to_string(), serde_json::json!(count));
                }
            }
            gen_obj.insert("sessionRetention".to_string(), ret_val);
        }
    }
}

#[tauri::command]
pub async fn save_global_cli_settings(
    state: State<'_, AppState>,
    payload: SaveGlobalCliSettingsPayload,
) -> Result<GlobalCliSettings, String> {
    let engine = state.db.get_setting("active_cli_engine").ok().flatten().unwrap_or_else(|| "gemini".to_string());
    let file_path = get_global_settings_path(Some(&engine))?;
    let path_str = file_path.to_string_lossy().to_string();

    if let Some(parent) = file_path.parent() {
        if !parent.exists() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create settings parent directory: {}", e))?;
        }
    }

    let mut target_json: serde_json::Value = if let Some(ref raw) = payload.raw_json {
        let trimmed = crate::commands::strip_utf8_bom(raw).trim();
        if !trimmed.is_empty() {
            serde_json::from_str(trimmed)
                .map_err(|e| format!("Invalid JSON syntax in raw settings: {}", e))?
        } else {
            read_or_create_base_json(&file_path)?
        }
    } else {
        read_or_create_base_json(&file_path)?
    };

    if !target_json.is_object() {
        target_json = serde_json::json!({});
    }

    // Apply structured updates if raw_json wasn't explicitly overriding
    apply_gemini_structured_settings(&mut target_json, &payload);

    if engine == "agy" {
        if let Some(mode) = payload.agy_agent_mode {
            let trimmed = mode.trim();
            if !trimmed.is_empty() {
                if let Some(obj) = target_json.as_object_mut() {
                    obj.insert("agentMode".to_string(), serde_json::Value::String(trimmed.to_string()));
                }
            }
        }
        if let Some(show) = payload.show_thinking {
            if let Some(obj) = target_json.as_object_mut() {
                obj.insert("showThinking".to_string(), serde_json::Value::Bool(show));
            }
        }
        if let Some(orch) = payload.orchestrator {
            if let Some(obj) = target_json.as_object_mut() {
                if orch.is_null() {
                    obj.remove("orchestrator");
                } else {
                    obj.insert("orchestrator".to_string(), orch);
                }
            }
        }
    }

    if let Some(compact_override) = payload.agy_auto_compact_override {
        let _ = state.db.set_setting("agy_auto_compact_override", compact_override.trim());
    }
    if let Some(disable_rg) = payload.agy_disable_embedded_ripgrep {
        let _ = state.db.set_setting(
            "agy_disable_embedded_ripgrep",
            if disable_rg { "true" } else { "false" },
        );
    }

    let formatted = serde_json::to_string_pretty(&target_json)
        .map_err(|e| format!("Failed to format settings JSON: {}", e))?;

    std::fs::write(&file_path, &formatted)
        .map_err(|e| format!("Failed to write settings file {}: {}", path_str, e))?;

    get_global_cli_settings(state).await
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CliEnginesStatus {
    pub active_engine: String,
    pub gemini_installed: bool,
    pub gemini_path: Option<String>,
    pub agy_installed: bool,
    pub agy_path: Option<String>,
}

#[tauri::command]
pub async fn get_active_cli_engine(state: State<'_, AppState>) -> Result<String, String> {
    let engine = state.db.get_setting("active_cli_engine")
        .map_err(|e| e.to_string())?
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "gemini".to_string());
    Ok(engine)
}

#[tauri::command]
pub async fn set_active_cli_engine(
    state: State<'_, AppState>,
    engine: String,
) -> Result<String, String> {
    let normalized = crate::engines::normalize_engine_id(&engine);

    state.db.set_setting("active_cli_engine", normalized)
        .map_err(|e| e.to_string())?;

    // Terminate any currently running CLI process and reset ACP state so subsequent turns launch the newly active engine
    let mut ws_guard = state.active_process_workspace.lock().await;
    let mut child_guard = state.active_child.lock().await;
    if let Some(old_child) = child_guard.take() {
        crate::process_manager::ProcessSupervisor::terminate_child(old_child);
    }
    *ws_guard = None;
    state.acp_session.clear_sessions();
    crate::process_manager::invalidate_cli_path_cache();

    Ok(normalized.to_string())
}

#[tauri::command]
pub async fn get_engines_catalog() -> Result<Vec<crate::engines::EngineDescriptor>, String> {
    tokio::task::spawn_blocking(|| crate::engines::build_engines_catalog(true, false))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_cli_engines_status(state: State<'_, AppState>) -> Result<CliEnginesStatus, String> {
    let active = state.db.get_setting("active_cli_engine")
        .map_err(|e| e.to_string())?
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "gemini".to_string());

    let gemini_exe = crate::process_manager::find_gemini_executable();
    let agy_exe = crate::process_manager::find_agy_executable();

    Ok(CliEnginesStatus {
        active_engine: active,
        gemini_installed: gemini_exe.is_some(),
        gemini_path: gemini_exe.map(|p| p.to_string_lossy().to_string()),
        agy_installed: agy_exe.is_some(),
        agy_path: agy_exe.map(|p| p.to_string_lossy().to_string()),
    })
}

fn read_or_create_base_json(path: &std::path::Path) -> Result<serde_json::Value, String> {
    if path.exists() {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read existing settings: {}", e))?;
        serde_json::from_str(crate::commands::strip_utf8_bom(&content))
            .map_err(|e| format!("Failed to parse existing settings JSON: {}", e))
    } else {
        Ok(serde_json::json!({}))
    }
}

fn ensure_object(root: &mut serde_json::Value, key: &str) {
    if root.get(key).is_none() || !root[key].is_object() {
        if let Some(obj) = root.as_object_mut() {
            obj.insert(key.to_string(), serde_json::json!({}));
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgyConversationItem {
    pub id: String,
    pub size: String,
    pub modified: String,
    pub status: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgyConversationsListResult {
    pub total_count: usize,
    pub total_size: String,
    pub items: Vec<AgyConversationItem>,
    pub raw_output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgyConversationOpResult {
    pub success: bool,
    pub message: String,
    pub output: String,
}

fn split_multi_space_columns(line: &str, max_cols: usize) -> Vec<String> {
    let mut cols = Vec::new();
    let mut current = String::new();
    let mut space_run = 0usize;

    for ch in line.chars() {
        if cols.len() + 1 < max_cols {
            if ch == ' ' || ch == '\t' {
                space_run += 1;
            } else {
                if space_run >= 2 && !current.is_empty() {
                    cols.push(current.trim().to_string());
                    current.clear();
                } else if space_run == 1 && !current.is_empty() {
                    current.push(' ');
                }
                space_run = 0;
                current.push(ch);
            }
        } else {
            current.push(ch);
        }
    }

    let tail = current.trim().to_string();
    if !tail.is_empty() {
        cols.push(tail);
    }
    cols
}

pub fn parse_agy_conversations_list_output(output: &str) -> AgyConversationsListResult {
    let mut total_count = 0usize;
    let mut total_size = "0 B".to_string();
    let mut items = Vec::new();

    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        let lower = line.to_lowercase();
        if lower.starts_with("saved conversations:") {
            let after_colon = line["saved conversations:".len()..].trim();
            if let Some(count_str) = after_colon.split_whitespace().next() {
                if let Ok(n) = count_str.parse::<usize>() {
                    total_count = n;
                }
            }
            if let (Some(open), Some(close)) = (line.find("(total "), line.rfind(')')) {
                if close > open + 7 {
                    total_size = line[open + 7..close].trim().to_string();
                }
            }
            continue;
        }

        if (lower.starts_with("id ") && lower.contains("modified"))
            || lower.starts_with("showing ")
            || lower.starts_with("no saved conversations")
        {
            continue;
        }

        let cols = split_multi_space_columns(line, 5);
        if cols.len() >= 4 {
            items.push(AgyConversationItem {
                id: cols[0].clone(),
                size: cols[1].clone(),
                modified: cols[2].clone(),
                status: cols[3].clone(),
                title: cols.get(4).cloned().unwrap_or_else(|| "Untitled".to_string()),
            });
        } else {
            // Fallback token parser when column padding collapses to single spaces
            let tokens: Vec<&str> = line.split_whitespace().collect();
            if tokens.len() >= 6 {
                let id = tokens[0].to_string();
                if let Some(date_idx) = tokens.iter().position(|t| {
                    t.len() == 10
                        && t.as_bytes().get(4) == Some(&b'-')
                        && t.as_bytes().get(7) == Some(&b'-')
                }) {
                    if date_idx >= 2 && date_idx + 2 < tokens.len() {
                        let size = tokens[1..date_idx].join(" ");
                        let modified = format!("{} {}", tokens[date_idx], tokens[date_idx + 1]);
                        let status = tokens[date_idx + 2].to_string();
                        let title = if date_idx + 3 < tokens.len() {
                            tokens[date_idx + 3..].join(" ")
                        } else {
                            "Untitled".to_string()
                        };
                        items.push(AgyConversationItem {
                            id,
                            size,
                            modified,
                            status,
                            title,
                        });
                    }
                }
            }
        }
    }

    if total_count == 0 && !items.is_empty() {
        total_count = items.len();
    }

    AgyConversationsListResult {
        total_count,
        total_size,
        items,
        raw_output: output.trim().to_string(),
    }
}

pub fn build_agy_conversations_list_args(limit: Option<usize>, sort: Option<&str>) -> Vec<String> {
    let mut args = vec!["conversations".to_string(), "list".to_string()];
    args.push("--limit".to_string());
    args.push(limit.unwrap_or(50).to_string());
    if let Some(s) = sort.map(str::trim).filter(|s| *s == "size" || *s == "age") {
        args.push("--sort".to_string());
        args.push(s.to_string());
    }
    args
}

pub fn build_agy_conversations_compact_args(
    ids: &[String],
    dry_run: bool,
    undo: bool,
    delete_backups: bool,
) -> Vec<String> {
    let mut args = vec!["conversations".to_string(), "compact".to_string()];
    if dry_run {
        args.push("--dry-run".to_string());
    } else {
        args.push("--yes".to_string());
    }
    if undo {
        args.push("--undo".to_string());
    }
    if delete_backups {
        args.push("--delete-backups".to_string());
    }
    for id in ids {
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            args.push(trimmed.to_string());
        }
    }
    args
}

pub fn build_agy_conversations_clean_args(
    ids: &[String],
    dry_run: bool,
    keep_recent: Option<usize>,
    min_size: Option<&str>,
    older_than: Option<&str>,
) -> Vec<String> {
    let mut args = vec!["conversations".to_string(), "clean".to_string()];
    if dry_run {
        args.push("--dry-run".to_string());
    } else {
        args.push("--yes".to_string());
    }
    if let Some(keep) = keep_recent {
        args.push("--keep-recent".to_string());
        args.push(keep.to_string());
    }
    if let Some(sz) = min_size.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--min-size".to_string());
        args.push(sz.to_string());
    }
    if let Some(age) = older_than.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--older-than".to_string());
        args.push(age.to_string());
    }
    for id in ids {
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            args.push(trimmed.to_string());
        }
    }
    args
}

#[tauri::command]
pub async fn list_agy_conversations(
    limit: Option<usize>,
    sort: Option<String>,
) -> Result<AgyConversationsListResult, String> {
    tokio::task::spawn_blocking(move || {
        let bin = crate::process_manager::find_agy_executable()
            .ok_or_else(|| "Antigravity CLI (agy) executable not found on PATH.".to_string())?;
        let args = build_agy_conversations_list_args(limit, sort.as_deref());
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();

        let out = crate::process_manager::ProcessSupervisor::build_cli_command(&bin, &arg_refs)
            .current_dir(crate::process_manager::ProcessSupervisor::fallback_safe_dir())
            .output()
            .map_err(|e| format!("Failed to run agy conversations list: {}", e))?;

        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        if !out.status.success() {
            let err_msg = if stderr.trim().is_empty() { stdout.trim() } else { stderr.trim() };
            return Err(format!("agy conversations list failed: {}", err_msg));
        }

        Ok(parse_agy_conversations_list_output(&stdout))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn compact_agy_conversations(
    ids: Option<Vec<String>>,
    dry_run: Option<bool>,
    undo: Option<bool>,
    delete_backups: Option<bool>,
) -> Result<AgyConversationOpResult, String> {
    tokio::task::spawn_blocking(move || {
        let bin = crate::process_manager::find_agy_executable()
            .ok_or_else(|| "Antigravity CLI (agy) executable not found on PATH.".to_string())?;
        let id_list = ids.unwrap_or_default();
        let args = build_agy_conversations_compact_args(
            &id_list,
            dry_run.unwrap_or(false),
            undo.unwrap_or(false),
            delete_backups.unwrap_or(false),
        );
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();

        let out = crate::process_manager::ProcessSupervisor::build_cli_command(&bin, &arg_refs)
            .current_dir(crate::process_manager::ProcessSupervisor::fallback_safe_dir())
            .output()
            .map_err(|e| format!("Failed to run agy conversations compact: {}", e))?;

        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let combined = [stdout.as_str(), stderr.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");

        Ok(AgyConversationOpResult {
            success: out.status.success(),
            message: if out.status.success() {
                if combined.is_empty() {
                    "Completed agy conversations compact.".to_string()
                } else {
                    combined.lines().next().unwrap_or("Completed compact.").to_string()
                }
            } else {
                format!("agy conversations compact failed: {}", combined)
            },
            output: combined,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn clean_agy_conversations(
    ids: Option<Vec<String>>,
    dry_run: Option<bool>,
    keep_recent: Option<usize>,
    min_size: Option<String>,
    older_than: Option<String>,
) -> Result<AgyConversationOpResult, String> {
    tokio::task::spawn_blocking(move || {
        let bin = crate::process_manager::find_agy_executable()
            .ok_or_else(|| "Antigravity CLI (agy) executable not found on PATH.".to_string())?;
        let id_list = ids.unwrap_or_default();
        let args = build_agy_conversations_clean_args(
            &id_list,
            dry_run.unwrap_or(false),
            keep_recent,
            min_size.as_deref(),
            older_than.as_deref(),
        );
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();

        let out = crate::process_manager::ProcessSupervisor::build_cli_command(&bin, &arg_refs)
            .current_dir(crate::process_manager::ProcessSupervisor::fallback_safe_dir())
            .output()
            .map_err(|e| format!("Failed to run agy conversations clean: {}", e))?;

        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let combined = [stdout.as_str(), stderr.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");

        Ok(AgyConversationOpResult {
            success: out.status.success(),
            message: if out.status.success() {
                if combined.is_empty() {
                    "Completed agy conversations clean.".to_string()
                } else {
                    combined.lines().next().unwrap_or("Completed cleanup.").to_string()
                }
            } else {
                format!("agy conversations clean failed: {}", combined)
            },
            output: combined,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chat_compression_defaults() {
        let def = ChatCompressionConfig::default();
        assert!(!def.enabled);
        assert!((def.context_percentage_threshold - 0.75).abs() < f64::EPSILON);
    }

    #[test]
    fn test_file_filtering_defaults() {
        let def = FileFilteringConfig::default();
        assert!(def.respect_git_ignore);
        assert!(def.respect_gemini_ignore);
    }

    #[test]
    fn test_ensure_object_preserves_existing() {
        let mut val = serde_json::json!({
            "model": {
                "existingKey": "preserved"
            }
        });
        ensure_object(&mut val, "model");
        assert_eq!(val["model"]["existingKey"], "preserved");
    }

    #[test]
    fn test_active_cli_engine_persistence() {
        let db = crate::database::DbManager::new_in_memory().unwrap();
        // Initially empty
        assert_eq!(db.get_setting("active_cli_engine").unwrap(), None);

        // When unpersisted, default fallback is strictly "gemini"
        let fallback_engine = db.get_setting("active_cli_engine")
            .unwrap()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "gemini".to_string());
        assert_eq!(fallback_engine, "gemini");

        // Set to agy
        db.set_setting("active_cli_engine", "agy").unwrap();
        assert_eq!(db.get_setting("active_cli_engine").unwrap().as_deref(), Some("agy"));

        // Switch to gemini
        db.set_setting("active_cli_engine", "gemini").unwrap();
        assert_eq!(db.get_setting("active_cli_engine").unwrap().as_deref(), Some("gemini"));
    }

    #[test]
    fn test_get_global_settings_path_routing() {
        let p_gemini = get_global_settings_path(Some("gemini")).unwrap();
        let s_gemini = p_gemini.to_string_lossy().to_lowercase().replace('/', "\\");
        assert!(s_gemini.ends_with(".gemini\\settings.json"));

        let p_agy = get_global_settings_path(Some("agy")).unwrap();
        let s_agy = p_agy.to_string_lossy().to_lowercase().replace('/', "\\");
        assert!(s_agy.ends_with("antigravity-cli\\settings.json"));
    }

    #[test]
    fn test_global_settings_bom_and_agy_keys_parsing() {
        let bom_raw = "\u{FEFF}{\"agentMode\":\"auto\",\"showThinking\":true,\"orchestrator\":{\"plannerModel\":\"orchestrator\",\"effort\":\"high\"}}";
        let stripped = crate::commands::strip_utf8_bom(bom_raw);
        let parsed: serde_json::Value = serde_json::from_str(stripped).unwrap();
        assert_eq!(parsed["agentMode"], "auto");
        assert_eq!(parsed["showThinking"], true);
        assert_eq!(parsed["orchestrator"]["effort"], "high");
    }

    #[test]
    fn test_parse_agy_conversations_list_and_arg_builders() {
        let sample = "\
Saved conversations: 82 (total 73.5 MB)

ID                                    SIZE    MODIFIED          STATUS  TITLE
46d47dff-afd5-4fd4-901a-28721a9ecd0b  2.4 MB  2026-11-24 19:05  idle    Current Project Analysis
337ca527-721b-4f68-9849-6c1b52f32cb4  512 KB  2026-11-29 22:27  idle    Create New File  Test

Showing 2 of 82 conversations (use --limit 0 to show all).";

        let parsed = parse_agy_conversations_list_output(sample);
        assert_eq!(parsed.total_count, 82);
        assert_eq!(parsed.total_size, "73.5 MB");
        assert_eq!(parsed.items.len(), 2);
        assert_eq!(parsed.items[0].id, "46d47dff-afd5-4fd4-901a-28721a9ecd0b");
        assert_eq!(parsed.items[0].size, "2.4 MB");
        assert_eq!(parsed.items[0].modified, "2026-11-24 19:05");
        assert_eq!(parsed.items[0].status, "idle");
        assert_eq!(parsed.items[0].title, "Current Project Analysis");
        assert_eq!(parsed.items[1].title, "Create New File  Test");

        let list_args = build_agy_conversations_list_args(Some(50), Some("size"));
        assert_eq!(
            list_args,
            vec!["conversations", "list", "--limit", "50", "--sort", "size"]
        );

        let compact_args = build_agy_conversations_compact_args(&["id-1".to_string()], false, false, false);
        assert_eq!(compact_args, vec!["conversations", "compact", "--yes", "id-1"]);

        let clean_args = build_agy_conversations_clean_args(
            &[],
            true,
            Some(20),
            None,
            Some("30d"),
        );
        assert_eq!(
            clean_args,
            vec!["conversations", "clean", "--dry-run", "--keep-recent", "20", "--older-than", "30d"]
        );

        let empty_parsed = parse_agy_conversations_list_output("No saved conversations found.\n");
        assert_eq!(empty_parsed.total_count, 0);
        assert!(empty_parsed.items.is_empty());

        // Single-space column fallback parser check
        let compact_spaces = "46d47dff-afd5-4fd4 2.4 MB 2026-11-24 19:05 idle Single Space Row\n";
        let compact_parsed = parse_agy_conversations_list_output(compact_spaces);
        assert_eq!(compact_parsed.items.len(), 1);
        assert_eq!(compact_parsed.items[0].modified, "2026-11-24 19:05");
        assert_eq!(compact_parsed.items[0].title, "Single Space Row");
    }

    #[test]
    fn test_apply_gemini_structured_settings_request_timeout_ms() {
        let mut settings = serde_json::json!({
            "model": {
                "customKey": "keep-me"
            }
        });

        let set_payload = SaveGlobalCliSettingsPayload {
            chat_compression: None,
            max_session_turns: Some(50),
            request_timeout_ms: Some(900_000),
            file_filtering: None,
            session_retention: None,
            raw_json: None,
            agy_agent_mode: None,
            show_thinking: None,
            orchestrator: None,
            agy_auto_compact_override: None,
            agy_disable_embedded_ripgrep: None,
        };
        apply_gemini_structured_settings(&mut settings, &set_payload);
        assert_eq!(settings["model"]["customKey"], "keep-me");
        assert_eq!(settings["model"]["maxSessionTurns"], 50);
        assert_eq!(settings["model"]["requestTimeoutMs"], 900_000);

        // Omitting request_timeout_ms leaves it intact
        let untouched_payload = SaveGlobalCliSettingsPayload {
            chat_compression: None,
            max_session_turns: None,
            request_timeout_ms: None,
            file_filtering: None,
            session_retention: None,
            raw_json: None,
            agy_agent_mode: None,
            show_thinking: None,
            orchestrator: None,
            agy_auto_compact_override: None,
            agy_disable_embedded_ripgrep: None,
        };
        apply_gemini_structured_settings(&mut settings, &untouched_payload);
        assert_eq!(settings["model"]["requestTimeoutMs"], 900_000);

        // Passing 0 or negative clears model.requestTimeoutMs back to CLI default
        let clear_payload = SaveGlobalCliSettingsPayload {
            request_timeout_ms: Some(0),
            ..untouched_payload
        };
        apply_gemini_structured_settings(&mut settings, &clear_payload);
        assert!(settings["model"].get("requestTimeoutMs").is_none());
        // Verify extraction helper ignores <=0 / invalid values and extracts positive values
        assert_eq!(extract_request_timeout_ms(&settings), None);
        assert_eq!(
            extract_request_timeout_ms(&serde_json::json!({ "model": { "requestTimeoutMs": 0 } })),
            None
        );
        assert_eq!(
            extract_request_timeout_ms(&serde_json::json!({ "model": { "requestTimeoutMs": 900_000 } })),
            Some(900_000)
        );
    }
}
