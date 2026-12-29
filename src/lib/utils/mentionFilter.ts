import type {
  AttachmentItem,
  AgyAgentPersona,
  ContextRuleItem,
  MentionOption,
  SessionMentionMatch,
  TerminalContextSnippet,
  WorkspaceFileEntry,
} from "#lib/types.ts";

export const MAX_TERMINAL_ATTACH_BYTES = 8192;

/**
 * Computes a subsequence fuzzy match score for `query` inside `target`.
 * Returns `-1` when characters of `query` do not appear in order.
 */
export function fuzzySubsequenceScore(rawQuery: string, rawTarget: string): number {
  const q = rawQuery.trim().toLowerCase();
  const t = rawTarget.toLowerCase();
  if (!q) return 0;
  if (!t) return -1;

  const exactIdx = t.indexOf(q);
  if (exactIdx !== -1) {
    const baseNameIdx = t.lastIndexOf("/");
    const startsBase = exactIdx === 0 || exactIdx === baseNameIdx + 1;
    return 1000 + (startsBase ? 200 : 0) - exactIdx - (t.length - q.length) * 0.1;
  }

  let qi = 0;
  let score = 0;
  let prevMatchIdx = -2;
  for (let ti = 0; ti < t.length && qi < q.length; ti++) {
    if (t[ti] === q[qi]) {
      const isBoundary = ti === 0 || "/\\._-: ".includes(t[ti - 1]);
      if (ti === prevMatchIdx + 1) {
        score += 18;
      } else if (isBoundary) {
        score += 14;
      } else {
        score += 6;
      }
      prevMatchIdx = ti;
      qi++;
    }
  }

  if (qi < q.length) return -1;
  return score - t.length * 0.05;
}

/**
 * Validates that a user-provided URL is strictly `http://` or `https://` without embedded credentials.
 */
export function isSafeAttachUrl(rawUrl: string): boolean {
  const trimmed = (rawUrl || "").trim();
  if (!trimmed || /[\s\u0000-\u001f\u007f]/.test(trimmed)) return false;
  try {
    const parsed = new URL(trimmed);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return false;
    if (!parsed.hostname) return false;
    if (parsed.username || parsed.password) return false;
    return true;
  } catch {
    return false;
  }
}

/**
 * Normalizes a pasted/typed URL (expanding bare `localhost:port` to `http://localhost:port`)
 * and rejects unsafe schemes or malformed hosts.
 */
export function normalizeAttachUrl(rawInput: string): string | null {
  const trimmed = (rawInput || "").trim();
  if (!trimmed) return null;
  let candidate = trimmed;
  if (/^(localhost|127\.0\.0\.1)(:\d+)?(\/.*)?$/i.test(candidate)) {
    candidate = `http://${candidate}`;
  }
  return isSafeHttpUrlInternal(candidate) ? candidate : null;
}

function isSafeHttpUrlInternal(url: string): boolean {
  return isSafeAttachUrl(url);
}

/**
 * Truncates terminal text to a safe 8 KB tail cap so large logs fit comfortably in prompt context.
 */
export function truncateTerminalContext(rawText: string, maxBytes = MAX_TERMINAL_ATTACH_BYTES): string {
  const normalized = (rawText || "").trim();
  if (!normalized) return "";
  if (normalized.length <= maxBytes) return normalized;
  return `...[truncated older terminal output]\n${normalized.slice(-maxBytes)}`;
}

export interface BuildMentionOptionsParams {
  query: string;
  workspaceFiles: WorkspaceFileEntry[];
  rules: ContextRuleItem[];
  sessions: SessionMentionMatch[];
  agents: AgyAgentPersona[];
  terminalSnippets: TerminalContextSnippet[];
  gitOptions: MentionOption[];
  maxResults?: number;
}

const BROWSE_CATEGORIES: MentionOption[] = [
  {
    id: "cat-rules",
    label: "@rules:",
    insertText: "@rules:",
    title: "Rules",
    subtitle: "Attach workspace, global, or plugin rules (AGENTS.md, .agents/rules)",
    kind: "category",
    keepOpen: true,
  },
  {
    id: "cat-conversation",
    label: "@conversation:",
    insertText: "@conversation:",
    title: "Conversation",
    subtitle: "Reference a past conversation by title or message content",
    kind: "category",
    keepOpen: true,
  },
  {
    id: "cat-terminal",
    label: "@terminal:",
    insertText: "@terminal:",
    title: "Terminal",
    subtitle: "Attach recent command output from the integrated terminal",
    kind: "category",
    keepOpen: true,
  },
  {
    id: "cat-agent",
    label: "@agent:",
    insertText: "@agent:",
    title: "Agents",
    subtitle: "Reference a custom agent persona (.agents/agents)",
    kind: "category",
    keepOpen: true,
  },
];

function ruleToMentionOption(rule: ContextRuleItem): MentionOption {
  const scopeTag = rule.scope === "workspace" ? "Workspace" : rule.scope === "global" ? "Global" : "Plugin";
  const triggerTag = rule.trigger ? ` • ${rule.trigger}` : "";
  return {
    id: `rule-${rule.id}`,
    label: `@rules:${rule.name}`,
    insertText: `@rules:${rule.name} `,
    title: rule.name,
    subtitle: `${scopeTag}${triggerTag} — ${rule.preview || rule.filePath}`,
    kind: "rule",
    attachItem: {
      name: `rule:${rule.name}`,
      path: rule.filePath,
      kind: "rule",
      subtitle: `${scopeTag} rule (${rule.filePath})`,
      contextContent: rule.content,
    },
  };
}

function sessionToMentionOption(sess: SessionMentionMatch): MentionOption {
  const title = sess.title || "Untitled Conversation";
  return {
    id: `conv-${sess.sessionId}`,
    label: `@conversation:${title}`,
    insertText: `@conversation:${title} `,
    title,
    subtitle: sess.snippet || `Session ${sess.sessionId}`,
    kind: "conversation",
    attachItem: {
      name: `chat:${title}`,
      path: sess.sessionId,
      kind: "conversation",
      subtitle: sess.snippet || title,
    },
  };
}

function terminalSnippetToMentionOption(snip: TerminalContextSnippet): MentionOption {
  const cmdLabel = snip.command.length > 42 ? `${snip.command.slice(0, 39)}...` : snip.command;
  return {
    id: `term-${snip.id}`,
    label: `@terminal:${cmdLabel}`,
    insertText: `@terminal:${cmdLabel} `,
    title: `terminal: ${cmdLabel}`,
    subtitle: `exit ${snip.exitCode} • ${snip.timestamp}`,
    kind: "terminal",
    attachItem: {
      name: `terminal:${cmdLabel}`,
      path: `terminal:${snip.id}`,
      kind: "terminal",
      subtitle: `Command: ${snip.command} (exit ${snip.exitCode})`,
      contextContent: truncateTerminalContext(snip.content),
    },
  };
}

function agentToMentionOption(agent: AgyAgentPersona): MentionOption {
  const scopeTag = agent.scope ? `${agent.scope}` : "agent";
  return {
    id: `agent-${agent.name}`,
    label: `@agent:${agent.name}`,
    insertText: `@agent:${agent.name} `,
    title: agent.name,
    subtitle: agent.description || `${scopeTag} persona`,
    kind: "agent",
    attachItem: {
      name: `agent:${agent.name}`,
      path: agent.filePath || agent.name,
      kind: "agent",
      subtitle: agent.description || `${scopeTag} persona`,
      contextContent: agent.body || agent.description || undefined,
    },
  };
}

/**
 * Resolves ranked `@` mention candidates across browse categories, rules, past conversations,
 * terminal output, custom agents, git presets, and fuzzy-matched workspace files/folders.
 */
export function buildMentionOptions(params: BuildMentionOptionsParams): MentionOption[] {
  const maxResults = params.maxResults ?? 25;
  const rawQuery = (params.query || "").trim();
  const qLower = rawQuery.toLowerCase();

  // Scoped prefixes: @rules:, @conversation:, @terminal:, @agent:, @git:
  if (qLower.startsWith("rules:") || qLower.startsWith("rule:")) {
    const sub = qLower.replace(/^rules?:/, "").trim();
    return params.rules
      .map((r) => ({
        item: r,
        score: sub
          ? Math.max(
              fuzzySubsequenceScore(sub, r.name),
              fuzzySubsequenceScore(sub, r.description || ""),
              fuzzySubsequenceScore(sub, r.filePath),
            )
          : 0,
      }))
      .filter((x) => x.score >= 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, maxResults)
      .map((x) => ruleToMentionOption(x.item));
  }

  if (qLower.startsWith("conversation:") || qLower.startsWith("conv:") || qLower.startsWith("chat:")) {
    return params.sessions.slice(0, maxResults).map(sessionToMentionOption);
  }

  if (qLower === "terminal" || qLower.startsWith("terminal:")) {
    const sub = qLower.replace(/^terminal:?/, "").trim();
    const filtered = params.terminalSnippets.filter(
      (s) => !sub || fuzzySubsequenceScore(sub, s.command) >= 0 || s.content.toLowerCase().includes(sub),
    );
    if (filtered.length === 0) {
      return [
        {
          id: "term-empty",
          label: "@terminal",
          insertText: "@terminal",
          title: "No terminal output yet",
          subtitle: "Run a command in the Terminal Drawer (Ctrl+`) first to attach output",
          kind: "terminal",
          keepOpen: false,
        },
      ];
    }
    return filtered.slice(0, maxResults).map(terminalSnippetToMentionOption);
  }

  if (qLower.startsWith("agent:") || qLower.startsWith("agents:")) {
    const sub = qLower.replace(/^agents?:/, "").trim();
    return params.agents
      .map((a) => ({
        item: a,
        score: sub
          ? Math.max(fuzzySubsequenceScore(sub, a.name), fuzzySubsequenceScore(sub, a.description || ""))
          : 0,
      }))
      .filter((x) => x.score >= 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, maxResults)
      .map((x) => agentToMentionOption(x.item));
  }

  if (qLower.startsWith("git:")) {
    return params.gitOptions.filter(
      (opt) =>
        opt.label.toLowerCase().includes(qLower) || opt.subtitle.toLowerCase().includes(qLower),
    );
  }

  const results: MentionOption[] = [];

  // Bare "@": show browse categories first, then git & top workspace entries
  if (!qLower) {
    results.push(...BROWSE_CATEGORIES);
    results.push(...params.gitOptions);
    for (const f of params.workspaceFiles) {
      if (results.length >= maxResults) break;
      const relPath = f.relative_path.replace(/\\/g, "/");
      const label = f.is_dir ? `@${relPath}/` : `@${relPath}`;
      results.push({
        id: `file-${relPath}`,
        label,
        insertText: label + " ",
        title: f.name + (f.is_dir ? "/" : ""),
        subtitle: relPath + (f.is_dir ? "/" : ""),
        kind: f.is_dir ? "directory" : "file",
      });
    }
    return results.slice(0, maxResults);
  }

  // Querying across categories, git, rules, agents, and fuzzy-matched files/folders
  for (const cat of BROWSE_CATEGORIES) {
    if (
      cat.title.toLowerCase().includes(qLower) ||
      cat.label.toLowerCase().includes(qLower)
    ) {
      results.push(cat);
    }
  }

  for (const opt of params.gitOptions) {
    if (
      opt.label.toLowerCase().includes(qLower) ||
      opt.subtitle.toLowerCase().includes(qLower)
    ) {
      results.push(opt);
    }
  }

  const matchedRules = params.rules
    .map((r) => ({ r, score: fuzzySubsequenceScore(qLower, r.name) }))
    .filter((x) => x.score >= 0)
    .sort((a, b) => b.score - a.score)
    .slice(0, 4)
    .map((x) => ruleToMentionOption(x.r));
  results.push(...matchedRules);

  const matchedAgents = params.agents
    .map((a) => ({ a, score: fuzzySubsequenceScore(qLower, a.name) }))
    .filter((x) => x.score >= 0)
    .sort((a, b) => b.score - a.score)
    .slice(0, 3)
    .map((x) => agentToMentionOption(x.a));
  results.push(...matchedAgents);

  const remainingSlots = Math.max(0, maxResults - results.length);
  if (remainingSlots > 0 && params.workspaceFiles.length > 0) {
    const scoredFiles: { entry: WorkspaceFileEntry; relPath: string; score: number }[] = [];
    for (const f of params.workspaceFiles) {
      const relPath = f.relative_path.replace(/\\/g, "/");
      const nameScore = fuzzySubsequenceScore(qLower, f.name);
      const pathScore = fuzzySubsequenceScore(qLower, relPath);
      const best = Math.max(nameScore >= 0 ? nameScore + 50 : -1, pathScore);
      if (best >= 0) {
        scoredFiles.push({ entry: f, relPath, score: best });
      }
    }
    scoredFiles.sort((a, b) => b.score - a.score || a.relPath.localeCompare(b.relPath));
    for (const { entry, relPath } of scoredFiles.slice(0, remainingSlots)) {
      const label = entry.is_dir ? `@${relPath}/` : `@${relPath}`;
      results.push({
        id: `file-${relPath}`,
        label,
        insertText: label + " ",
        title: entry.name + (entry.is_dir ? "/" : ""),
        subtitle: relPath + (entry.is_dir ? "/" : ""),
        kind: entry.is_dir ? "directory" : "file",
      });
    }
  }

  return results.slice(0, maxResults);
}

/**
 * Merges attached context chips into the submitted prompt string and returns the file/external
 * attachments that should still be forwarded to Rust for ACP multimodal / resource block encoding.
 */
export function composePromptWithContextChips(
  rawPrompt: string,
  attachments: AttachmentItem[],
  resolvedConversationExcerpts: Record<string, string> = {},
): { finalPrompt: string; fileAttachments: AttachmentItem[] } {
  let finalPrompt = (rawPrompt || "").trim();
  const fileAttachments: AttachmentItem[] = [];
  const pathRefsToAppend: string[] = [];
  const contextBlocksToAppend: string[] = [];

  for (const att of attachments || []) {
    switch (att.kind) {
      case "file":
      case "external": {
        fileAttachments.push(att);
        const ref = `@${att.path}`;
        if (!finalPrompt.includes(ref) && !finalPrompt.includes(att.path)) {
          pathRefsToAppend.push(ref);
        }
        break;
      }
      case "directory":
      case "git": {
        const ref = `@${att.path}`;
        if (!finalPrompt.includes(ref) && !finalPrompt.includes(att.path)) {
          pathRefsToAppend.push(ref);
        }
        break;
      }
      case "rule": {
        const header = `[Attached Rule: ${att.name} (${att.path})]`;
        if (att.contextContent?.trim()) {
          contextBlocksToAppend.push(`${header}\n${att.contextContent.trim()}`);
        } else {
          contextBlocksToAppend.push(header);
        }
        break;
      }
      case "conversation": {
        const excerpt = resolvedConversationExcerpts[att.path] || att.contextContent;
        if (excerpt?.trim()) {
          contextBlocksToAppend.push(excerpt.trim());
        } else {
          contextBlocksToAppend.push(`[Referenced Past Conversation: "${att.name}" (id: ${att.path})]`);
        }
        break;
      }
      case "terminal": {
        const body = truncateTerminalContext(att.contextContent || "");
        if (body) {
          contextBlocksToAppend.push(`[Attached Terminal Output: ${att.name}]\n\`\`\`text\n${body}\n\`\`\``);
        }
        break;
      }
      case "quote": {
        const quoted = (att.contextContent || "").trim();
        if (quoted) {
          const formatted = quoted
            .split("\n")
            .map((line) => `> ${line}`)
            .join("\n");
          contextBlocksToAppend.push(`[Quoted Context: ${att.name}]\n${formatted}`);
        }
        break;
      }
      case "url": {
        contextBlocksToAppend.push(`[Attached URL: ${att.path}]`);
        break;
      }
      case "agent": {
        const tag = `@${att.name}`;
        if (!finalPrompt.includes(tag)) {
          const detail = att.contextContent?.trim()
            ? `[Referenced Agent Persona: ${att.name}]\n${att.contextContent.trim()}`
            : `[Referenced Agent Persona: ${att.name}]`;
          contextBlocksToAppend.push(detail);
        }
        break;
      }
    }
  }

  const sections: string[] = [];
  if (finalPrompt) sections.push(finalPrompt);
  if (pathRefsToAppend.length > 0) sections.push(pathRefsToAppend.join(" "));
  if (contextBlocksToAppend.length > 0) sections.push(contextBlocksToAppend.join("\n\n"));

  return {
    finalPrompt: sections.join("\n\n"),
    fileAttachments,
  };
}

/**
 * Returns a human-readable fallback label when an attachment/media-only turn is submitted
 * or queued without accompanying text (aligned with `agy 1.6.1`).
 */
export function formatAttachmentFallbackLabel(
  attachments?: Array<{ name?: string; kind?: string }>,
): string {
  if (!attachments || attachments.length === 0) return "";
  return "(attached media)";
}

/**
 * Splits SQLite FTS5 `<b>...</b>` highlight snippets into safe plain-text and bold
 * segments so callers never need `{@html}` (preventing XSS from message HTML).
 */
export function parseHighlightSnippet(raw: string): Array<{ text: string; bold: boolean }> {
  const parts: Array<{ text: string; bold: boolean }> = [];
  const regex = /<b>([\s\S]*?)<\/b>/g;
  let lastIdx = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(raw)) !== null) {
    if (match.index > lastIdx) {
      parts.push({ text: raw.slice(lastIdx, match.index), bold: false });
    }
    if (match[1]) {
      parts.push({ text: match[1], bold: true });
    }
    lastIdx = regex.lastIndex;
  }
  if (lastIdx < raw.length) {
    parts.push({ text: raw.slice(lastIdx), bold: false });
  }
  return parts;
}
