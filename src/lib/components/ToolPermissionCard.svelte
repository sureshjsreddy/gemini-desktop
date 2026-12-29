<script lang="ts">
  import type { ToolPermissionPayload } from "#lib/types.ts";
  import {
    extractPermissionPreviewData,
    extractAutoReviewEscalationTrigger,
    formatPermissionLocation,
    collectPermissionPaths,
    isSensitivePermissionPath,
    restrictsPersistentPermissionGrant,
  } from "#lib/utils/permissionDiffs.ts";
  import {
    CheckCircle,
    XCircle,
    FileText,
    FileCode,
    Terminal,
    Server,
    MessageSquare,
    Send,
  } from "lucide-svelte";

  let {
    toolPermission,
    pendingCount = 0,
    onRespond,
  }: {
    toolPermission: ToolPermissionPayload;
    pendingCount?: number;
    onRespond: (requestId: number | string, optionId?: string, allowed?: boolean, answer?: string) => void;
  } = $props();

  let customAnswer = $state("");
  let rejectNote = $state("");
  let showRejectAmend = $state(false);
  let preview = $derived(extractPermissionPreviewData(toolPermission.content, toolPermission.parameters));
  let escalationTrigger = $derived(extractAutoReviewEscalationTrigger(toolPermission.auto_review));

  $effect(() => {
    // Reset free-form input and reject amendment state when advancing to a different permission prompt
    void toolPermission.request_id;
    customAnswer = "";
    rejectNote = "";
    showRejectAmend = false;
  });

  let isAskQuestion = $derived(
    (toolPermission.tool_name || "").toLowerCase().includes("askquestion") ||
    (toolPermission.tool_name || "").toLowerCase().includes("ask_question") ||
    (Array.isArray(toolPermission.questions) && toolPermission.questions.length > 0)
  );
  let isEditApproval = $derived(
    !isAskQuestion && (
      toolPermission.kind === "edit" ||
      preview.diffs.length > 0 ||
      /(?:write|edit|create|replace|patch)/i.test(toolPermission.tool_name || "")
    )
  );
  let hasSensitiveTarget = $derived(
    collectPermissionPaths(toolPermission).some((p) => isSensitivePermissionPath(p))
  );
  let persistentRestricted = $derived(
    restrictsPersistentPermissionGrant(toolPermission)
  );
</script>

<div class="w-full max-w-4xl lg:max-w-5xl xl:max-w-6xl 2xl:max-w-7xl mx-auto mb-3 p-4 bg-surface-elevated border-2 border-amber-500/50 rounded-xl shadow-xl transition-all duration-200">
  <div class="flex items-start justify-between gap-3">
    <div class="flex items-start gap-3">
      <div class="p-2 rounded-lg bg-amber-500/15 text-amber-500 border border-amber-500/30 mt-0.5 shrink-0">
        {#if isAskQuestion}
          <MessageSquare size={18} />
        {:else if toolPermission.kind === "edit"}
          <FileCode size={18} />
        {:else if toolPermission.kind === "read"}
          <FileText size={18} />
        {:else}
          <Terminal size={18} />
        {/if}
      </div>
      <div>
        <div class="flex items-center gap-2 flex-wrap">
          <span class="text-xs font-semibold text-primary-theme">
            {isAskQuestion ? "Agent Question:" : "Permission Request:"}
            <span class="font-mono text-accent-theme font-bold">{toolPermission.title || toolPermission.tool_name}</span>
          </span>
          {#if pendingCount > 1}
            <span class="px-2 py-0.5 rounded-full text-[10px] font-mono font-bold bg-amber-500/20 text-amber-300 border border-amber-500/40">
              1 of {pendingCount} queued
            </span>
          {/if}
          {#if toolPermission.kind}
            <span class="px-1.5 py-0.5 rounded text-[10px] font-mono uppercase font-semibold bg-amber-500/15 text-amber-600 dark:text-amber-400 border border-amber-500/30">
              {toolPermission.kind}
            </span>
          {/if}
          {#if toolPermission.mcp_server}
            <span class="px-2 py-0.5 rounded text-[10px] font-mono font-semibold bg-purple-500/15 text-purple-400 border border-purple-500/30 flex items-center gap-1">
              <Server size={11} class="shrink-0" />
              <span>MCP: {toolPermission.mcp_server}</span>
            </span>
          {/if}
          {#if toolPermission.requesting_subagent}
            <span class="px-2 py-0.5 rounded text-[10px] font-mono font-semibold bg-sky-500/15 text-sky-400 border border-sky-500/30">
              Subagent: {toolPermission.requesting_subagent}
            </span>
          {/if}
          {#if escalationTrigger}
            <span class="px-2 py-0.5 rounded text-[10px] font-semibold bg-rose-500/15 text-rose-400 border border-rose-500/30">
              Auto Review: {escalationTrigger}
            </span>
          {/if}
          {#if hasSensitiveTarget}
            <span class="px-2 py-0.5 rounded text-[10px] font-semibold bg-amber-500/20 text-amber-500 dark:text-amber-300 border border-amber-500/40">
              Sensitive Target
            </span>
          {/if}
          {#if persistentRestricted && !isAskQuestion}
            <span class="px-2 py-0.5 rounded text-[10px] font-medium bg-surface text-muted-theme border border-subtle">
              One-time only
            </span>
          {/if}
        </div>
        <div class="text-xs text-secondary-theme mt-0.5">
          {toolPermission.reason || (isAskQuestion ? "Provide an answer or select an option below to continue." : "CLI agent requests confirmation to execute this action.")}
        </div>
      </div>
    </div>
  </div>

  <!-- Structured AskQuestion Questions -->
  {#if Array.isArray(toolPermission.questions) && toolPermission.questions.length > 0}
    <div class="mt-2.5 space-y-2">
      {#each toolPermission.questions as q}
        <div class="p-2.5 bg-app rounded-lg border border-subtle text-xs space-y-1.5">
          {#if q.header}
            <div class="text-[10px] font-semibold uppercase tracking-wider text-accent-theme">{q.header}</div>
          {/if}
          <div class="text-primary-theme font-medium">{q.question}</div>
          {#if Array.isArray(q.options) && q.options.length > 0}
            <div class="flex flex-wrap gap-1.5 pt-1">
              {#each q.options as qopt}
                <button
                  type="button"
                  onclick={() => (customAnswer = qopt.label)}
                  class="px-2.5 py-1 rounded-md text-[11px] border transition-colors cursor-pointer {customAnswer === qopt.label ? 'bg-accent-theme/20 border-accent-theme text-accent-theme font-semibold' : 'bg-surface border-subtle text-secondary-theme hover:text-primary-theme'}"
                  title={qopt.description || qopt.label}
                >
                  {qopt.label}
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  <!-- Locations / Target Paths -->
  {#if toolPermission.locations && (Array.isArray(toolPermission.locations) ? toolPermission.locations.length > 0 : true)}
    <div class="mt-2.5 p-2.5 bg-app rounded-lg border border-subtle text-xs font-mono text-primary-theme">
      <div class="text-[10px] uppercase font-sans font-semibold text-muted-theme mb-1">Target Location:</div>
      {#if Array.isArray(toolPermission.locations)}
        {#each toolPermission.locations as loc}
          <div class="truncate select-all text-accent-theme font-medium">
            {formatPermissionLocation(loc)}
          </div>
        {/each}
      {:else}
        <div class="truncate select-all text-accent-theme font-medium">
          {formatPermissionLocation(toolPermission.locations)}
        </div>
      {/if}
    </div>
  {/if}

  <!-- Structured Diff Previews (e.g. agy 1.5.22 per-hunk edit_file diffs) -->
  {#if preview.diffs.length > 0}
    <div class="mt-2.5 space-y-2">
      {#each preview.diffs as hunk, idx}
        <div class="bg-app rounded-lg border border-subtle overflow-hidden text-xs font-mono">
          <div class="px-2.5 py-1.5 bg-surface-elevated border-b border-subtle flex items-center justify-between gap-2 text-[10px] font-sans">
            <div class="flex items-center gap-2 min-w-0">
              <span class="uppercase font-semibold text-muted-theme shrink-0">Diff Preview</span>
              {#if preview.diffs.length > 1}
                <span class="px-1.5 py-0.5 rounded bg-accent-theme/10 text-accent-theme font-semibold shrink-0">
                  Hunk {idx + 1} of {preview.diffs.length}
                </span>
              {/if}
              {#if hunk.path}
                <span class="font-mono text-primary-theme truncate select-all" title={hunk.path}>
                  {hunk.path}
                </span>
              {/if}
            </div>
            <div class="flex items-center gap-1.5 shrink-0 font-mono text-[10px]">
              {#if hunk.addedCount > 0}
                <span class="text-emerald-600 dark:text-emerald-400">+{hunk.addedCount}</span>
              {/if}
              {#if hunk.removedCount > 0}
                <span class="text-rose-600 dark:text-rose-400">-{hunk.removedCount}</span>
              {/if}
            </div>
          </div>
          <div class="max-h-52 overflow-auto py-1 text-[11px] leading-relaxed">
            {#each hunk.lines as line}
              <div
                class="px-2.5 whitespace-pre-wrap break-all {line.kind === 'added'
                  ? 'bg-emerald-500/10 text-emerald-700 dark:text-emerald-300'
                  : line.kind === 'removed'
                    ? 'bg-rose-500/10 text-rose-700 dark:text-rose-300'
                    : line.kind === 'truncated'
                      ? 'text-muted-theme italic py-0.5'
                      : 'text-secondary-theme'}"
              >
                <span class="inline-block w-3.5 select-none opacity-65">{line.kind === "added" ? "+" : line.kind === "removed" ? "-" : line.kind === "truncated" ? "" : " "}</span>{line.text}
              </div>
            {/each}
          </div>
        </div>
      {/each}
    </div>
  {/if}

  <!-- Structured Preview Text (when provided without diffs) -->
  {#if preview.texts.length > 0}
    <div class="mt-2.5 p-2.5 bg-app rounded-lg border border-subtle text-xs font-mono text-primary-theme max-h-40 overflow-y-auto space-y-1.5">
      <div class="text-[10px] uppercase font-sans font-semibold text-muted-theme">Preview:</div>
      {#each preview.texts as text}
        <pre class="text-[11px] whitespace-pre-wrap text-secondary-theme">{text}</pre>
      {/each}
    </div>
  {/if}

  <!-- Command or Parameters Detail -->
  {#if toolPermission.parameters}
    {#if toolPermission.parameters.CommandLine || toolPermission.parameters.command || toolPermission.parameters.cmd}
      <div class="mt-2.5 p-2.5 bg-app rounded-lg border border-subtle text-xs font-mono overflow-x-auto text-primary-theme">
        <div class="text-[10px] uppercase font-sans font-semibold text-muted-theme mb-1">Command:</div>
        <code class="text-emerald-600 dark:text-emerald-400 font-semibold">{toolPermission.parameters.CommandLine || toolPermission.parameters.command || toolPermission.parameters.cmd}</code>
      </div>
    {:else if typeof toolPermission.parameters === "object" && Object.keys(toolPermission.parameters).length > 0 && preview.diffs.length === 0 && preview.texts.length === 0 && !toolPermission.locations && !isAskQuestion}
      <div class="mt-2.5 p-2.5 bg-app rounded-lg border border-subtle text-xs font-mono text-primary-theme max-h-32 overflow-y-auto">
        <div class="text-[10px] uppercase font-sans font-semibold text-muted-theme mb-1">Parameters:</div>
        <pre class="text-[11px] whitespace-pre-wrap text-secondary-theme">{JSON.stringify(toolPermission.parameters, null, 2)}</pre>
      </div>
    {/if}
  {/if}

  {#if isAskQuestion}
    <div class="mt-3 flex items-center gap-2">
      <input
        type="text"
        bind:value={customAnswer}
        placeholder="Type custom answer or pick a suggested choice above..."
        onkeydown={(e) => {
          if (e.key === "Enter" && customAnswer.trim()) {
            e.preventDefault();
            onRespond(toolPermission.request_id, undefined, true, customAnswer.trim());
          }
        }}
        class="flex-1 px-3 py-1.5 rounded-lg bg-app border border-theme-default text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
      />
      <button
        type="button"
        disabled={!customAnswer.trim()}
        onclick={() => onRespond(toolPermission.request_id, undefined, true, customAnswer.trim())}
        class="px-3.5 py-1.5 rounded-lg bg-accent-theme hover:bg-accent-hover text-white font-semibold text-xs flex items-center gap-1.5 transition-colors cursor-pointer disabled:opacity-40"
      >
        <Send size={13} />
        <span>Send Answer</span>
      </button>
    </div>
  {/if}

  {#if isEditApproval && showRejectAmend}
    <div class="mt-3 space-y-1.5">
      <div class="flex items-center justify-between text-[10px] text-secondary-theme">
        <span class="font-semibold">Reject with amendment note</span>
        <button
          type="button"
          onclick={() => {
            showRejectAmend = false;
            rejectNote = "";
          }}
          class="text-muted-theme hover:text-primary-theme cursor-pointer"
        >
          Cancel
        </button>
      </div>
      <div class="flex items-end gap-2">
        <textarea
          bind:value={rejectNote}
          rows={Math.min(5, Math.max(1, rejectNote.split("\n").length))}
          placeholder="Tell the agent how to amend this edit (Enter rejects with note, Shift+Enter for newline)..."
          onkeydown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && rejectNote.trim()) {
              e.preventDefault();
              const rejectOpt = toolPermission.options?.find((o) => o.kind?.startsWith("reject"));
              onRespond(toolPermission.request_id, rejectOpt?.option_id, false, rejectNote.trim());
            }
          }}
          class="flex-1 px-3 py-1.5 rounded-lg bg-app border border-rose-500/40 text-xs text-primary-theme focus:outline-none focus:border-rose-400 resize-none max-h-28 overflow-y-auto"
        ></textarea>
        <button
          type="button"
          disabled={!rejectNote.trim()}
          onclick={() => {
            const rejectOpt = toolPermission.options?.find((o) => o.kind?.startsWith("reject"));
            onRespond(toolPermission.request_id, rejectOpt?.option_id, false, rejectNote.trim());
          }}
          class="px-3 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-xs font-semibold cursor-pointer disabled:opacity-40 shrink-0"
        >
          Reject &amp; Send
        </button>
      </div>
    </div>
  {/if}

  <!-- Dynamic Options Buttons -->
  <div class="flex items-center justify-end flex-wrap gap-2 mt-3.5">
    {#if isEditApproval && !showRejectAmend}
      <button
        type="button"
        onclick={() => (showRejectAmend = true)}
        class="mr-auto px-2.5 py-1.5 rounded-lg text-[11px] font-medium bg-surface hover:bg-surface-hover text-secondary-theme hover:text-rose-400 border border-subtle transition-colors cursor-pointer"
      >
        Amend &amp; Reject...
      </button>
    {/if}
    {#if toolPermission.options && toolPermission.options.length > 0}
      <div class="flex items-center flex-wrap gap-2 justify-end">
        {#each toolPermission.options as opt}
          <button
            onclick={() => onRespond(
              toolPermission.request_id,
              opt.option_id,
              opt.kind?.startsWith("allow") ?? true,
              (opt.kind?.startsWith("reject") ? rejectNote.trim() : customAnswer.trim()) || undefined
            )}
            class="px-3.5 py-1.5 rounded-lg text-xs font-semibold flex items-center gap-1.5 transition-all shadow-xs cursor-pointer {
              opt.kind?.startsWith('allow') || opt.name.toLowerCase().includes('allow')
                ? 'bg-emerald-600 hover:bg-emerald-500 text-white font-bold'
                : opt.kind?.startsWith('reject') || opt.name.toLowerCase().includes('reject') || opt.name.toLowerCase().includes('deny')
                ? 'bg-rose-500/15 hover:bg-rose-500/25 text-rose-600 dark:text-rose-300 border border-rose-500/30'
                : 'bg-surface hover:bg-surface-hover text-secondary-theme hover:text-primary-theme border border-theme-default'
            }"
          >
            {#if opt.kind?.startsWith("allow") || opt.name.toLowerCase().includes("allow")}
              <CheckCircle size={14} />
            {:else if opt.kind?.startsWith("reject") || opt.name.toLowerCase().includes("reject") || opt.name.toLowerCase().includes("deny")}
              <XCircle size={14} />
            {/if}
            <span>{opt.name}</span>
          </button>
        {/each}
      </div>
    {:else}
      <!-- Fallback standard Allow/Deny -->
      <div class="flex items-center gap-2 justify-end">
        <button
          onclick={() => onRespond(toolPermission.request_id, undefined, true, customAnswer.trim() || undefined)}
          class="px-3.5 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white font-bold text-xs flex items-center gap-1.5 transition-colors shadow-xs cursor-pointer"
        >
          <CheckCircle size={14} />
          <span>Allow</span>
        </button>
        <button
          onclick={() => onRespond(toolPermission.request_id, undefined, false)}
          class="px-3.5 py-1.5 rounded-lg bg-surface hover:bg-surface-hover text-secondary-theme hover:text-rose-500 hover:border-rose-500/40 font-semibold text-xs flex items-center gap-1.5 transition-colors border border-theme-default shadow-xs cursor-pointer"
        >
          <XCircle size={14} />
          <span>Deny</span>
        </button>
      </div>
    {/if}
  </div>
</div>
