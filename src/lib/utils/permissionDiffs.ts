export type DiffLineKind = "context" | "removed" | "added" | "truncated";

export interface DiffLine {
  kind: DiffLineKind;
  text: string;
}

export interface PermissionDiffHunk {
  path: string;
  lines: DiffLine[];
  addedCount: number;
  removedCount: number;
  truncated: boolean;
}

export interface PermissionPreviewData {
  diffs: PermissionDiffHunk[];
  texts: string[];
}

const MAX_DIFF_LINES = 80;
const MAX_LCS_CELLS = 14400;
const CONTEXT_LINES = 2;

function safeDecodeURIComponent(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

/**
 * Normalizes a local `file://` URI for user-facing display while preserving
 * regular paths and non-local/UNC URIs intact.
 */
export function normalizeLocationUri(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";

  const lower = trimmed.toLowerCase();
  if (!lower.startsWith("file://")) {
    return trimmed;
  }

  let rest = trimmed.slice("file://".length);
  if (rest.toLowerCase().startsWith("localhost/")) {
    rest = rest.slice("localhost".length);
  } else if (!rest.startsWith("/") && !/^[a-zA-Z]:[/\\]/.test(rest)) {
    // Reject remote UNC authorities like file://server/share/path (preserve two-slash Windows drive URIs)
    return trimmed;
  }

  // Handle Windows drive letters like /C:/path -> C:/path
  if (rest.length >= 3 && rest[0] === "/" && /[a-zA-Z]/.test(rest[1]) && rest[2] === ":") {
    rest = rest.slice(1);
  }

  const decoded = safeDecodeURIComponent(rest);
  // Strip Windows drive leading slash if encoding had %2F etc., or leave POSIX root intact
  if (decoded.length >= 3 && decoded[0] === "/" && /[a-zA-Z]/.test(decoded[1]) && decoded[2] === ":") {
    return decoded.slice(1);
  }
  return decoded;
}

/**
 * Formats an ACP location entry (string, `{ path, line }`, `{ uri, line }`, etc.)
 * into a clean path string with optional `:line` suffix.
 */
export function formatPermissionLocation(loc: unknown): string {
  if (typeof loc === "string") {
    return normalizeLocationUri(loc);
  }

  if (loc && typeof loc === "object") {
    const record = loc as Record<string, unknown>;
    const rawPath =
      typeof record.path === "string"
        ? record.path
        : typeof record.uri === "string"
          ? record.uri
          : typeof record.file === "string"
            ? record.file
            : typeof record.TargetFile === "string"
              ? record.TargetFile
              : "";

    if (rawPath) {
      const normalized = normalizeLocationUri(rawPath);
      const line = typeof record.line === "number" && Number.isFinite(record.line) ? record.line : null;
      return line !== null ? `${normalized}:${line}` : normalized;
    }

    try {
      return JSON.stringify(loc);
    } catch {
      return String(loc);
    }
  }

  return loc == null ? "" : String(loc);
}

function splitLines(text: string): string[] {
  if (!text) return [];
  const normalized = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  const lines = normalized.split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") {
    lines.pop();
  }
  return lines;
}

function computeLineDiff(oldText: string, newText: string): { lines: DiffLine[]; addedCount: number; removedCount: number } {
  const oldLines = splitLines(oldText);
  const newLines = splitLines(newText);

  let prefixLen = 0;
  const minLen = Math.min(oldLines.length, newLines.length);
  while (prefixLen < minLen && oldLines[prefixLen] === newLines[prefixLen]) {
    prefixLen += 1;
  }

  let suffixLen = 0;
  while (
    suffixLen < oldLines.length - prefixLen &&
    suffixLen < newLines.length - prefixLen &&
    oldLines[oldLines.length - 1 - suffixLen] === newLines[newLines.length - 1 - suffixLen]
  ) {
    suffixLen += 1;
  }

  const leadingStart = Math.max(0, prefixLen - CONTEXT_LINES);
  const trailingEnd = Math.min(oldLines.length, oldLines.length - suffixLen + CONTEXT_LINES);

  const lines: DiffLine[] = [];
  for (let i = leadingStart; i < prefixLen; i += 1) {
    lines.push({ kind: "context", text: oldLines[i] });
  }

  const oldCore = oldLines.slice(prefixLen, oldLines.length - suffixLen);
  const newCore = newLines.slice(prefixLen, newLines.length - suffixLen);
  let addedCount = 0;
  let removedCount = 0;

  if (oldCore.length === 0 && newCore.length === 0) {
    // Identical content: show concise context lines if nothing changed
    const sampleCount = Math.min(oldLines.length, 6);
    const unchanged: DiffLine[] = [];
    for (let i = 0; i < sampleCount; i += 1) {
      unchanged.push({ kind: "context", text: oldLines[i] });
    }
    return { lines: unchanged, addedCount: 0, removedCount: 0 };
  }

  if (oldCore.length > 0 && newCore.length > 0 && oldCore.length * newCore.length <= MAX_LCS_CELLS) {
    const m = oldCore.length;
    const n = newCore.length;
    const dp: number[][] = Array.from({ length: m + 1 }, () => new Array<number>(n + 1).fill(0));
    for (let i = m - 1; i >= 0; i -= 1) {
      for (let j = n - 1; j >= 0; j -= 1) {
        if (oldCore[i] === newCore[j]) {
          dp[i][j] = dp[i + 1][j + 1] + 1;
        } else {
          dp[i][j] = dp[i + 1][j] >= dp[i][j + 1] ? dp[i + 1][j] : dp[i][j + 1];
        }
      }
    }

    let i = 0;
    let j = 0;
    while (i < m && j < n) {
      if (oldCore[i] === newCore[j]) {
        lines.push({ kind: "context", text: oldCore[i] });
        i += 1;
        j += 1;
      } else if (dp[i + 1][j] >= dp[i][j + 1]) {
        lines.push({ kind: "removed", text: oldCore[i] });
        removedCount += 1;
        i += 1;
      } else {
        lines.push({ kind: "added", text: newCore[j] });
        addedCount += 1;
        j += 1;
      }
    }
    while (i < m) {
      lines.push({ kind: "removed", text: oldCore[i] });
      removedCount += 1;
      i += 1;
    }
    while (j < n) {
      lines.push({ kind: "added", text: newCore[j] });
      addedCount += 1;
      j += 1;
    }
  } else {
    for (const line of oldCore) {
      lines.push({ kind: "removed", text: line });
      removedCount += 1;
    }
    for (const line of newCore) {
      lines.push({ kind: "added", text: line });
      addedCount += 1;
    }
  }

  for (let i = oldLines.length - suffixLen; i < trailingEnd; i += 1) {
    lines.push({ kind: "context", text: oldLines[i] });
  }

  return { lines, addedCount, removedCount };
}

function buildDiffHunk(rawPath: string, oldText: string, newText: string): PermissionDiffHunk {
  const { lines, addedCount, removedCount } = computeLineDiff(oldText, newText);
  const path = normalizeLocationUri(rawPath);

  if (lines.length > MAX_DIFF_LINES) {
    const omitted = lines.length - MAX_DIFF_LINES;
    return {
      path,
      lines: [
        ...lines.slice(0, MAX_DIFF_LINES),
        { kind: "truncated", text: `... (${omitted} more lines truncated)` },
      ],
      addedCount,
      removedCount,
      truncated: true,
    };
  }

  return {
    path,
    lines,
    addedCount,
    removedCount,
    truncated: false,
  };
}

function buildUnifiedDiffHunk(rawPath: string, diffText: string): PermissionDiffHunk | null {
  const rawLines = splitLines(diffText);
  if (rawLines.length === 0) return null;

  const lines: DiffLine[] = [];
  let addedCount = 0;
  let removedCount = 0;
  let inHunk = false;
  let atFileHeader = true;
  let oldRemaining = 0;
  let newRemaining = 0;

  for (const line of rawLines) {
    if (line.startsWith("diff --git")) {
      inHunk = false;
      atFileHeader = true;
      oldRemaining = 0;
      newRemaining = 0;
      lines.push({ kind: "context", text: line });
      continue;
    }

    const inActiveHunk = inHunk && (oldRemaining > 0 || newRemaining > 0);
    if (!inActiveHunk) {
      if ((line === "---" || line.startsWith("--- ")) && (atFileHeader || inHunk)) {
        atFileHeader = true;
        inHunk = false;
        lines.push({ kind: "context", text: line });
        continue;
      }
      if ((line === "+++" || line.startsWith("+++ ")) && atFileHeader) {
        atFileHeader = false;
        lines.push({ kind: "context", text: line });
        continue;
      }
    }

    if (line.startsWith("@@")) {
      const match = line.match(/@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/);
      if (match) {
        oldRemaining = match[2] !== undefined ? parseInt(match[2], 10) : 1;
        newRemaining = match[4] !== undefined ? parseInt(match[4], 10) : 1;
      } else {
        oldRemaining = Number.POSITIVE_INFINITY;
        newRemaining = Number.POSITIVE_INFINITY;
      }
      inHunk = true;
      atFileHeader = false;
      lines.push({ kind: "context", text: line });
      continue;
    }

    atFileHeader = false;
    if (line.startsWith("-")) {
      if (oldRemaining > 0) oldRemaining -= 1;
      lines.push({ kind: "removed", text: line.slice(1) });
      removedCount += 1;
    } else if (line.startsWith("+")) {
      if (newRemaining > 0) newRemaining -= 1;
      lines.push({ kind: "added", text: line.slice(1) });
      addedCount += 1;
    } else if (line.startsWith(" ")) {
      if (oldRemaining > 0) oldRemaining -= 1;
      if (newRemaining > 0) newRemaining -= 1;
      lines.push({ kind: "context", text: line.slice(1) });
    } else {
      lines.push({ kind: "context", text: line });
    }
  }

  const truncated = lines.length > MAX_DIFF_LINES;
  const clipped = truncated
    ? [
        ...lines.slice(0, MAX_DIFF_LINES),
        { kind: "truncated" as const, text: `... (${lines.length - MAX_DIFF_LINES} more lines truncated)` },
      ]
    : lines;

  return {
    path: normalizeLocationUri(rawPath),
    lines: clipped,
    addedCount,
    removedCount,
    truncated,
  };
}

function pickString(record: Record<string, unknown>, keys: string[]): string {
  for (const key of keys) {
    const val = record[key];
    if (typeof val === "string") {
      return val;
    }
  }
  return "";
}

function extractDiffBlock(record: Record<string, unknown>, fallbackPath = ""): PermissionDiffHunk | null {
  const path = pickString(record, ["path", "uri", "file_path", "filePath", "TargetFile", "Path"]) || fallbackPath;
  const oldVal =
    typeof record.oldText === "string"
      ? record.oldText
      : typeof record.old_text === "string"
        ? record.old_text
        : typeof record.old_string === "string"
          ? record.old_string
          : typeof record.Target === "string"
            ? record.Target
            : null;
  const newVal =
    typeof record.newText === "string"
      ? record.newText
      : typeof record.new_text === "string"
        ? record.new_text
        : typeof record.new_string === "string"
          ? record.new_string
          : typeof record.Replacement === "string"
            ? record.Replacement
            : null;

  if (oldVal !== null || newVal !== null) {
    return buildDiffHunk(path, oldVal ?? "", newVal ?? "");
  }
  return null;
}

function visitContentItem(item: unknown, diffs: PermissionDiffHunk[], texts: string[]): void {
  if (typeof item === "string") {
    const trimmed = item.trim();
    if (trimmed) texts.push(trimmed);
    return;
  }

  if (Array.isArray(item)) {
    for (const child of item) {
      visitContentItem(child, diffs, texts);
    }
    return;
  }

  if (!item || typeof item !== "object") return;
  const record = item as Record<string, unknown>;
  const itemType = typeof record.type === "string" ? record.type : "";

  if (itemType === "diff" || record.oldText !== undefined || record.old_text !== undefined || record.newText !== undefined || record.new_text !== undefined) {
    const hunk = extractDiffBlock(record);
    if (hunk) {
      diffs.push(hunk);
      return;
    }
  }

  if (itemType === "text" && typeof record.text === "string") {
    const trimmed = record.text.trim();
    if (trimmed) texts.push(trimmed);
    return;
  }

  if (record.content !== undefined) {
    visitContentItem(record.content, diffs, texts);
  } else if (typeof record.text === "string") {
    const trimmed = record.text.trim();
    if (trimmed) texts.push(trimmed);
  }
}

/**
 * Extracts structured diff hunks and text previews from ACP permission `content`
 * blocks (e.g., `agy 1.5.22` per-hunk `edit_file` diffs) with clean fallbacks
 * from `parameters`.
 */
export function extractPermissionPreviewData(content: unknown, parameters: unknown): PermissionPreviewData {
  const diffs: PermissionDiffHunk[] = [];
  const texts: string[] = [];

  if (content !== undefined && content !== null) {
    visitContentItem(content, diffs, texts);
  }

  if (diffs.length === 0 && parameters && typeof parameters === "object") {
    const params = parameters as Record<string, unknown>;
    const paramPath = pickString(params, [
      "TargetFile",
      "path",
      "file_path",
      "filePath",
      "Path",
      "AbsolutePath",
      "target_file",
    ]);

    if (Array.isArray(params.edits)) {
      for (const edit of params.edits) {
        if (edit && typeof edit === "object") {
          const hunk = extractDiffBlock(edit as Record<string, unknown>, paramPath);
          if (hunk) diffs.push(hunk);
        }
      }
    }

    if (diffs.length === 0) {
      const directHunk = extractDiffBlock(params, paramPath);
      if (directHunk) {
        diffs.push(directHunk);
      } else {
        const rawPatch = pickString(params, ["diff", "patch"]);
        if (rawPatch) {
          const patchHunk = buildUnifiedDiffHunk(paramPath, rawPatch);
          if (patchHunk) diffs.push(patchHunk);
        }
      }
    }
  }

  return { diffs, texts };
}

const WINDOWS_RESERVED_DEVICES = new Set([
  "CON",
  "PRN",
  "AUX",
  "NUL",
  "CONIN$",
  "CONOUT$",
  "COM1",
  "COM2",
  "COM3",
  "COM4",
  "COM5",
  "COM6",
  "COM7",
  "COM8",
  "COM9",
  "LPT1",
  "LPT2",
  "LPT3",
  "LPT4",
  "LPT5",
  "LPT6",
  "LPT7",
  "LPT8",
  "LPT9",
]);

function stripTrailingLineColDigits(raw: string): string {
  const idx = Math.max(raw.lastIndexOf("/"), raw.lastIndexOf("\\"));
  const prefix = idx >= 0 ? raw.slice(0, idx + 1) : "";
  const seg = idx >= 0 ? raw.slice(idx + 1) : raw;
  const start = /^[a-zA-Z]:/.test(seg) ? 2 : 0;
  const colonPos = seg.indexOf(":", start);
  if (colonPos < 0) return raw;
  const suffix = seg.slice(colonPos + 1);
  if (/^\d+(:\d+)?$/.test(suffix)) {
    return `${prefix}${seg.slice(0, colonPos)}`;
  }
  return raw;
}

/** Returns true when a normalized path contains unsafe Windows constructs (ADS, DOS device names, trailing dots/spaces, loopback admin shares). */
export function hasUnsafeWindowsPathSegment(rawPath: string): boolean {
  if (!rawPath.trim()) return false;
  let s = rawPath;
  const lower = s.toLowerCase();
  if (lower.startsWith("file:///")) s = s.slice("file:///".length);
  else if (lower.startsWith("file://localhost/")) s = s.slice("file://localhost/".length);
  else if (lower.startsWith("file://")) s = s.slice("file://".length);
  if (/^\/[a-zA-Z]:/.test(s)) s = s.slice(1);

  const segments = s.split(/[/\\]+/).filter(Boolean);
  if (
    segments.length >= 2 &&
    ["localhost", "127.0.0.1", "[::1]"].includes(segments[0].toLowerCase()) &&
    segments[1].endsWith("$")
  ) {
    return true;
  }

  for (let i = 0; i < segments.length; i++) {
    let seg = segments[i];
    if (i === 0 && /^[a-zA-Z]:/.test(seg)) {
      if (seg.length === 2) continue;
      seg = seg.slice(2);
    }
    if (seg.includes(":")) return true;
    if (seg === "." || seg === "..") continue;
    if (seg.endsWith(".") || seg.endsWith(" ")) return true;
    const stem = seg.replace(/[ .]+$/, "").split(".")[0]?.toUpperCase() || "";
    if (WINDOWS_RESERVED_DEVICES.has(stem)) return true;
  }
  return false;
}

/** Returns true if a file path/URI references sensitive VCS, secrets, IDE/CLI configuration, or unsafe Windows paths. */
export function isSensitivePermissionPath(raw: string): boolean {
  const trimmed = raw.trim().replace(/^[`"']+|[`"']+$/g, "");
  if (!trimmed) return false;
  const lower = trimmed.toLowerCase();
  if (
    trimmed.startsWith("\\\\") ||
    trimmed.startsWith("//") ||
    trimmed.startsWith("\\??\\") ||
    trimmed.startsWith("/??/")
  ) {
    return true;
  }
  if (
    lower.startsWith("file://") &&
    !lower.startsWith("file:///") &&
    !lower.startsWith("file://localhost/") &&
    !/^file:\/\/[a-z]:[/\\]/i.test(trimmed)
  ) {
    return true;
  }
  if (/^file:\/\/localhost\/[^/\\]+\$(?:[/\\]|$)/i.test(trimmed)) {
    return true;
  }
  const normalized = trimmed.toLowerCase().startsWith("file://")
    ? normalizeLocationUri(trimmed)
    : trimmed;
  const forSegmentCheck = stripTrailingLineColDigits(normalized);
  if (hasUnsafeWindowsPathSegment(forSegmentCheck)) {
    return true;
  }
  const segments = forSegmentCheck.replace(/\\/g, "/").toLowerCase().split("/").filter(Boolean);
  for (let i = 0; i < segments.length; i++) {
    const seg = segments[i];
    if (seg === ".git" || seg === ".vscode" || seg === ".gemini" || seg === ".ssh" || seg === ".aws" || seg === ".gnupg") {
      return true;
    }
    if (seg === ".env" || seg.startsWith(".env.")) {
      return true;
    }
    if (
      i === segments.length - 1 &&
      (seg === "hooks.json" || seg === "mcp_config.json" || seg === "mcp.json" || seg === "config.json" || seg === "oauth_creds.json")
    ) {
      return true;
    }
  }
  return false;
}

/** Extracts an escalation trigger label from ACP `autoReview` metadata when escalated. */
export function extractAutoReviewEscalationTrigger(autoReview: unknown): string | null {
  if (!autoReview || typeof autoReview !== "object") return null;
  const rec = autoReview as Record<string, unknown>;
  for (const key of ["trigger", "escalationTrigger", "reason"]) {
    const val = rec[key];
    if (typeof val === "string" && val.trim()) {
      return val.trim();
    }
  }
  if (rec.escalated === true || rec.autoApproved === false || rec.approved === false) {
    return "Escalated by Auto Review";
  }
  for (const key of ["decision", "status", "outcome", "action", "verdict"]) {
    const val = rec[key];
    if (typeof val === "string") {
      const lower = val.trim().toLowerCase();
      if (["ask", "escalate", "escalated", "prompt", "deny", "manual", "review"].includes(lower)) {
        return `Escalated (${val.trim()})`;
      }
    }
  }
  return null;
}

export function collectPermissionPaths(payload: {
  locations?: unknown;
  parameters?: unknown;
  content?: unknown;
}): string[] {
  const out: string[] = [];
  const push = (val: unknown) => {
    if (typeof val === "string" && val.trim()) out.push(val.trim());
  };

  if (Array.isArray(payload.locations)) {
    for (const loc of payload.locations) {
      if (typeof loc === "string") push(loc);
      else if (loc && typeof loc === "object") {
        const rec = loc as Record<string, unknown>;
        push(rec.uri);
        push(rec.path);
        push(rec.file);
        push(rec.TargetFile);
      }
    }
  } else if (typeof payload.locations === "string") {
    push(payload.locations);
  } else if (payload.locations && typeof payload.locations === "object") {
    const rec = payload.locations as Record<string, unknown>;
    push(rec.uri);
    push(rec.path);
    push(rec.file);
    push(rec.TargetFile);
  }

  if (Array.isArray(payload.content)) {
    for (const item of payload.content) {
      if (item && typeof item === "object") {
        const rec = item as Record<string, unknown>;
        push(rec.path);
        push(rec.uri);
      }
    }
  }

  if (payload.parameters && typeof payload.parameters === "object") {
    const p = payload.parameters as Record<string, unknown>;
    for (const key of [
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
    ]) {
      push(p[key]);
    }
    if (Array.isArray(p.edits)) {
      for (const edit of p.edits) {
        if (edit && typeof edit === "object") {
          const e = edit as Record<string, unknown>;
          push(e.target);
          push(e.path);
        }
      }
    }
  }
  return out;
}

/**
 * Mirrors backend `auto_edit` safety rules so frontend permission queueing never
 * bypasses `autoReview` escalations, `Ask`/`force_ask` reasons, or sensitive paths.
 */
export function shouldAutoApproveInAutoEdit(payload: {
  tool_name?: string;
  kind?: string;
  reason?: string;
  locations?: unknown;
  parameters?: unknown;
  content?: unknown;
  questions?: unknown;
  auto_review?: unknown;
}): boolean {
  const name = (payload.tool_name || "").toLowerCase();
  const isAskQuestion =
    name.includes("askquestion") ||
    name.includes("ask_question") ||
    (Array.isArray(payload.questions) && payload.questions.length > 0);
  if (isAskQuestion) return false;
  if (extractAutoReviewEscalationTrigger(payload.auto_review) !== null) return false;

  const reasonLower = (payload.reason || "").toLowerCase();
  if (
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
    ].some((kw) => reasonLower.includes(kw))
  ) {
    return false;
  }

  if (collectPermissionPaths(payload).some((p) => isSensitivePermissionPath(p))) {
    return false;
  }

  const kind = (payload.kind || "").toLowerCase();
  return (
    kind === "edit" ||
    kind === "read" ||
    kind === "search" ||
    kind === "think" ||
    kind === "fetch" ||
    [
      "write",
      "edit",
      "replace",
      "patch",
      "create",
      "read",
      "search",
      "grep",
      "view",
      "list",
      "glob",
      "find",
      "inspect",
      "diff",
      "cat",
      "show",
    ].some((kw) => name.includes(kw))
  );
}

const DANGEROUS_INLINE_ENV_VARS = new Set([
  "HGMERGE",
  "HG",
  "CHGHG",
  "P4MERGE",
  "P4EDITOR",
  "P4PAGER",
  "P4CONFIG",
  "DIFF",
  "MERGE",
  "PWD",
  "PYTHONUSERBASE",
  "PYTHONEXECUTABLE",
  "PYTHONBREAKPOINT",
  "RUNFILES_DIR",
  "JAVABIN",
  "JVM_FLAGS",
]);

function hasDangerousInlineEnvOverride(cmd: string): boolean {
  for (const token of cmd.split(/\s+/)) {
    const stripped = token.replace(/^['"(]+/, "");
    const eqIdx = stripped.indexOf("=");
    if (eqIdx > 0) {
      const key = stripped.slice(0, eqIdx).replace(/^\$env:/i, "").toUpperCase();
      if (DANGEROUS_INLINE_ENV_VARS.has(key)) {
        return true;
      }
    }
  }
  return false;
}

/** Returns true when a permission prompt targets sensitive/root/wildcard scopes or is escalated, requiring one-time approval only. */
export function restrictsPersistentPermissionGrant(payload: {
  tool_name?: string;
  kind?: string;
  reason?: string;
  locations?: unknown;
  parameters?: unknown;
  content?: unknown;
  questions?: unknown;
  auto_review?: unknown;
}): boolean {
  const name = (payload.tool_name || "").toLowerCase();
  if (
    name.includes("askquestion") ||
    name.includes("ask_question") ||
    (Array.isArray(payload.questions) && payload.questions.length > 0)
  ) {
    return true;
  }
  if (extractAutoReviewEscalationTrigger(payload.auto_review) !== null) {
    return true;
  }
  const reasonLower = (payload.reason || "").toLowerCase();
  if (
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
    ].some((kw) => reasonLower.includes(kw))
  ) {
    return true;
  }
  for (const p of collectPermissionPaths(payload)) {
    if (isSensitivePermissionPath(p)) return true;
    const stripped = p.trim().replace(/^[`"' ]+|[`"' ]+$/g, "");
    if (!stripped || stripped.includes("*") || stripped.includes("?")) return true;
    const norm = normalizeLocationUri(stripped).replace(/\\/g, "/").replace(/\/+$/, "");
    if (!norm || norm === "~" || /^[a-zA-Z]:$/.test(norm)) return true;
  }
  const kind = (payload.kind || "").toLowerCase();
  const isExec =
    kind === "execute" ||
    ["run_command", "execute", "shell", "bash", "powershell", "terminal"].some((kw) =>
      name.includes(kw)
    );
  if (isExec && payload.parameters && typeof payload.parameters === "object") {
    const rec = payload.parameters as Record<string, unknown>;
    const cmdRaw = rec.CommandLine ?? rec.commandLine ?? rec.command ?? rec.cmd ?? rec.script;
    if (typeof cmdRaw === "string") {
      const cmd = cmdRaw.trim();
      if (
        !cmd ||
        ["*", "**", "?"].includes(cmd) ||
        cmd.split(/\s+/).some((t) => ["*", "**", "?"].includes(t)) ||
        hasDangerousInlineEnvOverride(cmd)
      ) {
        return true;
      }
    }
  }
  return false;
}

/**
 * Enqueues an incoming ACP tool permission request while preventing duplicate `request_id` entries
 * and clearing earlier pending permission prompts for the same `tool_call_id` once an `ask_question`
 * prompt arrives (`agy 1.6.4` behavior).
 */
export function enqueueToolPermission<
  T extends { session_id?: string; request_id?: number | string; tool_call_id?: string | null },
>(queue: T[], incoming: T, isAskQuestion: boolean): T[] {
  const incomingSession = incoming.session_id ?? "";
  const incomingToolCallId = typeof incoming.tool_call_id === "string" ? incoming.tool_call_id.trim() : "";
  const filtered = queue.filter((item) => {
    const sameSession = (item.session_id ?? "") === incomingSession;
    if (sameSession && item.request_id !== undefined && item.request_id === incoming.request_id) {
      return false;
    }
    if (
      isAskQuestion &&
      sameSession &&
      incomingToolCallId &&
      typeof item.tool_call_id === "string" &&
      item.tool_call_id.trim() === incomingToolCallId
    ) {
      return false;
    }
    return true;
  });
  return [...filtered, incoming];
}
