use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    #[serde(default)]
    pub retryable: bool,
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
                "{}. Configure HTTP_PROXY / HTTPS_PROXY / ALL_PROXY credentials or corporate proxy trust.",
                combined
            ),
            action_url,
            action_label: None,
            can_select_another_model: false,
            retryable: false,
        }
    } else if lower.contains("invalid google_cloud_location")
        || (lower.contains("google_cloud_location")
            && (lower.contains("missing") || lower.contains("not set") || lower.contains("must be a valid")))
    {
        AcpErrorClassification {
            category: "auth_required".to_string(),
            headline: "Invalid or missing Vertex AI region (GOOGLE_CLOUD_LOCATION)".to_string(),
            details: format!(
                "{}. Set GOOGLE_CLOUD_LOCATION to a valid DNS-label region (e.g., us-central1, global, us, eu).",
                combined
            ),
            action_url,
            action_label: None,
            can_select_another_model: false,
            retryable: false,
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
            retryable: false,
        }
    } else if lower.contains("organization policy")
        || lower.contains("org policy")
        || (lower.contains("paid billing account") && lower.contains("region"))
    {
        AcpErrorClassification {
            category: "forbidden_tos".to_string(),
            headline: "Model blocked by organization policy or billing region".to_string(),
            details: format!(
                "{}. Verify your Google Cloud organization policy, paid billing account in a supported region, or switch models.",
                combined
            ),
            action_label: action_url.as_ref().map(|_| "Learn more".to_string()),
            action_url,
            can_select_another_model: true,
            retryable: false,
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
            retryable: false,
        }
    } else if (lower.contains("prepaid") || lower.contains("ai credit") || lower.contains("ai credits"))
        && (lower.contains("empty")
            || lower.contains("insufficient")
            || lower.contains("exhausted")
            || lower.contains("wallet")
            || lower.contains("balance")
            || lower.contains("credit")
            || lower.contains("out of")
            || lower.contains("402"))
    {
        AcpErrorClassification {
            category: "prepaid_empty".to_string(),
            headline: "Organization prepaid AI credits are empty".to_string(),
            details: combined,
            action_label: action_url.as_ref().map(|_| "Learn more".to_string()),
            action_url,
            can_select_another_model: true,
            retryable: false,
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
            retryable: false,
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
            retryable: false,
        }
    } else if lower.contains("prepaid")
        || lower.contains("402")
        || lower.contains("quota")
        || lower.contains("billing")
        || lower.contains("run /upgrade")
        || lower.contains("upgrade to keep going")
        || lower.contains("plan-locked")
    {
        let headline = format_quota_headline(&lower);
        let details = format!(
            "{}. Check your plan/account balance or switch models.",
            dedupe_adjacent_quota_word(&combined)
        );
        AcpErrorClassification {
            category: "quota".to_string(),
            headline,
            details,
            action_label: action_url.as_ref().map(|_| "Learn more".to_string()),
            action_url,
            can_select_another_model: true,
            retryable: false,
        }
    } else if (lower.contains("https:") || lower.contains("https"))
        && (lower.contains("googlecredentialprovider")
            || lower.contains("must use https")
            || lower.contains("require https"))
    {
        AcpErrorClassification {
            category: "network_tls".to_string(),
            headline: "HTTPS required for Google credential / MCP endpoint".to_string(),
            details: format!(
                "{}. Gemini CLI v0.74+ enforces https:// URLs on GoogleCredentialProvider MCP endpoints.",
                combined
            ),
            action_url,
            action_label: None,
            can_select_another_model: false,
            retryable: false,
        }
    } else if lower.contains("unable_to_verify_leaf_signature")
        || lower.contains("self_signed_cert_in_chain")
        || lower.contains("err_tls_cert_altname_invalid")
        || lower.contains("x509:")
        || lower.contains("sec_e_untrusted_root")
        || lower.contains("certificate verify failed")
        || lower.contains("tls: failed to verify")
        || lower.contains("unknown authority")
        || lower.contains("enetunreach")
        || lower.contains("ehostunreach")
    {
        AcpErrorClassification {
            category: "network_tls".to_string(),
            headline: "TLS certificate or network route error (non-retryable)".to_string(),
            details: format!(
                "{}. Verify NODE_EXTRA_CA_CERTS, HTTPS_PROXY / ALL_PROXY, corporate CA trust, or VPN connectivity.",
                combined
            ),
            action_url,
            action_label: None,
            can_select_another_model: false,
            retryable: false,
        }
    } else if (lower.contains("model")
        && (lower.contains("unavailable")
            || lower.contains("not available for your")
            || lower.contains("not enabled for your")
            || lower.contains("not found")
            || lower.contains("deprecated")
            || lower.contains("retired")))
        || lower.contains("model_not_found")
    {
        AcpErrorClassification {
            category: "model_unavailable".to_string(),
            headline: "Model unavailable for your account or license (non-retryable)".to_string(),
            details: format!(
                "{}. Select a different model in Workspace settings.",
                combined
            ),
            action_url,
            action_label: None,
            can_select_another_model: true,
            retryable: false,
        }
    } else if lower.contains("context deadline exceeded")
        || lower.contains("request timed out")
        || lower.contains("i/o timeout")
        || lower.contains("etimedout")
        || lower.contains("deadline_exceeded")
        || lower.contains("print-timeout")
    {
        AcpErrorClassification {
            category: "timeout".to_string(),
            headline: "Request timed out (retryable)".to_string(),
            details: format!(
                "{}. Check network/proxy latency and retry the request.",
                combined
            ),
            action_url,
            action_label: None,
            can_select_another_model: true,
            retryable: true,
        }
    } else if (lower.contains("sandbox")
        && (lower.contains("npx") || lower.contains("npm"))
        && (lower.contains("enoent") || lower.contains("not found") || lower.contains("not available")))
        || lower.contains("include_npm")
    {
        AcpErrorClassification {
            category: "sandbox_npm_missing".to_string(),
            headline: "Container sandbox missing global npm/npx (Gemini CLI v0.74+)".to_string(),
            details: format!(
                "{}. Extend the container with .gemini/sandbox.Dockerfile (in Workspace Settings) or rebuild with INCLUDE_NPM=true.",
                combined
            ),
            action_url,
            action_label: None,
            can_select_another_model: false,
            retryable: false,
        }
    } else if lower.contains("zero duration")
        || lower.contains("unsupported media")
        || lower.contains("invalid media")
        || (lower.contains("attachment") && lower.contains("limit"))
    {
        AcpErrorClassification {
            category: "generic".to_string(),
            headline: format!(
                "Media attachment rejected: {} (check format support, duration, and inline size limits)",
                combined
            ),
            details: String::new(),
            action_url,
            action_label: None,
            can_select_another_model: true,
            retryable: false,
        }
    } else {
        AcpErrorClassification {
            category: "generic".to_string(),
            headline: combined,
            details: String::new(),
            action_url,
            action_label: None,
            can_select_another_model: false,
            retryable: false,
        }
    }
}

/// Collapses repeated adjacent `quota` words (e.g. `"Pro Quota quota reached"` -> `"Pro Quota reached"`)
/// matching `agy 1.6.4` when a plan name already ends with "quota".
pub fn dedupe_adjacent_quota_word(text: &str) -> String {
    let mut out = Vec::new();
    let mut prev_was_quota = false;
    for token in text.split_whitespace() {
        let bare = token.trim_matches(|c: char| !c.is_alphanumeric()).to_ascii_lowercase();
        if bare == "quota" && prev_was_quota {
            continue;
        }
        prev_was_quota = bare == "quota";
        out.push(token);
    }
    out.join(" ")
}

fn format_quota_headline(lower: &str) -> String {
    if lower.contains("third-party quota") {
        "Third-party model quota reached".to_string()
    } else if lower.contains("run /upgrade")
        || lower.contains("upgrade to keep going")
        || lower.contains("plan-locked")
    {
        "Plan or quota limit reached".to_string()
    } else {
        "Quota or billing limit reached".to_string()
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

