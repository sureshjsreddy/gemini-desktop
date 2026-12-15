use serde_json::Value;

pub fn extract_file_paths_from_acp_update(val: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    let push_path = |out: &mut Vec<String>, candidate: &str| {
        if let Some(resolved) = crate::commands::session_diff::normalize_file_uri_or_path(candidate) {
            out.push(resolved);
        }
    };

    // 0. Explicit read-only tool guard: do not extract paths for read-only tools
    for ptr in &[
        "/params/update/name",
        "/params/name",
        "/params/toolCall/name",
        "/params/tool",
    ] {
        if let Some(name) = val.pointer(ptr).and_then(|v| v.as_str()) {
            let name_lower = name.to_lowercase();
            for ro in &[
                "read_file", "read_text_file", "view_file", "grep_search", "search_files",
                "find_by_name", "list_directory", "list_dir", "dir_list", "fs/read_text_file",
                "fs/list_directory", "glob", "search",
            ] {
                if name_lower == *ro || name_lower.starts_with(ro) {
                    return Vec::new();
                }
            }
        }
    }

    // 1. Check locations
    for ptr in &[
        "/params/update/locations",
        "/params/locations",
        "/params/toolCall/locations",
    ] {
        if let Some(locs) = val.pointer(ptr).and_then(|v| v.as_array()) {
            for loc in locs {
                if let Some(uri) = loc.get("uri").and_then(|u| u.as_str()) {
                    push_path(&mut paths, uri);
                }
                if let Some(p) = loc.get("path").and_then(|p| p.as_str()) {
                    push_path(&mut paths, p);
                }
            }
        }
    }

    // 1b. Check ACP content diff blocks (e.g. edit_file multi-hunk previews)
    for ptr in &[
        "/params/update/content",
        "/params/content",
        "/params/toolCall/content",
    ] {
        if let Some(items) = val.pointer(ptr).and_then(|v| v.as_array()) {
            for item in items {
                if item.get("type").and_then(|t| t.as_str()) == Some("diff")
                    || item.get("oldText").is_some()
                    || item.get("newText").is_some()
                {
                    if let Some(p) = item.get("path").and_then(|v| v.as_str()) {
                        push_path(&mut paths, p);
                    }
                    if let Some(u) = item.get("uri").and_then(|v| v.as_str()) {
                        push_path(&mut paths, u);
                    }
                }
            }
        }
    }

    // 2. Check objects: rawInput, parameters, input, arguments
    for ptr in &[
        "/params/update/rawInput",
        "/params/update/parameters",
        "/params/update/input",
        "/params/update/arguments",
        "/params/rawInput",
        "/params/parameters",
        "/params/input",
        "/params/arguments",
        "/params/toolCall/rawInput",
        "/params/toolCall/parameters",
        "/params/toolCall/input",
        "/params/toolCall/arguments",
    ] {
        if let Some(obj) = val.pointer(ptr).and_then(|v| v.as_object()) {
            for key in &["filePath", "file_path", "path", "Path", "target_path", "targetPath", "file", "filename", "destination", "source"] {
                if let Some(f) = obj.get(*key).and_then(|v| v.as_str()) {
                    push_path(&mut paths, f);
                }
            }
        }
    }

    // 3. Check title / tool name patterns
    for ptr in &[
        "/params/update/title",
        "/params/title",
        "/params/toolCall/title",
        "/params/update/name",
        "/params/name",
    ] {
        if let Some(title) = val.pointer(ptr).and_then(|v| v.as_str()) {
            for prefix in &["writing to ", "editing ", "creating ", "overwriting ", "modifying ", "updating ", "patching ", "deleting "] {
                if let Some(idx) = title.to_lowercase().find(prefix) {
                    let cand = &title[idx + prefix.len()..];
                    let trimmed = cand.trim().trim_matches(|c| c == '`' || c == '"' || c == '\'' || c == '.' || c == ':');
                    if !trimmed.is_empty() {
                        push_path(&mut paths, trimmed);
                    }
                }
            }
        }
    }

    paths.sort();
    paths.dedup();
    paths
}


/// Detects and strips internal Gemini CLI control tags like `[MODE_UPDATE] <mode>`
/// from incoming text deltas while extracting the reported mode.
pub fn sanitize_acp_delta(delta: &str) -> (String, Option<String>) {
    if !delta.contains("[MODE_UPDATE]") {
        return (delta.to_string(), None);
    }

    let mut detected_mode = None;
    let mut cleaned_lines = Vec::new();

    for line in delta.lines() {
        if let Some(idx) = line.find("[MODE_UPDATE]") {
            let after = &line[idx + "[MODE_UPDATE]".len()..];
            let trimmed = after.trim_start();
            let mode_token = if let Some(space_idx) = trimmed.find(|c: char| c.is_whitespace()) {
                &trimmed[..space_idx]
            } else {
                trimmed
            };
            if !mode_token.is_empty() {
                detected_mode = Some(mode_token.to_string());
            }

            let before = &line[..idx];
            let after_mode = if let Some(space_idx) = trimmed.find(|c: char| c.is_whitespace()) {
                &trimmed[space_idx..]
            } else {
                ""
            };
            let rebuilt = format!("{}{}", before, after_mode);
            if !rebuilt.trim().is_empty() {
                cleaned_lines.push(rebuilt);
            }
        } else {
            cleaned_lines.push(line.to_string());
        }
    }

    let mut clean_str = cleaned_lines.join("\n");

    // Also strip inline if [MODE_UPDATE] wasn't separated by newlines
    while let Some(idx) = clean_str.find("[MODE_UPDATE]") {
        let after = &clean_str[idx + "[MODE_UPDATE]".len()..];
        let trimmed = after.trim_start();
        let rest = if let Some(space_idx) = trimmed.find(|c: char| c.is_whitespace()) {
            &trimmed[space_idx..]
        } else {
            ""
        };
        clean_str = format!("{}{}", &clean_str[..idx], rest);
    }

    (clean_str, detected_mode)
}

/// Splits upstream Gemini CLI retry status notices (`[Retry ...]`) emitted on `agent_thought_chunk`
/// from real reasoning text so retries can surface prominently outside collapsed thinking.
pub fn split_acp_retry_from_thought(text: &str) -> (Option<String>, String) {
    if !text.contains("[Retry") && !text.contains("[retry") {
        return (None, text.to_string());
    }

    let mut latest_retry: Option<String> = None;
    let mut kept_lines: Vec<&str> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("[retry ") || lower.starts_with("[retry:") {
            let clean = trimmed
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(trimmed)
                .trim();
            if !clean.is_empty() {
                latest_retry = Some(clean.to_string());
            }
        } else {
            kept_lines.push(line);
        }
    }

    let remaining = kept_lines.join("\n");
    (latest_retry, remaining)
}


/// Robustly extracts readable text content from any ACP JSON payload:
/// strings, objects with text/content/delta/output/message, or arrays of ContentBlocks.
pub fn extract_acp_text(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Array(arr) => {
            let mut pieces = Vec::new();
            for item in arr {
                let piece = extract_acp_text(item);
                if !piece.is_empty() {
                    pieces.push(piece);
                }
            }
            pieces.join("")
        }
        Value::Object(obj) => {
            // Check direct "text" property
            if let Some(text_val) = obj.get("text") {
                let extracted = extract_acp_text(text_val);
                if !extracted.is_empty() {
                    return extracted;
                }
            }
            // Check "delta" property (e.g. streaming delta)
            if let Some(delta_val) = obj.get("delta") {
                let extracted = extract_acp_text(delta_val);
                if !extracted.is_empty() {
                    return extracted;
                }
            }
            // Check "content" property (content block, string, or array of content blocks)
            if let Some(content_val) = obj.get("content") {
                let extracted = extract_acp_text(content_val);
                if !extracted.is_empty() {
                    return extracted;
                }
            }
            // Check "output" property
            if let Some(output_val) = obj.get("output") {
                let extracted = extract_acp_text(output_val);
                if !extracted.is_empty() {
                    return extracted;
                }
            }
            // Check "message" property
            if let Some(msg_val) = obj.get("message") {
                let extracted = extract_acp_text(msg_val);
                if !extracted.is_empty() {
                    return extracted;
                }
            }
            // Check plan "entries" property
            if let Some(entries) = obj.get("entries").and_then(|e| e.as_array()) {
                let mut pieces = Vec::new();
                for entry in entries {
                    let piece = extract_acp_text(entry);
                    if !piece.is_empty() {
                        pieces.push(format!("- {}\n", piece));
                    }
                }
                if !pieces.is_empty() {
                    return pieces.join("");
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

/// Prunes verbose raw terminal output deterministically using a head+tail strategy.
/// When output exceeds max_bytes, preserves initial command startup and trailing results/errors,
/// inserting a clear reduction notice to protect LLM context windows from exhaustion.
pub fn prune_terminal_output(raw: &str, max_bytes: usize) -> (String, bool) {
    if raw.len() <= max_bytes {
        return (raw.to_string(), false);
    }

    let lines: Vec<&str> = raw.lines().collect();
    if lines.len() <= 60 {
        // Line count is small, perform safe byte-level cut
        let mut end = max_bytes;
        while end > 0 && !raw.is_char_boundary(end) {
            end -= 1;
        }
        let truncated = &raw[..end];
        return (
            format!("{}\n\n... [Output truncated ({} bytes) for context efficiency] ...", truncated, raw.len()),
            true,
        );
    }

    let head_lines = 25;
    let tail_lines = 40;
    if lines.len() <= head_lines + tail_lines {
        let mut end = max_bytes.min(raw.len());
        while end > 0 && !raw.is_char_boundary(end) {
            end -= 1;
        }
        let truncated = &raw[..end];
        return (
            format!("{}\n\n... [Output truncated ({} bytes)] ...", truncated, raw.len()),
            true,
        );
    }

    let omitted_count = lines.len() - (head_lines + tail_lines);
    let head = lines[..head_lines].join("\n");
    let tail = lines[lines.len() - tail_lines..].join("\n");

    let pruned = format!(
        "{}\n\n... [Deterministic Context Reduction: {} intermediate lines omitted to prevent prompt drift] ...\n\n{}",
        head, omitted_count, tail
    );

    (pruned, true)
}

/// Extracts a semantic, human-friendly title from a tool execution event.
/// If `title` is a machine identifier like "call_0" or "tool", inspects `parameters`
/// (e.g. `toolSummary`, `CommandLine`, `Path`, `query`) to infer a clear description.
pub fn resolve_human_friendly_tool_title(
    tool_name: &str,
    raw_title: &str,
    params: Option<&Value>,
) -> String {
    let t_name_lower = tool_name.to_lowercase();
    let title_trimmed = raw_title.trim();

    // Check if raw_title is meaningful and not a machine-generated ID
    let is_machine_id = title_trimmed.is_empty()
        || title_trimmed == "tool"
        || title_trimmed.starts_with("call_")
        || title_trimmed.starts_with("tool-")
        || title_trimmed.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '_');

    // 1. If params provides a human-written toolSummary, summary, or description, use it!
    if let Some(p) = params {
        if let Some(summary) = p.get("toolSummary")
            .or_else(|| p.get("summary"))
            .or_else(|| p.get("description"))
            .and_then(|s| s.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            return summary.to_string();
        }

        // 2. Command tools: extract CommandLine or command
        if t_name_lower.contains("terminal")
            || t_name_lower.contains("command")
            || t_name_lower.contains("bash")
            || t_name_lower.contains("shell")
            || t_name_lower.contains("exec")
        {
            if let Some(cmd) = p.get("CommandLine")
                .or_else(|| p.get("command"))
                .or_else(|| p.get("cmd"))
                .and_then(|s| s.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                let first_line = cmd.lines().next().unwrap_or(cmd).trim();
                return crate::commands::truncate_utf8_with_ellipsis(first_line, 60);
            }
        }

        // 3. File read / write / edit tools: extract Path
        if t_name_lower.contains("read")
            || t_name_lower.contains("write")
            || t_name_lower.contains("edit")
            || t_name_lower.contains("patch")
            || t_name_lower.contains("view")
            || t_name_lower.contains("file")
        {
            if let Some(path) = p.get("Path")
                .or_else(|| p.get("path"))
                .or_else(|| p.get("file_path"))
                .or_else(|| p.get("filePath"))
                .and_then(|s| s.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                let normalized = path.replace('\\', "/");
                let display_path = if let Some(idx) = normalized.find("/src") {
                    &normalized[idx + 1..]
                } else if let Some(idx) = normalized.find("/knowledge") {
                    &normalized[idx + 1..]
                } else {
                    let parts: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
                    if parts.len() > 2 {
                        let joined = format!("{}/{}", parts[parts.len() - 2], parts[parts.len() - 1]);
                        return joined;
                    } else {
                        &normalized
                    }
                };
                return display_path.to_string();
            }
        }

        // 4. Search / Grep tools: extract query or pattern
        if t_name_lower.contains("search")
            || t_name_lower.contains("grep")
            || t_name_lower.contains("find")
        {
            if let Some(q) = p.get("query")
                .or_else(|| p.get("Pattern"))
                .or_else(|| p.get("pattern"))
                .and_then(|s| s.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                let display_q = crate::commands::truncate_utf8_with_ellipsis(q, 50);
                return format!("\"{}\"", display_q);
            }
        }

        // 5. MCP tools: extract ToolName
        if t_name_lower.contains("mcp") {
            if let Some(tool) = p.get("ToolName").or_else(|| p.get("tool_name")).and_then(|s| s.as_str()) {
                return format!("MCP: {}", tool);
            }
        }

        // 6. Subagent & Swarm orchestration tools
        if matches!(
            t_name_lower.as_str(),
            "invoke_subagent" | "define_subagent" | "manage_subagents" | "send_message" | "swarm" | "run_workflow"
        ) || t_name_lower.contains("subagent")
        {
            if t_name_lower == "swarm" {
                let action = p.get("action").and_then(|v| v.as_str()).unwrap_or("").trim();
                let worker = p.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
                let title = p.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
                if !worker.is_empty() && !action.is_empty() {
                    return format!("Swarm {}: @{}", action, worker);
                }
                if !title.is_empty() {
                    return format!("Swarm: {}", crate::commands::truncate_utf8_with_ellipsis(title, 44));
                }
                if !action.is_empty() {
                    return format!("Swarm: {}", action);
                }
            }
            if t_name_lower == "send_message" {
                if let Some(recipient) = p.get("Recipient").or_else(|| p.get("recipient")).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                    return format!("Message -> {}", crate::commands::truncate_utf8_with_ellipsis(recipient, 36));
                }
            }
            let role = p.get("Role").or_else(|| p.get("role")).or_else(|| p.get("Name")).or_else(|| p.get("name")).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty());
            let type_name = p.get("TypeName").or_else(|| p.get("type")).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty());
            match (role, type_name) {
                (Some(r), Some(t)) => {
                    return format!("{} ({})", crate::commands::truncate_utf8_with_ellipsis(r, 36), t);
                }
                (Some(r), None) => {
                    return crate::commands::truncate_utf8_with_ellipsis(r, 48);
                }
                (None, Some(t)) => {
                    return format!("Subagent: {}", t);
                }
                _ => {}
            }
        }
    }

    // If raw_title is not a machine ID, use it!
    if !is_machine_id {
        return title_trimmed.to_string();
    }

    // Fallback: format clean readable tool name
    match t_name_lower.as_str() {
        "run_command" | "run_shell_command" | "terminal" | "exec" => "Terminal Command".to_string(),
        "read_file" | "view_file" | "fs/read_text_file" => "Read File".to_string(),
        "edit_file" | "write_file" | "fs/write_text_file" => "Edit File".to_string(),
        "search_files" | "grep_search" | "find_by_name" => "Search Files".to_string(),
        "invoke_subagent" => "Invoke Subagent".to_string(),
        "define_subagent" => "Define Subagent".to_string(),
        "manage_subagents" => "Manage Subagents".to_string(),
        "send_message" => "Agent Message".to_string(),
        "swarm" => "Swarm Coordinator".to_string(),
        "run_workflow" => "Run Workflow".to_string(),
        _ => {
            if !tool_name.is_empty() && tool_name != "tool" {
                tool_name.replace('_', " ")
            } else {
                "Task Step".to_string()
            }
        }
    }
}

/// Generates a clean, 1-line human-readable summary for tool execution telemetry.
pub fn generate_concise_tool_summary(
    tool_name: &str,
    title: &str,
    status: &str,
    error: Option<&str>,
    _raw_output: Option<&str>,
) -> String {
    let t_name_lower = tool_name.to_lowercase();
    let title_clean = title.trim();

    if status == "failed" {
        if let Some(err) = error {
            let first_err_line = err.lines().next().unwrap_or("error").trim();
            if !first_err_line.is_empty() {
                return format!("❌ Failed: {} ({})", title_clean, first_err_line);
            }
        }
        return format!("❌ Failed: {}", title_clean);
    }

    if status == "in_progress" || status == "pending" {
        return format!("⚙️ Running: {}", title_clean);
    }

    // Status is completed
    if t_name_lower.contains("terminal") || t_name_lower.contains("bash") || t_name_lower.contains("command") || t_name_lower.contains("exec") {
        return format!("✅ Ran: {}", title_clean);
    }

    if t_name_lower.contains("edit") || t_name_lower.contains("write") || t_name_lower.contains("replace") || t_name_lower.contains("patch") {
        return format!("✏️ Edited: {}", title_clean);
    }

    if t_name_lower.contains("read") || t_name_lower.contains("view") {
        return format!("📖 Read: {}", title_clean);
    }

    if t_name_lower.contains("search") || t_name_lower.contains("grep") || t_name_lower.contains("find") || t_name_lower.contains("list") {
        return format!("🔍 Searched: {}", title_clean);
    }

    if matches!(
        t_name_lower.as_str(),
        "invoke_subagent" | "define_subagent" | "manage_subagents" | "swarm" | "run_workflow"
    ) || t_name_lower.contains("subagent")
    {
        return format!("🤖 Subagent: {}", title_clean);
    }

    format!("✅ Completed: {}", title_clean)
}

/// Formats a single ACP diff content object (`{ type: "diff", path, oldText, newText }`)
/// into a readable unified-style snippet when conversational text is absent.
fn format_acp_diff_block(val: &Value) -> Option<String> {
    let obj = val.as_object()?;
    let is_diff = obj.get("type").and_then(|v| v.as_str()) == Some("diff")
        || obj.contains_key("oldText")
        || obj.contains_key("newText")
        || obj.contains_key("old_text")
        || obj.contains_key("new_text");
    if !is_diff {
        return None;
    }

    let path = obj.get("path").and_then(|v| v.as_str()).unwrap_or("file");
    let old_text = obj
        .get("oldText")
        .or_else(|| obj.get("old_text"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let new_text = obj
        .get("newText")
        .or_else(|| obj.get("new_text"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let mut lines = Vec::new();
    lines.push(format!("--- a/{}", path));
    lines.push(format!("+++ b/{}", path));
    for l in old_text.lines() {
        lines.push(format!("-{}", l));
    }
    for l in new_text.lines() {
        lines.push(format!("+{}", l));
    }
    Some(lines.join("\n"))
}

/// Extracts error details ONLY when a `tool_call_update` represents a failed execution,
/// preventing successful MCP or file-read outputs in `content` from being treated as errors.
pub fn extract_tool_call_error(val: &Value, status: &str) -> Option<String> {
    if status != "failed" {
        return None;
    }

    val.pointer("/params/update/error")
        .and_then(|v| {
            v.as_str()
                .map(|s| s.to_string())
                .or_else(|| v.get("message").and_then(|m| m.as_str()).map(|s| s.to_string()))
        })
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            val.pointer("/params/update/content/0/content/text")
                .or_else(|| val.pointer("/params/update/content/text"))
                .and_then(|t| t.as_str())
                .map(|s| s.to_string())
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| {
            val.pointer("/params/update/content")
                .map(extract_acp_text)
                .filter(|s| !s.trim().is_empty())
        })
}

/// Extracts human-readable output from `tool_call_update` across `content`, `output`, `rawOutput`,
/// `result`, and optional ACP `diff` content blocks.
pub fn extract_tool_call_output_text(val: &Value) -> Option<String> {
    if let Some(s) = val
        .pointer("/params/update/content")
        .or_else(|| val.pointer("/params/update/output"))
        .or_else(|| val.pointer("/params/update/rawOutput"))
        .or_else(|| val.pointer("/params/update/result"))
        .map(extract_acp_text)
        .filter(|s| !s.is_empty())
    {
        return Some(s);
    }

    if let Some(content_val) = val.pointer("/params/update/content") {
        if let Some(arr) = content_val.as_array() {
            let diffs: Vec<String> = arr.iter().filter_map(format_acp_diff_block).collect();
            if !diffs.is_empty() {
                return Some(diffs.join("\n\n"));
            }
        } else if let Some(single) = format_acp_diff_block(content_val) {
            return Some(single);
        }
    }

    None
}

/// Formats a PowerShell `-Command` string safely for ACP `terminal/create` requests.
/// When explicit `args` are passed, quotes executable and arguments with single quotes via `&`.
pub fn build_acp_terminal_command_line(cmd: &str, args: Option<&[Value]>) -> String {
    let ps_quote = |s: &str| -> String {
        format!("'{}'", s.replace('\'', "''"))
    };
    let str_args: Vec<&str> = args
        .unwrap_or(&[])
        .iter()
        .filter_map(|a| a.as_str())
        .collect();

    if str_args.is_empty() {
        return cmd.to_string();
    }

    let mut parts = Vec::with_capacity(str_args.len() + 2);
    parts.push("&".to_string());
    parts.push(ps_quote(cmd));
    for arg in str_args {
        parts.push(ps_quote(arg));
    }
    parts.join(" ")
}

