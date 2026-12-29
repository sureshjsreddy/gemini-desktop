use crate::commands::AppState;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::State;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceFileEntry {
    pub name: String,
    pub relative_path: String,
    pub is_dir: bool,
    pub extension: Option<String>,
}

const IGNORED_WORKSPACE_NAMES: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "build",
    "dist",
    ".svelte-kit",
    ".vscode",
    ".idea",
    "__pycache__",
    ".next",
    ".turbo",
    "vendor",
];

fn entry_is_dir(entry: &std::fs::DirEntry, path: &Path) -> bool {
    match entry.file_type() {
        Ok(ft) if ft.is_dir() => true,
        Ok(ft) if ft.is_symlink() => path.is_dir(),
        Ok(_) => false,
        Err(_) => path.is_dir(),
    }
}

#[tauri::command]
pub async fn read_workspace_dir(
    state: State<'_, AppState>,
    workspace_id: String,
    relative_path: Option<String>,
) -> Result<Vec<WorkspaceFileEntry>, String> {
    let ws = state
        .db
        .get_workspace(&workspace_id)?
        .ok_or_else(|| "Workspace not found".to_string())?;

    let root = PathBuf::from(&ws.path);
    tokio::task::spawn_blocking(move || read_workspace_dir_internal(&root, relative_path.as_deref()))
        .await
        .map_err(|e| format!("Failed to read workspace directory: {}", e))?
}

pub fn read_workspace_dir_internal(
    root: &std::path::Path,
    relative_path: Option<&str>,
) -> Result<Vec<WorkspaceFileEntry>, String> {
    if !root.exists() || !root.is_dir() {
        return Ok(Vec::new());
    }

    let target_dir = if let Some(rel) = relative_path {
        let clean_rel = rel.trim().trim_start_matches('/').trim_start_matches('\\');
        if clean_rel.is_empty() {
            root.to_path_buf()
        } else {
            let rel_path = Path::new(clean_rel);
            if rel_path.is_absolute()
                || rel_path
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir))
            {
                return Err("Access denied: path outside workspace root".to_string());
            }
            let candidate = root.join(rel_path);
            if let (Ok(can_cand), Ok(can_root)) = (candidate.canonicalize(), root.canonicalize()) {
                if !can_cand.starts_with(&can_root) {
                    return Err("Access denied: path outside workspace root".to_string());
                }
            }
            candidate
        }
    } else {
        root.to_path_buf()
    };

    if !target_dir.exists() || !target_dir.is_dir() {
        return Ok(Vec::new());
    }

    let read_dir = match std::fs::read_dir(&target_dir) {
        Ok(rd) => rd,
        Err(e) => return Err(format!("Failed to read directory: {}", e)),
    };

    let mut entries = Vec::new();

    for entry in read_dir.flatten() {
        let path = entry.path();
        let file_name = match entry.file_name().into_string() {
            Ok(s) => s,
            Err(_) => continue,
        };

        if IGNORED_WORKSPACE_NAMES.iter().any(|&ign| ign.eq_ignore_ascii_case(&file_name)) {
            continue;
        }

        let is_dir = entry_is_dir(&entry, &path);
        let relative = match path.strip_prefix(root) {
            Ok(p) => p.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };

        let extension = if is_dir {
            None
        } else {
            path.extension().and_then(|e| e.to_str()).map(|s| s.to_string())
        };

        entries.push(WorkspaceFileEntry {
            name: file_name,
            relative_path: relative,
            is_dir,
            extension,
        });
    }

    // Sort: directories first (alphabetical case-insensitive), then files (alphabetical case-insensitive)
    entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase()));

    Ok(entries)
}

#[tauri::command]
pub fn cancel_workspace_search(state: State<'_, AppState>) {
    state.search_generation.fetch_add(1, Ordering::SeqCst);
}

#[tauri::command]
pub async fn search_workspace_files(
    state: State<'_, AppState>,
    workspace_id: String,
    query: String,
    max_results: Option<usize>,
) -> Result<Vec<WorkspaceFileEntry>, String> {
    let ws = state
        .db
        .get_workspace(&workspace_id)?
        .ok_or_else(|| "Workspace not found".to_string())?;

    let root = PathBuf::from(&ws.path);
    if !root.exists() || !root.is_dir() {
        return Ok(Vec::new());
    }

    let trimmed = query.trim().to_string();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let search_gen = state.search_generation.clone();
    let current_id = search_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let limit = max_results.unwrap_or(100);

    tokio::task::spawn_blocking(move || {
        search_workspace_files_internal(&root, &trimmed, limit, Some((&search_gen, current_id)))
    })
    .await
    .map_err(|e| format!("Search task failed: {}", e))?
}

pub fn search_workspace_files_internal(
    root: &std::path::Path,
    query: &str,
    max_results: usize,
    cancellation: Option<(&Arc<AtomicU64>, u64)>,
) -> Result<Vec<WorkspaceFileEntry>, String> {
    if !root.exists() || !root.is_dir() {
        return Ok(Vec::new());
    }

    let q_lower = query.to_lowercase();
    let q_norm = q_lower.replace('\\', "/");
    let match_rel_path = q_norm.contains('/');
    let mut entries = Vec::new();
    walk_search_dir(root, root, &q_norm, match_rel_path, 0, 10, max_results, cancellation, &mut entries);

    entries.sort_by_cached_key(|e| e.name.to_lowercase());
    Ok(entries)
}

fn walk_search_dir(
    root: &std::path::Path,
    current: &std::path::Path,
    query_lower: &str,
    match_rel_path: bool,
    depth: usize,
    max_depth: usize,
    max_results: usize,
    cancellation: Option<(&Arc<AtomicU64>, u64)>,
    out: &mut Vec<WorkspaceFileEntry>,
) {
    if depth > max_depth || out.len() >= max_results {
        return;
    }

    // Abort traversal if cancelled or superseded by newer search
    if let Some((generation, id)) = cancellation {
        if generation.load(Ordering::Relaxed) != id {
            return;
        }
    }

    let read_dir = match std::fs::read_dir(current) {
        Ok(rd) => rd,
        Err(_) => return,
    };

    let mut subdirs = Vec::new();

    for entry in read_dir.flatten() {
        if let Some((generation, id)) = cancellation {
            if generation.load(Ordering::Relaxed) != id {
                return;
            }
        }

        let path = entry.path();
        let file_name = match entry.file_name().into_string() {
            Ok(s) => s,
            Err(_) => continue,
        };

        if IGNORED_WORKSPACE_NAMES.iter().any(|&ign| ign.eq_ignore_ascii_case(&file_name)) {
            continue;
        }

        let is_dir = entry_is_dir(&entry, &path);
        if is_dir {
            subdirs.push(path);
        } else {
            let relative = match path.strip_prefix(root) {
                Ok(p) => p.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };

            // Plain queries match strictly against file_name to avoid folder-name noise;
            // path-qualified queries containing '/' match against relative_path.
            let is_match = if match_rel_path {
                relative.to_lowercase().contains(query_lower)
            } else {
                file_name.to_lowercase().contains(query_lower)
            };

            if is_match {
                let extension = path.extension().and_then(|e| e.to_str()).map(|s| s.to_string());
                out.push(WorkspaceFileEntry {
                    name: file_name,
                    relative_path: relative,
                    is_dir: false,
                    extension,
                });
            }

            if out.len() >= max_results {
                return;
            }
        }
    }

    for subdir in subdirs {
        walk_search_dir(root, &subdir, query_lower, match_rel_path, depth + 1, max_depth, max_results, cancellation, out);
        if out.len() >= max_results {
            return;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspacePathValidation {
    pub is_valid: bool,
    pub exists: bool,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceContextProbe {
    pub validation: WorkspacePathValidation,
    pub suggested_name: String,
    pub has_git: bool,
    pub has_gemini_md: bool,
    pub has_agents_md: bool,
    pub has_gemini_skills: bool,
    pub has_agents_skills: bool,
    #[serde(default)]
    pub has_dot_agent: bool,
    #[serde(default)]
    pub has_global_agents_skills: bool,
    #[serde(default)]
    pub has_global_gemini_skills: bool,
    pub detected_stack: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgyAgentPersona {
    pub name: String,
    pub description: Option<String>,
    pub source: String,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub subagent: Option<bool>,
    #[serde(default)]
    pub main_agent: Option<bool>,
    #[serde(default)]
    pub command_execution_policy: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub extra_frontmatter: Option<String>,
}

/// Checks if a local directory path falls inside root drives or EDR-restricted system locations.
fn check_restricted_workspace_path(p: &Path) -> Option<String> {
    let path_str = p.to_string_lossy().to_string();
    let norm = path_str.replace('/', "\\").to_lowercase();
    let clean_norm = norm.trim_end_matches('\\');

    // 1. Root drives (e.g. "c:", "c:\", "d:\")
    if (clean_norm.len() <= 2 && clean_norm.ends_with(':')) || norm == "c:\\" || norm == "d:\\" || norm == "/" {
        return Some("Cannot use root drive as a workspace. Please select a specific project or subfolder to prevent enterprise security and filesystem crawl alerts.".to_string());
    }

    // 2. Windows / System directories
    if let Ok(windir) = std::env::var("WINDIR") {
        let win_norm = windir.replace('/', "\\").to_lowercase();
        if clean_norm == win_norm || clean_norm.starts_with(&(win_norm + "\\")) {
            return Some("Access to Windows system directories is restricted for security and EDR threat prevention.".to_string());
        }
    } else if clean_norm.starts_with("c:\\windows") {
        return Some("Access to Windows system directories is restricted for security and EDR threat prevention.".to_string());
    }

    // 3. Program Files
    if clean_norm.starts_with("c:\\program files") {
        return Some("Program Files is read-only for standard users and monitored by enterprise EDR. Please select a development folder.".to_string());
    }

    // 4. Temporary volatile folders
    if let Ok(temp) = std::env::var("TEMP") {
        let temp_norm = temp.replace('/', "\\").to_lowercase();
        if clean_norm == temp_norm || clean_norm.starts_with(&(temp_norm + "\\")) {
            return Some("Temporary directories are monitored by CrowdStrike / EDR software for volatile script execution. Please choose a permanent project folder.".to_string());
        }
    }

    None
}

/// Returns true when a path targets a Windows UNC network share (`\\server\share` / `//server/share`),
/// Win32 device namespace (`\\.\...`, `\\?\...`), NT object namespace (`\??\...`),
/// or loopback administrative share (`localhost\c$`, `file://localhost/c$/...`).
/// Rejecting these before touching the filesystem prevents SMB/NTLM credential leaks.
pub fn is_unsafe_windows_unc_or_device_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_lowercase();
    let without_file = lower.strip_prefix("file://").unwrap_or(&lower);
    // file://server/share (not file:///C:/) has a non-empty authority host before '/'
    if lower.starts_with("file://") && !lower.starts_with("file:///") {
        let after = &lower["file://".len()..];
        let mut parts = after.split(['/', '\\']);
        let host = parts.next().unwrap_or("");
        let first_seg = parts.find(|s| !s.is_empty()).unwrap_or("");
        if !host.is_empty()
            && !host.eq_ignore_ascii_case("localhost")
            && !(host.len() == 2 && host.ends_with(':') && host.chars().next().is_some_and(|c| c.is_ascii_alphabetic()))
        {
            return true;
        }
        if host.eq_ignore_ascii_case("localhost") && first_seg.ends_with('$') {
            return true;
        }
    }
    // Block localhost\c$, 127.0.0.1\admin$, etc.
    let mut raw_parts = without_file.trim_start_matches('/').split(['/', '\\']).filter(|s| !s.is_empty());
    if let (Some(first), Some(second)) = (raw_parts.next(), raw_parts.next()) {
        if matches!(first, "localhost" | "127.0.0.1" | "[::1]") && second.ends_with('$') {
            return true;
        }
    }
    trimmed.starts_with("\\\\")
        || trimmed.starts_with("//")
        || trimmed.starts_with("\\??\\")
        || trimmed.starts_with("/??/")
        || without_file.starts_with("\\\\")
        || without_file.starts_with("\\??\\")
}

fn is_windows_reserved_device_stem(stem_upper: &str) -> bool {
    matches!(
        stem_upper,
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Returns true when a normalized filesystem path contains unsafe Windows constructs:
/// - NTFS Alternate Data Streams (`:` in any segment beyond the leading `C:` drive prefix)
/// - Reserved DOS device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`)
/// - Trailing dots or spaces on path segments (silently normalized away by Win32 APIs)
/// - Loopback / network administrative shares (`localhost/c$`, `127.0.0.1/admin$`)
pub fn has_unsafe_windows_path_segment(raw_path: &str) -> bool {
    if raw_path.trim().is_empty() {
        return false;
    }
    let mut s = raw_path;
    let lower = s.to_lowercase();
    if lower.starts_with("file:///") {
        s = &s["file:///".len()..];
    } else if lower.starts_with("file://localhost/") {
        s = &s["file://localhost/".len()..];
    } else if lower.starts_with("file://") {
        s = &s["file://".len()..];
    }
    if s.starts_with('/') && s.len() > 2 && s.as_bytes()[1].is_ascii_alphabetic() && s.as_bytes()[2] == b':' {
        s = &s[1..];
    }

    let segments: Vec<&str> = s.split(['/', '\\']).filter(|seg| !seg.is_empty()).collect();
    if segments.len() >= 2
        && matches!(
            segments[0].to_ascii_lowercase().as_str(),
            "localhost" | "127.0.0.1" | "[::1]"
        )
        && segments[1].ends_with('$')
    {
        return true;
    }

    for (idx, raw_seg) in segments.iter().enumerate() {
        let mut seg = *raw_seg;
        if idx == 0 && seg.len() >= 2 && seg.as_bytes()[0].is_ascii_alphabetic() && seg.as_bytes()[1] == b':' {
            if seg.len() == 2 {
                continue;
            }
            seg = &seg[2..];
        }
        if seg.contains(':') {
            return true;
        }
        if seg == "." || seg == ".." {
            continue;
        }
        if seg.ends_with('.') || seg.ends_with(' ') {
            return true;
        }
        let stem = seg.trim_end_matches([' ', '.']).split('.').next().unwrap_or("");
        if is_windows_reserved_device_stem(&stem.to_ascii_uppercase()) {
            return true;
        }
    }

    false
}

#[tauri::command]
pub fn validate_workspace_path(path: String) -> Result<WorkspacePathValidation, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Ok(WorkspacePathValidation {
            is_valid: false,
            exists: false,
            error_message: Some("Workspace folder path cannot be empty.".to_string()),
        });
    }

    if is_unsafe_windows_unc_or_device_path(trimmed) || has_unsafe_windows_path_segment(trimmed) {
        return Ok(WorkspacePathValidation {
            is_valid: false,
            exists: false,
            error_message: Some("Network (UNC), device, reserved Windows name, ADS, or NT object paths are blocked for security. Please select a local directory.".to_string()),
        });
    }

    let p = PathBuf::from(trimmed);
    if !p.exists() || !p.is_dir() {
        if let Some(restricted) = check_restricted_workspace_path(&p) {
            return Ok(WorkspacePathValidation {
                is_valid: false,
                exists: false,
                error_message: Some(restricted),
            });
        }
        return Ok(WorkspacePathValidation {
            is_valid: false,
            exists: false,
            error_message: Some("Directory does not exist on disk.".to_string()),
        });
    }

    if let Some(restricted) = check_restricted_workspace_path(&p) {
        return Ok(WorkspacePathValidation {
            is_valid: false,
            exists: true,
            error_message: Some(restricted),
        });
    }

    Ok(WorkspacePathValidation {
        is_valid: true,
        exists: true,
        error_message: None,
    })
}

#[tauri::command]
pub fn create_workspace_directory(path: String) -> Result<WorkspacePathValidation, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Workspace folder path cannot be empty.".to_string());
    }
    if is_unsafe_windows_unc_or_device_path(trimmed) || has_unsafe_windows_path_segment(trimmed) {
        return Err("Network (UNC), device, reserved Windows name, ADS, and NT object paths cannot be created.".to_string());
    }

    let p = PathBuf::from(trimmed);
    if let Some(restricted) = check_restricted_workspace_path(&p) {
        return Err(restricted);
    }
    if p.exists() && !p.is_dir() {
        return Err("A file already exists at that path.".to_string());
    }

    std::fs::create_dir_all(&p)
        .map_err(|e| format!("Failed to create directory: {}", e))?;

    validate_workspace_path(trimmed.to_string())
}

#[tauri::command]
pub fn probe_workspace_context(path: String) -> Result<WorkspaceContextProbe, String> {
    let validation = validate_workspace_path(path.clone())?;
    let trimmed = path.trim();
    let p = PathBuf::from(trimmed);
    let suggested_name = p
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.ends_with(':'))
        .unwrap_or_default();

    if !validation.is_valid || !validation.exists {
        return Ok(WorkspaceContextProbe {
            validation,
            suggested_name,
            has_git: false,
            has_gemini_md: false,
            has_agents_md: false,
            has_gemini_skills: false,
            has_agents_skills: false,
            has_dot_agent: false,
            has_global_agents_skills: false,
            has_global_gemini_skills: false,
            detected_stack: Vec::new(),
        });
    }

    Ok(probe_directory_signals(&p, validation, suggested_name))
}

pub fn probe_directory_signals(
    p: &Path,
    validation: WorkspacePathValidation,
    suggested_name: String,
) -> WorkspaceContextProbe {
    let has_git = p.join(".git").exists();
    let has_gemini_md = p.join("GEMINI.md").is_file() || p.join(".gemini").join("GEMINI.md").is_file();
    let has_agents_md = p.join("AGENTS.md").is_file()
        || p.join(".agent").join("AGENTS.md").is_file()
        || p.join(".agents").join("AGENTS.md").is_file();
    let has_gemini_skills = p.join(".gemini").join("skills").is_dir();
    let has_agents_skills = p.join(".agents").join("skills").is_dir() || p.join(".agent").join("skills").is_dir();
    let has_dot_agent = p.join(".agent").is_dir();
    let (has_global_agents_skills, has_global_gemini_skills) = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .map(|h| {
            let home_path = PathBuf::from(h);
            (
                home_path.join(".agents").join("skills").is_dir(),
                home_path.join(".gemini").join("skills").is_dir(),
            )
        })
        .unwrap_or((false, false));

    let mut detected_stack = Vec::new();
    if p.join("package.json").is_file() {
        detected_stack.push("Node / TS".to_string());
    }
    if p.join("Cargo.toml").is_file() || p.join("src-tauri").join("Cargo.toml").is_file() {
        detected_stack.push("Rust".to_string());
    }
    if p.join("pyproject.toml").is_file() || p.join("requirements.txt").is_file() {
        detected_stack.push("Python".to_string());
    }
    if p.join("go.mod").is_file() {
        detected_stack.push("Go".to_string());
    }
    if let Ok(entries) = std::fs::read_dir(p) {
        let has_dotnet = entries
            .flatten()
            .take(60)
            .any(|e| {
                let name = e.file_name().to_string_lossy().to_lowercase();
                name.ends_with(".sln") || name.ends_with(".csproj")
            });
        if has_dotnet {
            detected_stack.push(".NET".to_string());
        }
    }

    WorkspaceContextProbe {
        validation,
        suggested_name,
        has_git,
        has_gemini_md,
        has_agents_md,
        has_gemini_skills,
        has_agents_skills,
        has_dot_agent,
        has_global_agents_skills,
        has_global_gemini_skills,
        detected_stack,
    }
}

fn parse_yaml_bool_opt(raw: &str) -> Option<bool> {
    match raw.trim().trim_matches(|c| c == '"' || c == '\'').to_lowercase().as_str() {
        "true" | "yes" | "1" => Some(true),
        "false" | "no" | "0" => Some(false),
        _ => None,
    }
}

fn parse_yaml_inline_list(raw: &str) -> Vec<String> {
    let inner = raw.trim().trim_start_matches('[').trim_end_matches(']');
    inner
        .split(',')
        .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\''))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

const MANAGED_AGENT_FRONTMATTER_KEYS: &[&str] = &[
    "name",
    "description",
    "tools",
    "model",
    "commandExecutionPolicy",
    "subagent",
    "mainAgent",
];

fn extract_top_level_yaml_key(line: &str) -> Option<&str> {
    if line.starts_with(' ') || line.starts_with('\t') {
        return None;
    }
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('-') {
        return None;
    }
    let (raw_key, _) = line.split_once(':')?;
    let key = raw_key.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some(key)
}

/// Extracts unrecognized top-level YAML frontmatter blocks (such as `agents:`, `skills:`,
/// `rules:`, `plugins:`, `hooks:`, `mcpServers:`, `excludeDefaultComponents:`,
/// `inheritCustomizations:`, and standalone comments) verbatim so editing/saving via the UI
/// never strips advanced fields configured outside Gemini Desktop.
fn extract_extra_frontmatter_blocks(fm: &str) -> Vec<String> {
    let normalized = fm.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks: Vec<String> = Vec::new();
    let mut current_lines: Vec<String> = Vec::new();
    let mut current_is_extra = false;

    let flush_block = |lines: &mut Vec<String>, is_extra: bool, out: &mut Vec<String>| {
        if is_extra {
            while lines.last().is_some_and(|l| l.trim().is_empty()) {
                lines.pop();
            }
            if !lines.is_empty() {
                out.push(lines.join("\n"));
            }
        }
        lines.clear();
    };

    for line in normalized.lines() {
        let is_indented = line.starts_with(' ') || line.starts_with('\t');
        let is_blank = line.trim().is_empty();
        let is_top_comment = !is_indented && line.trim_start().starts_with('#');

        if let Some(key) = extract_top_level_yaml_key(line) {
            flush_block(&mut current_lines, current_is_extra, &mut blocks);
            current_is_extra = !MANAGED_AGENT_FRONTMATTER_KEYS.contains(&key);
            if current_is_extra {
                current_lines.push(line.to_string());
            }
        } else if is_top_comment {
            flush_block(&mut current_lines, current_is_extra, &mut blocks);
            current_is_extra = true;
            current_lines.push(line.to_string());
        } else if is_indented || is_blank {
            if current_is_extra {
                current_lines.push(line.to_string());
            }
        } else {
            flush_block(&mut current_lines, current_is_extra, &mut blocks);
            current_is_extra = false;
        }
    }

    flush_block(&mut current_lines, current_is_extra, &mut blocks);
    blocks
}

fn extract_extra_frontmatter_from_file_content(raw_content: &str) -> Vec<String> {
    let clean_content = crate::commands::strip_utf8_bom(raw_content);
    let trimmed = clean_content.trim_start();
    let Some(after_open) = trimmed.strip_prefix("---") else {
        return Vec::new();
    };
    let after_nl = after_open
        .strip_prefix("\r\n")
        .or_else(|| after_open.strip_prefix('\n'))
        .unwrap_or(after_open);
    let Some(end_idx) = after_nl.find("\n---").or_else(|| after_nl.find("\r\n---")) else {
        return Vec::new();
    };
    extract_extra_frontmatter_blocks(&after_nl[..end_idx])
}

fn parse_agent_markdown_metadata(
    path: &Path,
    scope: &str,
    default_name_override: Option<&str>,
) -> Option<AgyAgentPersona> {
    let default_stem = default_name_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| path.file_stem()?.to_str().map(|s| s.trim().to_string()))?;
    if default_stem.is_empty() {
        return None;
    }

    let content = std::fs::read_to_string(path).ok()?;
    let mut name = default_stem;
    let mut description: Option<String> = None;
    let mut model: Option<String> = None;
    let mut tools: Vec<String> = Vec::new();
    let mut subagent: Option<bool> = None;
    let mut main_agent: Option<bool> = None;
    let mut command_execution_policy: Option<String> = None;
    let mut body: Option<String> = None;
    let mut extra_frontmatter: Option<String> = None;

    let clean_content = crate::commands::strip_utf8_bom(&content);
    let trimmed = clean_content.trim_start();
    if let Some(after_open) = trimmed.strip_prefix("---") {
        let after_nl = after_open.strip_prefix("\r\n").or_else(|| after_open.strip_prefix('\n')).unwrap_or(after_open);
        if let Some(end_idx) = after_nl.find("\n---").or_else(|| after_nl.find("\r\n---")) {
            let fm = &after_nl[..end_idx];
            let extra_blocks = extract_extra_frontmatter_blocks(fm);
            if !extra_blocks.is_empty() {
                extra_frontmatter = Some(extra_blocks.join("\n"));
            }
            let rest_after_close = &after_nl[end_idx..];
            let body_raw = rest_after_close
                .trim_start_matches('\r')
                .trim_start_matches('\n')
                .strip_prefix("---")
                .unwrap_or("")
                .trim_start_matches(['\r', '\n'])
                .trim();
            if !body_raw.is_empty() {
                body = Some(body_raw.to_string());
            }

            let mut in_tools_list = false;
            for line in fm.lines() {
                let l = line.trim();
                if l.is_empty() || l.starts_with('#') {
                    continue;
                }
                if in_tools_list {
                    if let Some(item) = l.strip_prefix("- ") {
                        let clean_item = item.trim().trim_matches(|c| c == '"' || c == '\'');
                        if !clean_item.is_empty() {
                            tools.push(clean_item.to_string());
                        }
                        continue;
                    } else if l.contains(':') {
                        in_tools_list = false;
                    }
                }

                if let Some(val) = l.strip_prefix("name:") {
                    let v = val.trim().trim_matches(|c| c == '"' || c == '\'');
                    if !v.is_empty() {
                        name = v.to_string();
                    }
                } else if let Some(val) = l.strip_prefix("description:") {
                    let v = val.trim().trim_matches(|c| c == '"' || c == '\'');
                    if !v.is_empty() && v != ">-" && v != ">" && v != "|" {
                        description = Some(v.to_string());
                    }
                } else if let Some(val) = l.strip_prefix("model:") {
                    let v = val.trim().trim_matches(|c| c == '"' || c == '\'');
                    if !v.is_empty() {
                        model = Some(v.to_string());
                    }
                } else if let Some(val) = l.strip_prefix("subagent:") {
                    subagent = parse_yaml_bool_opt(val);
                } else if let Some(val) = l.strip_prefix("mainAgent:") {
                    main_agent = parse_yaml_bool_opt(val);
                } else if let Some(val) = l.strip_prefix("commandExecutionPolicy:") {
                    let v = val.trim().trim_matches(|c| c == '"' || c == '\'');
                    if !v.is_empty() {
                        command_execution_policy = Some(v.to_string());
                    }
                } else if let Some(val) = l.strip_prefix("tools:") {
                    let v = val.trim();
                    if v.is_empty() {
                        in_tools_list = true;
                    } else if v.starts_with('[') {
                        tools.extend(parse_yaml_inline_list(v));
                    } else {
                        let single = v.trim_matches(|c| c == '"' || c == '\'');
                        if !single.is_empty() {
                            tools.push(single.to_string());
                        }
                    }
                }
            }
        }
    } else if !trimmed.is_empty() {
        body = Some(trimmed.trim().to_string());
    }

    let path_str = path.to_string_lossy().to_string();
    Some(AgyAgentPersona {
        name,
        description,
        source: path_str.clone(),
        scope: Some(scope.to_string()),
        file_path: Some(path_str),
        model,
        tools,
        subagent,
        main_agent,
        command_execution_policy,
        body,
        extra_frontmatter,
    })
}

/// Parses `agy agent` stdout output into structured agent personas.
pub fn parse_agy_agents_output(stdout: &str) -> Vec<AgyAgentPersona> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let clean_stdout = crate::commands::strip_ansi_and_control_chars(stdout);

    for raw_line in clean_stdout.lines() {
        let mut line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_lowercase();
        if lower.starts_with("usage:")
            || lower.starts_with("flags:")
            || lower.starts_with("available agents")
            || lower.starts_with("no agents")
            || (lower.starts_with("name") && lower.contains("description"))
            || line.starts_with('-') && line.contains("--help")
        {
            continue;
        }

        if let Some(stripped) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            line = stripped.trim();
        }

        let (raw_name, raw_desc) = if let Some((n, d)) = line.split_once('\t') {
            (n.trim(), Some(d.trim()))
        } else if let Some((n, d)) = line.split_once(" - ") {
            (n.trim(), Some(d.trim()))
        } else if let Some((n, d)) = line.split_once(':') {
            (n.trim(), Some(d.trim()))
        } else {
            let mut parts = line.splitn(2, char::is_whitespace);
            let n = parts.next().unwrap_or("").trim();
            let d = parts.next().map(str::trim).filter(|s| !s.is_empty());
            (n, d)
        };

        let clean_name = raw_name.trim_matches(|c| c == '`' || c == '"' || c == '\'').trim();
        if clean_name.is_empty() || clean_name.starts_with('-') {
            continue;
        }
        let key = clean_name.to_lowercase();
        if seen.insert(key) {
            out.push(AgyAgentPersona {
                name: clean_name.to_string(),
                description: raw_desc.filter(|s| !s.is_empty()).map(|s| s.to_string()),
                source: "agy".to_string(),
                scope: Some("cli".to_string()),
                file_path: None,
                model: None,
                tools: Vec::new(),
                subagent: None,
                main_agent: None,
                command_execution_policy: None,
                body: None,
                extra_frontmatter: None,
            });
        }
    }

    out
}

fn collect_manifest_agent_paths(manifest_path: &Path, base_dir: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let Ok(content) = std::fs::read_to_string(manifest_path) else {
        return paths;
    };
    let Ok(json_val) = serde_json::from_str::<serde_json::Value>(crate::commands::strip_utf8_bom(&content)) else {
        return paths;
    };
    let entries = json_val
        .as_array()
        .or_else(|| json_val.get("agents").and_then(|v| v.as_array()));
    let Some(arr) = entries else {
        return paths;
    };
    for item in arr {
        let rel = item
            .as_str()
            .or_else(|| item.get("path").and_then(|v| v.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(raw_rel) = rel {
            if is_unsafe_windows_unc_or_device_path(raw_rel) || has_unsafe_windows_path_segment(raw_rel) {
                continue;
            }
            let cand = if Path::new(raw_rel).is_relative() {
                base_dir.join(raw_rel)
            } else {
                PathBuf::from(raw_rel)
            };
            if cand.is_file() {
                paths.push(cand);
            } else if cand.is_dir() && cand.join("agent.md").is_file() {
                paths.push(cand.join("agent.md"));
            }
        }
    }
    paths
}

/// Scans workspace (`.agents/agents`, `.agent/agents`, `.gemini/agents`), user-level
/// Antigravity agent directories (`~/.gemini/config/agents`, `~/.gemini/antigravity-cli/agents`, `~/.gemini/agents`),
/// plugin `agents/` folders, and `agents.json` manifests for markdown persona files (`<name>.md` and `<name>/agent.md`).
pub fn collect_local_agent_personas(
    workspace_path: Option<&Path>,
    home_dir: Option<&Path>,
) -> Vec<AgyAgentPersona> {
    let mut candidate_dirs: Vec<(PathBuf, &'static str)> = Vec::new();
    let mut manifest_files: Vec<(PathBuf, PathBuf, &'static str)> = Vec::new();

    if let Some(ws) = workspace_path {
        candidate_dirs.push((ws.join(".agents").join("agents"), "workspace"));
        candidate_dirs.push((ws.join(".agent").join("agents"), "workspace"));
        candidate_dirs.push((ws.join(".gemini").join("agents"), "workspace"));
        let agents_manifest = ws.join(".agents").join("agents.json");
        if agents_manifest.is_file() {
            manifest_files.push((agents_manifest, ws.join(".agents"), "workspace"));
        }
    }
    if let Some(home) = home_dir {
        candidate_dirs.push((home.join(".gemini").join("config").join("agents"), "global"));
        candidate_dirs.push((home.join(".gemini").join("antigravity-cli").join("agents"), "global"));
        candidate_dirs.push((home.join(".gemini").join("agents"), "global"));
        let global_manifest = home.join(".gemini").join("config").join("agents.json");
        if global_manifest.is_file() {
            manifest_files.push((global_manifest, home.join(".gemini").join("config"), "global"));
        }
        let plugins_dir = home.join(".gemini").join("config").join("plugins");
        if let Ok(plugin_entries) = std::fs::read_dir(&plugins_dir) {
            for p_entry in plugin_entries.flatten() {
                let p_path = p_entry.path();
                if p_path.is_dir() {
                    let agents_sub = p_path.join("agents");
                    if agents_sub.is_dir() {
                        candidate_dirs.push((agents_sub, "plugin"));
                    }
                }
            }
        }
    }

    let mut personas = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (dir, scope) in candidate_dirs {
        if !dir.is_dir() {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("md"))
                        .unwrap_or(false)
                {
                    if let Some(persona) = parse_agent_markdown_metadata(&p, scope, None) {
                        if seen.insert(persona.name.to_lowercase()) {
                            personas.push(persona);
                        }
                    }
                } else if p.is_dir() {
                    let nested_agent = p.join("agent.md");
                    if nested_agent.is_file() {
                        let folder_stem = p.file_name().and_then(|n| n.to_str());
                        if let Some(persona) = parse_agent_markdown_metadata(&nested_agent, scope, folder_stem) {
                            if seen.insert(persona.name.to_lowercase()) {
                                personas.push(persona);
                            }
                        }
                    }
                }
            }
        }
    }

    for (manifest_path, base_dir, scope) in manifest_files {
        for p in collect_manifest_agent_paths(&manifest_path, &base_dir) {
            let folder_override = if p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("agent.md"))
            {
                p.parent().and_then(|par| par.file_name()).and_then(|n| n.to_str())
            } else {
                None
            };
            if let Some(persona) = parse_agent_markdown_metadata(&p, scope, folder_override) {
                if seen.insert(persona.name.to_lowercase()) {
                    personas.push(persona);
                }
            }
        }
    }

    personas
}

#[tauri::command]
pub async fn list_agy_agents(workspace_path: Option<String>) -> Result<Vec<AgyAgentPersona>, String> {
    tokio::task::spawn_blocking(move || {
        let mut results: Vec<AgyAgentPersona> = Vec::new();
        let mut seen = std::collections::HashSet::new();

        let ws_path_buf = workspace_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_dir());

        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .ok()
            .map(PathBuf::from);
        for local in collect_local_agent_personas(ws_path_buf.as_deref(), home.as_deref()) {
            if seen.insert(local.name.to_lowercase()) {
                results.push(local);
            }
        }

        if let Some(bin) = crate::process_manager::find_agy_executable() {
            let work_dir = ws_path_buf
                .clone()
                .unwrap_or_else(crate::process_manager::ProcessSupervisor::fallback_safe_dir);
            if let Ok(out) = crate::process_manager::ProcessSupervisor::build_cli_command(&bin, &["agent"])
                .current_dir(&work_dir)
                .output()
            {
                if out.status.success() {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    for p in parse_agy_agents_output(&stdout) {
                        if seen.insert(p.name.to_lowercase()) {
                            results.push(p);
                        }
                    }
                }
            }
        }

        results.sort_by_cached_key(|a| a.name.to_lowercase());
        Ok(results)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(crate) fn is_safe_agent_identifier(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 64
        && trimmed != "."
        && trimmed != ".."
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !has_unsafe_windows_path_segment(trimmed)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveCustomAgentPayload {
    pub scope: String,
    pub workspace_path: Option<String>,
    pub name: String,
    pub description: String,
    pub body: String,
    #[serde(default)]
    pub tools: Vec<String>,
    pub model: Option<String>,
    pub subagent: Option<bool>,
    pub main_agent: Option<bool>,
    pub command_execution_policy: Option<String>,
    #[serde(default)]
    pub existing_file_path: Option<String>,
}

pub fn save_custom_agent_definition_internal(
    payload: SaveCustomAgentPayload,
    home_dir_override: Option<&Path>,
) -> Result<AgyAgentPersona, String> {
    let clean_name = payload.name.trim();
    if !is_safe_agent_identifier(clean_name) {
        return Err("Agent name must contain only letters, digits, '-' or '_' (max 64 chars).".to_string());
    }
    let clean_desc = payload.description.trim();
    if clean_desc.is_empty() {
        return Err("Agent description is required so the planner knows when to delegate.".to_string());
    }
    let clean_body = payload.body.trim();
    if clean_body.is_empty() {
        return Err("Agent system prompt body cannot be empty.".to_string());
    }

    let scope = payload.scope.trim().to_lowercase();
    let (base_agents_dir, allowed_scope_roots, normalized_scope) = if scope == "workspace" {
        let ws_raw = payload
            .workspace_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Select an active workspace before saving a workspace-scoped agent.".to_string())?;
        if is_unsafe_windows_unc_or_device_path(ws_raw) || has_unsafe_windows_path_segment(ws_raw) {
            return Err("Blocked unsafe workspace path.".to_string());
        }
        let ws = PathBuf::from(ws_raw);
        let roots = vec![
            ws.join(".agents").join("agents"),
            ws.join(".agent").join("agents"),
            ws.join(".gemini").join("agents"),
        ];
        (ws.join(".agents").join("agents"), roots, "workspace")
    } else if scope == "global" {
        let home = if let Some(h) = home_dir_override {
            h.to_path_buf()
        } else {
            let h = std::env::var("USERPROFILE")
                .or_else(|_| std::env::var("HOME"))
                .map_err(|_| "Could not determine user home directory.".to_string())?;
            PathBuf::from(h)
        };
        let roots = vec![
            home.join(".gemini").join("config").join("agents"),
            home.join(".gemini").join("antigravity-cli").join("agents"),
            home.join(".gemini").join("agents"),
        ];
        (home.join(".gemini").join("config").join("agents"), roots, "global")
    } else {
        return Err(format!("Unsupported agent scope '{}'. Use 'workspace' or 'global'.", payload.scope));
    };

    let target_file = if let Some(existing_raw) = payload
        .existing_file_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if is_unsafe_windows_unc_or_device_path(existing_raw)
            || has_unsafe_windows_path_segment(existing_raw)
        {
            return Err("Blocked unsafe existing agent file path.".to_string());
        }
        let canon_existing = std::fs::canonicalize(existing_raw)
            .map_err(|e| format!("Existing agent file not found: {}", e))?;
        let is_inside_scope_root = allowed_scope_roots.iter().any(|root| {
            std::fs::canonicalize(root)
                .map(|canon_root| canon_existing.starts_with(&canon_root))
                .unwrap_or(false)
        });
        if !is_inside_scope_root {
            return Err("Refused to overwrite agent file outside the selected scope directory.".to_string());
        }
        if canon_existing
            .extension()
            .and_then(|e| e.to_str())
            .map_or(true, |e| !e.eq_ignore_ascii_case("md"))
        {
            return Err("Only markdown (.md) agent definition files can be updated.".to_string());
        }
        canon_existing
    } else {
        let target_dir = base_agents_dir.join(clean_name);
        std::fs::create_dir_all(&target_dir)
            .map_err(|e| format!("Failed to create agent directory: {}", e))?;
        target_dir.join("agent.md")
    };

    let preserved_extra_blocks = if target_file.is_file() {
        std::fs::read_to_string(&target_file)
            .map(|existing_raw| extract_extra_frontmatter_from_file_content(&existing_raw))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut fm_lines = vec![
        "---".to_string(),
        format!("name: {}", clean_name),
        format!("description: {}", serde_json::to_string(clean_desc).unwrap_or_else(|_| format!("\"{}\"", clean_desc))),
    ];
    let clean_tools: Vec<String> = payload
        .tools
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    if !clean_tools.is_empty() {
        fm_lines.push("tools:".to_string());
        for tool in &clean_tools {
            fm_lines.push(format!("  - {}", tool));
        }
    }
    if let Some(m) = payload.model.as_deref().map(str::trim).filter(|s| !s.is_empty() && *s != "inherit") {
        fm_lines.push(format!("model: {}", m));
    }
    if let Some(pol) = payload.command_execution_policy.as_deref().map(str::trim).filter(|s| !s.is_empty() && *s != "default") {
        fm_lines.push(format!("commandExecutionPolicy: {}", pol));
    }
    fm_lines.push(format!("subagent: {}", payload.subagent.unwrap_or(true)));
    fm_lines.push(format!("mainAgent: {}", payload.main_agent.unwrap_or(true)));
    for extra in &preserved_extra_blocks {
        fm_lines.push(extra.clone());
    }
    fm_lines.push("---".to_string());

    let markdown = format!("{}\n\n{}\n", fm_lines.join("\n"), clean_body);
    std::fs::write(&target_file, markdown)
        .map_err(|e| format!("Failed to write agent definition {}: {}", target_file.display(), e))?;

    parse_agent_markdown_metadata(&target_file, normalized_scope, Some(clean_name))
        .ok_or_else(|| "Saved agent file could not be parsed back.".to_string())
}

#[tauri::command]
pub async fn save_custom_agent_definition(
    payload: SaveCustomAgentPayload,
) -> Result<AgyAgentPersona, String> {
    tokio::task::spawn_blocking(move || save_custom_agent_definition_internal(payload, None))
        .await
        .map_err(|e| format!("Failed to save custom agent: {}", e))?
}

pub fn delete_custom_agent_definition_internal(
    file_path: &str,
    workspace_path: Option<&str>,
    home_dir_override: Option<&Path>,
) -> Result<bool, String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty()
        || is_unsafe_windows_unc_or_device_path(trimmed)
        || has_unsafe_windows_path_segment(trimmed)
    {
        return Err("Blocked invalid or unsafe agent file path.".to_string());
    }
    let raw_target = PathBuf::from(trimmed);
    let canon_target = std::fs::canonicalize(&raw_target)
        .map_err(|e| format!("Agent file not found: {}", e))?;

    let mut allowed_roots = Vec::new();
    if let Some(ws_raw) = workspace_path.map(str::trim).filter(|s| !s.is_empty()) {
        let ws = PathBuf::from(ws_raw);
        allowed_roots.push(ws.join(".agents").join("agents"));
        allowed_roots.push(ws.join(".agent").join("agents"));
        allowed_roots.push(ws.join(".gemini").join("agents"));
    }
    if let Some(home) = home_dir_override.map(Path::to_path_buf).or_else(|| {
        std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .ok()
            .map(PathBuf::from)
    }) {
        allowed_roots.push(home.join(".gemini").join("config").join("agents"));
        allowed_roots.push(home.join(".gemini").join("antigravity-cli").join("agents"));
        allowed_roots.push(home.join(".gemini").join("agents"));
    }

    let is_inside_allowed_root = allowed_roots.iter().any(|root| {
        std::fs::canonicalize(root)
            .map(|canon_root| canon_target.starts_with(&canon_root))
            .unwrap_or(false)
    });
    if !is_inside_allowed_root {
        return Err("Refused to delete file outside workspace or user agent directories.".to_string());
    }
    if canon_target
        .extension()
        .and_then(|e| e.to_str())
        .map_or(true, |e| !e.eq_ignore_ascii_case("md"))
    {
        return Err("Only markdown (.md) agent definition files can be removed.".to_string());
    }

    std::fs::remove_file(&canon_target)
        .map_err(|e| format!("Failed to delete agent file: {}", e))?;

    // If stored inside <agent_name>/agent.md and the directory is now empty, remove it cleanly
    if canon_target
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("agent.md"))
    {
        if let Some(parent_dir) = canon_target.parent() {
            let is_empty = std::fs::read_dir(parent_dir)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false);
            if is_empty {
                let _ = std::fs::remove_dir(parent_dir);
            }
        }
    }

    Ok(true)
}

#[tauri::command]
pub async fn delete_custom_agent_definition(
    file_path: String,
    workspace_path: Option<String>,
) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        delete_custom_agent_definition_internal(&file_path, workspace_path.as_deref(), None)
    })
    .await
    .map_err(|e| format!("Failed to delete custom agent: {}", e))?
}

#[tauri::command]
pub async fn open_agents_directory(path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty()
        || is_unsafe_windows_unc_or_device_path(trimmed)
        || has_unsafe_windows_path_segment(trimmed)
    {
        return Err("Blocked unsafe directory path.".to_string());
    }
    let candidate = PathBuf::from(trimmed);
    let target_dir = if candidate.is_file() {
        candidate.parent().unwrap_or(&candidate).to_path_buf()
    } else {
        candidate
    };
    if !target_dir.exists() {
        std::fs::create_dir_all(&target_dir)
            .map_err(|e| format!("Failed to create agents directory: {}", e))?;
    }
    let dir_str = target_dir.to_string_lossy().to_string();
    #[cfg(target_os = "windows")]
    std::process::Command::new("explorer.exe")
        .arg(&dir_str)
        .spawn()
        .map_err(|e| format!("Failed to open directory in Explorer: {}", e))?;
    #[cfg(target_os = "macos")]
    std::process::Command::new("open")
        .arg(&dir_str)
        .spawn()
        .map_err(|e| format!("Failed to open directory: {}", e))?;
    #[cfg(all(unix, not(target_os = "macos")))]
    std::process::Command::new("xdg-open")
        .arg(&dir_str)
        .spawn()
        .map_err(|e| format!("Failed to open directory: {}", e))?;
    Ok(())
}

#[tauri::command]
pub async fn pick_workspace_directory(initial_path: Option<String>) -> Result<Option<String>, String> {
    #[cfg(target_os = "windows")]
    {
        let init_dir = initial_path
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !is_unsafe_windows_unc_or_device_path(s))
            .and_then(|s| {
                let p = PathBuf::from(&s);
                if p.is_dir() {
                    Some(s)
                } else {
                    p.parent().filter(|par| par.is_dir()).map(|par| par.to_string_lossy().to_string())
                }
            })
            .unwrap_or_else(|| get_default_workspace_dir().unwrap_or_default());

        tokio::task::spawn_blocking(move || {
            let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$owner = New-Object System.Windows.Forms.Form
$owner.TopMost = $true
$owner.StartPosition = 'Manual'
$owner.Size = New-Object System.Drawing.Size(0, 0)
$dialog = New-Object System.Windows.Forms.FolderBrowserDialog
$dialog.Description = 'Select Project Workspace Folder'
$dialog.UseDescriptionForTitle = $true
$dialog.ShowNewFolderButton = $true
if ($env:GEMINI_PICKER_INIT_DIR -and (Test-Path -LiteralPath $env:GEMINI_PICKER_INIT_DIR)) {
  $dialog.SelectedPath = $env:GEMINI_PICKER_INIT_DIR
}
$result = $dialog.ShowDialog($owner)
if ($result -eq [System.Windows.Forms.DialogResult]::OK -and $dialog.SelectedPath) {
  [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
  Write-Output $dialog.SelectedPath
}
$dialog.Dispose()
$owner.Dispose()
"#;
            let mut cmd = std::process::Command::new("powershell.exe");
            cmd.args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script]);
            cmd.env("GEMINI_PICKER_INIT_DIR", &init_dir);
            crate::process_manager::hide_window(&mut cmd);
            let output = cmd.output().map_err(|e| format!("Failed to launch folder picker: {}", e))?;
            if !output.status.success() {
                let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err(if err.is_empty() {
                    "Folder picker exited unexpectedly.".to_string()
                } else {
                    err
                });
            }
            let picked = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if picked.is_empty() {
                Ok(None)
            } else {
                Ok(Some(picked))
            }
        })
        .await
        .map_err(|e| format!("Folder picker task failed: {}", e))?
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = initial_path;
        Ok(None)
    }
}

#[tauri::command]
pub fn get_default_workspace_dir() -> Result<String, String> {
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let projects = PathBuf::from(&home).join("Projects");
        if projects.is_dir() {
            return Ok(projects.to_string_lossy().to_string());
        }
        let dev = PathBuf::from(&home).join("Development");
        if dev.is_dir() {
            return Ok(dev.to_string_lossy().to_string());
        }
        return Ok(home);
    }
    Ok(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).to_string_lossy().to_string())
}

#[tauri::command]
pub fn check_directory_exists(path: String) -> Result<bool, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Ok(false);
    }
    let p = PathBuf::from(trimmed);
    Ok(p.exists() && p.is_dir())
}

/// Single-pass UTF-8 aware percent-decoder for file URIs (`%20` -> ` `, `%23` -> `#`, `%C3%A9` -> `é`).
fn percent_decode(s: &str) -> String {
    let mut bytes = Vec::with_capacity(s.len());
    let raw = s.as_bytes();
    let mut i = 0usize;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            let h1 = raw[i + 1] as char;
            let h2 = raw[i + 2] as char;
            if let (Some(d1), Some(d2)) = (h1.to_digit(16), h2.to_digit(16)) {
                bytes.push(((d1 << 4) | d2) as u8);
                i += 3;
                continue;
            }
        }
        bytes.push(raw[i]);
        i += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedTarget {
    pub path: PathBuf,
    pub is_url: bool,
    pub line: Option<usize>,
    pub col: Option<usize>,
}

/// Extracts base target path, line number, and column number from strings like:
/// - `api/main.py:179` -> ("api/main.py", Some(179), None)
/// - `api/main.py:179:15` -> ("api/main.py", Some(179), Some(15))
/// - `api/main.py:179-185` -> ("api/main.py", Some(179), None)
/// - `api/main.py#L179` -> ("api/main.py", Some(179), None)
/// - `api/main.py#L179-L185` -> ("api/main.py", Some(179), None)
/// - `api/main.py(179)` -> ("api/main.py", Some(179), None)
/// - `C:\path\api\main.py:179` -> ("C:\path\api\main.py", Some(179), None)
pub fn parse_target_line_col(input: &str) -> (String, Option<usize>, Option<usize>) {
    let mut s = input.trim();
    let mut parsed_line = None;
    let mut parsed_col = None;

    // 1. Fragment #L10-L20, #L15, #line-15 (use last '#' and skip when inside a parent folder or ADS stream)
    if let Some(pos) = s.rfind('#') {
        let frag = &s[pos + 1..];
        if !frag.contains('/') && !frag.contains('\\') && !frag.contains(':') {
            s = &s[..pos];
            let digits: String = frag.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(l) = digits.parse::<usize>() {
                parsed_line = Some(l);
            }
        }
    }

    // 2. Query parameters (?...) only in the final segment
    if let Some(pos) = s.rfind('?') {
        let query = &s[pos + 1..];
        if !query.contains('/') && !query.contains('\\') && !query.contains(':') {
            s = &s[..pos];
        }
    }

    // 3. Parentheses like (179) or (179:10) at end of string
    if s.ends_with(')') {
        if let Some(open_pos) = s.rfind('(') {
            let inside = s[open_pos + 1..s.len() - 1].trim();
            let parts: Vec<&str> = inside.split(':').collect();
            if parts.len() == 1 {
                if let Ok(l) = parts[0].trim().parse::<usize>() {
                    parsed_line = Some(l);
                    s = s[..open_pos].trim_end();
                } else {
                    let trimmed_before = s[..open_pos].trim_end();
                    if trimmed_before.contains('.') {
                        s = trimmed_before;
                    }
                }
            } else if parts.len() == 2 {
                if let (Ok(l), Ok(c)) = (parts[0].trim().parse::<usize>(), parts[1].trim().parse::<usize>()) {
                    parsed_line = Some(l);
                    parsed_col = Some(c);
                    s = s[..open_pos].trim_end();
                }
            } else {
                let trimmed_before = s[..open_pos].trim_end();
                if trimmed_before.contains('.') {
                    s = trimmed_before;
                }
            }
        }
    }

    // 4. Colon suffixes: :179, :179:15, :179-185
    if parsed_line.is_none() {
        let chars: Vec<char> = s.chars().collect();
        if let Some(last_colon) = s.rfind(':') {
            // Guard against Windows drive colon (e.g. C:\... at index 1, or /C:\... at index 2)
            let is_drive = (last_colon == 1 && chars.first().map_or(false, |c| c.is_ascii_alphabetic()))
                || (last_colon == 2 && chars.first() == Some(&'/') && chars.get(1).map_or(false, |c| c.is_ascii_alphabetic()));

            if !is_drive {
                let tail = &s[last_colon + 1..];
                if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
                    let num = tail.parse::<usize>().unwrap();
                    let prefix = &s[..last_colon];
                    // Check if prefix also has a second line/col colon
                    if let Some(sec_colon) = prefix.rfind(':') {
                        let is_sec_drive = (sec_colon == 1 && chars.first().map_or(false, |c| c.is_ascii_alphabetic()))
                            || (sec_colon == 2 && chars.first() == Some(&'/') && chars.get(1).map_or(false, |c| c.is_ascii_alphabetic()));
                        if !is_sec_drive {
                            let mid = &prefix[sec_colon + 1..];
                            if !mid.is_empty() && mid.chars().all(|c| c.is_ascii_digit()) {
                                if let Ok(line_num) = mid.parse::<usize>() {
                                    parsed_line = Some(line_num);
                                    parsed_col = Some(num);
                                    s = &prefix[..sec_colon];
                                }
                            }
                        }
                    }
                    if parsed_line.is_none() {
                        parsed_line = Some(num);
                        s = prefix;
                    }
                } else if tail.contains('-') {
                    // Line range e.g. 179-185
                    let parts: Vec<&str> = tail.split('-').collect();
                    if parts.len() == 2 && parts[0].chars().all(|c| c.is_ascii_digit()) {
                        if let Ok(l) = parts[0].parse::<usize>() {
                            parsed_line = Some(l);
                            s = &s[..last_colon];
                        }
                    }
                }
            }
        }
    }

    (s.trim().to_string(), parsed_line, parsed_col)
}

/// Recursively searches for a file in the workspace by matching its relative path or filename.
pub fn find_matching_file_in_workspace(ws: &Path, rel_path: &Path) -> Option<PathBuf> {
    let target_name = rel_path.file_name()?.to_str()?;
    let rel_normalized = rel_path.to_string_lossy().replace('\\', "/").to_lowercase();
    let mut best_match: Option<PathBuf> = None;
    let mut stack = vec![(ws.to_path_buf(), 0)];
    let ignored = [".git", "node_modules", "target", "build", "dist", ".svelte-kit", "__pycache__", ".venv", "venv"];

    while let Some((dir, depth)) = stack.pop() {
        if depth > 6 { continue; }
        let rd = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let name = match entry.file_name().into_string() {
                Ok(s) => s,
                Err(_) => continue,
            };
            if ignored.iter().any(|&ign| ign.eq_ignore_ascii_case(&name)) {
                continue;
            }
            if path.is_dir() {
                stack.push((path, depth + 1));
            } else if path.is_file() {
                let path_norm = path.to_string_lossy().replace('\\', "/").to_lowercase();
                // Exact relative suffix match: e.g. path ends with "/api/main.py"
                if path_norm.ends_with(&format!("/{}", rel_normalized)) || path_norm.ends_with(&rel_normalized) {
                    return Some(path);
                }
                // If filename matches, keep as fallback
                if name.eq_ignore_ascii_case(target_name) && best_match.is_none() {
                    best_match = Some(path);
                }
            }
        }
    }
    best_match
}

/// Normalizes an incoming resource target string (which may be a `file:///` URI,
/// an HTTP/HTTPS web link, a relative workspace path, or an Antigravity Brain artifact).
pub fn normalize_open_target(target: &str, workspace_dir: Option<&Path>) -> Result<NormalizedTarget, String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err("Target path or URL is empty".to_string());
    }

    if is_unsafe_windows_unc_or_device_path(trimmed) {
        return Err("Blocked unsafe network (UNC), device, or NT object path".to_string());
    }

    // 1. Web URLs: http, https, mailto
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") || trimmed.starts_with("mailto:") {
        return Ok(NormalizedTarget {
            path: PathBuf::from(trimmed),
            is_url: true,
            line: None,
            col: None,
        });
    }

    // 2. Strip file:/// or file:// scheme
    let cleaned = trimmed
        .strip_prefix("file:///")
        .or_else(|| trimmed.strip_prefix("file://"))
        .unwrap_or(trimmed);

    // 2b. If unstripped percent-decoded path directly exists on disk (e.g. a real filename containing '#'),
    // resolve it directly before stripping fragments/queries.
    let mut unstripped_decoded = percent_decode(cleaned);
    #[cfg(target_os = "windows")]
    if unstripped_decoded.starts_with('/')
        && unstripped_decoded.len() > 2
        && unstripped_decoded.chars().nth(2) == Some(':')
    {
        unstripped_decoded = unstripped_decoded[1..].to_string();
    }
    if !has_unsafe_windows_path_segment(&unstripped_decoded) {
        let unstripped_path = PathBuf::from(&unstripped_decoded);
        if unstripped_path.exists() {
            return Ok(NormalizedTarget {
                path: unstripped_path,
                is_url: false,
                line: None,
                col: None,
            });
        }
    }

    // 3. Extract line and column numbers before decoding percent or resolving
    let (path_part, line, col) = parse_target_line_col(cleaned);

    // 4. URL percent-decode (e.g. %20 -> space, %23 -> #)
    let mut decoded = percent_decode(&path_part);

    // 5. On Windows, if path starts with `/C:` or `/c:`, strip the leading slash
    #[cfg(target_os = "windows")]
    if decoded.starts_with('/') && decoded.len() > 2 && decoded.chars().nth(2) == Some(':') {
        decoded = decoded[1..].to_string();
    }

    if has_unsafe_windows_path_segment(&decoded) {
        return Err("Blocked unsafe Windows path, reserved DOS device name, or NTFS alternate data stream".to_string());
    }

    let path = PathBuf::from(&decoded);

    // 6. If path directly exists on disk (e.g. absolute path or direct artifact file)
    if path.exists() {
        return Ok(NormalizedTarget {
            path,
            is_url: false,
            line,
            col,
        });
    }

    // 7. Expand ~/... or .gemini/... relative to USERPROFILE / HOME (never expand ~backup etc.)
    let is_home_tilde = decoded == "~" || decoded.starts_with("~/") || decoded.starts_with("~\\");
    let is_dot_gemini = decoded == ".gemini" || decoded.starts_with(".gemini/") || decoded.starts_with(".gemini\\");
    if is_home_tilde || is_dot_gemini {
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            let home_path = PathBuf::from(home);
            let candidate = if decoded == "~" {
                home_path
            } else if let Some(sub) = decoded.strip_prefix("~/").or_else(|| decoded.strip_prefix("~\\")) {
                home_path.join(sub)
            } else {
                home_path.join(&decoded)
            };
            if candidate.exists() {
                return Ok(NormalizedTarget {
                    path: candidate,
                    is_url: false,
                    line,
                    col,
                });
            }
        }
    }

    // 8. If relative, try resolving against workspace directory
    if path.is_relative() {
        if let Some(ws) = workspace_dir {
            let candidate = ws.join(&path);
            if candidate.exists() {
                return Ok(NormalizedTarget {
                    path: candidate,
                    is_url: false,
                    line,
                    col,
                });
            }

            // 8b. Fallback: Search workspace for matching relative path or filename
            if let Some(matched) = find_matching_file_in_workspace(ws, &path) {
                return Ok(NormalizedTarget {
                    path: matched,
                    is_url: false,
                    line,
                    col,
                });
            }

            return Ok(NormalizedTarget {
                path: candidate,
                is_url: false,
                line,
                col,
            });
        }
    }

    Ok(NormalizedTarget {
        path,
        is_url: false,
        line,
        col,
    })
}

/// Tries to launch an external editor (code, cursor, windsurf) with `--goto <path:line:col>`.
fn try_launch_editor_goto(editor: &str, goto_arg: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("cmd.exe");
        cmd.args(["/c", editor, "-r", "-g", goto_arg]);
        crate::process_manager::hide_window(&mut cmd);
        if let Ok(mut child) = cmd.spawn() {
            if let Ok(status) = child.wait() {
                if status.success() {
                    return true;
                }
            }
        }
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(mut child) = std::process::Command::new(editor)
            .arg("-r")
            .arg("-g")
            .arg(goto_arg)
            .spawn()
        {
            if let Ok(status) = child.wait() {
                if status.success() {
                    return true;
                }
            }
        }
        false
    }
}

#[tauri::command]
pub fn open_workspace_file(
    path: String,
    with_app: Option<String>,
    workspace_path: Option<String>,
    create_if_missing: Option<bool>,
) -> Result<(), String> {
    let ws_fallback = if workspace_path.is_none() {
        get_default_workspace_dir().ok().map(PathBuf::from)
    } else {
        None
    };
    let effective_ws = workspace_path.as_deref().map(Path::new).or(ws_fallback.as_deref());
    let target = normalize_open_target(&path, effective_ws)?;

    // 1. Web URL handling: open with system browser
    if target.is_url {
        let url_str = target.path.to_string_lossy().to_string();
        return open::that_detached(&url_str)
            .map_err(|e| format!("Failed to open URL {}: {}", url_str, e));
    }

    // 2. Local File / Directory handling
    if !target.path.exists() {
        if create_if_missing == Some(true) {
            if let Some(parent) = target.path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = std::fs::write(&target.path, "") {
                return Err(format!("Failed to create missing file: {}", e));
            }
        } else {
            return Err(format!("File does not exist: {}", target.path.display()));
        }
    }

    let path_str = target.path.to_string_lossy().to_string();

    // Strategy A: Explicit with_app (e.g. notepad)
    if let Some(ref app) = with_app {
        if app.eq_ignore_ascii_case("notepad") {
            #[cfg(target_os = "windows")]
            {
                std::process::Command::new("notepad.exe")
                    .arg(&path_str)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| format!("Failed to launch Notepad: {}", e))?;
                return Ok(());
            }
        }
        return open::with_detached(&path_str, app).map_err(|e| format!("Failed to open with {}: {}", app, e));
    }

    // Strategy B: If line number is present, try code / cursor / windsurf with -g goto line
    if let Some(line) = target.line {
        let goto_arg = if let Some(col) = target.col {
            format!("{}:{}:{}", path_str, line, col)
        } else {
            format!("{}:{}", path_str, line)
        };

        if try_launch_editor_goto("code", &goto_arg) {
            return Ok(());
        }
        if try_launch_editor_goto("cursor", &goto_arg) {
            return Ok(());
        }
        if try_launch_editor_goto("windsurf", &goto_arg) {
            return Ok(());
        }
    }

    // Strategy C: Try system default application (file association)
    let res = open::that_detached(&path_str);
    if res.is_ok() {
        return Ok(());
    }

    // On Windows: try cmd.exe /c start "" "<path_str>"
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("cmd.exe");
        cmd.args(["/c", "start", "", &path_str]);
        crate::process_manager::hide_window(&mut cmd);
        if let Ok(mut child) = cmd.spawn() {
            if let Ok(status) = child.wait() {
                if status.success() {
                    return Ok(());
                }
            }
        }
    }

    // Strategy D: Fallback to Notepad on Windows
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("notepad.exe")
            .arg(&path_str)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to open file with default app and Notepad: {}", e))
    }
    #[cfg(not(target_os = "windows"))]
    {
        res.map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub async fn list_workspace_files(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<Vec<WorkspaceFileEntry>, String> {
    let ws = state
        .db
        .get_workspace(&workspace_id)?
        .ok_or_else(|| "Workspace not found".to_string())?;

    let root = PathBuf::from(&ws.path);
    tokio::task::spawn_blocking(move || {
        if !root.exists() || !root.is_dir() {
            return Ok(Vec::new());
        }

        let mut entries = Vec::new();
        walk_workspace_dir(&root, &root, 0, 7, &mut entries);
        Ok(entries)
    })
    .await
    .map_err(|e| format!("Workspace crawl task failed: {}", e))?
}

fn walk_workspace_dir(
    root: &std::path::Path,
    current: &std::path::Path,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<WorkspaceFileEntry>,
) {
    if depth > max_depth || out.len() >= 3000 {
        return;
    }

    let read_dir = match std::fs::read_dir(current) {
        Ok(rd) => rd,
        Err(_) => return,
    };

    let mut subdirs = Vec::new();

    for entry in read_dir.flatten() {
        let path = entry.path();
        let file_name = match entry.file_name().into_string() {
            Ok(s) => s,
            Err(_) => continue,
        };

        if IGNORED_WORKSPACE_NAMES.iter().any(|&ign| ign.eq_ignore_ascii_case(&file_name)) {
            continue;
        }

        let is_dir = entry_is_dir(&entry, &path);
        let relative = match path.strip_prefix(root) {
            Ok(p) => p.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };

        let extension = if is_dir {
            None
        } else {
            path.extension().and_then(|e| e.to_str()).map(|s| s.to_string())
        };

        out.push(WorkspaceFileEntry {
            name: file_name,
            relative_path: relative,
            is_dir,
            extension,
        });

        if is_dir {
            subdirs.push(path);
        }

        if out.len() >= 3000 {
            break;
        }
    }

    for subdir in subdirs {
        walk_workspace_dir(root, &subdir, depth + 1, max_depth, out);
        if out.len() >= 3000 {
            break;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextRuleItem {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub trigger: Option<String>,
    pub scope: String,
    pub file_path: String,
    pub preview: String,
    pub content: String,
}

const MAX_RULE_CONTENT_BYTES: usize = 24_000;

fn truncate_rule_content_utf8(raw: &str, max_bytes: usize) -> String {
    if raw.len() <= max_bytes {
        return raw.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !raw.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n...[truncated at 24 KB]", &raw[..end])
}

fn parse_context_rule_file(path: &Path, scope: &str, fallback_name: Option<&str>) -> Option<ContextRuleItem> {
    let raw_path_str = path.to_string_lossy().to_string();
    if is_unsafe_windows_unc_or_device_path(&raw_path_str) || has_unsafe_windows_path_segment(&raw_path_str) {
        return None;
    }
    let raw_text = std::fs::read_to_string(path).ok()?;
    let clean = crate::commands::strip_utf8_bom(&raw_text);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return None;
    }

    let default_name = fallback_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            let fname = path.file_name()?.to_str()?;
            if fname.eq_ignore_ascii_case("AGENTS.md") || fname.eq_ignore_ascii_case("GEMINI.md") {
                Some(fname.to_string())
            } else {
                path.file_stem()?.to_str().map(|s| s.trim().to_string())
            }
        })?;

    let mut name = default_name;
    let mut description: Option<String> = None;
    let mut trigger: Option<String> = None;
    let mut body = trimmed.to_string();

    if let Some(after_open) = trimmed.strip_prefix("---") {
        let after_nl = after_open
            .strip_prefix("\r\n")
            .or_else(|| after_open.strip_prefix('\n'))
            .unwrap_or(after_open);
        if let Some(end_idx) = after_nl.find("\n---").or_else(|| after_nl.find("\r\n---")) {
            let fm = &after_nl[..end_idx];
            let rest = &after_nl[end_idx..];
            let parsed_body = rest
                .trim_start_matches('\r')
                .trim_start_matches('\n')
                .strip_prefix("---")
                .unwrap_or("")
                .trim();
            if !parsed_body.is_empty() {
                body = parsed_body.to_string();
            }
            for line in fm.lines() {
                let l = line.trim();
                if l.is_empty() || l.starts_with('#') {
                    continue;
                }
                if let Some(val) = l.strip_prefix("name:") {
                    let v = val.trim().trim_matches(|c| c == '"' || c == '\'');
                    if !v.is_empty() {
                        name = v.to_string();
                    }
                } else if let Some(val) = l.strip_prefix("description:") {
                    let v = val.trim().trim_matches(|c| c == '"' || c == '\'');
                    if !v.is_empty() && v != ">-" && v != ">" && v != "|" {
                        description = Some(v.to_string());
                    }
                } else if let Some(val) = l.strip_prefix("trigger:") {
                    let v = val.trim().trim_matches(|c| c == '"' || c == '\'');
                    if !v.is_empty() {
                        trigger = Some(v.to_string());
                    }
                }
            }
        }
    }

    let content = truncate_rule_content_utf8(&body, MAX_RULE_CONTENT_BYTES);
    let preview_src = description
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&body);
    let collapsed_preview: String = preview_src
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let preview = crate::commands::truncate_utf8_with_ellipsis(&collapsed_preview, 110);
    let norm_path = raw_path_str.replace('\\', "/");

    Some(ContextRuleItem {
        id: format!("rule-{}-{}", scope, norm_path.to_lowercase()),
        name,
        description,
        trigger,
        scope: scope.to_string(),
        file_path: norm_path,
        preview,
        content,
    })
}

fn collect_markdown_rules_in_dir(
    dir: &Path,
    scope: &str,
    depth: usize,
    seen_paths: &mut std::collections::HashSet<String>,
    out: &mut Vec<ContextRuleItem>,
) {
    if depth > 2 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
        {
            let key = std::fs::canonicalize(&p)
                .unwrap_or_else(|_| p.clone())
                .to_string_lossy()
                .replace('\\', "/")
                .to_lowercase();
            if seen_paths.insert(key) {
                if let Some(item) = parse_context_rule_file(&p, scope, None) {
                    out.push(item);
                }
            }
        } else if p.is_dir() && depth < 2 {
            collect_markdown_rules_in_dir(&p, scope, depth + 1, seen_paths, out);
        }
    }
}

fn try_push_rule_file(
    file_path: PathBuf,
    scope: &str,
    fallback_name: Option<&str>,
    seen_paths: &mut std::collections::HashSet<String>,
    out: &mut Vec<ContextRuleItem>,
) {
    if !file_path.is_file() {
        return;
    }
    let key = std::fs::canonicalize(&file_path)
        .unwrap_or_else(|_| file_path.clone())
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase();
    if seen_paths.insert(key) {
        if let Some(item) = parse_context_rule_file(&file_path, scope, fallback_name) {
            out.push(item);
        }
    }
}

/// Discovers workspace, global, and installed plugin rule files (`AGENTS.md`, `GEMINI.md`, and `rules/*.md`).
pub fn collect_context_rules(
    workspace_path: Option<&Path>,
    home_dir: Option<&Path>,
) -> Vec<ContextRuleItem> {
    let mut out = Vec::new();
    let mut seen_paths = std::collections::HashSet::new();

    if let Some(ws) = workspace_path {
        try_push_rule_file(ws.join("AGENTS.md"), "workspace", Some("AGENTS.md"), &mut seen_paths, &mut out);
        try_push_rule_file(ws.join("GEMINI.md"), "workspace", Some("GEMINI.md"), &mut seen_paths, &mut out);
        try_push_rule_file(ws.join(".gemini").join("GEMINI.md"), "workspace", Some(".gemini/GEMINI.md"), &mut seen_paths, &mut out);
        try_push_rule_file(ws.join(".agents").join("AGENTS.md"), "workspace", Some(".agents/AGENTS.md"), &mut seen_paths, &mut out);
        try_push_rule_file(ws.join(".agent").join("AGENTS.md"), "workspace", Some(".agent/AGENTS.md"), &mut seen_paths, &mut out);

        collect_markdown_rules_in_dir(&ws.join(".agents").join("rules"), "workspace", 0, &mut seen_paths, &mut out);
        collect_markdown_rules_in_dir(&ws.join(".agent").join("rules"), "workspace", 0, &mut seen_paths, &mut out);
        collect_markdown_rules_in_dir(&ws.join(".gemini").join("rules"), "workspace", 0, &mut seen_paths, &mut out);
    }

    if let Some(home) = home_dir {
        try_push_rule_file(home.join(".gemini").join("AGENTS.md"), "global", Some("Global AGENTS.md"), &mut seen_paths, &mut out);
        try_push_rule_file(home.join(".gemini").join("GEMINI.md"), "global", Some("Global GEMINI.md"), &mut seen_paths, &mut out);
        try_push_rule_file(home.join(".gemini").join("config").join("AGENTS.md"), "global", Some("Antigravity AGENTS.md"), &mut seen_paths, &mut out);
        try_push_rule_file(home.join(".gemini").join("config").join("GEMINI.md"), "global", Some("Antigravity GEMINI.md"), &mut seen_paths, &mut out);

        collect_markdown_rules_in_dir(&home.join(".gemini").join("config").join("rules"), "global", 0, &mut seen_paths, &mut out);
        collect_markdown_rules_in_dir(&home.join(".gemini").join("rules"), "global", 0, &mut seen_paths, &mut out);

        let plugins_dir = home.join(".gemini").join("config").join("plugins");
        if let Ok(plugin_entries) = std::fs::read_dir(&plugins_dir) {
            for entry in plugin_entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    let plugin_name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("plugin")
                        .to_string();
                    let rules_dir = p.join("rules");
                    if rules_dir.is_dir() {
                        collect_markdown_rules_in_dir(&rules_dir, "plugin", 0, &mut seen_paths, &mut out);
                    }
                    let root_agents = p.join("AGENTS.md");
                    if root_agents.is_file() {
                        let label = format!("{} (AGENTS.md)", plugin_name);
                        try_push_rule_file(root_agents, "plugin", Some(&label), &mut seen_paths, &mut out);
                    }
                }
            }
        }
    }

    out.sort_by(|a, b| {
        let rank = |s: &str| match s {
            "workspace" => 0,
            "global" => 1,
            _ => 2,
        };
        rank(&a.scope)
            .cmp(&rank(&b.scope))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

#[tauri::command]
pub async fn list_context_rules(workspace_path: Option<String>) -> Result<Vec<ContextRuleItem>, String> {
    tokio::task::spawn_blocking(move || {
        let ws_path_buf = workspace_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !is_unsafe_windows_unc_or_device_path(s) && !has_unsafe_windows_path_segment(s))
            .map(PathBuf::from)
            .filter(|p| p.is_dir());
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .ok()
            .map(PathBuf::from);
        Ok(collect_context_rules(ws_path_buf.as_deref(), home.as_deref()))
    })
    .await
    .map_err(|e| format!("Failed to list context rules: {}", e))?
}

#[tauri::command]
pub async fn save_clipboard_image(
    workspace_path: Option<String>,
    image_base64: String,
    file_name: Option<String>,
) -> Result<String, String> {
    save_clipboard_image_internal(workspace_path.as_deref(), &image_base64, file_name.as_deref())
}

pub fn save_clipboard_image_internal(
    workspace_path: Option<&str>,
    image_base64: &str,
    file_name: Option<&str>,
) -> Result<String, String> {
    let raw_base64 = if let Some(idx) = image_base64.find(',') {
        &image_base64[idx + 1..]
    } else {
        image_base64
    };

    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw_base64.trim())
        .map_err(|e| format!("Failed to decode base64 image data: {}", e))?;

    if bytes.is_empty() {
        return Err("Decoded image data is empty".to_string());
    }

    let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let clean_name = match file_name {
        Some(f) if !f.trim().is_empty() => {
            let sanitized: String = f.chars()
                .filter(|c| c.is_alphanumeric() || *c == '.' || *c == '_' || *c == '-')
                .collect();
            if sanitized.is_empty() {
                format!("screenshot_{}.png", timestamp)
            } else if !sanitized.contains('.') {
                format!("{}.png", sanitized)
            } else {
                sanitized
            }
        }
        _ => format!("screenshot_{}.png", timestamp),
    };

    let (target_file, return_path) = if let Some(ws) = workspace_path {
        let ws_buf = PathBuf::from(ws);
        if ws_buf.exists() && ws_buf.is_dir() {
            let attach_dir = ws_buf.join(".gemini").join("attachments");
            std::fs::create_dir_all(&attach_dir)
                .map_err(|e| format!("Failed to create attachments directory: {}", e))?;
            let file_path = attach_dir.join(&clean_name);
            let rel_path = format!(".gemini/attachments/{}", clean_name);
            (file_path, rel_path)
        } else {
            let fallback_dir = dirs_fallback_attachments()?;
            std::fs::create_dir_all(&fallback_dir)
                .map_err(|e| format!("Failed to create fallback attachments directory: {}", e))?;
            let file_path = fallback_dir.join(&clean_name);
            let ret = file_path.to_string_lossy().replace('\\', "/");
            (file_path, ret)
        }
    } else {
        let fallback_dir = dirs_fallback_attachments()?;
        std::fs::create_dir_all(&fallback_dir)
            .map_err(|e| format!("Failed to create fallback attachments directory: {}", e))?;
        let file_path = fallback_dir.join(&clean_name);
        let ret = file_path.to_string_lossy().replace('\\', "/");
        (file_path, ret)
    };

    std::fs::write(&target_file, &bytes)
        .map_err(|e| format!("Failed to write image file: {}", e))?;

    Ok(return_path)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GeminiSandboxReadiness {
    pub has_sandbox_dockerfile: bool,
    pub sandbox_dockerfile_path: String,
    pub npx_mcp_servers: Vec<String>,
    pub custom_sandbox_image_configured: bool,
    pub recommended_dockerfile: String,
}

/// Builds a workspace `.gemini/sandbox.Dockerfile` that extends the Gemini CLI v0.74+
/// minimal Node 22 sandbox image with global `npm` and `npx` (`#30672`).
pub fn build_gemini_sandbox_dockerfile_content(cli_version: Option<&str>) -> String {
    let raw_tag = cli_version
        .map(str::trim)
        .map(|v| v.trim_start_matches(['v', 'V']))
        .filter(|v| {
            !v.is_empty()
                && v.len() <= 64
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        })
        .unwrap_or("latest");

    format!(
        "# Extends Gemini CLI v0.74+ minimal Node 22 sandbox image with npm & npx\n\
         FROM us-docker.pkg.dev/gemini-code-dev/gemini-cli/sandbox:{}\n\n\
         USER root\n\
         COPY --from=docker.io/library/node:22-bookworm-slim /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm\n\
         RUN ln -sf ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \\\n\
           && ln -sf ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx\n\
         USER node\n",
        raw_tag
    )
}

fn check_custom_sandbox_image_configured(ws_root: &Path) -> bool {
    if std::env::var("GEMINI_SANDBOX_IMAGE")
        .ok()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        return true;
    }
    let has_image_in_settings = |settings_path: &Path| -> bool {
        if !settings_path.is_file() {
            return false;
        }
        std::fs::read_to_string(settings_path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(crate::commands::strip_utf8_bom(&s)).ok())
            .and_then(|v| {
                v.pointer("/tools/sandbox/image")
                    .and_then(|img| img.as_str())
                    .map(|s| !s.trim().is_empty())
            })
            .unwrap_or(false)
    };
    if has_image_in_settings(&ws_root.join(".gemini").join("settings.json")) {
        return true;
    }
    if let Ok(home) = crate::engines::resolve_home_dir() {
        if has_image_in_settings(&home.join(".gemini").join("settings.json")) {
            return true;
        }
    }
    false
}

pub fn check_gemini_sandbox_npm_readiness_internal(
    workspace_path: &str,
    cli_version: Option<&str>,
) -> Result<GeminiSandboxReadiness, String> {
    let ws_root = PathBuf::from(workspace_path.trim());
    let dockerfile_path = ws_root.join(".gemini").join("sandbox.Dockerfile");
    let has_sandbox_dockerfile = dockerfile_path.is_file();

    let active_servers =
        crate::commands::mcp::get_active_mcp_servers_for_session(Some(workspace_path.trim()), "gemini");
    let mut npx_mcp_servers = Vec::new();
    for srv in active_servers {
        if let Some(cmd_str) = srv.get("command").and_then(|c| c.as_str()) {
            let bin_name = Path::new(cmd_str.trim())
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(cmd_str.trim())
                .to_ascii_lowercase();
            if matches!(bin_name.as_str(), "npx" | "npx.cmd" | "npx.bat" | "npm" | "npm.cmd" | "npm.bat") {
                if let Some(name) = srv.get("name").and_then(|n| n.as_str()) {
                    npx_mcp_servers.push(name.to_string());
                }
            }
        }
    }

    let custom_sandbox_image_configured = check_custom_sandbox_image_configured(&ws_root);

    Ok(GeminiSandboxReadiness {
        has_sandbox_dockerfile,
        sandbox_dockerfile_path: dockerfile_path.to_string_lossy().to_string(),
        npx_mcp_servers,
        custom_sandbox_image_configured,
        recommended_dockerfile: build_gemini_sandbox_dockerfile_content(cli_version),
    })
}

#[tauri::command]
pub async fn check_gemini_sandbox_npm_readiness(
    workspace_path: String,
    cli_version: Option<String>,
) -> Result<GeminiSandboxReadiness, String> {
    tokio::task::spawn_blocking(move || {
        check_gemini_sandbox_npm_readiness_internal(&workspace_path, cli_version.as_deref())
    })
    .await
    .map_err(|e| format!("Failed to check sandbox readiness: {}", e))?
}

#[tauri::command]
pub async fn write_gemini_sandbox_dockerfile(
    workspace_path: String,
    cli_version: Option<String>,
    overwrite: Option<bool>,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let trimmed_ws = workspace_path.trim().to_string();
        let validation = validate_workspace_path(trimmed_ws.clone())?;
        if !validation.is_valid {
            return Err(validation
                .error_message
                .unwrap_or_else(|| "Workspace directory is invalid or restricted.".to_string()));
        }
        let ws_root = PathBuf::from(&trimmed_ws);
        let gemini_dir = ws_root.join(".gemini");
        std::fs::create_dir_all(&gemini_dir)
            .map_err(|e| format!("Failed to create .gemini directory: {}", e))?;
        let dockerfile_path = gemini_dir.join("sandbox.Dockerfile");
        if dockerfile_path.exists() && overwrite != Some(true) {
            return Err(format!(
                "{} already exists.",
                dockerfile_path.to_string_lossy()
            ));
        }
        let content = build_gemini_sandbox_dockerfile_content(cli_version.as_deref());
        std::fs::write(&dockerfile_path, content)
            .map_err(|e| format!("Failed to write sandbox.Dockerfile: {}", e))?;
        Ok(dockerfile_path.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("Failed to write sandbox.Dockerfile: {}", e))?
}

fn dirs_fallback_attachments() -> Result<PathBuf, String> {
    if let Ok(appdata) = std::env::var("APPDATA") {
        Ok(PathBuf::from(appdata).join("gemini_desktop").join("attachments"))
    } else if let Ok(home) = std::env::var("USERPROFILE") {
        Ok(PathBuf::from(home).join(".gemini").join("attachments"))
    } else {
        Ok(std::env::temp_dir().join("gemini_desktop_attachments"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftWorkspaceInstructionsResult {
    pub content: String,
    pub source: String,
    pub duration_ms: u64,
    pub engine: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AkboImpactFilesResult {
    pub target_file: String,
    pub related_files: Vec<String>,
    pub akbo_available: bool,
    pub source: String,
}

pub fn strip_markdown_outer_fence(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.starts_with("```") {
        return trimmed.to_string();
    }
    let Some(first_nl) = trimmed.find('\n') else {
        return trimmed.to_string();
    };
    let header = trimmed[3..first_nl].trim().to_ascii_lowercase();
    if !matches!(header.as_str(), "" | "markdown" | "md" | "txt" | "text") {
        return trimmed.to_string();
    }
    let rest = &trimmed[first_nl + 1..];
    if let Some(last_fence) = rest.rfind("\n```") {
        let trailing = rest[last_fence + 4..].trim();
        if trailing.is_empty() {
            return rest[..last_fence].trim().to_string();
        }
    } else if rest.trim_end().ends_with("```") {
        let without_end = rest.trim_end();
        return without_end[..without_end.len() - 3].trim().to_string();
    }
    trimmed.to_string()
}

pub fn normalize_workspace_rel_path(ws_root: &Path, input_path: &str) -> Result<String, String> {
    let trimmed = input_path.trim();
    if trimmed.is_empty()
        || is_unsafe_windows_unc_or_device_path(trimmed)
        || has_unsafe_windows_path_segment(trimmed)
    {
        return Err("Invalid file path.".to_string());
    }
    let candidate = Path::new(trimmed);
    let rel_buf = if candidate.is_absolute() {
        candidate
            .strip_prefix(ws_root)
            .map_err(|_| "Target file must reside inside the workspace root.".to_string())?
            .to_path_buf()
    } else {
        candidate.to_path_buf()
    };
    let normalized = rel_buf
        .to_string_lossy()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_string();
    if normalized.split('/').any(|seg| seg == "..") || normalized.is_empty() {
        return Err("Path traversal segments are not allowed.".to_string());
    }
    Ok(normalized)
}

pub fn extract_akbo_context_related_files(
    json_val: &serde_json::Value,
    target_rel: &str,
    ws_root: &Path,
    limit: usize,
) -> Vec<String> {
    let normalized_target = target_rel.replace('\\', "/").trim_start_matches("./").to_string();
    let target_lower = normalized_target.to_ascii_lowercase();
    let mut related = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut push_candidate = |raw_file: &str| {
        if related.len() >= limit {
            return;
        }
        let clean = raw_file.trim().replace('\\', "/").trim_start_matches("./").to_string();
        if clean.is_empty() || clean.starts_with("knowledge/") || clean.contains("..") {
            return;
        }
        let lower = clean.to_ascii_lowercase();
        if lower == target_lower || !seen.insert(lower) {
            return;
        }
        if ws_root.join(&clean).is_file() {
            related.push(clean);
        }
    };

    if let Some(nodes) = json_val.get("nodes").and_then(|v| v.as_array()) {
        for node in nodes {
            if let Some(file_str) = node.get("file").and_then(|v| v.as_str()) {
                push_candidate(file_str);
            }
        }
    }
    if let Some(callers) = json_val.get("directCallers").and_then(|v| v.as_array()) {
        for entry in callers {
            if let Some(s) = entry.as_str() {
                if let Some((file_part, _sym)) = s.split_once('#') {
                    push_candidate(file_part);
                }
            }
        }
    }
    related
}

#[tauri::command]
pub async fn draft_workspace_instructions(
    state: tauri::State<'_, crate::AppState>,
    workspace_path: String,
    focus_hint: Option<String>,
) -> Result<DraftWorkspaceInstructionsResult, String> {
    let trimmed_ws = workspace_path.trim().to_string();
    let cfg = crate::commands::headless_ai::prepare_headless_run_config(
        &state.db,
        Some("fast"),
        None,
    )?;
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let validation = validate_workspace_path(trimmed_ws.clone())?;
        if !validation.is_valid {
            return Err(validation
                .error_message
                .unwrap_or_else(|| "Workspace directory is invalid or restricted.".to_string()));
        }
        let ws_path = PathBuf::from(&trimmed_ws);
        let (digest_text, source) = match crate::commands::headless_ai::resolve_user_home_dir() {
            Ok(home_dir) => match crate::commands::headless_ai::collect_akbo_harvest_digest(
                Some(job_assigner),
                &ws_path,
                &home_dir,
                focus_hint.as_deref(),
            ) {
                Ok(h) => (h.digest_text, format!("akbo-{}", h.akbo_source)),
                Err(_) => (
                    crate::commands::headless_ai::build_lightweight_workspace_digest(
                        &ws_path,
                        focus_hint.as_deref(),
                    ),
                    "lightweight".to_string(),
                ),
            },
            Err(_) => (
                crate::commands::headless_ai::build_lightweight_workspace_digest(
                    &ws_path,
                    focus_hint.as_deref(),
                ),
                "lightweight".to_string(),
            ),
        };

        let focus_line = focus_hint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("Primary user focus: {}\n\n", s))
            .unwrap_or_default();

        let prompt = format!(
            "Generate concise, high-signal AI coding instructions (suitable for AGENTS.md or workspace custom system instructions) for the repository below in a single turn without invoking any tools.\n\n\
            {}Workspace Architectural Digest:\n{}\n\n\
            Requirements:\n\
            - Maximum 45 lines of clean Markdown.\n\
            - Cover ONLY facts grounded in the digest above (do NOT invent scripts, frameworks, or file paths).\n\
            - Include concise sections: `## Stack & Layout`, `## Build & Verification`, `## Core Guardrails`, `## Scope & Ignore Rules`.\n\
            - Output ONLY the Markdown content (no preamble or conversational filler).",
            focus_line, digest_text
        );

        let out = crate::commands::headless_ai::execute_single_turn_headless_prompt(
            cfg,
            Some(job_assigner),
            &ws_path,
            &prompt,
            std::time::Duration::from_secs(75),
        )?;
        let raw_text = crate::commands::headless_ai::unwrap_headless_response_text(&out.exec)?;
        let content = strip_markdown_outer_fence(&raw_text);
        if content.trim().is_empty() {
            return Err("AI returned empty workspace instructions.".to_string());
        }

        Ok(DraftWorkspaceInstructionsResult {
            content,
            source,
            duration_ms: started.elapsed().as_millis() as u64,
            engine: out.engine_id,
            model: out.model_used,
        })
    })
    .await
    .map_err(|e| format!("Failed to draft workspace instructions: {}", e))?
}

#[tauri::command]
pub async fn write_workspace_agents_md(
    workspace_path: String,
    content: String,
    filename: Option<String>,
    overwrite: Option<bool>,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let trimmed_ws = workspace_path.trim().to_string();
        let validation = validate_workspace_path(trimmed_ws.clone())?;
        if !validation.is_valid {
            return Err(validation
                .error_message
                .unwrap_or_else(|| "Workspace directory is invalid or restricted.".to_string()));
        }
        let target_name = filename
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("AGENTS.md");
        if target_name != "AGENTS.md" && target_name != "GEMINI.md" {
            return Err("Only AGENTS.md or GEMINI.md can be saved at workspace root.".to_string());
        }
        let trimmed_body = content.trim();
        if trimmed_body.is_empty() {
            return Err("Instructions content is empty.".to_string());
        }
        let target_path = PathBuf::from(&trimmed_ws).join(target_name);
        if target_path.exists() && overwrite != Some(true) {
            return Err(format!("{} already exists in workspace.", target_name));
        }
        let normalized_body = format!("{}\n", trimmed_body);
        std::fs::write(&target_path, normalized_body)
            .map_err(|e| format!("Failed to write {}: {}", target_name, e))?;
        Ok(target_path.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("Failed to write workspace instructions: {}", e))?
}

#[tauri::command]
pub async fn get_akbo_impacted_files(
    state: tauri::State<'_, crate::AppState>,
    workspace_path: String,
    file_path: String,
) -> Result<AkboImpactFilesResult, String> {
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let trimmed_ws = workspace_path.trim().to_string();
        let ws_path = PathBuf::from(&trimmed_ws);
        if !ws_path.is_dir() {
            return Err(format!("Workspace directory does not exist: {}", workspace_path));
        }
        let rel_file = normalize_workspace_rel_path(&ws_path, &file_path)?;

        let Ok(runner) = crate::commands::headless_ai::resolve_akbo_runner() else {
            return Ok(AkboImpactFilesResult {
                target_file: rel_file,
                related_files: Vec::new(),
                akbo_available: false,
                source: "none".to_string(),
            });
        };

        let mut related_files = Vec::new();
        let mut source = "akbo-context".to_string();

        let cmd = runner.build_command(
            &["context", &rel_file, "--scope", "symbol", "--depth", "1", "-j"],
            &ws_path,
        );
        if let Ok(exec) = crate::commands::headless_ai::run_command_supervised(
            Some(job_assigner),
            cmd,
            None,
            std::time::Duration::from_secs(20),
            "akbo context",
        ) {
            if let Some(val) =
                crate::commands::headless_ai::extract_json_value_from_text(&exec.stdout)
            {
                related_files = extract_akbo_context_related_files(&val, &rel_file, &ws_path, 5);
            }
        }

        if related_files.is_empty() {
            let impact_cmd = runner.build_command(
                &["impact", &rel_file, "--depth", "1", "-j"],
                &ws_path,
            );
            if let Ok(exec) = crate::commands::headless_ai::run_command_supervised(
                Some(job_assigner),
                impact_cmd,
                None,
                std::time::Duration::from_secs(20),
                "akbo impact",
            ) {
                if let Some(val) =
                    crate::commands::headless_ai::extract_json_value_from_text(&exec.stdout)
                {
                    let extra =
                        extract_akbo_context_related_files(&val, &rel_file, &ws_path, 5);
                    if !extra.is_empty() {
                        related_files = extra;
                        source = "akbo-impact".to_string();
                    }
                }
            }
        }

        Ok(AkboImpactFilesResult {
            target_file: rel_file,
            related_files,
            akbo_available: true,
            source,
        })
    })
    .await
    .map_err(|e| format!("Failed to resolve AKBO impacted files: {}", e))?
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedSkillResult {
    pub skill_name: String,
    pub skill_markdown: String,
    pub source: String,
    pub duration_ms: u64,
    pub engine: String,
    pub model: String,
}

pub fn sanitize_skill_identifier(raw: &str, fallback_from_goal: &str) -> String {
    let source = if raw.trim().is_empty() {
        fallback_from_goal
    } else {
        raw
    };
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in source.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 48 {
            break;
        }
    }
    let clean = slug.trim_matches('-').to_string();
    if is_safe_agent_identifier(&clean) {
        clean
    } else {
        "workspace-workflow".to_string()
    }
}

pub fn save_workspace_skill_internal(
    workspace_path: Option<&str>,
    skill_name: &str,
    skill_markdown: &str,
    scope: &str,
    overwrite: bool,
    home_dir_override: Option<&Path>,
) -> Result<String, String> {
    let clean_name = skill_name.trim().to_string();
    if !is_safe_agent_identifier(&clean_name) {
        return Err("Invalid skill name; use lowercase alphanumeric segments separated by hyphens or underscores.".to_string());
    }
    let clean_body = skill_markdown.trim();
    if clean_body.is_empty() {
        return Err("Skill markdown content cannot be empty.".to_string());
    }

    let target_dir = if scope.eq_ignore_ascii_case("global") {
        let home = home_dir_override
            .map(Path::to_path_buf)
            .or_else(|| crate::commands::headless_ai::resolve_user_home_dir().ok())
            .ok_or_else(|| "Could not determine user home directory.".to_string())?;
        home.join(".gemini").join("config").join("skills").join(&clean_name)
    } else {
        let ws_raw = workspace_path
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Workspace path is required for workspace-scoped skills.".to_string())?;
        let validation = validate_workspace_path(ws_raw.to_string())?;
        if !validation.is_valid {
            return Err(validation
                .error_message
                .unwrap_or_else(|| "Workspace directory is invalid or restricted.".to_string()));
        }
        PathBuf::from(ws_raw).join(".agents").join("skills").join(&clean_name)
    };

    let skill_file = target_dir.join("SKILL.md");
    if skill_file.exists() && !overwrite {
        return Err(format!("Skill '{}' already exists at {}.", clean_name, skill_file.to_string_lossy()));
    }
    std::fs::create_dir_all(&target_dir)
        .map_err(|e| format!("Failed to create skill directory: {}", e))?;
    std::fs::write(&skill_file, format!("{}\n", clean_body))
        .map_err(|e| format!("Failed to write SKILL.md: {}", e))?;
    Ok(skill_file.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn generate_workspace_skill(
    state: tauri::State<'_, crate::AppState>,
    workspace_path: String,
    goal: String,
    skill_name: Option<String>,
) -> Result<GeneratedSkillResult, String> {
    let trimmed_goal = goal.trim().to_string();
    if trimmed_goal.is_empty() {
        return Err("Please describe the workflow or skill goal.".to_string());
    }
    let cfg = crate::commands::headless_ai::prepare_headless_run_config(
        &state.db,
        Some("fast"),
        None,
    )?;
    let job_assigner = state.supervisor.job_assigner();
    let trimmed_ws = workspace_path.trim().to_string();
    tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let validation = validate_workspace_path(trimmed_ws.clone())?;
        if !validation.is_valid {
            return Err(validation
                .error_message
                .unwrap_or_else(|| "Workspace directory is invalid or restricted.".to_string()));
        }
        let ws_path = PathBuf::from(&trimmed_ws);
        let safe_name = sanitize_skill_identifier(
            skill_name.as_deref().unwrap_or(""),
            &trimmed_goal,
        );

        let (digest_text, source) = match crate::commands::headless_ai::resolve_user_home_dir() {
            Ok(home_dir) => match crate::commands::headless_ai::collect_akbo_harvest_digest(
                Some(job_assigner),
                &ws_path,
                &home_dir,
                Some(&trimmed_goal),
            ) {
                Ok(h) => (h.digest_text, format!("akbo-{}", h.akbo_source)),
                Err(_) => (
                    crate::commands::headless_ai::build_lightweight_workspace_digest(
                        &ws_path,
                        Some(&trimmed_goal),
                    ),
                    "lightweight".to_string(),
                ),
            },
            Err(_) => (
                crate::commands::headless_ai::build_lightweight_workspace_digest(
                    &ws_path,
                    Some(&trimmed_goal),
                ),
                "lightweight".to_string(),
            ),
        };

        let prompt = format!(
            "Create a focused Antigravity `SKILL.md` file in a single turn without running tools.\n\n\
            Target skill identifier: `{}`\n\
            Requested workflow / capability: {}\n\n\
            Workspace Context Digest:\n{}\n\n\
            Output ONLY valid Markdown for `SKILL.md` starting cleanly with YAML frontmatter:\n\
            ---\n\
            name: {}\n\
            description: <one crisp sentence explaining when to use this skill>\n\
            ---\n\
            Follow frontmatter with clear numbered steps, exact grounded commands/paths from the digest (never invented), and a short verification gate (<= 60 lines total).",
            safe_name, trimmed_goal, digest_text, safe_name
        );

        let out = crate::commands::headless_ai::execute_single_turn_headless_prompt(
            cfg,
            Some(job_assigner),
            &ws_path,
            &prompt,
            std::time::Duration::from_secs(75),
        )?;
        let raw_text = crate::commands::headless_ai::unwrap_headless_response_text(&out.exec)?;
        let skill_markdown = strip_markdown_outer_fence(&raw_text);
        if skill_markdown.trim().is_empty() {
            return Err("AI returned empty skill markdown.".to_string());
        }

        Ok(GeneratedSkillResult {
            skill_name: safe_name,
            skill_markdown,
            source,
            duration_ms: started.elapsed().as_millis() as u64,
            engine: out.engine_id,
            model: out.model_used,
        })
    })
    .await
    .map_err(|e| format!("Failed to generate workspace skill: {}", e))?
}

#[tauri::command]
pub async fn save_workspace_skill(
    workspace_path: Option<String>,
    skill_name: String,
    skill_markdown: String,
    scope: String,
    overwrite: Option<bool>,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        save_workspace_skill_internal(
            workspace_path.as_deref(),
            &skill_name,
            &skill_markdown,
            &scope,
            overwrite == Some(true),
            None,
        )
    })
    .await
    .map_err(|e| format!("Failed to save skill: {}", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_workspace_dir() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_read_dir_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        // Create a root file and a root subfolder
        std::fs::write(temp_dir.join("root_file.txt"), "hello").unwrap();
        let sub_dir = temp_dir.join("src");
        std::fs::create_dir_all(&sub_dir).unwrap();
        std::fs::write(sub_dir.join("main.rs"), "fn main() {}").unwrap();

        // Create ignored folder
        let git_dir = temp_dir.join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(git_dir.join("config"), "").unwrap();

        // 1. Read root directory
        let root_entries = read_workspace_dir_internal(&temp_dir, None).expect("failed to read root dir");
        // Should contain "src" (dir) and "root_file.txt" (file), but NOT ".git"
        assert_eq!(root_entries.len(), 2);
        assert!(root_entries[0].is_dir);
        assert_eq!(root_entries[0].name, "src");
        assert_eq!(root_entries[0].relative_path, "src");

        assert!(!root_entries[1].is_dir);
        assert_eq!(root_entries[1].name, "root_file.txt");
        assert_eq!(root_entries[1].relative_path, "root_file.txt");
        assert_eq!(root_entries[1].extension.as_deref(), Some("txt"));

        // 2. Read subfolder dynamically
        let sub_entries = read_workspace_dir_internal(&temp_dir, Some("src")).expect("failed to read sub dir");
        assert_eq!(sub_entries.len(), 1);
        assert_eq!(sub_entries[0].name, "main.rs");
        assert_eq!(sub_entries[0].relative_path, "src/main.rs");
        assert_eq!(sub_entries[0].extension.as_deref(), Some("rs"));

        // Cleanup
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_search_workspace_files() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_search_ws_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        std::fs::write(temp_dir.join("readme.md"), "# Test").unwrap();

        let src_dir = temp_dir.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(src_dir.join("app.svelte"), "<div/>").unwrap();
        std::fs::write(src_dir.join("SolutionExplorer.svelte"), "<script/>").unwrap();

        let nm_dir = temp_dir.join("node_modules");
        std::fs::create_dir_all(&nm_dir).unwrap();
        std::fs::write(nm_dir.join("ignored.svelte"), "").unwrap();

        // 1. Search for "solution" - should match only SolutionExplorer.svelte
        let res = search_workspace_files_internal(&temp_dir, "solution", 100, None).expect("search failed");
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].name, "SolutionExplorer.svelte");
        assert_eq!(res[0].relative_path, "src/SolutionExplorer.svelte");
        assert!(!res[0].is_dir);

        // 2. Search for "svelte" - should match app.svelte and SolutionExplorer.svelte, but NOT node_modules
        let svelte_res = search_workspace_files_internal(&temp_dir, "svelte", 100, None).expect("search failed");
        assert_eq!(svelte_res.len(), 2);
        assert_eq!(svelte_res[0].name, "app.svelte");
        assert_eq!(svelte_res[1].name, "SolutionExplorer.svelte");

        // 3. Search for "src" (folder name) - should return 0 because path is not matched, only filename
        let path_res = search_workspace_files_internal(&temp_dir, "src", 100, None).expect("search failed");
        assert_eq!(path_res.len(), 0);

        // 3b. Path-qualified search with '/' or '\' matches relative_path cleanly
        let qualified_res = search_workspace_files_internal(&temp_dir, "src/app", 100, None).expect("search failed");
        assert_eq!(qualified_res.len(), 1);
        assert_eq!(qualified_res[0].relative_path, "src/app.svelte");

        let qualified_win_res = search_workspace_files_internal(&temp_dir, "src\\app", 100, None).expect("search failed");
        assert_eq!(qualified_win_res.len(), 1);
        assert_eq!(qualified_win_res[0].relative_path, "src/app.svelte");

        // 4. Search with limit = 1
        let limited = search_workspace_files_internal(&temp_dir, "svelte", 1, None).expect("search failed");
        assert_eq!(limited.len(), 1);

        // 5. Test search cancellation token
        let token = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1));
        // Pass mismatched ID (simulating cancellation) -> should abort and return 0
        let cancelled = search_workspace_files_internal(&temp_dir, "svelte", 100, Some((&token, 999))).expect("search failed");
        assert_eq!(cancelled.len(), 0);

        // Pass matching ID -> should return results
        let valid = search_workspace_files_internal(&temp_dir, "svelte", 100, Some((&token, 1))).expect("search failed");
        assert_eq!(valid.len(), 2);

        // Cleanup
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_open_workspace_file_not_found() {
        let non_existent = "C:/path/to/definitely/non_existent_file.xyz";
        let res = open_workspace_file(non_existent.to_string(), None, None, None);
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("File does not exist"));
    }

    #[test]
    fn test_normalize_open_target_web_urls() {
        let target = normalize_open_target("https://github.com/google/gemini", None).unwrap();
        assert!(target.is_url);
        assert_eq!(target.path.to_str().unwrap(), "https://github.com/google/gemini");

        let target_http = normalize_open_target("http://localhost:5173", None).unwrap();
        assert!(target_http.is_url);
        assert_eq!(target_http.path.to_str().unwrap(), "http://localhost:5173");
    }

    #[test]
    fn test_normalize_open_target_file_uri_and_anchors() {
        // file:/// with line range anchor #L10-L20 and percent encoding
        let target = normalize_open_target("file:///C:/My%20Projects/doc.md#L10-L20", None).unwrap();
        assert!(!target.is_url);
        let path_str = target.path.to_str().unwrap().replace('\\', "/");
        assert_eq!(path_str, "C:/My Projects/doc.md");
        assert_eq!(target.line, Some(10));

        // file:// prefix
        let target2 = normalize_open_target("file://C:/notes.txt?v=1", None).unwrap();
        let path2_str = target2.path.to_str().unwrap().replace('\\', "/");
        assert_eq!(path2_str, "C:/notes.txt");
    }

    #[test]
    fn test_normalize_open_target_workspace_relative() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_open_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let target_file = temp_dir.join("PROJECT_ANALYSIS.md");
        std::fs::write(&target_file, "# Analysis").unwrap();

        // Resolving relative "PROJECT_ANALYSIS.md" against workspace directory
        let target = normalize_open_target("PROJECT_ANALYSIS.md", Some(&temp_dir)).unwrap();
        assert!(!target.is_url);
        assert_eq!(target.path, target_file);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_normalize_open_target_line_and_col_numbers() {
        // api/main.py:179
        let (p1, l1, c1) = parse_target_line_col("api/main.py:179");
        assert_eq!(p1, "api/main.py");
        assert_eq!(l1, Some(179));
        assert_eq!(c1, None);

        // api/main.py:179:15
        let (p2, l2, c2) = parse_target_line_col("api/main.py:179:15");
        assert_eq!(p2, "api/main.py");
        assert_eq!(l2, Some(179));
        assert_eq!(c2, Some(15));

        // api/main.py:179-185
        let (p3, l3, c3) = parse_target_line_col("api/main.py:179-185");
        assert_eq!(p3, "api/main.py");
        assert_eq!(l3, Some(179));
        assert_eq!(c3, None);

        // Windows drive letter with line number: C:\project\api\main.py:673
        let (p4, l4, c4) = parse_target_line_col("C:\\project\\api\\main.py:673");
        assert_eq!(p4, "C:\\project\\api\\main.py");
        assert_eq!(l4, Some(673));
        assert_eq!(c4, None);

        // Parentheses: api/main.py(946)
        let (p5, l5, _) = parse_target_line_col("api/main.py(946)");
        assert_eq!(p5, "api/main.py");
        assert_eq!(l5, Some(946));

        // Function annotation: api/main.py (upload_file)
        let (p6, _, _) = parse_target_line_col("api/main.py (upload_file)");
        assert_eq!(p6, "api/main.py");
    }

    #[test]
    fn test_normalize_open_target_does_not_expand_non_home_tilde_names() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_tilde_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let rel_file = temp_dir.join("~backup");
        std::fs::write(&rel_file, "ok").unwrap();

        let target = normalize_open_target("~backup", Some(&temp_dir)).unwrap();
        assert!(!target.is_url);
        assert_eq!(target.path, rel_file);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_fuzzy_workspace_search_and_line_stripping() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_fuzzy_{}", uuid::Uuid::new_v4()));
        let sub_dir = temp_dir.join("backend").join("api");
        std::fs::create_dir_all(&sub_dir).unwrap();
        let target_file = sub_dir.join("main.py");
        std::fs::write(&target_file, "print('hello')").unwrap();

        // Target specifies relative "api/main.py:179" which lives in backend/api/main.py
        let target = normalize_open_target("api/main.py:179", Some(&temp_dir)).unwrap();
        assert_eq!(target.line, Some(179));
        assert_eq!(target.path, target_file);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_open_workspace_file_create_if_missing() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_create_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let missing_path = temp_dir.join("new_dir").join("new_file.py");

        assert!(!missing_path.exists());
        let res = open_workspace_file(
            missing_path.to_string_lossy().to_string(),
            None,
            Some(temp_dir.to_string_lossy().to_string()),
            Some(true),
        );
        // It should have created the file on disk
        assert!(missing_path.exists());
        let _ = res; // Opening might succeed or fallback to notepad

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_walk_workspace_dir_filtering_and_depth() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_walk_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        // Valid files & subdirectories
        std::fs::write(temp_dir.join("root.txt"), "root").unwrap();
        let src_dir = temp_dir.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(src_dir.join("lib.rs"), "pub fn test() {}").unwrap();

        let deep_dir = src_dir.join("deep");
        std::fs::create_dir_all(&deep_dir).unwrap();
        std::fs::write(deep_dir.join("nested.rs"), "// deep").unwrap();

        // Ignored directories
        let git_dir = temp_dir.join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(git_dir.join("config"), "").unwrap();

        let nm_dir = temp_dir.join("node_modules").join("pkg");
        std::fs::create_dir_all(&nm_dir).unwrap();
        std::fs::write(nm_dir.join("index.js"), "").unwrap();

        let mut entries = Vec::new();
        walk_workspace_dir(&temp_dir, &temp_dir, 0, 7, &mut entries);

        let relative_paths: Vec<String> = entries.iter().map(|e| e.relative_path.clone()).collect();
        assert!(relative_paths.contains(&"root.txt".to_string()));
        assert!(relative_paths.contains(&"src".to_string()));
        assert!(relative_paths.contains(&"src/lib.rs".to_string()));
        assert!(relative_paths.contains(&"src/deep/nested.rs".to_string()));

        // Verify ignored paths are NOT present
        assert!(!relative_paths.iter().any(|p| p.starts_with(".git")));
        assert!(!relative_paths.iter().any(|p| p.starts_with("node_modules")));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_check_directory_exists() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_check_dir_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let file_path = temp_dir.join("some_file.txt");
        std::fs::write(&file_path, "hello").unwrap();

        // Existing directory → true
        let result = check_directory_exists(temp_dir.to_string_lossy().to_string()).unwrap();
        assert!(result);

        // Non-existent path → false
        let result = check_directory_exists("C:/definitely/nonexistent/path".to_string()).unwrap();
        assert!(!result);

        // File (not a directory) → false
        let result = check_directory_exists(file_path.to_string_lossy().to_string()).unwrap();
        assert!(!result);

        // Empty string → false
        let result = check_directory_exists("".to_string()).unwrap();
        assert!(!result);

        // Whitespace-only → false
        let result = check_directory_exists("   ".to_string()).unwrap();
        assert!(!result);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_validate_workspace_path() {
        // Empty path
        let empty_res = validate_workspace_path("".to_string()).unwrap();
        assert!(!empty_res.is_valid);
        assert!(!empty_res.exists);

        // Non-existent path
        let non_exist = validate_workspace_path("C:/definitely/not_a_real_folder_xyz_123".to_string()).unwrap();
        assert!(!non_exist.is_valid);
        assert!(!non_exist.exists);

        // Root drive rejection
        let root_c = validate_workspace_path("C:\\".to_string()).unwrap();
        assert!(!root_c.is_valid);
        assert!(root_c.error_message.unwrap().contains("root drive"));

        // Valid temp subfolder
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_ws_val_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let val_temp = validate_workspace_path(temp_dir.to_string_lossy().to_string()).unwrap();
        // Since it's inside %TEMP%, it should be flagged as temporary directory
        assert!(!val_temp.is_valid);
        assert!(val_temp.error_message.unwrap().contains("Temporary"));

        let _ = std::fs::remove_dir_all(&temp_dir);

        // Valid user folder
        if let Ok(home) = std::env::var("USERPROFILE") {
            let home_val = validate_workspace_path(home).unwrap();
            assert!(home_val.is_valid);
            assert!(home_val.exists);
        }

        // UNC / device / NT object paths must be rejected without touching network
        let unc_res = validate_workspace_path(r"\\evil-server\share\repo".to_string()).unwrap();
        assert!(!unc_res.is_valid);
        assert!(unc_res.error_message.unwrap().contains("UNC"));

        let dev_res = validate_workspace_path(r"\\.\PhysicalDrive0".to_string()).unwrap();
        assert!(!dev_res.is_valid);

        let nt_res = validate_workspace_path(r"\??\C:\Users".to_string()).unwrap();
        assert!(!nt_res.is_valid);

        assert!(normalize_open_target(r"\\10.0.0.5\share\secret.txt", None).is_err());
        assert!(normalize_open_target("file://evil-host/share/doc.md", None).is_err());
    }

    #[test]
    fn test_get_default_workspace_dir() {
        let dir = get_default_workspace_dir().unwrap();
        assert!(!dir.is_empty());
    }

    #[test]
    fn test_save_clipboard_image_internal() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_img_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        // 1. Valid base64 with data URL prefix
        let sample_bytes = b"fake-png-content";
        let encoded = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(sample_bytes));

        let res = save_clipboard_image_internal(Some(&temp_dir.to_string_lossy()), &encoded, Some("test_shot.png")).unwrap();
        assert_eq!(res, ".gemini/attachments/test_shot.png");
        assert!(temp_dir.join(".gemini").join("attachments").join("test_shot.png").is_file());

        // 2. Empty data error
        let empty_res = save_clipboard_image_internal(Some(&temp_dir.to_string_lossy()), "", None);
        assert!(empty_res.is_err());

        // 3. Fallback without workspace
        let res_no_ws = save_clipboard_image_internal(None, &encoded, Some("fallback.png")).unwrap();
        assert!(res_no_ws.ends_with("fallback.png"));

        // 4. Invalid base64 payload returns error
        let invalid_res = save_clipboard_image_internal(Some(&temp_dir.to_string_lossy()), "data:image/png;base64,!!!invalid-base64!!!", None);
        assert!(invalid_res.is_err());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_probe_workspace_context_and_create_directory() {
        // Test safe non-temp project path under USERPROFILE if available, otherwise validate EDR guard rejects %TEMP%
        let temp_sub = std::env::temp_dir().join(format!("gemini_test_probe_{}", uuid::Uuid::new_v4()));
        let err_create = create_workspace_directory(temp_sub.to_string_lossy().to_string());
        assert!(err_create.is_err(), "Creating workspace directory inside %TEMP% must be rejected by EDR guard");

        // Probe a real directory containing git, AGENTS.md, package.json, Cargo.toml, and .gemini/skills
        let probe_dir = std::env::temp_dir().join(format!("gemini_probe_fixture_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(probe_dir.join(".git")).unwrap();
        std::fs::create_dir_all(probe_dir.join(".gemini").join("skills")).unwrap();
        std::fs::write(probe_dir.join("AGENTS.md"), "# Rules").unwrap();
        std::fs::write(probe_dir.join("package.json"), "{}").unwrap();

        let probe = probe_workspace_context(probe_dir.to_string_lossy().to_string()).unwrap();
        assert!(!probe.validation.is_valid); // %TEMP% flagged by EDR guard
        assert!(!probe.suggested_name.is_empty());

        // Probe the actual repository root (not in %TEMP%) to verify git/stack/instructions detection
        if let Ok(cwd) = std::env::current_dir() {
            let repo_root = if cwd.ends_with("src-tauri") {
                cwd.parent().unwrap_or(&cwd).to_path_buf()
            } else {
                cwd
            };
            if repo_root.join("package.json").is_file() {
                let repo_probe = probe_workspace_context(repo_root.to_string_lossy().to_string()).unwrap();
                assert!(repo_probe.validation.is_valid);
                assert!(repo_probe.validation.exists);
                assert!(repo_probe.has_git);
                assert!(repo_probe.has_agents_md);
                assert!(repo_probe.detected_stack.contains(&"Node / TS".to_string()));
                assert!(repo_probe.detected_stack.contains(&"Rust".to_string()));
            }
        }

        let _ = std::fs::remove_dir_all(&probe_dir);
    }

    #[test]
    fn test_dot_agent_probing_and_persona_parsing() {
        let temp_ws = std::env::temp_dir().join(format!("gemini_agent_probe_{}", uuid::Uuid::new_v4()));
        let dot_agent_agents = temp_ws.join(".agent").join("agents");
        let dot_agent_skills = temp_ws.join(".agent").join("skills").join("my-skill");
        std::fs::create_dir_all(&dot_agent_agents).unwrap();
        std::fs::create_dir_all(&dot_agent_skills).unwrap();
        std::fs::write(temp_ws.join(".agent").join("AGENTS.md"), "# Agent rules").unwrap();
        std::fs::write(
            dot_agent_agents.join("architect.md"),
            "---\nname: architect\ndescription: System architect persona\n---\nInstructions",
        )
        .unwrap();

        let guarded = probe_workspace_context(temp_ws.to_string_lossy().to_string()).unwrap();
        assert!(!guarded.validation.is_valid);

        let probe = probe_directory_signals(
            &temp_ws,
            WorkspacePathValidation {
                is_valid: true,
                exists: true,
                error_message: None,
            },
            "agent-probe".to_string(),
        );
        assert!(probe.has_dot_agent);
        assert!(probe.has_agents_md);
        assert!(probe.has_agents_skills);

        let local_personas = collect_local_agent_personas(Some(&temp_ws), None);
        assert_eq!(local_personas.len(), 1);
        assert_eq!(local_personas[0].name, "architect");
        assert_eq!(
            local_personas[0].description.as_deref(),
            Some("System architect persona")
        );

        // Save nested workspace + global agents in .agents/agents/<name>/agent.md and ~/.gemini/config/agents/<name>/agent.md
        let fake_home = temp_ws.join("fake_home");
        let saved_ws = save_custom_agent_definition_internal(
            SaveCustomAgentPayload {
                scope: "workspace".to_string(),
                workspace_path: Some(temp_ws.to_string_lossy().to_string()),
                name: "security-auditor".to_string(),
                description: "Audits changes for flaws".to_string(),
                body: "Review every diff carefully.".to_string(),
                tools: vec!["read_file".to_string(), "grep_search".to_string()],
                model: Some("pro".to_string()),
                subagent: Some(true),
                main_agent: Some(false),
                command_execution_policy: Some("sandbox".to_string()),
                existing_file_path: None,
            },
            Some(&fake_home),
        )
        .unwrap();
        assert_eq!(saved_ws.name, "security-auditor");
        assert_eq!(saved_ws.tools, vec!["read_file", "grep_search"]);
        assert_eq!(saved_ws.model.as_deref(), Some("pro"));
        assert_eq!(saved_ws.subagent, Some(true));
        assert_eq!(saved_ws.main_agent, Some(false));
        assert_eq!(saved_ws.command_execution_policy.as_deref(), Some("sandbox"));

        let saved_global = save_custom_agent_definition_internal(
            SaveCustomAgentPayload {
                scope: "global".to_string(),
                workspace_path: None,
                name: "docs-writer".to_string(),
                description: "Maintains markdown docs".to_string(),
                body: "Keep docs concise.".to_string(),
                tools: vec!["read_file".to_string(), "edit_file".to_string()],
                model: None,
                subagent: Some(true),
                main_agent: Some(true),
                command_execution_policy: None,
                existing_file_path: None,
            },
            Some(&fake_home),
        )
        .unwrap();
        assert_eq!(saved_global.scope.as_deref(), Some("global"));

        // Verify flat <name>.md edits happen in place and preserve unrecognized YAML frontmatter
        let flat_global_dir = fake_home.join(".gemini").join("config").join("agents");
        let flat_planner_path = flat_global_dir.join("planner.md");
        std::fs::write(
            &flat_planner_path,
            "---\nname: planner\ndescription: \"Lead planner\"\ntools:\n  - read_file\n  - invoke_subagent\n  - send_message\nmodel: gemini-helium-xhigh\ncommandExecutionPolicy: auto\nsubagent: false\nmainAgent: true\nagents:\n  - executor.md\n  - verifier.md\nskills:\n  - skills/plan-check\nexcludeDefaultComponents: true\n# custom note\ninheritCustomizations: true\n---\n\n# Role\nOriginal planner.\n",
        )
        .unwrap();
        let parsed_planner = parse_agent_markdown_metadata(&flat_planner_path, "global", None).unwrap();
        assert!(parsed_planner.extra_frontmatter.as_deref().unwrap_or("").contains("agents:\n  - executor.md\n  - verifier.md"));
        assert_eq!(parsed_planner.model.as_deref(), Some("gemini-helium-xhigh"));
        assert_eq!(parsed_planner.command_execution_policy.as_deref(), Some("auto"));

        let resaved_planner = save_custom_agent_definition_internal(
            SaveCustomAgentPayload {
                scope: "global".to_string(),
                workspace_path: None,
                name: "planner".to_string(),
                description: "Lead planner updated".to_string(),
                body: "# Role\nUpdated planner.".to_string(),
                tools: vec!["read_file".to_string(), "invoke_subagent".to_string(), "send_message".to_string()],
                model: Some("gemini-helium-xhigh".to_string()),
                subagent: Some(false),
                main_agent: Some(true),
                command_execution_policy: Some("auto".to_string()),
                existing_file_path: Some(flat_planner_path.to_string_lossy().to_string()),
            },
            Some(&fake_home),
        )
        .unwrap();
        assert_eq!(
            std::fs::canonicalize(resaved_planner.file_path.as_deref().unwrap()).unwrap(),
            std::fs::canonicalize(&flat_planner_path).unwrap()
        );
        assert!(!flat_global_dir.join("planner").join("agent.md").exists());
        let resaved_raw = std::fs::read_to_string(&flat_planner_path).unwrap();
        assert!(resaved_raw.contains("agents:\n  - executor.md\n  - verifier.md"));
        assert!(resaved_raw.contains("skills:\n  - skills/plan-check"));
        assert!(resaved_raw.contains("excludeDefaultComponents: true"));
        assert!(resaved_raw.contains("inheritCustomizations: true"));
        assert!(resaved_raw.contains("# custom note"));
        assert!(resaved_raw.contains("model: gemini-helium-xhigh"));
        assert!(resaved_raw.contains("commandExecutionPolicy: auto"));
        assert!(resaved_raw.contains("Updated planner."));

        // Reject existing_file_path pointing outside the requested scope directory
        assert!(save_custom_agent_definition_internal(
            SaveCustomAgentPayload {
                scope: "workspace".to_string(),
                workspace_path: Some(temp_ws.to_string_lossy().to_string()),
                name: "planner".to_string(),
                description: "Should fail scope check".to_string(),
                body: "nope".to_string(),
                tools: vec!["read_file".to_string()],
                model: None,
                subagent: Some(true),
                main_agent: Some(true),
                command_execution_policy: None,
                existing_file_path: Some(flat_planner_path.to_string_lossy().to_string()),
            },
            Some(&fake_home),
        )
        .is_err());
        let _ = std::fs::remove_file(&flat_planner_path);

        let collected_all = collect_local_agent_personas(Some(&temp_ws), Some(&fake_home));
        assert_eq!(collected_all.len(), 3);
        assert!(collected_all.iter().any(|p| p.name == "docs-writer" && p.scope.as_deref() == Some("global")));

        // Delete enforces strict allowed-directory containment and cleans empty folder
        assert!(delete_custom_agent_definition_internal(
            "../outside.md",
            Some(&temp_ws.to_string_lossy()),
            Some(&fake_home)
        )
        .is_err());
        let saved_global_path = saved_global.file_path.unwrap();
        assert!(delete_custom_agent_definition_internal(
            &saved_global_path,
            Some(&temp_ws.to_string_lossy()),
            Some(&fake_home)
        )
        .unwrap());
        assert!(!PathBuf::from(&saved_global_path).exists());

        let cli_personas = parse_agy_agents_output(
            "Available agents:\n  security-reviewer\tAudits code for vulnerabilities\n- researcher: Explores docs\nUsage: agy.exe agent [flags]",
        );
        assert_eq!(cli_personas.len(), 2);
        assert_eq!(cli_personas[0].name, "security-reviewer");
        assert_eq!(cli_personas[1].name, "researcher");

        let _ = std::fs::remove_dir_all(&temp_ws);
    }

    #[test]
    fn test_read_workspace_dir_rejects_parent_traversal_even_when_missing() {
        let temp_ws = std::env::temp_dir().join(format!("gemini_ws_guard_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_ws).unwrap();
        let res = read_workspace_dir_internal(&temp_ws, Some("../nonexistent_escape"));
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("Access denied"));
        let _ = std::fs::remove_dir_all(&temp_ws);
    }

    #[test]
    fn test_windows_ads_reserved_devices_and_hash_uri_normalization() {
        // NTFS Alternate Data Streams, reserved DOS devices, trailing dots/spaces, loopback shares
        assert!(has_unsafe_windows_path_segment("C:\\repo\\file.txt:Zone.Identifier"));
        assert!(has_unsafe_windows_path_segment("src/foo:$DATA"));
        assert!(has_unsafe_windows_path_segment("C:\\repo\\CON"));
        assert!(has_unsafe_windows_path_segment("C:\\repo\\nul.json"));
        assert!(has_unsafe_windows_path_segment("COM1"));
        assert!(has_unsafe_windows_path_segment("LPT9.log"));
        assert!(has_unsafe_windows_path_segment("C:\\repo\\file.txt "));
        assert!(has_unsafe_windows_path_segment("C:\\repo\\.env."));
        assert!(has_unsafe_windows_path_segment("localhost\\c$\\Windows\\System32"));
        assert!(is_unsafe_windows_unc_or_device_path("file://localhost/c$/Windows/win.ini"));
        assert!(is_unsafe_windows_unc_or_device_path("127.0.0.1\\admin$\\foo"));

        // Safe ordinary filenames stay permitted
        assert!(!has_unsafe_windows_path_segment("C:\\repo\\src\\nul_helper.rs"));
        assert!(!has_unsafe_windows_path_segment("C:\\repo\\dir#1\\SKILL.md"));
        assert!(!has_unsafe_windows_path_segment("src/con_utils.ts"));

        // Preserves '#' in directory names while still parsing #L12 anchors on the leaf file
        let (p_dir_hash, l1, _) = parse_target_line_col("C:\\work\\dir#1\\SKILL.md");
        assert_eq!(p_dir_hash, "C:\\work\\dir#1\\SKILL.md");
        assert_eq!(l1, None);

        let (p_dir_anchor, l2, _) = parse_target_line_col("C:\\work\\dir#1\\SKILL.md#L12");
        assert_eq!(p_dir_anchor, "C:\\work\\dir#1\\SKILL.md");
        assert_eq!(l2, Some(12));

        // UTF-8 percent decoding (single-pass; preserves %25 as literal %)
        assert_eq!(percent_decode("caf%C3%A9%20%231%2520.md"), "café #1%20.md");

        // Real '#' filename on disk opens cleanly while ADS target is rejected
        let temp_ws = std::env::temp_dir().join(format!("gemini_hash_ws_{}", uuid::Uuid::new_v4()));
        let hash_dir = temp_ws.join("c#guide");
        std::fs::create_dir_all(&hash_dir).unwrap();
        let hash_file = hash_dir.join("notes#1.md");
        std::fs::write(&hash_file, "# Guide").unwrap();

        let resolved = normalize_open_target(&hash_file.to_string_lossy(), Some(&temp_ws)).unwrap();
        assert_eq!(resolved.path, hash_file);
        assert_eq!(resolved.line, None);

        let ads_err = normalize_open_target(&format!("{}:Zone.Identifier", hash_file.to_string_lossy()), Some(&temp_ws));
        assert!(ads_err.is_err());

        let _ = std::fs::remove_dir_all(&temp_ws);
    }

    #[test]
    fn test_collect_context_rules_workspace_global_and_plugins() {
        let tmp = std::env::temp_dir().join(format!("gemini_rules_test_{}", uuid::Uuid::new_v4()));
        let ws = tmp.join("ws");
        let home = tmp.join("home");
        std::fs::create_dir_all(ws.join(".agents").join("rules")).unwrap();
        std::fs::create_dir_all(home.join(".gemini").join("config").join("rules")).unwrap();
        std::fs::create_dir_all(home.join(".gemini").join("config").join("plugins").join("bio").join("rules")).unwrap();

        std::fs::write(ws.join("AGENTS.md"), "# Workspace Agent Rules\nAlways test.").unwrap();
        std::fs::write(
            ws.join(".agents").join("rules").join("release.md"),
            "---\nname: release-checklist\ndescription: Manual release checks\ntrigger: manual\n---\nRun cargo test before tagging.",
        )
        .unwrap();
        std::fs::write(
            home.join(".gemini").join("config").join("rules").join("style.md"),
            "Prefer concise functions.",
        )
        .unwrap();
        std::fs::write(
            home.join(".gemini").join("config").join("plugins").join("bio").join("rules").join("AGENTS.md"),
            "Use interactive sidecars.",
        )
        .unwrap();

        let rules = collect_context_rules(Some(&ws), Some(&home));
        assert!(rules.iter().any(|r| r.scope == "workspace" && r.name == "AGENTS.md"));
        let release = rules.iter().find(|r| r.name == "release-checklist").unwrap();
        assert_eq!(release.scope, "workspace");
        assert_eq!(release.trigger.as_deref(), Some("manual"));
        assert_eq!(release.description.as_deref(), Some("Manual release checks"));
        assert!(release.content.contains("Run cargo test"));
        assert!(rules.iter().any(|r| r.scope == "global" && r.name == "style"));
        assert!(rules.iter().any(|r| r.scope == "plugin" && r.content.contains("interactive sidecars")));

        // Verify 24 KB UTF-8 safe rule truncation and UNC/ADS rejection
        let long_unicode = "α".repeat(15_000);
        let truncated_rule = truncate_rule_content_utf8(&long_unicode, MAX_RULE_CONTENT_BYTES);
        assert!(truncated_rule.ends_with("...[truncated at 24 KB]"));
        assert!(truncated_rule.len() <= MAX_RULE_CONTENT_BYTES + 32);
        assert!(parse_context_rule_file(Path::new(r"\\evil-server\share\AGENTS.md"), "workspace", None).is_none());
        assert!(parse_context_rule_file(Path::new("C:\\repo\\file.md:Zone.Identifier"), "workspace", None).is_none());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_gemini_sandbox_dockerfile_generation_and_readiness() {
        let df = build_gemini_sandbox_dockerfile_content(Some("v0.74.0"));
        assert!(df.contains("FROM us-docker.pkg.dev/gemini-code-dev/gemini-cli/sandbox:0.74.0"));
        assert!(df.contains("/usr/local/bin/npx"));

        let fallback_df = build_gemini_sandbox_dockerfile_content(Some("bad version with spaces!"));
        assert!(fallback_df.contains("FROM us-docker.pkg.dev/gemini-code-dev/gemini-cli/sandbox:latest"));

        let tmp = std::env::temp_dir().join(format!("gemini_sb_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(tmp.join(".gemini")).unwrap();
        let settings = serde_json::json!({
            "mcpServers": {
                "playwright": { "command": "npx", "args": ["-y", "@playwright/mcp@latest"] },
                "akbo-node": { "command": "node", "args": ["mcp.cjs"] }
            }
        });
        std::fs::write(tmp.join(".gemini").join("settings.json"), settings.to_string()).unwrap();

        let readiness = check_gemini_sandbox_npm_readiness_internal(&tmp.to_string_lossy(), Some("0.74.0")).unwrap();
        assert!(!readiness.has_sandbox_dockerfile);
        assert_eq!(readiness.npx_mcp_servers, vec!["playwright".to_string()]);

        std::fs::write(tmp.join(".gemini").join("sandbox.Dockerfile"), &df).unwrap();
        let ready_after = check_gemini_sandbox_npm_readiness_internal(&tmp.to_string_lossy(), Some("0.74.0")).unwrap();
        assert!(ready_after.has_sandbox_dockerfile);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_collect_local_agent_personas_discovers_symlinked_gemini_markdown_agents() {
        let tmp = std::env::temp_dir().join(format!("gemini_sym_agent_{}", uuid::Uuid::new_v4()));
        let ws = tmp.join("ws");
        let agents_dir = ws.join(".gemini").join("agents");
        let ext_dir = tmp.join("shared");
        std::fs::create_dir_all(&agents_dir).unwrap();
        std::fs::create_dir_all(&ext_dir).unwrap();

        let target_md = ext_dir.join("security-auditor.md");
        std::fs::write(
            &target_md,
            "---\nname: security-auditor\ndescription: Audits repo policies\n---\nInspect policies carefully.",
        )
        .unwrap();

        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&target_md, agents_dir.join("security-auditor.md")).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&target_md, agents_dir.join("security-auditor.md")).is_ok();

        if linked {
            let discovered = collect_local_agent_personas(Some(&ws), None);
            assert!(discovered.iter().any(|p| p.name == "security-auditor" && p.scope.as_deref() == Some("workspace")));
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_strip_markdown_outer_fence_preserves_inner_code_blocks() {
        let wrapped = "```markdown\n## Stack\n```bash\nnpm test\n```\n```";
        let stripped = strip_markdown_outer_fence(wrapped);
        assert!(stripped.starts_with("## Stack"));
        assert!(stripped.contains("```bash\nnpm test\n```"));

        let rs_only = "```rust\nfn main() {}\n```";
        assert_eq!(strip_markdown_outer_fence(rs_only), rs_only);
    }

    #[test]
    fn test_extract_akbo_context_related_files_filters_target_and_missing() {
        let tmp = std::env::temp_dir().join(format!("gemini_akbo_ctx_{}", uuid::Uuid::new_v4()));
        let src_dir = tmp.join("src");
        let kb_dir = tmp.join("knowledge");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&kb_dir).unwrap();
        std::fs::write(src_dir.join("target.rs"), "fn a() {}").unwrap();
        std::fs::write(src_dir.join("caller.rs"), "fn b() {}").unwrap();
        std::fs::write(kb_dir.join("ARCH.yaml"), "id: ARCH").unwrap();

        let json = serde_json::json!({
            "nodes": [
                { "id": "a", "file": "src/target.rs" },
                { "id": "b", "file": "src\\caller.rs" },
                { "id": "c", "file": "src/missing.rs" },
                { "id": "d", "file": "knowledge/ARCH.yaml" }
            ]
        });

        let related = extract_akbo_context_related_files(&json, "src/target.rs", &tmp, 5);
        assert_eq!(related, vec!["src/caller.rs".to_string()]);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_sanitize_and_save_workspace_skill_internal() {
        assert_eq!(sanitize_skill_identifier("", "Run Rust & Svelte Release Gate!"), "run-rust-svelte-release-gate");
        assert_eq!(sanitize_skill_identifier("  DB_Migration_Check ", "x"), "db-migration-check");

        let tmp = std::env::temp_dir().join(format!("gemini_skill_save_{}", uuid::Uuid::new_v4()));
        let ws = tmp.join("ws");
        let home = tmp.join("home");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&home).unwrap();

        let ws_saved = save_workspace_skill_internal(
            Some(&home.to_string_lossy()),
            "release-gate",
            "---\nname: release-gate\ndescription: Run tests\n---\n1. Run cargo test",
            "global",
            false,
            Some(&home),
        )
        .unwrap();
        assert!(PathBuf::from(&ws_saved).is_file());
        assert!(home.join(".gemini").join("config").join("skills").join("release-gate").join("SKILL.md").is_file());

        // Reject overwrite without flag
        assert!(save_workspace_skill_internal(
            Some(&home.to_string_lossy()),
            "release-gate",
            "updated",
            "global",
            false,
            Some(&home),
        )
        .is_err());

        // Reject EDR-monitored %TEMP% workspace path
        assert!(save_workspace_skill_internal(
            Some(&ws.to_string_lossy()),
            "release-gate",
            "updated",
            "workspace",
            false,
            Some(&home),
        )
        .is_err());

        // Reject unsafe name
        assert!(save_workspace_skill_internal(
            Some(&home.to_string_lossy()),
            "../evil",
            "bad",
            "global",
            true,
            Some(&home),
        )
        .is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_normalize_workspace_rel_path_enforces_containment() {
        let ws = Path::new("C:\\repos\\demo");
        assert_eq!(
            normalize_workspace_rel_path(ws, "src\\lib\\mod.rs").unwrap(),
            "src/lib/mod.rs"
        );
        assert_eq!(
            normalize_workspace_rel_path(ws, "C:\\repos\\demo\\src\\main.ts").unwrap(),
            "src/main.ts"
        );
        assert!(normalize_workspace_rel_path(ws, "../secret.txt").is_err());
        assert!(normalize_workspace_rel_path(ws, "C:\\other\\file.txt").is_err());
        assert!(normalize_workspace_rel_path(ws, "src\\file.txt:ads").is_err());
    }
}
