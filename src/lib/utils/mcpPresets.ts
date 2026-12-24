export const PINNED_AKBO_CLI_VERSION = "3.7.0";

export interface McpPreset {
  id: string;
  label: string;
  description: string;
  icon: string;
  config: {
    key: string;
    command: string;
    args: string[];
    env: Record<string, string>;
    cwd?: string;
  };
}

/**
 * Returns true when an offline plugin-local akbo-cli install exists at an older/different version than expected.
 */
export function isAkboCliVersionOutdated(
  status?: { localInstalled: boolean; localVersion?: string | null } | null,
  expectedVersion: string = PINNED_AKBO_CLI_VERSION,
): boolean {
  if (!status?.localInstalled || !status.localVersion) return false;
  return status.localVersion.trim() !== expectedVersion;
}

/**
 * Builds the 1-click MCP server presets list for `McpModal.svelte`.
 */
export function buildMcpPresets(workspacePath?: string): McpPreset[] {
  return [
    {
      id: "chrome-devtools",
      label: "Chrome DevTools",
      description:
        "Inspect live Chrome v144+ tabs, console/network & performance traces (enable chrome://inspect/#remote-debugging)",
      icon: "🌐",
      config: {
        key: "chrome-devtools",
        command: "npx",
        args: ["-y", "chrome-devtools-mcp@latest"],
        env: {},
      },
    },
    {
      id: "playwright",
      label: "Playwright Browser",
      description: "Headless/headed browser automation, screenshots, and DOM inspection",
      icon: "🎭",
      config: {
        key: "playwright",
        command: "npx",
        args: ["-y", "@playwright/mcp@latest"],
        env: {},
      },
    },
    {
      id: "github-docker",
      label: "GitHub (Docker)",
      description: "Official GitHub MCP server running inside Docker",
      icon: "🐙",
      config: {
        key: "github",
        command: "docker",
        args: [
          "run",
          "-i",
          "--rm",
          "-e",
          "GITHUB_PERSONAL_ACCESS_TOKEN",
          "ghcr.io/github/github-mcp-server:latest",
        ],
        env: {
          GITHUB_PERSONAL_ACCESS_TOKEN: "${GITHUB_PERSONAL_ACCESS_TOKEN}",
        },
      },
    },
    {
      id: "filesystem",
      label: "Local Filesystem",
      description: "Secure local directory access for Gemini CLI",
      icon: "📁",
      config: {
        key: "filesystem",
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-filesystem", workspacePath || "C:\\projects"],
        env: {},
      },
    },
    {
      id: "memory",
      label: "Knowledge Graph Memory",
      description: "Persistent memory & entities graph across sessions",
      icon: "🧠",
      config: {
        key: "memory",
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-memory"],
        env: {},
      },
    },
    {
      id: "akbo",
      label: "AKBO AI Knowledge & Dreaming",
      description: "Codebase Knowledge Graph, runtime observations, and out-of-band memory consolidation",
      icon: "🌙",
      config: {
        key: "akbo",
        command: "npx",
        args: ["-y", `akbo-cli@${PINNED_AKBO_CLI_VERSION}`, "mcp"],
        env: {},
      },
    },
    {
      id: "postgres",
      label: "PostgreSQL Database",
      description: "Inspect schema, run read-only queries on Postgres",
      icon: "🐘",
      config: {
        key: "postgres",
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-postgres", "postgresql://localhost/mydb"],
        env: {},
      },
    },
    {
      id: "azure-devops",
      label: "Azure DevOps (MCP)",
      description: "Work items, PRs, pipelines, and git repos in Azure DevOps",
      icon: "☁️",
      config: {
        key: "azure-devops",
        command: "npx",
        args: ["-y", "@azure-devops/mcp", "--organization", "https://dev.azure.com/YOUR_ORG"],
        env: {
          AZURE_DEVOPS_EXT_PAT: "${AZURE_DEVOPS_EXT_PAT}",
        },
      },
    },
    {
      id: "brave-search",
      label: "Brave Web Search",
      description: "Real-time web search capabilities via Brave Search API",
      icon: "🔍",
      config: {
        key: "brave-search",
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-brave-search"],
        env: {
          BRAVE_API_KEY: "${BRAVE_API_KEY}",
        },
      },
    },
  ];
}

export interface McpHttpUrlValidationResult {
  isValid: boolean;
  error?: string;
  warnings: string[];
}

const MCP_FORBIDDEN_FRAMING_HEADERS = new Set([
  "host",
  "content-length",
  "transfer-encoding",
  "connection",
  "keep-alive",
  "te",
  "trailer",
  "upgrade",
  "proxy-connection",
]);

/**
 * Validates an MCP Streamable HTTP / SSE URL against Gemini CLI v0.74+ and `agy 1.6.4+`
 * canonical URL rules without ever echoing raw credentialed URLs in error messages.
 */
export function validateMcpHttpUrl(rawUrl: string): McpHttpUrlValidationResult {
  const trimmed = (rawUrl || "").trim();
  if (!trimmed) {
    return { isValid: false, error: "HTTP/SSE Server URL cannot be empty.", warnings: [] };
  }
  if (/[\s\u0000-\u001f\u007f]/.test(trimmed)) {
    return {
      isValid: false,
      error: "MCP server URL must not contain whitespace or control characters (rejected by agy 1.6.4+).",
      warnings: [],
    };
  }
  const lower = trimmed.toLowerCase();
  const isHttp = lower.startsWith("http://");
  const isHttps = lower.startsWith("https://");
  if (!isHttp && !isHttps) {
    return {
      isValid: false,
      error: "MCP server URL must start with https:// or http:// (rejected by agy 1.6.4+).",
      warnings: [],
    };
  }

  const schemeLen = isHttps ? "https://".length : "http://".length;
  const rest = trimmed.slice(schemeLen);
  const authority = rest.split(/[/?#]/, 1)[0] || "";
  if (!authority) {
    return {
      isValid: false,
      error: "MCP server URL is missing a hostname (rejected by agy 1.6.4+).",
      warnings: [],
    };
  }
  if (authority.includes("@")) {
    return {
      isValid: false,
      error: "MCP server URL must not contain embedded credentials (rejected by agy 1.6.4+).",
      warnings: [],
    };
  }

  let host = "";
  let portPart: string | null = null;
  if (authority.startsWith("[")) {
    const closeIdx = authority.indexOf("]");
    if (closeIdx <= 1) {
      return {
        isValid: false,
        error: "MCP server URL contains an invalid IPv6 host literal (rejected by agy 1.6.4+).",
        warnings: [],
      };
    }
    host = authority.slice(1, closeIdx);
    const tail = authority.slice(closeIdx + 1);
    if (tail.startsWith(":")) {
      portPart = tail.slice(1);
    } else if (tail.length > 0) {
      return {
        isValid: false,
        error: "MCP server URL contains an invalid authority segment (rejected by agy 1.6.4+).",
        warnings: [],
      };
    }
  } else {
    const colonIdx = authority.lastIndexOf(":");
    if (colonIdx !== -1) {
      host = authority.slice(0, colonIdx);
      portPart = authority.slice(colonIdx + 1);
    } else {
      host = authority;
    }
  }

  if (!host) {
    return {
      isValid: false,
      error: "MCP server URL is missing a hostname (rejected by agy 1.6.4+).",
      warnings: [],
    };
  }
  if (/[^\x00-\x7f]/.test(host)) {
    return {
      isValid: false,
      error: "MCP server URL hostname must use ASCII / punycode (rejected by agy 1.6.4+).",
      warnings: [],
    };
  }
  if (portPart !== null) {
    if (!portPart) {
      return {
        isValid: false,
        error: "MCP server URL has an empty trailing port (rejected by agy 1.6.4+).",
        warnings: [],
      };
    }
    if (!/^\d+$/.test(portPart) || Number(portPart) < 1 || Number(portPart) > 65535) {
      return {
        isValid: false,
        error: "MCP server URL port must be an integer between 1 and 65535.",
        warnings: [],
      };
    }
  }

  const warnings: string[] = [];
  const hostLower = host.toLowerCase();
  if (isHttp && hostLower !== "localhost" && hostLower !== "127.0.0.1" && hostLower !== "::1") {
    warnings.push(
      "Non-local http:// endpoints are blocked by Google credential providers (Gemini CLI v0.74+) and agy 1.6.4+ OAuth HTTPS downgrade protection. Prefer https://."
    );
  }

  return { isValid: true, warnings };
}

/**
 * Flags HTTP header rows that `agy 1.6.4+` drops or rejects (framing/hop-by-hop headers,
 * invalid header names/control characters, or oversized values over 8 KB).
 */
export function findInvalidMcpHeaders(headers: { key: string; value: string }[]): string[] {
  const warnings: string[] = [];
  for (const row of headers) {
    const k = (row.key || "").trim();
    if (!k) continue;
    const v = row.value ?? "";
    const kLower = k.toLowerCase();
    if (MCP_FORBIDDEN_FRAMING_HEADERS.has(kLower)) {
      warnings.push(`Header "${k}" is an HTTP framing/hop-by-hop header and will be dropped by agy 1.6.4+.`);
      continue;
    }
    if (!/^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/.test(k)) {
      warnings.push(`Header name "${k}" contains invalid characters and will be dropped by agy 1.6.4+.`);
      continue;
    }
    if (/[\r\n\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(v)) {
      warnings.push(`Header "${k}" contains control characters or newlines and will be dropped by agy 1.6.4+.`);
      continue;
    }
    if (v.length > 8192) {
      warnings.push(`Header "${k}" exceeds 8192 bytes and will be dropped by agy 1.6.4+.`);
    }
  }
  return warnings;
}
