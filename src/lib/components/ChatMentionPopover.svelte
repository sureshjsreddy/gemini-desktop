<script lang="ts">
  import type { MentionOption } from "#lib/types.ts";
  import {
    X,
    GitBranch,
    Folder,
    FileCode,
    ScrollText,
    MessageSquare,
    Terminal,
    Bot,
    ChevronRight,
    Loader2,
  } from "lucide-svelte";

  let {
    show = false,
    options = [],
    selectedIndex = 0,
    headerLabel = "Insert Reference or Context",
    isLoading = false,
    onSelect,
    onDismiss,
    onSelectIndex,
  }: {
    show: boolean;
    options: MentionOption[];
    selectedIndex: number;
    headerLabel?: string;
    isLoading?: boolean;
    onSelect: (option: MentionOption) => void;
    onDismiss: () => void;
    onSelectIndex?: (index: number) => void;
  } = $props();
</script>

{#if show && (options.length > 0 || isLoading)}
  <div
    class="fixed inset-0 z-35"
    onclick={onDismiss}
    role="presentation"
  ></div>
  <div class="absolute bottom-full left-0 mb-2 w-[420px] max-w-[calc(100vw-2rem)] max-h-72 overflow-y-auto bg-surface-elevated border border-subtle rounded-xl shadow-2xl py-1 z-40 text-xs backdrop-blur-md">
    <div class="px-3 py-1.5 text-[10px] font-semibold uppercase tracking-wider text-muted-theme border-b border-subtle flex items-center justify-between sticky top-0 bg-surface-elevated/95 backdrop-blur-xs z-10">
      <span class="flex items-center gap-1.5">
        <span class="text-accent-theme font-mono font-bold">@</span>
        <span>{headerLabel}</span>
        {#if isLoading}
          <Loader2 size={11} class="animate-spin text-accent-theme" />
        {/if}
      </span>
      <div class="flex items-center gap-2">
        <span class="font-mono text-[9px] opacity-75">↑↓ &bull; Enter/Tab &bull; Esc</span>
        <button
          type="button"
          onclick={onDismiss}
          class="p-0.5 rounded text-muted-theme hover:text-primary-theme hover:bg-surface transition-colors cursor-pointer"
          title="Dismiss (Esc)"
        >
          <X size={12} />
        </button>
      </div>
    </div>
    {#if options.length === 0 && isLoading}
      <div class="px-3 py-4 text-center text-[11px] text-muted-theme">
        Searching conversations...
      </div>
    {:else}
      {#each options as opt, idx (opt.id)}
        <button
          type="button"
          class="w-full px-3 py-2 text-left flex items-center gap-2.5 transition-colors cursor-pointer {idx === selectedIndex ? 'bg-accent-theme/15 text-accent-theme font-medium border-l-2 border-accent-theme' : 'hover:bg-surface-hover text-secondary-theme'}"
          onmousedown={(e) => {
            e.preventDefault();
            onSelect(opt);
          }}
          onmouseenter={() => onSelectIndex?.(idx)}
        >
          {#if opt.kind === "category"}
            {#if opt.label.startsWith("@rules")}
              <ScrollText size={14} class="text-emerald-400 shrink-0" />
            {:else if opt.label.startsWith("@conversation")}
              <MessageSquare size={14} class="text-cyan-400 shrink-0" />
            {:else if opt.label.startsWith("@terminal")}
              <Terminal size={14} class="text-amber-400 shrink-0" />
            {:else}
              <Bot size={14} class="text-indigo-400 shrink-0" />
            {/if}
          {:else if opt.kind === "rule"}
            <ScrollText size={14} class="text-emerald-400 shrink-0" />
          {:else if opt.kind === "conversation"}
            <MessageSquare size={14} class="text-cyan-400 shrink-0" />
          {:else if opt.kind === "terminal"}
            <Terminal size={14} class="text-amber-400 shrink-0" />
          {:else if opt.kind === "agent"}
            <Bot size={14} class="text-indigo-400 shrink-0" />
          {:else if opt.kind === "git"}
            <GitBranch size={14} class="text-amber-400 shrink-0" />
          {:else if opt.kind === "directory"}
            <Folder size={14} class="text-sky-400 shrink-0" />
          {:else}
            <FileCode size={14} class="text-accent-theme shrink-0" />
          {/if}
          <div class="truncate flex-1 min-w-0">
            <div class="flex items-center gap-1.5">
              <span class="truncate text-primary-theme text-xs {opt.kind === 'category' || opt.kind === 'conversation' || opt.kind === 'rule' ? 'font-medium' : 'font-mono'}">
                {opt.kind === "category" || opt.kind === "conversation" || opt.kind === "rule" ? opt.title : opt.label}
              </span>
              {#if opt.kind === "category"}
                <span class="px-1 py-0.2 rounded text-[9px] font-mono bg-surface border border-subtle text-muted-theme shrink-0">
                  {opt.label}
                </span>
              {/if}
            </div>
            <div class="truncate text-[10px] text-muted-theme font-sans">{opt.subtitle}</div>
          </div>
          {#if opt.keepOpen}
            <ChevronRight size={13} class="text-muted-theme shrink-0 opacity-75" />
          {/if}
        </button>
      {/each}
    {/if}
  </div>
{/if}
