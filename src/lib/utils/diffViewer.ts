/**
 * Pure unified diff parsing and workspace path resolution utilities.
 * Intentionally dependency-free so unit tests execute directly under Node.js.
 */

export interface ParsedDiffLine {
  type: "add" | "delete" | "context" | "header";
  content: string;
  oldLine?: number;
  newLine?: number;
}

/**
 * Resolves a repository/workspace-relative file path against a base workspace path
 * using Windows-friendly separator normalization when opening/revealing locally.
 */
export function resolveWorkspaceFilePath(relPath: string, workspacePath?: string | null): string {
  if (!relPath) return "";
  if (/^(?:[a-zA-Z]:[/\\]|\\\\|\/)/.test(relPath)) return relPath;
  if (!workspacePath) return relPath;
  const base = workspacePath.replace(/[/\\]+$/, "");
  const cleanRel = relPath.replace(/^(?:\.?[/\\])+/, "");
  return `${base}\\${cleanRel}`.replace(/\//g, "\\");
}

/**
 * Parses unified diff text into structured hunk headers and numbered add/delete/context lines.
 */
export function parseUnifiedDiff(diffText?: string | null): ParsedDiffLine[] {
  if (!diffText) return [];
  if (diffText.startsWith("No substantive")) {
    return [];
  }

  const rawLines = diffText.split(/\r?\n/);
  const result: ParsedDiffLine[] = [];

  let oldLineNum = 0;
  let newLineNum = 0;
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
      continue;
    }

    if (line.startsWith("\\ No newline at end of file")) {
      continue;
    }

    const inActiveHunk = inHunk && (oldRemaining > 0 || newRemaining > 0);
    if (!inActiveHunk) {
      if (
        line.startsWith("index ") ||
        line.startsWith("new file mode") ||
        line.startsWith("deleted file mode") ||
        line.startsWith("similarity index") ||
        line.startsWith("rename from") ||
        line.startsWith("rename to")
      ) {
        atFileHeader = true;
        inHunk = false;
        continue;
      }

      if (line === "---" || line.startsWith("--- ")) {
        if (atFileHeader || inHunk) {
          atFileHeader = true;
          inHunk = false;
          continue;
        }
      }

      if ((line === "+++" || line.startsWith("+++ ")) && atFileHeader) {
        atFileHeader = false;
        continue;
      }
    }

    if (line.startsWith("@@")) {
      const match = line.match(/@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/);
      if (match) {
        oldLineNum = parseInt(match[1], 10);
        oldRemaining = match[2] !== undefined ? parseInt(match[2], 10) : 1;
        newLineNum = parseInt(match[3], 10);
        newRemaining = match[4] !== undefined ? parseInt(match[4], 10) : 1;
      } else {
        oldRemaining = Number.POSITIVE_INFINITY;
        newRemaining = Number.POSITIVE_INFINITY;
      }
      inHunk = true;
      atFileHeader = false;
      result.push({
        type: "header",
        content: line,
      });
      continue;
    }

    atFileHeader = false;
    if (line.startsWith("+")) {
      if (newRemaining > 0) newRemaining--;
      result.push({
        type: "add",
        content: line.slice(1),
        newLine: newLineNum++,
      });
    } else if (line.startsWith("-")) {
      if (oldRemaining > 0) oldRemaining--;
      result.push({
        type: "delete",
        content: line.slice(1),
        oldLine: oldLineNum++,
      });
    } else if (line.startsWith(" ")) {
      if (oldRemaining > 0) oldRemaining--;
      if (newRemaining > 0) newRemaining--;
      result.push({
        type: "context",
        content: line.slice(1),
        oldLine: oldLineNum++,
        newLine: newLineNum++,
      });
    } else if (line.length > 0) {
      if (oldRemaining > 0) oldRemaining--;
      if (newRemaining > 0) newRemaining--;
      result.push({
        type: "context",
        content: line,
      });
    }
  }

  return result;
}
