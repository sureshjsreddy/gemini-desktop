import { marked } from "marked";
import hljs from "highlight.js";
import DOMPurify from "dompurify";
import katex from "katex";
import "katex/dist/katex.min.css";
import {
  ALLOWED_MARKDOWN_URI_REGEXP,
  classifyMarkdownLink,
  transformMathSegments,
} from "$lib/utils/markdownMath";

function escapeHtmlAttr(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/"/g, "&quot;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

// Custom renderer to format code blocks with language pills and copy buttons, plus rich file/web links
const renderer = new marked.Renderer();

renderer.link = function ({ href, title, text }) {
  const cleanHref = (href || "").trim();
  const safeHref = escapeHtmlAttr(cleanHref);
  const kind = classifyMarkdownLink(cleanHref);

  const rawTitle = title
    ? title
    : kind === "file"
      ? `Open ${cleanHref} in default app`
      : kind === "conversation"
        ? `Conversation reference: ${cleanHref}`
        : cleanHref;
  const displayTitle = `title="${escapeHtmlAttr(rawTitle)}"`;

  if (kind === "web") {
    return `<a href="${safeHref}" data-path="${safeHref}" target="_blank" rel="noopener noreferrer" class="chat-external-link inline-flex items-center gap-1 text-accent-theme hover:underline font-medium cursor-pointer" ${displayTitle}>${text}<svg class="inline-block w-3 h-3 ml-0.5 opacity-70" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 3h6v6"/><path d="M10 14L21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/></svg></a>`;
  }

  if (kind === "conversation") {
    return `<a href="${safeHref}" data-path="${safeHref}" class="chat-conversation-link inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md bg-accent-subtle/60 hover:bg-accent-subtle border border-accent-theme/30 text-accent-theme font-mono text-[11px] transition-all cursor-pointer my-0.5" ${displayTitle}><span>💬</span><span class="underline">${text}</span></a>`;
  }

  if (kind === "file") {
    return `<a href="${safeHref}" data-path="${safeHref}" class="chat-file-link inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md bg-surface-elevated/80 hover:bg-surface-hover border border-subtle hover:border-accent-theme/40 text-primary-theme font-mono text-[11px] transition-all cursor-pointer shadow-2xs group my-0.5" ${displayTitle}><span class="text-accent-theme text-xs">📄</span><span class="underline decoration-subtle group-hover:decoration-accent-theme">${text}</span><span class="text-[10px] text-muted-theme group-hover:text-accent-theme font-sans">↗</span></a>`;
  }

  return `<a href="${safeHref}" data-path="${safeHref}" class="text-accent-theme hover:underline cursor-pointer" ${displayTitle}>${text}</a>`;
};

renderer.code = function ({ text, lang }) {
  const validLang = lang && hljs.getLanguage(lang) ? lang : "plaintext";
  let highlighted = "";
  try {
    highlighted = hljs.highlight(text, { language: validLang }).value;
  } catch {
    highlighted = text;
  }

  const encodedRaw = encodeURIComponent(text);

  return `
    <div class="code-block my-3 rounded-xl overflow-hidden border border-subtle bg-code shadow-xs font-mono text-xs">
      <div class="flex items-center justify-between px-3.5 py-1.5 bg-code-header border-b border-subtle text-secondary-theme select-none">
        <span class="text-[11px] uppercase font-mono font-bold tracking-wider text-accent-theme">${validLang}</span>
        <button 
          type="button"
          class="copy-code-btn px-2.5 py-0.5 rounded text-[11px] bg-surface hover:bg-surface-hover text-secondary-theme hover:text-primary-theme border border-theme-default transition-colors cursor-pointer"
          data-code="${encodedRaw}"
          aria-label="Copy code block"
        >
          Copy
        </button>
      </div>
      <pre class="p-3.5 overflow-x-auto text-code font-mono text-xs leading-relaxed"><code class="hljs">${highlighted}</code></pre>
    </div>
  `;
};

marked.setOptions({
  renderer,
  gfm: true,
  breaks: true,
});

function renderKatexSegments(input: string): { processed: string; mathMap: Map<string, string> } {
  const mathMap = new Map<string, string>();
  let mathIdx = 0;

  const storeMath = (cleanExpr: string, displayMode: boolean): string | null => {
    if (!cleanExpr) return null;
    try {
      const rendered = katex.renderToString(cleanExpr, {
        displayMode,
        throwOnError: false,
        trust: false,
        output: "htmlAndMathml",
      });
      const token = `@@GD_MATH_${mathIdx++}@@`;
      mathMap.set(
        token,
        displayMode ? `<div class="katex-display-block">${rendered}</div>` : rendered
      );
      return token;
    } catch {
      return null;
    }
  };

  const processed = transformMathSegments(input, storeMath);
  return { processed, mathMap };
}

const MAX_MARKDOWN_CACHE = 300;
const markdownCache = new Map<string, string>();

export function renderMarkdown(content: string): string {
  if (!content) return "";
  // Strip any internal CLI control tags like [MODE_UPDATE] autoEdit
  let sanitized = content.replace(/\[MODE_UPDATE\]\s*[a-zA-Z0-9_]*/g, "").trim();
  // Autolink standalone file references like "📄 filename.ext:line" if not already wrapped in markdown link
  sanitized = sanitized.replace(/(^|[\s\n])📄\s+([a-zA-Z0-9_\-\.\/\\]+\.[a-zA-Z0-9_]+(?::\d+(?::\d+)?)?)(?!\))/g, "$1[$2]($2)");

  const cached = markdownCache.get(sanitized);
  if (cached !== undefined) {
    return cached;
  }

  const { processed, mathMap } = renderKatexSegments(sanitized);

  try {
    const rawHtml = marked.parse(processed) as string;
    const cleaned =
      typeof window !== "undefined" && DOMPurify && typeof DOMPurify.sanitize === "function"
        ? DOMPurify.sanitize(rawHtml, {
            ADD_TAGS: ["button", "svg", "path", "span"],
            ADD_ATTR: [
              "data-code",
              "data-path",
              "target",
              "rel",
              "title",
              "viewBox",
              "fill",
              "stroke",
              "stroke-width",
              "stroke-linecap",
              "stroke-linejoin",
            ],
            ALLOWED_URI_REGEXP: ALLOWED_MARKDOWN_URI_REGEXP,
          })
        : rawHtml;

    const finalHtml =
      mathMap.size === 0
        ? cleaned
        : cleaned.replace(/@@GD_MATH_\d+@@/g, (token) => mathMap.get(token) ?? token);

    if (markdownCache.size >= MAX_MARKDOWN_CACHE) {
      const oldestKey = markdownCache.keys().next().value;
      if (oldestKey !== undefined) {
        markdownCache.delete(oldestKey);
      }
    }
    markdownCache.set(sanitized, finalHtml);
    return finalHtml;
  } catch {
    return sanitized;
  }
}
