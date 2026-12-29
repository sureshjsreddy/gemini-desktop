<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import type {
    Workspace,
    AgyAgentPersona,
    CliEngine,
    AkboCliInstallStatus,
    PowerToolInstallResult,
    AgentSaveScope,
    SuggestedAgentDraft,
    SuggestWorkspaceAgentsResult,
  } from "#lib/types.ts";
  import {
    NATIVE_ANTIGRAVITY_AGENT_TOOLS,
    evaluateAkboGate,
    resolveSuggestedSaveScope,
    estimateApproxTokensFromChars,
    buildSavePayloadFromSuggestion,
    getCachedWorkspaceSuggestions,
    setCachedWorkspaceSuggestions,
  } from "#lib/utils/agentSuggestions.ts";
  import { PINNED_AKBO_CLI_VERSION } from "#lib/utils/mcpPresets.ts";
  import { dialogManager } from "#lib/dialog.svelte.ts";
  import ModalShell from "#lib/components/ModalShell.svelte";
  import Tooltip from "#lib/components/Tooltip.svelte";
  import {
    Bot,
    Plus,
    Trash2,
    Folder,
    RefreshCw,
    Search,
    Check,
    CheckCircle2,
    AlertCircle,
    Edit3,
    Shield,
    Wrench,
    Sparkles,
    Download,
    X,
  } from "lucide-svelte";

  let {
    isOpen = false,
    activeWorkspace = null,
    activeEngine = "agy",
    onClose,
    onSelectActiveAgent,
  }: {
    isOpen: boolean;
    activeWorkspace: Workspace | null;
    activeEngine?: CliEngine | string;
    onClose: () => void;
    onSelectActiveAgent: (agentName: string | undefined) => Promise<void>;
  } = $props();

  type TabType = "browse" | "suggest" | "editor";
  type ScopeFilter = "all" | "workspace" | "global" | "plugin" | "cli";

  const COMMON_TOOLS: string[] = [...NATIVE_ANTIGRAVITY_AGENT_TOOLS];

  let activeTab = $state<TabType>("browse");
  let scopeFilter = $state<ScopeFilter>("all");
  let searchQuery = $state("");
  let personas = $state<AgyAgentPersona[]>([]);
  let isLoading = $state(false);
  let isSaving = $state(false);
  let statusMessage = $state<{ text: string; type: "success" | "error" | "info" } | null>(null);

  // AKBO-powered AI suggestion state
  let akboStatus = $state<AkboCliInstallStatus | null>(null);
  let isCheckingAkbo = $state(false);
  let isInstallingAkbo = $state(false);
  let suggestCount = $state<number>(3);
  let suggestFocus = $state("");
  let suggestModelTier = $state<"fast" | "workspace">("fast");
  let isSuggesting = $state(false);
  let suggestResult = $state<SuggestWorkspaceAgentsResult | null>(null);
  let draftScopes = $state<Record<string, AgentSaveScope>>({});
  let selectedDraftNames = $state<string[]>([]);
  let savedDraftNames = $state<string[]>([]);
  let expandedPromptNames = $state<string[]>([]);
  let showDigestPreview = $state(false);

  // Create/Edit form state
  let formScope = $state<"workspace" | "global">("workspace");
  let formName = $state("");
  let formDescription = $state("");
  let formModel = $state("inherit");
  let formExecPolicy = $state("default");
  let formSubagent = $state(true);
  let formMainAgent = $state(true);
  let formTools = $state<string[]>(["read_file", "send_message"]);
  let formExtraTools = $state("");
  let formBody = $state("");
  let editingFilePath = $state<string | null>(null);
  let editingScope = $state<AgentSaveScope | null>(null);
  let editingName = $state<string | null>(null);
  let editingExtraFrontmatter = $state<string | null>(null);

  const STANDARD_MODEL_OPTIONS = ["inherit", "pro", "flash", "flash_lite"];
  const STANDARD_POLICY_OPTIONS = ["default", "sandbox"];
  let activeEditingMatchesOriginal = $derived(
    Boolean(
      editingFilePath &&
        editingScope === formScope &&
        editingName &&
        editingName.toLowerCase() === formName.trim().toLowerCase(),
    ),
  );

  let activePersonaName = $derived((activeWorkspace?.agent_name || "").trim());
  let akboGate = $derived(evaluateAkboGate(akboStatus));

  let filteredPersonas = $derived.by(() => {
    const q = searchQuery.trim().toLowerCase();
    return personas.filter((p) => {
      const pScope = (p.scope || (p.source === "agy" ? "cli" : "global")).toLowerCase();
      if (scopeFilter !== "all" && pScope !== scopeFilter) {
        return false;
      }
      if (!q) return true;
      return (
        p.name.toLowerCase().includes(q) ||
        (p.description || "").toLowerCase().includes(q) ||
        p.source.toLowerCase().includes(q)
      );
    });
  });

  async function loadAkboStatus() {
    isCheckingAkbo = true;
    try {
      akboStatus = await invoke<AkboCliInstallStatus>("get_akbo_cli_status");
    } catch {
      akboStatus = null;
    } finally {
      isCheckingAkbo = false;
    }
  }

  function hydrateSuggestDraftMaps(res: SuggestWorkspaceAgentsResult | null) {
    if (!res) {
      draftScopes = {};
      selectedDraftNames = [];
      return;
    }
    const nextScopes: Record<string, AgentSaveScope> = {};
    const nextSelected: string[] = [];
    for (const d of res.suggestions) {
      nextScopes[d.name] = resolveSuggestedSaveScope(
        undefined,
        d.recommendedScope,
        Boolean(activeWorkspace?.path),
      );
      nextSelected.push(d.name);
    }
    draftScopes = nextScopes;
    selectedDraftNames = nextSelected;
  }

  async function loadPersonas() {
    isLoading = true;
    try {
      personas = await invoke<AgyAgentPersona[]>("list_agy_agents", {
        workspacePath: activeWorkspace?.path || null,
      });
    } catch (e: any) {
      statusMessage = { text: `Failed to load agent personas: ${e}`, type: "error" };
      personas = [];
    } finally {
      isLoading = false;
    }
  }

  onMount(() => {
    if (isOpen) {
      if (!activeWorkspace?.path) {
        formScope = "global";
      }
      const cached = getCachedWorkspaceSuggestions(activeWorkspace?.path);
      if (cached) {
        suggestResult = cached;
        hydrateSuggestDraftMaps(cached);
      }
      loadPersonas();
      loadAkboStatus();
    }
  });

  async function handleInstallAkboStandalone() {
    isInstallingAkbo = true;
    statusMessage = {
      text: `Installing standalone akbo-cli@${PINNED_AKBO_CLI_VERSION} into local tools folder (no plugin/hooks written)...`,
      type: "info",
    };
    try {
      const res = await invoke<PowerToolInstallResult>("install_power_tool", {
        toolId: "akbo-cli",
      });
      statusMessage = { text: res.message, type: res.success ? "success" : "error" };
      await loadAkboStatus();
    } catch (e: any) {
      statusMessage = { text: `Failed to install standalone akbo-cli: ${e}`, type: "error" };
    } finally {
      isInstallingAkbo = false;
    }
  }

  async function handleSuggestAgents() {
    if (!activeWorkspace?.path) {
      statusMessage = { text: "Select an active workspace before scanning for agent suggestions.", type: "error" };
      return;
    }
    isSuggesting = true;
    statusMessage = {
      text: "Running 0-token AKBO harvest and generating workspace-tailored agent suggestions...",
      type: "info",
    };
    try {
      const res = await invoke<SuggestWorkspaceAgentsResult>("suggest_workspace_agents", {
        workspacePath: activeWorkspace.path,
        count: suggestCount,
        focusHint: suggestFocus.trim() || null,
        modelTier: suggestModelTier,
        workspaceModel: activeWorkspace.model || null,
      });
      suggestResult = res;
      savedDraftNames = [];
      expandedPromptNames = [];
      setCachedWorkspaceSuggestions(activeWorkspace.path, res);
      hydrateSuggestDraftMaps(res);
      statusMessage = {
        text: `Generated ${res.suggestions.length} agent suggestion(s) via ${res.engine} (${res.modelUsed}, ~${estimateApproxTokensFromChars(res.digestCharCount)} digest tokens).`,
        type: "success",
      };
    } catch (e: any) {
      statusMessage = { text: `Agent suggestion failed: ${e}`, type: "error" };
    } finally {
      isSuggesting = false;
    }
  }

  function setDraftScope(name: string, scope: AgentSaveScope) {
    draftScopes = { ...draftScopes, [name]: scope };
  }

  function toggleDraftSelected(name: string) {
    if (selectedDraftNames.includes(name)) {
      selectedDraftNames = selectedDraftNames.filter((n) => n !== name);
    } else {
      selectedDraftNames = [...selectedDraftNames, name];
    }
  }

  function togglePromptPreview(name: string) {
    if (expandedPromptNames.includes(name)) {
      expandedPromptNames = expandedPromptNames.filter((n) => n !== name);
    } else {
      expandedPromptNames = [...expandedPromptNames, name];
    }
  }

  async function handleSaveSuggestion(draft: SuggestedAgentDraft) {
    const scope = resolveSuggestedSaveScope(
      draftScopes[draft.name],
      draft.recommendedScope,
      Boolean(activeWorkspace?.path),
    );
    isSaving = true;
    try {
      const saved = await invoke<AgyAgentPersona>("save_custom_agent_definition", {
        payload: buildSavePayloadFromSuggestion(draft, scope, activeWorkspace?.path || null),
      });
      if (!savedDraftNames.includes(draft.name)) {
        savedDraftNames = [...savedDraftNames, draft.name];
      }
      statusMessage = {
        text: `Saved "${saved.name}" (${scope}) to ${saved.filePath || saved.source}.`,
        type: "success",
      };
      await loadPersonas();
    } catch (e: any) {
      statusMessage = { text: `Failed to save suggested agent "${draft.name}": ${e}`, type: "error" };
    } finally {
      isSaving = false;
    }
  }

  async function handleSaveSelectedSuggestions() {
    if (!suggestResult) return;
    const targets = suggestResult.suggestions.filter(
      (d) => selectedDraftNames.includes(d.name) && !savedDraftNames.includes(d.name),
    );
    if (targets.length === 0) return;

    isSaving = true;
    let savedCount = 0;
    const newlySaved: string[] = [];
    try {
      for (const draft of targets) {
        const scope = resolveSuggestedSaveScope(
          draftScopes[draft.name],
          draft.recommendedScope,
          Boolean(activeWorkspace?.path),
        );
        await invoke<AgyAgentPersona>("save_custom_agent_definition", {
          payload: buildSavePayloadFromSuggestion(draft, scope, activeWorkspace?.path || null),
        });
        newlySaved.push(draft.name);
        savedCount += 1;
      }
      savedDraftNames = Array.from(new Set([...savedDraftNames, ...newlySaved]));
      statusMessage = {
        text: `Created ${savedCount} custom agent(s) successfully.`,
        type: "success",
      };
      await loadPersonas();
    } catch (e: any) {
      if (newlySaved.length > 0) {
        savedDraftNames = Array.from(new Set([...savedDraftNames, ...newlySaved]));
        await loadPersonas();
      }
      statusMessage = {
        text: `Saved ${savedCount} of ${targets.length} agent(s) before error: ${e}`,
        type: "error",
      };
    } finally {
      isSaving = false;
    }
  }

  function customizeSuggestedDraft(draft: SuggestedAgentDraft) {
    formScope = resolveSuggestedSaveScope(
      draftScopes[draft.name],
      draft.recommendedScope,
      Boolean(activeWorkspace?.path),
    );
    formName = draft.name;
    formDescription = draft.description;
    formModel = draft.model || "inherit";
    formExecPolicy = draft.commandExecutionPolicy || "default";
    formSubagent = draft.subagent;
    formMainAgent = draft.mainAgent;
    formTools = draft.tools.filter((t) => COMMON_TOOLS.includes(t));
    formExtraTools = draft.tools.filter((t) => !COMMON_TOOLS.includes(t)).join(", ");
    formBody = draft.body;
    editingFilePath = null;
    editingScope = null;
    editingName = null;
    editingExtraFrontmatter = null;
    activeTab = "editor";
  }

  function resetEditorForNew() {
    formScope = activeWorkspace?.path ? "workspace" : "global";
    formName = "";
    formDescription = "";
    formModel = "inherit";
    formExecPolicy = "default";
    formSubagent = true;
    formMainAgent = true;
    formTools = ["read_file", "send_message"];
    formExtraTools = "";
    formBody = "";
    editingFilePath = null;
    editingScope = null;
    editingName = null;
    editingExtraFrontmatter = null;
  }

  function applyPreset(preset: "auditor" | "tester" | "researcher") {
    editingFilePath = null;
    editingScope = null;
    editingName = null;
    editingExtraFrontmatter = null;
    if (preset === "auditor") {
      formName = "code-auditor";
      formDescription = "Security and static analysis specialist for inspecting diffs and vulnerabilities.";
      formModel = "pro";
      formExecPolicy = "sandbox";
      formSubagent = true;
      formMainAgent = false;
      formTools = ["read_file", "run_command", "send_message"];
      formExtraTools = "";
      formBody =
        "# System Prompt\nYou are an expert code auditor. Inspect changes for security vulnerabilities, logic bugs, and regressions without editing files unless requested.";
    } else if (preset === "tester") {
      formName = "test-verifier";
      formDescription = "Runs test suites, reproduces failures, and reports verification evidence.";
      formModel = "inherit";
      formExecPolicy = "sandbox";
      formSubagent = true;
      formMainAgent = false;
      formTools = ["read_file", "run_command", "send_message"];
      formExtraTools = "";
      formBody =
        "# System Prompt\nRun the project's test and typecheck gates cleanly, quote exact failures, and report concise verification results.";
    } else {
      formName = "docs-researcher";
      formDescription = "Read-only specialist for tracing architecture, dependencies, and repository conventions.";
      formModel = "flash";
      formExecPolicy = "default";
      formSubagent = true;
      formMainAgent = true;
      formTools = ["read_file", "send_message"];
      formExtraTools = "";
      formBody =
        "# System Prompt\nExplore only the files needed to answer the query, cite exact file paths and symbols, and summarize findings concisely.";
    }
    activeTab = "editor";
  }

  function openEditPersona(p: AgyAgentPersona) {
    const resolvedScope: AgentSaveScope =
      p.scope === "workspace" && activeWorkspace?.path ? "workspace" : "global";
    formScope = resolvedScope;
    formName = p.name;
    formDescription = p.description || "";
    formModel = p.model || "inherit";
    formExecPolicy = p.commandExecutionPolicy || "default";
    formSubagent = p.subagent ?? true;
    formMainAgent = p.mainAgent ?? true;
    const allTools = p.tools || [];
    formTools = allTools.filter((t) => COMMON_TOOLS.includes(t));
    formExtraTools = allTools.filter((t) => !COMMON_TOOLS.includes(t)).join(", ");
    formBody = p.body || "";
    editingFilePath = p.filePath || null;
    editingScope = resolvedScope;
    editingName = p.name;
    editingExtraFrontmatter = p.extraFrontmatter || null;
    activeTab = "editor";
  }

  function toggleTool(tool: string) {
    if (formTools.includes(tool)) {
      formTools = formTools.filter((t) => t !== tool);
    } else {
      formTools = [...formTools, tool];
    }
  }

  async function handleSaveAgent() {
    const cleanName = formName.trim();
    if (!cleanName) {
      statusMessage = { text: "Agent name is required.", type: "error" };
      return;
    }
    if (!formDescription.trim()) {
      statusMessage = { text: "Description is required so Antigravity knows when to delegate.", type: "error" };
      return;
    }
    if (!formBody.trim()) {
      statusMessage = { text: "System prompt body cannot be empty.", type: "error" };
      return;
    }

    const extra = formExtraTools
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    const mergedTools = Array.from(new Set([...formTools, ...extra]));

    isSaving = true;
    statusMessage = { text: `Saving "${cleanName}"...`, type: "info" };
    try {
      const saved = await invoke<AgyAgentPersona>("save_custom_agent_definition", {
        payload: {
          scope: formScope,
          workspacePath: activeWorkspace?.path || null,
          name: cleanName,
          description: formDescription.trim(),
          body: formBody.trim(),
          tools: mergedTools,
          model: formModel === "inherit" ? null : formModel.trim(),
          subagent: formSubagent,
          mainAgent: formMainAgent,
          commandExecutionPolicy: formExecPolicy === "default" ? null : formExecPolicy,
          existingFilePath: activeEditingMatchesOriginal ? editingFilePath : null,
        },
      });
      statusMessage = {
        text: `Saved agent "${saved.name}" to ${saved.filePath || saved.source}.`,
        type: "success",
      };
      await loadPersonas();
      activeTab = "browse";
    } catch (e: any) {
      statusMessage = { text: `Failed to save agent: ${e}`, type: "error" };
    } finally {
      isSaving = false;
    }
  }

  async function handleDeleteAgent(p: AgyAgentPersona) {
    if (!p.filePath) return;
    const confirmed = await dialogManager.confirm(
      `Delete custom agent "${p.name}" from ${p.filePath}?`,
      { title: "Delete Custom Agent", isDestructive: true, confirmText: "Delete" },
    );
    if (!confirmed) return;

    isSaving = true;
    try {
      await invoke<boolean>("delete_custom_agent_definition", {
        filePath: p.filePath,
        workspacePath: activeWorkspace?.path || null,
      });
      if (activePersonaName.toLowerCase() === p.name.toLowerCase()) {
        await onSelectActiveAgent(undefined);
      }
      statusMessage = { text: `Deleted custom agent "${p.name}".`, type: "success" };
      await loadPersonas();
    } catch (e: any) {
      statusMessage = { text: `Failed to delete agent: ${e}`, type: "error" };
    } finally {
      isSaving = false;
    }
  }

  async function handleOpenDir(path: string | null | undefined) {
    if (!path) return;
    try {
      await invoke("open_agents_directory", { path });
    } catch (e: any) {
      statusMessage = { text: `Failed to open folder: ${e}`, type: "error" };
    }
  }

  async function handleUsePersona(name: string | undefined) {
    isSaving = true;
    try {
      await onSelectActiveAgent(name);
      statusMessage = {
        text: name
          ? `Active workspace persona set to "${name}" (--agent).`
          : "Reset workspace persona to Default agent.",
        type: "success",
      };
    } catch (e: any) {
      statusMessage = { text: `Failed to update workspace persona: ${e}`, type: "error" };
    } finally {
      isSaving = false;
    }
  }

  function formatScopeLabel(p: AgyAgentPersona): string {
    const sc = (p.scope || "").toLowerCase();
    if (sc === "workspace") return "Workspace";
    if (sc === "global") return "Global";
    if (sc === "plugin") return "Plugin";
    return "CLI";
  }

  function scopeBadgeClass(p: AgyAgentPersona): string {
    const sc = (p.scope || "").toLowerCase();
    if (sc === "workspace") return "bg-emerald-500/15 text-emerald-400 border-emerald-500/30";
    if (sc === "global") return "bg-sky-500/15 text-sky-400 border-sky-500/30";
    if (sc === "plugin") return "bg-purple-500/15 text-purple-400 border-purple-500/30";
    return "bg-surface text-secondary-theme border-subtle";
  }
</script>

<ModalShell
  {isOpen}
  {onClose}
  ariaLabel="Agent Personas & Subagents Manager"
  backdropClass="fixed inset-0 bg-black/60 backdrop-blur-xs z-50 flex items-center justify-center p-4 animate-in fade-in duration-200"
  panelClass="w-full max-w-4xl bg-surface-elevated border border-theme-default rounded-2xl shadow-2xl flex flex-col max-h-[88vh] overflow-hidden animate-in zoom-in-95 duration-150"
>
  <!-- Header -->
  <div class="px-6 py-4 border-b border-subtle flex items-center justify-between bg-surface/50">
    <div class="flex items-center gap-3">
      <div
        class="w-9 h-9 rounded-xl flex items-center justify-center text-white shadow-md shadow-black/20 shrink-0"
        style="background: var(--accent-gradient);"
      >
        <Bot size={18} />
      </div>
      <div>
        <div class="flex items-center gap-2 flex-wrap">
          <h2 class="text-sm font-semibold text-primary-theme">Agents & Custom Personas</h2>
          <span class="text-[10px] font-mono px-2 py-0.5 rounded bg-surface border border-subtle text-secondary-theme">
            Active: <strong class="text-accent-theme">{activePersonaName || "Default agent"}</strong>
          </span>
          {#if activeEngine !== "agy"}
            <span class="text-[10px] font-mono px-2 py-0.5 rounded bg-sky-500/15 text-sky-300 border border-sky-500/30">
              Subagent discovery · --agent applies on agy
            </span>
          {/if}
        </div>
        <p class="text-xs text-secondary-theme">
          Browse, create, and switch <code class="font-mono">.agents/agents/</code>, <code class="font-mono">.gemini/agents/</code> (incl. symlinks), &amp; <code class="font-mono">~/.gemini/config/agents/</code> personas.
        </p>
      </div>
    </div>

    <div class="flex items-center gap-2">
      <Tooltip text="Refresh Discovered Agents" position="bottom">
        <button
          type="button"
          onclick={loadPersonas}
          disabled={isLoading}
          class="p-1.5 text-secondary-theme hover:text-primary-theme hover:bg-surface rounded-lg transition-colors cursor-pointer disabled:opacity-50"
          aria-label="Refresh agents"
        >
          <RefreshCw size={15} class={isLoading ? "animate-spin" : ""} />
        </button>
      </Tooltip>
      <button
        type="button"
        onclick={onClose}
        class="p-1.5 text-secondary-theme hover:text-primary-theme hover:bg-surface rounded-lg transition-colors cursor-pointer"
        aria-label="Close modal"
      >
        <X size={18} />
      </button>
    </div>
  </div>

  <!-- Sub-tabs & Info -->
  <div class="px-6 pt-3 pb-2 border-b border-subtle flex items-center justify-between flex-wrap gap-2 bg-surface/30">
    <div class="flex items-center gap-1.5">
      <button
        type="button"
        onclick={() => (activeTab = "browse")}
        class="px-3 py-1.5 rounded-lg text-xs font-medium transition-colors cursor-pointer {activeTab === 'browse' ? 'bg-accent-theme/15 text-accent-theme border border-accent-theme/30 font-semibold' : 'text-secondary-theme hover:text-primary-theme hover:bg-surface'}"
      >
        Browse &amp; Switch ({personas.length})
      </button>
      <button
        type="button"
        onclick={() => (activeTab = "suggest")}
        class="px-3 py-1.5 rounded-lg text-xs font-medium flex items-center gap-1.5 transition-colors cursor-pointer {activeTab === 'suggest' ? 'bg-accent-theme/15 text-accent-theme border border-accent-theme/30 font-semibold' : 'text-secondary-theme hover:text-primary-theme hover:bg-surface'}"
      >
        <Sparkles size={13} />
        <span>AI Suggest</span>
        {#if suggestResult && suggestResult.suggestions.length > 0}
          <span class="px-1.5 py-0.2 rounded-full text-[10px] bg-accent-theme/20 text-accent-theme">
            {suggestResult.suggestions.length}
          </span>
        {/if}
      </button>
      <button
        type="button"
        onclick={() => {
          resetEditorForNew();
          activeTab = "editor";
        }}
        class="px-3 py-1.5 rounded-lg text-xs font-medium flex items-center gap-1 transition-colors cursor-pointer {activeTab === 'editor' ? 'bg-accent-theme/15 text-accent-theme border border-accent-theme/30 font-semibold' : 'text-secondary-theme hover:text-primary-theme hover:bg-surface'}"
      >
        <Plus size={13} />
        <span>Create / Edit Agent</span>
      </button>
    </div>

    {#if activePersonaName}
      <button
        type="button"
        onclick={() => handleUsePersona(undefined)}
        disabled={isSaving}
        class="px-2.5 py-1 rounded-lg text-[11px] text-secondary-theme hover:text-primary-theme border border-subtle hover:bg-surface transition-colors cursor-pointer"
      >
        Reset to Default agent
      </button>
    {/if}
  </div>

  {#if statusMessage}
    <div
      class="px-6 py-2 text-xs flex items-center justify-between border-b {statusMessage.type === 'error'
        ? 'bg-rose-500/10 text-rose-300 border-rose-500/25'
        : statusMessage.type === 'success'
        ? 'bg-emerald-500/10 text-emerald-300 border-emerald-500/25'
        : 'bg-sky-500/10 text-sky-300 border-sky-500/25'}"
    >
      <div class="flex items-center gap-2 min-w-0">
        {#if statusMessage.type === "error"}
          <AlertCircle size={14} class="shrink-0" />
        {:else}
          <CheckCircle2 size={14} class="shrink-0" />
        {/if}
        <span class="truncate">{statusMessage.text}</span>
      </div>
      <button
        type="button"
        onclick={() => (statusMessage = null)}
        class="opacity-70 hover:opacity-100 cursor-pointer shrink-0"
        aria-label="Dismiss status message"
      >
        <X size={12} />
      </button>
    </div>
  {/if}

  <!-- Body -->
  <div class="flex-1 overflow-y-auto p-6 space-y-4">
    {#if activeTab === "browse"}
      <div class="p-3 rounded-xl bg-app/60 border border-subtle text-[11px] text-secondary-theme flex items-start gap-2.5">
        <Sparkles size={14} class="text-purple-400 shrink-0 mt-0.5" />
        <div>
          Built-in runtime subagents (<code class="font-mono text-primary-theme">research</code>, <code class="font-mono text-primary-theme">browser</code>, <code class="font-mono text-primary-theme">image-generator</code>, <code class="font-mono text-primary-theme">define_subagent</code>) launch automatically during turns and appear in the chat timeline. Local <code class="font-mono text-primary-theme">agy 1.6.4+</code> sessions cap subagent nesting at 5 levels deep. For interactive TUI <code class="font-mono">/agents</code> inspection or <code class="font-mono">Alt+S</code> Swarm Board, run <code class="font-mono text-primary-theme">agy</code> in the Terminal drawer.
        </div>
      </div>

      <!-- Filter Bar -->
      <div class="flex items-center justify-between gap-3 flex-wrap">
        <div class="relative flex-1 min-w-[220px]">
          <Search size={14} class="absolute left-3 top-1/2 -translate-y-1/2 text-muted-theme" />
          <input
            type="text"
            bind:value={searchQuery}
            placeholder="Filter custom agents by name, role, or path..."
            class="w-full pl-9 pr-3 py-1.5 rounded-lg bg-app border border-theme-default text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
          />
        </div>
        <div class="flex items-center gap-1 flex-wrap">
          {#each ["all", "workspace", "global", "plugin", "cli"] as sc}
            <button
              type="button"
              onclick={() => (scopeFilter = sc as ScopeFilter)}
              class="px-2.5 py-1 rounded-md text-[11px] capitalize border transition-colors cursor-pointer {scopeFilter === sc ? 'bg-surface border-accent-theme/40 text-primary-theme font-semibold' : 'border-transparent text-muted-theme hover:text-secondary-theme'}"
            >
              {sc}
            </button>
          {/each}
        </div>
      </div>

      {#if isLoading}
        <div class="py-12 text-center text-xs text-muted-theme">Scanning agent definitions...</div>
      {:else if filteredPersonas.length === 0}
        <div class="py-12 text-center border border-dashed border-subtle rounded-xl space-y-2">
          <Bot size={28} class="mx-auto text-muted-theme opacity-50" />
          <div class="text-xs font-medium text-secondary-theme">No matching custom agents found</div>
          <div class="text-[11px] text-muted-theme max-w-md mx-auto">
            Create an <code class="font-mono">agent.md</code> blueprint in your workspace or global config to enforce custom tool rules, model routing, and reusable prompts.
          </div>
          <button
            type="button"
            onclick={() => {
              resetEditorForNew();
              activeTab = "editor";
            }}
            class="mt-1 px-3 py-1.5 rounded-lg bg-accent-theme hover:bg-accent-hover text-white text-xs font-medium cursor-pointer"
          >
            Create Custom Agent
          </button>
        </div>
      {:else}
        <div class="grid grid-cols-1 gap-3">
          {#each filteredPersonas as p (`${p.name}::${p.source}`)}
            {const isCurrent = $derived(activePersonaName.toLowerCase() === p.name.toLowerCase())}
            {const canEditFile = $derived(!!p.filePath && (p.scope === "workspace" || p.scope === "global"))}
            <div
              class="p-4 rounded-xl border transition-all flex flex-col gap-2.5 {isCurrent
                ? 'border-accent-theme/60 bg-accent-theme/5'
                : 'border-theme-default bg-surface hover:border-accent-theme/30'}"
            >
              <div class="flex items-start justify-between gap-3">
                <div class="min-w-0">
                  <div class="flex items-center gap-2 flex-wrap">
                    <span class="font-mono text-xs font-semibold text-primary-theme">{p.name}</span>
                    <span class="px-1.5 py-0.5 rounded text-[10px] border {scopeBadgeClass(p)}">
                      {formatScopeLabel(p)}
                    </span>
                    {#if p.model}
                      <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-app border border-subtle text-secondary-theme">
                        model: {p.model}
                      </span>
                    {/if}
                    {#if p.subagent === true}
                      <span class="px-1.5 py-0.5 rounded text-[10px] bg-indigo-500/15 text-indigo-300 border border-indigo-500/30">
                        subagent
                      </span>
                    {/if}
                    {#if p.mainAgent === false}
                      <span class="px-1.5 py-0.5 rounded text-[10px] bg-amber-500/15 text-amber-300 border border-amber-500/30">
                        subagent-only
                      </span>
                    {/if}
                    {#if p.commandExecutionPolicy === "sandbox"}
                      <span class="px-1.5 py-0.5 rounded text-[10px] bg-emerald-500/15 text-emerald-300 border border-emerald-500/30 inline-flex items-center gap-1">
                        <Shield size={10} />
                        <span>sandbox</span>
                      </span>
                    {/if}
                    {#if p.extraFrontmatter}
                      <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-purple-500/10 text-purple-300 border border-purple-500/25">
                        extra yaml
                      </span>
                    {/if}
                  </div>
                  {#if p.description}
                    <p class="text-xs text-secondary-theme mt-1">{p.description}</p>
                  {/if}
                  {#if p.filePath}
                    <div class="text-[10px] font-mono text-muted-theme mt-1 truncate" title={p.filePath}>
                      {p.filePath}
                    </div>
                  {/if}
                </div>

                <div class="flex items-center gap-1.5 shrink-0">
                  {#if p.mainAgent !== false && activeWorkspace}
                    <button
                      type="button"
                      onclick={() => handleUsePersona(isCurrent ? undefined : p.name)}
                      disabled={isSaving}
                      class="px-2.5 py-1 rounded-lg text-[11px] font-medium flex items-center gap-1 transition-colors cursor-pointer {isCurrent
                        ? 'bg-accent-theme text-white'
                        : 'bg-app hover:bg-surface-hover text-primary-theme border border-theme-default'}"
                    >
                      {#if isCurrent}
                        <Check size={12} />
                        <span>Active</span>
                      {:else}
                        <span>Set Active</span>
                      {/if}
                    </button>
                  {/if}
                  {#if canEditFile}
                    <Tooltip text="Edit agent.md" position="top">
                      <button
                        type="button"
                        onclick={() => openEditPersona(p)}
                        class="p-1.5 rounded-lg text-secondary-theme hover:text-primary-theme hover:bg-surface-elevated cursor-pointer"
                        aria-label={`Edit ${p.name}`}
                      >
                        <Edit3 size={13} />
                      </button>
                    </Tooltip>
                    <Tooltip text="Delete agent file" position="top">
                      <button
                        type="button"
                        onclick={() => handleDeleteAgent(p)}
                        disabled={isSaving}
                        class="p-1.5 rounded-lg text-muted-theme hover:text-rose-400 hover:bg-surface-elevated cursor-pointer"
                        aria-label={`Delete ${p.name}`}
                      >
                        <Trash2 size={13} />
                      </button>
                    </Tooltip>
                  {/if}
                  {#if p.filePath}
                    <Tooltip text="Reveal folder" position="top">
                      <button
                        type="button"
                        onclick={() => handleOpenDir(p.filePath)}
                        class="p-1.5 rounded-lg text-secondary-theme hover:text-primary-theme hover:bg-surface-elevated cursor-pointer"
                        aria-label={`Open folder for ${p.name}`}
                      >
                        <Folder size={13} />
                      </button>
                    </Tooltip>
                  {/if}
                </div>
              </div>

              {#if p.tools && p.tools.length > 0}
                <div class="flex items-center gap-1.5 flex-wrap pt-1 border-t border-subtle/60">
                  <Wrench size={11} class="text-muted-theme shrink-0" />
                  {#each p.tools as tool}
                    <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-app text-secondary-theme border border-subtle">
                      {tool}
                    </span>
                  {/each}
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    {:else if activeTab === "suggest"}
      <!-- AI Suggest Workspace Agents Tab -->
      <div class="space-y-4">
        {#if !activeWorkspace?.path}
          <div class="py-10 text-center border border-dashed border-subtle rounded-xl space-y-2 px-4">
            <Sparkles size={26} class="mx-auto text-muted-theme opacity-60" />
            <div class="text-xs font-medium text-secondary-theme">No active workspace selected</div>
            <p class="text-[11px] text-muted-theme max-w-md mx-auto">
              Select a workspace first so <code class="font-mono">akbo-cli</code> can run a 0-token harvest and suggest tailored specialist agents.
            </p>
          </div>
        {:else if isCheckingAkbo && !akboStatus}
          <div class="py-10 text-center text-xs text-muted-theme">Checking local akbo-cli availability...</div>
        {:else if !akboGate.ready}
          <div class="p-5 rounded-xl border border-amber-500/30 bg-amber-500/5 space-y-3">
            <div class="flex items-start gap-3">
              <Sparkles size={18} class="text-amber-400 shrink-0 mt-0.5" />
              <div class="space-y-1.5">
                <h3 class="text-xs font-semibold text-primary-theme">
                  Requires <code class="font-mono">akbo-cli@{PINNED_AKBO_CLI_VERSION}</code> for 0-token Workspace Scanning
                </h3>
                <p class="text-xs text-secondary-theme leading-relaxed">
                  To avoid exhausting tokens on large codebases, Gemini Desktop runs a 0-token <code class="font-mono">akbo harvest</code> into your central pool first, then asks your active CLI engine for the top N specialists using a compact ~3.5 KB digest.
                </p>
              </div>
            </div>
            <div class="flex items-center gap-2 pt-1 flex-wrap">
              <button
                type="button"
                onclick={handleInstallAkboStandalone}
                disabled={isInstallingAkbo}
                class="px-3.5 py-1.5 rounded-lg bg-accent-theme hover:bg-accent-hover text-white text-xs font-semibold flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
              >
                <Download size={13} />
                <span>{isInstallingAkbo ? `Installing akbo-cli@${PINNED_AKBO_CLI_VERSION}...` : `Install Standalone akbo-cli@${PINNED_AKBO_CLI_VERSION}`}</span>
              </button>
              <button
                type="button"
                onclick={loadAkboStatus}
                disabled={isCheckingAkbo || isInstallingAkbo}
                class="px-3 py-1.5 rounded-lg border border-theme-default text-xs text-secondary-theme hover:text-primary-theme cursor-pointer disabled:opacity-50"
              >
                Re-check PATH / Tools
              </button>
            </div>
          </div>
        {:else}
          <!-- Ready: Controls -->
          <div class="p-4 rounded-xl bg-app/60 border border-subtle space-y-3">
            <div class="flex items-center justify-between gap-2 flex-wrap">
              <div class="flex items-center gap-2 flex-wrap">
                <span class="text-xs font-medium text-primary-theme">Suggest Agents for Workspace</span>
                <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                  akbo: {akboGate.sourceLabel === "standalone_cli" ? `standalone CLI${akboGate.version ? ` v${akboGate.version}` : ""}` : akboGate.sourceLabel === "local_plugin" ? `local plugin${akboGate.version ? ` v${akboGate.version}` : ""}` : "global CLI"}
                </span>
              </div>
              <span class="text-[11px] text-muted-theme">
                0-token central-pool harvest → 1-turn bounded prompt
              </span>
            </div>

            <div class="grid grid-cols-1 sm:grid-cols-12 gap-2.5 items-end">
              <div class="sm:col-span-2">
                <label for="suggest-count-select" class="block text-[11px] font-medium text-secondary-theme mb-1">
                  Top N
                </label>
                <select
                  id="suggest-count-select"
                  bind:value={suggestCount}
                  disabled={isSuggesting}
                  class="w-full px-2.5 py-1.5 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
                >
                  <option value={2}>2 agents</option>
                  <option value={3}>3 agents</option>
                  <option value={5}>5 agents</option>
                </select>
              </div>

              <div class="sm:col-span-3">
                <label for="suggest-model-tier" class="block text-[11px] font-medium text-secondary-theme mb-1">
                  Token Budget Tier
                </label>
                <select
                  id="suggest-model-tier"
                  bind:value={suggestModelTier}
                  disabled={isSuggesting}
                  class="w-full px-2.5 py-1.5 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
                >
                  <option value="fast">Fast / Low-token</option>
                  <option value="workspace">Workspace model</option>
                </select>
              </div>

              <div class="sm:col-span-5">
                <label for="suggest-focus-input" class="block text-[11px] font-medium text-secondary-theme mb-1">
                  Optional Focus Area
                </label>
                <input
                  id="suggest-focus-input"
                  type="text"
                  bind:value={suggestFocus}
                  disabled={isSuggesting}
                  placeholder="e.g. EF6 safety, PR diff audit, migration..."
                  class="w-full px-3 py-1.5 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
                />
              </div>

              <div class="sm:col-span-2">
                <button
                  type="button"
                  onclick={handleSuggestAgents}
                  disabled={isSuggesting || isSaving}
                  class="w-full px-3 py-1.5 rounded-lg bg-accent-theme hover:bg-accent-hover text-white text-xs font-semibold flex items-center justify-center gap-1.5 cursor-pointer disabled:opacity-50"
                >
                  <Sparkles size={13} />
                  <span>{isSuggesting ? "Scanning..." : suggestResult ? "Re-scan" : "Suggest"}</span>
                </button>
              </div>
            </div>
          </div>

          {#if isSuggesting}
            <div class="py-10 text-center border border-subtle rounded-xl space-y-2">
              <RefreshCw size={22} class="mx-auto text-accent-theme animate-spin" />
              <div class="text-xs font-medium text-primary-theme">
                Harvesting codebase structure &amp; drafting top {suggestCount} specialists...
              </div>
              <div class="text-[11px] text-muted-theme">
                Capped single-turn analysis (no multi-turn file crawling)
              </div>
            </div>
          {:else if suggestResult}
            {const unsavedSelectedCount = $derived(suggestResult.suggestions.filter(
              (d) => selectedDraftNames.includes(d.name) && !savedDraftNames.includes(d.name),
            ).length)}
            <div class="flex items-center justify-between gap-2 flex-wrap px-1">
              <div class="flex items-center gap-2 flex-wrap text-[11px] text-secondary-theme">
                <span class="font-mono px-2 py-0.5 rounded bg-surface border border-subtle">
                  {suggestResult.engine} · {suggestResult.modelUsed}
                </span>
                <span class="font-mono px-2 py-0.5 rounded bg-surface border border-subtle">
                  Digest: {suggestResult.digestCharCount} chars (~{estimateApproxTokensFromChars(suggestResult.digestCharCount)} tokens)
                </span>
                <button
                  type="button"
                  onclick={() => (showDigestPreview = !showDigestPreview)}
                  class="text-accent-theme hover:underline cursor-pointer"
                >
                  {showDigestPreview ? "Hide digest" : "Inspect digest"}
                </button>
              </div>

              <button
                type="button"
                onclick={handleSaveSelectedSuggestions}
                disabled={isSaving || unsavedSelectedCount === 0}
                class="px-3 py-1 rounded-lg bg-accent-theme hover:bg-accent-hover text-white text-xs font-semibold cursor-pointer disabled:opacity-40"
              >
                Save Selected ({unsavedSelectedCount})
              </button>
            </div>

            {#if showDigestPreview}
              <pre class="p-3 rounded-xl bg-app border border-subtle font-mono text-[11px] text-secondary-theme whitespace-pre-wrap max-h-48 overflow-y-auto">{suggestResult.digestPreview}</pre>
            {/if}

            <div class="grid grid-cols-1 gap-3">
              {#each suggestResult.suggestions as draft (draft.name)}
                {const currentScope = $derived(resolveSuggestedSaveScope(
                  draftScopes[draft.name],
                  draft.recommendedScope,
                  Boolean(activeWorkspace?.path),
                ))}
                {const isSaved = $derived(savedDraftNames.includes(draft.name))}
                {const isChecked = $derived(selectedDraftNames.includes(draft.name))}
                {const isPromptOpen = $derived(expandedPromptNames.includes(draft.name))}
                <div
                  class="p-4 rounded-xl border transition-all space-y-2.5 {isSaved
                    ? 'border-emerald-500/40 bg-emerald-500/5'
                    : 'border-theme-default bg-surface'}"
                >
                  <div class="flex items-start justify-between gap-3 flex-wrap">
                    <div class="flex items-start gap-2.5 min-w-0 flex-1">
                      <input
                        type="checkbox"
                        checked={isChecked}
                        disabled={isSaved}
                        onchange={() => toggleDraftSelected(draft.name)}
                        aria-label={`Select suggested agent ${draft.name}`}
                        class="mt-1 rounded border-theme-default cursor-pointer"
                      />
                      <div class="min-w-0 space-y-1">
                        <div class="flex items-center gap-2 flex-wrap">
                          <span class="font-mono text-xs font-semibold text-primary-theme">{draft.name}</span>
                          <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-app border border-subtle text-secondary-theme">
                            model: {draft.model}
                          </span>
                          {#if !draft.mainAgent}
                            <span class="px-1.5 py-0.5 rounded text-[10px] bg-amber-500/15 text-amber-300 border border-amber-500/30">
                              subagent-only
                            </span>
                          {/if}
                          {#if draft.commandExecutionPolicy === "sandbox"}
                            <span class="px-1.5 py-0.5 rounded text-[10px] bg-emerald-500/15 text-emerald-300 border border-emerald-500/30 inline-flex items-center gap-1">
                              <Shield size={10} />
                              <span>sandbox</span>
                            </span>
                          {/if}
                        </div>
                        <p class="text-xs text-primary-theme">{draft.description}</p>
                        <p class="text-[11px] text-secondary-theme">Why: {draft.rationale}</p>
                      </div>
                    </div>

                    <div class="flex items-center gap-1.5 shrink-0 flex-wrap">
                      <select
                        value={currentScope}
                        disabled={isSaved || isSaving}
                        onchange={(e) => setDraftScope(draft.name, (e.currentTarget as HTMLSelectElement).value as AgentSaveScope)}
                        aria-label={`Save scope for ${draft.name}`}
                        class="px-2 py-1 rounded-lg bg-app border border-theme-default text-[11px] text-primary-theme focus:outline-none focus:border-accent-theme"
                      >
                        <option value="workspace">Workspace (.agents/agents)</option>
                        <option value="global">Global (~/.gemini/config)</option>
                      </select>

                      <button
                        type="button"
                        onclick={() => customizeSuggestedDraft(draft)}
                        disabled={isSaving}
                        class="px-2.5 py-1 rounded-lg border border-theme-default text-[11px] text-secondary-theme hover:text-primary-theme hover:bg-app cursor-pointer"
                      >
                        Edit
                      </button>

                      <button
                        type="button"
                        onclick={() => handleSaveSuggestion(draft)}
                        disabled={isSaving || isSaved}
                        class="px-2.5 py-1 rounded-lg text-[11px] font-semibold flex items-center gap-1 cursor-pointer disabled:opacity-60 {isSaved
                          ? 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/40'
                          : 'bg-accent-theme hover:bg-accent-hover text-white'}"
                      >
                        {#if isSaved}
                          <Check size={12} />
                          <span>Saved</span>
                        {:else}
                          <Plus size={12} />
                          <span>Create</span>
                        {/if}
                      </button>
                    </div>
                  </div>

                  <div class="flex items-center justify-between gap-2 flex-wrap pt-1 border-t border-subtle/60">
                    <div class="flex items-center gap-1.5 flex-wrap">
                      <Wrench size={11} class="text-muted-theme shrink-0" />
                      {#each draft.tools as tool}
                        <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-app text-secondary-theme border border-subtle">
                          {tool}
                        </span>
                      {/each}
                    </div>
                    <button
                      type="button"
                      onclick={() => togglePromptPreview(draft.name)}
                      class="text-[11px] text-accent-theme hover:underline cursor-pointer"
                    >
                      {isPromptOpen ? "Hide prompt" : "Preview prompt"}
                    </button>
                  </div>

                  {#if isPromptOpen}
                    <pre class="p-3 rounded-lg bg-app border border-subtle font-mono text-[11px] text-secondary-theme whitespace-pre-wrap max-h-44 overflow-y-auto">{draft.body}</pre>
                  {/if}
                </div>
              {/each}
            </div>
          {:else}
            <div class="py-8 text-center border border-dashed border-subtle rounded-xl text-[11px] text-muted-theme">
              Click <strong class="text-secondary-theme">Suggest</strong> above to harvest workspace structure at 0 LLM tokens and propose tailored specialists.
            </div>
          {/if}
        {/if}
      </div>
    {:else}
      <!-- Create / Edit Agent Tab -->
      <div class="space-y-4">
        <div class="flex items-center justify-between flex-wrap gap-2">
          <div class="text-xs text-secondary-theme">
            {#if activeEditingMatchesOriginal && editingFilePath}
              Updating existing file <code class="font-mono text-primary-theme">{editingFilePath}</code> in place.
            {:else}
              Writes YAML frontmatter + prompt Markdown as <code class="font-mono text-primary-theme">{formScope === "workspace" ? ".agents/agents/<name>/agent.md" : "~/.gemini/config/agents/<name>/agent.md"}</code>.
            {/if}
          </div>
          <div class="flex items-center gap-1.5 flex-wrap">
            <span class="text-[11px] text-muted-theme">Presets:</span>
            <button
              type="button"
              onclick={() => applyPreset("auditor")}
              class="px-2 py-0.5 rounded text-[11px] bg-surface border border-subtle hover:border-accent-theme/40 text-secondary-theme hover:text-primary-theme cursor-pointer"
            >
              Code Auditor
            </button>
            <button
              type="button"
              onclick={() => applyPreset("tester")}
              class="px-2 py-0.5 rounded text-[11px] bg-surface border border-subtle hover:border-accent-theme/40 text-secondary-theme hover:text-primary-theme cursor-pointer"
            >
              Test Verifier
            </button>
            <button
              type="button"
              onclick={() => applyPreset("researcher")}
              class="px-2 py-0.5 rounded text-[11px] bg-surface border border-subtle hover:border-accent-theme/40 text-secondary-theme hover:text-primary-theme cursor-pointer"
            >
              Docs Researcher
            </button>
          </div>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label for="agent-scope-select" class="block text-xs font-medium text-primary-theme mb-1">Scope</label>
            <select
              id="agent-scope-select"
              bind:value={formScope}
              class="w-full px-3 py-1.5 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
            >
              {#if activeWorkspace?.path}
                <option value="workspace">Workspace (.agents/agents/&lt;name&gt;/agent.md)</option>
              {/if}
              <option value="global">Global (~/.gemini/config/agents/&lt;name&gt;/agent.md)</option>
            </select>
          </div>

          <div>
            <label for="agent-name-input" class="block text-xs font-medium text-primary-theme mb-1">Agent Name / ID</label>
            <input
              id="agent-name-input"
              type="text"
              bind:value={formName}
              placeholder="e.g. code-auditor"
              class="w-full px-3 py-1.5 rounded-lg bg-surface border border-theme-default font-mono text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
            />
          </div>
        </div>

        <div>
          <label for="agent-desc-input" class="block text-xs font-medium text-primary-theme mb-1">
            Delegation Description <span class="text-muted-theme font-normal">(used by the planner to decide when to delegate)</span>
          </label>
          <input
            id="agent-desc-input"
            type="text"
            bind:value={formDescription}
            placeholder="Specialized subagent for security audits and static analysis."
            class="w-full px-3 py-1.5 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
          />
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label for="agent-model-input" class="block text-xs font-medium text-primary-theme mb-1">Model Override</label>
            <select
              id="agent-model-input"
              bind:value={formModel}
              class="w-full px-3 py-1.5 rounded-lg bg-surface border border-theme-default font-mono text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
            >
              <option value="inherit">inherit (parent model)</option>
              <option value="pro">pro</option>
              <option value="flash">flash</option>
              <option value="flash_lite">flash_lite</option>
              {#if formModel && !STANDARD_MODEL_OPTIONS.includes(formModel)}
                <option value={formModel}>{formModel} (custom)</option>
              {/if}
            </select>
          </div>

          <div>
            <label for="agent-policy-input" class="block text-xs font-medium text-primary-theme mb-1">Command Execution Policy</label>
            <select
              id="agent-policy-input"
              bind:value={formExecPolicy}
              class="w-full px-3 py-1.5 rounded-lg bg-surface border border-theme-default font-mono text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
            >
              <option value="default">default (inherit policy)</option>
              <option value="sandbox">sandbox</option>
              {#if formExecPolicy && !STANDARD_POLICY_OPTIONS.includes(formExecPolicy)}
                <option value={formExecPolicy}>{formExecPolicy} (custom)</option>
              {/if}
            </select>
          </div>
        </div>

        <div class="flex items-center gap-6 text-xs">
          <label class="flex items-center gap-2 cursor-pointer text-primary-theme">
            <input type="checkbox" bind:checked={formSubagent} class="rounded border-theme-default" />
            <span>Allow <code class="font-mono">invoke_subagent</code> (<code class="font-mono">subagent: true</code>)</span>
          </label>
          <label class="flex items-center gap-2 cursor-pointer text-primary-theme">
            <input type="checkbox" bind:checked={formMainAgent} class="rounded border-theme-default" />
            <span>Allow as primary chat persona (<code class="font-mono">mainAgent: true</code>)</span>
          </label>
        </div>

        <div class="space-y-2">
          <div class="text-xs font-medium text-primary-theme">Permitted Tools (<code class="font-mono text-[11px]">tools:</code>)</div>
          <div class="flex items-center gap-1.5 flex-wrap">
            {#each COMMON_TOOLS as tool}
              {const checked = $derived(formTools.includes(tool))}
              <button
                type="button"
                onclick={() => toggleTool(tool)}
                class="px-2.5 py-1 rounded-md font-mono text-[11px] border transition-colors cursor-pointer {checked
                  ? 'bg-accent-theme/15 border-accent-theme/40 text-accent-theme font-semibold'
                  : 'bg-surface border-subtle text-secondary-theme hover:text-primary-theme'}"
              >
                {tool}
              </button>
            {/each}
          </div>
          <input
            type="text"
            bind:value={formExtraTools}
            placeholder="Optional additional tool names (comma-separated, e.g. search_web, invoke_subagent)"
            aria-label="Additional custom tools"
            class="w-full px-3 py-1.5 rounded-lg bg-surface border border-theme-default font-mono text-xs text-primary-theme focus:outline-none focus:border-accent-theme"
          />
        </div>

        <div>
          <label for="agent-body-textarea" class="block text-xs font-medium text-primary-theme mb-1">
            System Prompt &amp; Guidelines (Markdown body)
          </label>
          <textarea
            id="agent-body-textarea"
            bind:value={formBody}
            rows={8}
            placeholder="# System Prompt&#10;Describe this agent's role, constraints, and expected output format..."
            class="w-full p-3 rounded-lg bg-surface border border-theme-default font-mono text-xs text-primary-theme focus:outline-none focus:border-accent-theme leading-relaxed"
          ></textarea>
        </div>

        {#if editingExtraFrontmatter}
          <div class="p-3 rounded-lg bg-purple-500/5 border border-purple-500/25 space-y-1.5">
            <div class="text-[11px] font-medium text-purple-300">
              {#if activeEditingMatchesOriginal}
                Advanced YAML frontmatter preserved automatically on save:
              {:else}
                Note: changing scope or name writes a new file — copy these extra YAML keys if still needed:
              {/if}
            </div>
            <pre class="font-mono text-[11px] text-secondary-theme whitespace-pre-wrap max-h-28 overflow-y-auto">{editingExtraFrontmatter}</pre>
          </div>
        {/if}

        <div class="flex items-center justify-end gap-2 pt-2">
          <button
            type="button"
            onclick={() => (activeTab = "browse")}
            class="px-3.5 py-1.5 rounded-lg border border-theme-default text-xs text-secondary-theme hover:text-primary-theme cursor-pointer"
          >
            Cancel
          </button>
          <button
            type="button"
            onclick={handleSaveAgent}
            disabled={isSaving}
            class="px-4 py-1.5 rounded-lg bg-accent-theme hover:bg-accent-hover text-white font-semibold text-xs cursor-pointer disabled:opacity-50"
          >
            {isSaving ? "Saving..." : "Save agent.md"}
          </button>
        </div>
      </div>
    {/if}
  </div>
</ModalShell>
