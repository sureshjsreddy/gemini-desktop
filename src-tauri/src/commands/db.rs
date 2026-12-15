use crate::commands::AppState;
use crate::database::{Message, PromptTemplate, SearchResult, Session, SessionMentionMatch, Workspace};
use tauri::State;

#[tauri::command]
pub fn get_workspaces(state: State<AppState>) -> Result<Vec<Workspace>, String> {
    state.db.list_workspaces()
}

#[tauri::command]
pub fn save_workspace(state: State<AppState>, workspace: Workspace) -> Result<(), String> {
    state.db.save_workspace(workspace)
}

#[tauri::command]
pub fn delete_workspace(state: State<AppState>, id: String) -> Result<(), String> {
    state.db.delete_workspace(&id)
}

#[tauri::command]
pub fn get_sessions(state: State<AppState>, workspace_id: String) -> Result<Vec<Session>, String> {
    state.db.list_sessions(&workspace_id)
}

#[tauri::command]
pub fn create_session(state: State<AppState>, workspace_id: String, title: String) -> Result<Session, String> {
    state.db.create_session(&workspace_id, &title)
}

#[tauri::command]
pub fn rename_session(state: State<AppState>, session_id: String, title: String) -> Result<(), String> {
    state.db.rename_session(&session_id, &title)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpstreamAcpForkTarget {
    None,
    FullTail,
    AtMessageId(String),
}

/// Resolves whether `fork_session` can branch via upstream ACP `session/fork`:
/// - `FullTail` for full-session forks (`None` or the latest message),
/// - `AtMessageId` for mid-history forks targeting a turn with a persisted upstream `acp_message_id` (`_meta.jetbrains.air.fork`),
/// - `None` when unsupported or when no upstream `acp_message_id` was recorded for the target turn.
pub fn resolve_upstream_acp_fork_target(
    existing_msgs: &[Message],
    up_to_message_id: Option<&str>,
    supports_fork: bool,
) -> UpstreamAcpForkTarget {
    if !supports_fork {
        return UpstreamAcpForkTarget::None;
    }
    match (up_to_message_id, existing_msgs.last()) {
        (None, _) => UpstreamAcpForkTarget::FullTail,
        (Some(target_id), Some(last)) if target_id == last.id => UpstreamAcpForkTarget::FullTail,
        (Some(target_id), Some(_)) => existing_msgs
            .iter()
            .find(|m| m.id == target_id)
            .and_then(|m| m.acp_message_id.as_deref())
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(|id| UpstreamAcpForkTarget::AtMessageId(id.to_string()))
            .unwrap_or(UpstreamAcpForkTarget::None),
        _ => UpstreamAcpForkTarget::None,
    }
}

/// Determines whether `fork_session` can branch an upstream live ACP trajectory via `session/fork`
/// (either full-tail or per-turn via `_meta.jetbrains.air.fork.messageId`).
#[cfg(test)]
pub fn should_use_upstream_acp_fork(
    existing_msgs: &[Message],
    up_to_message_id: Option<&str>,
    supports_fork: bool,
) -> bool {
    !matches!(
        resolve_upstream_acp_fork_target(existing_msgs, up_to_message_id, supports_fork),
        UpstreamAcpForkTarget::None
    )
}

#[tauri::command]
pub async fn fork_session(
    state: State<'_, AppState>,
    session_id: String,
    up_to_message_id: Option<String>,
    custom_title: Option<String>,
) -> Result<Session, String> {
    let orig_session = state.db.get_session(&session_id)?;
    let existing_msgs = state.db.list_messages(&session_id)?;
    let fork_target = resolve_upstream_acp_fork_target(
        &existing_msgs,
        up_to_message_id.as_deref(),
        state.acp_session.get_agent_capabilities().supports_fork,
    );

    let mut forked = state
        .db
        .fork_session(&session_id, up_to_message_id.as_deref(), custom_title.as_deref())?;

    let mut upstream_fork_succeeded = false;
    if fork_target != UpstreamAcpForkTarget::None {
        let active_engine = state
            .db
            .get_setting("active_cli_engine")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "gemini".to_string());

        let parent_acp_id = state.acp_session.get_acp_session_id(&session_id).or_else(|| {
            orig_session.as_ref().and_then(|s| {
                if s.acp_engine.as_deref() == Some(active_engine.as_str()) {
                    s.acp_session_id.clone()
                } else {
                    None
                }
            })
        });

        if let Some(source_acp_id) = parent_acp_id.filter(|id| !id.trim().is_empty()) {
            let ws_path_str = state
                .db
                .list_workspaces()
                .ok()
                .and_then(|list| list.into_iter().find(|w| w.id == forked.workspace_id))
                .map(|w| w.path)
                .unwrap_or_else(|| ".".to_string());
            let mcp_bundle = crate::commands::mcp::get_active_mcp_bundle_for_session(
                Some(ws_path_str.as_str()),
                &active_engine,
            );
            let mut fork_map = serde_json::Map::new();
            fork_map.insert("sessionId".to_string(), serde_json::json!(source_acp_id));
            fork_map.insert("cwd".to_string(), serde_json::json!(ws_path_str));
            fork_map.insert("mcpServers".to_string(), serde_json::Value::Array(mcp_bundle.servers));

            let mut meta_obj = serde_json::Map::new();
            if active_engine.eq_ignore_ascii_case("agy") {
                if let Some(serde_json::Value::Object(agy_meta)) =
                    crate::commands::mcp::build_agy_acp_session_meta(None, &mcp_bundle.eager_server_names)
                {
                    for (k, v) in agy_meta {
                        meta_obj.insert(k, v);
                    }
                }
            }
            if let UpstreamAcpForkTarget::AtMessageId(ref fork_msg_id) = fork_target {
                meta_obj.insert(
                    "jetbrains".to_string(),
                    serde_json::json!({
                        "air": {
                            "fork": {
                                "messageId": fork_msg_id
                            }
                        }
                    }),
                );
            }
            if !meta_obj.is_empty() {
                fork_map.insert("_meta".to_string(), serde_json::Value::Object(meta_obj));
            }

            let fork_params = serde_json::Value::Object(fork_map);
            if let Ok(res) = state
                .acp_session
                .send_request_with_response("session/fork", fork_params)
                .await
            {
                if let Some(new_acp_id) = res
                    .get("sessionId")
                    .and_then(|s| s.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    upstream_fork_succeeded = true;
                    state.acp_session.register_session_mapping(&forked.id, new_acp_id);
                    let _ = state.db.update_session_acp_binding(
                        &forked.id,
                        Some(new_acp_id),
                        Some(&active_engine),
                    );
                    forked.acp_session_id = Some(new_acp_id.to_string());
                    forked.acp_engine = Some(active_engine);
                }
            }
        }
    }

    if !upstream_fork_succeeded {
        let _ = state.db.clear_session_acp_message_ids(&forked.id);
    }

    Ok(forked)
}

#[tauri::command]
pub async fn delete_session(state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    state.acp_session.close_session_if_supported(&session_id).await;
    let _ = crate::commands::session_diff::clear_session_snapshots(session_id.clone());
    state.db.delete_session(&session_id)
}

#[tauri::command]
pub fn get_session_messages(state: State<AppState>, session_id: String) -> Result<Vec<Message>, String> {
    state.db.list_messages(&session_id)
}

#[tauri::command]
pub fn save_message(state: State<AppState>, msg: Message) -> Result<(), String> {
    state.db.save_message(msg)
}

#[tauri::command]
pub fn get_prompts(state: State<AppState>) -> Result<Vec<PromptTemplate>, String> {
    state.db.list_prompts()
}

#[tauri::command]
pub fn search_history(state: State<AppState>, query: String) -> Result<Vec<SearchResult>, String> {
    state.db.search_fts(&query)
}

#[tauri::command]
pub fn search_mention_sessions(
    state: State<AppState>,
    workspace_id: Option<String>,
    query: String,
) -> Result<Vec<SessionMentionMatch>, String> {
    state.db.search_mention_sessions(workspace_id.as_deref(), &query, 20)
}

#[tauri::command]
pub fn get_session_context_excerpt(
    state: State<AppState>,
    session_id: String,
) -> Result<Option<String>, String> {
    state.db.get_session_context_excerpt(&session_id, 8000)
}

pub fn format_session_export(session_id: &str, messages: &[Message], format: &str) -> Result<String, String> {
    match format {
        "json" => serde_json::to_string_pretty(messages).map_err(|e| e.to_string()),
        "txt" => {
            let mut txt = String::new();
            for m in messages {
                txt.push_str(&format!("{}: {}\n\n", m.role.to_uppercase(), m.content));
            }
            Ok(txt)
        }
        _ => {
            // Markdown export
            let mut md = String::new();
            md.push_str(&format!("# Chat Export - Session {}\n\n", session_id));
            for m in messages {
                if m.role == "user" {
                    md.push_str(&format!("### 👤 User\n\n{}\n\n---\n\n", m.content));
                } else {
                    md.push_str(&format!("### ✨ Gemini\n\n{}\n\n---\n\n", m.content));
                }
            }
            Ok(md)
        }
    }
}

#[tauri::command]
pub fn export_session(state: State<AppState>, session_id: String, format: String) -> Result<String, String> {
    let messages = state.db.list_messages(&session_id)?;
    format_session_export(&session_id, &messages, &format)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_session_export() {
        let messages = vec![
            Message {
                id: "msg-1".to_string(),
                session_id: "sess-test".to_string(),
                role: "user".to_string(),
                content: "Explain Rust borrowing".to_string(),
                tool_calls_json: None,
                token_count: 5,
                acp_message_id: None,
                created_at: "2026-09-23T12:00:00Z".to_string(),
            },
            Message {
                id: "msg-2".to_string(),
                session_id: "sess-test".to_string(),
                role: "assistant".to_string(),
                content: "Borrowing allows references without transfer of ownership.".to_string(),
                tool_calls_json: None,
                token_count: 10,
                acp_message_id: None,
                created_at: "2026-09-23T12:00:05Z".to_string(),
            },
        ];

        // 1. Markdown
        let md = format_session_export("sess-test", &messages, "md").unwrap();
        assert!(md.contains("# Chat Export - Session sess-test"));
        assert!(md.contains("### 👤 User"));
        assert!(md.contains("Explain Rust borrowing"));
        assert!(md.contains("### ✨ Gemini"));

        // 2. Text
        let txt = format_session_export("sess-test", &messages, "txt").unwrap();
        assert!(txt.contains("USER: Explain Rust borrowing"));
        assert!(txt.contains("ASSISTANT: Borrowing allows references"));

        // 3. JSON
        let json_str = format_session_export("sess-test", &messages, "json").unwrap();
        let parsed: Vec<Message> = serde_json::from_str(&json_str).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].content, "Explain Rust borrowing");
    }

    #[test]
    fn test_should_use_upstream_acp_fork_gating() {
        let msgs = vec![
            Message {
                id: "m1".to_string(),
                session_id: "s1".to_string(),
                role: "user".to_string(),
                content: "hi".to_string(),
                tool_calls_json: None,
                token_count: 1,
                acp_message_id: None,
                created_at: "2026-12-07T00:00:00Z".to_string(),
            },
            Message {
                id: "m2".to_string(),
                session_id: "s1".to_string(),
                role: "assistant".to_string(),
                content: "hello".to_string(),
                tool_calls_json: None,
                token_count: 2,
                acp_message_id: Some("acp-step-2".to_string()),
                created_at: "2026-12-07T00:00:01Z".to_string(),
            },
            Message {
                id: "m3".to_string(),
                session_id: "s1".to_string(),
                role: "user".to_string(),
                content: "second".to_string(),
                tool_calls_json: None,
                token_count: 1,
                acp_message_id: None,
                created_at: "2026-12-07T00:00:02Z".to_string(),
            },
            Message {
                id: "m4".to_string(),
                session_id: "s1".to_string(),
                role: "assistant".to_string(),
                content: "second reply".to_string(),
                tool_calls_json: None,
                token_count: 2,
                acp_message_id: None,
                created_at: "2026-12-07T00:00:03Z".to_string(),
            },
        ];
        assert_eq!(
            resolve_upstream_acp_fork_target(&msgs, None, true),
            UpstreamAcpForkTarget::FullTail
        );
        assert_eq!(
            resolve_upstream_acp_fork_target(&msgs, Some("m4"), true),
            UpstreamAcpForkTarget::FullTail
        );
        assert_eq!(
            resolve_upstream_acp_fork_target(&msgs, Some("m2"), true),
            UpstreamAcpForkTarget::AtMessageId("acp-step-2".to_string())
        );
        assert_eq!(
            resolve_upstream_acp_fork_target(&msgs, Some("m1"), true),
            UpstreamAcpForkTarget::None
        );
        assert!(should_use_upstream_acp_fork(&msgs, None, true));
        assert!(should_use_upstream_acp_fork(&msgs, Some("m2"), true));
        assert!(should_use_upstream_acp_fork(&msgs, Some("m4"), true));
        assert!(!should_use_upstream_acp_fork(&msgs, Some("m1"), true));
        assert!(!should_use_upstream_acp_fork(&msgs, Some("missing"), true));
        assert!(!should_use_upstream_acp_fork(&msgs, None, false));
        assert!(!should_use_upstream_acp_fork(&[], Some("m1"), true));
    }
}
