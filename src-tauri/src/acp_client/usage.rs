use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter};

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

pub(super) fn emit_context_usage(app_handle: &AppHandle, session_id: &str, usage: &ContextUsageUpdate) {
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

