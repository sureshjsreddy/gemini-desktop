<script lang="ts">
  import type { SearchResult } from "#lib/types.ts";
  import { Search, X, MessageSquare } from "lucide-svelte";
  import ModalShell from "#lib/components/ModalShell.svelte";
  import { parseHighlightSnippet } from "#lib/utils/mentionFilter.ts";

  let {
    isOpen = false,
    onClose,
    onSearch,
    onSelectResult,
  }: {
    isOpen: boolean;
    onClose: () => void;
    onSearch: (query: string) => Promise<SearchResult[]>;
    onSelectResult: (result: SearchResult) => void;
  } = $props();

  let query = $state("");
  let results: SearchResult[] = $state([]);
  let isSearching = $state(false);

  async function handleInput() {
    if (!query.trim()) {
      results = [];
      return;
    }
    isSearching = true;
    try {
      results = await onSearch(query.trim());
    } finally {
      isSearching = false;
    }
  }

  let searchInputEl: HTMLInputElement | null = $state(null);

  $effect(() => {
    if (isOpen) {
      setTimeout(() => searchInputEl?.focus(), 50);
    }
  });
</script>

<ModalShell
  {isOpen}
  {onClose}
  ariaLabel="Search conversation history"
  backdropClass="fixed inset-0 bg-black/60 backdrop-blur-xs z-50 flex items-start justify-center pt-24 p-4"
  panelClass="w-full max-w-xl bg-surface border border-theme-default rounded-2xl shadow-2xl overflow-hidden flex flex-col max-h-[70vh]"
>
      <!-- Search Input Header -->
      <div class="p-3 border-b border-subtle flex items-center gap-2.5 bg-surface-elevated/40">
        <Search size={16} class="text-accent-theme shrink-0" />
        <input
          type="text"
          bind:this={searchInputEl}
          bind:value={query}
          oninput={handleInput}
          placeholder="Search all conversations via SQLite FTS5... (Esc to close)"
          class="flex-1 bg-transparent text-primary-theme text-xs focus:outline-none placeholder:text-muted-theme"
        />
        <button type="button" onclick={onClose} class="p-1 text-secondary-theme hover:text-primary-theme rounded" aria-label="Close search">
          <X size={16} />
        </button>
      </div>

      <!-- Search Results List -->
      <div class="flex-1 overflow-y-auto p-2 space-y-1">
        {#if results.length === 0}
          <div class="py-12 text-center text-xs text-muted-theme">
            {#if query.trim()}
              {isSearching ? "Searching..." : "No messages matched your query."}
            {:else}
              Type anything to instantly search across historical conversations.
            {/if}
          </div>
        {:else}
          {#each results as res}
            <button
              type="button"
              onclick={() => {
                onSelectResult(res);
                onClose();
              }}
              class="w-full text-left p-3 rounded-xl hover:bg-surface-elevated border border-transparent hover:border-subtle transition-colors group"
            >
              <div class="flex items-center justify-between text-[11px] text-muted-theme mb-1">
                <span class="flex items-center gap-1.5 font-medium text-accent-theme">
                  <MessageSquare size={12} />
                  {res.session_title}
                </span>
                <span class="text-muted-theme uppercase">{res.role}</span>
              </div>
              <div class="text-xs text-secondary-theme line-clamp-2 select-none">
                {#each parseHighlightSnippet(res.snippet || "") as seg}
                  {#if seg.bold}
                    <b class="text-primary-theme font-semibold">{seg.text}</b>
                  {:else}
                    {seg.text}
                  {/if}
                {/each}
              </div>
            </button>
          {/each}
        {/if}
      </div>
</ModalShell>
