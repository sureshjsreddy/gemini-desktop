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
}
