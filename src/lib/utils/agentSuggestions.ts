/**
 * Pure helpers for AI-suggested custom agents (akbo-cli gating, scope resolution,
 * token estimate formatting, and SaveCustomAgentPayload construction).
 * Intentionally dependency-free so unit tests can execute directly under Node.js.
 */

export type AgentSaveScope = "workspace" | "global";

export interface SuggestedAgentDraft {
  name: string;
  description: string;
  rationale: string;
  recommendedScope: AgentSaveScope | string;
  model: string;
  tools: string[];
  subagent: boolean;
  mainAgent: boolean;
  commandExecutionPolicy?: string | null;
  body: string;
}

export interface SuggestWorkspaceAgentsResult {
  suggestions: SuggestedAgentDraft[];
  engine: string;
  modelUsed: string;
  akboSource: string;
  digestCharCount: number;
  digestPreview: string;
  existingAgentsCount: number;
  cacheFile?: string | null;
}

export interface AkboGateState {
  ready: boolean;
  sourceLabel: "standalone_cli" | "local_plugin" | "global_cli" | "missing";
  version?: string | null;
}

export const NATIVE_ANTIGRAVITY_AGENT_TOOLS = [
  "read_file",
  "edit_file",
  "write_file",
  "run_command",
  "manage_task",
  "search_web",
  "send_message",
] as const;

export function evaluateAkboGate(
  status?: {
    localInstalled: boolean;
    localVersion?: string | null;
    globalAkboAvailable: boolean;
    standaloneInstalled?: boolean;
    standaloneVersion?: string | null;
  } | null,
): AkboGateState {
  if (!status) {
    return { ready: false, sourceLabel: "missing", version: null };
  }
  if (status.standaloneInstalled) {
    return {
      ready: true,
      sourceLabel: "standalone_cli",
      version: status.standaloneVersion || null,
    };
  }
  if (status.localInstalled) {
    return {
      ready: true,
      sourceLabel: "local_plugin",
      version: status.localVersion || null,
    };
  }
  if (status.globalAkboAvailable) {
    return {
      ready: true,
      sourceLabel: "global_cli",
      version: null,
    };
  }
  return { ready: false, sourceLabel: "missing", version: null };
}

export function resolveSuggestedSaveScope(
  selectedScope: string | undefined,
  recommendedScope: string | undefined,
  hasActiveWorkspace: boolean,
): AgentSaveScope {
  if (!hasActiveWorkspace) {
    return "global";
  }
  const normalizedSelected = (selectedScope || "").trim().toLowerCase();
  if (normalizedSelected === "global" || normalizedSelected === "workspace") {
    return normalizedSelected;
  }
  return (recommendedScope || "").trim().toLowerCase() === "global" ? "global" : "workspace";
}

export function estimateApproxTokensFromChars(charCount: number): number {
  if (!Number.isFinite(charCount) || charCount <= 0) return 0;
  return Math.max(1, Math.ceil(charCount / 4));
}

export function buildSavePayloadFromSuggestion(
  draft: SuggestedAgentDraft,
  scope: AgentSaveScope,
  workspacePath: string | null,
) {
  const effectiveScope: AgentSaveScope = workspacePath ? scope : "global";
  return {
    scope: effectiveScope,
    workspacePath: effectiveScope === "workspace" ? workspacePath : null,
    name: draft.name.trim(),
    description: draft.description.trim(),
    body: draft.body.trim(),
    tools: draft.tools,
    model: draft.model && draft.model !== "inherit" ? draft.model.trim() : null,
    subagent: draft.subagent,
    mainAgent: draft.mainAgent,
    commandExecutionPolicy: draft.commandExecutionPolicy || null,
  };
}

const suggestionCacheByWorkspace = new Map<string, SuggestWorkspaceAgentsResult>();

function normalizeWorkspaceCacheKey(workspacePath: string | null | undefined): string {
  const norm = (workspacePath || "").trim().replace(/\\/g, "/").toLowerCase();
  if (norm.length > 3) {
    return norm.replace(/\/+$/, "");
  }
  return norm;
}

export function getCachedWorkspaceSuggestions(
  workspacePath: string | null | undefined,
): SuggestWorkspaceAgentsResult | null {
  const key = normalizeWorkspaceCacheKey(workspacePath);
  if (!key) return null;
  return suggestionCacheByWorkspace.get(key) || null;
}

export function setCachedWorkspaceSuggestions(
  workspacePath: string | null | undefined,
  result: SuggestWorkspaceAgentsResult,
): void {
  const key = normalizeWorkspaceCacheKey(workspacePath);
  if (!key) return;
  suggestionCacheByWorkspace.set(key, result);
}

export function clearCachedWorkspaceSuggestions(
  workspacePath: string | null | undefined,
): void {
  const key = normalizeWorkspaceCacheKey(workspacePath);
  if (!key) return;
  suggestionCacheByWorkspace.delete(key);
}
