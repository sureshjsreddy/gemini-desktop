import type { TerminalContextSnippet } from "#lib/types.ts";
import { MAX_TERMINAL_ATTACH_BYTES, truncateTerminalContext } from "#lib/utils/mentionFilter.ts";

class TerminalContextStore {
  snippets = $state<TerminalContextSnippet[]>([]);

  recordCommandLog(entry: {
    id: string;
    command: string;
    stdout: string;
    stderr: string;
    exitCode: number;
    timestamp: string;
  }) {
    const parts = [`$ ${entry.command}`];
    if (entry.stdout?.trim()) parts.push(entry.stdout.trimEnd());
    if (entry.stderr?.trim()) parts.push(`[stderr]\n${entry.stderr.trimEnd()}`);
    const content = truncateTerminalContext(parts.join("\n"), MAX_TERMINAL_ATTACH_BYTES);

    const next: TerminalContextSnippet = {
      id: entry.id,
      command: entry.command,
      content,
      exitCode: entry.exitCode,
      timestamp: entry.timestamp,
    };

    this.snippets = [next, ...this.snippets.filter((s) => s.id !== entry.id)].slice(0, 15);
  }

  clear() {
    this.snippets = [];
  }
}

export const terminalContextStore = new TerminalContextStore();
