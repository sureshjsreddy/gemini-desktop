import { invoke } from "@tauri-apps/api/core";
import { dialogManager } from "#lib/dialog.svelte.ts";
import type { FileSnippetResult, ParsedDebugError } from "#lib/types.ts";
import { parseDebugError } from "#lib/utils/debugParser.ts";

export interface VsSelectionContext {
  SelectedText?: string;
  FileName?: string;
  StartLine?: number;
  EndLine?: number;
  Language?: string;
}

function buildErrorSignature(parsed: ParsedDebugError): string {
  return `${parsed.exceptionType}:${parsed.filePath || ""}:${parsed.lineNumber || ""}`;
}

class DebugDoctorStore {
  activeError = $state<ParsedDebugError | null>(null);
  activeFileSnippet = $state<FileSnippetResult | null>(null);
  private dismissedErrorSignature = $state<string | null>(null);

  clear(): void {
    this.activeError = null;
    this.activeFileSnippet = null;
  }

  dismiss(): void {
    if (this.activeError) {
      this.dismissedErrorSignature = buildErrorSignature(this.activeError);
    }
    this.clear();
  }

  async loadError(parsed: ParsedDebugError, workspacePath?: string): Promise<void> {
    this.activeError = parsed;
    this.activeFileSnippet = null;

    if (parsed.filePath && parsed.lineNumber) {
      try {
        this.activeFileSnippet = await invoke<FileSnippetResult>("read_file_snippet", {
          filePath: parsed.filePath,
          targetLine: parsed.lineNumber,
          contextLines: 15,
          workspacePath,
        });
      } catch (e) {
        console.warn("Failed to load source snippet for debug exception:", e);
      }
    }
  }

  async checkClipboard(force = false, workspacePath?: string): Promise<void> {
    let clipText = "";
    try {
      clipText = await invoke<string>("get_clipboard_text");
    } catch {
      try {
        if (typeof navigator !== "undefined" && navigator.clipboard) {
          clipText = await navigator.clipboard.readText();
        }
      } catch {
        // Clipboard unavailable
      }
    }

    if (!clipText || !clipText.trim()) {
      if (force) {
        await dialogManager.alert(
          "No debug exception or stack trace detected on the clipboard.\n\nIn Visual Studio, click 'Copy details' on the Exception Helper dialog (or copy a stack trace from the Output window), then click Debug Doctor or press Ctrl+Alt+D.",
          "Debug Doctor"
        );
      }
      return;
    }

    const parsed = parseDebugError(clipText);
    if (!parsed) {
      if (force) {
        await dialogManager.alert(
          "The clipboard does not contain a recognized exception or stack trace.\n\nIn Visual Studio, click 'Copy details' on the Exception Helper dialog to copy the structured exception payload.",
          "Debug Doctor"
        );
      }
      return;
    }

    const signature = buildErrorSignature(parsed);
    if (!force && signature === this.dismissedErrorSignature) {
      return;
    }

    await this.loadError(parsed, workspacePath);
  }

  formatVsSelectionPrompt(ctx: VsSelectionContext): string {
    return ctx.SelectedText
      ? `Selected code from ${ctx.FileName} (lines ${ctx.StartLine}-${ctx.EndLine}):\n\`\`\`${ctx.Language || ""}\n${ctx.SelectedText}\n\`\`\`\n`
      : `Active file: ${ctx.FileName}\n`;
  }
}

export const debugDoctorStore = new DebugDoctorStore();
