pub mod db;
pub mod session;
pub mod workspace;
pub mod mcp;
pub mod terminal;
pub mod updater;
pub mod setup;
pub mod debug_doctor;
pub mod notification;
pub mod session_diff;
pub mod settings;
pub mod git;
pub mod plugins;
pub mod headless_ai;
pub mod power_tools;
pub mod agent_suggest;

pub use db::*;
pub use session::*;
pub use workspace::*;
pub use mcp::*;
pub use terminal::*;
pub use updater::*;
pub use setup::*;
pub use debug_doctor::*;
pub use notification::*;
pub use session_diff::*;
pub use settings::*;
pub use git::*;
pub use plugins::*;
pub use power_tools::*;
pub use agent_suggest::*;

use crate::acp_client::AcpSession;
use crate::database::DbManager;
use crate::process_manager::ProcessSupervisor;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use tokio::sync::Mutex;

/// Strips ANSI CSI/OSC escape sequences and unsafe control characters from CLI text output.
pub fn strip_ansi_and_control_chars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(n) = chars.next() {
                        if n == '\x07' {
                            break;
                        }
                        if n == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
            continue;
        }
        if c.is_control() && !matches!(c, '\n' | '\r' | '\t') {
            continue;
        }
        out.push(c);
    }
    out
}

pub fn strip_utf8_bom(s: &str) -> &str {
    s.trim_start_matches('\u{feff}')
}

/// Converts JSONC text (with optional UTF-8 BOM, `//` line comments, `/* */` block comments,
/// and trailing commas before `}` / `]`) into strict JSON without mutating string literals.
pub fn strip_jsonc(input: &str) -> String {
    let clean = strip_utf8_bom(input);
    let bytes = clean.as_bytes();
    let mut no_comments = String::with_capacity(clean.len());
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    while i < bytes.len() {
        let ch = clean[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();

        if in_string {
            no_comments.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += ch_len;
            continue;
        }

        if ch == '"' {
            in_string = true;
            no_comments.push(ch);
            i += ch_len;
            continue;
        }

        if ch == '/' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if next == b'/' {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if next == b'*' {
                i += 2;
                while i + 1 < bytes.len() {
                    if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
                // Handle unterminated block comment cleanly
                if i == bytes.len().saturating_sub(1) && bytes.last() != Some(&b'/') {
                    i = bytes.len();
                }
                continue;
            }
        }

        no_comments.push(ch);
        i += ch_len;
    }

    // Second pass: remove trailing commas immediately before `}` or `]` outside strings.
    let nb = no_comments.as_bytes();
    let mut out = String::with_capacity(no_comments.len());
    let mut j = 0usize;
    in_string = false;
    escaped = false;

    while j < nb.len() {
        let ch = no_comments[j..].chars().next().unwrap();
        let ch_len = ch.len_utf8();

        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            j += ch_len;
            continue;
        }

        if ch == '"' {
            in_string = true;
            out.push(ch);
            j += ch_len;
            continue;
        }

        if ch == ',' {
            let mut k = j + ch_len;
            while k < nb.len() && matches!(nb[k], b' ' | b'\t' | b'\r' | b'\n') {
                k += 1;
            }
            if k < nb.len() && matches!(nb[k], b'}' | b']') {
                j += ch_len;
                continue;
            }
        }

        out.push(ch);
        j += ch_len;
    }

    out
}

/// Parses JSON or JSONC (`//`, `/* */`, trailing commas, UTF-8 BOM) into a `serde_json::Value`.
pub fn parse_jsonc_value(input: &str) -> Result<serde_json::Value, String> {
    let stripped = strip_jsonc(input);
    serde_json::from_str(stripped.trim()).map_err(|e| e.to_string())
}

fn is_transient_windows_lock_error(err: &std::io::Error) -> bool {
    if err.kind() == std::io::ErrorKind::PermissionDenied {
        return true;
    }
    #[cfg(target_os = "windows")]
    {
        // ERROR_SHARING_VIOLATION (32), ERROR_LOCK_VIOLATION (33), ERROR_ACCESS_DENIED (5)
        if matches!(err.raw_os_error(), Some(5 | 32 | 33)) {
            return true;
        }
    }
    false
}

/// Reads a UTF-8 file with bounded retries for transient Windows AV / concurrent-write locks.
pub fn read_file_with_retry(path: &std::path::Path) -> std::io::Result<String> {
    const DELAYS_MS: [u64; 3] = [50, 100, 150];
    let mut attempt = 0usize;
    loop {
        match std::fs::read_to_string(path) {
            Ok(content) => return Ok(content),
            Err(err) if attempt < DELAYS_MS.len() && is_transient_windows_lock_error(&err) => {
                std::thread::sleep(std::time::Duration::from_millis(DELAYS_MS[attempt]));
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

/// Renames a file with bounded retries for transient Windows AV / concurrent-write locks.
pub fn rename_with_retry(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    const DELAYS_MS: [u64; 3] = [50, 100, 150];
    let mut attempt = 0usize;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) if attempt < DELAYS_MS.len() && is_transient_windows_lock_error(&err) => {
                std::thread::sleep(std::time::Duration::from_millis(DELAYS_MS[attempt]));
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

/// Reads an existing JSON/JSONC config file before structured merges.
/// When `has_raw_override` is false, read/parse errors fail instead of returning `None`
/// and overwriting the user's file with defaults.
pub fn read_existing_jsonc_for_merge(
    path: &std::path::Path,
    has_raw_override: bool,
) -> Result<Option<serde_json::Value>, String> {
    if !path.exists() && std::fs::symlink_metadata(path).is_err() {
        return Ok(None);
    }
    let result = read_file_with_retry(path)
        .map_err(|e| format!("Failed to read existing config {}: {}", path.display(), e))
        .and_then(|content| {
            parse_jsonc_value(&content)
                .map_err(|e| format!("Failed to parse existing config JSON in {}: {}", path.display(), e))
        });
    match result {
        Ok(val) => Ok(Some(val)),
        Err(err) => {
            if has_raw_override {
                Ok(None)
            } else {
                Err(err)
            }
        }
    }
}

/// Atomically writes a config file through any resolved symlink target so symlinked
/// dotfiles retain their link and regular targets are never truncated mid-write.
pub fn write_file_preserving_symlink(
    path: &std::path::Path,
    content: &str,
) -> Result<(), String> {
    let target = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            let resolved = std::fs::canonicalize(path)
                .map_err(|e| format!("Failed to resolve symlink {}: {}", path.display(), e))?;
            if !resolved.is_file() {
                return Err(format!("Config symlink target is not a regular file: {}", resolved.display()));
            }
            resolved
        }
        Ok(meta) => {
            if !meta.is_file() {
                return Err(format!("Config path is not a regular file: {}", path.display()));
            }
            path.to_path_buf()
        }
        Err(_) => path.to_path_buf(),
    };

    let parent = target
        .parent()
        .ok_or_else(|| format!("Invalid config target directory: {}", target.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Failed to create config parent directory {}: {}", parent.display(), e))?;
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    let tmp_path = parent.join(format!(".{}.tmp.{}", file_name, uuid::Uuid::new_v4()));

    std::fs::write(&tmp_path, content)
        .map_err(|e| format!("Failed to write temporary config file: {}", e))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600));
    }

    if let Err(err) = rename_with_retry(&tmp_path, &target) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Failed to finalize config file {}: {}", target.display(), err));
    }

    Ok(())
}

/// Safely truncates `s` to at most `max_chars` Unicode scalar values, appending `"..."`
/// when shortened without slicing across multi-byte UTF-8 character boundaries.
pub fn truncate_utf8_with_ellipsis(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let keep = max_chars.saturating_sub(3);
    let prefix: String = s.chars().take(keep).collect();
    if max_chars >= 3 {
        format!("{}...", prefix)
    } else {
        prefix
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GeminiEnvStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub details: String,
}

pub struct AppState {
    pub db: DbManager,
    pub supervisor: ProcessSupervisor,
    pub acp_session: Arc<AcpSession>,
    pub active_process_workspace: Arc<Mutex<Option<String>>>,
    pub active_child: Arc<Mutex<Option<std::process::Child>>>,
    pub search_generation: Arc<AtomicU64>,
}

#[tauri::command]
pub async fn check_gemini_env(state: tauri::State<'_, AppState>) -> Result<GeminiEnvStatus, String> {
    let active_engine = state
        .db
        .get_setting("active_cli_engine")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "gemini".to_string());
    let adapter = crate::engines::get_adapter(&active_engine);
    let desc = adapter.static_descriptor();

    match adapter.find_executable() {
        Some(bin_path) => {
            let path_str = bin_path.to_string_lossy().to_string();
            let ver_check = ProcessSupervisor::build_cli_command(&bin_path, &["--version"]).output();

            let version = if let Ok(ver_out) = ver_check {
                if ver_out.status.success() {
                    let v = strip_ansi_and_control_chars(&String::from_utf8_lossy(&ver_out.stdout))
                        .trim()
                        .to_string();
                    if v.is_empty() {
                        "installed".to_string()
                    } else {
                        v
                    }
                } else {
                    "installed".to_string()
                }
            } else {
                "installed".to_string()
            };

            Ok(GeminiEnvStatus {
                installed: true,
                path: Some(path_str),
                version: Some(version),
                details: format!("{} found and verified on system.", desc.display_name),
            })
        }
        None => Ok(GeminiEnvStatus {
            installed: false,
            path: None,
            version: None,
            details: format!("{} not found in PATH or standard installation directories.", desc.display_name),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_utf8_with_ellipsis_edge_cases() {
        assert_eq!(truncate_utf8_with_ellipsis("abcdef", 10), "abcdef");
        assert_eq!(truncate_utf8_with_ellipsis("abcdef", 6), "abcdef");
        assert_eq!(truncate_utf8_with_ellipsis("abcdef", 5), "ab...");
        assert_eq!(truncate_utf8_with_ellipsis("abcdef", 3), "...");
        assert_eq!(truncate_utf8_with_ellipsis("abcdef", 2), "");
        assert_eq!(truncate_utf8_with_ellipsis("abcdef", 0), "");

        // Multi-byte Persian ZWNJ (U+200C) and ZWJ emoji clusters must stay valid UTF-8
        let persian_zwnj = "می\u{200C}خواهم یک متن طولانی بنویسم";
        let truncated_fa = truncate_utf8_with_ellipsis(persian_zwnj, 12);
        assert!(truncated_fa.ends_with("..."));
        assert_eq!(truncated_fa.chars().count(), 12);
        assert!(truncated_fa.contains('\u{200C}'));
    }

    #[test]
    fn test_shared_ansi_stripping_across_cli_parsers() {
        assert_eq!(
            strip_ansi_and_control_chars("\x1b[32m1.5.31\x1b[0m\x07\n"),
            "1.5.31\n"
        );
        let raw_commit = "\x1b[36m```text\nfeat: harden path guards\n```\x1b[0m";
        assert_eq!(git::clean_commit_output(raw_commit), "feat: harden path guards");
    }

    #[test]
    fn test_parse_jsonc_value_strips_comments_trailing_commas_and_preserves_strings() {
        let raw = "\u{feff}{\n  // line comment\n  \"url\": \"https://example.com/a//b/*c*/,\", /* block */\n  \"list\": [\n    \"item,\",\n  ],\n}";
        let parsed = parse_jsonc_value(raw).expect("JSONC should parse");
        assert_eq!(parsed["url"], "https://example.com/a//b/*c*/,");
        assert_eq!(parsed["list"], serde_json::json!(["item,"]));
    }
}
