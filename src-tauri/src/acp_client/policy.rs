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

fn strip_trailing_line_col_suffix(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some((prefix, last_seg)) = trimmed.rsplit_once(['/', '\\']) {
        if let Some((head, tail)) = strip_line_col_from_segment(last_seg) {
            let _ = tail;
            let keep_len = prefix.len() + 1 + head.len();
            return &trimmed[..keep_len];
        }
        return trimmed;
    }
    if let Some((head, _)) = strip_line_col_from_segment(trimmed) {
        return head;
    }
    trimmed
}

fn strip_line_col_from_segment(seg: &str) -> Option<(&str, &str)> {
    // Strip optional drive prefix when scanning for trailing :line[:col]
    let start_idx = if seg.len() >= 2 && seg.as_bytes()[0].is_ascii_alphabetic() && seg.as_bytes()[1] == b':' {
        2
    } else {
        0
    };
    let rest = &seg[start_idx..];
    let first_colon = rest.find(':')?;
    let suffix = &rest[first_colon + 1..];
    if suffix.is_empty() {
        return None;
    }
    // Accept only :line or :line:col purely composed of ASCII digits (e.g. file.ts:42 or file.ts:42:10)
    let mut parts = suffix.split(':');
    let p1 = parts.next().unwrap_or("");
    let p2 = parts.next();
    if parts.next().is_some() {
        return None;
    }
    if !p1.is_empty()
        && p1.chars().all(|c| c.is_ascii_digit())
        && p2.is_none_or(|col| !col.is_empty() && col.chars().all(|c| c.is_ascii_digit()))
    {
        let split_at = start_idx + first_colon;
        Some((&seg[..split_at], suffix))
    } else {
        None
    }
}

/// Returns `true` when `raw` references a sensitive secret, VCS internal, CLI/IDE configuration path,
/// or unsafe Windows path construct (UNC/device path, NTFS ADS, reserved DOS device name, trailing dots/spaces).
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
    let candidate_for_segment_check = strip_trailing_line_col_suffix(&resolved);
    if crate::commands::workspace::has_unsafe_windows_path_segment(candidate_for_segment_check) {
        return true;
    }
    let normalized = candidate_for_segment_check.replace('\\', "/").to_lowercase();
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

fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{}", rest));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

/// Resolves symlinks/junctions for existing targets or their deepest existing ancestor,
/// preserving non-existent tail components for new-file write checks.
fn canonicalize_best_effort(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return std::fs::canonicalize(path).ok();
    }
    let mut cur = path;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while let Some(name) = cur.file_name() {
        tail.push(name.to_os_string());
        let Some(parent) = cur.parent() else {
            break;
        };
        if parent.exists() {
            let mut resolved = std::fs::canonicalize(parent).ok()?;
            for part in tail.iter().rev() {
                resolved.push(part);
            }
            return Some(resolved);
        }
        cur = parent;
    }
    None
}

fn check_protected_fs_path(path_buf: &Path, for_write: bool, raw_label: &str) -> Result<(), (i64, String)> {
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
                format!("Refused direct fs/write_text_file to protected path: {}", raw_label),
            ));
        }
    } else if touches_cred_dir || is_oauth_creds {
        return Err((
            -32000,
            format!("Refused direct fs/read_text_file from protected credential path: {}", raw_label),
        ));
    }

    Ok(())
}

/// Validates and resolves an ACP `fs/read_text_file` or `fs/write_text_file` path,
/// rejecting remote UNC/device paths, Windows ADS/reserved DOS device names, symlink/junction escapes,
/// and sensitive internal VCS/CLI-config/secret paths.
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
    if crate::commands::workspace::has_unsafe_windows_path_segment(&normalized) {
        return Err((
            -32602,
            format!("Blocked unsafe Windows path, reserved device name, or ADS: {}", trimmed),
        ));
    }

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
    check_protected_fs_path(&path_buf, for_write, trimmed)?;

    if let Some(canon_target) = canonicalize_best_effort(&path_buf) {
        let canon_check = strip_windows_verbatim_prefix(&canon_target);
        if crate::commands::workspace::is_unsafe_windows_unc_or_device_path(&canon_check.to_string_lossy())
            || crate::commands::workspace::has_unsafe_windows_path_segment(&canon_check.to_string_lossy())
        {
            return Err((-32602, format!("Blocked unsafe canonical target: {}", trimmed)));
        }
        check_protected_fs_path(&canon_check, for_write, trimmed)?;

        if let Some(ws_dir) = workspace_dir {
            if let Ok(canon_ws) = std::fs::canonicalize(ws_dir) {
                let lex_ws = lexically_normalize_path(ws_dir).unwrap_or_else(|_| ws_dir.to_path_buf());
                if path_buf.starts_with(&lex_ws) && !canon_target.starts_with(&canon_ws) {
                    return Err((
                        -32000,
                        format!("Refused symlink escape outside workspace: {}", trimmed),
                    ));
                }
            }
        }
    }

    Ok(path_buf)
}


fn is_persistent_allow_option(opt: &PermissionOption) -> bool {
    let id_lower = opt.option_id.to_lowercase();
    let kind_lower = opt.kind.to_lowercase();
    if kind_lower.contains("reject") || id_lower.contains("cancel") || id_lower.contains("deny") {
        return false;
    }
    kind_lower == "allow_always"
        || id_lower.starts_with("proceed_always")
        || id_lower.contains("always")
}

fn is_root_or_wildcard_path(raw: &str) -> bool {
    let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'' || c == '`');
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.contains('*') || trimmed.contains('?') {
        return true;
    }
    let resolved = crate::commands::session_diff::normalize_file_uri_or_path(trimmed)
        .unwrap_or_else(|| trimmed.to_string());
    let norm = resolved.replace('\\', "/");
    let no_trail = norm.trim_end_matches('/');
    // '/', '\\', 'C:', 'C:/', '~', '.' alone
    norm == "/"
        || no_trail.is_empty()
        || no_trail == "~"
        || (no_trail.len() == 2 && no_trail.as_bytes()[0].is_ascii_alphabetic() && no_trail.as_bytes()[1] == b':')
}

fn is_mutating_or_exec_tool(tool_name: &str, kind: Option<&str>) -> bool {
    let name_lower = tool_name.to_lowercase();
    matches!(kind, Some("edit") | Some("delete") | Some("execute"))
        || [
            "write",
            "edit",
            "replace",
            "patch",
            "create",
            "delete",
            "remove",
            "run_command",
            "execute",
            "shell",
            "bash",
            "powershell",
            "terminal",
        ]
        .iter()
        .any(|kw| name_lower.contains(kw))
}

fn extract_shell_command_param(parameters: &Value) -> Option<&str> {
    let obj = parameters.as_object()?;
    for key in ["CommandLine", "commandLine", "command", "cmd", "script"] {
        if let Some(s) = obj.get(key).and_then(|v| v.as_str()) {
            return Some(s);
        }
    }
    None
}

fn has_malformed_or_wildcard_command(parameters: &Value) -> bool {
    let Some(cmd_raw) = extract_shell_command_param(parameters) else {
        return false;
    };
    let trimmed = cmd_raw.trim();
    if trimmed.is_empty() || trimmed == "*" || trimmed == "**" || trimmed == "?" {
        return true;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    // Wildcard prefix/catch-all patterns like `git *`, `npm *`, `sh * *`
    tokens.iter().any(|t| matches!(*t, "*" | "**" | "?"))
}

const DANGEROUS_INLINE_ENV_VARS: &[&str] = &[
    "HGMERGE",
    "HG",
    "CHGHG",
    "P4MERGE",
    "P4EDITOR",
    "P4PAGER",
    "P4CONFIG",
    "DIFF",
    "MERGE",
    "PWD",
    "PYTHONUSERBASE",
    "PYTHONEXECUTABLE",
    "PYTHONBREAKPOINT",
    "RUNFILES_DIR",
    "JAVABIN",
    "JVM_FLAGS",
];

fn has_dangerous_inline_env_override(parameters: &Value) -> bool {
    let Some(cmd_raw) = extract_shell_command_param(parameters) else {
        return false;
    };
    for token in cmd_raw.split_whitespace() {
        let stripped = token.trim_start_matches(['\'', '"', '(']);
        if let Some((key, _val)) = stripped.split_once('=') {
            let clean_key = key.strip_prefix("$env:").unwrap_or(key).to_ascii_uppercase();
            if DANGEROUS_INLINE_ENV_VARS.contains(&clean_key.as_str()) {
                return true;
            }
        }
    }
    false
}

/// Returns `true` when persistent `"Always allow"` grants must be disallowed for this prompt
/// (escalations, `force_ask`, sensitive/root/wildcard paths, wildcard shell rules, dangerous inline env overrides, or `AskQuestion`).
pub fn permission_restricts_persistent_grants(ctx: &AutoEditCheck<'_>) -> bool {
    if ctx.is_ask_question
        || auto_review_requires_escalation(ctx.auto_review)
        || reason_signals_escalation(ctx.reason)
    {
        return true;
    }
    let paths = extract_permission_target_paths(ctx.locations, ctx.parameters, ctx.content);
    if paths
        .iter()
        .any(|p| is_sensitive_workspace_or_config_path(p) || is_root_or_wildcard_path(p))
    {
        return true;
    }
    let is_exec = matches!(ctx.kind, Some("execute"))
        || ["run_command", "execute", "shell", "bash", "powershell", "terminal"]
            .iter()
            .any(|kw| ctx.tool_name.to_lowercase().contains(kw));
    if is_exec
        && (has_malformed_or_wildcard_command(ctx.parameters)
            || has_dangerous_inline_env_override(ctx.parameters))
    {
        return true;
    }
    false
}

/// Strips unsafe persistent `"Always allow"` options from an ACP permission prompt,
/// also rejecting `read_file`-scoped persistent options when the tool performs writes/executions,
/// while ensuring at least one one-time `"Allow once"` option remains when needed.
pub fn filter_permission_options_for_request(
    options: Vec<PermissionOption>,
    ctx: &AutoEditCheck<'_>,
) -> (Vec<PermissionOption>, bool) {
    let restrict_all_persistent = permission_restricts_persistent_grants(ctx);
    let is_write_or_exec = is_mutating_or_exec_tool(ctx.tool_name, ctx.kind);
    let mut stripped_any = false;
    let mut filtered = Vec::with_capacity(options.len());

    for opt in options {
        if is_persistent_allow_option(&opt) {
            let opt_lower = format!("{} {}", opt.option_id, opt.name).to_lowercase();
            let read_scoped_on_write = is_write_or_exec
                && (opt_lower.contains("read_file") || opt_lower.contains("allow reading"));
            if restrict_all_persistent || read_scoped_on_write {
                stripped_any = true;
                continue;
            }
        }
        filtered.push(opt);
    }

    if stripped_any
        && !filtered
            .iter()
            .any(|o| !is_persistent_allow_option(o) && (o.kind.contains("allow") || o.option_id.starts_with("proceed_")))
    {
        filtered.insert(
            0,
            PermissionOption {
                option_id: "proceed_once".to_string(),
                name: "Allow once".to_string(),
                kind: "allow_once".to_string(),
            },
        );
    }

    (filtered, stripped_any)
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
                    // When stored_options were explicitly filtered/stored, never accept an unlisted proceed_always* id
                    match oid.as_str() {
                        "proceed_once" => oid,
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


/// Extracts optional requesting subagent label from ACP permission metadata (`agy 1.6.2+`).
pub fn extract_requesting_subagent(val: &Value) -> Option<String> {
    for ptr in [
        "/params/toolCall/_meta/antigravity/subagent",
        "/params/toolCall/_meta/antigravity/subagentRole",
        "/params/toolCall/_meta/antigravity/subagentName",
        "/params/_meta/antigravity/subagent",
        "/params/_meta/antigravity/subagentRole",
        "/params/_meta/antigravity/subagentName",
        "/params/subagent",
        "/params/requestingSubagent",
    ] {
        if let Some(v) = val.pointer(ptr) {
            if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                return Some(s.to_string());
            }
            if let Some(obj) = v.as_object() {
                let role = obj.get("role").or_else(|| obj.get("name")).and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty());
                let ty = obj.get("type").or_else(|| obj.get("typeName")).and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty());
                match (ty, role) {
                    (Some(t), Some(r)) => return Some(format!("{}: {}", t, r)),
                    (Some(t), None) => return Some(t.to_string()),
                    (None, Some(r)) => return Some(r.to_string()),
                    (None, None) => {}
                }
            }
        }
    }
    None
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

