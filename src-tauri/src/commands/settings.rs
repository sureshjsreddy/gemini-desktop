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

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct PermissionsConfig {
    pub allow: Vec<String>,
    pub deny: Vec<String>,
    pub ask: Vec<String>,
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
    pub usage_indicators: Option<Vec<String>>,
    #[serde(default)]
    pub permissions: Option<PermissionsConfig>,
    #[serde(default)]
    pub use_g1_credits: Option<bool>,
    #[serde(default)]
    pub show_headless_sessions: Option<bool>,
    #[serde(default)]
    pub terminal_title: Option<serde_json::Value>,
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
    pub usage_indicators: Option<Vec<String>>,
    #[serde(default)]
    pub permissions: Option<PermissionsConfig>,
    #[serde(default)]
    pub use_g1_credits: Option<bool>,
    #[serde(default)]
    pub show_headless_sessions: Option<bool>,
    #[serde(default)]
    pub terminal_title: Option<serde_json::Value>,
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
            usage_indicators: if engine == "agy" { Some(Vec::new()) } else { None },
            permissions: Some(PermissionsConfig::default()),
            use_g1_credits: if engine == "agy" { Some(false) } else { None },
            show_headless_sessions: if engine == "agy" { Some(true) } else { None },
            terminal_title: if engine == "agy" { Some(serde_json::Value::Bool(false)) } else { None },
            agy_auto_compact_override,
            agy_disable_embedded_ripgrep,
        });
    }

    let path_str_clone = path_str.clone();
    let content = tokio::task::spawn_blocking(move || {
        crate::commands::read_file_with_retry(&file_path)
            .map_err(|e| format!("Failed to read settings file {}: {}", path_str_clone, e))
    })
    .await
    .map_err(|e| format!("Settings read task failed: {}", e))??;

    let parsed: serde_json::Value = crate::commands::parse_jsonc_value(&content)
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
    let usage_indicators = parse_usage_indicators(&parsed);
    let permissions = parse_permissions_config(&parsed);
    let use_g1_credits = parsed.get("useG1Credits").and_then(|v| v.as_bool());
    let show_headless_sessions = parsed.get("showHeadlessSessions").and_then(|v| v.as_bool());
    let terminal_title = parsed.get("terminalTitle").cloned();

    let redacted = redact_sensitive_cli_settings_for_display(&parsed);
    let raw_json_for_display = if redacted != parsed {
        serde_json::to_string_pretty(&redacted).unwrap_or(content)
    } else {
        content
    };

    Ok(GlobalCliSettings {
        file_path: path_str,
        chat_compression,
        max_session_turns,
        request_timeout_ms,
        file_filtering,
        session_retention,
        raw_json: raw_json_for_display,
        agy_agent_mode,
        show_thinking,
        orchestrator,
        usage_indicators,
        permissions,
        use_g1_credits,
        show_headless_sessions,
        terminal_title,
        agy_auto_compact_override,
        agy_disable_embedded_ripgrep,
    })
}

fn parse_string_list(val: Option<&serde_json::Value>) -> Vec<String> {
    val.and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_usage_indicators(parsed: &serde_json::Value) -> Option<Vec<String>> {
    parsed.get("usageIndicators").map(|v| parse_string_list(Some(v)))
}

pub fn parse_permissions_config(parsed: &serde_json::Value) -> Option<PermissionsConfig> {
    let perms = parsed.get("permissions")?;
    Some(PermissionsConfig {
        allow: parse_string_list(perms.get("allow")),
        deny: parse_string_list(perms.get("deny")),
        ask: parse_string_list(perms.get("ask")),
    })
}

pub fn redact_sensitive_cli_settings_for_display(parsed: &serde_json::Value) -> serde_json::Value {
    let mut cloned = parsed.clone();
    if let Some(http_obj) = cloned.pointer_mut("/sandboxProxy/http").and_then(|v| v.as_object_mut()) {
        if http_obj.get("password").and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty()) {
            http_obj.insert("password".to_string(), serde_json::Value::String("[REDACTED]".to_string()));
        }
    }
    cloned
}

/// Restores redacted `[REDACTED]` credentials inside `target_json` from `existing_on_disk`
/// so editing unrelated Raw JSON keys never overwrites secrets with the literal placeholder.
pub fn preserve_redacted_sensitive_cli_settings(
    target_json: &mut serde_json::Value,
    existing_on_disk: Option<&serde_json::Value>,
) {
    let Some(existing_pwd) = existing_on_disk
        .and_then(|v| v.pointer("/sandboxProxy/http/password"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    else {
        return;
    };
    if let Some(http_obj) = target_json
        .pointer_mut("/sandboxProxy/http")
        .and_then(|v| v.as_object_mut())
    {
        if http_obj.get("password").and_then(|v| v.as_str()) == Some("[REDACTED]") {
            http_obj.insert(
                "password".to_string(),
                serde_json::Value::String(existing_pwd.to_string()),
            );
        }
    }
}

/// Applies Antigravity (`agy`) structured `usageIndicators` and saved `permissions` rules onto `settings.json`.
pub fn apply_agy_structured_settings(
    target_json: &mut serde_json::Value,
    payload: &SaveGlobalCliSettingsPayload,
) {
    if let Some(ref indicators) = payload.usage_indicators {
        if let Some(obj) = target_json.as_object_mut() {
            let clean: Vec<serde_json::Value> = indicators
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| serde_json::Value::String(s.to_string()))
                .collect();
            if clean.is_empty() {
                obj.remove("usageIndicators");
            } else {
                obj.insert("usageIndicators".to_string(), serde_json::Value::Array(clean));
            }
        }
    }

    if let Some(use_credits) = payload.use_g1_credits {
        if let Some(obj) = target_json.as_object_mut() {
            obj.insert("useG1Credits".to_string(), serde_json::Value::Bool(use_credits));
        }
    }

    if let Some(show_headless) = payload.show_headless_sessions {
        if let Some(obj) = target_json.as_object_mut() {
            obj.insert("showHeadlessSessions".to_string(), serde_json::Value::Bool(show_headless));
        }
    }

    if let Some(ref title_val) = payload.terminal_title {
        if let Some(obj) = target_json.as_object_mut() {
            if title_val.is_null() {
                obj.remove("terminalTitle");
            } else {
                obj.insert("terminalTitle".to_string(), title_val.clone());
            }
        }
    }

    if let Some(ref perms) = payload.permissions {
        let mut perm_obj = serde_json::Map::new();
        for (key, list) in [("allow", &perms.allow), ("deny", &perms.deny), ("ask", &perms.ask)] {
            let clean: Vec<serde_json::Value> = list
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| serde_json::Value::String(s.to_string()))
                .collect();
            if !clean.is_empty() {
                perm_obj.insert(key.to_string(), serde_json::Value::Array(clean));
            }
        }
        if let Some(obj) = target_json.as_object_mut() {
            if perm_obj.is_empty() {
                obj.remove("permissions");
            } else {
                obj.insert("permissions".to_string(), serde_json::Value::Object(perm_obj));
            }
        }
    }
}

/// Merges structured `orchestrator` updates onto an existing `orchestrator` JSON object
/// while preserving unrecognized keys written by `agy` (e.g. per-role effort fields).
/// Incoming `null` field values remove those keys; an empty resulting object removes `orchestrator`.
pub fn merge_agy_orchestrator_settings(
    existing: Option<&serde_json::Value>,
    incoming: &serde_json::Value,
) -> Option<serde_json::Value> {
    if incoming.is_null() {
        return None;
    }
    let Some(incoming_obj) = incoming.as_object() else {
        return Some(incoming.clone());
    };
    let mut merged = existing
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    for (k, v) in incoming_obj {
        if v.is_null() {
            merged.remove(k);
        } else {
            merged.insert(k.clone(), v.clone());
        }
    }
    if merged.is_empty() {
        None
    } else {
        Some(serde_json::Value::Object(merged))
    }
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

    let has_raw_override = payload
        .raw_json
        .as_deref()
        .map(crate::commands::strip_utf8_bom)
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());

    let existing_on_disk = read_existing_settings_for_merge(&file_path, has_raw_override)?;

    let mut target_json: serde_json::Value = if let Some(ref raw) = payload.raw_json {
        let trimmed = crate::commands::strip_utf8_bom(raw).trim();
        if !trimmed.is_empty() {
            crate::commands::parse_jsonc_value(trimmed)
                .map_err(|e| format!("Invalid JSON syntax in raw settings: {}", e))?
        } else {
            existing_on_disk.clone().unwrap_or_else(|| serde_json::json!({}))
        }
    } else {
        existing_on_disk.clone().unwrap_or_else(|| serde_json::json!({}))
    };

    if !target_json.is_object() {
        target_json = serde_json::json!({});
    }

    preserve_redacted_sensitive_cli_settings(&mut target_json, existing_on_disk.as_ref());

    // Apply structured updates if raw_json wasn't explicitly overriding
    apply_gemini_structured_settings(&mut target_json, &payload);

    if engine == "agy" {
        apply_agy_structured_settings(&mut target_json, &payload);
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
                match merge_agy_orchestrator_settings(obj.get("orchestrator"), &orch) {
                    Some(merged) => {
                        obj.insert("orchestrator".to_string(), merged);
                    }
                    None => {
                        obj.remove("orchestrator");
                    }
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

    write_settings_preserving_symlink(&file_path, &formatted)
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

/// Reads an existing `settings.json` before applying structured updates.
/// When no raw JSON override is supplied, read/parse errors fail instead of
/// silently returning `None` and overwriting the user's file with defaults.
pub fn read_existing_settings_for_merge(
    path: &std::path::Path,
    has_raw_override: bool,
) -> Result<Option<serde_json::Value>, String> {
    crate::commands::read_existing_jsonc_for_merge(path, has_raw_override)
}

/// Writes `settings.json` atomically through any resolved symlink target so
/// symlinked configs keep their link and existing regular targets are never truncated mid-write.
pub fn write_settings_preserving_symlink(
    path: &std::path::Path,
    content: &str,
) -> Result<(), String> {
    crate::commands::write_file_preserving_symlink(path, content)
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
    let clean_output = crate::commands::strip_ansi_and_control_chars(output);
    let mut total_count = 0usize;
    let mut total_size = "0 B".to_string();
    let mut items = Vec::new();

    for raw_line in clean_output.lines() {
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

        let stdout = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stdout));
        let stderr = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stderr));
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

        let stdout = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stdout))
            .trim()
            .to_string();
        let stderr = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stderr))
            .trim()
            .to_string();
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

        let stdout = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stdout))
            .trim()
            .to_string();
        let stderr = crate::commands::strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stderr))
            .trim()
            .to_string();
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DailyTokenStat {
    pub date: String,
    pub tokens: i64,
    pub turns: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PolicyRuleWarning {
    pub file: String,
    pub scope: String,
    pub line: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeJsonInfo {
    pub exists: bool,
    pub path: String,
    pub theme_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeminiRuntimeInsights {
    pub heatmap_days: Vec<DailyTokenStat>,
    pub total_tokens: i64,
    pub active_days: usize,
    pub current_streak: usize,
    pub tmp_files_count: usize,
    pub tmp_total_bytes: u64,
    pub theme_json: ThemeJsonInfo,
    pub policy_warnings: Vec<PolicyRuleWarning>,
    pub policy_files_scanned: usize,
}

/// Checks `.gemini/policies/*.toml` rules against Gemini CLI v0.70+ RE2 (`re2js`) constraints (`#30282`, `#30355`).
pub fn lint_policy_toml_content(content: &str, file_path: &str, scope: &str) -> Vec<PolicyRuleWarning> {
    let mut warnings = Vec::new();
    for (idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let is_args_pattern = trimmed.starts_with("argsPattern")
            && trimmed.split_once('=').is_some();
        let is_cmd_regex = trimmed.starts_with("commandRegex")
            && trimmed.split_once('=').is_some();

        if !is_args_pattern && !is_cmd_regex {
            continue;
        }

        let rhs = trimmed.split_once('=').map(|(_, v)| v.trim()).unwrap_or("");
        if rhs.contains("(?=") || rhs.contains("(?!") || rhs.contains("(?<=") || rhs.contains("(?<!") {
            warnings.push(PolicyRuleWarning {
                file: file_path.to_string(),
                scope: scope.to_string(),
                line: idx + 1,
                message: "Lookaround assertions (?=/(?!/ (?<=/ (?<!) are unsupported by Gemini CLI v0.70+ RE2 (re2js) policy engine (#30282) and will be skipped.".to_string(),
            });
        }
        let has_backref = rhs.as_bytes().windows(2).any(|w| w[0] == b'\\' && matches!(w[1], b'1'..=b'9'));
        if has_backref {
            warnings.push(PolicyRuleWarning {
                file: file_path.to_string(),
                scope: scope.to_string(),
                line: idx + 1,
                message: "Regex backreferences (\\1-\\9) are unsupported by RE2 (#30282); rule will fail to compile and be skipped.".to_string(),
            });
        }
        if is_cmd_regex {
            let unquoted = rhs
                .trim_matches(|c| c == '"' || c == '\'')
                .trim();
            if unquoted.starts_with('^') {
                warnings.push(PolicyRuleWarning {
                    file: file_path.to_string(),
                    scope: scope.to_string(),
                    line: idx + 1,
                    message: "Leading `^` in commandRegex matches the JSON string wrapper, not the command start; remove `^` (Gemini CLI v0.70 #30355 anchors after \\x00\"command\":\").".to_string(),
                });
            }
        }
    }
    warnings
}

/// Parses standalone `~/.gemini/theme.json` metadata (`Gemini CLI v0.69.0 #30119`).
pub fn parse_theme_json_info(home_dir: Option<&std::path::Path>) -> ThemeJsonInfo {
    let Some(home) = home_dir else {
        return ThemeJsonInfo {
            exists: false,
            path: "~/.gemini/theme.json".to_string(),
            theme_names: Vec::new(),
        };
    };
    let theme_path = home.join(".gemini").join("theme.json");
    let path_str = theme_path.to_string_lossy().to_string();
    if !theme_path.is_file() {
        return ThemeJsonInfo {
            exists: false,
            path: path_str,
            theme_names: Vec::new(),
        };
    }

    let mut theme_names = Vec::new();
    if let Ok(content) = std::fs::read_to_string(&theme_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(crate::commands::strip_utf8_bom(&content)) {
            if let Some(single_name) = val.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                theme_names.push(single_name.to_string());
            } else if let Some(obj) = val.as_object() {
                for (k, v) in obj {
                    if v.is_object() {
                        let resolved = v.get("name").and_then(|n| n.as_str()).unwrap_or(k).trim();
                        if !resolved.is_empty() {
                            theme_names.push(resolved.to_string());
                        }
                    }
                }
                theme_names.sort();
            }
        }
    }

    ThemeJsonInfo {
        exists: true,
        path: path_str,
        theme_names,
    }
}

fn scan_tmp_dir_recursive(dir: &std::path::Path, count: &mut usize, bytes: &mut u64, day_map: &mut std::collections::BTreeMap<String, (i64, usize)>, depth: usize) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            scan_tmp_dir_recursive(&p, count, bytes, day_map, depth + 1);
        } else if p.is_file() {
            *count += 1;
            let fsize = entry.metadata().map(|m| m.len()).unwrap_or(0);
            *bytes += fsize;

            let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if fsize <= 4 * 1024 * 1024
                && (fname.ends_with(".jsonl") || fname.starts_with("session-") && fname.ends_with(".json"))
            {
                if fname.ends_with(".jsonl") {
                    if let Ok(raw) = std::fs::read_to_string(&p) {
                        for line in raw.lines() {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
                                if let Some(ts) = v.get("timestamp").or_else(|| v.get("createdAt")).and_then(|t| t.as_str()) {
                                    if ts.len() >= 10 {
                                        let day = &ts[..10];
                                        let toks = v.pointer("/usageMetadata/totalTokenCount")
                                            .or_else(|| v.pointer("/tokens/total"))
                                            .and_then(|n| n.as_i64())
                                            .unwrap_or(0);
                                        if toks > 0 {
                                            let e = day_map.entry(day.to_string()).or_insert((0, 0));
                                            e.0 += toks;
                                            e.1 += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn build_gemini_runtime_insights_internal(
    db_daily_rows: Vec<(String, i64)>,
    workspace_path: Option<&std::path::Path>,
    home_dir: Option<&std::path::Path>,
) -> GeminiRuntimeInsights {
    let mut day_map: std::collections::BTreeMap<String, (i64, usize)> = std::collections::BTreeMap::new();
    for (day, toks) in db_daily_rows {
        let e = day_map.entry(day).or_insert((0, 0));
        e.0 += toks.max(0);
        e.1 += 1;
    }

    let mut tmp_files_count = 0usize;
    let mut tmp_total_bytes = 0u64;
    if let Some(home) = home_dir {
        let tmp_dir = home.join(".gemini").join("tmp");
        if tmp_dir.is_dir() {
            scan_tmp_dir_recursive(&tmp_dir, &mut tmp_files_count, &mut tmp_total_bytes, &mut day_map, 0);
        }
    }

    let today = chrono::Utc::now().date_naive();
    let window_days: i64 = 112;
    let start_day = today - chrono::Duration::days(window_days - 1);
    let mut heatmap_days = Vec::with_capacity(window_days as usize);
    let mut total_tokens = 0i64;
    let mut active_days = 0usize;

    for offset in 0..window_days {
        let d = start_day + chrono::Duration::days(offset);
        let key = d.format("%Y-%m-%d").to_string();
        let (tokens, turns) = day_map.get(&key).copied().unwrap_or((0, 0));
        if tokens > 0 || turns > 0 {
            total_tokens += tokens;
            active_days += 1;
        }
        heatmap_days.push(DailyTokenStat {
            date: key,
            tokens,
            turns,
        });
    }

    let mut current_streak = 0usize;
    for stat in heatmap_days.iter().rev() {
        if stat.turns > 0 {
            current_streak += 1;
        } else if current_streak > 0 {
            break;
        }
    }

    let theme_json = parse_theme_json_info(home_dir);

    let mut policy_warnings = Vec::new();
    let mut policy_files_scanned = 0usize;
    let mut policy_dirs: Vec<(std::path::PathBuf, &'static str)> = Vec::new();
    if let Some(home) = home_dir {
        policy_dirs.push((home.join(".gemini").join("policies"), "global"));
    }
    if let Some(ws) = workspace_path {
        policy_dirs.push((ws.join(".gemini").join("policies"), "workspace"));
    }
    for (p_dir, scope) in policy_dirs {
        if !p_dir.is_dir() {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&p_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("toml")).unwrap_or(false) {
                    policy_files_scanned += 1;
                    if let Ok(raw) = std::fs::read_to_string(&p) {
                        let f_str = p.to_string_lossy().to_string();
                        policy_warnings.extend(lint_policy_toml_content(&raw, &f_str, scope));
                    }
                }
            }
        }
    }

    GeminiRuntimeInsights {
        heatmap_days,
        total_tokens,
        active_days,
        current_streak,
        tmp_files_count,
        tmp_total_bytes,
        theme_json,
        policy_warnings,
        policy_files_scanned,
    }
}

#[tauri::command]
pub async fn get_gemini_runtime_insights(
    state: State<'_, AppState>,
    workspace_path: Option<String>,
) -> Result<GeminiRuntimeInsights, String> {
    let db_rows = state.db.list_all_message_daily_stats();
    tokio::task::spawn_blocking(move || {
        let ws = workspace_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from);
        let home = crate::engines::resolve_home_dir().ok();
        Ok(build_gemini_runtime_insights_internal(
            db_rows,
            ws.as_deref(),
            home.as_deref(),
        ))
    })
    .await
    .map_err(|e| format!("Failed to compute Gemini runtime insights: {}", e))?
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
        let bom_raw = "\u{FEFF}{\"agentMode\":\"auto\",\"showThinking\":true,\"showHeadlessSessions\":false,\"terminalTitle\":true,\"orchestrator\":{\"planner\":\"gemini-4-hydrogen-high\",\"executor\":\"gemini-4-carbon\",\"effort\":\"high\"}}";
        let stripped = crate::commands::strip_utf8_bom(bom_raw);
        let parsed: serde_json::Value = serde_json::from_str(stripped).unwrap();
        assert_eq!(parsed["agentMode"], "auto");
        assert_eq!(parsed["showThinking"], true);
        assert_eq!(parsed["showHeadlessSessions"], false);
        assert_eq!(parsed["terminalTitle"], true);
        assert_eq!(parsed["orchestrator"]["planner"], "gemini-4-hydrogen-high");
        assert_eq!(parsed["orchestrator"]["executor"], "gemini-4-carbon");
        assert_eq!(parsed["orchestrator"]["effort"], "high");
    }

    #[test]
    fn test_merge_agy_orchestrator_preserves_unknown_keys_and_migrates_legacy() {
        let existing = serde_json::json!({
            "plannerModel": "gemini-4-hydrogen-high",
            "plannerEffort": "high",
            "executorEffort": "medium"
        });
        let incoming = serde_json::json!({
            "planner": "gemini-4-hydrogen-high",
            "plannerModel": null,
            "executor": "gemini-4-carbon",
            "effort": null
        });
        let merged = merge_agy_orchestrator_settings(Some(&existing), &incoming).unwrap();
        assert_eq!(merged["planner"], "gemini-4-hydrogen-high");
        assert_eq!(merged["executor"], "gemini-4-carbon");
        assert_eq!(merged["plannerEffort"], "high");
        assert_eq!(merged["executorEffort"], "medium");
        assert!(merged.get("plannerModel").is_none());
        assert!(merged.get("effort").is_none());

        let cleared = merge_agy_orchestrator_settings(
            Some(&serde_json::json!({ "planner": "gemini-4-carbon" })),
            &serde_json::json!({ "planner": null }),
        );
        assert!(cleared.is_none());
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
            usage_indicators: None,
            permissions: None,
            use_g1_credits: None,
            show_headless_sessions: None,
            terminal_title: None,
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
            usage_indicators: None,
            permissions: None,
            use_g1_credits: None,
            show_headless_sessions: None,
            terminal_title: None,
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

    #[test]
    fn test_apply_agy_structured_settings_usage_indicators_permissions_and_redaction() {
        let mut settings = serde_json::json!({
            "agentMode": "auto",
            "sandboxProxy": {
                "http": {
                    "url": "http://proxy.corp:8080",
                    "password": "secret-proxy-password"
                }
            }
        });

        let payload = SaveGlobalCliSettingsPayload {
            chat_compression: None,
            max_session_turns: None,
            request_timeout_ms: None,
            file_filtering: None,
            session_retention: None,
            raw_json: None,
            agy_agent_mode: None,
            show_thinking: None,
            orchestrator: None,
            usage_indicators: Some(vec!["context".to_string(), "quota".to_string(), "reset".to_string()]),
            permissions: Some(PermissionsConfig {
                allow: vec!["run_command(git status)".to_string()],
                deny: vec!["run_command(rm -rf *)".to_string()],
                ask: vec!["write_file(.env*)".to_string()],
            }),
            use_g1_credits: Some(false),
            show_headless_sessions: Some(false),
            terminal_title: Some(serde_json::Value::Bool(true)),
            agy_auto_compact_override: None,
            agy_disable_embedded_ripgrep: None,
        };
        apply_agy_structured_settings(&mut settings, &payload);
        assert_eq!(settings["useG1Credits"], false);
        assert_eq!(settings["showHeadlessSessions"], false);
        assert_eq!(settings["terminalTitle"], true);

        // Clearing terminalTitle via null removes the key cleanly
        let clear_title_payload = SaveGlobalCliSettingsPayload {
            terminal_title: Some(serde_json::Value::Null),
            ..payload
        };
        apply_agy_structured_settings(&mut settings, &clear_title_payload);
        assert!(settings.get("terminalTitle").is_none());
        assert_eq!(
            parse_usage_indicators(&settings).unwrap(),
            vec!["context".to_string(), "quota".to_string(), "reset".to_string()]
        );
        let parsed_perms = parse_permissions_config(&settings).unwrap();
        assert_eq!(parsed_perms.allow, vec!["run_command(git status)"]);
        assert_eq!(parsed_perms.deny, vec!["run_command(rm -rf *)"]);
        assert_eq!(parsed_perms.ask, vec!["write_file(.env*)"]);

        let mut redacted = redact_sensitive_cli_settings_for_display(&settings);
        assert_eq!(redacted["sandboxProxy"]["http"]["password"], "[REDACTED]");
        assert_eq!(settings["sandboxProxy"]["http"]["password"], "secret-proxy-password");

        // Saving redacted Raw JSON preserves the real secret on disk unless replaced
        preserve_redacted_sensitive_cli_settings(&mut redacted, Some(&settings));
        assert_eq!(redacted["sandboxProxy"]["http"]["password"], "secret-proxy-password");

        let mut updated_secret = redact_sensitive_cli_settings_for_display(&settings);
        updated_secret["sandboxProxy"]["http"]["password"] = serde_json::json!("new-secret");
        preserve_redacted_sensitive_cli_settings(&mut updated_secret, Some(&settings));
        assert_eq!(updated_secret["sandboxProxy"]["http"]["password"], "new-secret");

        let ansi_list = parse_agy_conversations_list_output(
            "\x1b[1mSaved conversations:\x1b[0m 1 (total 12 KB)\n\x1b[36mconv-1\x1b[0m  12 KB  2026-12-01 10:00  active  Demo chat",
        );
        assert_eq!(ansi_list.total_count, 1);
        assert_eq!(ansi_list.items.len(), 1);
        assert_eq!(ansi_list.items[0].id, "conv-1");
    }

    #[test]
    fn test_lint_policy_toml_re2_and_gemini_insights() {
        let toml_sample = r#"
toolName = "run_shell_command"
commandRegex = "^git\\s+(?!push)"
argsPattern = '"command":"(foo)\\1"'
"#;
        let warnings = lint_policy_toml_content(toml_sample, "demo.toml", "workspace");
        assert!(warnings.iter().any(|w| w.message.contains("Lookaround")));
        assert!(warnings.iter().any(|w| w.message.contains("backreferences")));
        assert!(warnings.iter().any(|w| w.message.contains("Leading `^`")));

        let tmp = std::env::temp_dir().join(format!("gemini_insights_test_{}", uuid::Uuid::new_v4()));
        let home = tmp.join("home");
        let ws = tmp.join("ws");
        std::fs::create_dir_all(home.join(".gemini").join("tmp").join("proj").join("chats")).unwrap();
        std::fs::create_dir_all(ws.join(".gemini").join("policies")).unwrap();
        std::fs::write(
            home.join(".gemini").join("theme.json"),
            r#"{"wallust-dark": {"name": "wallust-dark", "type": "custom"}}"#,
        )
        .unwrap();
        std::fs::write(ws.join(".gemini").join("policies").join("rules.toml"), toml_sample).unwrap();

        let today_str = chrono::Utc::now().date_naive().format("%Y-%m-%d").to_string();
        let insights = build_gemini_runtime_insights_internal(
            vec![(today_str, 4200)],
            Some(&ws),
            Some(&home),
        );
        assert_eq!(insights.heatmap_days.len(), 112);
        assert_eq!(insights.total_tokens, 4200);
        assert_eq!(insights.active_days, 1);
        assert!(insights.theme_json.exists);
        assert_eq!(insights.theme_json.theme_names, vec!["wallust-dark".to_string()]);
        assert_eq!(insights.policy_files_scanned, 1);
        assert_eq!(insights.policy_warnings.len(), 3);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_settings_merge_guard_refuses_to_overwrite_corrupt_settings() {
        let tmp = std::env::temp_dir().join(format!("gemini_settings_guard_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let settings_path = tmp.join("settings.json");

        assert!(read_existing_settings_for_merge(&settings_path, false)
            .unwrap()
            .is_none());

        std::fs::write(&settings_path, "{ corrupt json").unwrap();
        assert!(read_existing_settings_for_merge(&settings_path, false).is_err());
        assert!(read_existing_settings_for_merge(&settings_path, true)
            .unwrap()
            .is_none());

        write_settings_preserving_symlink(&settings_path, "{\"agentMode\": \"auto\"}").unwrap();
        let merged = read_existing_settings_for_merge(&settings_path, false)
            .unwrap()
            .expect("expected valid JSON after write");
        assert_eq!(merged["agentMode"], "auto");

        // Non-regular directory target must be rejected
        let dir_target = tmp.join("dir_as_settings");
        std::fs::create_dir_all(&dir_target).unwrap();
        assert!(write_settings_preserving_symlink(&dir_target, "{}").is_err());

        // Preserve symlink target when symlink creation is supported by OS/privileges
        let real_target = tmp.join("real_settings.json");
        std::fs::write(&real_target, "{\"agentMode\": \"default\"}").unwrap();
        let link_path = tmp.join("linked_settings.json");
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&real_target, &link_path).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&real_target, &link_path).is_ok();
        if linked {
            write_settings_preserving_symlink(&link_path, "{\"agentMode\": \"plan\"}").unwrap();
            assert!(std::fs::symlink_metadata(&link_path).unwrap().file_type().is_symlink());
            let target_content = std::fs::read_to_string(&real_target).unwrap();
            assert!(target_content.contains("\"plan\""));
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
