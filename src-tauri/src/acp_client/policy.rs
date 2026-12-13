use super::types::PermissionOption;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// Extracts `autoReview` metadata attached by Antigravity ACP notifications or permission requests.
pub fn extract_auto_review_meta(val: &Value) -> Option<Value> {
    val.pointer("/params/toolCall/_meta/antigravity/autoReview")
        .or_else(|| val.pointer("/params/update/_meta/antigravity/autoReview"))
        .or_else(|| val.pointer("/params/_meta/antigravity/autoReview"))
        .filter(|v| !v.is_null())
        .cloned()
}

/// Returns `true` when ACP `autoReview` metadata explicitly indicates an escalated / non-auto-approved call.
pub fn auto_review_requires_escalation(auto_review: Option<&Value>) -> bool {
    let Some(val) = auto_review else {
        return false;
    };
    if let Some(obj) = val.as_object() {
        if obj.get("escalated").and_then(|v| v.as_bool()) == Some(true) {
            return true;
        }
        if obj.get("autoApproved").and_then(|v| v.as_bool()) == Some(false)
            || obj.get("approved").and_then(|v| v.as_bool()) == Some(false)
        {
            return true;
        }
        for key in ["decision", "status", "outcome", "action", "verdict"] {
            if let Some(s) = obj.get(key).and_then(|v| v.as_str()) {
                let lower = s.trim().to_lowercase();
                if matches!(
                    lower.as_str(),
                    "ask" | "escalate" | "escalated" | "prompt" | "deny" | "manual" | "review"
                ) {
                    return true;
                }
            }
        }
        for key in ["trigger", "escalationTrigger", "reason"] {
            if let Some(s) = obj.get(key).and_then(|v| v.as_str()) {
                if !s.trim().is_empty() {
                    return true;
                }
            }
        }
    }
    false
}

/// Returns `true` when `raw` references a sensitive secret, VCS internal, or CLI/IDE configuration path
/// (e.g. `.env`, `.git`, `.vscode`, `.gemini`, `hooks.json`, `mcp_config.json`, `config.json`).
pub fn is_sensitive_workspace_or_config_path(raw: &str) -> bool {
    let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'' || c == '`');
    if trimmed.is_empty() {
        return false;
    }
    if crate::commands::workspace::is_unsafe_windows_unc_or_device_path(trimmed) {
        return true;
    }
    let resolved = match crate::commands::session_diff::normalize_file_uri_or_path(trimmed) {
        Some(p) => p,
        None => return true, // Remote UNC file://server URI
    };
    let normalized = resolved.replace('\\', "/").to_lowercase();
    let segments: Vec<&str> = normalized
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();

    for (idx, seg) in segments.iter().enumerate() {
        if matches!(*seg, ".git" | ".vscode" | ".gemini" | ".ssh" | ".aws" | ".gnupg") {
            return true;
        }
        if *seg == ".env" || seg.starts_with(".env.") {
            return true;
        }
        let is_last = idx + 1 == segments.len();
        if is_last
            && matches!(
                *seg,
                "hooks.json" | "mcp_config.json" | "mcp.json" | "config.json" | "oauth_creds.json"
            )
        {
            return true;
        }
    }
    false
}

/// Collects candidate file paths referenced by an ACP permission request across `locations`, `content`, and `parameters`.
pub fn extract_permission_target_paths(
    locations: Option<&Value>,
    parameters: &Value,
    content: Option<&Value>,
) -> Vec<String> {
    let mut paths = Vec::new();
    let mut push = |raw: &str| {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            paths.push(trimmed.to_string());
        }
    };

    if let Some(locs) = locations {
        match locs {
            Value::Array(arr) => {
                for loc in arr {
                    if let Some(s) = loc.as_str() {
                        push(s);
                    } else if let Some(obj) = loc.as_object() {
                        for key in ["uri", "path", "file", "TargetFile"] {
                            if let Some(s) = obj.get(key).and_then(|v| v.as_str()) {
                                push(s);
                            }
                        }
                    }
                }
            }
            Value::Object(obj) => {
                for key in ["uri", "path", "file", "TargetFile"] {
                    if let Some(s) = obj.get(key).and_then(|v| v.as_str()) {
                        push(s);
                    }
                }
            }
            Value::String(s) => push(s),
            _ => {}
        }
    }

    if let Some(Value::Array(items)) = content {
        for item in items {
            for key in ["path", "uri"] {
                if let Some(s) = item.get(key).and_then(|v| v.as_str()) {
                    push(s);
                }
            }
        }
    }

    if let Some(obj) = parameters.as_object() {
        for key in [
            "Path",
            "path",
            "file_path",
            "filePath",
            "TargetFile",
            "AbsolutePath",
            "target_file",
            "TargetDir",
            "DirectoryPath",
            "directory",
            "SearchPath",
        ] {
            if let Some(s) = obj.get(key).and_then(|v| v.as_str()) {
                push(s);
            }
        }
        if let Some(Value::Array(edits)) = obj.get("edits") {
            for edit in edits {
                if let Some(s) = edit.get("target").or_else(|| edit.get("path")).and_then(|v| v.as_str()) {
                    push(s);
                }
            }
        }
    }

    paths
}

fn reason_signals_escalation(reason: Option<&str>) -> bool {
    let Some(raw) = reason.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let lower = raw.to_lowercase();
    [
        "force_ask",
        "ask rule",
        "explicit ask",
        "sensitive",
        "protected",
        "outside workspace",
        "outside repo",
        "policy",
        "hook",
        "escalat",
        "requires confirmation",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

pub struct AutoEditCheck<'a> {
    pub tool_name: &'a str,
    pub kind: Option<&'a str>,
    pub reason: Option<&'a str>,
    pub locations: Option<&'a Value>,
    pub parameters: &'a Value,
    pub content: Option<&'a Value>,
    pub auto_review: Option<&'a Value>,
    pub is_ask_question: bool,
}

/// Evaluates whether an ACP permission request can safely be auto-approved in `auto_edit` mode.
/// Respects upstream `autoReview` escalations, explicit `Ask` / `force_ask` reasons, and sensitive config paths.
pub fn should_auto_approve_in_auto_edit(ctx: AutoEditCheck<'_>) -> bool {
    if ctx.is_ask_question {
        return false;
    }
    if auto_review_requires_escalation(ctx.auto_review) {
        return false;
    }
    if reason_signals_escalation(ctx.reason) {
        return false;
    }
    if extract_permission_target_paths(ctx.locations, ctx.parameters, ctx.content)
        .iter()
        .any(|p| is_sensitive_workspace_or_config_path(p))
    {
        return false;
    }

    let name_lower = ctx.tool_name.to_lowercase();
    matches!(ctx.kind, Some("edit") | Some("read") | Some("search") | Some("think") | Some("fetch"))
        || [
            "read", "write", "edit", "replace", "patch", "create", "list", "search", "grep",
            "view", "glob", "find",
        ]
        .iter()
        .any(|kw| name_lower.contains(kw))
}

/// Lexically resolves `.` and `..` path components without requiring the target to exist on disk.
fn lexically_normalize_path(path: &Path) -> Result<PathBuf, (i64, String)> {
    let mut normalized = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return Err((
                        -32602,
                        format!("Invalid path traversal outside root: {}", path.display()),
                    ));
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Ok(normalized)
}

/// Validates and resolves an ACP `fs/read_text_file` or `fs/write_text_file` path,
/// rejecting remote UNC/device paths and sensitive internal VCS/CLI-config/secret paths.
pub fn resolve_safe_acp_fs_path(
    raw_path: &str,
    workspace_dir: Option<&Path>,
    for_write: bool,
) -> Result<PathBuf, (i64, String)> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err((-32602, "Invalid params: empty path".to_string()));
    }
    if crate::commands::workspace::is_unsafe_windows_unc_or_device_path(trimmed) {
        return Err((-32602, format!("Blocked unsafe UNC or device path: {}", trimmed)));
    }
    let normalized = crate::commands::session_diff::normalize_file_uri_or_path(trimmed)
        .ok_or_else(|| (-32602, format!("Blocked unsupported URI or remote UNC path: {}", trimmed)))?;

    let raw_buf = if Path::new(&normalized).is_relative() {
        if let Some(ws_dir) = workspace_dir {
            ws_dir.join(&normalized)
        } else {
            PathBuf::from(&normalized)
        }
    } else {
        PathBuf::from(&normalized)
    };

    let path_buf = lexically_normalize_path(&raw_buf)?;
    let norm_lower = path_buf.to_string_lossy().replace('\\', "/").to_lowercase();
    let segs: Vec<&str> = norm_lower.split('/').filter(|s| !s.is_empty()).collect();

    let touches_cred_dir = segs.iter().any(|s| matches!(*s, ".ssh" | ".aws" | ".gnupg"));
    let is_oauth_creds = segs.last() == Some(&"oauth_creds.json");

    if for_write {
        let touches_git_internal = segs
            .windows(2)
            .any(|w| w[0] == ".git" && !w[1].is_empty())
            || segs.last() == Some(&".git");
        let touches_vscode_dir = segs.contains(&".vscode");
        let touches_home_config = segs.windows(2).any(|w| {
            w[0] == ".gemini"
                && matches!(w[1], "config" | "antigravity-cli" | "settings.json" | "oauth_creds.json")
        }) || touches_cred_dir;
        let touches_dotenv = segs
            .iter()
            .any(|s| *s == ".env" || s.starts_with(".env."));
        let touches_protected_json = segs.last().is_some_and(|last| {
            matches!(
                *last,
                "hooks.json" | "mcp_config.json" | "mcp.json" | "config.json" | "oauth_creds.json"
            )
        });

        if touches_git_internal
            || touches_vscode_dir
            || touches_home_config
            || touches_dotenv
            || touches_protected_json
        {
            return Err((
                -32000,
                format!("Refused direct fs/write_text_file to protected path: {}", trimmed),
            ));
        }
    } else if touches_cred_dir || is_oauth_creds {
        return Err((
            -32000,
            format!("Refused direct fs/read_text_file from protected credential path: {}", trimmed),
        ));
    }

    Ok(path_buf)
}


/// Builds the official ACP permission response JSON matching Gemini CLI's Zod schema.
/// When allowed: outcome is "selected" with a valid ToolConfirmationOutcome ("proceed_once", "proceed_always", etc.)
/// When rejected: outcome is "cancelled" (discriminated union) without an optionId.
pub fn build_permission_response_payload(
    allowed: bool,
    option_id: Option<String>,
    stored_options: Option<Vec<PermissionOption>>,
) -> Value {
    build_permission_response_with_answer(allowed, option_id, stored_options, None)
}

/// Extends [`build_permission_response_payload`] with an optional free-form answer string
/// for interactive `AskQuestion` tool prompts when provided.
pub fn build_permission_response_with_answer(
    allowed: bool,
    option_id: Option<String>,
    stored_options: Option<Vec<PermissionOption>>,
    custom_answer: Option<String>,
) -> Value {
    if !allowed {
        serde_json::json!({
            "outcome": {
                "outcome": "cancelled"
            }
        })
    } else {
        let chosen_id = if let Some(oid) = option_id {
            if let Some(ref opts) = stored_options {
                if opts.iter().any(|o| o.option_id == oid) {
                    oid
                } else {
                    match oid.as_str() {
                        "proceed_once" | "proceed_always" | "proceed_always_and_save"
                        | "proceed_always_server" | "proceed_always_tool" => oid,
                        _ => opts.iter()
                            .find(|o| o.kind.contains("allow") || o.option_id.contains("allow") || o.option_id.contains("proceed"))
                            .map(|o| o.option_id.clone())
                            .unwrap_or_else(|| "proceed_once".to_string()),
                    }
                }
            } else {
                match oid.as_str() {
                    "proceed_once" | "proceed_always" | "proceed_always_and_save"
                    | "proceed_always_server" | "proceed_always_tool" => oid,
                    _ => "proceed_once".to_string(),
                }
            }
        } else if let Some(opts) = stored_options {
            opts.iter()
                .find(|o| o.kind.contains("allow") || o.option_id.contains("allow") || o.option_id.contains("proceed"))
                .map(|o| o.option_id.clone())
                .or_else(|| opts.first().map(|o| o.option_id.clone()))
                .unwrap_or_else(|| "proceed_once".to_string())
        } else {
            "proceed_once".to_string()
        };

        let mut outcome = serde_json::Map::new();
        outcome.insert("outcome".to_string(), Value::String("selected".to_string()));
        outcome.insert("optionId".to_string(), Value::String(chosen_id));
        if let Some(ans) = custom_answer {
            let trimmed = ans.trim();
            if !trimmed.is_empty() {
                outcome.insert("answer".to_string(), Value::String(trimmed.to_string()));
            }
        }

        serde_json::json!({
            "outcome": Value::Object(outcome)
        })
    }
}


/// Resolves the canonical tool name from an ACP `permission/request` payload,
/// falling back to `_meta['gemini-cli'].mcp.tool_name` when `toolCall.name` is omitted.
pub fn extract_permission_tool_name(val: &Value, title: Option<&str>, kind: Option<&str>) -> String {
    val.pointer("/params/toolCall/name")
        .or_else(|| val.pointer("/params/tool"))
        .or_else(|| val.pointer("/params/name"))
        .or_else(|| val.pointer("/params/toolCall/_meta/gemini-cli/mcp/tool_name"))
        .and_then(|t| t.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| title.map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_string()))
        .or_else(|| kind.map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_string()))
        .unwrap_or_else(|| "Tool Execution".to_string())
}

