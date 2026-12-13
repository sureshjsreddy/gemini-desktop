use serde::{Deserialize, Serialize};
use serde_json::Value;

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

