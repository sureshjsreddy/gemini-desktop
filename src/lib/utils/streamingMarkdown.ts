/**
 * Pure block-boundary detector for incremental streaming Markdown rendering.
 * Intentionally dependency-free so Node.js unit tests can import it directly.
 */

export function isSafeStreamingBlockStart(line: string): boolean {
  if (!line) return false;
  const first = line[0];
  if (first === " " || first === "\t" || first === ">" || first === "|" || first === "[") {
    return false;
  }
  if (/^(?:[-*+]|\d+[.)])\s/.test(line) || /^(?:[-=]{2,})\s*$/.test(line)) {
    return false;
  }
  return true;
}

/**
 * Returns the byte/char index of the last safe top-level paragraph boundary where completed
 * Markdown blocks can be cached incrementally without splitting inside code fences,
 * multiline `$$...$$` math blocks, lists, tables, or blockquotes.
 */
export function findSafeStreamingSplitIndex(text: string): number {
  if (text.length < 240) return 0;

  let fenceChar: "`" | "~" | null = null;
  let fenceLen = 0;
  let inDisplayMath = false;
  let lastBlankEnd = -1;
  let lastSafeSplit = 0;

  let pos = 0;
  while (pos <= text.length) {
    const nl = text.indexOf("\n", pos);
    const end = nl === -1 ? text.length : nl;
    const line = text.slice(pos, end);
    const trimmed = line.trim();

    if (lastBlankEnd !== -1 && trimmed.length > 0) {
      if (
        !fenceChar &&
        !inDisplayMath &&
        pos >= 120 &&
        pos < text.length - 40 &&
        isSafeStreamingBlockStart(line)
      ) {
        lastSafeSplit = pos;
      }
      lastBlankEnd = -1;
    }

    const fenceMatch = line.match(/^\s{0,3}(`{3,}|~{3,})(.*)$/);
    if (fenceMatch) {
      const marker = fenceMatch[1];
      const ch = marker[0] as "`" | "~";
      if (!fenceChar) {
        fenceChar = ch;
        fenceLen = marker.length;
      } else if (fenceChar === ch && marker.length >= fenceLen && fenceMatch[2].trim() === "") {
        fenceChar = null;
        fenceLen = 0;
      }
    } else if (!fenceChar && trimmed.startsWith("$$")) {
      // Single-line $$...$$ stays closed; multiline $$ toggles display math state
      if (trimmed === "$$" || !trimmed.slice(2).includes("$$")) {
        inDisplayMath = !inDisplayMath;
      }
    }

    if (trimmed === "" && !fenceChar && !inDisplayMath) {
      lastBlankEnd = nl === -1 ? end : nl + 1;
    }

    if (nl === -1) break;
    pos = nl + 1;
  }

  return lastSafeSplit;
}
