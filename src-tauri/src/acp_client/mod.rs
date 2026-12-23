pub mod errors;
pub mod policy;
pub mod tools;
pub mod types;
pub mod usage;

pub use errors::*;
pub use policy::*;
pub use tools::*;
pub use types::*;
pub use usage::*;

use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;
use tokio::time::{timeout, Duration};

pub type PendingRequestMap = HashMap<u64, oneshot::Sender<Result<Value, JsonRpcError>>>;

pub struct AcpSession {
    next_id: AtomicU64,
    stdin_writer: Arc<StdMutex<Option<Box<dyn Write + Send>>>>,
    pending_requests: Arc<StdMutex<PendingRequestMap>>,
    pending_permissions: Arc<StdMutex<HashMap<String, Vec<PermissionOption>>>>,
    pending_prompt_sessions: Arc<StdMutex<HashMap<u64, String>>>,
    local_to_acp: Arc<StdMutex<HashMap<String, String>>>,
    acp_to_local: Arc<StdMutex<HashMap<String, String>>>,
    active_local_session: Arc<StdMutex<Option<String>>>,
    session_approval_modes: Arc<StdMutex<HashMap<String, String>>>,
    active_approval_mode: Arc<StdMutex<String>>,
    workspace_dir: Arc<StdMutex<Option<PathBuf>>>,
    terminal_results: Arc<StdMutex<HashMap<String, (String, i32)>>>,
    track_file_changes: Arc<std::sync::atomic::AtomicBool>,
    agent_capabilities: Arc<StdMutex<AgentCapabilitiesState>>,
}

impl AcpSession {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            stdin_writer: Arc::new(StdMutex::new(None)),
            pending_requests: Arc::new(StdMutex::new(HashMap::new())),
            pending_permissions: Arc::new(StdMutex::new(HashMap::new())),
            pending_prompt_sessions: Arc::new(StdMutex::new(HashMap::new())),
            local_to_acp: Arc::new(StdMutex::new(HashMap::new())),
            acp_to_local: Arc::new(StdMutex::new(HashMap::new())),
            active_local_session: Arc::new(StdMutex::new(None)),
            session_approval_modes: Arc::new(StdMutex::new(HashMap::new())),
            active_approval_mode: Arc::new(StdMutex::new("default".to_string())),
            workspace_dir: Arc::new(StdMutex::new(None)),
            terminal_results: Arc::new(StdMutex::new(HashMap::new())),
            track_file_changes: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            agent_capabilities: Arc::new(StdMutex::new(AgentCapabilitiesState::default())),
        }
    }

    pub async fn set_stdin(&self, writer: Box<dyn Write + Send>) {
        let writer_arc = Arc::clone(&self.stdin_writer);
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(mut guard) = writer_arc.lock() {
                *guard = Some(writer);
            }
        })
        .await;
    }

    async fn write_json_line(&self, json_line: String) -> Result<(), String> {
        let writer_arc = Arc::clone(&self.stdin_writer);
        tokio::task::spawn_blocking(move || {
            let mut guard = writer_arc
                .lock()
                .map_err(|_| "CLI stdin writer mutex poisoned".to_string())?;
            if let Some(writer) = guard.as_mut() {
                writer.write_all(json_line.as_bytes()).map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
                Ok(())
            } else {
                Err("CLI stdin is not connected".to_string())
            }
        })
        .await
        .map_err(|e| format!("CLI stdin writer task failed: {}", e))?
    }

    pub fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::SeqCst)
    }

    pub fn register_session_mapping(&self, local_id: &str, acp_id: &str) {
        if let Ok(mut l2a) = self.local_to_acp.lock() {
            l2a.insert(local_id.to_string(), acp_id.to_string());
        }
        if let Ok(mut a2l) = self.acp_to_local.lock() {
            a2l.insert(acp_id.to_string(), local_id.to_string());
        }
    }

    pub fn get_acp_session_id(&self, local_id: &str) -> Option<String> {
        self.local_to_acp.lock().ok()?.get(local_id).cloned()
    }

    pub fn get_local_session_id(&self, acp_id: &str) -> Option<String> {
        self.acp_to_local.lock().ok()?.get(acp_id).cloned()
    }

    pub fn remove_session(&self, local_id: &str) {
        if let Ok(mut l2a) = self.local_to_acp.lock() {
            if let Some(acp_id) = l2a.remove(local_id) {
                if let Ok(mut a2l) = self.acp_to_local.lock() {
                    a2l.remove(&acp_id);
                }
            }
        }
    }

    pub fn set_active_local_session(&self, local_id: &str) {
        if let Ok(mut guard) = self.active_local_session.lock() {
            *guard = Some(local_id.to_string());
        }
    }

    pub fn get_active_local_session(&self) -> Option<String> {
        self.active_local_session.lock().ok()?.clone()
    }

    pub fn clear_sessions(&self) {
        if let Ok(mut l2a) = self.local_to_acp.lock() {
            l2a.clear();
        }
        if let Ok(mut a2l) = self.acp_to_local.lock() {
            a2l.clear();
        }
        if let Ok(mut map) = self.pending_prompt_sessions.lock() {
            map.clear();
        }
        if let Ok(mut guard) = self.active_local_session.lock() {
            *guard = None;
        }
        if let Ok(mut modes) = self.session_approval_modes.lock() {
            modes.clear();
        }
        if let Ok(mut caps) = self.agent_capabilities.lock() {
            *caps = AgentCapabilitiesState::default();
        }
    }

    pub fn set_agent_capabilities_from_init(&self, init_result: &Value) -> AgentCapabilitiesState {
        let parsed = parse_agent_capabilities(init_result);
        if let Ok(mut caps) = self.agent_capabilities.lock() {
            *caps = parsed.clone();
        }
        parsed
    }

    pub fn get_agent_capabilities(&self) -> AgentCapabilitiesState {
        self.agent_capabilities
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_session_mode(&self, session_id: &str, mode: &str) {
        if let Ok(mut guard) = self.session_approval_modes.lock() {
            guard.insert(session_id.to_string(), mode.to_string());
        }
        if let Ok(mut guard) = self.active_approval_mode.lock() {
            *guard = mode.to_string();
        }
    }

    pub fn get_session_mode(&self, session_id: &str) -> String {
        if let Ok(guard) = self.session_approval_modes.lock() {
            if let Some(m) = guard.get(session_id) {
                return m.clone();
            }
        }
        if let Ok(guard) = self.active_approval_mode.lock() {
            return guard.clone();
        }
        "default".to_string()
    }

    pub fn register_prompt_request(&self, request_id: u64, local_session_id: &str) {
        if let Ok(mut map) = self.pending_prompt_sessions.lock() {
            map.insert(request_id, local_session_id.to_string());
        }
    }

    pub fn take_prompt_session(&self, request_id: u64) -> Option<String> {
        self.pending_prompt_sessions.lock().ok()?.remove(&request_id)
    }

    #[allow(dead_code)]
    pub fn has_pending_prompt(&self) -> bool {
        self.pending_prompt_sessions.lock().map(|m| !m.is_empty()).unwrap_or(false)
    }

    pub fn has_pending_prompt_for_session(&self, session_id: &str) -> bool {
        self.pending_prompt_sessions.lock().map(|m| m.values().any(|s| s == session_id)).unwrap_or(false)
    }

    pub fn take_pending_request(&self, id: u64) -> Option<oneshot::Sender<Result<Value, JsonRpcError>>> {
        self.pending_requests.lock().ok()?.remove(&id)
    }

    /// Fails all pending JSON-RPC requests immediately (e.g. when the CLI child process exits).
    pub fn fail_all_pending_requests(&self, message: &str) {
        let waiters: Vec<oneshot::Sender<Result<Value, JsonRpcError>>> = {
            if let Ok(mut guard) = self.pending_requests.lock() {
                guard.drain().map(|(_, tx)| tx).collect()
            } else {
                Vec::new()
            }
        };
        for tx in waiters {
            let _ = tx.send(Err(JsonRpcError {
                code: -32000,
                message: message.to_string(),
                data: None,
            }));
        }
    }

    pub fn set_track_file_changes(&self, enabled: bool) {
        self.track_file_changes.store(enabled, Ordering::Relaxed);
    }

    pub fn is_track_file_changes_enabled(&self) -> bool {
        self.track_file_changes.load(Ordering::Relaxed)
    }

    pub fn set_workspace_dir(&self, dir: PathBuf) {
        if let Ok(mut guard) = self.workspace_dir.lock() {
            *guard = Some(dir);
        }
    }

    pub fn get_workspace_dir(&self) -> Option<PathBuf> {
        self.workspace_dir.lock().ok()?.clone()
    }

    pub fn store_terminal_result(&self, id: &str, output: String, exit_code: i32) {
        if let Ok(mut guard) = self.terminal_results.lock() {
            guard.insert(id.to_string(), (output, exit_code));
        }
    }

    pub fn get_terminal_result(&self, id: &str) -> Option<(String, i32)> {
        self.terminal_results.lock().ok()?.get(id).cloned()
    }

    pub fn remove_terminal_result(&self, id: &str) {
        if let Ok(mut guard) = self.terminal_results.lock() {
            guard.remove(id);
        }
    }

    #[allow(dead_code)]
    pub async fn send_request(&self, method: &str, params: Value) -> Result<u64, String> {
        let id = self.next_id();
        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: method.to_string(),
            params,
        };

        let json_line = serde_json::to_string(&req).map_err(|e| e.to_string())? + "\n";

        self.write_json_line(json_line).await?;
        Ok(id)
    }

    pub async fn send_prompt_request(&self, local_session_id: &str, params: Value) -> Result<u64, String> {
        let id = self.next_id();
        self.register_prompt_request(id, local_session_id);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: "session/prompt".to_string(),
            params,
        };

        let json_line = serde_json::to_string(&req).map_err(|e| e.to_string())? + "\n";

        match self.write_json_line(json_line).await {
            Ok(()) => Ok(id),
            Err(e) => {
                self.take_prompt_session(id);
                Err(e)
            }
        }
    }

    pub async fn send_request_with_response(&self, method: &str, params: Value) -> Result<Value, String> {
        self.send_request_with_timeout(method, params, Duration::from_secs(20)).await
    }

    pub async fn send_request_with_timeout(&self, method: &str, params: Value, wait: Duration) -> Result<Value, String> {
        let id = self.next_id();
        let (tx, rx) = oneshot::channel();
        if let Ok(mut guard) = self.pending_requests.lock() {
            guard.insert(id, tx);
        }

        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: method.to_string(),
            params,
        };

        let json_line = serde_json::to_string(&req).map_err(|e| e.to_string())? + "\n";

        if let Err(e) = self.write_json_line(json_line).await {
            if let Ok(mut pguard) = self.pending_requests.lock() {
                pguard.remove(&id);
            }
            return Err(e);
        }

        match timeout(wait, rx).await {
            Ok(Ok(Ok(val))) => Ok(val),
            Ok(Ok(Err(rpc_err))) => Err(format!("RPC error (code {}): {}", rpc_err.code, rpc_err.message)),
            Ok(Err(_)) => Err("Pending request dropped without response".to_string()),
            Err(_) => {
                if let Ok(mut pguard) = self.pending_requests.lock() {
                    pguard.remove(&id);
                }
                Err(format!("Timed out waiting for response to '{}'", method))
            }
        }
    }

    #[allow(dead_code)]
    pub async fn send_response(&self, id: u64, result: Value) -> Result<(), String> {
        self.send_response_value(serde_json::Value::Number(id.into()), result).await
    }

    pub async fn send_response_value(&self, id: Value, result: Value) -> Result<(), String> {
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        });
        let json_line = serde_json::to_string(&resp).map_err(|e| e.to_string())? + "\n";

        self.write_json_line(json_line).await
    }

    pub async fn send_error_response_value(&self, id: Value, code: i64, message: &str) -> Result<(), String> {
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": code,
                "message": message
            }
        });
        let json_line = serde_json::to_string(&resp).map_err(|e| e.to_string())? + "\n";

        self.write_json_line(json_line).await
    }

    #[allow(dead_code)]
    pub async fn send_error_response(&self, id: u64, code: i64, message: &str) -> Result<(), String> {
        self.send_error_response_value(serde_json::Value::Number(id.into()), code, message).await
    }

    pub async fn send_notification(&self, method: &str, params: Value) -> Result<(), String> {
        let notif = serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let json_line = serde_json::to_string(&notif).map_err(|e| e.to_string())? + "\n";

        self.write_json_line(json_line).await
    }

    pub async fn send_cancel(&self, session_id: Option<&str>, target_request_id: Option<u64>) -> Result<(), String> {
        let mut params = serde_json::Map::new();
        if let Some(sid) = session_id {
            let actual_sid = self.get_acp_session_id(sid).unwrap_or_else(|| sid.to_string());
            params.insert("sessionId".to_string(), serde_json::Value::String(actual_sid));
        }

        // Per ACP specification: session/cancel is a JSON-RPC notification (no 'id' field)
        self.send_notification("session/cancel", serde_json::Value::Object(params)).await?;

        // Also send $/cancel_request notification if target_request_id is provided
        if let Some(rid) = target_request_id {
            let _ = self.send_notification("$/cancel_request", serde_json::json!({ "id": rid })).await;
        }

        Ok(())
    }

    /// Best-effort ACP `session/close` when the connected CLI advertises
    /// `sessionCapabilities.close`. Always removes the local session mapping first.
    pub async fn close_session_if_supported(&self, local_session_id: &str) {
        let acp_sid = self.get_acp_session_id(local_session_id);
        let supports_close = self.get_agent_capabilities().supports_close;
        self.remove_session(local_session_id);

        if !supports_close {
            return;
        }
        if let Some(sid) = acp_sid {
            let trimmed = sid.trim();
            if !trimmed.is_empty() {
                let _ = self
                    .send_request_with_timeout(
                        "session/close",
                        serde_json::json!({ "sessionId": trimmed }),
                        Duration::from_secs(3),
                    )
                    .await;
            }
        }
    }

    #[allow(dead_code)]
    pub async fn send_steering(&self, session_id: &str, hint: &str) -> Result<(), String> {
        let actual_sid = self.get_acp_session_id(session_id).unwrap_or_else(|| session_id.to_string());
        let params = serde_json::json!({
            "sessionId": actual_sid,
            "hint": hint,
            "text": hint,
        });

        // 1. Send official ACP session/steer notification
        self.send_notification("session/steer", params.clone()).await?;

        // 2. Also send session/prompt_hint notification for broader ACP protocol compatibility
        let _ = self.send_notification("session/prompt_hint", params).await;

        Ok(())
    }

    pub fn store_permission_options_value(&self, req_id: &Value, options: Vec<PermissionOption>) {
        let key = match req_id {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => req_id.to_string(),
        };
        if let Ok(mut guard) = self.pending_permissions.lock() {
            guard.insert(key, options);
        }
    }

    #[allow(dead_code)]
    pub fn store_permission_options(&self, request_id: u64, options: Vec<PermissionOption>) {
        self.store_permission_options_value(&Value::Number(request_id.into()), options);
    }

    #[allow(dead_code)]
    pub async fn respond_permission(&self, request_id: Value, option_id: Option<String>, allowed: bool) -> Result<(), String> {
        self.respond_permission_with_answer(request_id, option_id, allowed, None).await
    }

    pub async fn respond_permission_with_answer(
        &self,
        request_id: Value,
        option_id: Option<String>,
        allowed: bool,
        custom_answer: Option<String>,
    ) -> Result<(), String> {
        let key = match &request_id {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => request_id.to_string(),
        };
        let stored_options = self.pending_permissions.lock().ok().and_then(|mut m| m.remove(&key));
        let result = build_permission_response_with_answer(allowed, option_id, stored_options, custom_answer);
        self.send_response_value(request_id, result).await
    }
}


pub fn handle_acp_line(line: &str, app_handle: &AppHandle, acp_session: &Arc<AcpSession>, active_session_id: &str) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }

    // Try parsing as JSON-RPC object
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        // Parse ID flexibly as u64 whether serialized as a JSON number or string
        let req_id_num = val.get("id").and_then(|i| {
            if let Some(u) = i.as_u64() {
                Some(u)
            } else if let Some(s) = i.as_str() {
                s.parse::<u64>().ok()
            } else {
                None
            }
        });

        // 1. Resolve pending request if this response corresponds to one (e.g. initialize, session/new)
        if let Some(id) = req_id_num {
            if let Some(tx) = acp_session.take_pending_request(id) {
                if let Some(err_val) = val.get("error") {
                    let err: JsonRpcError = serde_json::from_value(err_val.clone()).unwrap_or_else(|_| JsonRpcError {
                        code: err_val.get("code").and_then(|c| c.as_i64()).unwrap_or(-32603),
                        message: err_val.get("message").and_then(|m| m.as_str()).unwrap_or("Unknown RPC error").to_string(),
                        data: err_val.get("data").cloned(),
                    });
                    let _ = tx.send(Err(err));
                    return;
                } else if let Some(res_val) = val.get("result") {
                    let _ = tx.send(Ok(res_val.clone()));
                    return;
                }
            }

            // 1b. Check if this is the completion response for a session/prompt request
            let target_session_opt = acp_session.take_prompt_session(id)
                .or_else(|| {
                    if val.pointer("/result/stopReason").is_some()
                        || val.pointer("/result/content").is_some()
                        || val.pointer("/result/sessionId").is_some()
                        || (val.get("error").is_some() && val.get("result").is_none())
                    {
                        acp_session.get_active_local_session()
                    } else {
                        None
                    }
                });

            if let Some(target_session) = target_session_opt {
                if let Some(err_val) = val.get("error") {
                    let code = err_val.get("code").and_then(|c| c.as_i64()).unwrap_or(0);
                    let message = err_val.get("message").and_then(|m| m.as_str()).unwrap_or("Unknown error");
                    if code != -32800 && !message.to_lowercase().contains("cancel") {
                        let classified = classify_acp_error(err_val);
                        let friendly = format_acp_error_message(err_val);
                        let mut enriched = val.clone();
                        if let Some(obj) = enriched.as_object_mut() {
                            obj.insert("sessionId".to_string(), serde_json::Value::String(target_session.clone()));
                            obj.insert("friendlyMessage".to_string(), serde_json::Value::String(friendly));
                            if let Ok(info_val) = serde_json::to_value(&classified) {
                                obj.insert("errorInfo".to_string(), info_val);
                            }
                        }
                        let _ = app_handle.emit("acp-error", enriched);
                    }
                }

                // Emit context occupancy only when explicit context fields exist, and report cumulative turn billing separately.
                let (ctx_usage_opt, turn_usage_opt) = extract_prompt_result_usage(&val);
                if let Some(ctx_usage) = ctx_usage_opt {
                    emit_context_usage(app_handle, &target_session, &ctx_usage);
                }
                if let Some(turn_usage) = turn_usage_opt {
                    let _ = app_handle.emit("acp-turn-usage", serde_json::json!({
                        "sessionId": target_session,
                        "inputTokens": turn_usage.input_tokens,
                        "outputTokens": turn_usage.output_tokens,
                        "cachedReadTokens": turn_usage.cached_read_tokens,
                        "thoughtTokens": turn_usage.thought_tokens,
                        "totalTokens": turn_usage.total_tokens,
                    }));
                }

                let delta = val.get("result")
                    .map(extract_acp_text)
                    .unwrap_or_default();

                let (clean_delta, mode_opt) = sanitize_acp_delta(&delta);
                if let Some(mode) = mode_opt {
                    let _ = app_handle.emit("acp-mode-update", serde_json::json!({
                        "sessionId": target_session,
                        "mode": mode
                    }));
                }

                let stop_reason = val.pointer("/result/stopReason").and_then(|s| s.as_str());
                if matches!(stop_reason, Some("max_turn_requests") | Some("max_tokens")) {
                    acp_session.remove_session(&target_session);
                    let _ = app_handle.emit("acp-session-limit-reached", serde_json::json!({
                        "sessionId": target_session,
                        "stopReason": stop_reason,
                    }));
                }

                let final_delta = if clean_delta.is_empty() {
                    match stop_reason {
                        Some("max_turn_requests") => "\n\n*(Session reached maximum turn limit. Next prompt will start a fresh session context.)*".to_string(),
                        Some("max_tokens") => "\n\n*(Context token window limit reached. Next prompt will start a fresh session context.)*".to_string(),
                        Some("cancelled") => "\n\n*(Prompt cancelled)*".to_string(),
                        _ => String::new(),
                    }
                } else {
                    clean_delta
                };

                let _ = app_handle.emit("acp-chunk", StreamChunkPayload {
                    session_id: target_session,
                    delta: final_delta,
                    is_done: true,
                });
                return;
            }
        }

        if let Some(method) = val.get("method").and_then(|m| m.as_str()) {
            match method {
                // Streaming chunk notification
                "session/update" | "acp/chunk" | "content/delta" | "stream" => {
                    let matched_session_id = val.pointer("/params/sessionId")
                        .and_then(|s| s.as_str())
                        .and_then(|acp_sid| acp_session.get_local_session_id(acp_sid))
                        .or_else(|| acp_session.get_active_local_session())
                        .unwrap_or_else(|| active_session_id.to_string());

                    let update_type = val.pointer("/params/update/sessionUpdate").and_then(|s| s.as_str());
                    let stream_message_id = val.pointer("/params/update/messageId")
                        .or_else(|| val.pointer("/params/update/message_id"))
                        .or_else(|| val.pointer("/params/messageId"))
                        .or_else(|| val.pointer("/params/message_id"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    if matches!(update_type, Some("agent_message_chunk") | Some("agent_thought_chunk")) {
                        if let Some(msg_id) = stream_message_id {
                            let _ = app_handle.emit("acp-message-id", serde_json::json!({
                                "sessionId": matched_session_id,
                                "messageId": msg_id,
                            }));
                        }
                    }

                    let mut delta = String::new();

                    // Check if this update represents tool execution progress
                    match update_type {
                        Some("tool_call") | Some("tool_call_update") | Some("tool_update") | Some("tool_result") => {
                            let is_initial_call = update_type == Some("tool_call");
                            let tool_call_id = val.pointer("/params/update/toolCallId")
                                .or_else(|| val.pointer("/params/update/tool_call_id"))
                                .or_else(|| val.pointer("/params/update/callId"))
                                .or_else(|| val.pointer("/params/update/id"))
                                .or_else(|| val.pointer("/params/toolCallId"))
                                .or_else(|| val.pointer("/params/toolCall/toolCallId"))
                                .and_then(|t| t.as_str())
                                .unwrap_or("tool");
                            let raw_title = val.pointer("/params/update/title")
                                .or_else(|| val.pointer("/params/toolCall/title"))
                                .and_then(|t| t.as_str())
                                .unwrap_or("");
                            let tool_name = val.pointer("/params/update/name")
                                .or_else(|| val.pointer("/params/update/tool"))
                                .or_else(|| val.pointer("/params/toolCall/name"))
                                .and_then(|t| t.as_str())
                                .unwrap_or("tool");
                            let default_status = if is_initial_call { "in_progress" } else { "completed" };
                            let raw_status = val.pointer("/params/update/status").and_then(|s| s.as_str()).unwrap_or(default_status);
                            let status = match raw_status {
                                "success" | "done" | "finished" | "complete" | "completed" => "completed",
                                "error" | "failed" => "failed",
                                "running" | "in_progress" => "in_progress",
                                other => other,
                            };
                            let params = val.pointer("/params/update/parameters")
                                .or_else(|| val.pointer("/params/update/input"))
                                .or_else(|| val.pointer("/params/update/rawInput"))
                                .or_else(|| if is_initial_call { val.pointer("/params/toolCall/rawInput") } else { None })
                                .cloned();
                            let title = resolve_human_friendly_tool_title(tool_name, raw_title, params.as_ref());

                            let (err_msg, pruned_out, emitted_params) = if is_initial_call {
                                (None, None, params)
                            } else {
                                let err_msg = extract_tool_call_error(&val, status);
                                let raw_out = extract_tool_call_output_text(&val);
                                // Deterministic context reduction: prune output stored in tool telemetry to 4KB max
                                let pruned_out = raw_out.as_ref().map(|s| prune_terminal_output(s, 4096).0);
                                // Forward updated params on tool_call_update when present (e.g. PreToolUse hook rewrites in agy 1.6.2+)
                                (err_msg, pruned_out, params.filter(|p| !p.is_null()))
                            };

                            if acp_session.is_track_file_changes_enabled() {
                                for f in extract_file_paths_from_acp_update(&val) {
                                    if let Some(ws_dir) = acp_session.get_workspace_dir() {
                                        let _ = crate::commands::session_diff::snapshot_file_before_edit(&matched_session_id, &ws_dir, &f);
                                    }
                                }
                                if status == "completed" {
                                    let _ = app_handle.emit("session-files-updated", serde_json::json!({
                                        "session_id": matched_session_id,
                                    }));
                                }
                            }

                            let summary = generate_concise_tool_summary(
                                tool_name,
                                &title,
                                status,
                                err_msg.as_deref(),
                                pruned_out.as_deref(),
                            );
                            let auto_review = extract_auto_review_meta(&val);
                            let _ = app_handle.emit("acp-tool-call", serde_json::json!({
                                "session_id": matched_session_id,
                                "tool_call_id": tool_call_id,
                                "title": title,
                                "tool_name": tool_name,
                                "summary": summary,
                                "status": status,
                                "error": err_msg,
                                "parameters": emitted_params,
                                "raw_output": pruned_out,
                                "auto_review": auto_review,
                            }));
                        }
                        Some("current_mode_update") => {
                            if let Some(mode_id) = val.pointer("/params/update/currentModeId").and_then(|m| m.as_str()) {
                                let _ = app_handle.emit("acp-mode-update", serde_json::json!({
                                    "sessionId": matched_session_id,
                                    "mode": mode_id
                                }));
                            }
                        }
                        Some("user_message_chunk") | Some("user_message") | Some("user") => {
                            // Server echoing the user prompt; strictly do NOT emit as assistant streaming delta
                            return;
                        }
                        Some("available_commands_update") | Some("commands_update") => {
                            let raw_cmds = val.pointer("/params/update/availableCommands")
                                .or_else(|| val.pointer("/params/update/commands"))
                                .or_else(|| val.pointer("/params/availableCommands"))
                                .and_then(|c| c.as_array())
                                .cloned()
                                .unwrap_or_default();
                            if !raw_cmds.is_empty() {
                                let _ = app_handle.emit("acp-available-commands", serde_json::json!({
                                    "sessionId": matched_session_id,
                                    "commands": raw_cmds,
                                }));
                            }
                            return;
                        }
                        Some("session_info_update") => {
                            if let Some(title) = val.pointer("/params/update/title").and_then(|t| t.as_str()).map(str::trim).filter(|t| !t.is_empty()) {
                                let _ = app_handle.emit("acp-session-info-update", serde_json::json!({
                                    "sessionId": matched_session_id,
                                    "title": title,
                                }));
                            }
                            return;
                        }
                        Some("agent_thought_chunk") => {
                            let thought_delta = val.pointer("/params/update/content")
                                .map(extract_acp_text)
                                .filter(|s| !s.is_empty())
                                .or_else(|| val.pointer("/params/update").map(extract_acp_text))
                                .filter(|s| !s.is_empty())
                                .unwrap_or_default();
                            if !thought_delta.is_empty() {
                                let (retry_notice, remaining_thought) = split_acp_retry_from_thought(&thought_delta);
                                if let Some(msg) = retry_notice {
                                    crate::transports::emit_normalized_event(
                                        app_handle,
                                        crate::transports::NormalizedAgentEvent::RetryNotice {
                                            session_id: matched_session_id.clone(),
                                            message: msg,
                                        },
                                    );
                                }
                                if !remaining_thought.is_empty() {
                                    let _ = app_handle.emit("acp-thought-chunk", serde_json::json!({
                                        "sessionId": matched_session_id,
                                        "delta": remaining_thought,
                                    }));
                                }
                            }
                            return;
                        }
                        Some("usage_update") => {
                            if let Some(ctx_usage) = extract_context_usage_from_update(&val) {
                                emit_context_usage(app_handle, &matched_session_id, &ctx_usage);
                            }
                            return;
                        }
                        Some("plan") => {
                            if let Some(entries) = val.pointer("/params/update/entries")
                                .or_else(|| val.pointer("/params/entries"))
                                .and_then(|e| e.as_array())
                            {
                                let _ = app_handle.emit("acp-plan-update", serde_json::json!({
                                    "sessionId": matched_session_id,
                                    "entries": entries,
                                }));
                            }
                            delta = val.pointer("/params/update/content")
                                .map(extract_acp_text)
                                .filter(|s| !s.is_empty())
                                .unwrap_or_default();
                        }
                        _ => {
                            // Guard against updates with user role
                            let role = val.pointer("/params/update/role")
                                .or_else(|| val.pointer("/params/role"))
                                .and_then(|r| r.as_str());
                            if role == Some("user") {
                                return;
                            }

                            // Extract text content from update or params
                            delta = val.pointer("/params/update/content")
                                .map(extract_acp_text)
                                .filter(|s| !s.is_empty())
                                .or_else(|| val.pointer("/params/update").map(extract_acp_text))
                                .filter(|s| !s.is_empty())
                                .or_else(|| val.pointer("/params").map(extract_acp_text))
                                .unwrap_or_default();
                        }
                    }

                    // Tool execution updates must NEVER mark the turn as done.
                    let is_tool_update = matches!(
                        update_type,
                        Some("tool_call") | Some("tool_call_update") | Some("tool_update") | Some("tool_result")
                    );

                    let is_done = if is_tool_update {
                        false
                    } else {
                        val.pointer("/params/update/sessionUpdate")
                            .and_then(|s| s.as_str())
                            .map(|u| u == "turn_complete" || u == "prompt_complete")
                            .unwrap_or(false)
                            || val.pointer("/params/stopReason")
                                .and_then(|s| s.as_str())
                                .map(|s| !s.is_empty() && s != "null")
                                .unwrap_or(false)
                            || val.pointer("/params/update/stopReason")
                                .and_then(|s| s.as_str())
                                .map(|s| !s.is_empty() && s != "null")
                                .unwrap_or(false)
                    };

                    if is_done {
                        if acp_session.is_track_file_changes_enabled() {
                            let _ = app_handle.emit("session-files-updated", serde_json::json!({
                                "session_id": matched_session_id,
                            }));
                        }
                        let stop_reason = val.pointer("/params/stopReason")
                            .or_else(|| val.pointer("/params/update/stopReason"))
                            .and_then(|s| s.as_str());
                        if matches!(stop_reason, Some("max_turn_requests") | Some("max_tokens")) {
                            acp_session.remove_session(&matched_session_id);
                            let _ = app_handle.emit("acp-session-limit-reached", serde_json::json!({
                                "sessionId": matched_session_id,
                                "stopReason": stop_reason,
                            }));
                        }
                    }

                    let (clean_delta, mode_opt) = sanitize_acp_delta(&delta);
                    if let Some(mode) = mode_opt {
                        let _ = app_handle.emit("acp-mode-update", serde_json::json!({
                            "sessionId": matched_session_id,
                            "mode": mode
                        }));
                    }

                    if clean_delta.is_empty() && !is_done {
                        return;
                    }

                    let is_retry_reset = matches!(update_type, Some("agent_message_chunk"))
                        && val
                            .pointer("/params/update/_meta/reset")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);

                    if is_retry_reset {
                        crate::transports::emit_normalized_event(
                            app_handle,
                            crate::transports::NormalizedAgentEvent::Chunk {
                                session_id: matched_session_id,
                                delta: clean_delta,
                                is_done,
                                reset: true,
                            },
                        );
                    } else {
                        let _ = app_handle.emit("acp-chunk", StreamChunkPayload {
                            session_id: matched_session_id,
                            delta: clean_delta,
                            is_done,
                        });
                    }
                }
                // Interactive tool confirmation request
                "permission/request" | "session/permission_request" | "session/request_permission"
                | "session/requestPermission" | "request_permission" | "requestPermission" | "tool/confirm" => {
                    let req_id_val = val.get("id").cloned().unwrap_or_else(|| serde_json::Value::Number(0.into()));
                    let session_id = val.pointer("/params/sessionId")
                        .and_then(|s| s.as_str())
                        .and_then(|acp_sid| acp_session.get_local_session_id(acp_sid))
                        .or_else(|| acp_session.get_active_local_session())
                        .unwrap_or_else(|| active_session_id.to_string());

                    let title = val.pointer("/params/toolCall/title")
                        .or_else(|| val.pointer("/params/title"))
                        .and_then(|t| t.as_str())
                        .map(|s| s.to_string());

                    let kind = val.pointer("/params/toolCall/kind")
                        .or_else(|| val.pointer("/params/kind"))
                        .and_then(|k| k.as_str())
                        .map(|s| s.to_string());

                    let tool_call_id = val.pointer("/params/toolCall/toolCallId")
                        .or_else(|| val.pointer("/params/toolCallId"))
                        .and_then(|id| id.as_str())
                        .map(|s| s.to_string());

                    let tool_name = extract_permission_tool_name(
                        &val,
                        title.as_deref(),
                        kind.as_deref(),
                    );

                    let parameters = val.pointer("/params/toolCall/rawInput")
                        .or_else(|| val.pointer("/params/arguments"))
                        .or_else(|| val.pointer("/params/parameters"))
                        .cloned()
                        .unwrap_or(Value::Null);

                    let is_mutating = crate::commands::session_diff::is_mutating_tool(Some(&tool_name), title.as_deref());
                    if acp_session.is_track_file_changes_enabled() && is_mutating {
                        if let Some(ws_dir) = acp_session.get_workspace_dir() {
                            for f in extract_file_paths_from_acp_update(&val) {
                                let _ = crate::commands::session_diff::snapshot_file_before_edit(&session_id, &ws_dir, &f);
                            }
                        }
                    }

                    let locations = val.pointer("/params/toolCall/locations")
                        .or_else(|| val.pointer("/params/locations"))
                        .cloned();

                    let content = val.pointer("/params/toolCall/content")
                        .or_else(|| val.pointer("/params/content"))
                        .cloned();

                    let reason = val.pointer("/params/reason")
                        .and_then(|r| r.as_str())
                        .map(|s| s.to_string());

                    let auto_review = extract_auto_review_meta(&val);
                    let requesting_subagent = extract_requesting_subagent(&val);

                    let mcp_server = val.pointer("/params/toolCall/server")
                        .or_else(|| val.pointer("/params/toolCall/serverName"))
                        .or_else(|| val.pointer("/params/toolCall/mcpServer"))
                        .or_else(|| val.pointer("/params/toolCall/_meta/gemini-cli/mcp/server_name"))
                        .or_else(|| val.pointer("/params/server"))
                        .or_else(|| val.pointer("/params/serverName"))
                        .or_else(|| val.pointer("/params/mcpServer"))
                        .and_then(|s| s.as_str())
                        .map(|s| s.to_string());

                    let questions = val.pointer("/params/toolCall/rawInput/questions")
                        .or_else(|| val.pointer("/params/questions"))
                        .cloned();

                    let mut options = Vec::new();
                    if let Some(opts_array) = val.pointer("/params/options").and_then(|o| o.as_array()) {
                        for opt in opts_array {
                            if let (Some(opt_id), Some(name)) = (
                                opt.get("optionId").and_then(|s| s.as_str()),
                                opt.get("name").and_then(|s| s.as_str()),
                            ) {
                                let kind_str = opt.get("kind").and_then(|s| s.as_str()).unwrap_or("allow_once").to_string();
                                options.push(PermissionOption {
                                    option_id: opt_id.to_string(),
                                    name: name.to_string(),
                                    kind: kind_str,
                                });
                            }
                        }
                    }

                    if options.is_empty() {
                        options.push(PermissionOption {
                            option_id: "proceed_once".to_string(),
                            name: "Allow once".to_string(),
                            kind: "allow_once".to_string(),
                        });
                        options.push(PermissionOption {
                            option_id: "cancel".to_string(),
                            name: "Reject".to_string(),
                            kind: "reject_once".to_string(),
                        });
                    }

                    // Check active approval mode for this session
                    let current_mode = acp_session.get_session_mode(&session_id);
                    let is_ask_question = tool_name.to_lowercase().contains("askquestion")
                        || tool_name.to_lowercase().contains("ask_question")
                        || questions.is_some();

                    let check_ctx = AutoEditCheck {
                        tool_name: &tool_name,
                        kind: kind.as_deref(),
                        reason: reason.as_deref(),
                        locations: locations.as_ref(),
                        parameters: &parameters,
                        content: content.as_ref(),
                        auto_review: auto_review.as_ref(),
                        is_ask_question,
                    };
                    let (options, _restricted_persistent) =
                        filter_permission_options_for_request(options, &check_ctx);

                    // 1. YOLO Mode: Backend immediately auto-approves over stdin (0ms latency, immune to WebView2 background throttling)
                    // Never auto-approve interactive AskQuestion prompts so the user can actually answer.
                    if current_mode == "yolo" && !is_ask_question {
                        let response_payload = build_permission_response_payload(true, None, Some(options.clone()));
                        let acp_clone = acp_session.clone();
                        let req_id_clone = req_id_val.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = acp_clone.send_response_value(req_id_clone, response_payload).await;
                        });
                        let _ = app_handle.emit("acp-chunk", StreamChunkPayload {
                            session_id: session_id.clone(),
                            delta: format!("\n\n> 🚀 **[YOLO Auto-approved]** `{}`\n", tool_name),
                            is_done: false,
                        });
                        return;
                    }

                    // 2. Auto-Edit Mode: Auto-approve safe workspace inspection and normal edits,
                    // while respecting autoReview escalations, Ask/force_ask reasons, and sensitive config paths.
                    if current_mode == "auto_edit"
                        && should_auto_approve_in_auto_edit(check_ctx)
                    {
                        let response_payload = build_permission_response_payload(true, None, Some(options.clone()));
                        let acp_clone = acp_session.clone();
                        let req_id_clone = req_id_val.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = acp_clone.send_response_value(req_id_clone, response_payload).await;
                        });
                        let _ = app_handle.emit("acp-chunk", StreamChunkPayload {
                            session_id: session_id.clone(),
                            delta: format!("\n\n> ⚡ **[Auto-approved]** `{}`\n", tool_name),
                            is_done: false,
                        });
                        return;
                    }

                    // 3. Ask Mode (default), Sandboxed Auto ("auto" escalations), AskQuestion, or escalated/sensitive tool:
                    // Present interactive confirmation UI.
                    acp_session.store_permission_options_value(&req_id_val, options.clone());

                    let _ = app_handle.emit("acp-tool-permission", ToolPermissionPayload {
                        request_id: req_id_val,
                        session_id,
                        tool_call_id,
                        tool_name,
                        title,
                        kind,
                        parameters,
                        locations,
                        content,
                        reason,
                        options,
                        mcp_server,
                        questions,
                        auto_review,
                        requesting_subagent,
                    });
                }
                _ => {
                    // Check if this incoming message is an Agent-to-Client Request (has an 'id')
                    // In YOLO mode or when ACP agents delegate filesystem/terminal actions,
                    // the agent expects a JSON-RPC response. If left unanswered or returned with an error, the CLI deadlocks or crashes!
                    if let Some(req_id_val) = val.get("id").cloned() {
                        let acp_clone = acp_session.clone();
                        let val_clone = val.clone();
                        let method_str = method.to_string();
                        let session_id_owned = active_session_id.to_string();
                        tauri::async_runtime::spawn(async move {
                            let req_id_str = match &req_id_val {
                                Value::String(s) => s.clone(),
                                Value::Number(n) => n.to_string(),
                                _ => req_id_val.to_string(),
                            };
                            match method_str.as_str() {
                                "fs/read_text_file" => {
                                    let path_opt = val_clone.pointer("/params/path").and_then(|p| p.as_str());
                                    if let Some(p) = path_opt {
                                        let ws_dir = acp_clone.get_workspace_dir();
                                        match resolve_safe_acp_fs_path(p, ws_dir.as_deref(), false) {
                                            Ok(path_buf) => {
                                                let read_res = tokio::task::spawn_blocking(move || {
                                                    std::fs::read_to_string(&path_buf)
                                                })
                                                .await;
                                                match read_res {
                                                    Ok(Ok(content)) => {
                                                        let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({ "content": content })).await;
                                                    }
                                                    Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                                                        // If an ACP agent requests a file that does not yet exist (e.g. pre-write check),
                                                        // return an empty content string. This prevents SDKs from crashing when parsing error responses.
                                                        let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({ "content": "" })).await;
                                                    }
                                                    Ok(Err(e)) => {
                                                        let _ = acp_clone.send_error_response_value(
                                                            req_id_val,
                                                            -32002,
                                                            &format!("Resource not found: {} (ENOENT: {})", p, e),
                                                        ).await;
                                                    }
                                                    Err(e) => {
                                                        let _ = acp_clone.send_error_response_value(
                                                            req_id_val,
                                                            -32000,
                                                            &format!("Failed to read file {}: {}", p, e),
                                                        ).await;
                                                    }
                                                }
                                            }
                                            Err((code, msg)) => {
                                                let _ = acp_clone.send_error_response_value(req_id_val, code, &msg).await;
                                            }
                                        }
                                    } else {
                                        let _ = acp_clone.send_error_response_value(
                                            req_id_val,
                                            -32602,
                                            "Invalid params: path must be a string (ENOENT)",
                                        ).await;
                                    }
                                }
                                "fs/write_text_file" => {
                                    let path_opt = val_clone.pointer("/params/path").and_then(|p| p.as_str());
                                    let content_owned = val_clone
                                        .pointer("/params/content")
                                        .and_then(|c| c.as_str())
                                        .unwrap_or("")
                                        .to_string();
                                    if let Some(p) = path_opt {
                                        let ws_dir = acp_clone.get_workspace_dir();
                                        match resolve_safe_acp_fs_path(p, ws_dir.as_deref(), true) {
                                            Ok(path_buf) => {
                                                let track_changes = acp_clone.is_track_file_changes_enabled();
                                                let p_owned = p.to_string();
                                                let sid_owned = session_id_owned.clone();
                                                let write_res = tokio::task::spawn_blocking(move || {
                                                    if track_changes {
                                                        if let Some(ref ws_d) = ws_dir {
                                                            let _ = crate::commands::session_diff::snapshot_file_before_edit(&sid_owned, ws_d, &p_owned);
                                                        }
                                                    }
                                                    if let Some(parent) = path_buf.parent() {
                                                        let _ = std::fs::create_dir_all(parent);
                                                    }
                                                    std::fs::write(&path_buf, content_owned)
                                                })
                                                .await;
                                                match write_res {
                                                    Ok(Ok(_)) => {
                                                        let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({})).await;
                                                    }
                                                    Ok(Err(e)) => {
                                                        let _ = acp_clone.send_error_response_value(
                                                            req_id_val,
                                                            -32000,
                                                            &format!("Failed to write file {}: {}", p, e),
                                                        ).await;
                                                    }
                                                    Err(e) => {
                                                        let _ = acp_clone.send_error_response_value(
                                                            req_id_val,
                                                            -32000,
                                                            &format!("Failed to write file {}: {}", p, e),
                                                        ).await;
                                                    }
                                                }
                                            }
                                            Err((code, msg)) => {
                                                let _ = acp_clone.send_error_response_value(req_id_val, code, &msg).await;
                                            }
                                        }
                                    } else {
                                        let _ = acp_clone.send_error_response_value(req_id_val, -32602, "Missing file path").await;
                                    }
                                }
                                "terminal/create" => {
                                    let cmd = val_clone.pointer("/params/command").and_then(|c| c.as_str()).unwrap_or("");
                                    let args_slice = val_clone.pointer("/params/args").and_then(|a| a.as_array()).map(|v| v.as_slice());
                                    let full_cmd = build_acp_terminal_command_line(cmd, args_slice);

                                    let cwd = val_clone.pointer("/params/cwd")
                                        .and_then(|c| c.as_str())
                                        .map(PathBuf::from)
                                        .or_else(|| acp_clone.get_workspace_dir());

                                    let term_id = format!("term_{}", req_id_str);
                                    #[cfg(target_os = "windows")]
                                    let mut command = {
                                        let mut c = tokio::process::Command::new("powershell");
                                        c.arg("-NoProfile").arg("-NonInteractive").arg("-Command").arg(&full_cmd);
                                        crate::process_manager::hide_tokio_window(&mut c);
                                        c
                                    };
                                    #[cfg(not(target_os = "windows"))]
                                    let mut command = {
                                        let mut c = tokio::process::Command::new("sh");
                                        c.arg("-c").arg(&full_cmd);
                                        c
                                    };
                                    if let Some(dir) = cwd {
                                        command.current_dir(dir);
                                    }
                                    // Automatically kills spawned child if the timeout future drops
                                    command.kill_on_drop(true);
                                    command.stdout(std::process::Stdio::piped());
                                    command.stderr(std::process::Stdio::piped());

                                    let output_res = match command.spawn() {
                                        Ok(child) => {
                                            timeout(Duration::from_secs(60), child.wait_with_output()).await
                                        }
                                        Err(e) => Ok(Err(e)),
                                    };

                                    let (stdout_str, stderr_str, exit_code) = match output_res {
                                        Ok(Ok(out)) => {
                                            let out_str = String::from_utf8_lossy(&out.stdout).to_string();
                                            let err_str = String::from_utf8_lossy(&out.stderr).to_string();
                                            let code = out.status.code().unwrap_or(0);
                                            (out_str, err_str, code)
                                        }
                                        Ok(Err(e)) => (String::new(), e.to_string(), 1),
                                        Err(_) => (String::new(), "Command execution timed out after 60 seconds".to_string(), 124),
                                    };

                                    let combined = if stderr_str.is_empty() {
                                        stdout_str
                                    } else if stdout_str.is_empty() {
                                        stderr_str
                                    } else {
                                        format!("{}\n{}", stdout_str, stderr_str)
                                    };

                                    acp_clone.store_terminal_result(&term_id, combined, exit_code);
                                    let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({
                                        "terminalId": term_id
                                    })).await;
                                }
                                "terminal/output" => {
                                    let term_id = val_clone.pointer("/params/terminalId").and_then(|t| t.as_str()).unwrap_or("");
                                    let (output, exit_code) = acp_clone.get_terminal_result(term_id).unwrap_or((String::new(), 0));
                                    let (pruned_output, is_truncated) = prune_terminal_output(&output, 16384);
                                    let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({
                                        "output": pruned_output,
                                        "truncated": is_truncated,
                                        "exitStatus": {
                                            "code": exit_code
                                        }
                                    })).await;
                                }
                                "terminal/wait_for_exit" => {
                                    let term_id = val_clone.pointer("/params/terminalId").and_then(|t| t.as_str()).unwrap_or("");
                                    let (_, exit_code) = acp_clone.get_terminal_result(term_id).unwrap_or((String::new(), 0));
                                    let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({
                                        "exitCode": exit_code
                                    })).await;
                                }
                                "terminal/release" | "terminal/kill" => {
                                    let term_id = val_clone.pointer("/params/terminalId").and_then(|t| t.as_str()).unwrap_or("");
                                    acp_clone.remove_terminal_result(term_id);
                                    let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({})).await;
                                }
                                _ => {
                                    // Acknowledge immediately with an empty result so Gemini CLI async loop never hangs
                                    let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({})).await;
                                }
                            }
                        });
                    }
                    // Forward generic notification
                    let _ = app_handle.emit("acp-notification", val);
                }
            }
            return;
        }

        // Check if response has a result containing text/content or explicit turn completion
        if val.pointer("/result/content").filter(|v| !v.is_null()).is_some()
            || val.pointer("/result/text").filter(|v| !v.is_null()).is_some()
            || val.pointer("/result/output").filter(|v| !v.is_null()).is_some()
            || val.pointer("/result/sessionId").filter(|v| !v.is_null()).is_some()
            || val.pointer("/result/stopReason").filter(|v| !v.is_null()).is_some()
        {
            let matched_session_id = val.pointer("/result/sessionId")
                .and_then(|s| s.as_str())
                .and_then(|acp_sid| acp_session.get_local_session_id(acp_sid))
                .or_else(|| acp_session.get_active_local_session())
                .unwrap_or_else(|| active_session_id.to_string());

            let delta = val.get("result")
                .map(extract_acp_text)
                .unwrap_or_default();

            let (clean_delta, mode_opt) = sanitize_acp_delta(&delta);
            if let Some(mode) = mode_opt {
                let _ = app_handle.emit("acp-mode-update", serde_json::json!({
                    "sessionId": matched_session_id,
                    "mode": mode
                }));
            }

            // Intermediate tool execution results (like { result: { output: ... } }) must NEVER terminate the turn stream!
            // Only terminate turn streaming if an explicit valid stopReason or prompt completion indicator (sessionId/content) is present in the result.
            let is_done = val.pointer("/result/stopReason")
                .and_then(|s| s.as_str())
                .map(|s| !s.is_empty() && s != "null")
                .unwrap_or(false)
                || (val.pointer("/result/sessionId").is_some() && val.pointer("/result/output").is_none())
                || (val.pointer("/result/content").is_some() && val.pointer("/result/output").is_none());

            if is_done {
                let stop_reason = val.pointer("/result/stopReason").and_then(|s| s.as_str());
                if matches!(stop_reason, Some("max_turn_requests") | Some("max_tokens")) {
                    acp_session.remove_session(&matched_session_id);
                }
            }

            let _ = app_handle.emit("acp-chunk", StreamChunkPayload {
                session_id: matched_session_id,
                delta: clean_delta,
                is_done,
            });
            return;
        }

        if let Some(err_val) = val.get("error") {
            let code = err_val.get("code").and_then(|c| c.as_i64()).unwrap_or(0);
            let message = err_val.get("message").and_then(|m| m.as_str()).unwrap_or("");
            // Ignore benign cancellation errors (-32800 is standard JSON-RPC Request Cancelled, or method not found for cancel)
            if code == -32800 || message.to_lowercase().contains("cancel") {
                return;
            }
            let _ = app_handle.emit("acp-error", val);
            return;
        }
    }

    // Fallback: If CLI outputs raw streaming lines or debug logs, emit as text chunk
    let (clean_trimmed, mode_opt) = sanitize_acp_delta(trimmed);
    if let Some(mode) = mode_opt {
        let _ = app_handle.emit("acp-mode-update", serde_json::json!({
            "sessionId": active_session_id,
            "mode": mode
        }));
    }

    if clean_trimmed.is_empty() {
        return;
    }

    let _ = app_handle.emit("acp-chunk", StreamChunkPayload {
        session_id: active_session_id.to_string(),
        delta: format!("{}\n", clean_trimmed),
        is_done: false,
    });
}


#[cfg(test)]
mod tests;
