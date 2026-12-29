<script lang="ts">
  import { Info } from "lucide-svelte";
  import { parseUnifiedDiff } from "#lib/utils/diffViewer.ts";

  let {
    diffText = "",
    emptyFallback = "No line changes detected.",
  }: {
    diffText?: string;
    emptyFallback?: string;
  } = $props();

  let parsedLines = $derived(parseUnifiedDiff(diffText));
</script>

<div class="flex-1 overflow-auto font-mono text-xs p-2 select-text">
  {#if parsedLines.length === 0}
    <div class="p-8 text-center text-muted-theme flex flex-col items-center justify-center gap-3">
      <Info size={24} class="text-sky-400 opacity-80" />
      <p class="max-w-md text-xs leading-relaxed text-slate-300 font-sans whitespace-pre-line">
        {diffText || emptyFallback}
      </p>
    </div>
  {:else}
    <div class="min-w-full inline-block">
      {#each parsedLines as line}
        {#if line.type === "header"}
          <div class="px-3 py-1 bg-sky-950/30 text-sky-400 border-y border-sky-900/30 font-semibold my-1 select-none">
            {line.content}
          </div>
        {:else}
          <div
            class="flex items-start px-2 py-0.5 hover:bg-white/5 transition-colors {line.type === 'add'
              ? 'bg-emerald-950/20 text-emerald-200'
              : line.type === 'delete'
                ? 'bg-rose-950/20 text-rose-200'
                : 'text-secondary-theme'}"
          >
            <span class="w-10 text-right pr-2 select-none text-[11px] text-muted-theme shrink-0 opacity-60">
              {line.oldLine ?? ""}
            </span>
            <span class="w-10 text-right pr-3 select-none text-[11px] text-muted-theme shrink-0 opacity-60">
              {line.newLine ?? ""}
            </span>
            <span
              class="w-4 select-none shrink-0 font-bold {line.type === 'add'
                ? 'text-emerald-400'
                : line.type === 'delete'
                  ? 'text-rose-400'
                  : 'text-transparent'}"
            >
              {line.type === "add" ? "+" : line.type === "delete" ? "-" : " "}
            </span>
            <span class="flex-1 whitespace-pre-wrap break-all pl-1">{line.content}</span>
          </div>
        {/if}
      {/each}
    </div>
  {/if}
</div>
