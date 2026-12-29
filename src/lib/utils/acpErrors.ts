import type { AcpErrorNotice } from "#lib/types.ts";

export function isSafeHttpsUrl(raw: unknown): raw is string {
  if (typeof raw !== "string") return false;
  const trimmed = raw.trim();
  return trimmed.startsWith("https://") && trimmed.length > "https://".length;
}

export function dedupeAdjacentQuotaWord(text: string): string {
  return text.replace(/\b(quota)\s+quota\b/gi, "$1");
}

export function extractSafeHttpsUrlFromText(text: string): string | undefined {
  for (const token of text.split(/\s+/)) {
    const cleaned = token.replace(/^[<(\["'`]+|[>)\]"'`,.;]+$/g, "");
    if (isSafeHttpsUrl(cleaned)) {
      return cleaned;
    }
  }
  return undefined;
}

/**
 * Normalizes an incoming `acp-error` Tauri event payload into a structured banner notice
 * matching antigravity-cli v1.5.23–v1.5.25 error guidance (5h quota, prepaid credits, HTTP 403 appeal, reasoning limits).
 */
export function parseAcpErrorNotice(payload: any): AcpErrorNotice {
  const info = payload?.errorInfo && typeof payload.errorInfo === "object" ? payload.errorInfo : null;
  const friendlyMsg = String(
    payload?.friendlyMessage ||
      payload?.error?.message ||
      payload?.message ||
      (typeof payload === "string" ? payload : JSON.stringify(payload || "Unknown ACP error"))
  ).trim();

  if (info) {
    const category = String(info.category || "generic") as AcpErrorNotice["category"];
    const headline = String(info.headline || friendlyMsg).trim() || "Request Failed";
    const details = typeof info.details === "string" ? info.details.trim() : "";
    const rawUrl = isSafeHttpsUrl(info.actionUrl)
      ? info.actionUrl.trim()
      : extractSafeHttpsUrlFromText(`${headline} ${details} ${friendlyMsg}`);
    return {
      category,
      headline: dedupeAdjacentQuotaWord(headline),
      details: dedupeAdjacentQuotaWord(details),
      actionUrl: rawUrl,
      actionLabel:
        typeof info.actionLabel === "string" && info.actionLabel.trim()
          ? info.actionLabel.trim()
          : rawUrl
            ? category === "forbidden_tos"
              ? "Open Appeal / Account Link"
              : "Learn more"
            : undefined,
      canSelectAnotherModel: Boolean(info.canSelectAnotherModel),
      retryable: Boolean(info.retryable),
    };
  }

  const lower = friendlyMsg.toLowerCase();
  const actionUrl = extractSafeHttpsUrlFromText(friendlyMsg);

  if (
    lower.includes("prepaid") &&
    (lower.includes("empty") ||
      lower.includes("insufficient") ||
      lower.includes("exhausted") ||
      lower.includes("wallet") ||
      lower.includes("balance") ||
      lower.includes("402"))
  ) {
    return {
      category: "prepaid_empty",
      headline: "Organization prepaid AI credits are empty",
      details: friendlyMsg,
      actionUrl,
      actionLabel: actionUrl ? "Learn more" : undefined,
      canSelectAnotherModel: true,
    };
  }

  if (
    lower.includes("5-hour") ||
    lower.includes("5 hour") ||
    lower.includes("usage limit") ||
    lower.includes("quota") ||
    lower.includes("402")
  ) {
    const isRolling = lower.includes("5-hour") || lower.includes("5 hour") || lower.includes("usage limit");
    return {
      category: isRolling ? "rolling_quota" : "quota",
      headline: isRolling
        ? "5-hour usage limit reached"
        : lower.includes("third-party quota")
          ? "Third-party model quota reached"
          : "Quota or billing limit reached",
      details: dedupeAdjacentQuotaWord(friendlyMsg),
      actionUrl,
      actionLabel: actionUrl ? "Learn more" : undefined,
      canSelectAnotherModel: true,
    };
  }

  if (
    lower.includes("organization policy") ||
    lower.includes("org policy") ||
    (lower.includes("paid billing account") && lower.includes("region"))
  ) {
    return {
      category: "forbidden_tos",
      headline: "Model blocked by organization policy or billing region",
      details: friendlyMsg,
      actionUrl,
      actionLabel: actionUrl ? "Learn more" : undefined,
      canSelectAnotherModel: true,
      retryable: false,
    };
  }

  if (lower.includes("403") || lower.includes("forbidden") || lower.includes("suspended") || lower.includes("terms of service")) {
    return {
      category: "forbidden_tos",
      headline: "Access forbidden or account suspended (HTTP 403)",
      details: friendlyMsg,
      actionUrl,
      actionLabel: actionUrl ? "Open Appeal / Account Link" : undefined,
      canSelectAnotherModel: false,
      retryable: false,
    };
  }

  if ((lower.includes("reasoning") && lower.includes("output")) || lower.includes("max_output_tokens")) {
    return {
      category: "reasoning_output_limit",
      headline: "Reasoning and output token limit reached",
      details: friendlyMsg,
      canSelectAnotherModel: true,
    };
  }

  if (
    lower.includes("invalid google_cloud_location") ||
    (lower.includes("google_cloud_location") && (lower.includes("missing") || lower.includes("not set") || lower.includes("must be a valid")))
  ) {
    return {
      category: "auth_required",
      headline: "Invalid or missing Vertex AI region (GOOGLE_CLOUD_LOCATION)",
      details: friendlyMsg,
      actionUrl,
      actionLabel: actionUrl ? "Learn more" : undefined,
      canSelectAnotherModel: false,
    };
  }

  if (
    lower.includes("unable_to_verify_leaf_signature") ||
    lower.includes("self_signed_cert_in_chain") ||
    lower.includes("err_tls_cert_altname_invalid") ||
    lower.includes("x509:") ||
    lower.includes("sec_e_untrusted_root") ||
    lower.includes("certificate verify failed") ||
    lower.includes("tls: failed to verify") ||
    lower.includes("unknown authority") ||
    lower.includes("enetunreach") ||
    lower.includes("ehostunreach") ||
    ((lower.includes("must use https") || lower.includes("require https")) && lower.includes("googlecredentialprovider"))
  ) {
    return {
      category: "network_tls",
      headline: "TLS certificate, HTTPS, or network route error (non-retryable)",
      details: friendlyMsg,
      actionUrl,
      actionLabel: actionUrl ? "Learn more" : undefined,
      canSelectAnotherModel: false,
      retryable: false,
    };
  }

  if (
    (lower.includes("model") &&
      (lower.includes("unavailable") ||
        lower.includes("not available for your") ||
        lower.includes("not enabled for your") ||
        lower.includes("not found") ||
        lower.includes("deprecated") ||
        lower.includes("retired"))) ||
    lower.includes("model_not_found")
  ) {
    return {
      category: "model_unavailable",
      headline: "Model unavailable for your account or license (non-retryable)",
      details: friendlyMsg,
      actionUrl,
      actionLabel: actionUrl ? "Learn more" : undefined,
      canSelectAnotherModel: true,
      retryable: false,
    };
  }

  if (
    lower.includes("context deadline exceeded") ||
    lower.includes("request timed out") ||
    lower.includes("i/o timeout") ||
    lower.includes("etimedout") ||
    lower.includes("deadline_exceeded") ||
    lower.includes("print-timeout")
  ) {
    return {
      category: "timeout",
      headline: "Request timed out (retryable)",
      details: friendlyMsg,
      actionUrl,
      actionLabel: actionUrl ? "Learn more" : undefined,
      canSelectAnotherModel: true,
      retryable: true,
    };
  }

  if (
    (lower.includes("sandbox") &&
      (lower.includes("npx") || lower.includes("npm")) &&
      (lower.includes("enoent") || lower.includes("not found") || lower.includes("not available"))) ||
    lower.includes("include_npm")
  ) {
    return {
      category: "sandbox_npm_missing",
      headline: "Container sandbox missing global npm/npx (Gemini CLI v0.74+)",
      details: `${friendlyMsg}. Create .gemini/sandbox.Dockerfile in Workspace Settings or rebuild with INCLUDE_NPM=true.`,
      actionUrl,
      actionLabel: actionUrl ? "Learn more" : undefined,
      canSelectAnotherModel: false,
    };
  }

  return {
    category: "generic",
    headline: friendlyMsg || "ACP Error",
    details: "",
    actionUrl,
    actionLabel: actionUrl ? "Learn more" : undefined,
    canSelectAnotherModel: false,
  };
}
