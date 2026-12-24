/**
 * Pure model resolution, sanitization, and per-engine model persistence helpers.
 * Intentionally dependency-free so unit tests can execute directly under Node.js.
 */

const WORKSPACE_MODEL_MAP_PREFIX = "gemini_desktop_ws_model_map_";

/**
 * Returns whether a model string is compatible with the specified CLI engine.
 */
export function sanitizeModelForEngine(model: string | undefined, engine: string | undefined): string {
  const raw = (model || "").trim();
  if (!raw || raw.toLowerCase() === "auto") return "auto";

  const eng = (engine || "gemini").trim().toLowerCase();
  const lower = raw.toLowerCase();

  if (eng === "agy") {
    const isGeminiCliSpecific =
      lower.startsWith("gemini-2.5") ||
      lower.startsWith("gemini-1.5") ||
      lower.startsWith("gemini-3.5") ||
      lower.startsWith("gemini-3.1") ||
      lower.startsWith("gemini-3-") ||
      lower === "gemini-3.8-flash";
    return isGeminiCliSpecific ? "auto" : raw;
  }

  if (eng === "gemini") {
    const isAgySpecific =
      lower.startsWith("claude-") ||
      lower.startsWith("gpt-oss-") ||
      lower === "gemini-helium" ||
      lower.startsWith("gemini-helium-") ||
      lower === "gemini-4" ||
      lower.startsWith("gemini-4-") ||
      lower === "orchestrator" ||
      lower.endsWith("-high") ||
      lower.endsWith("-xhigh") ||
      lower.endsWith("-medium") ||
      lower.endsWith("-low") ||
      lower.endsWith("-max");
    return isAgySpecific ? "auto" : raw;
  }

  return raw;
}

/**
 * Computes human-readable effective model string shown in workspace headers and badges.
 */
export function getEffectiveModel(model: string | undefined, engine: string | undefined): string {
  const raw = (model || "").trim();
  if (!raw || raw.toLowerCase() === "auto") return "auto";
  const sanitized = sanitizeModelForEngine(raw, engine);
  return sanitized === "auto" && raw.toLowerCase() !== "auto" ? "auto (fallback)" : sanitized;
}

/**
 * Formats token context & output window numbers concisely (e.g. `1048576` -> `1049k ctx`,
 * or with output limit `1048576, 65536` -> `1049k ctx · 66k out`).
 */
export function formatContextLimitLabel(
  inputTokens?: number | null,
  outputTokens?: number | null,
): string {
  if (!inputTokens || inputTokens <= 0) return "";
  const base = `${Math.round(inputTokens / 1000)}k ctx`;
  if (outputTokens && outputTokens > 0) {
    return `${base} · ${Math.round(outputTokens / 1000)}k out`;
  }
  return base;
}

/**
 * Parses `/model`, `/model <name>`, or `/model set <name> [--persist]` commands (`Gemini CLI #30137`).
 */
export function parseSlashModelCommand(rawInput: string): {
  isModelCommand: boolean;
  requestedModel: string | null;
  invalidReason?: string;
} | null {
  const trimmed = rawInput.trim();
  const lower = trimmed.toLowerCase();
  if (lower === "/model") {
    return { isModelCommand: true, requestedModel: null };
  }
  if (!lower.startsWith("/model ") && !lower.startsWith("/model\t")) {
    return null;
  }
  const tokens = trimmed.slice(6).trim().split(/\s+/).filter(Boolean);
  if (tokens.length === 0) {
    return { isModelCommand: true, requestedModel: null };
  }
  const filtered = tokens.filter((t) => t !== "--persist" && t !== "-p");
  if (filtered[0]?.toLowerCase() === "set") {
    filtered.shift();
  }
  if (filtered.length === 0) {
    return {
      isModelCommand: true,
      requestedModel: null,
      invalidReason: "Usage: /model <model-id> (e.g., /model gemini-3.5-flash or /model auto)",
    };
  }
  if (filtered.length > 1 || !/^[a-zA-Z0-9._:/-]+$/.test(filtered[0])) {
    return {
      isModelCommand: true,
      requestedModel: null,
      invalidReason: `Invalid model identifier "${filtered.join(" ")}". Use a valid model ID such as gemini-3.5-flash or auto.`,
    };
  }
  return { isModelCommand: true, requestedModel: filtered[0] };
}

/**
 * Persists a workspace's chosen model per engine so switching CLIs preserves each engine's model choice.
 */
export function saveRememberedWorkspaceModel(workspaceId: string, engineId: string, model: string): void {
  if (typeof window === "undefined" || !workspaceId || !engineId) return;
  const trimmed = (model || "").trim();
  if (!trimmed) return;
  try {
    const key = `${WORKSPACE_MODEL_MAP_PREFIX}${workspaceId}`;
    const raw = localStorage.getItem(key);
    const map: Record<string, string> = raw ? JSON.parse(raw) : {};
    map[engineId] = trimmed;
    localStorage.setItem(key, JSON.stringify(map));
  } catch {
    // Ignore storage errors
  }
}

/**
 * Loads a previously saved model for `(workspaceId, engineId)`, if any.
 */
export function getRememberedWorkspaceModel(workspaceId: string, engineId: string): string | null {
  if (typeof window === "undefined" || !workspaceId || !engineId) return null;
  try {
    const raw = localStorage.getItem(`${WORKSPACE_MODEL_MAP_PREFIX}${workspaceId}`);
    if (!raw) return null;
    const map = JSON.parse(raw);
    const val = typeof map?.[engineId] === "string" ? map[engineId].trim() : "";
    return val || null;
  } catch {
    return null;
  }
}

/**
 * Compares a semver-like CLI version string against a minimum `major.minor.patch` tuple.
 */
export function isCliVersionAtLeast(
  rawVersion: string | null | undefined,
  minMajor: number,
  minMinor: number,
  minPatch: number,
): boolean {
  if (!rawVersion) return false;
  const match = rawVersion.trim().match(/(\d+)\.(\d+)\.(\d+)/);
  if (!match) return false;
  const major = Number(match[1]);
  const minor = Number(match[2]);
  const patch = Number(match[3]);
  if (major !== minMajor) return major > minMajor;
  if (minor !== minMinor) return minor > minMinor;
  return patch >= minPatch;
}

/**
 * Returns `true` when `/usage` should pass through to the active ACP session instead of
 * opening the local Diagnostics modal (supported natively by `agy acp` in v1.5.31+).
 */
export function supportsAcpUsageCommand(
  activeEngine: string | null | undefined,
  cliVersion: string | null | undefined,
  dynamicCommands: Array<{ name?: string | null }> | null | undefined,
): boolean {
  const dynList = dynamicCommands || [];
  const hasDynamicUsage = dynList.some(
    (d) => (d.name || "").replace(/^\//, "").trim().toLowerCase() === "usage",
  );
  if (hasDynamicUsage) return true;
  if ((activeEngine || "").trim().toLowerCase() !== "agy") return false;
  if (dynList.length > 0) return false;
  return isCliVersionAtLeast(cliVersion, 1, 5, 31);
}

/**
 * Returns built-in slash command IDs that should open local desktop UI panels/modals directly
 * rather than being forwarded as plain prompt text to the CLI runtime.
 */
export function getDirectModalSlashActionIds(acpUsageSupported: boolean): string[] {
  const base = [
    "settings",
    "setup",
    "quota",
    "mcp",
    "plugins",
    "agents",
    "templates",
    "rewind",
    "diff",
    "terminal",
    "doctor",
    "clear",
  ];
  return acpUsageSupported ? base : [...base, "usage"];
}

/**
 * Extracts a standalone direct-action slash command ID (e.g. `"/agents"`, `"/plugins"`, `"/mcp"`)
 * when a bare command is submitted so UI modals open locally instead of hitting the agent chat stream.
 */
export function resolveDirectSubmitSlashCommand(
  rawInput: string,
  acpUsageSupported: boolean,
): string | null {
  const trimmed = rawInput.trim();
  if (!trimmed.startsWith("/")) return null;
  const parts = trimmed.split(/\s+/);
  if (parts.length !== 1 || trimmed !== parts[0]) return null;
  const commandId = parts[0].replace(/^\//, "").toLowerCase();
  return getDirectModalSlashActionIds(acpUsageSupported).includes(commandId) ? commandId : null;
}

/**
 * Expands `/plan` and `/browser` prompts for engines without native built-in CLI slash handling
 * (`gemini`), while letting `agy` handle `/plan` and `/browser` natively.
 */
export function resolveDualEngineSlashPromptExpansion(
  rawPrompt: string,
  activeEngine: string | null | undefined,
): string | null {
  const eng = (activeEngine || "gemini").trim().toLowerCase();
  if (eng === "agy") return null;

  const trimmed = rawPrompt.trim();
  const lower = trimmed.toLowerCase();

  if (lower === "/plan" || lower.startsWith("/plan ")) {
    const taskBody = trimmed.slice(5).trim();
    return taskBody
      ? `Please enter planning mode: explore the relevant files, clarify key assumptions, and write a structured step-by-step implementation plan before making any edits.\n\nTask: ${taskBody}`
      : `Please analyze our current workspace context and outline a structured step-by-step implementation plan before making edits.`;
  }

  if (lower === "/browser" || lower.startsWith("/browser ")) {
    const taskBody = trimmed.slice(8).trim();
    return taskBody
      ? `[Browser Task] Use available browser MCP tools (such as Playwright or Chrome DevTools MCP) to execute and verify this browser task, reporting console/network issues and observations:\n\n${taskBody}`
      : `Inspect what browser MCP tools (Playwright or Chrome DevTools MCP) are available in this session and report readiness.`;
  }

  return null;
}

const GREETING_TITLE_STOPWORDS = new Set([
  "hi",
  "hii",
  "hello",
  "hey",
  "hiya",
  "howdy",
  "yo",
  "sup",
  "gm",
  "gn",
  "good morning",
  "good afternoon",
  "good evening",
  "good night",
  "thanks",
  "thank you",
  "thx",
  "ty",
  "ok",
  "okay",
  "k",
  "kk",
  "sure",
  "cool",
  "nice",
  "great",
  "awesome",
  "yes",
  "yep",
  "yup",
  "no",
  "nope",
  "bye",
  "goodbye",
  "see ya",
  "test",
  "testing",
  "ping",
]);

/**
 * Returns `false` for greetings, brief pleasantries, or single non-code words without attachments
 * so sessions stay untitled until a substantive message arrives (`agy 1.6.3` alignment).
 */
export function shouldAutoTitleFromPrompt(rawPrompt: string, hasAttachments: boolean): boolean {
  if (hasAttachments) return true;
  const normalized = (rawPrompt || "")
    .trim()
    .toLowerCase()
    .replace(/[!.,?]+$/g, "")
    .replace(/\s+/g, " ");
  if (!normalized) return false;
  if (GREETING_TITLE_STOPWORDS.has(normalized)) return false;

  const words = normalized.split(" ").filter(Boolean);
  if (words.length === 1) {
    const token = words[0];
    // Allow single code/path/symbol tokens (e.g., `useEffect`, `src/main.rs`, `ERR_TIMED_OUT`, `v1.6.3`)
    const looksLikeCode = /[\/\\._:=()[\]{}<>#@`-]/.test(token) || /\d/.test(token);
    if (!looksLikeCode) return false;
  }
  return true;
}

/**
 * Extracts the coarse model family identifier (e.g. `gemini-helium-xhigh` -> `gemini-helium`,
 * `claude-sonnet-4-6` -> `claude-sonnet`, `gpt-oss-120b-medium` -> `gpt-oss`).
 */
export function getModelFamilyKey(modelId: string | undefined | null): string {
  const raw = (modelId || "").trim().toLowerCase();
  if (!raw || raw === "auto") return "auto";
  if (raw === "orchestrator" || raw.startsWith("orchestrator-")) return "orchestrator";
  const withoutEffort = raw.replace(/-(?:none|low|medium|high|xhigh|max)$/, "");
  if (withoutEffort.startsWith("claude-sonnet")) return "claude-sonnet";
  if (withoutEffort.startsWith("claude-opus")) return "claude-opus";
  if (withoutEffort.startsWith("claude-haiku")) return "claude-haiku";
  if (withoutEffort.startsWith("gpt-oss")) return "gpt-oss";
  if (withoutEffort.startsWith("gemini-helium")) return "gemini-helium";
  const gMatch = withoutEffort.match(/^(gemini-[0-9]+(?:\.[0-9]+)?-[a-z]+)/);
  if (gMatch) return gMatch[1];
  return withoutEffort;
}

/**
 * Returns `true` when at least one alternate selectable model family exists beyond `currentModel`,
 * mirroring `agy 1.6.4` hiding "Switch model" in quota recovery menus when none is available.
 * Returns `true` if `modelGroups` is empty (catalog not loaded yet).
 */
export function hasAlternateModelFamily(
  modelGroups: Array<{ options?: Array<{ value?: string }> }> | undefined | null,
  currentModel: string | undefined | null,
): boolean {
  if (!Array.isArray(modelGroups) || modelGroups.length === 0) return true;
  const families = new Set<string>();
  for (const g of modelGroups) {
    for (const opt of g.options || []) {
      const fam = getModelFamilyKey(opt.value);
      if (fam && fam !== "auto") {
        families.add(fam);
      }
    }
  }
  if (families.size === 0) return true;
  const currentFamily = getModelFamilyKey(currentModel);
  if (!currentFamily || currentFamily === "auto") {
    return families.size > 1;
  }
  for (const fam of families) {
    if (fam !== currentFamily) return true;
  }
  return false;
}
