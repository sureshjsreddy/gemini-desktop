use crate::commands::AppState;
use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::State;

static SESSION_SNAPSHOT_LOCKS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();

fn normalize_lock_key(session_dir: &Path) -> String {
    let raw = session_dir.to_string_lossy().replace('\\', "/");
    #[cfg(target_os = "windows")]
    {
        raw.to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        raw
    }
}

/// Serializes manifest read-modify-write and file copy/revert operations per session snapshot directory.
fn with_session_snapshot_lock<T>(
    session_dir: &Path,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let registry = SESSION_SNAPSHOT_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let key = normalize_lock_key(session_dir);
    let session_mutex = {
        let mut map = registry
            .lock()
            .map_err(|e| format!("Snapshot lock registry poisoned: {}", e))?;
        map.entry(key)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    };
    let _guard = session_mutex
        .lock()
        .map_err(|e| format!("Session snapshot mutex poisoned: {}", e))?;
    f()
}

const MAX_SNAPSHOT_FILE_SIZE: u64 = 10 * 1024 * 1024; // 10 MB maximum snapshot limit

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileChangeSummary {
    pub file_path: String,
    pub status: String, // "created", "modified", "deleted"
    pub additions: usize,
    pub deletions: usize,
    pub diff_text: String,
    pub original_content: String,
    pub current_content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotEntry {
    pub status_at_snapshot: String, // "existed", "did_not_exist", "too_large"
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SnapshotManifest {
    pub files: HashMap<String, SnapshotEntry>,
    #[serde(default)]
    pub reverted_files: HashSet<String>,
}

pub fn get_snapshots_base_dir() -> PathBuf {
    crate::process_manager::resolve_app_data_dir().join("snapshots")
}

pub fn get_session_snapshots_dir(session_id: &str) -> PathBuf {
    get_snapshots_base_dir().join(session_id)
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h1), Some(h2)) = ((bytes[i + 1] as char).to_digit(16), (bytes[i + 2] as char).to_digit(16)) {
                out.push(((h1 << 4) | h2) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Converts a raw path or `file:///` URI into a local filesystem path string.
/// Rejects remote UNC `file://server/share` URIs to prevent unintended network resolution.
pub fn normalize_file_uri_or_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'' || c == '`');
    if trimmed.is_empty() {
        return None;
    }

    let lower = trimmed.to_lowercase();
    if lower.starts_with("file://") {
        let after_scheme = &trimmed["file://".len()..];
        let after_scheme_lower = after_scheme.to_lowercase();
        let after_bytes = after_scheme.as_bytes();
        let is_two_slash_windows_drive = after_bytes.len() >= 3
            && after_bytes[0].is_ascii_alphabetic()
            && after_bytes[1] == b':'
            && (after_bytes[2] == b'/' || after_bytes[2] == b'\\');
        let rest = if let Some(stripped) = after_scheme.strip_prefix('/') {
            stripped
        } else if after_scheme_lower.starts_with("localhost/") {
            &after_scheme["localhost/".len()..]
        } else if is_two_slash_windows_drive {
            after_scheme
        } else {
            return None;
        };

        let decoded = percent_decode_utf8(rest);
        let bytes = decoded.as_bytes();
        // Windows drive path (e.g. `C:/...` or `c:\...`) drops the URI root slash; POSIX paths retain `/`.
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return Some(decoded);
        }
        if decoded.starts_with('/') {
            return Some(decoded);
        }
        return Some(format!("/{}", decoded));
    }

    Some(trimmed.to_string())
}

pub fn normalize_relative_path(raw: &str, ws_path: &Path) -> Option<String> {
    let resolved = normalize_file_uri_or_path(raw)?;
    if resolved.is_empty() || resolved.contains("..") {
        return None;
    }

    let p_str = resolved.replace('\\', "/");
    let ws_str = ws_path.to_string_lossy().replace('\\', "/");

    // Case-insensitive drive letter / prefix handling on Windows
    let norm = if p_str.to_lowercase().starts_with(&ws_str.to_lowercase()) {
        p_str[ws_str.len()..].trim_start_matches('/').to_string()
    } else {
        let p = Path::new(&resolved);
        if p.is_absolute() {
            if let Ok(rel) = p.strip_prefix(ws_path) {
                rel.to_string_lossy().replace('\\', "/")
            } else {
                return None;
            }
        } else {
            p_str
        }
    };

    let clean = norm.trim_start_matches("./").trim_start_matches('/').to_string();
    if clean.is_empty() || clean.starts_with(".git") || clean.starts_with("node_modules") {
        None
    } else {
        Some(clean)
    }
}

/// Determines whether a tool call represents a mutating file operation (write, edit, delete, patch).
/// Explicitly rejects read-only operations (reading, viewing, searching, listing).
pub fn is_mutating_tool(tool_name: Option<&str>, title: Option<&str>) -> bool {
    let name_lower = tool_name.unwrap_or("").to_lowercase();
    let title_lower = title.unwrap_or("").to_lowercase();

    // Explicit read-only tools
    for ro in &[
        "read_file", "read_text_file", "view_file", "grep_search", "search_files",
        "find_by_name", "list_directory", "list_dir", "dir_list", "fs/read_text_file",
        "fs/list_directory", "glob", "search",
    ] {
        if name_lower == *ro || name_lower.starts_with(ro) {
            return false;
        }
    }
    for ro_prefix in &["reading ", "viewing ", "searching ", "listing "] {
        if title_lower.starts_with(ro_prefix) {
            return false;
        }
    }

    // Mutating tool indicators
    for mut_name in &[
        "write_file", "edit_file", "replace_file_content", "apply_diff", "patch_file",
        "create_file", "delete_file", "remove_file", "append_to_file", "save_file",
        "fs/write_text_file",
    ] {
        if name_lower.contains(mut_name) {
            return true;
        }
    }

    for prefix in &[
        "writing to ", "editing ", "creating ", "overwriting ",
        "modifying ", "updating ", "patching ", "deleting ",
    ] {
        if title_lower.contains(prefix) {
            return true;
        }
    }

    false
}

/// Reads committed baseline of a file from Git HEAD if available.
pub fn get_git_head_content(ws_path: &Path, rel_path: &str) -> Option<Vec<u8>> {
    let repo_root = crate::commands::git::resolve_git_workdir(ws_path);
    let git_target = format!("HEAD:{}", rel_path.replace('\\', "/"));
    crate::commands::git::run_git_command(&repo_root, &["show", &git_target])
        .ok()
        .filter(|out| out.status.success())
        .map(|out| out.stdout)
}

pub fn load_manifest(session_dir: &Path) -> SnapshotManifest {
    let manifest_path = session_dir.join("manifest.json");
    if let Ok(data) = fs::read_to_string(&manifest_path) {
        serde_json::from_str(&data).unwrap_or_default()
    } else {
        SnapshotManifest::default()
    }
}

pub fn save_manifest(session_dir: &Path, manifest: &SnapshotManifest) -> Result<(), String> {
    fs::create_dir_all(session_dir)
        .map_err(|e| format!("Failed to create snapshot directory: {}", e))?;
    let manifest_path = session_dir.join("manifest.json");
    let temp_path = session_dir.join(format!("manifest.{}.tmp", uuid::Uuid::new_v4()));
    let json = serde_json::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    fs::write(&temp_path, json).map_err(|e| format!("Failed to write temp snapshot manifest: {}", e))?;
    if let Err(rename_err) = fs::rename(&temp_path, &manifest_path) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("Failed to commit snapshot manifest: {}", rename_err));
    }
    Ok(())
}

pub fn is_binary_content(data: &[u8]) -> bool {
    data.iter().take(1024).any(|&b| b == 0)
}

pub fn extract_files_from_session_messages(
    messages: &[crate::database::Message],
    ws_path: &Path,
) -> Vec<String> {
    let mut files = Vec::new();
    for msg in messages {
        if let Some(ref tc_json) = msg.tool_calls_json {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(tc_json) {
                if let Some(arr) = val.as_array() {
                    for item in arr {
                        let title = item.get("title").and_then(|t| t.as_str());
                        let tool_name = item.get("tool_name")
                            .or_else(|| item.get("name"))
                            .or_else(|| item.get("tool"))
                            .and_then(|n| n.as_str());

                        // ONLY extract files if this is a mutating tool call!
                        // Read-only tools (read_file, grep_search, list_dir) must NEVER be tracked as changed files.
                        if !is_mutating_tool(tool_name, title) {
                            continue;
                        }

                        if let Some(t) = title {
                            for prefix in &[
                                "writing to ", "editing ", "creating ", "overwriting ",
                                "modifying ", "updating ", "patching ", "deleting ",
                            ] {
                                if let Some(idx) = t.to_lowercase().find(prefix) {
                                    let cand = &t[idx + prefix.len()..];
                                    if let Some(norm) = normalize_relative_path(cand, ws_path) {
                                        files.push(norm);
                                    }
                                }
                            }
                        }

                        if let Some(params) = item.get("parameters")
                            .or_else(|| item.get("input"))
                            .or_else(|| item.get("rawInput"))
                            .and_then(|p| p.as_object())
                        {
                            for key in &["filePath", "file_path", "path", "Path", "target_path", "targetPath", "file", "target", "filename", "destination"] {
                                if let Some(p) = params.get(*key).and_then(|v| v.as_str()) {
                                    if let Some(norm) = normalize_relative_path(p, ws_path) {
                                        files.push(norm);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // NOTE: We strictly DO NOT extract files from msg.role == "assistant" markdown backticks!
        // Mere discussion or mention of a file in an explanation must NEVER mark it as modified or created.
    }
    files.sort();
    files.dedup();
    files
}

/// Snapshots a file before it is modified or created by a Gemini tool call.
/// If already snapshotted during this session, the original baseline is strictly preserved.
/// Files exceeding MAX_SNAPSHOT_FILE_SIZE (10 MB) are tracked without heavy byte copying to prevent disk exhaustion.
pub fn snapshot_file_before_edit_internal(
    session_snapshots_dir: &Path,
    ws_path: &Path,
    raw_path: &str,
) -> Result<Option<String>, String> {
    with_session_snapshot_lock(session_snapshots_dir, || {
        snapshot_file_before_edit_unlocked(session_snapshots_dir, ws_path, raw_path)
    })
}

fn snapshot_file_before_edit_unlocked(
    session_snapshots_dir: &Path,
    ws_path: &Path,
    raw_path: &str,
) -> Result<Option<String>, String> {
    let rel_path = match normalize_relative_path(raw_path, ws_path) {
        Some(p) => p,
        None => return Ok(None),
    };

    let files_dir = session_snapshots_dir.join("files");
    let _ = fs::create_dir_all(&files_dir);

    let mut manifest = load_manifest(session_snapshots_dir);

    // If this file was previously reverted in this session, clear it from reverted_files
    // so this subsequent tool edit is freshly snapshotted and tracked from this point forward.
    manifest.reverted_files.remove(&rel_path);

    // If already tracked in this session, keep existing baseline
    if manifest.files.contains_key(&rel_path) {
        return Ok(Some(rel_path));
    }

    let source_file = ws_path.join(&rel_path);
    let now = chrono::Utc::now().to_rfc3339();

    if source_file.exists() && source_file.is_file() {
        let file_size = source_file.metadata().map(|m| m.len()).unwrap_or(0);
        if file_size > MAX_SNAPSHOT_FILE_SIZE {
            // Guard against heavy files: do not clone 10MB+ files to disk
            manifest.files.insert(
                rel_path.clone(),
                SnapshotEntry {
                    status_at_snapshot: "too_large".to_string(),
                    timestamp: now,
                },
            );
        } else {
            let dest_file = files_dir.join(&rel_path);
            if let Some(parent) = dest_file.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::copy(&source_file, &dest_file)
                .map_err(|e| format!("Failed to snapshot file {}: {}", rel_path, e))?;

            manifest.files.insert(
                rel_path.clone(),
                SnapshotEntry {
                    status_at_snapshot: "existed".to_string(),
                    timestamp: now,
                },
            );
        }
    } else {
        // File does not currently exist on disk. Check Git HEAD if in a git repository.
        if let Some(git_bytes) = get_git_head_content(ws_path, &rel_path) {
            let dest_file = files_dir.join(&rel_path);
            if let Some(parent) = dest_file.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&dest_file, &git_bytes);
            manifest.files.insert(
                rel_path.clone(),
                SnapshotEntry {
                    status_at_snapshot: "existed".to_string(),
                    timestamp: now,
                },
            );
        } else {
            manifest.files.insert(
                rel_path.clone(),
                SnapshotEntry {
                    status_at_snapshot: "did_not_exist".to_string(),
                    timestamp: now,
                },
            );
        }
    }

    save_manifest(session_snapshots_dir, &manifest)?;
    Ok(Some(rel_path))
}

pub fn snapshot_file_before_edit(
    session_id: &str,
    ws_path: &Path,
    raw_path: &str,
) -> Result<Option<String>, String> {
    let session_dir = get_session_snapshots_dir(session_id);
    snapshot_file_before_edit_internal(&session_dir, ws_path, raw_path)
}

#[cfg(test)]
pub fn compute_file_changes_internal(
    session_snapshots_dir: &Path,
    ws_path: &Path,
) -> Result<Vec<FileChangeSummary>, String> {
    with_session_snapshot_lock(session_snapshots_dir, || {
        compute_file_changes_unlocked(session_snapshots_dir, ws_path, true)
    })
}

fn compute_file_changes_unlocked(
    session_snapshots_dir: &Path,
    ws_path: &Path,
    include_diffs: bool,
) -> Result<Vec<FileChangeSummary>, String> {
    let manifest = load_manifest(session_snapshots_dir);
    let files_dir = session_snapshots_dir.join("files");

    let mut changes = Vec::new();

    for (rel_path, mut entry) in manifest.files {
        let current_disk_path = ws_path.join(&rel_path);

        // Safeguard: If entry claims "did_not_exist", check if Git HEAD has this file.
        // If it was already committed in Git HEAD, it was never a newly created file.
        if entry.status_at_snapshot == "did_not_exist" {
            if let Some(git_bytes) = get_git_head_content(ws_path, &rel_path) {
                let snap = files_dir.join(&rel_path);
                if let Some(parent) = snap.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::write(&snap, &git_bytes);
                entry.status_at_snapshot = "existed".to_string();
            }
        }

        if entry.status_at_snapshot == "too_large" {
            changes.push(FileChangeSummary {
                file_path: rel_path.clone(),
                status: "modified".to_string(),
                additions: 0,
                deletions: 0,
                diff_text: format!("File exceeds 10 MB limit ({}). Full unified diff and automated snapshots disabled for heavy files.", rel_path),
                original_content: String::new(),
                current_content: String::new(),
            });
            continue;
        }

        if entry.status_at_snapshot == "did_not_exist" {
            // File was newly created in this session by the agent
            if current_disk_path.exists() && current_disk_path.is_file() {
                let bytes = fs::read(&current_disk_path).unwrap_or_default();
                if bytes.len() as u64 > MAX_SNAPSHOT_FILE_SIZE {
                    changes.push(FileChangeSummary {
                        file_path: rel_path.clone(),
                        status: "created".to_string(),
                        additions: 0,
                        deletions: 0,
                        diff_text: format!("Newly created heavy file (> 10 MB): {}", rel_path),
                        original_content: String::new(),
                        current_content: String::new(),
                    });
                    continue;
                }

                if is_binary_content(&bytes) {
                    changes.push(FileChangeSummary {
                        file_path: rel_path.clone(),
                        status: "created".to_string(),
                        additions: 0,
                        deletions: 0,
                        diff_text: format!("Binary file created ({} bytes)", bytes.len()),
                        original_content: String::new(),
                        current_content: String::new(),
                    });
                    continue;
                }

                let current_content = String::from_utf8_lossy(&bytes).to_string();
                let diff = TextDiff::from_lines("", current_content.as_str());

                let mut additions = 0;
                for change in diff.iter_all_changes() {
                    if change.tag() == ChangeTag::Insert {
                        additions += 1;
                    }
                }

                let diff_text = if !include_diffs {
                    String::new()
                } else if current_content.is_empty() {
                    format!("--- /dev/null\n+++ b/{}\n@@ -0,0 +0,0 @@\n [Empty file created]\n", rel_path)
                } else {
                    diff
                        .unified_diff()
                        .context_radius(3)
                        .header(&format!("a/{}", rel_path), &format!("b/{}", rel_path))
                        .to_string()
                };

                changes.push(FileChangeSummary {
                    file_path: rel_path,
                    status: "created".to_string(),
                    additions,
                    deletions: 0,
                    diff_text,
                    original_content: String::new(),
                    current_content: if include_diffs { current_content } else { String::new() },
                });
            }
        } else {
            // File existed prior to the session
            let snapshot_file = files_dir.join(&rel_path);
            let has_snapshot = snapshot_file.exists();
            let original_bytes = if has_snapshot {
                fs::read(&snapshot_file).unwrap_or_default()
            } else {
                get_git_head_content(ws_path, &rel_path).unwrap_or_default()
            };

            if current_disk_path.exists() && current_disk_path.is_file() {
                let current_bytes = fs::read(&current_disk_path).unwrap_or_default();

                if current_bytes.len() as u64 > MAX_SNAPSHOT_FILE_SIZE {
                    changes.push(FileChangeSummary {
                        file_path: rel_path.clone(),
                        status: "modified".to_string(),
                        additions: 0,
                        deletions: 0,
                        diff_text: format!("File exceeds 10 MB limit ({}).", rel_path),
                        original_content: String::new(),
                        current_content: String::new(),
                    });
                    continue;
                }

                if is_binary_content(&current_bytes) || is_binary_content(&original_bytes) {
                    if original_bytes != current_bytes {
                        changes.push(FileChangeSummary {
                            file_path: rel_path.clone(),
                            status: "modified".to_string(),
                            additions: 0,
                            deletions: 0,
                            diff_text: format!("Binary file modified ({} bytes -> {} bytes)", original_bytes.len(), current_bytes.len()),
                            original_content: String::new(),
                            current_content: String::new(),
                        });
                    }
                    continue;
                }

                let original_content = String::from_utf8_lossy(&original_bytes).to_string();
                let current_content = String::from_utf8_lossy(&current_bytes).to_string();

                let orig_norm = original_content.replace("\r\n", "\n").replace('\r', "\n");
                let curr_norm = current_content.replace("\r\n", "\n").replace('\r', "\n");

                let orig_lines: Vec<&str> = orig_norm.lines().map(|l| l.trim_end()).collect();
                let curr_lines: Vec<&str> = curr_norm.lines().map(|l| l.trim_end()).collect();

                // Only report as modified if substantive contents actually differ (ignoring whitespace & line endings)!
                if orig_lines != curr_lines {
                    let diff = TextDiff::from_lines(&orig_norm, &curr_norm);

                    let mut additions = 0;
                    let mut deletions = 0;
                    for change in diff.iter_all_changes() {
                        match change.tag() {
                            ChangeTag::Insert => additions += 1,
                            ChangeTag::Delete => deletions += 1,
                            _ => {}
                        }
                    }

                    let diff_text = if include_diffs {
                        diff
                            .unified_diff()
                            .context_radius(3)
                            .header(&format!("a/{}", rel_path), &format!("b/{}", rel_path))
                            .to_string()
                    } else {
                        String::new()
                    };

                    changes.push(FileChangeSummary {
                        file_path: rel_path,
                        status: "modified".to_string(),
                        additions,
                        deletions,
                        diff_text,
                        original_content: if include_diffs { orig_norm } else { String::new() },
                        current_content: if include_diffs { curr_norm } else { String::new() },
                    });
                }
            } else {
                // File existed in snapshot, but was deleted from disk
                // Only report as deleted if we actually have baseline content (snapshot or Git HEAD)!
                if original_bytes.is_empty() {
                    continue;
                }
                let original_content = String::from_utf8_lossy(&original_bytes).to_string();
                let diff = TextDiff::from_lines(original_content.as_str(), "");
                let mut deletions = 0;
                for change in diff.iter_all_changes() {
                    if change.tag() == ChangeTag::Delete {
                        deletions += 1;
                    }
                }

                let diff_text = if include_diffs {
                    diff
                        .unified_diff()
                        .context_radius(3)
                        .header(&format!("a/{}", rel_path), &format!("b/{}", rel_path))
                        .to_string()
                } else {
                    String::new()
                };

                changes.push(FileChangeSummary {
                    file_path: rel_path,
                    status: "deleted".to_string(),
                    additions: 0,
                    deletions,
                    diff_text,
                    original_content: if include_diffs { original_content } else { String::new() },
                    current_content: String::new(),
                });
            }
        }
    }

    changes.sort_by(|a, b| a.file_path.cmp(&b.file_path));
    Ok(changes)
}

#[tauri::command]
pub async fn get_session_file_changes(
    state: State<'_, AppState>,
    session_id: String,
    workspace_path: String,
    include_diffs: Option<bool>,
) -> Result<Vec<FileChangeSummary>, String> {
    let session_dir = get_session_snapshots_dir(&session_id);
    let ws_path = PathBuf::from(&workspace_path);
    let include_full_diffs = include_diffs.unwrap_or(true);
    let messages_opt = state.db.list_messages(&session_id).ok();

    tokio::task::spawn_blocking(move || {
        if !ws_path.exists() {
            return Ok(Vec::new());
        }

        with_session_snapshot_lock(&session_dir, || {
        let _ = fs::create_dir_all(&session_dir);
        let files_dir = session_dir.join("files");

        // Sync only files specifically touched by mutating tools in this session's conversation messages.
        // This strictly scopes file changes to the current conversation and excludes external files
        // created or edited by other apps or outside the chat.
        if let Some(ref messages) = messages_opt {
            let touched_files = extract_files_from_session_messages(messages, &ws_path);
            let mut manifest = load_manifest(&session_dir);
            let mut updated = false;
            let now = chrono::Utc::now().to_rfc3339();

            // 1. Audit existing manifest entries to repair false "did_not_exist" classifications
            let current_keys: Vec<String> = manifest.files.keys().cloned().collect();
            for f in current_keys {
                if let Some(entry) = manifest.files.get(&f).cloned() {
                    if entry.status_at_snapshot == "did_not_exist" {
                        if let Some(git_bytes) = get_git_head_content(&ws_path, &f) {
                            let snap = files_dir.join(&f);
                            if let Some(parent) = snap.parent() {
                                let _ = fs::create_dir_all(parent);
                            }
                            let _ = fs::write(&snap, &git_bytes);
                            manifest.files.insert(
                                f.clone(),
                                SnapshotEntry {
                                    status_at_snapshot: "existed".to_string(),
                                    timestamp: entry.timestamp,
                                },
                            );
                            updated = true;
                        }
                    }
                }
            }

            // 2. Add files touched by mutating tools that are not yet in manifest
            for f in &touched_files {
                // Never re-add or resurrect files that the user explicitly reverted in this session!
                if manifest.reverted_files.contains(f) {
                    continue;
                }

                if !manifest.files.contains_key(f) {
                    let current_file = ws_path.join(f);
                    let snap = files_dir.join(f);

                    if let Some(git_bytes) = get_git_head_content(&ws_path, f) {
                        if let Some(parent) = snap.parent() {
                            let _ = fs::create_dir_all(parent);
                        }
                        let _ = fs::write(&snap, &git_bytes);
                        manifest.files.insert(
                            f.clone(),
                            SnapshotEntry {
                                status_at_snapshot: "existed".to_string(),
                                timestamp: now.clone(),
                            },
                        );
                        updated = true;
                    } else if snap.exists()
                        || (current_file.exists() && crate::commands::git::is_file_tracked_by_git(&ws_path, f))
                    {
                        manifest.files.insert(
                            f.clone(),
                            SnapshotEntry {
                                status_at_snapshot: "existed".to_string(),
                                timestamp: now.clone(),
                            },
                        );
                        updated = true;
                    } else if current_file.exists() {
                        manifest.files.insert(
                            f.clone(),
                            SnapshotEntry {
                                status_at_snapshot: "did_not_exist".to_string(),
                                timestamp: now.clone(),
                            },
                        );
                        updated = true;
                    }
                    // If the file does not exist on disk, has no snapshot, and is not in Git HEAD,
                    // do NOT insert an entry claiming it existed. There is nothing to diff or restore.
                }
            }

            // 3. Purge manifest entries for files that were NOT touched by mutating tools
            // AND are clean/unmodified (e.g. from previous bugs where read tools or assistant
            // messages inserted entries into manifest.json).
            let manifest_keys_after: Vec<String> = manifest.files.keys().cloned().collect();
            for f in manifest_keys_after {
                if !touched_files.contains(&f) {
                    let snap = files_dir.join(&f);
                    let current_file = ws_path.join(&f);

                    let is_clean = if let Some(git_bytes) = get_git_head_content(&ws_path, &f) {
                        if current_file.exists() {
                            let cur_bytes = fs::read(&current_file).unwrap_or_default();
                            if cur_bytes == git_bytes {
                                true
                            } else {
                                let git_norm = String::from_utf8_lossy(&git_bytes).replace("\r\n", "\n").replace('\r', "\n");
                                let cur_norm = String::from_utf8_lossy(&cur_bytes).replace("\r\n", "\n").replace('\r', "\n");
                                git_norm.lines().map(|l| l.trim_end()).collect::<Vec<_>>() == cur_norm.lines().map(|l| l.trim_end()).collect::<Vec<_>>()
                            }
                        } else {
                            false
                        }
                    } else if snap.exists() && current_file.exists() {
                        let snap_bytes = fs::read(&snap).unwrap_or_default();
                        let cur_bytes = fs::read(&current_file).unwrap_or_default();
                        if snap_bytes == cur_bytes {
                            true
                        } else {
                            let snap_norm = String::from_utf8_lossy(&snap_bytes).replace("\r\n", "\n").replace('\r', "\n");
                            let cur_norm = String::from_utf8_lossy(&cur_bytes).replace("\r\n", "\n").replace('\r', "\n");
                            snap_norm.lines().map(|l| l.trim_end()).collect::<Vec<_>>() == cur_norm.lines().map(|l| l.trim_end()).collect::<Vec<_>>()
                        }
                    } else {
                        false
                    };

                    if is_clean {
                        manifest.files.remove(&f);
                        if snap.exists() {
                            let _ = fs::remove_file(&snap);
                        }
                        updated = true;
                    }
                }
            }

            if updated {
                let _ = save_manifest(&session_dir, &manifest);
            }
        }

        compute_file_changes_unlocked(&session_dir, &ws_path, include_full_diffs)
    })
    })
    .await
    .map_err(|e| format!("Session diff task failed: {}", e))?
}

#[tauri::command]
pub fn revert_session_file(
    session_id: String,
    workspace_path: String,
    file_path: String,
) -> Result<(), String> {
    let session_dir = get_session_snapshots_dir(&session_id);
    let ws_path = PathBuf::from(&workspace_path);
    if !session_dir.exists() || !ws_path.exists() {
        return Err("Snapshot directory or workspace not found".to_string());
    }

    revert_session_file_internal(&session_dir, &ws_path, &file_path)
}

pub fn revert_session_file_internal(
    session_dir: &Path,
    ws_path: &Path,
    file_path: &str,
) -> Result<(), String> {
    with_session_snapshot_lock(session_dir, || {
        revert_session_file_unlocked(session_dir, ws_path, file_path)
    })
}

fn revert_session_file_unlocked(
    session_dir: &Path,
    ws_path: &Path,
    file_path: &str,
) -> Result<(), String> {
    let mut manifest = load_manifest(session_dir);
    let entry = manifest
        .files
        .get(file_path)
        .cloned()
        .ok_or_else(|| format!("File {} not tracked in session snapshot", file_path))?;

    let current_disk_path = ws_path.join(file_path);

    // Safeguard: Check Git before deleting any file! Never remove tracked Git files.
    let git_tracked = crate::commands::git::is_file_tracked_by_git(ws_path, file_path)
        || get_git_head_content(ws_path, file_path).is_some();

    if entry.status_at_snapshot == "did_not_exist" && !git_tracked {
        // Truly newly created file outside of Git, safe to remove
        if current_disk_path.exists() {
            fs::remove_file(&current_disk_path)
                .map_err(|e| format!("Failed to delete created file {}: {}", file_path, e))?;
        }
    } else {
        // File existed before, restore from snapshot or Git HEAD
        let snapshot_file = session_dir.join("files").join(file_path);
        if snapshot_file.exists() {
            if let Some(parent) = current_disk_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::copy(&snapshot_file, &current_disk_path)
                .map_err(|e| format!("Failed to restore file {}: {}", file_path, e))?;
            let _ = fs::remove_file(&snapshot_file);
        } else if let Some(git_bytes) = get_git_head_content(ws_path, file_path) {
            if let Some(parent) = current_disk_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::write(&current_disk_path, git_bytes)
                .map_err(|e| format!("Failed to restore file from Git HEAD {}: {}", file_path, e))?;
            // Also checkout from HEAD via Git to ensure Git's index and working tree are clean
            let repo_root = crate::commands::git::resolve_git_workdir(ws_path);
            let norm = file_path.replace('\\', "/");
            let _ = crate::commands::git::run_git_command(&repo_root, &["checkout", "HEAD", "--", &norm]);
        }
    }

    // Remove from active files and record in reverted_files so that
    // subsequent message scans do not resurrect this file as changed or deleted.
    manifest.files.remove(file_path);
    manifest.reverted_files.insert(file_path.to_string());
    save_manifest(session_dir, &manifest)?;

    Ok(())
}

#[tauri::command]
pub fn revert_all_session_files(
    session_id: String,
    workspace_path: String,
) -> Result<usize, String> {
    let session_dir = get_session_snapshots_dir(&session_id);
    let ws_path = PathBuf::from(&workspace_path);
    if !session_dir.exists() || !ws_path.exists() {
        return Ok(0);
    }

    with_session_snapshot_lock(&session_dir, || {
        let manifest = load_manifest(&session_dir);
        let mut count = 0;

        for file_path in manifest.files.keys() {
            if revert_session_file_unlocked(&session_dir, &ws_path, file_path).is_ok() {
                count += 1;
            }
        }

        // Clean up snapshot files directory while preserving manifest.json
        // so that reverted_files is remembered and get_session_file_changes does not resurrect them!
        let files_dir = session_dir.join("files");
        if files_dir.exists() {
            let _ = fs::remove_dir_all(&files_dir);
        }

        Ok(count)
    })
}

#[tauri::command]
pub fn clear_session_snapshots(session_id: String) -> Result<(), String> {
    let session_dir = get_session_snapshots_dir(&session_id);
    with_session_snapshot_lock(&session_dir, || {
        if session_dir.exists() {
            let _ = fs::remove_dir_all(&session_dir);
        }
        Ok(())
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionChangeDigestItem {
    #[serde(alias = "file_path")]
    pub file_path: String,
    pub status: String,
    pub additions: usize,
    pub deletions: usize,
    #[serde(alias = "diff_text", default)]
    pub diff_excerpt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionHandoffSummaryResult {
    pub summary_markdown: String,
    pub files_count: usize,
    pub duration_ms: u64,
    pub engine: String,
    pub model: String,
}

use crate::commands::headless_ai::truncate_with_notice;

pub fn build_session_handoff_prompt(
    changes: &[SessionChangeDigestItem],
    context_hint: Option<&str>,
) -> String {
    let mut digest = String::new();
    let per_file_cap = if changes.len() <= 4 { 2_200 } else { 800 };
    for (idx, item) in changes.iter().take(20).enumerate() {
        digest.push_str(&format!(
            "{}. [{}] {} (+{} / -{})\n",
            idx + 1,
            item.status.to_uppercase(),
            item.file_path,
            item.additions,
            item.deletions
        ));
        if let Some(excerpt) = item.diff_excerpt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            digest.push_str("```diff\n");
            digest.push_str(&truncate_with_notice(excerpt, per_file_cap, "\n... [truncated]"));
            digest.push_str("\n```\n");
        }
        if digest.chars().count() >= 12_000 {
            break;
        }
    }
    if changes.len() > 20 {
        digest.push_str(&format!("...and {} additional file(s).\n", changes.len() - 20));
    }

    let hint_section = context_hint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("Optional Context / Goal: {}\n\n", s))
        .unwrap_or_default();

    format!(
        "Draft a crisp PR description / developer handoff note in a single turn without running any tools, based ONLY on the file changes below.\n\n\
        {}Changed Files ({}):\n{}\n\
        Output Markdown with ONLY these sections:\n\
        ### Summary\n(2-3 concise bullets of what changed and why)\n\
        ### Key File Changes\n(compact bullet list mapping modified files to behavior changes)\n\
        ### Verification / Follow-up\n(short checklist of tests or manual checks appropriate for these changes)\n\n\
        Rules: never claim tests were run unless shown; never invent files not listed above.",
        hint_section,
        changes.len(),
        truncate_with_notice(&digest, 12_500, "\n... [truncated]")
    )
}

#[tauri::command]
pub async fn summarize_session_changes(
    state: State<'_, AppState>,
    workspace_path: Option<String>,
    changes: Vec<SessionChangeDigestItem>,
    context_hint: Option<String>,
) -> Result<SessionHandoffSummaryResult, String> {
    if changes.is_empty() {
        return Err("No file changes available to summarize.".to_string());
    }
    let cfg = crate::commands::headless_ai::prepare_headless_run_config(
        &state.db,
        Some("fast"),
        None,
    )?;
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let exec_dir = workspace_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(crate::process_manager::ProcessSupervisor::fallback_safe_dir);

        let files_count = changes.len();
        let prompt = build_session_handoff_prompt(&changes, context_hint.as_deref());
        let out = crate::commands::headless_ai::execute_single_turn_headless_prompt(
            cfg,
            Some(job_assigner),
            &exec_dir,
            &prompt,
            std::time::Duration::from_secs(60),
        )?;
        let summary_markdown =
            crate::commands::headless_ai::unwrap_headless_response_text(&out.exec)?;

        Ok(SessionHandoffSummaryResult {
            summary_markdown,
            files_count,
            duration_ms: started.elapsed().as_millis() as u64,
            engine: out.engine_id,
            model: out.model_used,
        })
    })
    .await
    .map_err(|e| format!("Failed to summarize session changes: {}", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_snapshot_and_diff_workflow() {
        let temp_dir = std::env::temp_dir().join("gemini_diff_test_suite_v2");
        let ws_dir = temp_dir.join("ws");
        let session_dir = temp_dir.join("snapshots");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&ws_dir).unwrap();
        fs::create_dir_all(&session_dir).unwrap();

        // 1. Existing file
        let existing_file = ws_dir.join("file1.txt");
        fs::write(&existing_file, "line 1\nline 2\n").unwrap();

        // Snapshot before edit
        let res = snapshot_file_before_edit_internal(&session_dir, &ws_dir, "file1.txt").unwrap();
        assert_eq!(res, Some("file1.txt".to_string()));

        // Modify file
        fs::write(&existing_file, "line 1\nline 2 modified\nline 3\n").unwrap();

        // 2. New file (did not exist at snapshot)
        let new_file = ws_dir.join("file2.txt");
        let res2 = snapshot_file_before_edit_internal(&session_dir, &ws_dir, "file2.txt").unwrap();
        assert_eq!(res2, Some("file2.txt".to_string()));
        fs::write(&new_file, "new line A\nnew line B\n").unwrap();

        // 3. Summary-only mode returns counts/status without diff or full file strings
        let summary = with_session_snapshot_lock(&session_dir, || {
            compute_file_changes_unlocked(&session_dir, &ws_dir, false)
        })
        .unwrap();
        assert_eq!(summary.len(), 2);
        let summary_file1 = summary.iter().find(|c| c.file_path == "file1.txt").unwrap();
        assert_eq!(summary_file1.status, "modified");
        assert!(summary_file1.additions >= 1);
        assert!(summary_file1.diff_text.is_empty());
        assert!(summary_file1.original_content.is_empty());
        assert!(summary_file1.current_content.is_empty());

        // 4. Compute full diff
        let changes = compute_file_changes_internal(&session_dir, &ws_dir).unwrap();
        assert_eq!(changes.len(), 2);

        let file1_change = changes.iter().find(|c| c.file_path == "file1.txt").unwrap();
        assert_eq!(file1_change.status, "modified");
        assert!(file1_change.additions >= 1);

        let file2_change = changes.iter().find(|c| c.file_path == "file2.txt").unwrap();
        assert_eq!(file2_change.status, "created");
        assert_eq!(file2_change.additions, 2);

        // 4. Revert file2 (created file should be deleted)
        revert_session_file_internal(&session_dir, &ws_dir, "file2.txt").unwrap();
        assert!(!new_file.exists());

        // 5. Revert file1 (modified file should be restored)
        revert_session_file_internal(&session_dir, &ws_dir, "file1.txt").unwrap();
        let restored = fs::read_to_string(&existing_file).unwrap();
        assert_eq!(restored, "line 1\nline 2\n");

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_extract_files_from_session_messages() {
        let temp_dir = std::env::temp_dir().join("gemini_diff_msg_test_v2");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();
        let dummy = temp_dir.join("dummy1.txt");
        fs::write(&dummy, "hello").unwrap();

        let msgs = vec![
            crate::database::Message {
                id: "m1".to_string(),
                session_id: "s1".to_string(),
                role: "assistant".to_string(),
                content: "Created empty file `dummy1.txt`.".to_string(),
                tool_calls_json: Some(serde_json::json!([
                    {
                        "id": "tc1",
                        "title": "Writing to dummy1.txt",
                        "status": "completed"
                    }
                ]).to_string()),
                token_count: 10,
                acp_message_id: None,
                created_at: "2026-10-26T00:00:00Z".to_string(),
            }
        ];

        let extracted = extract_files_from_session_messages(&msgs, &temp_dir);
        assert_eq!(extracted, vec!["dummy1.txt".to_string()]);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_read_tools_and_assistant_backticks_not_extracted() {
        let temp_dir = std::env::temp_dir().join("gemini_diff_read_guard_test");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();
        let existing = temp_dir.join("api").join("credits.py");
        fs::create_dir_all(existing.parent().unwrap()).unwrap();
        fs::write(&existing, "# credits").unwrap();

        let msgs = vec![
            crate::database::Message {
                id: "m1".to_string(),
                session_id: "s1".to_string(),
                role: "assistant".to_string(),
                content: "Here is the summary of `api/credits.py` and `README.md`.".to_string(),
                tool_calls_json: Some(serde_json::json!([
                    {
                        "id": "tc1",
                        "title": "Reading api/credits.py",
                        "name": "read_file",
                        "parameters": {
                            "path": "api/credits.py"
                        },
                        "status": "completed"
                    },
                    {
                        "id": "tc2",
                        "title": "Searching repo",
                        "name": "grep_search",
                        "parameters": {
                            "query": "credits"
                        },
                        "status": "completed"
                    }
                ]).to_string()),
                token_count: 50,
                acp_message_id: None,
                created_at: "2026-10-28T00:00:00Z".to_string(),
            }
        ];

        let extracted = extract_files_from_session_messages(&msgs, &temp_dir);
        assert!(extracted.is_empty(), "Read-only tools and assistant markdown must NEVER be extracted as touched files");

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_is_mutating_tool_detection() {
        // Read-only tools
        assert!(!is_mutating_tool(Some("read_file"), Some("Reading file")));
        assert!(!is_mutating_tool(Some("view_file"), None));
        assert!(!is_mutating_tool(Some("grep_search"), Some("Searching code")));
        assert!(!is_mutating_tool(Some("list_directory"), Some("Listing files")));
        assert!(!is_mutating_tool(Some("fs/read_text_file"), None));

        // Mutating tools
        assert!(is_mutating_tool(Some("write_file"), None));
        assert!(is_mutating_tool(Some("edit_file"), None));
        assert!(is_mutating_tool(Some("replace_file_content"), None));
        assert!(is_mutating_tool(Some("apply_diff"), None));
        assert!(is_mutating_tool(Some("patch_file"), None));
        assert!(is_mutating_tool(Some("fs/write_text_file"), None));
        assert!(is_mutating_tool(None, Some("Writing to src/main.rs")));
        assert!(is_mutating_tool(None, Some("Editing config.json")));
        assert!(is_mutating_tool(None, Some("Patching build.gradle")));
    }

    #[test]
    fn test_normalize_relative_path_case_insensitivity() {
        let ws = Path::new("C:/AIFiles/project");
        // Lowercase drive letter in raw, uppercase in ws
        let res1 = normalize_relative_path("c:/AIFiles/project/api/credits.py", ws);
        assert_eq!(res1, Some("api/credits.py".to_string()));

        // Backslashes
        let res2 = normalize_relative_path("C:\\AIFiles\\project\\src\\app.rs", ws);
        assert_eq!(res2, Some("src/app.rs".to_string()));

        // Relative path
        let res3 = normalize_relative_path("./api/credits.py", ws);
        assert_eq!(res3, Some("api/credits.py".to_string()));
    }

    #[test]
    fn test_repair_manifest_false_did_not_exist_on_git_file() {
        let temp_dir = std::env::temp_dir().join("gemini_diff_repair_test");
        let _ = fs::remove_dir_all(&temp_dir);
        let session_dir = temp_dir.join("snapshots");
        fs::create_dir_all(&session_dir).unwrap();

        // Use the current repository as ws_path, which is a git repo with README.md
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        if repo_root.join(".git").exists() && repo_root.join("README.md").exists() {
            let mut manifest = SnapshotManifest::default();
            // Simulate a corrupt entry claiming committed README.md was newly created
            manifest.files.insert(
                "README.md".to_string(),
                SnapshotEntry {
                    status_at_snapshot: "did_not_exist".to_string(),
                    timestamp: "2026-10-28T00:00:00Z".to_string(),
                },
            );
            save_manifest(&session_dir, &manifest).unwrap();

            // Run compute_file_changes_internal
            let changes = compute_file_changes_internal(&session_dir, &repo_root).unwrap();

            // Because README.md in git matches disk, it must NOT be reported as created with all additions!
            let readme_change = changes.iter().find(|c| c.file_path == "README.md");
            if let Some(c) = readme_change {
                assert_ne!(c.status, "created", "Committed Git file must never be reported as created");
            }
        }

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_revert_removes_from_manifest_and_prevents_resurrection() {
        let temp_dir = std::env::temp_dir().join("gemini_diff_revert_test");
        let ws_dir = temp_dir.join("ws");
        let session_dir = temp_dir.join("snapshots").join("session_123");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&ws_dir).unwrap();
        fs::create_dir_all(&session_dir).unwrap();

        // 1. Existing file baseline
        let file_old = ws_dir.join("file_old.txt");
        fs::write(&file_old, "original content\nline 2\n").unwrap();

        // Snapshot existing file
        snapshot_file_before_edit_internal(&session_dir, &ws_dir, "file_old.txt").unwrap();

        // Simulate agent editing existing file
        fs::write(&file_old, "modified content\nline 2\nline 3\n").unwrap();

        // 2. Newly created file
        snapshot_file_before_edit_internal(&session_dir, &ws_dir, "file_new.txt").unwrap();
        let file_new = ws_dir.join("file_new.txt");
        fs::write(&file_new, "brand new file\n").unwrap();

        // Verify both are tracked initially
        let changes = compute_file_changes_internal(&session_dir, &ws_dir).unwrap();
        assert_eq!(changes.len(), 2);

        // 3. Revert newly created file:
        // Must delete the file from disk, remove from manifest.files, and add to manifest.reverted_files
        revert_session_file_internal(&session_dir, &ws_dir, "file_new.txt").unwrap();
        assert!(!file_new.exists(), "Reverted created file must be deleted from disk");

        let manifest = load_manifest(&session_dir);
        assert!(!manifest.files.contains_key("file_new.txt"));
        assert!(manifest.reverted_files.contains("file_new.txt"), "Reverted file must be recorded in reverted_files");

        // Verify file_new.txt does NOT reappear as 'deleted' with 0 lines
        let changes_after_new_revert = compute_file_changes_internal(&session_dir, &ws_dir).unwrap();
        assert_eq!(changes_after_new_revert.len(), 1);
        assert_eq!(changes_after_new_revert[0].file_path, "file_old.txt");

        // 4. Revert modified file:
        // Must restore original baseline content, remove from manifest.files, and add to manifest.reverted_files
        revert_session_file_internal(&session_dir, &ws_dir, "file_old.txt").unwrap();
        let restored_content = fs::read_to_string(&file_old).unwrap();
        assert_eq!(restored_content, "original content\nline 2\n");

        let manifest2 = load_manifest(&session_dir);
        assert!(!manifest2.files.contains_key("file_old.txt"));
        assert!(manifest2.reverted_files.contains("file_old.txt"));

        // Verify total changes are now 0 and file_old.txt does NOT reappear as 'created'
        let changes_after_all_reverted = compute_file_changes_internal(&session_dir, &ws_dir).unwrap();
        assert_eq!(changes_after_all_reverted.len(), 0, "All reverted files must disappear from changes list");

        // 5. Subsequent edit in a later turn of the same conversation:
        // Must un-revert and freshly track
        snapshot_file_before_edit_internal(&session_dir, &ws_dir, "file_new.txt").unwrap();
        fs::write(&file_new, "created again in turn 2\n").unwrap();

        let manifest3 = load_manifest(&session_dir);
        assert!(!manifest3.reverted_files.contains("file_new.txt"), "Subsequent edit must remove file from reverted_files");
        assert!(manifest3.files.contains_key("file_new.txt"));

        let changes_turn_2 = compute_file_changes_internal(&session_dir, &ws_dir).unwrap();
        assert_eq!(changes_turn_2.len(), 1);
        assert_eq!(changes_turn_2[0].file_path, "file_new.txt");
        assert_eq!(changes_turn_2[0].status, "created");

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_session_isolation_for_file_tracking() {
        let temp_dir = std::env::temp_dir().join("gemini_diff_session_isolation_test");
        let ws_dir = temp_dir.join("ws");
        let session_1 = temp_dir.join("snapshots").join("sess_aaa");
        let session_2 = temp_dir.join("snapshots").join("sess_bbb");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&ws_dir).unwrap();
        fs::create_dir_all(&session_1).unwrap();
        fs::create_dir_all(&session_2).unwrap();

        let file_shared = ws_dir.join("shared.txt");
        fs::write(&file_shared, "base content\n").unwrap();

        // Session 1 snapshots and modifies shared.txt
        snapshot_file_before_edit_internal(&session_1, &ws_dir, "shared.txt").unwrap();
        fs::write(&file_shared, "base content\nmodified by session 1\n").unwrap();

        // Session 1 reverts shared.txt
        revert_session_file_internal(&session_1, &ws_dir, "shared.txt").unwrap();
        let m1 = load_manifest(&session_1);
        assert!(m1.reverted_files.contains("shared.txt"));

        // Verify Session 2 is completely isolated: its manifest has no knowledge of session 1
        let m2 = load_manifest(&session_2);
        assert!(!m2.reverted_files.contains("shared.txt"));
        assert!(!m2.files.contains_key("shared.txt"));

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_revert_all_session_files_workflow() {
        let temp_dir = std::env::temp_dir().join("gemini_diff_revert_all_test");
        let ws_dir = temp_dir.join("ws");
        let session_id = "test_revert_all_session_id";
        let session_dir = get_session_snapshots_dir(session_id);
        let _ = fs::remove_dir_all(&temp_dir);
        let _ = fs::remove_dir_all(&session_dir);
        fs::create_dir_all(&ws_dir).unwrap();
        fs::create_dir_all(&session_dir).unwrap();

        // 1. Existing file modified
        let file_a = ws_dir.join("file_a.txt");
        fs::write(&file_a, "initial A\n").unwrap();
        snapshot_file_before_edit_internal(&session_dir, &ws_dir, "file_a.txt").unwrap();
        fs::write(&file_a, "modified A\n").unwrap();

        // 2. Created file
        snapshot_file_before_edit_internal(&session_dir, &ws_dir, "file_b.txt").unwrap();
        let file_b = ws_dir.join("file_b.txt");
        fs::write(&file_b, "new B\n").unwrap();

        // 3. Another created file
        snapshot_file_before_edit_internal(&session_dir, &ws_dir, "file_c.txt").unwrap();
        let file_c = ws_dir.join("file_c.txt");
        fs::write(&file_c, "new C\n").unwrap();

        let initial_changes = compute_file_changes_internal(&session_dir, &ws_dir).unwrap();
        assert_eq!(initial_changes.len(), 3);

        // Call revert_all_session_files
        let reverted_count = revert_all_session_files(session_id.to_string(), ws_dir.to_string_lossy().to_string()).unwrap();
        assert_eq!(reverted_count, 3);

        // Verify file_a was restored to baseline
        assert_eq!(fs::read_to_string(&file_a).unwrap(), "initial A\n");

        // Verify created files were deleted from disk
        assert!(!file_b.exists());
        assert!(!file_c.exists());

        // Verify manifest was preserved with empty files and all 3 recorded in reverted_files
        let manifest = load_manifest(&session_dir);
        assert!(manifest.files.is_empty(), "All files must be cleared from manifest.files");
        assert_eq!(manifest.reverted_files.len(), 3);
        assert!(manifest.reverted_files.contains("file_a.txt"));
        assert!(manifest.reverted_files.contains("file_b.txt"));
        assert!(manifest.reverted_files.contains("file_c.txt"));

        // Verify compute_file_changes_internal returns 0
        let changes_after = compute_file_changes_internal(&session_dir, &ws_dir).unwrap();
        assert_eq!(changes_after.len(), 0);

        let _ = fs::remove_dir_all(&temp_dir);
        let _ = fs::remove_dir_all(&session_dir);
    }

    #[test]
    fn test_normalize_file_uri_and_unc_rejection() {
        assert_eq!(
            normalize_file_uri_or_path("file:///C:/Users/dev/my%20app/src/main.rs"),
            Some("C:/Users/dev/my app/src/main.rs".to_string())
        );
        assert_eq!(
            normalize_file_uri_or_path("file://localhost/D:/repo/lib.rs"),
            Some("D:/repo/lib.rs".to_string())
        );
        assert_eq!(
            normalize_file_uri_or_path("file://C:/Users/dev/my%20app/src/main.rs"),
            Some("C:/Users/dev/my app/src/main.rs".to_string())
        );
        assert_eq!(
            normalize_file_uri_or_path("file:///usr/local/bin/agy"),
            Some("/usr/local/bin/agy".to_string())
        );
        assert_eq!(
            normalize_file_uri_or_path("file://remote-server/share/secret.txt"),
            None
        );

        let ws = Path::new("C:\\repo");
        assert_eq!(
            normalize_relative_path("file:///C:/repo/src/my%20file.ts", ws),
            Some("src/my file.ts".to_string())
        );
        assert_eq!(
            normalize_relative_path("file://remote-server/share/a.ts", ws),
            None
        );
    }

    #[test]
    fn test_extract_files_from_session_messages_pascal_case_path() {
        let messages = vec![crate::database::Message {
            id: "m1".to_string(),
            session_id: "s1".to_string(),
            role: "model".to_string(),
            content: String::new(),
            tool_calls_json: Some(
                r#"[{"tool_name":"edit_file","status":"completed","parameters":{"Path":"file:///C:/repo/src/App.svelte"}}]"#
                    .to_string(),
            ),
            token_count: 0,
            acp_message_id: None,
            created_at: "2026-01-01T00:00:00Z".to_string(),
        }];

        let files = extract_files_from_session_messages(&messages, Path::new("C:\\repo"));
        assert_eq!(files, vec!["src/App.svelte".to_string()]);
    }

    #[test]
    fn test_concurrent_snapshots_preserve_all_manifest_entries() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_diff_concurrent_{}", uuid::Uuid::new_v4()));
        let ws_dir = temp_dir.join("ws");
        let session_dir = temp_dir.join("snapshots");
        fs::create_dir_all(&ws_dir).unwrap();
        fs::create_dir_all(&session_dir).unwrap();

        let file_count = 12;
        for i in 0..file_count {
            fs::write(ws_dir.join(format!("file_{}.txt", i)), format!("content {}", i)).unwrap();
        }

        let mut handles = Vec::new();
        for i in 0..file_count {
            let sd = session_dir.clone();
            let wd = ws_dir.clone();
            handles.push(std::thread::spawn(move || {
                snapshot_file_before_edit_internal(&sd, &wd, &format!("file_{}.txt", i)).unwrap();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }

        let manifest = load_manifest(&session_dir);
        assert_eq!(manifest.files.len(), file_count);
        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_build_session_handoff_prompt_formats_digest() {
        let items = vec![SessionChangeDigestItem {
            file_path: "src/main.rs".to_string(),
            status: "modified".to_string(),
            additions: 10,
            deletions: 2,
            diff_excerpt: Some("+println!(\"hi\");".to_string()),
        }];
        let prompt = build_session_handoff_prompt(&items, Some("Add greeting log"));
        assert!(prompt.contains("Add greeting log"));
        assert!(prompt.contains("[MODIFIED] src/main.rs (+10 / -2)"));
        assert!(prompt.contains("println!"));
    }
}
