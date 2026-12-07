use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::{oneshot, Mutex};
use tokio::time::{timeout, Duration};
use std::io::Write;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub params: Value,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Option<u64>,
    pub result: Option<Value>,
    pub error: Option<JsonRpcError>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamChunkPayload {
    pub session_id: String,
    pub delta: String,
    pub is_done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolPermissionPayload {
    pub request_id: Value,
    pub session_id: String,
    pub tool_call_id: Option<String>,
    pub tool_name: String,
    pub title: Option<String>,
    pub kind: Option<String>,
    pub parameters: Value,
    pub locations: Option<Value>,
    pub content: Option<Value>,
    pub reason: Option<String>,
    pub options: Vec<PermissionOption>,
    pub mcp_server: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_review: Option<Value>,
}

/// Capabilities advertised by an ACP agent during `initialize`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilitiesState {
    pub supports_resume: bool,
    pub supports_close: bool,
    pub supports_fork: bool,
    pub supports_image: bool,
    pub supports_audio: bool,
    pub supports_embedded_context: bool,
    pub supports_additional_dirs: bool,
    pub supports_system_prompt_append: bool,
    pub supports_auto_review: bool,
}

/// Extracts typed capability flags from an ACP `initialize` result payload.
pub fn parse_agent_capabilities(init_result: &Value) -> AgentCapabilitiesState {
    let caps = init_result
        .get("agentCapabilities")
        .or_else(|| init_result.get("agent_capabilities"))
        .unwrap_or(init_result);

    let session_caps = caps
        .get("sessionCapabilities")
        .or_else(|| caps.get("session_capabilities"));

    let supports_resume = session_caps
        .and_then(|s| s.get("resume"))
        .map(|v| !v.is_null() && v.as_bool() != Some(false))
        .unwrap_or(false);

    let supports_close = session_caps
        .and_then(|s| s.get("close"))
        .map(|v| !v.is_null() && v.as_bool() != Some(false))
        .unwrap_or(false);

    let supports_fork = session_caps
        .and_then(|s| s.get("fork"))
        .map(|v| !v.is_null() && v.as_bool() != Some(false))
        .unwrap_or(false);

    let prompt_caps = caps
        .get("promptCapabilities")
        .or_else(|| caps.get("prompt_capabilities"));

    let supports_image = prompt_caps
        .and_then(|p| p.get("image"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let supports_audio = prompt_caps
        .and_then(|p| p.get("audio"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let supports_embedded_context = prompt_caps
        .and_then(|p| p.get("embeddedContext").or_else(|| p.get("embedded_context")))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let supports_additional_dirs = session_caps
        .and_then(|s| s.get("additionalDirectories").or_else(|| s.get("additional_directories")))
        .map(|v| !v.is_null() && v.as_bool() != Some(false))
        .unwrap_or(false);

    let supports_system_prompt_append = caps
        .pointer("/_meta/antigravity/systemPrompt/append")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let supports_auto_review = caps
        .pointer("/_meta/antigravity/autoReview")
        .map(|v| !v.is_null() && v.as_bool() != Some(false))
        .unwrap_or(false);

    AgentCapabilitiesState {
        supports_resume,
        supports_close,
        supports_fork,
        supports_image,
        supports_audio,
        supports_embedded_context,
        supports_additional_dirs,
        supports_system_prompt_append,
        supports_auto_review,
    }
}

pub struct AcpSession {
    next_id: AtomicU64,
    stdin_writer: Arc<Mutex<Option<Box<dyn Write + Send>>>>,
    pending_requests: Arc<StdMutex<HashMap<u64, oneshot::Sender<Result<Value, JsonRpcError>>>>>,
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
            stdin_writer: Arc::new(Mutex::new(None)),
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
        let mut guard = self.stdin_writer.lock().await;
        *guard = Some(writer);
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

        let mut guard = self.stdin_writer.lock().await;
        if let Some(writer) = guard.as_mut() {
            writer.write_all(json_line.as_bytes()).map_err(|e| e.to_string())?;
            writer.flush().map_err(|e| e.to_string())?;
            Ok(id)
        } else {
            Err("CLI stdin is not connected".to_string())
        }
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

        let mut guard = self.stdin_writer.lock().await;
        if let Some(writer) = guard.as_mut() {
            writer.write_all(json_line.as_bytes()).map_err(|e| e.to_string())?;
            writer.flush().map_err(|e| e.to_string())?;
            Ok(id)
        } else {
            self.take_prompt_session(id);
            Err("CLI stdin is not connected".to_string())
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

        {
            let mut guard = self.stdin_writer.lock().await;
            if let Some(writer) = guard.as_mut() {
                writer.write_all(json_line.as_bytes()).map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
            } else {
                if let Ok(mut pguard) = self.pending_requests.lock() {
                    pguard.remove(&id);
                }
                return Err("CLI stdin is not connected".to_string());
            }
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

        let mut guard = self.stdin_writer.lock().await;
        if let Some(writer) = guard.as_mut() {
            writer.write_all(json_line.as_bytes()).map_err(|e| e.to_string())?;
            writer.flush().map_err(|e| e.to_string())?;
            Ok(())
        } else {
            Err("CLI stdin is not connected".to_string())
        }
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

        let mut guard = self.stdin_writer.lock().await;
        if let Some(writer) = guard.as_mut() {
            writer.write_all(json_line.as_bytes()).map_err(|e| e.to_string())?;
            writer.flush().map_err(|e| e.to_string())?;
            Ok(())
        } else {
            Err("CLI stdin is not connected".to_string())
        }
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

        let mut guard = self.stdin_writer.lock().await;
        if let Some(writer) = guard.as_mut() {
            writer.write_all(json_line.as_bytes()).map_err(|e| e.to_string())?;
            writer.flush().map_err(|e| e.to_string())?;
            Ok(())
        } else {
            Err("CLI stdin is not connected".to_string())
        }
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

/// Evaluates whether an ACP permission request can safely be auto-approved in `auto_edit` mode.
/// Respects upstream `autoReview` escalations, explicit `Ask` / `force_ask` reasons, and sensitive config paths.
pub fn should_auto_approve_in_auto_edit(
    tool_name: &str,
    kind: Option<&str>,
    reason: Option<&str>,
    locations: Option<&Value>,
    parameters: &Value,
    content: Option<&Value>,
    auto_review: Option<&Value>,
    is_ask_question: bool,
) -> bool {
    if is_ask_question {
        return false;
    }
    if auto_review_requires_escalation(auto_review) {
        return false;
    }
    if reason_signals_escalation(reason) {
        return false;
    }
    if extract_permission_target_paths(locations, parameters, content)
        .iter()
        .any(|p| is_sensitive_workspace_or_config_path(p))
    {
        return false;
    }

    let name_lower = tool_name.to_lowercase();
    matches!(kind, Some("edit") | Some("read") | Some("search") | Some("think") | Some("fetch"))
        || [
            "read", "write", "edit", "replace", "patch", "create", "list", "search", "grep",
            "view", "glob", "find",
        ]
        .iter()
        .any(|kw| name_lower.contains(kw))
}

/// Validates and resolves an ACP `fs/read_text_file` or `fs/write_text_file` path,
/// rejecting remote UNC/device paths and sensitive internal VCS/CLI-config writes.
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

    let path_buf = if Path::new(&normalized).is_relative() {
        if let Some(ws_dir) = workspace_dir {
            ws_dir.join(&normalized)
        } else {
            PathBuf::from(&normalized)
        }
    } else {
        PathBuf::from(&normalized)
    };

    let norm_lower = path_buf.to_string_lossy().replace('\\', "/").to_lowercase();
    let segs: Vec<&str> = norm_lower.split('/').filter(|s| !s.is_empty()).collect();

    if for_write {
        let touches_git_internal = segs
            .windows(2)
            .any(|w| w[0] == ".git" && !w[1].is_empty())
            || segs.last() == Some(&".git");
        let touches_home_config = segs.windows(2).any(|w| {
            w[0] == ".gemini" && matches!(w[1], "config" | "antigravity-cli" | "settings.json")
        }) || segs.iter().any(|s| matches!(*s, ".ssh" | ".aws" | ".gnupg"));
        let touches_hooks = segs.last() == Some(&"hooks.json");

        if touches_git_internal || touches_home_config || touches_hooks {
            return Err((
                -32000,
                format!("Refused direct fs/write_text_file to protected path: {}", trimmed),
            ));
        }
    } else if segs.iter().any(|s| matches!(*s, ".ssh" | ".aws" | ".gnupg")) {
        return Err((
            -32000,
            format!("Refused direct fs/read_text_file from protected credential directory: {}", trimmed),
        ));
    }

    Ok(path_buf)
}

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

/// Structured error classification surfaced to the UI for quota, prepaid balance, 403 appeals, and token limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpErrorClassification {
    pub category: String,
    pub headline: String,
    pub details: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_label: Option<String>,
    pub can_select_another_model: bool,
}

fn extract_safe_https_url(text: &str, err_val: Option<&Value>) -> Option<String> {
    if let Some(val) = err_val {
        for ptr in [
            "/data/appealUrl",
            "/data/appeal_url",
            "/data/learnMoreUrl",
            "/data/learn_more_url",
            "/data/docsUrl",
            "/data/url",
        ] {
            if let Some(u) = val.pointer(ptr).and_then(|v| v.as_str()).map(str::trim) {
                if u.starts_with("https://") && u.len() > "https://".len() {
                    return Some(u.to_string());
                }
            }
        }
    }
    for token in text.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| matches!(c, '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | ',' | '.' | ';'));
        if cleaned.starts_with("https://") && cleaned.len() > "https://".len() {
            return Some(cleaned.to_string());
        }
    }
    None
}

/// Classifies an ACP JSON-RPC error payload into structured category, headline, action link, and model-switch hint.
pub fn classify_acp_error(err_val: &Value) -> AcpErrorClassification {
    let raw_msg = err_val
        .get("message")
        .or_else(|| err_val.pointer("/data/message"))
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown ACP error")
        .trim();
    let details = err_val
        .pointer("/data/details")
        .or_else(|| err_val.get("data"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();

    let combined = if !details.is_empty() && details != raw_msg {
        format!("{} ({})", raw_msg, details)
    } else {
        raw_msg.to_string()
    };

    let lower = combined.to_lowercase();
    let action_url = extract_safe_https_url(&combined, Some(err_val));

    if lower.contains("407") || lower.contains("proxy authentication") || lower.contains("proxy_auth") {
        AcpErrorClassification {
            category: "proxy_auth".to_string(),
            headline: "Corporate proxy authentication required (HTTP 407)".to_string(),
            details: format!(
                "{}. Configure HTTPS_PROXY credentials or corporate proxy trust.",
                combined
            ),
            action_url,
            action_label: None,
            can_select_another_model: false,
        }
    } else if lower.contains("unauthenticated") || lower.contains("401") || lower.contains("invalid api key") {
        AcpErrorClassification {
            category: "auth_required".to_string(),
            headline: "Authentication required".to_string(),
            details: format!(
                "{}. Sign in via CLI Setup or configure your API key.",
                combined
            ),
            action_url,
            action_label: None,
            can_select_another_model: false,
        }
    } else if lower.contains("403")
        || lower.contains("forbidden")
        || lower.contains("suspended")
        || lower.contains("terms of service")
    {
        AcpErrorClassification {
            category: "forbidden_tos".to_string(),
            headline: "Access forbidden or account suspended (HTTP 403)".to_string(),
            details: format!(
                "{}. Verify your account standing, license, or permissions.",
                combined
            ),
            action_label: action_url.as_ref().map(|_| "Open Appeal / Account Link".to_string()),
            action_url,
            can_select_another_model: false,
        }
    } else if lower.contains("prepaid")
        && (lower.contains("empty")
            || lower.contains("insufficient")
            || lower.contains("exhausted")
            || lower.contains("wallet")
            || lower.contains("balance")
            || lower.contains("credit")
            || lower.contains("402"))
    {
        AcpErrorClassification {
            category: "prepaid_empty".to_string(),
            headline: "Organization prepaid AI credits are empty".to_string(),
            details: combined,
            action_label: action_url.as_ref().map(|_| "Learn more".to_string()),
            action_url,
            can_select_another_model: true,
        }
    } else if lower.contains("5-hour")
        || lower.contains("5 hour")
        || lower.contains("5h ")
        || lower.contains("rolling usage")
        || lower.contains("usage limit")
    {
        AcpErrorClassification {
            category: "rolling_quota".to_string(),
            headline: "5-hour usage limit reached".to_string(),
            details: combined,
            action_url,
            action_label: None,
            can_select_another_model: true,
        }
    } else if (lower.contains("reasoning") && lower.contains("output"))
        || (lower.contains("thinking") && lower.contains("output token"))
        || lower.contains("max_output_tokens")
    {
        AcpErrorClassification {
            category: "reasoning_output_limit".to_string(),
            headline: "Reasoning and output token limit reached".to_string(),
            details: format!(
                "{}. Combined internal reasoning and response tokens hit the model output cap; reduce Reasoning Effort or split the prompt.",
                combined
            ),
            action_url,
            action_label: None,
            can_select_another_model: true,
        }
    } else if lower.contains("prepaid") || lower.contains("402") || lower.contains("quota") || lower.contains("billing") {
        AcpErrorClassification {
            category: "quota".to_string(),
            headline: "Quota or billing limit reached".to_string(),
            details: format!(
                "{}. Check your account balance or switch models.",
                combined
            ),
            action_label: action_url.as_ref().map(|_| "Learn more".to_string()),
            action_url,
            can_select_another_model: true,
        }
    } else {
        AcpErrorClassification {
            category: "generic".to_string(),
            headline: combined,
            details: String::new(),
            action_url,
            action_label: None,
            can_select_another_model: false,
        }
    }
}

/// Extracts a concise human-readable error message from a JSON-RPC `error` payload,
/// translating common Antigravity / Gemini auth, billing, and quota codes into guidance.
pub fn format_acp_error_message(err_val: &Value) -> String {
    let classified = classify_acp_error(err_val);
    if classified.category == "generic" || classified.details.is_empty() {
        classified.headline
    } else if classified.details.contains(&classified.headline) {
        classified.details
    } else {
        format!("{}: {}", classified.headline, classified.details)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsageUpdate {
    pub used_tokens: u64,
    pub context_window: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnUsageSummary {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_read_tokens: u64,
    pub thought_tokens: u64,
    pub total_tokens: u64,
}

/// Extracts current context window occupancy (`used`, `size`) from a JSON usage object.
/// Strictly avoids cumulative turn billing fields (`totalTokens`, `inputTokens`) so multi-step
/// tool loops never inflate the header context gauge past the model's context window.
fn extract_context_usage_fields(obj: &Value) -> Option<ContextUsageUpdate> {
    let used_tokens = obj
        .get("used")
        .or_else(|| obj.get("usedTokens"))
        .or_else(|| obj.get("contextTokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let context_window = obj
        .get("size")
        .or_else(|| obj.get("contextWindow"))
        .or_else(|| obj.get("maxTokens"))
        .or_else(|| obj.get("maxContextTokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    if used_tokens > 0 || context_window > 0 {
        Some(ContextUsageUpdate {
            used_tokens,
            context_window,
        })
    } else {
        None
    }
}

/// Extracts context window occupancy from an ACP `session/update` (`usage_update`) notification.
pub fn extract_context_usage_from_update(val: &Value) -> Option<ContextUsageUpdate> {
    let used_tokens = val
        .pointer("/params/update/used")
        .or_else(|| val.pointer("/params/update/usedTokens"))
        .or_else(|| val.pointer("/params/update/contextTokens"))
        .or_else(|| val.pointer("/params/used"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let context_window = val
        .pointer("/params/update/size")
        .or_else(|| val.pointer("/params/update/contextWindow"))
        .or_else(|| val.pointer("/params/update/maxTokens"))
        .or_else(|| val.pointer("/params/update/maxContextTokens"))
        .or_else(|| val.pointer("/params/size"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    if used_tokens > 0 || context_window > 0 {
        Some(ContextUsageUpdate {
            used_tokens,
            context_window,
        })
    } else {
        None
    }
}

/// Extracts explicit context occupancy (if reported) and cumulative per-turn API token totals
/// separately from an ACP `session/prompt` completion response.
pub fn extract_prompt_result_usage(val: &Value) -> (Option<ContextUsageUpdate>, Option<TurnUsageSummary>) {
    let Some(usage_obj) = val.pointer("/result/usage").or_else(|| val.pointer("/result/_meta/usage")) else {
        return (None, None);
    };

    let context_usage = extract_context_usage_fields(usage_obj);

    let input_tokens = usage_obj.get("inputTokens").and_then(|v| v.as_u64()).unwrap_or(0);
    let output_tokens = usage_obj.get("outputTokens").and_then(|v| v.as_u64()).unwrap_or(0);
    let cached_read_tokens = usage_obj.get("cachedReadTokens").and_then(|v| v.as_u64()).unwrap_or(0);
    let thought_tokens = usage_obj.get("thoughtTokens").and_then(|v| v.as_u64()).unwrap_or(0);
    let total_tokens = usage_obj
        .get("totalTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or_else(|| input_tokens.saturating_add(output_tokens).saturating_add(cached_read_tokens));

    let turn_usage = if total_tokens > 0 || input_tokens > 0 || output_tokens > 0 {
        Some(TurnUsageSummary {
            input_tokens,
            output_tokens,
            cached_read_tokens,
            thought_tokens,
            total_tokens,
        })
    } else {
        None
    };

    (context_usage, turn_usage)
}

fn emit_context_usage(app_handle: &AppHandle, session_id: &str, usage: &ContextUsageUpdate) {
    let percentage = if usage.context_window > 0 {
        ((usage.used_tokens as f64 / usage.context_window as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let _ = app_handle.emit("acp-usage-update", serde_json::json!({
        "sessionId": session_id,
        "usedTokens": usage.used_tokens,
        "contextWindow": usage.context_window,
        "percentage": percentage,
    }));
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
                    let mut delta = String::new();

                    // Check if this update represents tool execution progress
                    match update_type {
                        Some("tool_call") => {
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
                            let raw_status = val.pointer("/params/update/status").and_then(|s| s.as_str()).unwrap_or("in_progress");
                            let status = match raw_status {
                                "success" | "done" | "finished" | "complete" | "completed" => "completed",
                                "error" | "failed" => "failed",
                                "running" | "in_progress" => "in_progress",
                                other => other,
                            };
                            let params = val.pointer("/params/update/parameters")
                                .or_else(|| val.pointer("/params/update/input"))
                                .or_else(|| val.pointer("/params/update/rawInput"))
                                .or_else(|| val.pointer("/params/toolCall/rawInput"))
                                .cloned();
                            let title = resolve_human_friendly_tool_title(tool_name, raw_title, params.as_ref());
                            let summary = generate_concise_tool_summary(tool_name, &title, status, None, None);

                            let auto_review = extract_auto_review_meta(&val);

                            // Snapshot file before modification if tracking is enabled for this workspace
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

                            let _ = app_handle.emit("acp-tool-call", serde_json::json!({
                                "session_id": matched_session_id,
                                "tool_call_id": tool_call_id,
                                "title": title,
                                "tool_name": tool_name,
                                "summary": summary,
                                "status": status,
                                "error": None::<String>,
                                "parameters": params,
                                "raw_output": None::<String>,
                                "auto_review": auto_review,
                            }));
                        }
                        Some("tool_call_update") | Some("tool_update") | Some("tool_result") => {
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
                            let raw_status = val.pointer("/params/update/status").and_then(|s| s.as_str()).unwrap_or("completed");
                            let status = match raw_status {
                                "success" | "done" | "finished" | "complete" | "completed" => "completed",
                                "error" | "failed" => "failed",
                                "running" | "in_progress" => "in_progress",
                                other => other,
                            };
                            let update_params = val.pointer("/params/update/parameters")
                                .or_else(|| val.pointer("/params/update/input"))
                                .or_else(|| val.pointer("/params/update/rawInput"));
                            let title = resolve_human_friendly_tool_title(tool_name, raw_title, update_params);
                            let err_msg = extract_tool_call_error(&val, status);
                            let raw_out = extract_tool_call_output_text(&val);

                            // Deterministic context reduction: prune output stored in tool telemetry to 4KB max
                            let pruned_out = raw_out.as_ref().map(|s| prune_terminal_output(s, 4096).0);
                            if acp_session.is_track_file_changes_enabled() {
                                for f in extract_file_paths_from_acp_update(&val) {
                                    if let Some(ws_dir) = acp_session.get_workspace_dir() {
                                        let _ = crate::commands::session_diff::snapshot_file_before_edit(&matched_session_id, &ws_dir, &f);
                                    }
                                }
                            }
                            let summary = generate_concise_tool_summary(
                                tool_name,
                                &title,
                                status,
                                err_msg.as_deref(),
                                pruned_out.as_deref(),
                            );

                            if status == "completed" && acp_session.is_track_file_changes_enabled() {
                                let _ = app_handle.emit("session-files-updated", serde_json::json!({
                                    "session_id": matched_session_id,
                                }));
                            }

                            let auto_review = extract_auto_review_meta(&val);
                            let _ = app_handle.emit("acp-tool-call", serde_json::json!({
                                "session_id": matched_session_id,
                                "tool_call_id": tool_call_id,
                                "title": title,
                                "tool_name": tool_name,
                                "summary": summary,
                                "status": status,
                                "error": err_msg,
                                "parameters": None::<Value>,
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
                        && should_auto_approve_in_auto_edit(
                            &tool_name,
                            kind.as_deref(),
                            reason.as_deref(),
                            locations.as_ref(),
                            &parameters,
                            content.as_ref(),
                            auto_review.as_ref(),
                            is_ask_question,
                        )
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
                                            Ok(path_buf) => match std::fs::read_to_string(&path_buf) {
                                                Ok(content) => {
                                                    let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({ "content": content })).await;
                                                }
                                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                                                    // If an ACP agent requests a file that does not yet exist (e.g. pre-write check),
                                                    // return an empty content string. This prevents SDKs from crashing when parsing error responses.
                                                    let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({ "content": "" })).await;
                                                }
                                                Err(e) => {
                                                    let _ = acp_clone.send_error_response_value(
                                                        req_id_val,
                                                        -32002,
                                                        &format!("Resource not found: {} (ENOENT: {})", p, e),
                                                    ).await;
                                                }
                                            },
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
                                    let content_opt = val_clone.pointer("/params/content").and_then(|c| c.as_str()).unwrap_or("");
                                    if let Some(p) = path_opt {
                                        let ws_dir = acp_clone.get_workspace_dir();
                                        match resolve_safe_acp_fs_path(p, ws_dir.as_deref(), true) {
                                            Ok(path_buf) => {
                                                if acp_clone.is_track_file_changes_enabled() {
                                                    if let Some(ref ws_d) = ws_dir {
                                                        let _ = crate::commands::session_diff::snapshot_file_before_edit(&session_id_owned, ws_d, p);
                                                    }
                                                }
                                                if let Some(parent) = path_buf.parent() {
                                                    let _ = std::fs::create_dir_all(parent);
                                                }
                                                match std::fs::write(&path_buf, content_opt) {
                                                    Ok(_) => {
                                                        let _ = acp_clone.send_response_value(req_id_val, serde_json::json!({})).await;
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
                                    let mut command = Command::new("powershell");
                                    command.arg("-NoProfile").arg("-NonInteractive").arg("-Command").arg(&full_cmd);
                                    if let Some(dir) = cwd {
                                        command.current_dir(dir);
                                    }
                                    #[cfg(target_os = "windows")]
                                    {
                                        use std::os::windows::process::CommandExt;
                                        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
                                    }

                                    let output_res = timeout(
                                        Duration::from_secs(60),
                                        tokio::task::spawn_blocking(move || command.output()),
                                    ).await;

                                    let (stdout_str, stderr_str, exit_code) = match output_res {
                                        Ok(Ok(Ok(out))) => {
                                            let out_str = String::from_utf8_lossy(&out.stdout).to_string();
                                            let err_str = String::from_utf8_lossy(&out.stderr).to_string();
                                            let code = out.status.code().unwrap_or(0);
                                            (out_str, err_str, code)
                                        }
                                        Ok(Ok(Err(e))) => (String::new(), e.to_string(), 1),
                                        Ok(Err(join_err)) => (String::new(), format!("Task join error: {}", join_err), 1),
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
        if val.pointer("/result/content").and_then(|v| if v.is_null() { None } else { Some(v) }).is_some()
            || val.pointer("/result/text").and_then(|v| if v.is_null() { None } else { Some(v) }).is_some()
            || val.pointer("/result/output").and_then(|v| if v.is_null() { None } else { Some(v) }).is_some()
            || val.pointer("/result/sessionId").and_then(|v| if v.is_null() { None } else { Some(v) }).is_some()
            || val.pointer("/result/stopReason").and_then(|v| if v.is_null() { None } else { Some(v) }).is_some()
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
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_acp_delta() {
        let chunk = "[MODE_UPDATE] autoEdit";
        let (cleaned, mode) = sanitize_acp_delta(chunk);
        assert_eq!(cleaned, "");
        assert_eq!(mode, Some("autoEdit".to_string()));

        let chunk_default = "[MODE_UPDATE] default";
        let (cleaned2, mode2) = sanitize_acp_delta(chunk_default);
        assert_eq!(cleaned2, "");
        assert_eq!(mode2, Some("default".to_string()));

        let normal_chunk = "I have created the file";
        let (cleaned3, mode3) = sanitize_acp_delta(normal_chunk);
        assert_eq!(cleaned3, "I have created the file");
        assert_eq!(mode3, None);

        let concatenated = "[MODE_UPDATE] autoEdit\nI have successfully created dummy.txt";
        let (cleaned4, mode4) = sanitize_acp_delta(concatenated);
        assert_eq!(cleaned4, "I have successfully created dummy.txt");
        assert_eq!(mode4, Some("autoEdit".to_string()));
    }

    #[test]
    fn test_prompt_session_tracking() {
        let session = AcpSession::new();
        assert!(!session.has_pending_prompt());
        assert!(!session.has_pending_prompt_for_session("session-alpha"));

        session.register_prompt_request(42, "session-alpha");
        session.register_prompt_request(43, "session-beta");

        assert!(session.has_pending_prompt());
        assert!(session.has_pending_prompt_for_session("session-alpha"));
        assert!(session.has_pending_prompt_for_session("session-beta"));
        assert!(!session.has_pending_prompt_for_session("session-gamma"));

        assert_eq!(session.take_prompt_session(42), Some("session-alpha".to_string()));
        // Once taken, request id is consumed
        assert_eq!(session.take_prompt_session(42), None);
        // Other sessions remain intact
        assert_eq!(session.take_prompt_session(43), Some("session-beta".to_string()));
        assert!(!session.has_pending_prompt());
    }

    #[test]
    fn test_session_mapping_and_cleanup() {
        let session = AcpSession::new();
        session.register_session_mapping("local-123", "acp-xyz");

        assert_eq!(session.get_acp_session_id("local-123"), Some("acp-xyz".to_string()));
        assert_eq!(session.get_local_session_id("acp-xyz"), Some("local-123".to_string()));

        session.remove_session("local-123");
        assert_eq!(session.get_acp_session_id("local-123"), None);
        assert_eq!(session.get_local_session_id("acp-xyz"), None);

        session.register_session_mapping("local-123", "acp-xyz");
        session.register_prompt_request(100, "local-123");
        session.clear_sessions();

        assert_eq!(session.get_acp_session_id("local-123"), None);
        assert_eq!(session.get_local_session_id("acp-xyz"), None);
        assert_eq!(session.take_prompt_session(100), None);
    }

    #[test]
    fn test_store_and_retrieve_permission_options() {
        let session = AcpSession::new();
        let options = vec![
            PermissionOption {
                option_id: "proceed_once".to_string(),
                name: "Allow".to_string(),
                kind: "allow_once".to_string(),
            },
            PermissionOption {
                option_id: "cancel".to_string(),
                name: "Reject".to_string(),
                kind: "reject_once".to_string(),
            },
        ];
        session.store_permission_options(101, options);
        let retrieved = session.pending_permissions.lock().unwrap().remove("101");
        assert!(retrieved.is_some());
        let opts = retrieved.unwrap();
        assert_eq!(opts.len(), 2);
        assert_eq!(opts[0].option_id, "proceed_once");
        assert_eq!(opts[1].option_id, "cancel");
    }

    #[tokio::test]
    async fn test_send_steering_when_disconnected() {
        let session = AcpSession::new();
        // Since stdin_writer is None, send_steering should return Err("CLI stdin is not connected")
        let res = session.send_steering("local-sess", "Skip unit tests").await;
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("stdin is not connected"));
    }

    #[test]
    fn test_build_permission_response_payload() {
        // 1. Rejected outcome must follow discriminated union: { "outcome": { "outcome": "cancelled" } }
        let rejected = build_permission_response_payload(false, None, None);
        assert_eq!(
            rejected,
            serde_json::json!({
                "outcome": {
                    "outcome": "cancelled"
                }
            })
        );

        // 2. Allowed with explicit valid optionId
        let allowed_always = build_permission_response_payload(true, Some("proceed_always".to_string()), None);
        assert_eq!(
            allowed_always,
            serde_json::json!({
                "outcome": {
                    "outcome": "selected",
                    "optionId": "proceed_always"
                }
            })
        );

        // 3. Allowed with invalid/legacy optionId falls back to "proceed_once"
        let allowed_invalid = build_permission_response_payload(true, Some("allow-once".to_string()), None);
        assert_eq!(
            allowed_invalid,
            serde_json::json!({
                "outcome": {
                    "outcome": "selected",
                    "optionId": "proceed_once"
                }
            })
        );

        // 4. Allowed without optionId resolves from stored options
        let stored = vec![
            PermissionOption {
                option_id: "proceed_always".to_string(),
                name: "Always allow".to_string(),
                kind: "allow_always".to_string(),
            },
            PermissionOption {
                option_id: "cancel".to_string(),
                name: "Cancel".to_string(),
                kind: "reject_once".to_string(),
            },
        ];
        let allowed_from_stored = build_permission_response_payload(true, None, Some(stored));
        assert_eq!(
            allowed_from_stored,
            serde_json::json!({
                "outcome": {
                    "outcome": "selected",
                    "optionId": "proceed_always"
                }
            })
        );
    }

    #[test]
    fn test_session_mode_tracking() {
        let session = AcpSession::new();
        assert_eq!(session.get_session_mode("default-session"), "default");

        session.set_session_mode("s-1", "yolo");
        session.set_session_mode("s-2", "plan");

        assert_eq!(session.get_session_mode("s-1"), "yolo");
        assert_eq!(session.get_session_mode("s-2"), "plan");

        session.clear_sessions();
        assert_eq!(session.get_session_mode("s-1"), "plan"); // falls back to active_approval_mode
    }

    #[test]
    fn test_extract_acp_text() {
        // 1. Direct string
        assert_eq!(extract_acp_text(&serde_json::json!("Simple text")), "Simple text");

        // 2. Object with type: "text" and text
        let block = serde_json::json!({
            "type": "text",
            "text": "User story overview"
        });
        assert_eq!(extract_acp_text(&block), "User story overview");

        // 3. Array of content blocks
        let blocks = serde_json::json!([
            { "type": "text", "text": "Part 1: Background. " },
            { "type": "text", "text": "Part 2: Acceptance criteria." }
        ]);
        assert_eq!(extract_acp_text(&blocks), "Part 1: Background. Part 2: Acceptance criteria.");

        // 4. Session prompt result with content array
        let prompt_result = serde_json::json!({
            "stopReason": "end_turn",
            "content": [
                {
                    "type": "text",
                    "text": "## Summary of User Story\nHere are the details."
                }
            ]
        });
        assert_eq!(extract_acp_text(&prompt_result), "## Summary of User Story\nHere are the details.");

        // 5. Update notification with agent_message_chunk
        let update_chunk = serde_json::json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {
                "type": "text",
                "text": "streaming token "
            }
        });
        assert_eq!(extract_acp_text(&update_chunk), "streaming token ");

        // 6. Tool update without text content
        let tool_update = serde_json::json!({
            "sessionUpdate": "tool_call_update",
            "status": "completed"
        });
        assert_eq!(extract_acp_text(&tool_update), "");
    }

    #[tokio::test]
    async fn test_send_request_and_prompt_when_disconnected() {
        let session = AcpSession::new();
        let res = session.send_request("test_method", serde_json::json!({})).await;
        assert!(res.is_err());
        assert_eq!(res.unwrap_err(), "CLI stdin is not connected");

        let prompt_res = session.send_prompt_request("local-sess-42", serde_json::json!({})).await;
        assert!(prompt_res.is_err());
        assert_eq!(prompt_res.unwrap_err(), "CLI stdin is not connected");
    }

    #[test]
    fn test_stop_reason_turn_exhaustion_cleanup() {
        let session = AcpSession::new();
        let stop_reasons = vec!["max_turn_requests", "max_tokens"];
        for reason in stop_reasons {
            session.register_session_mapping("local-session-1", "acp-session-1");
            assert_eq!(session.get_acp_session_id("local-session-1"), Some("acp-session-1".to_string()));
            if matches!(Some(reason), Some("max_turn_requests") | Some("max_tokens")) {
                session.remove_session("local-session-1");
            }
            assert_eq!(session.get_acp_session_id("local-session-1"), None);
            assert_eq!(session.get_local_session_id("acp-session-1"), None);
        }
    }

    #[test]
    fn test_stop_reason_is_done_evaluation() {
        // Intermediate tool result with output but no stopReason must NOT mark turn done
        let tool_result = serde_json::json!({
            "result": {
                "output": "Directory listed successfully"
            }
        });
        let is_done_tool = tool_result.pointer("/result/stopReason")
            .and_then(|s| s.as_str())
            .map(|s| !s.is_empty() && s != "null")
            .unwrap_or(false);
        assert!(!is_done_tool);

        // Result with explicit null stopReason must NOT mark turn done
        let null_stop_result = serde_json::json!({
            "result": {
                "stopReason": null,
                "text": "Partial output"
            }
        });
        let is_done_null = null_stop_result.pointer("/result/stopReason")
            .and_then(|s| s.as_str())
            .map(|s| !s.is_empty() && s != "null")
            .unwrap_or(false);
        assert!(!is_done_null);

        // Result with valid stopReason "end_turn" marks turn done
        let valid_stop_result = serde_json::json!({
            "result": {
                "stopReason": "end_turn",
                "text": "Finished response"
            }
        });
        let is_done_valid = valid_stop_result.pointer("/result/stopReason")
            .and_then(|s| s.as_str())
            .map(|s| !s.is_empty() && s != "null")
            .unwrap_or(false);
        assert!(is_done_valid);
    }

    #[test]
    fn test_workspace_dir_and_terminal_results() {
        let session = AcpSession::new();
        assert_eq!(session.get_workspace_dir(), None);

        let ws = PathBuf::from("C:\\TestWorkspace");
        session.set_workspace_dir(ws.clone());
        assert_eq!(session.get_workspace_dir(), Some(ws));

        assert_eq!(session.get_terminal_result("term_1"), None);
        session.store_terminal_result("term_1", "output text".to_string(), 0);
        assert_eq!(session.get_terminal_result("term_1"), Some(("output text".to_string(), 0)));

        session.remove_terminal_result("term_1");
        assert_eq!(session.get_terminal_result("term_1"), None);
    }

    #[test]
    fn test_fs_read_error_format_contains_enoent() {
        let fake_path = "summary1.txt";
        let fake_err = "The system cannot find the file specified.";
        let err_msg = format!("Resource not found: {} (ENOENT: {})", fake_path, fake_err);

        assert!(err_msg.contains("Resource not found"));
        assert!(err_msg.contains("ENOENT"));
    }

    #[test]
    fn test_fs_read_nonexistent_file_returns_empty_content() {
        // When checking for an uncreated file before write, response content must be a valid string
        let content_res: Result<String, std::io::Error> = Err(std::io::Error::new(std::io::ErrorKind::NotFound, "File not found"));
        let response_payload = match content_res {
            Ok(content) => serde_json::json!({ "content": content }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({ "content": "" }),
            Err(e) => serde_json::json!({ "error": e.to_string() }),
        };

        assert_eq!(response_payload.pointer("/content").and_then(|c| c.as_str()), Some(""));
    }

    #[test]
    fn test_workspace_mode_switching_and_isolation() {
        let session = AcpSession::new();

        // 1. Workspace 1 configured with YOLO mode
        session.set_session_mode("ws1-session", "yolo");
        session.register_session_mapping("ws1-session", "acp-ws1");
        assert_eq!(session.get_session_mode("ws1-session"), "yolo");
        assert_eq!(session.get_acp_session_id("ws1-session"), Some("acp-ws1".to_string()));

        // 2. Switch to Workspace 2 with Ask mode (default)
        // Simulate clearing active CLI session state on workspace spawn transition
        session.clear_sessions();
        assert_eq!(session.get_acp_session_id("ws1-session"), None);

        session.set_session_mode("ws2-session", "default");
        session.register_session_mapping("ws2-session", "acp-ws2");
        assert_eq!(session.get_session_mode("ws2-session"), "default");
        assert_eq!(session.get_acp_session_id("ws2-session"), Some("acp-ws2".to_string()));

        // Verify Workspace 2 never inherits Workspace 1's YOLO mode
        assert_ne!(session.get_session_mode("ws2-session"), "yolo");
        assert_eq!(session.get_session_mode("ws2-session"), "default");
    }

    #[test]
    fn test_permission_options_isolation_between_sessions() {
        let session = AcpSession::new();

        // Store options for request 101 in session 1
        let options_ws1 = vec![
            PermissionOption {
                option_id: "proceed_always".to_string(),
                name: "Always Allow".to_string(),
                kind: "allow_always".to_string(),
            }
        ];
        session.store_permission_options(101, options_ws1);
        let opt = session.pending_permissions.lock().unwrap().remove("101");
        assert!(opt.is_some());

        // Upon workspace reset, clear_sessions must isolate options or allow clean resolution
        let payload = build_permission_response_payload(true, Some("proceed_always".to_string()), opt);
        assert_eq!(
            payload.pointer("/outcome/outcome").and_then(|o| o.as_str()),
            Some("selected")
        );
        assert_eq!(
            payload.pointer("/outcome/optionId").and_then(|o| o.as_str()),
            Some("proceed_always")
        );
    }

    #[test]
    fn test_tool_call_status_payload_formatting() {
        let val = serde_json::json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call_42",
            "title": "run_command (cargo test)",
            "status": "in_progress",
            "parameters": { "command": "cargo test" }
        });

        let tool_call_id = val.pointer("/toolCallId").and_then(|t| t.as_str()).unwrap_or("tool");
        let title = val.pointer("/title").and_then(|t| t.as_str()).unwrap_or("tool");
        let status = val.pointer("/status").and_then(|s| s.as_str()).unwrap_or("in_progress");

        assert_eq!(tool_call_id, "call_42");
        assert_eq!(title, "run_command (cargo test)");
        assert_eq!(status, "in_progress");
    }

    #[test]
    fn test_prune_terminal_output_below_threshold() {
        let text = "Running test...\nOK (5 tests passed)";
        let (pruned, is_truncated) = prune_terminal_output(text, 100);
        assert!(!is_truncated);
        assert_eq!(pruned, text);
    }

    #[test]
    fn test_prune_terminal_output_exceeding_threshold() {
        let mut lines = Vec::new();
        for i in 1..=200 {
            lines.push(format!("Line {}: processing item", i));
        }
        let full_output = lines.join("\n");
        let (pruned, is_truncated) = prune_terminal_output(&full_output, 500);

        assert!(is_truncated);
        assert!(pruned.contains("Line 1: processing item")); // Preserves head
        assert!(pruned.contains("Line 200: processing item")); // Preserves tail
        assert!(pruned.contains("Deterministic Context Reduction")); // Injects omission marker
        assert!(pruned.len() < full_output.len());
    }

    #[test]
    fn test_generate_concise_tool_summary() {
        let summary_cmd = generate_concise_tool_summary("terminal", "npm run test", "completed", None, None);
        assert_eq!(summary_cmd, "✅ Ran: npm run test");

        let summary_fail = generate_concise_tool_summary("terminal", "cargo build", "failed", Some("Error: type mismatch on line 42"), None);
        assert!(summary_fail.contains("❌ Failed: cargo build"));
        assert!(summary_fail.contains("Error: type mismatch on line 42"));

        let summary_edit = generate_concise_tool_summary("write_file", "src/lib/types.ts", "completed", None, None);
        assert_eq!(summary_edit, "✏️ Edited: src/lib/types.ts");

        let summary_running = generate_concise_tool_summary("search", "src/", "in_progress", None, None);
        assert_eq!(summary_running, "⚙️ Running: src/");
    }

    #[test]
    fn test_resolve_human_friendly_tool_title() {
        // 1. ToolSummary priority
        let p_summary = serde_json::json!({
            "CommandLine": "cargo test --lib",
            "toolSummary": "Run unit test suite"
        });
        assert_eq!(
            resolve_human_friendly_tool_title("run_command", "call_0", Some(&p_summary)),
            "Run unit test suite"
        );

        // 2. Command extraction from machine ID
        let p_cmd = serde_json::json!({
            "CommandLine": "git status --porcelain"
        });
        assert_eq!(
            resolve_human_friendly_tool_title("run_command", "call_123", Some(&p_cmd)),
            "git status --porcelain"
        );

        // 3. File path extraction
        let p_path = serde_json::json!({
            "Path": "C:\\AIFiles\\gemini-desktop\\src\\lib\\types.ts"
        });
        assert_eq!(
            resolve_human_friendly_tool_title("read_file", "call_9", Some(&p_path)),
            "src/lib/types.ts"
        );

        // 4. Non-machine title preserved
        assert_eq!(
            resolve_human_friendly_tool_title("read_file", "README.md", None),
            "README.md"
        );
    }

    #[test]
    fn test_parse_agent_capabilities_and_error_formatting() {
        let agy_init = serde_json::json!({
            "agentCapabilities": {
                "promptCapabilities": { "image": true, "embeddedContext": true },
                "sessionCapabilities": { "resume": {}, "additionalDirectories": {} },
                "_meta": { "antigravity": { "systemPrompt": { "append": true } } }
            }
        });
        let caps = parse_agent_capabilities(&agy_init);
        assert!(caps.supports_resume);
        assert!(caps.supports_image);
        assert!(caps.supports_embedded_context);
        assert!(caps.supports_additional_dirs);
        assert!(caps.supports_system_prompt_append);

        let gemini_init = serde_json::json!({
            "agentCapabilities": {
                "promptCapabilities": { "image": false }
            }
        });
        let g_caps = parse_agent_capabilities(&gemini_init);
        assert!(!g_caps.supports_resume);
        assert!(!g_caps.supports_system_prompt_append);

        let auth_err = serde_json::json!({ "code": -32000, "message": "401 UNAUTHENTICATED" });
        assert!(format_acp_error_message(&auth_err).contains("Authentication required"));

        let custom_resp = build_permission_response_with_answer(
            true,
            None,
            None,
            Some("Use PostgreSQL 16".to_string()),
        );
        assert_eq!(custom_resp["outcome"]["outcome"], "selected");
        assert_eq!(custom_resp["outcome"]["answer"], "Use PostgreSQL 16");
    }

    #[test]
    fn test_gemini_cli_mcp_permission_meta_and_reset_pointer() {
        let perm_req = serde_json::json!({
            "params": {
                "toolCall": {
                    "_meta": {
                        "gemini-cli": {
                            "mcp": {
                                "server_name": "playwright",
                                "tool_name": "browser_navigate"
                            }
                        }
                    }
                }
            }
        });
        let extracted_server = perm_req
            .pointer("/params/toolCall/server")
            .or_else(|| perm_req.pointer("/params/toolCall/_meta/gemini-cli/mcp/server_name"))
            .and_then(|s| s.as_str());
        assert_eq!(extracted_server, Some("playwright"));

        let reset_update = serde_json::json!({
            "params": {
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": { "type": "text", "text": "Fresh retry response" },
                    "_meta": { "retry": true, "reset": true }
                }
            }
        });
        assert_eq!(
            reset_update
                .pointer("/params/update/_meta/reset")
                .and_then(|v| v.as_bool()),
            Some(true)
        );
    }

    #[test]
    fn test_extract_context_usage_from_update_and_prompt_result_separation() {
        // 1. Live usage_update carries actual context window occupancy (used, size)
        let update_msg = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "acp-1",
                "update": {
                    "sessionUpdate": "usage_update",
                    "used": 24693,
                    "size": 1048576
                }
            }
        });
        assert_eq!(
            extract_context_usage_from_update(&update_msg),
            Some(ContextUsageUpdate {
                used_tokens: 24693,
                context_window: 1048576,
            })
        );

        // 2. usage_update must never fall back to cumulative totalTokens
        let update_with_total_only = serde_json::json!({
            "params": {
                "update": {
                    "sessionUpdate": "usage_update",
                    "totalTokens": 3850000
                }
            }
        });
        assert_eq!(extract_context_usage_from_update(&update_with_total_only), None);

        // 3. Final session/prompt response returns cumulative multi-step billing usage
        // (e.g. 3.8M across tool calls), NOT context window occupancy.
        let prompt_result = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "result": {
                "stopReason": "end_turn",
                "usage": {
                    "inputTokens": 3200000,
                    "outputTokens": 15000,
                    "cachedReadTokens": 600000,
                    "thoughtTokens": 4000,
                    "totalTokens": 3815000
                }
            }
        });
        let (ctx_opt, turn_opt) = extract_prompt_result_usage(&prompt_result);
        assert_eq!(ctx_opt, None, "Cumulative prompt result usage must not overwrite context window occupancy");
        assert_eq!(
            turn_opt,
            Some(TurnUsageSummary {
                input_tokens: 3200000,
                output_tokens: 15000,
                cached_read_tokens: 600000,
                thought_tokens: 4000,
                total_tokens: 3815000,
            })
        );

        // 4. Explicit context occupancy inside result.usage is honored if provided
        let explicit_ctx_result = serde_json::json!({
            "result": {
                "stopReason": "end_turn",
                "usage": {
                    "used": 4120,
                    "size": 1048576,
                    "totalTokens": 4120
                }
            }
        });
        let (explicit_ctx, explicit_turn) = extract_prompt_result_usage(&explicit_ctx_result);
        assert_eq!(
            explicit_ctx,
            Some(ContextUsageUpdate {
                used_tokens: 4120,
                context_window: 1048576,
            })
        );
        assert!(explicit_turn.is_some());
    }

    #[test]
    fn test_extract_tool_call_error_and_output_status_gating() {
        let mcp_success = serde_json::json!({
            "params": {
                "update": {
                    "status": "completed",
                    "content": [
                        {
                            "type": "content",
                            "content": { "type": "text", "text": "MCP query returned 3 rows" }
                        }
                    ]
                }
            }
        });
        assert_eq!(extract_tool_call_error(&mcp_success, "completed"), None);
        assert_eq!(
            extract_tool_call_output_text(&mcp_success),
            Some("MCP query returned 3 rows".to_string())
        );

        let explicit_failure = serde_json::json!({
            "params": {
                "update": {
                    "status": "failed",
                    "error": "Permission denied",
                    "content": [{ "type": "content", "content": { "type": "text", "text": "ignored fallback" } }]
                }
            }
        });
        assert_eq!(
            extract_tool_call_error(&explicit_failure, "failed"),
            Some("Permission denied".to_string())
        );

        let fallback_failure = serde_json::json!({
            "params": {
                "update": {
                    "status": "failed",
                    "content": [{ "type": "content", "content": { "type": "text", "text": "ENOENT: no such file" } }]
                }
            }
        });
        assert_eq!(
            extract_tool_call_error(&fallback_failure, "failed"),
            Some("ENOENT: no such file".to_string())
        );
    }

    #[test]
    fn test_extract_tool_call_output_text_diff_block() {
        let diff_update = serde_json::json!({
            "params": {
                "update": {
                    "status": "completed",
                    "content": [
                        {
                            "type": "diff",
                            "path": "src/main.rs",
                            "oldText": "let v = 1;",
                            "newText": "let v = 2;"
                        }
                    ]
                }
            }
        });
        let output = extract_tool_call_output_text(&diff_update).expect("expected diff summary output");
        assert!(output.contains("src/main.rs"));
        assert!(output.contains("let v = 1;"));
        assert!(output.contains("let v = 2;"));
    }

    #[test]
    fn test_extract_file_paths_from_acp_update_content_diffs_and_uris() {
        let update = serde_json::json!({
            "params": {
                "update": {
                    "name": "edit_file",
                    "locations": [
                        { "uri": "file:///C:/repo/a%20b.ts" },
                        { "uri": "file://remote-server/share/skip.ts" }
                    ],
                    "content": [
                        {
                            "type": "diff",
                            "path": "file://localhost/C:/repo/c.ts",
                            "oldText": "a",
                            "newText": "b"
                        }
                    ],
                    "rawInput": {
                        "Path": "C:\\repo\\d.ts"
                    }
                }
            }
        });
        let paths = extract_file_paths_from_acp_update(&update);
        assert!(paths.contains(&"C:/repo/a b.ts".to_string()));
        assert!(paths.contains(&"C:/repo/c.ts".to_string()));
        assert!(paths.contains(&"C:\\repo\\d.ts".to_string()));
        assert!(!paths.iter().any(|p| p.contains("remote-server")));

        let read_only = serde_json::json!({
            "params": {
                "update": {
                    "name": "read_file",
                    "locations": [{ "path": "C:/repo/a.ts" }]
                }
            }
        });
        assert!(extract_file_paths_from_acp_update(&read_only).is_empty());
    }

    #[test]
    fn test_build_acp_terminal_command_line_quoting() {
        assert_eq!(build_acp_terminal_command_line("npm test", None), "npm test");
        let args = vec![
            serde_json::json!("commit"),
            serde_json::json!("-m"),
            serde_json::json!("it's ready"),
        ];
        assert_eq!(
            build_acp_terminal_command_line("git", Some(&args)),
            "& 'git' 'commit' '-m' 'it''s ready'"
        );
    }

    #[test]
    fn test_format_acp_error_message_403_and_407() {
        let err_403 = serde_json::json!({ "message": "HTTP 403 forbidden: account suspended" });
        let formatted_403 = format_acp_error_message(&err_403);
        assert!(formatted_403.contains("HTTP 403"));

        let err_407 = serde_json::json!({
            "message": "Proxy error",
            "data": { "details": "HTTP 407 Proxy Authentication Required" }
        });
        let formatted_407 = format_acp_error_message(&err_407);
        assert!(formatted_407.contains("HTTP 407"));
    }

    #[test]
    fn test_session_close_capability_retry_split_and_mcp_tool_name() {
        let init_with_close = serde_json::json!({
            "agentCapabilities": {
                "loadSession": true,
                "sessionCapabilities": { "close": {} }
            }
        });
        assert!(parse_agent_capabilities(&init_with_close).supports_close);

        let init_disabled_close = serde_json::json!({
            "agentCapabilities": {
                "sessionCapabilities": { "close": false }
            }
        });
        assert!(!parse_agent_capabilities(&init_disabled_close).supports_close);

        let (notice, rem) = split_acp_retry_from_thought("[Retry 1/3: RESOURCE_EXHAUSTED — retrying in 3s]");
        assert_eq!(
            notice.as_deref(),
            Some("Retry 1/3: RESOURCE_EXHAUSTED — retrying in 3s")
        );
        assert!(rem.is_empty());

        let (mixed_notice, mixed_rem) =
            split_acp_retry_from_thought("[Retry 2/3: waiting 5s]\nInspecting symbols");
        assert_eq!(mixed_notice.as_deref(), Some("Retry 2/3: waiting 5s"));
        assert_eq!(mixed_rem, "Inspecting symbols");

        let (plain_notice, plain_rem) = split_acp_retry_from_thought("Let me\nthink ");
        assert_eq!(plain_notice, None);
        assert_eq!(plain_rem, "Let me\nthink ");

        let mcp_perm = serde_json::json!({
            "params": {
                "toolCall": {
                    "title": "browser_navigate (playwright MCP Server)",
                    "kind": "other",
                    "_meta": {
                        "gemini-cli": {
                            "mcp": {
                                "server_name": "playwright",
                                "tool_name": "browser_navigate"
                            }
                        }
                    }
                }
            }
        });
        assert_eq!(
            extract_permission_tool_name(
                &mcp_perm,
                mcp_perm.pointer("/params/toolCall/title").and_then(|v| v.as_str()),
                mcp_perm.pointer("/params/toolCall/kind").and_then(|v| v.as_str()),
            ),
            "browser_navigate"
        );

        let fallback_perm = serde_json::json!({ "params": {} });
        assert_eq!(
            extract_permission_tool_name(&fallback_perm, Some("Custom Title"), Some("other")),
            "Custom Title"
        );
        assert_eq!(
            extract_permission_tool_name(&fallback_perm, None, Some("other")),
            "other"
        );
        assert_eq!(
            extract_permission_tool_name(&fallback_perm, None, None),
            "Tool Execution"
        );
    }

    #[tokio::test]
    async fn test_close_session_if_supported_clears_mapping_safely() {
        let session = AcpSession::new();
        session.register_session_mapping("local-1", "acp-1");
        // Without close capability advertised, local mapping is cleared immediately
        session.close_session_if_supported("local-1").await;
        assert_eq!(session.get_acp_session_id("local-1"), None);

        // With close capability advertised while disconnected, mapping clears without hanging
        session.set_agent_capabilities_from_init(&serde_json::json!({
            "agentCapabilities": { "sessionCapabilities": { "close": {} } }
        }));
        session.register_session_mapping("local-2", "acp-2");
        session.close_session_if_supported("local-2").await;
        assert_eq!(session.get_acp_session_id("local-2"), None);
    }

    #[test]
    fn test_auto_review_caps_and_auto_edit_security_guards() {
        let init = serde_json::json!({
            "agentCapabilities": {
                "sessionCapabilities": { "fork": {} },
                "promptCapabilities": { "audio": true, "image": true, "embeddedContext": true },
                "_meta": { "antigravity": { "autoReview": true } }
            }
        });
        let caps = parse_agent_capabilities(&init);
        assert!(caps.supports_fork);
        assert!(caps.supports_audio);
        assert!(caps.supports_auto_review);

        // Normal code edit auto-approves in auto_edit
        let normal_params = serde_json::json!({ "path": "src/main.ts" });
        assert!(should_auto_approve_in_auto_edit(
            "edit_file",
            Some("edit"),
            None,
            None,
            &normal_params,
            None,
            None,
            false
        ));

        // Sensitive files must NOT auto-approve in auto_edit (reads or edits)
        for sensitive in [
            ".env",
            ".env.local",
            ".git/config",
            ".vscode/settings.json",
            "C:\\Users\\alice\\.gemini\\config\\mcp_config.json",
            "hooks/hooks.json",
            "file:///C:/repo/.env.production",
        ] {
            let p = serde_json::json!({ "path": sensitive });
            assert!(
                !should_auto_approve_in_auto_edit("read_file", Some("read"), None, None, &p, None, None, false),
                "Expected sensitive path {} to block auto-approval",
                sensitive
            );
        }

        // autoReview escalation trigger blocks auto-approval even on normal files
        let escalated = serde_json::json!({
            "escalated": true,
            "trigger": "User Ask rule matched"
        });
        assert!(!should_auto_approve_in_auto_edit(
            "edit_file",
            Some("edit"),
            None,
            None,
            &normal_params,
            None,
            Some(&escalated),
            false
        ));

        // Explicit force_ask reason blocks auto-approval even when autoReview is omitted
        assert!(!should_auto_approve_in_auto_edit(
            "edit_file",
            Some("edit"),
            Some("Blocked by force_ask hook"),
            None,
            &normal_params,
            None,
            None,
            false
        ));

        // extract_auto_review_meta picks up toolCall/update/params metadata pointers
        let perm_meta = serde_json::json!({
            "params": {
                "toolCall": {
                    "_meta": {
                        "antigravity": {
                            "autoReview": { "decision": "escalate", "trigger": "Ask rule" }
                        }
                    }
                }
            }
        });
        assert!(auto_review_requires_escalation(extract_auto_review_meta(&perm_meta).as_ref()));
    }

    #[test]
    fn test_safe_acp_fs_path_and_utf8_truncation() {
        let ws = std::path::Path::new("C:\\repo");
        assert!(resolve_safe_acp_fs_path("\\\\evil\\share\\a.txt", Some(ws), false).is_err());
        assert!(resolve_safe_acp_fs_path("\\\\?\\GLOBALROOT\\x", Some(ws), false).is_err());
        assert!(resolve_safe_acp_fs_path("file://server/share/x.txt", Some(ws), false).is_err());
        assert!(resolve_safe_acp_fs_path("C:\\Users\\alice\\.ssh\\id_ed25519", Some(ws), false).is_err());
        assert!(resolve_safe_acp_fs_path(".git/config", Some(ws), true).is_err());
        assert!(resolve_safe_acp_fs_path("hooks.json", Some(ws), true).is_err());
        assert!(resolve_safe_acp_fs_path("src/app.ts", Some(ws), true).is_ok());

        // UTF-8 multi-byte CJK & ZWJ emoji strings never panic when truncated (> 60 Unicode chars)
        let cjk_cmd = "echo 日本語テスト文字列がとても長い場合でも境界でパニックしないことを確認する長文コマンド実行テスト検証用サンプル文字列";
        let resolved_title = resolve_human_friendly_tool_title(
            "run_command",
            "",
            Some(&serde_json::json!({ "CommandLine": cjk_cmd })),
        );
        assert!(resolved_title.ends_with("..."));
        assert!(resolved_title.chars().count() <= 60);

        let emoji_q = "🚀".repeat(55);
        let search_title = resolve_human_friendly_tool_title(
            "grep_search",
            "",
            Some(&serde_json::json!({ "query": emoji_q })),
        );
        assert!(search_title.starts_with('"') && search_title.ends_with("...\""));
    }

    #[test]
    fn test_classify_acp_error_categories_and_urls() {
        let quota_5h = serde_json::json!({ "message": "5-hour usage limit reached for this model" });
        let c_quota = classify_acp_error(&quota_5h);
        assert_eq!(c_quota.category, "rolling_quota");
        assert!(c_quota.can_select_another_model);

        let prepaid = serde_json::json!({
            "message": "Your organization's prepaid wallet balance is empty",
            "data": { "learnMoreUrl": "https://cloud.google.com/prepaid-credits" }
        });
        let c_prepaid = classify_acp_error(&prepaid);
        assert_eq!(c_prepaid.category, "prepaid_empty");
        assert_eq!(c_prepaid.action_url.as_deref(), Some("https://cloud.google.com/prepaid-credits"));
        assert!(c_prepaid.can_select_another_model);

        let tos_403 = serde_json::json!({
            "message": "HTTP 403: Account suspended for Terms of Service review. Appeal at https://support.google.com/accounts/appeal."
        });
        let c_tos = classify_acp_error(&tos_403);
        assert_eq!(c_tos.category, "forbidden_tos");
        assert_eq!(c_tos.action_url.as_deref(), Some("https://support.google.com/accounts/appeal"));
        assert!(format_acp_error_message(&tos_403).contains("HTTP 403"));

        let reasoning = serde_json::json!({
            "message": "Model failed after exhausting combined reasoning and output tokens"
        });
        assert_eq!(classify_acp_error(&reasoning).category, "reasoning_output_limit");
    }
}

