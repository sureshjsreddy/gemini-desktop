<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import type {
    GlobalCliSettings,
    SaveGlobalCliSettingsPayload,
    CliEngine,
    AgyConversationsListResult,
    AgyConversationOpResult,
    GeminiRuntimeInsights,
    Workspace,
  } from "#lib/types.ts";
  import { dialogManager } from "#lib/dialog.svelte.ts";
  import {
    Sliders,
    Zap,
    History,
    FileCode,
    Filter,
    X,
    Check,
    Save,
    RefreshCw,
    FolderOpen,
    Copy,
    AlertCircle,
    Database,
    Trash2,
    Minimize2,
    Clock,
    BarChart3,
    ShieldCheck,
    ShieldAlert,
    Palette,
  } from "lucide-svelte";
  import Tooltip from "#lib/components/Tooltip.svelte";
  import EngineSwitcher from "#lib/components/EngineSwitcher.svelte";
  import CliPathStatusBanner from "#lib/components/CliPathStatusBanner.svelte";
  import ModalShell from "#lib/components/ModalShell.svelte";
  import { engineStore } from "#lib/stores/engineStore.svelte.ts";

  let {
    isOpen = false,
    activeWorkspace = null,
    onClose,
  }: {
    isOpen: boolean;
    activeWorkspace?: Workspace | null;
    onClose: () => void;
  } = $props();

  type TabType = "general" | "storage" | "insights" | "raw";
  let activeTab = $state<TabType>("general");

  // Gemini Runtime & Usage Insights State
  let insightsData = $state<GeminiRuntimeInsights | null>(null);
  let isLoadingInsights = $state(false);

  // Trajectory Storage State (agy conversations)
  let convSort = $state<"size" | "age">("size");
  let convLimit = $state(50);
  let convData = $state<AgyConversationsListResult | null>(null);
  let isLoadingConvs = $state(false);
  let isMutatingConvs = $state(false);
  let convActionResult = $state<AgyConversationOpResult | null>(null);

  let isLoading = $state(false);
  let isSaving = $state(false);
  let errorMessage = $state<string | null>(null);
  let successNotice = $state<string | null>(null);
  let hasCopiedPath = $state(false);

  // Settings State
  let activeEngine = $state<CliEngine>("gemini");
  let settingsFilePath = $state("");
  let chatCompressionEnabled = $state(false);
  let compressionThresholdPercent = $state(75);
  let maxSessionTurns = $state(-1);
  let requestTimeoutMs = $state<number | "">("");
  let respectGitIgnore = $state(true);
  let respectGeminiIgnore = $state(true);
  let retentionEnabled = $state(true);
  let retentionMaxAge = $state("30d");
  let rawJson = $state("");

  // Antigravity (agy) Specific Settings State
  let agyAgentMode = $state("auto");
  let showThinking = $state(true);
  let orchPlannerModel = $state("");
  let orchExecutorModel = $state("");
  let orchEffort = $state("");
  let orchRawExtra = $state<Record<string, any>>({});
  let agyAutoCompactOverride = $state("");
  let agyDisableEmbeddedRipgrep = $state(false);
  let agyUsageIndicatorContext = $state(false);
  let agyUsageIndicatorQuota = $state(false);
  let agyUsageIndicatorReset = $state(false);
  let agyPermAllowText = $state("");
  let agyPermAskText = $state("");
  let agyPermDenyText = $state("");
  let useG1Credits = $state(false);
  let showHeadlessSessions = $state(true);
  let terminalTitleEnabled = $state(false);
  let terminalTitleIsCustom = $state(false);

  let permAllowAskConflicts = $derived.by(() => {
    const parse = (raw: string) =>
      raw
        .split(/\r?\n/)
        .map((l) => l.trim())
        .filter((l) => l.length > 0);
    const askSet = new Set(parse(agyPermAskText));
    return parse(agyPermAllowText).filter((p) => askSet.has(p));
  });

  $effect(() => {
    if (isOpen) {
      loadSettings();
    }
  });

  function syncSettingsState(res: GlobalCliSettings) {
    settingsFilePath = res.filePath;
    chatCompressionEnabled = res.chatCompression.enabled;
    compressionThresholdPercent = Math.round(res.chatCompression.contextPercentageThreshold * 100);
    maxSessionTurns = res.maxSessionTurns;
    requestTimeoutMs = res.requestTimeoutMs && res.requestTimeoutMs > 0 ? res.requestTimeoutMs : "";
    respectGitIgnore = res.fileFiltering.respectGitIgnore;
    respectGeminiIgnore = res.fileFiltering.respectGeminiIgnore;
    retentionEnabled = res.sessionRetention.enabled;
    retentionMaxAge = res.sessionRetention.maxAge;
    rawJson = res.rawJson;
    agyAgentMode = res.agyAgentMode || "auto";
    showThinking = res.showThinking ?? true;
    const orch = res.orchestrator && typeof res.orchestrator === "object" ? res.orchestrator : {};
    // agy 1.6.4 uses `orchestrator.planner` / `orchestrator.executor` (case-insensitive model IDs).
    // Fall back to legacy `plannerModel` / `executorModel` for display and preserve all other keys.
    orchPlannerModel =
      typeof orch.planner === "string"
        ? orch.planner
        : typeof orch.plannerModel === "string"
          ? orch.plannerModel
          : "";
    orchExecutorModel =
      typeof orch.executor === "string"
        ? orch.executor
        : typeof orch.executorModel === "string"
          ? orch.executorModel
          : "";
    orchEffort = typeof orch.effort === "string" ? orch.effort : "";
    orchRawExtra = { ...orch };
    agyAutoCompactOverride = res.agyAutoCompactOverride || "";
    agyDisableEmbeddedRipgrep = res.agyDisableEmbeddedRipgrep ?? false;
    const indicators = res.usageIndicators || [];
    agyUsageIndicatorContext = indicators.includes("context");
    agyUsageIndicatorQuota = indicators.includes("quota");
    agyUsageIndicatorReset = indicators.includes("reset");
    agyPermAllowText = (res.permissions?.allow || []).join("\n");
    agyPermAskText = (res.permissions?.ask || []).join("\n");
    agyPermDenyText = (res.permissions?.deny || []).join("\n");
    useG1Credits = res.useG1Credits ?? false;
    showHeadlessSessions = res.showHeadlessSessions ?? true;
    if (res.terminalTitle === null || res.terminalTitle === undefined || typeof res.terminalTitle === "boolean") {
      terminalTitleIsCustom = false;
      terminalTitleEnabled = res.terminalTitle === true;
    } else {
      terminalTitleIsCustom = true;
      terminalTitleEnabled = false;
    }
  }

  async function loadSettings() {
    isLoading = true;
    errorMessage = null;
    successNotice = null;
    try {
      const [res] = await Promise.all([
        invoke<GlobalCliSettings>("get_global_cli_settings"),
        engineStore.refresh(),
      ]);
      syncSettingsState(res);
      activeEngine = engineStore.activeEngine;
      if (activeEngine !== "agy" && activeTab === "storage") {
        activeTab = "general";
      }
      if (activeEngine === "agy" && activeTab === "insights") {
        activeTab = "general";
      }
      if (activeEngine === "agy" && activeTab === "storage") {
        await loadConversations();
      } else if (activeEngine === "gemini") {
        void loadGeminiInsights();
      }
    } catch (e: any) {
      errorMessage = typeof e === "string" ? e : e?.message || "Failed to load global CLI settings.";
    } finally {
      isLoading = false;
    }
  }

  function formatTokenCount(n: number): string {
    if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
    if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
    return `${n}`;
  }

  function formatStorageBytes(bytes: number): string {
    if (bytes >= 1_048_576) return `${(bytes / 1_048_576).toFixed(1)} MB`;
    if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${bytes} B`;
  }

  function heatmapCellClass(tokens: number, maxTokens: number): string {
    if (tokens <= 0 || maxTokens <= 0) return "bg-surface-elevated border-subtle/60";
    const ratio = tokens / maxTokens;
    if (ratio >= 0.75) return "bg-emerald-400 border-emerald-300/60";
    if (ratio >= 0.45) return "bg-emerald-500/75 border-emerald-400/50";
    if (ratio >= 0.2) return "bg-emerald-500/45 border-emerald-500/40";
    return "bg-emerald-500/20 border-emerald-500/30";
  }

  async function loadGeminiInsights() {
    if (activeEngine !== "gemini") return;
    isLoadingInsights = true;
    try {
      insightsData = await invoke<GeminiRuntimeInsights>("get_gemini_runtime_insights", {
        workspacePath: activeWorkspace?.path || null,
      });
    } catch (e: any) {
      errorMessage = typeof e === "string" ? e : e?.message || "Failed to load Gemini runtime insights.";
    } finally {
      isLoadingInsights = false;
    }
  }

  async function loadConversations() {
    if (activeEngine !== "agy") return;
    isLoadingConvs = true;
    try {
      convData = await invoke<AgyConversationsListResult>("list_agy_conversations", {
        limit: convLimit,
        sort: convSort,
      });
    } catch (e: any) {
      errorMessage = typeof e === "string" ? e : e?.message || "Failed to list Antigravity conversations.";
    } finally {
      isLoadingConvs = false;
    }
  }

  async function handleCompactConversations(ids?: string[], dryRun: boolean = false) {
    if (isMutatingConvs) return;
    isMutatingConvs = true;
    convActionResult = null;
    errorMessage = null;
    try {
      const res = await invoke<AgyConversationOpResult>("compact_agy_conversations", {
        ids: ids && ids.length > 0 ? ids : null,
        dryRun,
        undo: false,
        deleteBackups: false,
      });
      convActionResult = res;
      if (res.success && !dryRun) {
        await loadConversations();
      }
    } catch (e: any) {
      errorMessage = typeof e === "string" ? e : e?.message || "Failed to compact conversations.";
    } finally {
      isMutatingConvs = false;
    }
  }

  async function handleCleanConversations(opts: {
    ids?: string[];
    keepRecent?: number;
    olderThan?: string;
    label: string;
  }) {
    if (isMutatingConvs) return;
    const confirmed = await dialogManager.confirm(
      `This will permanently remove matching saved Antigravity CLI trajectories (${opts.label}). Continue?`,
      {
        title: "Clean Saved Trajectories",
        confirmText: "Delete Trajectories",
        isDestructive: true,
      },
    );
    if (!confirmed) return;

    isMutatingConvs = true;
    convActionResult = null;
    errorMessage = null;
    try {
      const res = await invoke<AgyConversationOpResult>("clean_agy_conversations", {
        ids: opts.ids && opts.ids.length > 0 ? opts.ids : null,
        dryRun: false,
        keepRecent: opts.keepRecent ?? null,
        minSize: null,
        olderThan: opts.olderThan ?? null,
      });
      convActionResult = res;
      if (res.success) {
        await loadConversations();
      }
    } catch (e: any) {
      errorMessage = typeof e === "string" ? e : e?.message || "Failed to clean conversations.";
    } finally {
      isMutatingConvs = false;
    }
  }

  async function handleAfterEngineSwitch(updated: CliEngine) {
    activeEngine = updated;
    errorMessage = null;
    successNotice = null;
    await loadSettings();
    const desc = engineStore.getDescriptor(updated);
    successNotice = `Switched agent engine to ${desc.displayName}! All workspaces will now use this engine.`;
    setTimeout(() => {
      if (successNotice) successNotice = null;
    }, 4000);
  }

  async function handleSaveStructured() {
    isSaving = true;
    errorMessage = null;
    successNotice = null;
    try {
      let orchestratorPayload: Record<string, any> | null | undefined = undefined;
      if (activeEngine === "agy") {
        // Send explicit nulls for cleared keys so the backend merge helper removes them
        // while preserving any unrecognized keys (e.g. per-role effort) set by `agy`.
        const orchObj: Record<string, any> = {};
        if (orchPlannerModel.trim()) {
          orchObj.planner = orchPlannerModel.trim();
          if ("plannerModel" in orchRawExtra) orchObj.plannerModel = null;
        } else {
          orchObj.planner = null;
          if ("plannerModel" in orchRawExtra) orchObj.plannerModel = null;
        }
        if (orchExecutorModel.trim()) {
          orchObj.executor = orchExecutorModel.trim();
          if ("executorModel" in orchRawExtra) orchObj.executorModel = null;
        } else {
          orchObj.executor = null;
          if ("executorModel" in orchRawExtra) orchObj.executorModel = null;
        }
        orchObj.effort = orchEffort.trim() ? orchEffort.trim() : null;
        orchestratorPayload = orchObj;
      }

      let timeoutPayload: number | undefined = undefined;
      if (activeEngine !== "agy") {
        if (requestTimeoutMs !== "" && requestTimeoutMs !== null && requestTimeoutMs !== undefined) {
          const parsedTimeout = Math.floor(Number(requestTimeoutMs));
          if (!Number.isFinite(parsedTimeout) || parsedTimeout < 1000) {
            errorMessage = "API Request Timeout must be blank (CLI default) or at least 1000 ms (1 second).";
            isSaving = false;
            return;
          }
          timeoutPayload = parsedTimeout;
        } else {
          timeoutPayload = 0;
        }
      }

      const parseRuleLines = (raw: string): string[] =>
        raw
          .split(/\r?\n/)
          .map((l) => l.trim())
          .filter((l) => l.length > 0);

      const selectedIndicators: string[] = [];
      if (agyUsageIndicatorContext) selectedIndicators.push("context");
      if (agyUsageIndicatorQuota) selectedIndicators.push("quota");
      if (agyUsageIndicatorReset) selectedIndicators.push("reset");

      const payload: SaveGlobalCliSettingsPayload = activeEngine === "agy"
        ? {
            agyAgentMode: agyAgentMode.trim() || "auto",
            showThinking,
            orchestrator: orchestratorPayload,
            usageIndicators: selectedIndicators,
            permissions: {
              allow: parseRuleLines(agyPermAllowText),
              ask: parseRuleLines(agyPermAskText),
              deny: parseRuleLines(agyPermDenyText),
            },
            useG1Credits,
            showHeadlessSessions,
            ...(terminalTitleIsCustom ? {} : { terminalTitle: terminalTitleEnabled }),
            agyAutoCompactOverride: agyAutoCompactOverride.trim(),
            agyDisableEmbeddedRipgrep: agyDisableEmbeddedRipgrep,
          }
        : {
            chatCompression: {
              enabled: chatCompressionEnabled,
              contextPercentageThreshold: compressionThresholdPercent / 100,
            },
            maxSessionTurns: maxSessionTurns,
            requestTimeoutMs: timeoutPayload,
            fileFiltering: {
              respectGitIgnore: respectGitIgnore,
              respectGeminiIgnore: respectGeminiIgnore,
            },
            sessionRetention: {
              enabled: retentionEnabled,
              maxAge: retentionMaxAge,
            },
          };

      const updated = await invoke<GlobalCliSettings>("save_global_cli_settings", { payload });
      syncSettingsState(updated);
      successNotice = "Global CLI settings saved successfully!";
      setTimeout(() => {
        if (successNotice) successNotice = null;
      }, 3000);
    } catch (e: any) {
      errorMessage = typeof e === "string" ? e : e?.message || "Failed to save settings.";
    } finally {
      isSaving = false;
    }
  }

  async function handleSaveRawJson() {
    isSaving = true;
    errorMessage = null;
    successNotice = null;
    try {
      // Validate JSON parse in frontend first
      JSON.parse(rawJson);

      const payload: SaveGlobalCliSettingsPayload = {
        rawJson: rawJson,
      };

      const updated = await invoke<GlobalCliSettings>("save_global_cli_settings", { payload });
      syncSettingsState(updated);
      successNotice = "Global settings.json updated and formatted successfully!";
      setTimeout(() => {
        if (successNotice) successNotice = null;
      }, 3000);
    } catch (e: any) {
      errorMessage = typeof e === "string" ? e : e?.message || "Invalid JSON syntax.";
    } finally {
      isSaving = false;
    }
  }

  async function handleCopyPath() {
    if (!settingsFilePath) return;
    try {
      await navigator.clipboard.writeText(settingsFilePath);
      hasCopiedPath = true;
      setTimeout(() => (hasCopiedPath = false), 2000);
    } catch (e) {
      console.error("Failed to copy path", e);
    }
  }
</script>

<ModalShell
  {isOpen}
  {onClose}
  ariaLabelledby="cli-settings-title"
  backdropClass="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/60 backdrop-blur-xs animate-in fade-in duration-200"
  panelClass="bg-surface-elevated border border-theme-default rounded-xl shadow-2xl w-full max-w-2xl max-h-[90vh] flex flex-col overflow-hidden animate-in zoom-in-95 duration-200"
>
      <!-- Header -->
      <div class="flex items-center justify-between px-5 py-4 border-b border-subtle bg-surface/50">
        <div class="flex items-center gap-3">
          <div
            class="w-9 h-9 rounded-lg flex items-center justify-center text-white shadow-md shrink-0"
            style="background: var(--accent-gradient);"
          >
            <Sliders size={20} />
          </div>
          <div>
            <h2 id="cli-settings-title" class="text-sm font-semibold text-primary-theme flex items-center gap-2">
              {engineStore.getDescriptor(activeEngine).shortName} Global Settings
            </h2>
            <p class="text-xs text-muted-theme mt-0.5">
              Configure session compaction, turn limits, and token retention policies in <code class="font-mono text-secondary-theme">{settingsFilePath || engineStore.getDescriptor(activeEngine).globalSettingsHint}</code>.
            </p>
          </div>
        </div>
        <button
          type="button"
          onclick={onClose}
          class="p-1 rounded-lg text-secondary-theme hover:text-primary-theme hover:bg-surface-hover transition-colors cursor-pointer"
          aria-label="Close dialog"
        >
          <X size={18} />
        </button>
      </div>

      <!-- Navigation Tabs -->
      <div class="flex items-center border-b border-subtle bg-surface px-5 gap-2 pt-2">
        <button
          type="button"
          onclick={() => (activeTab = "general")}
          class="px-3 py-2 text-xs font-medium border-b-2 transition-colors flex items-center gap-2 cursor-pointer {activeTab === 'general' ? 'border-accent-theme text-accent-theme font-semibold' : 'border-transparent text-secondary-theme hover:text-primary-theme'}"
        >
          <Zap size={14} />
          <span>General &amp; Compaction</span>
        </button>

        {#if activeEngine === "agy"}
          <button
            type="button"
            onclick={() => {
              activeTab = "storage";
              if (!convData && !isLoadingConvs) {
                loadConversations();
              }
            }}
            class="px-3 py-2 text-xs font-medium border-b-2 transition-colors flex items-center gap-2 cursor-pointer {activeTab === 'storage' ? 'border-accent-theme text-accent-theme font-semibold' : 'border-transparent text-secondary-theme hover:text-primary-theme'}"
          >
            <Database size={14} />
            <span>CLI Trajectories</span>
            {#if convData}
              <span class="px-1.5 py-0.2 rounded-full text-[10px] font-mono bg-purple-500/15 text-purple-300 border border-purple-500/25">
                {convData.totalSize}
              </span>
            {/if}
          </button>
        {:else}
          <button
            type="button"
            onclick={() => {
              activeTab = "insights";
              if (!insightsData && !isLoadingInsights) {
                loadGeminiInsights();
              }
            }}
            class="px-3 py-2 text-xs font-medium border-b-2 transition-colors flex items-center gap-2 cursor-pointer {activeTab === 'insights' ? 'border-accent-theme text-accent-theme font-semibold' : 'border-transparent text-secondary-theme hover:text-primary-theme'}"
          >
            <BarChart3 size={14} />
            <span>Runtime &amp; Usage</span>
            {#if insightsData && insightsData.policyWarnings.length > 0}
              <span class="px-1.5 py-0.2 rounded-full text-[10px] font-mono bg-amber-500/15 text-amber-300 border border-amber-500/30">
                {insightsData.policyWarnings.length}
              </span>
            {/if}
          </button>
        {/if}

        <button
          type="button"
          onclick={() => (activeTab = "raw")}
          class="px-3 py-2 text-xs font-medium border-b-2 transition-colors flex items-center gap-2 cursor-pointer {activeTab === 'raw' ? 'border-accent-theme text-accent-theme font-semibold' : 'border-transparent text-secondary-theme hover:text-primary-theme'}"
        >
          <FileCode size={14} />
          <span>Raw JSON Editor</span>
        </button>
      </div>

      <!-- Content Area -->
      <div class="p-5 flex-1 overflow-y-auto space-y-4">
        {#if errorMessage}
          <div class="p-3 rounded-lg bg-rose-500/10 border border-rose-500/30 text-rose-300 text-xs flex items-center gap-2">
            <AlertCircle size={15} class="shrink-0 text-rose-400" />
            <span>{errorMessage}</span>
          </div>
        {/if}

        {#if successNotice}
          <div class="p-3 rounded-lg bg-emerald-500/10 border border-emerald-500/30 text-emerald-300 text-xs flex items-center gap-2">
            <Check size={15} class="shrink-0 text-emerald-400" />
            <span>{successNotice}</span>
          </div>
        {/if}

        {#if activeTab === "general"}
          <!-- Engine Selection Card -->
          <div class="p-4 rounded-lg border border-subtle bg-surface space-y-3">
            <div class="flex items-start justify-between">
              <div>
                <span class="text-xs font-semibold text-primary-theme flex items-center gap-2">
                  <Sliders size={14} class="text-accent-theme" />
                  Active Agent Engine
                </span>
                <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                  Select which underlying CLI agent runs across all your project workspaces and chat turns.
                </p>
              </div>
            </div>

            <EngineSwitcher variant="cards" onSwitch={handleAfterEngineSwitch} />

            <!-- Active Engine PATH Status / Quick Add -->
            <div class="mt-2.5">
              <CliPathStatusBanner engineId={activeEngine} />
            </div>
          </div>

          {#if activeEngine === "agy"}
            <!-- Antigravity CLI Native Settings -->
            <div class="p-4 rounded-lg border border-purple-500/25 bg-surface space-y-3">
              <div>
                <span class="text-xs font-semibold text-primary-theme flex items-center gap-2">
                  <Zap size={14} class="text-purple-400" />
                  Antigravity Agent Defaults (<code class="font-mono text-secondary-theme">agentMode &amp; showThinking</code>)
                </span>
                <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                  Persisted directly in <code class="font-mono text-secondary-theme">~/.gemini/antigravity-cli/settings.json</code>.
                </p>
              </div>

              <div class="grid grid-cols-2 gap-3 pt-1">
                <div>
                  <label for="agy-default-mode" class="block text-xs font-medium text-secondary-theme mb-1">Default Agent Mode</label>
                  <select
                    id="agy-default-mode"
                    bind:value={agyAgentMode}
                    class="w-full px-2.5 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-xs font-mono focus:outline-none focus:border-accent-theme"
                  >
                    <option value="auto">auto (Sandboxed Auto)</option>
                    <option value="default">default (request review)</option>
                    <option value="accept-edits">accept-edits (Auto-Edit)</option>
                    <option value="plan">plan (Read-Only Plan)</option>
                    <option value="fast">fast (Streamlined)</option>
                  </select>
                </div>

                <label class="flex items-center justify-between p-2.5 rounded-lg border border-subtle bg-surface-elevated cursor-pointer">
                  <div>
                    <span class="text-xs font-medium text-primary-theme">Stream Thinking Tokens</span>
                    <p class="text-[10px] text-muted-theme">Emit reasoning trace via <code>showThinking</code></p>
                  </div>
                  <input
                    type="checkbox"
                    bind:checked={showThinking}
                    class="rounded accent-purple-500"
                  />
                </label>
              </div>

              <label class="flex items-center justify-between p-2.5 rounded-lg border border-subtle bg-surface-elevated cursor-pointer">
                <div>
                  <span class="text-xs font-medium text-primary-theme">Use Google AI Credits (<code class="font-mono text-secondary-theme">useG1Credits</code>)</span>
                  <p class="text-[10px] text-muted-theme">Off by default. Honored by <code class="font-mono">agy acp</code> (1.6.2+) when quota runs out — consumes paid AI credits if enabled.</p>
                </div>
                <input
                  type="checkbox"
                  bind:checked={useG1Credits}
                  class="rounded accent-amber-500"
                />
              </label>

              <div class="grid grid-cols-2 gap-3">
                <label class="flex items-center justify-between p-2.5 rounded-lg border border-subtle bg-surface-elevated cursor-pointer">
                  <div class="pr-2">
                    <span class="text-xs font-medium text-primary-theme">Show Headless Sessions</span>
                    <p class="text-[10px] text-muted-theme">List <code class="font-mono">-p</code> runs in <code class="font-mono">/resume</code> &amp; Agent View (<code class="font-mono">showHeadlessSessions</code>; on by default in 1.6.4+).</p>
                  </div>
                  <input
                    type="checkbox"
                    bind:checked={showHeadlessSessions}
                    class="rounded accent-purple-500 shrink-0"
                  />
                </label>

                <label class="flex items-center justify-between p-2.5 rounded-lg border border-subtle bg-surface-elevated {terminalTitleIsCustom ? 'opacity-75 cursor-not-allowed' : 'cursor-pointer'}">
                  <div class="pr-2">
                    <span class="text-xs font-medium text-primary-theme">Terminal Tab Title</span>
                    {#if terminalTitleIsCustom}
                      <p class="text-[10px] text-amber-300">Custom <code class="font-mono">terminalTitle</code> config preserved — edit in Raw JSON or <code class="font-mono">/config</code>.</p>
                    {:else}
                      <p class="text-[10px] text-muted-theme">Opt-in dynamic status/session/project title in TUI (<code class="font-mono">terminalTitle</code>; off by default in 1.6.4+).</p>
                    {/if}
                  </div>
                  <input
                    type="checkbox"
                    bind:checked={terminalTitleEnabled}
                    disabled={terminalTitleIsCustom}
                    class="rounded accent-purple-500 shrink-0"
                  />
                </label>
              </div>
            </div>

            <div class="p-4 rounded-lg border border-subtle bg-surface space-y-3">
              <div>
                <span class="text-xs font-semibold text-primary-theme flex items-center gap-2">
                  <Sliders size={14} class="text-sky-400" />
                  Orchestrator Sub-Model Configuration (<code class="font-mono text-secondary-theme">orchestrator</code>)
                </span>
                <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                  Optional <code class="font-mono text-secondary-theme">planner</code> / <code class="font-mono text-secondary-theme">executor</code> model IDs (matched case-insensitively in <code class="font-mono">agy 1.6.4+</code>). Other keys saved by <code class="font-mono">/model</code> are preserved.
                </p>
              </div>

              <div class="grid grid-cols-3 gap-2.5">
                <div>
                  <label for="agy-orch-planner" class="block text-[11px] text-secondary-theme mb-1">Planner Model</label>
                  <input
                    id="agy-orch-planner"
                    type="text"
                    bind:value={orchPlannerModel}
                    placeholder="e.g. gemini-4-hydrogen-high"
                    class="w-full px-2.5 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-xs font-mono focus:outline-none focus:border-accent-theme"
                  />
                </div>
                <div>
                  <label for="agy-orch-executor" class="block text-[11px] text-secondary-theme mb-1">Executor Model</label>
                  <input
                    id="agy-orch-executor"
                    type="text"
                    bind:value={orchExecutorModel}
                    placeholder="e.g. gemini-4-carbon"
                    class="w-full px-2.5 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-xs font-mono focus:outline-none focus:border-accent-theme"
                  />
                </div>
                <div>
                  <label for="agy-orch-effort" class="block text-[11px] text-secondary-theme mb-1">Effort</label>
                  <select
                    id="agy-orch-effort"
                    bind:value={orchEffort}
                    class="w-full px-2.5 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-xs font-mono focus:outline-none focus:border-accent-theme"
                  >
                    <option value="">Unset</option>
                    <option value="low">low</option>
                    <option value="medium">medium</option>
                    <option value="high">high</option>
                    <option value="xhigh">xhigh</option>
                    <option value="max">max</option>
                  </select>
                </div>
              </div>
            </div>

            <div class="p-4 rounded-lg border border-subtle bg-surface space-y-3">
              <div>
                <span class="text-xs font-semibold text-primary-theme flex items-center gap-2">
                  <Filter size={14} class="text-emerald-400" />
                  Runtime Environment Overrides (Antigravity Only)
                </span>
                <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                  Injected automatically into spawned <code class="font-mono text-secondary-theme">agy acp</code> sessions without affecting Gemini CLI.
                </p>
              </div>

              <div class="grid grid-cols-2 gap-3">
                <div>
                  <label for="agy-compact-override" class="block text-[11px] text-secondary-theme mb-1">
                    <code>AGY_CLI_AUTO_COMPACT_OVERRIDE</code>
                  </label>
                  <input
                    id="agy-compact-override"
                    type="text"
                    bind:value={agyAutoCompactOverride}
                    placeholder="Blank (default) or e.g. 0.85 / 180000"
                    class="w-full px-2.5 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-xs font-mono focus:outline-none focus:border-accent-theme"
                  />
                </div>
                <label class="flex items-center justify-between p-2.5 rounded-lg border border-subtle bg-surface-elevated cursor-pointer">
                  <div>
                    <span class="text-xs font-medium text-primary-theme">Disable Embedded Ripgrep</span>
                    <p class="text-[10px] text-muted-theme">Sets <code>ANTIGRAVITY_DISABLE_EMBEDDED_RIPGREP=1</code></p>
                  </div>
                  <input
                    type="checkbox"
                    bind:checked={agyDisableEmbeddedRipgrep}
                    class="rounded accent-accent-theme"
                  />
                </label>
              </div>
            </div>

            <div class="p-4 rounded-lg border border-subtle bg-surface space-y-3">
              <div>
                <span class="text-xs font-semibold text-primary-theme">
                  Usage Indicators (<code class="font-mono text-secondary-theme">usageIndicators</code>)
                </span>
                <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                  Opt-in prompt divider and status-line indicators introduced in Antigravity CLI 1.5.28+ (1.5.30+ shows context percentage aligned with compaction ceiling).
                </p>
              </div>
              <div class="grid grid-cols-3 gap-2.5">
                <label class="flex items-center justify-between p-2.5 rounded-lg border border-subtle bg-surface-elevated cursor-pointer">
                  <span class="text-xs text-primary-theme font-medium">Context (<code>context</code>)</span>
                  <input type="checkbox" bind:checked={agyUsageIndicatorContext} class="rounded accent-accent-theme" />
                </label>
                <label class="flex items-center justify-between p-2.5 rounded-lg border border-subtle bg-surface-elevated cursor-pointer">
                  <span class="text-xs text-primary-theme font-medium">Quota (<code>quota</code>)</span>
                  <input type="checkbox" bind:checked={agyUsageIndicatorQuota} class="rounded accent-accent-theme" />
                </label>
                <label class="flex items-center justify-between p-2.5 rounded-lg border border-subtle bg-surface-elevated cursor-pointer">
                  <span class="text-xs text-primary-theme font-medium">Reset (<code>reset</code>)</span>
                  <input type="checkbox" bind:checked={agyUsageIndicatorReset} class="rounded accent-accent-theme" />
                </label>
              </div>
            </div>

            <div class="p-4 rounded-lg border border-subtle bg-surface space-y-3">
              <div>
                <span class="text-xs font-semibold text-primary-theme">
                  Saved Tool Permissions (<code class="font-mono text-secondary-theme">permissions</code>)
                </span>
                <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                  One pattern per line (<code class="font-mono">allow</code>, <code class="font-mono">ask</code>, <code class="font-mono">deny</code>) honored by <code class="font-mono">agy acp</code>. In 1.6.2+, saved <code class="font-mono">ask</code> rules always override <code class="font-mono">allow</code> for the same target.
                </p>
                {#if permAllowAskConflicts.length > 0}
                  <div class="mt-1.5 px-2.5 py-1.5 rounded-md bg-amber-500/10 border border-amber-500/30 text-[10px] text-amber-300">
                    Conflict: {permAllowAskConflicts.join(", ")} appears in both <code>allow</code> and <code>ask</code> — <code>ask</code> takes precedence.
                  </div>
                {/if}
              </div>
              <div class="grid grid-cols-3 gap-2.5">
                <div>
                  <label for="agy-perm-allow" class="block text-[11px] text-emerald-400 font-medium mb-1">Allow Rules</label>
                  <textarea
                    id="agy-perm-allow"
                    bind:value={agyPermAllowText}
                    rows="3"
                    placeholder="run_command(git status)"
                    class="w-full px-2.5 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-[11px] font-mono focus:outline-none focus:border-accent-theme resize-y"
                  ></textarea>
                </div>
                <div>
                  <label for="agy-perm-ask" class="block text-[11px] text-amber-400 font-medium mb-1">Ask Rules</label>
                  <textarea
                    id="agy-perm-ask"
                    bind:value={agyPermAskText}
                    rows="3"
                    placeholder="write_file(.env*)"
                    class="w-full px-2.5 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-[11px] font-mono focus:outline-none focus:border-accent-theme resize-y"
                  ></textarea>
                </div>
                <div>
                  <label for="agy-perm-deny" class="block text-[11px] text-rose-400 font-medium mb-1">Deny Rules</label>
                  <textarea
                    id="agy-perm-deny"
                    bind:value={agyPermDenyText}
                    rows="3"
                    placeholder="run_command(rm -rf *)"
                    class="w-full px-2.5 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-[11px] font-mono focus:outline-none focus:border-accent-theme resize-y"
                  ></textarea>
                </div>
              </div>
            </div>
          {:else}
          <!-- Card 1: Context Compression -->
          <div class="p-4 rounded-lg border border-subtle bg-surface space-y-3">
            <div class="flex items-start justify-between">
              <div>
                <span class="text-xs font-semibold text-primary-theme flex items-center gap-2">
                  <Zap size={14} class="text-accent-theme" />
                  Auto Context Compression
                </span>
                <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                  Automatically distill conversation history into a structured summary when tokens approach the context ceiling.
                </p>
              </div>
              <label class="relative inline-flex items-center cursor-pointer shrink-0">
                <input
                  type="checkbox"
                  bind:checked={chatCompressionEnabled}
                  class="sr-only peer"
                />
                <div class="w-9 h-5 bg-surface-elevated border border-theme-default peer-focus:outline-none rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:border-gray-300 after:border after:rounded-full after:h-4 after:w-4 after:transition-all peer-checked:bg-accent-theme"></div>
              </label>
            </div>

            {#if chatCompressionEnabled}
              <div class="pt-2 border-t border-subtle/50 space-y-2">
                <div class="flex items-center justify-between text-xs">
                  <span class="text-secondary-theme">Compression Trigger Threshold:</span>
                  <span class="font-mono font-semibold text-accent-theme">{compressionThresholdPercent}% of 1M Tokens</span>
                </div>
                <input
                  type="range"
                  min="50"
                  max="90"
                  step="5"
                  bind:value={compressionThresholdPercent}
                  class="w-full accent-accent-theme cursor-pointer"
                />
                <div class="flex justify-between text-[10px] text-muted-theme">
                  <span>50% (Conservative)</span>
                  <span>75% (Recommended)</span>
                  <span>90% (Max Capacity)</span>
                </div>
              </div>
            {/if}
          </div>

          <!-- Card 2: Session Turn Limit -->
          <div class="p-4 rounded-lg border border-subtle bg-surface space-y-3">
            <div>
              <span class="text-xs font-semibold text-primary-theme flex items-center gap-2">
                <History size={14} class="text-sky-400" />
                Maximum Session Turns (<code class="font-mono text-secondary-theme">model.maxSessionTurns</code>)
              </span>
              <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                Prevents runaway autonomous loops and context bloat by capping the maximum turns allowed per session.
              </p>
            </div>

            <div class="flex items-center gap-2 pt-1">
              <input
                type="number"
                bind:value={maxSessionTurns}
                class="w-32 px-3 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-xs font-mono focus:outline-none focus:border-accent-theme"
              />
              <div class="flex items-center gap-1.5">
                <button
                  type="button"
                  onclick={() => (maxSessionTurns = -1)}
                  class="px-2 py-1 rounded text-[11px] border border-theme-default hover:bg-surface-hover cursor-pointer transition-colors {maxSessionTurns === -1 ? 'bg-accent-theme/20 text-accent-theme border-accent-theme' : 'text-secondary-theme'}"
                >
                  Unlimited (-1)
                </button>
                <button
                  type="button"
                  onclick={() => (maxSessionTurns = 50)}
                  class="px-2 py-1 rounded text-[11px] border border-theme-default hover:bg-surface-hover cursor-pointer transition-colors {maxSessionTurns === 50 ? 'bg-accent-theme/20 text-accent-theme border-accent-theme' : 'text-secondary-theme'}"
                >
                  50 Turns
                </button>
                <button
                  type="button"
                  onclick={() => (maxSessionTurns = 100)}
                  class="px-2 py-1 rounded text-[11px] border border-theme-default hover:bg-surface-hover cursor-pointer transition-colors {maxSessionTurns === 100 ? 'bg-accent-theme/20 text-accent-theme border-accent-theme' : 'text-secondary-theme'}"
                >
                  100 Turns
                </button>
              </div>
            </div>
          </div>

          <!-- Card 2b: API Request Timeout -->
          <div class="p-4 rounded-lg border border-subtle bg-surface space-y-3">
            <div>
              <span class="text-xs font-semibold text-primary-theme flex items-center gap-2">
                <Clock size={14} class="text-amber-400" />
                API Request Timeout (<code class="font-mono text-secondary-theme">model.requestTimeoutMs</code>)
              </span>
              <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                Overrides Gemini CLI's 60s headers timeout across all auth modes (API key &amp; Vertex AI) and scales the 300s stream body timeout for slow high-thinking calls. Restart the CLI session after changing.
              </p>
            </div>

            <div class="flex items-center flex-wrap gap-2 pt-1">
              <div class="flex items-center gap-1.5">
                <input
                  type="number"
                  min="1000"
                  step="1000"
                  placeholder="Default (60000 ms)"
                  bind:value={requestTimeoutMs}
                  class="w-40 px-3 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-xs font-mono focus:outline-none focus:border-accent-theme"
                />
                <span class="text-[11px] text-muted-theme font-mono">ms</span>
              </div>
              <div class="flex items-center flex-wrap gap-1.5">
                <button
                  type="button"
                  onclick={() => (requestTimeoutMs = "")}
                  class="px-2 py-1 rounded text-[11px] border border-theme-default hover:bg-surface-hover cursor-pointer transition-colors {requestTimeoutMs === '' ? 'bg-accent-theme/20 text-accent-theme border-accent-theme' : 'text-secondary-theme'}"
                >
                  Default (60s)
                </button>
                <button
                  type="button"
                  onclick={() => (requestTimeoutMs = 180000)}
                  class="px-2 py-1 rounded text-[11px] border border-theme-default hover:bg-surface-hover cursor-pointer transition-colors {Number(requestTimeoutMs) === 180000 ? 'bg-accent-theme/20 text-accent-theme border-accent-theme' : 'text-secondary-theme'}"
                >
                  3 min (180s)
                </button>
                <button
                  type="button"
                  onclick={() => (requestTimeoutMs = 300000)}
                  class="px-2 py-1 rounded text-[11px] border border-theme-default hover:bg-surface-hover cursor-pointer transition-colors {Number(requestTimeoutMs) === 300000 ? 'bg-accent-theme/20 text-accent-theme border-accent-theme' : 'text-secondary-theme'}"
                >
                  5 min (300s)
                </button>
                <button
                  type="button"
                  onclick={() => (requestTimeoutMs = 900000)}
                  class="px-2 py-1 rounded text-[11px] border border-theme-default hover:bg-surface-hover cursor-pointer transition-colors {Number(requestTimeoutMs) === 900000 ? 'bg-accent-theme/20 text-accent-theme border-accent-theme' : 'text-secondary-theme'}"
                >
                  15 min (900s)
                </button>
              </div>
            </div>
          </div>

          <!-- Card 3: File Filtering & Ignore Policies -->
          <div class="p-4 rounded-lg border border-subtle bg-surface space-y-3">
            <div>
              <span class="text-xs font-semibold text-primary-theme flex items-center gap-2">
                <Filter size={14} class="text-emerald-400" />
                Context File Filtering (<code class="font-mono text-secondary-theme">context.fileFiltering</code>)
              </span>
              <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                Exclude repository ignore rules from agent searches to protect token context from build artifacts and huge datasets.
              </p>
            </div>

            <div class="grid grid-cols-2 gap-3 pt-1">
              <label class="flex items-center gap-2 p-2.5 rounded-lg border border-subtle bg-surface-elevated cursor-pointer">
                <input
                  type="checkbox"
                  bind:checked={respectGitIgnore}
                  class="rounded accent-accent-theme"
                />
                <div>
                  <span class="text-xs font-medium text-primary-theme">Respect .gitignore</span>
                  <p class="text-[10px] text-muted-theme">Skips node_modules, build, etc.</p>
                </div>
              </label>

              <label class="flex items-center gap-2 p-2.5 rounded-lg border border-subtle bg-surface-elevated cursor-pointer">
                <input
                  type="checkbox"
                  bind:checked={respectGeminiIgnore}
                  class="rounded accent-accent-theme"
                />
                <div>
                  <span class="text-xs font-medium text-primary-theme">Respect .geminiignore</span>
                  <p class="text-[10px] text-muted-theme">Dedicated token exclusions</p>
                </div>
              </label>
            </div>
          </div>

          <!-- Card 4: Retention Policy -->
          <div class="p-4 rounded-lg border border-subtle bg-surface space-y-3">
            <div class="flex items-start justify-between">
              <div>
                <span class="text-xs font-semibold text-primary-theme flex items-center gap-2">
                  <FolderOpen size={14} class="text-amber-400" />
                  Disk Session Retention (<code class="font-mono text-secondary-theme">general.sessionRetention</code>)
                </span>
                <p class="text-[11px] text-muted-theme mt-1 leading-relaxed">
                  Prune historical session cache files stored under <code class="font-mono text-secondary-theme">~/.gemini/tmp/</code>.
                </p>
              </div>
              <label class="relative inline-flex items-center cursor-pointer shrink-0">
                <input
                  type="checkbox"
                  bind:checked={retentionEnabled}
                  class="sr-only peer"
                />
                <div class="w-9 h-5 bg-surface-elevated border border-theme-default peer-focus:outline-none rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:border-gray-300 after:border after:rounded-full after:h-4 after:w-4 after:transition-all peer-checked:bg-accent-theme"></div>
              </label>
            </div>

            {#if retentionEnabled}
              <div class="flex items-center gap-2 pt-1 text-xs">
                <span class="text-secondary-theme">Retain session files for:</span>
                <select
                  bind:value={retentionMaxAge}
                  class="px-2.5 py-1 rounded-lg border border-theme-default bg-surface-elevated text-primary-theme text-xs font-mono focus:outline-none focus:border-accent-theme"
                >
                  <option value="7d">7 Days</option>
                  <option value="14d">14 Days</option>
                  <option value="30d">30 Days (Default)</option>
                  <option value="90d">90 Days</option>
                </select>
              </div>
            {/if}
          </div>
          {/if}

        {:else if activeTab === "storage" && activeEngine === "agy"}
          <!-- Antigravity CLI Trajectory Storage Tab (agy conversations) -->
          <div class="space-y-3">
            <div class="p-4 rounded-lg border border-purple-500/25 bg-surface space-y-3">
              <div class="flex items-start justify-between gap-3">
                <div>
                  <h3 class="text-xs font-semibold text-primary-theme flex items-center gap-1.5">
                    <Database size={14} class="text-purple-400" />
                    <span>Antigravity CLI Saved Trajectories (<code class="font-mono text-[11px]">agy conversations</code>)</span>
                  </h3>
                  <p class="text-[11px] text-muted-theme mt-0.5">
                    {#if convData}
                      {convData.totalCount} saved conversations occupying <strong class="text-primary-theme font-mono">{convData.totalSize}</strong> on disk.
                    {:else}
                      Inspect, compact idle trajectories, or prune old session storage under <code class="font-mono">~/.gemini/antigravity-cli/</code>.
                    {/if}
                  </p>
                </div>

                <div class="flex items-center gap-2 shrink-0">
                  <select
                    aria-label="Sort trajectories"
                    bind:value={convSort}
                    onchange={() => loadConversations()}
                    class="px-2 py-1.5 rounded-lg border border-theme-default bg-surface-elevated text-xs text-primary-theme font-mono focus:outline-none focus:border-accent-theme"
                  >
                    <option value="size">Sort: Size</option>
                    <option value="age">Sort: Age</option>
                  </select>

                  <button
                    type="button"
                    onclick={() => loadConversations()}
                    disabled={isLoadingConvs || isMutatingConvs}
                    class="px-2.5 py-1.5 rounded-lg border border-theme-default bg-surface-elevated hover:bg-surface-hover text-xs text-primary-theme flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
                  >
                    <RefreshCw size={12} class={isLoadingConvs ? "animate-spin" : ""} />
                    <span>Refresh</span>
                  </button>
                </div>
              </div>

              <!-- Bulk Maintenance Actions -->
              <div class="flex flex-wrap items-center gap-2 pt-2 border-t border-subtle">
                <button
                  type="button"
                  onclick={() => handleCompactConversations()}
                  disabled={isMutatingConvs || isLoadingConvs || !convData?.items.length}
                  class="px-2.5 py-1.5 rounded-lg bg-purple-600/90 hover:bg-purple-500 text-white text-[11px] font-medium flex items-center gap-1.5 transition-colors cursor-pointer disabled:opacity-40"
                >
                  <Minimize2 size={12} />
                  <span>Compact All Idle</span>
                </button>
                <button
                  type="button"
                  onclick={() => handleCleanConversations({ olderThan: "30d", label: "older than 30 days" })}
                  disabled={isMutatingConvs || isLoadingConvs || !convData?.items.length}
                  class="px-2.5 py-1.5 rounded-lg bg-surface-elevated hover:bg-rose-500/15 hover:text-rose-300 border border-theme-default hover:border-rose-500/30 text-secondary-theme text-[11px] font-medium flex items-center gap-1.5 transition-colors cursor-pointer disabled:opacity-40"
                >
                  <Trash2 size={12} />
                  <span>Clean &gt; 30d</span>
                </button>
                <button
                  type="button"
                  onclick={() => handleCleanConversations({ keepRecent: 20, label: "all except 20 most recent" })}
                  disabled={isMutatingConvs || isLoadingConvs || !convData || convData.totalCount <= 20}
                  class="px-2.5 py-1.5 rounded-lg bg-surface-elevated hover:bg-rose-500/15 hover:text-rose-300 border border-theme-default hover:border-rose-500/30 text-secondary-theme text-[11px] font-medium flex items-center gap-1.5 transition-colors cursor-pointer disabled:opacity-40"
                >
                  <Trash2 size={12} />
                  <span>Keep 20 Recent</span>
                </button>
              </div>
            </div>

            {#if convActionResult}
              <div class="p-3 rounded-lg border text-xs {convActionResult.success ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-300' : 'border-rose-500/30 bg-rose-500/10 text-rose-300'}">
                <div class="font-medium">{convActionResult.message}</div>
                {#if convActionResult.output && convActionResult.output !== convActionResult.message}
                  <pre class="mt-1.5 text-[10px] font-mono whitespace-pre-wrap max-h-24 overflow-y-auto opacity-85">{convActionResult.output}</pre>
                {/if}
              </div>
            {/if}

            {#if isLoadingConvs && !convData}
              <div class="p-6 text-center text-xs text-muted-theme flex items-center justify-center gap-2">
                <RefreshCw size={14} class="animate-spin text-purple-400" />
                <span>Scanning Antigravity CLI trajectories...</span>
              </div>
            {:else if convData && convData.items.length === 0}
              <div class="p-6 text-center text-xs text-muted-theme rounded-lg border border-subtle bg-surface">
                No saved CLI trajectories found.
              </div>
            {:else if convData}
              <div class="rounded-lg border border-subtle bg-surface overflow-hidden">
                <div class="max-h-72 overflow-y-auto divide-y divide-subtle/60">
                  {#each convData.items as item (item.id)}
                    <div class="px-3.5 py-2.5 flex items-center justify-between gap-3 hover:bg-surface-hover/50 text-xs">
                      <div class="min-w-0 flex-1">
                        <div class="flex items-center gap-2 min-w-0">
                          <span class="font-medium text-primary-theme truncate">{item.title || "Untitled conversation"}</span>
                          <span class="px-1.5 py-0.2 rounded text-[10px] font-mono bg-surface-elevated border border-subtle text-secondary-theme shrink-0">
                            {item.status}
                          </span>
                        </div>
                        <div class="text-[10px] font-mono text-muted-theme mt-0.5 flex items-center gap-2.5 truncate">
                          <span>{item.size}</span>
                          <span>&bull;</span>
                          <span>{item.modified}</span>
                          <span>&bull;</span>
                          <span class="truncate opacity-80">{item.id}</span>
                        </div>
                      </div>

                      <div class="flex items-center gap-1.5 shrink-0">
                        <button
                          type="button"
                          onclick={() => handleCompactConversations([item.id])}
                          disabled={isMutatingConvs}
                          class="p-1.5 rounded-md border border-subtle bg-surface-elevated hover:bg-purple-500/15 hover:text-purple-300 text-secondary-theme transition-colors cursor-pointer disabled:opacity-40"
                          title="Compact this trajectory (keeps backup)"
                          aria-label={`Compact ${item.id}`}
                        >
                          <Minimize2 size={12} />
                        </button>
                        <button
                          type="button"
                          onclick={() => handleCleanConversations({ ids: [item.id], label: item.title || item.id })}
                          disabled={isMutatingConvs}
                          class="p-1.5 rounded-md border border-subtle bg-surface-elevated hover:bg-rose-500/15 hover:text-rose-300 text-secondary-theme transition-colors cursor-pointer disabled:opacity-40"
                          title="Delete this saved trajectory"
                          aria-label={`Delete ${item.id}`}
                        >
                          <Trash2 size={12} />
                        </button>
                      </div>
                    </div>
                  {/each}
                </div>
              </div>
            {/if}
          </div>

        {:else if activeTab === "insights" && activeEngine === "gemini"}
          <!-- Gemini CLI Runtime & Usage Insights Tab -->
          <div class="space-y-4">
            {#if isLoadingInsights && !insightsData}
              <div class="py-10 text-center text-xs text-muted-theme">
                Analyzing Gemini CLI usage stats, themes, temp cache, and policy TOML rules...
              </div>
            {:else if insightsData}
              {const maxDayTokens = $derived(Math.max(...insightsData.heatmapDays.map((d) => d.tokens), 1))}
              <!-- 16-Week Token Activity Heatmap -->
              <div class="p-4 rounded-lg border border-theme-default bg-surface space-y-3">
                <div class="flex items-start justify-between gap-3 flex-wrap">
                  <div>
                    <h3 class="text-xs font-semibold text-primary-theme flex items-center gap-1.5">
                      <BarChart3 size={14} class="text-emerald-400" />
                      <span>16-Week Token Activity Heatmap</span>
                    </h3>
                    <p class="text-[11px] text-muted-theme mt-0.5">
                      Aggregated from local chat history across sessions (aligned with Gemini CLI <code class="font-mono">/stats</code>).
                    </p>
                  </div>
                  <div class="flex items-center gap-2 text-[11px] font-mono">
                    <span class="px-2 py-0.5 rounded bg-surface-elevated border border-subtle text-primary-theme">
                      {formatTokenCount(insightsData.totalTokens)} tokens
                    </span>
                    <span class="px-2 py-0.5 rounded bg-surface-elevated border border-subtle text-secondary-theme">
                      {insightsData.activeDays}/112 active days
                    </span>
                    <span class="px-2 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/30 text-emerald-300">
                      {insightsData.currentStreak}d streak
                    </span>
                  </div>
                </div>

                <div class="overflow-x-auto pb-1">
                  <div class="inline-grid grid-flow-col grid-rows-7 gap-1">
                    {#each insightsData.heatmapDays as day (day.date)}
                      <div
                        class="w-3 h-3 rounded-[2px] border transition-colors {heatmapCellClass(day.tokens, maxDayTokens)}"
                        title={`${day.date}: ${day.tokens.toLocaleString()} tokens (${day.turns} ${day.turns === 1 ? "turn" : "turns"})`}
                      ></div>
                    {/each}
                  </div>
                </div>

                <div class="flex items-center justify-between text-[10px] text-muted-theme">
                  <span>{insightsData.heatmapDays[0]?.date || ""}</span>
                  <div class="flex items-center gap-1">
                    <span>Less</span>
                    <span class="w-2.5 h-2.5 rounded-[2px] border bg-surface-elevated border-subtle/60"></span>
                    <span class="w-2.5 h-2.5 rounded-[2px] border bg-emerald-500/20 border-emerald-500/30"></span>
                    <span class="w-2.5 h-2.5 rounded-[2px] border bg-emerald-500/45 border-emerald-500/40"></span>
                    <span class="w-2.5 h-2.5 rounded-[2px] border bg-emerald-500/75 border-emerald-400/50"></span>
                    <span class="w-2.5 h-2.5 rounded-[2px] border bg-emerald-400 border-emerald-300/60"></span>
                    <span>More</span>
                  </div>
                  <span>{insightsData.heatmapDays[insightsData.heatmapDays.length - 1]?.date || ""}</span>
                </div>
              </div>

              <!-- Custom Theme & Temp Cache Status -->
              <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
                <div class="p-3.5 rounded-lg border border-theme-default bg-surface space-y-2">
                  <div class="flex items-center justify-between">
                    <h4 class="text-xs font-semibold text-primary-theme flex items-center gap-1.5">
                      <Palette size={13} class="text-accent-theme" />
                      <span>CLI <code class="font-mono">theme.json</code></span>
                    </h4>
                    {#if insightsData.themeJson.exists}
                      <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                        Detected
                      </span>
                    {:else}
                      <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-surface-elevated text-muted-theme border border-subtle">
                        Not configured
                      </span>
                    {/if}
                  </div>
                  <div class="text-[10px] font-mono text-muted-theme truncate" title={insightsData.themeJson.path}>
                    {insightsData.themeJson.path}
                  </div>
                  {#if insightsData.themeJson.themeNames.length > 0}
                    <div class="flex flex-wrap gap-1 pt-0.5">
                      {#each insightsData.themeJson.themeNames as themeName}
                        <span class="text-[10px] font-mono px-2 py-0.5 rounded bg-surface-elevated border border-subtle text-primary-theme">
                          {themeName}
                        </span>
                      {/each}
                    </div>
                  {:else}
                    <p class="text-[11px] text-secondary-theme leading-relaxed">
                      Create <code class="font-mono">~/.gemini/theme.json</code> to define custom CLI color palettes (supported since Gemini CLI v0.74+).
                    </p>
                  {/if}
                </div>

                <div class="p-3.5 rounded-lg border border-theme-default bg-surface space-y-2">
                  <div class="flex items-center justify-between">
                    <h4 class="text-xs font-semibold text-primary-theme flex items-center gap-1.5">
                      <FolderOpen size={13} class="text-sky-400" />
                      <span>Temp &amp; Sandbox Storage</span>
                    </h4>
                    <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-300 border border-sky-500/30">
                      {formatStorageBytes(insightsData.tmpTotalBytes)}
                    </span>
                  </div>
                  <div class="text-[11px] text-secondary-theme">
                    <strong class="text-primary-theme font-mono">{insightsData.tmpFilesCount}</strong> files under <code class="font-mono">~/.gemini/tmp/</code>
                  </div>
                  <p class="text-[11px] text-muted-theme leading-relaxed">
                    Gemini CLI v0.74+ respects <code class="font-mono">GEMINI_CLI_HOME</code> and cleans stale checkpoint/sandbox temp caches cleanly on exit.
                  </p>
                </div>
              </div>

              <!-- Policy Engine RE2 & CommandRegex Linter -->
              <div class="p-4 rounded-lg border border-theme-default bg-surface space-y-2.5">
                <div class="flex items-center justify-between gap-2 flex-wrap">
                  <div class="flex items-center gap-1.5">
                    {#if insightsData.policyWarnings.length === 0}
                      <ShieldCheck size={14} class="text-emerald-400" />
                    {:else}
                      <ShieldAlert size={14} class="text-amber-400" />
                    {/if}
                    <h3 class="text-xs font-semibold text-primary-theme">
                      Policy TOML RE2 &amp; Regex Linter
                    </h3>
                  </div>
                  <span class="text-[10px] font-mono px-2 py-0.5 rounded bg-surface-elevated border border-subtle text-secondary-theme">
                    {insightsData.policyFilesScanned} policy file{insightsData.policyFilesScanned === 1 ? "" : "s"} scanned
                  </span>
                </div>

                <p class="text-[11px] text-muted-theme leading-relaxed">
                  Scans <code class="font-mono">~/.gemini/policies/*.toml</code>{activeWorkspace ? " & workspace .gemini/policies/*.toml" : ""} for RE2-incompatible lookarounds/backreferences and unanchored <code class="font-mono">commandRegex</code> patterns.
                </p>

                {#if insightsData.policyWarnings.length === 0}
                  <div class="p-2.5 rounded-md bg-emerald-500/10 border border-emerald-500/25 text-emerald-300 text-xs flex items-center gap-2">
                    <Check size={13} class="shrink-0" />
                    <span>No RE2 syntax or <code class="font-mono">commandRegex</code> anchor issues found.</span>
                  </div>
                {:else}
                  <div class="space-y-1.5 max-h-[200px] overflow-y-auto pr-1">
                    {#each insightsData.policyWarnings as warn, idx (`${warn.file}:${warn.line}:${idx}`)}
                      <div class="p-2.5 rounded-md bg-amber-500/10 border border-amber-500/25 text-xs space-y-1">
                        <div class="flex items-center gap-2 text-[10px] font-mono">
                          <span class="uppercase px-1.5 py-0.2 rounded bg-amber-500/20 text-amber-200">{warn.scope}</span>
                          <span class="text-primary-theme truncate" title={warn.file}>{warn.file}</span>
                          <span class="text-amber-300 shrink-0">L{warn.line}</span>
                        </div>
                        <p class="text-[11px] text-amber-200/90 leading-snug">{warn.message}</p>
                      </div>
                    {/each}
                  </div>
                {/if}
              </div>
            {/if}
          </div>

        {:else}
          <!-- Raw JSON Editor Tab -->
          <div class="space-y-3">
            <div class="flex items-center justify-between text-xs">
              <span class="text-muted-theme font-mono truncate max-w-[400px]">
                {settingsFilePath}
              </span>
              <button
                type="button"
                onclick={handleCopyPath}
                class="flex items-center gap-1 px-2 py-1 text-[11px] text-secondary-theme hover:text-primary-theme border border-theme-default rounded hover:bg-surface-hover cursor-pointer"
              >
                {#if hasCopiedPath}
                  <Check size={12} class="text-emerald-400" />
                  <span>Copied</span>
                {:else}
                  <Copy size={12} />
                  <span>Copy Path</span>
                {/if}
              </button>
            </div>

            {#if rawJson.includes('"[REDACTED]"')}
              <p class="text-[11px] text-amber-300 bg-amber-500/10 border border-amber-500/25 rounded px-2.5 py-1.5">
                Sensitive proxy credentials (<code class="font-mono">[REDACTED]</code>) are masked in preview and safely preserved on disk when saved unless you replace them.
              </p>
            {/if}

            <textarea
              bind:value={rawJson}
              rows={16}
              class="w-full p-3 font-mono text-xs rounded-lg border border-theme-default bg-surface-elevated text-primary-theme focus:outline-none focus:border-accent-theme leading-relaxed resize-none"
              placeholder={"{\n  // json settings\n}"}
            ></textarea>
            <p class="text-[11px] text-muted-theme">
              Directly edit the complete settings file. All non-standard keys are safely preserved upon save.
            </p>
          </div>
        {/if}
      </div>

      <!-- Footer -->
      <div class="px-5 py-3 border-t border-subtle bg-surface flex items-center justify-between">
        <button
          type="button"
          onclick={() => {
            if (activeTab === "storage") {
              loadConversations();
            } else if (activeTab === "insights") {
              loadGeminiInsights();
            } else {
              loadSettings();
            }
          }}
          disabled={isLoading || isSaving || isLoadingConvs || isLoadingInsights}
          class="flex items-center gap-1.5 px-3 py-1.5 text-xs text-secondary-theme hover:text-primary-theme rounded-lg hover:bg-surface-hover transition-colors border border-theme-default cursor-pointer disabled:opacity-50"
        >
          <RefreshCw size={13} class={isLoading || isLoadingConvs || isLoadingInsights ? "animate-spin" : ""} />
          <span>{activeTab === "storage" ? "Refresh List" : activeTab === "insights" ? "Refresh Insights" : "Reload"}</span>
        </button>

        <div class="flex items-center gap-2">
          <button
            type="button"
            onclick={onClose}
            class="px-3 py-1.5 text-xs text-secondary-theme hover:text-primary-theme rounded-lg hover:bg-surface-hover transition-colors border border-theme-default cursor-pointer"
          >
            {activeTab === "storage" || activeTab === "insights" ? "Close" : "Cancel"}
          </button>

          {#if activeTab !== "storage" && activeTab !== "insights"}
            <button
              type="button"
              onclick={activeTab === "raw" ? handleSaveRawJson : handleSaveStructured}
              disabled={isLoading || isSaving}
              class="flex items-center gap-1.5 px-4 py-1.5 text-xs font-semibold text-white rounded-lg transition-all shadow-md cursor-pointer disabled:opacity-50"
              style="background: var(--accent-gradient);"
            >
              {#if isSaving}
                <RefreshCw size={13} class="animate-spin" />
                <span>Saving...</span>
              {:else}
                <Save size={13} />
                <span>Save Settings</span>
              {/if}
            </button>
          {/if}
        </div>
      </div>
</ModalShell>
