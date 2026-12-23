/**
 * Pure Markdown math/KaTeX filtering, URI classification, and Esc-Esc guard helpers.
 * Intentionally dependency-free so Node.js unit tests can import directly without CSS/DOM bundlers.
 */

export const ALLOWED_MARKDOWN_URI_REGEXP =
  /^(?:(?:(?:f|ht)tps?|mailto|tel|callto|sms|cid|xmpp|file|conversation):|[^a-z]|[a-z+.\-]+(?:[^a-z+.\-:]|$)|[a-zA-Z0-9_\-\.\/\\:]+)/i;

const FILE_EXT_PATTERN =
  /\.(md|markdown|txt|rs|ts|tsx|js|jsx|svelte|json|yaml|yml|toml|py|go|html|css|scss|less|sh|bat|cmd|log|diff|patch|c|cpp|h|hpp|java|kt|cs|rb|php|sql|vue|xml|env|csv|ini|conf|proto|pdf|docx|xlsx|pptx|odt|ods|odp)(?::\d+(?::\d+)?|#L\d+(?:-L?\d+)?)?$/i;

export type MarkdownLinkKind = "web" | "conversation" | "file" | "other";

export function classifyMarkdownLink(href: string): MarkdownLinkKind {
  const cleanHref = (href || "").trim();
  const lower = cleanHref.toLowerCase();

  if (lower.startsWith("http://") || lower.startsWith("https://") || lower.startsWith("mailto:")) {
    return "web";
  }

  if (lower.startsWith("conversation://") || lower.startsWith("conversation:")) {
    return "conversation";
  }

  if (
    lower.startsWith("file://") ||
    FILE_EXT_PATTERN.test(cleanHref) ||
    cleanHref.includes("/brain/") ||
    cleanHref.includes("\\brain\\")
  ) {
    return "file";
  }

  return "other";
}

export function extractConversationId(href: string): string {
  const trimmed = (href || "").trim();
  return trimmed.replace(/^conversation:\/*/i, "").trim();
}

/**
 * Strips LaTeX `\label{...}` macros unsupported by KaTeX (`agy` 1.5.21 alignment)
 * while normalizing leftover surrounding whitespace cleanly.
 */
export function stripLatexLabels(expr: string): string {
  return expr
    .replace(/\\label\s*\{[^{}]*\}/g, "")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

/**
 * Returns whether an inline `$...$` capture is likely genuine LaTeX math rather than
 * shell variables (`$src_dir/$name`, `${a}/${b}`, `http://$host:${port}/api`),
 * quotes, or currency values/ranges (`$50-$100`, `$100/$200`).
 */
export function isLikelyInlineMath(expr: string, nextCharAfterClose: string = ""): boolean {
  const trimmed = (expr || "").trim();
  if (!trimmed) return false;

  // Reject unescaped quotes, URLs, or trailing backslash/escape
  if (trimmed.includes("://") || trimmed.includes('"') || trimmed.endsWith("\\")) {
    return false;
  }

  // If closing `$` is immediately followed by `{` or `(` (e.g. `${port}`, `$(cmd)`),
  // it is a shell variable expansion opening delimiter, not a closing math `$`.
  if (nextCharAfterClose === "{" || nextCharAfterClose === "(") {
    return false;
  }

  // Reject currency values and ranges such as $100, $1,250.50, $50-$100, $10k/$20k
  if (/^\d[\d,.]*(?:\s*[kKmMbBtT%])?(?:\s*[-–+/,:]\s*)?$/.test(trimmed)) {
    return false;
  }

  // Inline math does not end with a trailing separator or assignment operator
  if (/[\/:=,;\\-]$/.test(trimmed)) {
    return false;
  }

  // Reject shell parameter/subshell expansions before path separators, e.g. ${src}/${dst}
  if (/^\{[A-Za-z_][A-Za-z0-9_.:-]*\}[\/:]/.test(trimmed) || /^\([A-Za-z_][A-Za-z0-9_.:\/ -]*\)[\/:]/.test(trimmed)) {
    return false;
  }

  return true;
}

/**
 * Protects code blocks/spans, strips `\label{...}`, filters shell/currency `$` false
 * positives, and substitutes math placeholders via the caller-supplied renderer.
 */
export function transformMathSegments(
  input: string,
  storeMath: (cleanExpr: string, displayMode: boolean) => string | null,
): string {
  const codeSegments: string[] = [];
  let text = input.replace(/(```[\s\S]*?```|`[^`\n]+`)/g, (match) => {
    const token = `@@GD_CODE_${codeSegments.length}@@`;
    codeSegments.push(match);
    return token;
  });

  const emit = (rawExpr: string, displayMode: boolean, fallback: string): string => {
    const cleaned = stripLatexLabels(rawExpr);
    if (!cleaned) return fallback;
    return storeMath(cleaned, displayMode) ?? fallback;
  };

  // Display math: $$...$$ and \[...\]
  text = text.replace(/\$\$([\s\S]+?)\$\$/g, (full, expr: string) => {
    const token = emit(expr, true, "");
    return token ? `\n${token}\n` : full;
  });
  text = text.replace(/\\\[([\s\S]+?)\\\]/g, (full, expr: string) => {
    const token = emit(expr, true, "");
    return token ? `\n${token}\n` : full;
  });

  // Inline math: \(...\) and shell-safe $...$
  text = text.replace(/\\\(([^\n]+?)\\\)/g, (full, expr: string) => emit(expr, false, full));
  text = text.replace(
    /(^|[^\\$\w])\$(?!\s)([^\n$]+?)(?<!\s)\$(?![\w\d])(?=(.?))/g,
    (full, prefix: string, expr: string, nextChar: string | undefined) => {
      const next = nextChar ?? "";
      if (!isLikelyInlineMath(expr, next)) {
        return full;
      }
      const cleaned = stripLatexLabels(expr);
      if (!cleaned) return full;
      const token = storeMath(cleaned, false);
      return token ? `${prefix}${token}` : full;
    },
  );

  text = text.replace(/@@GD_CODE_(\d+)@@/g, (_, i) => codeSegments[Number(i)] ?? "");
  return text;
}

export interface EscEscCheckParams {
  key: string;
  isStreaming: boolean;
  defaultPrevented: boolean;
  repeat: boolean;
  activeModal: string | null;
  dialogOpen: boolean;
  hasBlockingOverlay: boolean;
  nowMs: number;
  lastEscTimeMs: number;
  thresholdMs?: number;
}

export interface EscEscCheckResult {
  nextLastEscTimeMs: number;
  shouldOpenRewind: boolean;
}

/**
 * Evaluates whether pressing `Escape` twice within `thresholdMs` should trigger
 * the Rewind dialog, suppressing unintended triggers when modals/popovers/dialogs
 * or streaming cancellations are active.
 */
export function evaluateEscEscRewind(params: EscEscCheckParams): EscEscCheckResult {
  if (params.key !== "Escape") {
    return { nextLastEscTimeMs: params.lastEscTimeMs, shouldOpenRewind: false };
  }

  if (
    params.isStreaming ||
    params.defaultPrevented ||
    params.repeat ||
    params.activeModal !== null ||
    params.dialogOpen ||
    params.hasBlockingOverlay
  ) {
    return { nextLastEscTimeMs: 0, shouldOpenRewind: false };
  }

  const threshold = params.thresholdMs ?? 450;
  if (params.lastEscTimeMs > 0 && params.nowMs - params.lastEscTimeMs < threshold) {
    return { nextLastEscTimeMs: 0, shouldOpenRewind: true };
  }

  return { nextLastEscTimeMs: params.nowMs, shouldOpenRewind: false };
}

/**
 * Converts local `<agent-embed ...>` widget tags emitted by `agy 1.6.2+` into safe Markdown links
 * (never inline raw HTML) so DOMPurify doesn't drop them silently.
 */
export function preprocessAgentEmbedTags(input: string): string {
  if (!input || !input.toLowerCase().includes("<agent-embed")) return input;
  const codeSegments: string[] = [];
  let text = input.replace(/(```[\s\S]*?```|`[^`\n]+`)/g, (match) => {
    const token = `@@GD_EMBED_CODE_${codeSegments.length}@@`;
    codeSegments.push(match);
    return token;
  });

  text = text.replace(
    /<agent-embed\b([^>]*?)(?:\/>|>([\s\S]*?)<\/agent-embed>)/gi,
    (_full, attrs: string) => {
      const srcMatch =
        attrs.match(/\b(?:src|path|file|href)\s*=\s*"([^"]+)"/i) ||
        attrs.match(/\b(?:src|path|file|href)\s*=\s*'([^']+)'/i);
      const titleMatch =
        attrs.match(/\btitle\s*=\s*"([^"]+)"/i) ||
        attrs.match(/\btitle\s*=\s*'([^']+)'/i);
      const rawTarget = (srcMatch?.[1] || "").trim();
      if (!rawTarget) return "";
      const safeTarget = rawTarget.replace(/[()]/g, (c) => (c === "(" ? "%28" : "%29"));
      const baseName = rawTarget.split(/[\\/]/).pop() || rawTarget;
      const label = (titleMatch?.[1] || baseName).trim();
      return `[${label}](${safeTarget})`;
    },
  );

  return text.replace(/@@GD_EMBED_CODE_(\d+)@@/g, (_, i) => codeSegments[Number(i)] ?? "");
}
