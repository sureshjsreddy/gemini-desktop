<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import type {
    AgyPluginInfo,
    AgyPluginOpResult,
    AgyPluginValidationResult,
    CreateCustomPluginRequest,
    AkboPoolConfig,
    AkboCliInstallStatus,
    AkboStagedProposal,
    AkboStagedListResult,
    McpRuntimeDiagnostics,
    GeminiExtensionInfo,
    Workspace,
  } from "#lib/types.ts";
  import { dialogManager } from "#lib/dialog.svelte.ts";
  import {
    X,
    Plus,
    Trash2,
    Check,
    Folder,
    RefreshCw,
    Package,
    Search,
    Sliders,
    Sparkles,
    BookOpen,
    Server,
    Shield,
    Bot,
    ExternalLink,
    Download,
    CheckCircle2,
    AlertCircle,
  } from "lucide-svelte";
  import Tooltip from "#lib/components/Tooltip.svelte";
  import ModalShell from "#lib/components/ModalShell.svelte";
  import { PINNED_AKBO_CLI_VERSION, isAkboCliVersionOutdated } from "#lib/utils/mcpPresets.ts";

  let {
    isOpen = false,
    activeEngine = "gemini",
    activeWorkspace = null,
    onClose,
  }: {
    isOpen: boolean;
    activeEngine?: string;
    activeWorkspace?: Workspace | null;
    onClose: () => void;
  } = $props();

  let activeTab: "installed" | "catalog" | "create" = $state("installed");
  let isLoading = $state(false);
  let isSubmitting = $state(false);
  let statusMessage = $state<{ text: string; type: "success" | "error" | "info" } | null>(null);
  let plugins = $state<AgyPluginInfo[]>([]);
  let searchQuery = $state("");

  // Catalog custom install input
  let customInstallTarget = $state("");
  let isValidating = $state(false);
  let isImportingClaude = $state(false);
  let forceImportClaude = $state(false);
  let validationResult = $state<AgyPluginValidationResult | null>(null);

  // AKBO Central Knowledge Pool Configuration state
  let isPoolConfigOpen = $state(false);
  let akboPoolDir = $state("");
  let akboStageOnly = $state(true);
  let akboCliOnlyMode = $state(false);
  let initialAkboCliOnlyMode = $state(false);
  let isSavingPoolConfig = $state(false);
  let akboCliStatus = $state<AkboCliInstallStatus | null>(null);
  let isInstallingAkboCli = $state(false);
  let stagedProposals = $state<AkboStagedProposal[]>([]);
  let isLoadingStagedProposals = $state(false);
  let resolvingProposalId = $state<string | null>(null);
  let mcpDiagnostics = $state<McpRuntimeDiagnostics | null>(null);
  let geminiExtensions = $state<GeminiExtensionInfo[]>([]);
  let isLoadingGeminiExtensions = $state(false);
  let geminiExtensionsError = $state<string | null>(null);

  const AKBO_CLI_VERSION = PINNED_AKBO_CLI_VERSION;
  let isLocalAkboOutdated = $derived(isAkboCliVersionOutdated(akboCliStatus, AKBO_CLI_VERSION));

  // Create plugin form state
  let formName = $state("");
  let formDisplayName = $state("");
  let formDescription = $state("");
  let formIncludeSkill = $state(true);
  let formSkillName = $state("workflow");
  let formIncludeMcp = $state(true);
  let formIncludeRules = $state(true);
  let formIncludeAgent = $state(false);
  let formAgentName = $state("specialist");
  let sanitizedFormPluginId = $derived(
    (formName || "")
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9-]+/g, "-")
      .replace(/^-+|-+$/g, "")
  );
  let estimatedMcpPrefixLen = $derived(`mcp_${sanitizedFormPluginId || "plugin"}_server_`.length);

  // Curated catalog recommendations
  const CURATED_CATALOG = [
    {
      id: "akbo",
      name: "AKBO Knowledge Oracle & Central Memory Pool",
      category: "Knowledge & Memory",
      description: `Hybrid AST Codebase Knowledge Graph (CKG) with single-parse WASM tree-sitter + incremental TS AST, indexed O(1) edge linking, hardened VM filter sandbox, deletion-aware watched MCP cache, No-MCP CLI fallback (cli.cjs, --central, search, impact, pool-sync via akbo-cli@${AKBO_CLI_VERSION}), centralized cross-project memory pooling, and staged post-turn consolidation ('dreaming').`,
      skills: ["akbo"],
    },
    {
      id: "android-cli-plugin",
      name: "Android CLI & Device Hub",
      category: "Mobile",
      description: "Manage Android Virtual Devices, mirror screens, render Jetpack Compose previews, and interact via ADB.",
      skills: ["android-cli", "android-device-hub", "compose-preview"],
    },
    {
      id: "chrome-devtools-plugin",
      name: "Chrome DevTools Automation",
      category: "Web & QA",
      description: "Reliable browser automation, in-depth debugging, screenshot capture, and performance inspection via Puppeteer.",
      skills: ["chrome-devtools"],
    },
    {
      id: "firebase",
      name: "Firebase Cloud & AI",
      category: "Cloud Backend",
      description: "Manage Firebase Auth, Firestore, Cloud Functions, and prototype cloud-native agent applications.",
      skills: ["firebase-core"],
    },
    {
      id: "science",
      name: "Science & Computational Biology",
      category: "Research",
      description: "Comprehensive suite for AlphaFold 3, ChEMBL, PubChem, PubMed, PyMOL, and biomolecular analysis.",
      skills: ["alphafold", "chembl", "pymol", "pubmed"],
    },
    {
      id: "google-antigravity-sdk",
      name: "Google Antigravity SDK",
      category: "Developer Tools",
      description: "Core Python SDK tools, sidecar management, and environment utilities for building agent extensions.",
      skills: ["antigravity-sdk"],
    },
  ];

  let filteredPlugins = $derived.by(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return plugins;
    return plugins.filter((p) => {
      const matchName = p.name.toLowerCase().includes(q) || (p.displayName && p.displayName.toLowerCase().includes(q));
      const matchDesc = p.description && p.description.toLowerCase().includes(q);
      const matchSkill = p.skills && p.skills.some((s) => s.toLowerCase().includes(q));
      return matchName || matchDesc || matchSkill;
    });
  });

  async function loadPlugins() {
    if (activeEngine !== "agy") return;
    isLoading = true;
    statusMessage = null;
    try {
      plugins = await invoke<AgyPluginInfo[]>("list_agy_plugins");
    } catch (e: any) {
      console.error("Failed to list plugins:", e);
      statusMessage = { text: `Failed to load plugins: ${e}`, type: "error" };
    } finally {
      isLoading = false;
    }
  }

  async function loadGeminiExtensions() {
    if (activeEngine !== "gemini") return;
    isLoadingGeminiExtensions = true;
    geminiExtensionsError = null;
    try {
      geminiExtensions = await invoke<GeminiExtensionInfo[]>("list_gemini_extensions", {
        workspacePath: activeWorkspace?.path || null,
      });
    } catch (e: any) {
      console.error("Failed to load Gemini CLI extensions:", e);
      geminiExtensionsError = `Failed to load Gemini CLI extensions: ${e}`;
      geminiExtensions = [];
    } finally {
      isLoadingGeminiExtensions = false;
    }
  }

  async function loadAkboPoolConfig() {
    try {
      const cfg = await invoke<AkboPoolConfig>("get_akbo_pool_config");
      akboPoolDir = cfg.centralPoolDir;
      akboStageOnly = cfg.stageOnly;
      akboCliOnlyMode = Boolean(cfg.cliOnlyMode);
      initialAkboCliOnlyMode = Boolean(cfg.cliOnlyMode);
    } catch (e: any) {
      console.error("Failed to load AKBO pool config:", e);
    }
  }

  async function loadAkboEnvironmentStatus() {
    if (activeEngine !== "agy") return;
    const [cliRes, diagRes] = await Promise.allSettled([
      invoke<AkboCliInstallStatus>("get_akbo_cli_status"),
      invoke<McpRuntimeDiagnostics>("diagnose_mcp_runtime", { engine: "agy" }),
    ]);
    if (cliRes.status === "fulfilled") {
      akboCliStatus = cliRes.value;
    }
    if (diagRes.status === "fulfilled") {
      mcpDiagnostics = diagRes.value;
    }
  }

  async function handleInstallAkboCliLocal() {
    isInstallingAkboCli = true;
    statusMessage = {
      text: `Installing akbo-cli@${AKBO_CLI_VERSION} locally into AKBO plugin for offline CLI & hook execution...`,
      type: "info",
    };
    try {
      const res = await invoke<AgyPluginOpResult>("install_akbo_cli_local");
      statusMessage = { text: res.message, type: res.success ? "success" : "error" };
      await loadAkboEnvironmentStatus();
    } catch (e: any) {
      statusMessage = { text: `Failed to install local akbo-cli: ${e}`, type: "error" };
    } finally {
      isInstallingAkboCli = false;
    }
  }

  async function handleSaveAkboPoolConfig() {
    if (!akboPoolDir.trim()) {
      statusMessage = { text: "Central Knowledge Pool directory path cannot be empty", type: "error" };
      return;
    }
    isSavingPoolConfig = true;
    try {
      const res = await invoke<AgyPluginOpResult>("save_akbo_pool_config", {
        config: {
          centralPoolDir: akboPoolDir.trim(),
          stageOnly: akboStageOnly,
          cliOnlyMode: akboCliOnlyMode,
        },
      });
      if (res.success) {
        const cliModeChanged = akboCliOnlyMode !== initialAkboCliOnlyMode;
        initialAkboCliOnlyMode = akboCliOnlyMode;
        statusMessage = { text: res.message, type: "success" };
        isPoolConfigOpen = false;
        if (cliModeChanged) {
          await invoke("restart_gemini_session").catch(() => {});
          await loadPlugins();
        }
      } else {
        statusMessage = { text: res.message, type: "error" };
      }
    } catch (e: any) {
      statusMessage = { text: `Failed to save AKBO pool config: ${e}`, type: "error" };
    } finally {
      isSavingPoolConfig = false;
    }
  }

  async function loadStagedAkboProposals() {
    const wsPath = activeWorkspace?.path?.trim();
    if (!wsPath) {
      stagedProposals = [];
      return;
    }
    isLoadingStagedProposals = true;
    try {
      const res = await invoke<AkboStagedListResult>("list_akbo_staged_proposals", {
        workspacePath: wsPath,
      });
      stagedProposals = res.proposals || [];
    } catch {
      stagedProposals = [];
    } finally {
      isLoadingStagedProposals = false;
    }
  }

  async function handleResolveStagedProposal(proposalId: string, approve: boolean) {
    const wsPath = activeWorkspace?.path?.trim();
    if (!wsPath || resolvingProposalId) return;
    resolvingProposalId = proposalId;
    statusMessage = null;
    try {
      const res = await invoke<AgyPluginOpResult>("resolve_akbo_staged_proposal", {
        workspacePath: wsPath,
        proposalId,
        approve,
      });
      statusMessage = { text: res.message, type: res.success ? "success" : "error" };
      if (res.success) {
        await loadStagedAkboProposals();
      }
    } catch (e: any) {
      statusMessage = {
        text: `Failed to update staged proposal: ${e}`,
        type: "error",
      };
    } finally {
      resolvingProposalId = null;
    }
  }

  $effect(() => {
    if (isOpen) {
      if (activeEngine === "gemini") {
        loadGeminiExtensions();
      } else {
        loadPlugins();
        loadAkboPoolConfig();
        loadAkboEnvironmentStatus();
        loadStagedAkboProposals();
      }
    }
  });

  function resolvePluginTargetName(plugin: AgyPluginInfo): string {
    const duplicateCount = plugins.filter((p) => p.name === plugin.name).length;
    const src = plugin.source?.trim();
    if (
      duplicateCount > 1 &&
      src &&
      !["local", "user", "custom"].includes(src.toLowerCase())
    ) {
      return `${plugin.name}@${src}`;
    }
    return plugin.name;
  }

  let expandedHooksPluginKey = $state<string | null>(null);

  async function handleTogglePlugin(plugin: AgyPluginInfo) {
    const targetState = !plugin.enabled;
    if (targetState && (plugin.needsReview || (plugin.hooks && plugin.hooks.length > 0))) {
      const hookPreview =
        plugin.hooks && plugin.hooks.length > 0
          ? plugin.hooks
              .slice(0, 8)
              .map((h) => `• [${h.event}] ${h.command}`)
              .join("\n") + (plugin.hooks.length > 8 ? `\n...and ${plugin.hooks.length - 8} more` : "")
          : "(Plugin is flagged 'needs review' by Antigravity CLI)";
      const confirmed = await dialogManager.confirm(
        `Review hooks before enabling "${plugin.displayName || plugin.name}":\n\n${hookPreview}\n\nThese commands execute locally during CLI sessions. Enable this plugin?`,
        {
          title: plugin.needsReview ? "Plugin Review Required" : "Review Plugin Hooks",
          confirmText: "Enable Plugin",
        }
      );
      if (!confirmed) return;
    }

    isSubmitting = true;
    statusMessage = null;
    const targetName = resolvePluginTargetName(plugin);
    try {
      // Stop any active agy acp session before mutating plugins to avoid Windows MCP folder locks (agy 1.6.3)
      await invoke("restart_gemini_session").catch(() => {});
      const res = await invoke<AgyPluginOpResult>("toggle_agy_plugin", {
        name: targetName,
        enabled: targetState,
      });
      if (res.success) {
        statusMessage = { text: res.message, type: "success" };
        plugin.enabled = targetState;
        if (targetState) {
          plugin.needsReview = false;
        }
      } else {
        statusMessage = { text: res.message, type: "error" };
      }
    } catch (e: any) {
      statusMessage = { text: `Error updating plugin: ${e}`, type: "error" };
    } finally {
      isSubmitting = false;
    }
  }

  async function handleUninstall(plugin: AgyPluginInfo) {
    const confirmed = await dialogManager.confirm(
      `Are you sure you want to uninstall plugin "${plugin.displayName || plugin.name}"? This removes the plugin files from disk.`,
      { title: "Uninstall Plugin", isDestructive: true, confirmText: "Uninstall" }
    );
    if (!confirmed) return;

    isSubmitting = true;
    statusMessage = null;
    const targetName = resolvePluginTargetName(plugin);
    try {
      // Release running plugin MCP server file handles before uninstalling on Windows (agy 1.6.3)
      await invoke("restart_gemini_session").catch(() => {});
      const res = await invoke<AgyPluginOpResult>("uninstall_agy_plugin", {
        name: targetName,
      });
      if (res.success) {
        statusMessage = { text: res.message, type: "success" };
        await loadPlugins();
      } else {
        statusMessage = { text: res.message, type: "error" };
      }
    } catch (e: any) {
      statusMessage = { text: `Error uninstalling plugin: ${e}`, type: "error" };
    } finally {
      isSubmitting = false;
    }
  }

  async function handleInstallTarget(target: string) {
    if (!target.trim()) return;
    isSubmitting = true;
    statusMessage = { text: `Installing plugin "${target}"...`, type: "info" };
    try {
      // Release running plugin MCP server file handles before install/upgrade on Windows (agy 1.6.3)
      await invoke("restart_gemini_session").catch(() => {});
      const res = await invoke<AgyPluginOpResult>("install_agy_plugin", {
        target: target.trim(),
      });
      if (res.success) {
        statusMessage = { text: res.message, type: "success" };
        customInstallTarget = "";
        await loadPlugins();
        await loadAkboEnvironmentStatus();
        activeTab = "installed";
      } else {
        statusMessage = { text: res.message, type: "error" };
      }
    } catch (e: any) {
      statusMessage = { text: `Error installing plugin: ${e}`, type: "error" };
    } finally {
      isSubmitting = false;
    }
  }

  async function handleOpenDir(path: string | undefined) {
    if (!path) return;
    try {
      await invoke("open_plugin_directory", { pluginPath: path });
    } catch (e: any) {
      statusMessage = { text: `Failed to open directory: ${e}`, type: "error" };
    }
  }

  async function handleCreatePlugin() {
    const name = formName.trim();
    if (!name) {
      statusMessage = { text: "Plugin ID cannot be empty", type: "error" };
      return;
    }

    isSubmitting = true;
    statusMessage = { text: "Scaffolding custom plugin...", type: "info" };

    const payload: CreateCustomPluginRequest = {
      name,
      displayName: formDisplayName.trim() || undefined,
      description: formDescription.trim() || undefined,
      includeSkill: formIncludeSkill,
      skillName: formIncludeSkill ? formSkillName.trim() || "workflow" : undefined,
      includeMcp: formIncludeMcp,
      includeRules: formIncludeRules,
      includeAgent: formIncludeAgent,
      agentName: formIncludeAgent ? formAgentName.trim() || "assistant" : undefined,
    };

    try {
      const res = await invoke<AgyPluginOpResult>("create_custom_plugin", { req: payload });
      if (res.success) {
        statusMessage = { text: res.message, type: "success" };
        formName = "";
        formDisplayName = "";
        formDescription = "";
        await loadPlugins();
        activeTab = "installed";
      } else {
        statusMessage = { text: res.message, type: "error" };
      }
    } catch (e: any) {
      statusMessage = { text: `Failed to create plugin: ${e}`, type: "error" };
    } finally {
      isSubmitting = false;
    }
  }

  async function handleValidatePlugin(plugin: AgyPluginInfo, strict = false) {
    isValidating = true;
    validationResult = null;
    try {
      const target = plugin.path?.trim() || plugin.name;
      validationResult = await invoke<AgyPluginValidationResult>("validate_agy_plugin", {
        target,
        strict,
      });
    } catch (e: any) {
      validationResult = {
        success: false,
        target: plugin.name,
        strict,
        issues: [e?.toString() || "Validation failed to execute."],
        rawOutput: "",
      };
    } finally {
      isValidating = false;
    }
  }

  async function handleImportClaudePlugins(useForce = forceImportClaude) {
    isImportingClaude = true;
    statusMessage = {
      text: useForce
        ? "Force-importing plugins from Claude Code (--force)..."
        : "Importing plugins from Claude Code...",
      type: "info",
    };
    try {
      await invoke("restart_gemini_session").catch(() => {});
      const res = await invoke<AgyPluginOpResult>("import_claude_plugins_via_agy", {
        force: useForce,
      });
      statusMessage = { text: res.message, type: res.success ? "success" : "error" };
      if (res.success) {
        await loadPlugins();
      }
    } catch (e: any) {
      statusMessage = { text: `Claude Code import failed: ${e}`, type: "error" };
    } finally {
      isImportingClaude = false;
    }
  }
</script>

<ModalShell
  {isOpen}
  {onClose}
  ariaLabel="Antigravity Plugins"
  backdropClass="fixed inset-0 bg-black/60 backdrop-blur-xs z-50 flex items-center justify-center p-4 animate-in fade-in duration-200"
  panelClass="w-full max-w-4xl bg-surface-elevated border border-theme-default rounded-2xl shadow-2xl flex flex-col max-h-[88vh] overflow-hidden animate-in zoom-in-95 duration-150"
>
      <!-- Modal Header -->
      <div class="px-6 py-4 border-b border-subtle flex items-center justify-between bg-surface/50">
        <div class="flex items-center gap-3">
          <div
            class="w-9 h-9 rounded-xl flex items-center justify-center text-white shadow-md shadow-black/20 shrink-0"
            style="background: var(--accent-gradient);"
          >
            <Package size={18} />
          </div>
          <div>
            <div class="flex items-center gap-2">
              <h2 class="text-sm font-semibold text-primary-theme">Plugins & Extensions Hub</h2>
              {#if activeEngine === "agy"}
                <span class="text-[10px] uppercase font-mono font-bold px-2 py-0.5 rounded bg-purple-500/15 text-purple-400 border border-purple-500/30">
                  Antigravity (agy)
                </span>
              {:else}
                <span class="text-[10px] uppercase font-mono font-bold px-2 py-0.5 rounded bg-blue-500/15 text-blue-400 border border-blue-500/30">
                  Gemini CLI
                </span>
              {/if}
            </div>
            <p class="text-xs text-secondary-theme">Modular bundles of skills, MCP tools, agent rules, and specialized subagents.</p>
          </div>
        </div>

        <div class="flex items-center gap-2">
          {#if activeEngine === "agy"}
            <Tooltip text="Refresh Plugins" position="bottom">
              <button
                onclick={loadPlugins}
                disabled={isLoading}
                class="p-1.5 text-secondary-theme hover:text-primary-theme hover:bg-surface rounded-lg transition-colors cursor-pointer disabled:opacity-50"
                aria-label="Refresh plugins"
              >
                <RefreshCw size={15} class={isLoading ? "animate-spin" : ""} />
              </button>
            </Tooltip>
          {:else}
            <Tooltip text="Refresh Gemini Extensions" position="bottom">
              <button
                onclick={loadGeminiExtensions}
                disabled={isLoadingGeminiExtensions}
                class="p-1.5 text-secondary-theme hover:text-primary-theme hover:bg-surface rounded-lg transition-colors cursor-pointer disabled:opacity-50"
                aria-label="Refresh Gemini extensions"
              >
                <RefreshCw size={15} class={isLoadingGeminiExtensions ? "animate-spin" : ""} />
              </button>
            </Tooltip>
          {/if}
          <Tooltip text="Close Modal" position="bottom">
            <button
              onclick={onClose}
              class="p-1.5 text-secondary-theme hover:text-primary-theme hover:bg-surface rounded-lg transition-colors cursor-pointer"
              aria-label="Close modal"
            >
              <X size={16} />
            </button>
          </Tooltip>
        </div>
      </div>

      <!-- Gemini CLI Extensions Viewer -->
      {#if activeEngine === "gemini"}
        <div class="p-6 overflow-y-auto space-y-4">
          <div class="p-4 rounded-xl border border-sky-500/30 bg-sky-500/10 flex items-start justify-between gap-4">
            <div class="flex items-start gap-3">
              <Sparkles size={19} class="text-sky-400 shrink-0 mt-0.5" />
              <div class="text-xs space-y-1.5">
                <div class="font-semibold text-sm text-sky-200">Gemini CLI Extensions</div>
                <p class="text-secondary-theme leading-relaxed">
                  Reads installed <code class="text-sky-300 font-mono">gemini-extension.json</code> manifests (including symlinked extensions) from
                  <code class="text-sky-300 font-mono">~/.gemini/extensions/</code>{activeWorkspace ? " and workspace .gemini/extensions/" : ""}.
                  Full Antigravity plugin bundles remain available when switched to <span class="text-accent-theme font-semibold">Antigravity CLI (agy)</span>.
                </p>
                <p class="text-[11px] text-muted-theme leading-relaxed">
                  Install or link from CLI: <code class="font-mono text-primary-theme">gemini extensions install &lt;source&gt;</code> ·
                  <code class="font-mono text-primary-theme">gemini extensions link &lt;path&gt;</code>.
                  Note: extension hooks currently execute on the host rather than inside container sandboxes.
                </p>
              </div>
            </div>
          </div>

          {#if geminiExtensionsError}
            <div class="p-3.5 rounded-xl border border-red-500/30 bg-red-500/10 text-red-300 text-xs flex items-center gap-2">
              <AlertCircle size={15} class="shrink-0" />
              <span>{geminiExtensionsError}</span>
            </div>
          {:else if isLoadingGeminiExtensions && geminiExtensions.length === 0}
            <div class="py-12 text-center text-xs text-muted-theme">
              Scanning Gemini CLI extensions...
            </div>
          {:else if geminiExtensions.length === 0}
            <div class="p-8 rounded-2xl border border-subtle bg-surface/50 text-center space-y-2">
              <Package size={24} class="mx-auto text-muted-theme opacity-70" />
              <div class="text-sm font-medium text-primary-theme">No Gemini CLI Extensions Found</div>
              <p class="text-xs text-secondary-theme max-w-lg mx-auto leading-relaxed">
                Install an extension using <code class="font-mono text-primary-theme">gemini extensions install &lt;repo-or-path&gt;</code> or symlink a local directory into
                <code class="font-mono text-primary-theme">~/.gemini/extensions/</code>.
              </p>
            </div>
          {:else}
            <div class="grid grid-cols-1 md:grid-cols-2 gap-3.5">
              {#each geminiExtensions as ext (`${ext.scope}:${ext.path}`)}
                <div class="p-4 rounded-xl border border-subtle bg-surface/60 hover:border-theme-strong transition-colors flex flex-col justify-between gap-3">
                  <div class="space-y-2">
                    <div class="flex items-start justify-between gap-2">
                      <div class="min-w-0">
                        <div class="flex items-center gap-2 flex-wrap">
                          <h3 class="text-sm font-semibold text-primary-theme truncate">{ext.name}</h3>
                          {#if ext.version}
                            <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-surface-elevated border border-subtle text-secondary-theme">
                              v{ext.version}
                            </span>
                          {/if}
                          <span class="text-[10px] font-mono uppercase px-1.5 py-0.5 rounded {ext.scope === 'project' ? 'bg-blue-500/15 text-blue-300 border border-blue-500/30' : 'bg-slate-500/15 text-slate-300 border border-slate-500/30'}">
                            {ext.scope}
                          </span>
                          {#if ext.isSymlink}
                            <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-300 border border-sky-500/30">
                              symlink
                            </span>
                          {/if}
                        </div>
                      </div>
                      <Tooltip text="Open extension folder" position="left">
                        <button
                          type="button"
                          onclick={() => handleOpenDir(ext.path)}
                          class="p-1.5 rounded-lg text-secondary-theme hover:text-primary-theme hover:bg-surface-elevated border border-transparent hover:border-subtle transition-colors cursor-pointer shrink-0"
                          aria-label={`Open folder for ${ext.name}`}
                        >
                          <Folder size={14} />
                        </button>
                      </Tooltip>
                    </div>

                    {#if ext.description}
                      <p class="text-xs text-secondary-theme leading-relaxed line-clamp-2">{ext.description}</p>
                    {/if}

                    <div class="flex flex-wrap items-center gap-1.5 pt-0.5">
                      {#if ext.contextFileName}
                        <span class="text-[10px] font-mono px-2 py-0.5 rounded bg-surface-elevated border border-subtle text-secondary-theme flex items-center gap-1">
                          <BookOpen size={10} />
                          <span>{ext.contextFileName}</span>
                        </span>
                      {/if}
                      {#if ext.mcpServers.length > 0}
                        <span class="text-[10px] font-mono px-2 py-0.5 rounded bg-emerald-500/10 border border-emerald-500/25 text-emerald-300 flex items-center gap-1">
                          <Server size={10} />
                          <span>MCP: {ext.mcpServers.join(", ")}</span>
                        </span>
                      {/if}
                      {#if ext.hasHooks}
                        <span
                          class="text-[10px] font-mono px-2 py-0.5 rounded bg-amber-500/15 border border-amber-500/30 text-amber-300 flex items-center gap-1"
                          title="Extension hooks execute on the host (not inside sandboxed containers)"
                        >
                          <Shield size={10} />
                          <span>hooks (host-only in sandbox)</span>
                        </span>
                      {/if}
                      {#if ext.excludeToolsCount > 0}
                        <span class="text-[10px] font-mono px-2 py-0.5 rounded bg-surface-elevated border border-subtle text-muted-theme">
                          -{ext.excludeToolsCount} excluded tool{ext.excludeToolsCount === 1 ? "" : "s"}
                        </span>
                      {/if}
                    </div>
                  </div>

                  <div class="text-[10px] font-mono text-muted-theme truncate pt-1 border-t border-subtle/60" title={ext.path}>
                    {ext.path}
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {:else}
        <!-- Navigation Tab Strip (agy mode) -->
        <div class="px-6 py-2.5 border-b border-subtle bg-surface-elevated/40 flex items-center justify-between gap-4">
          <div class="flex items-center gap-1.5 p-0.5 bg-app rounded-lg border border-subtle">
            <button
              onclick={() => (activeTab = "installed")}
              class="flex items-center gap-1.5 px-3.5 py-1.5 rounded-md text-xs font-medium transition-all cursor-pointer {activeTab === 'installed' ? 'bg-surface-elevated text-accent-theme shadow-xs border border-subtle' : 'text-secondary-theme hover:text-primary-theme'}"
            >
              <Package size={13} />
              <span>Installed ({plugins.length})</span>
            </button>
            <button
              onclick={() => (activeTab = "catalog")}
              class="flex items-center gap-1.5 px-3.5 py-1.5 rounded-md text-xs font-medium transition-all cursor-pointer {activeTab === 'catalog' ? 'bg-surface-elevated text-accent-theme shadow-xs border border-subtle' : 'text-secondary-theme hover:text-primary-theme'}"
            >
              <Download size={13} />
              <span>Explore Catalog</span>
            </button>
            <button
              onclick={() => (activeTab = "create")}
              class="flex items-center gap-1.5 px-3.5 py-1.5 rounded-md text-xs font-medium transition-all cursor-pointer {activeTab === 'create' ? 'bg-surface-elevated text-accent-theme shadow-xs border border-subtle' : 'text-secondary-theme hover:text-primary-theme'}"
            >
              <Plus size={13} />
              <span>+ Create Custom</span>
            </button>
          </div>

          {#if activeTab === "installed"}
            <div class="flex items-center gap-2">
              <div class="relative w-56">
                <Search size={13} class="absolute left-2.5 top-1/2 -translate-y-1/2 text-muted-theme" />
                <input
                  type="text"
                  bind:value={searchQuery}
                  placeholder="Search plugins & skills..."
                  class="w-full pl-8 pr-3 py-1 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme placeholder:text-muted-theme focus:outline-hidden focus:border-accent-theme/60 transition-colors"
                />
              </div>
              <label class="flex items-center gap-1 text-[11px] text-secondary-theme cursor-pointer select-none" title="Pass --force to overwrite already-imported plugins (agy 1.5.24+)">
                <input type="checkbox" bind:checked={forceImportClaude} class="rounded text-accent-theme" />
                <span>Force</span>
              </label>
              <Tooltip text="Import plugins previously configured for Claude Code (agy plugin import claude)" position="bottom">
                <button
                  type="button"
                  onclick={() => handleImportClaudePlugins()}
                  disabled={isImportingClaude || isSubmitting}
                  class="px-2.5 py-1 rounded-lg bg-surface hover:bg-surface-hover border border-theme-default text-[11px] font-medium text-secondary-theme hover:text-primary-theme transition-colors cursor-pointer disabled:opacity-50 flex items-center gap-1 shrink-0"
                >
                  <Download size={12} class={isImportingClaude ? "animate-spin text-accent-theme" : "text-accent-theme"} />
                  <span>{isImportingClaude ? "Importing..." : "Import Claude Code"}</span>
                </button>
              </Tooltip>
            </div>
          {/if}
        </div>

        <!-- Status Message Banner -->
        {#if statusMessage}
          <div
            class="px-6 py-2 text-xs flex items-center justify-between border-b {statusMessage.type === 'success' ? 'bg-emerald-500/10 text-emerald-300 border-emerald-500/20' : statusMessage.type === 'error' ? 'bg-rose-500/10 text-rose-300 border-rose-500/20' : 'bg-sky-500/10 text-sky-300 border-sky-500/20'}"
          >
            <span>{statusMessage.text}</span>
            <button onclick={() => (statusMessage = null)} class="opacity-70 hover:opacity-100 cursor-pointer">
              <X size={12} />
            </button>
          </div>
        {/if}

        <!-- Plugin Validation Report Banner -->
        {#if validationResult}
          <div
            class="px-6 py-2.5 text-xs border-b space-y-1.5 {validationResult.success ? 'bg-emerald-500/10 text-emerald-300 border-emerald-500/25' : 'bg-amber-500/10 text-amber-200 border-amber-500/30'}"
          >
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 font-semibold flex-wrap">
                {#if validationResult.success}
                  <CheckCircle2 size={14} class="text-emerald-400 shrink-0" />
                  <span>Validation Passed ({validationResult.target})</span>
                {:else}
                  <AlertCircle size={14} class="text-amber-400 shrink-0" />
                  <span>Validation Issues Found ({validationResult.target})</span>
                {/if}
                {#if validationResult.strict}
                  <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-amber-500/20 text-amber-300 border border-amber-500/30">
                    --strict
                  </span>
                {/if}
                {#if (validationResult.errors?.length ?? 0) > 0}
                  {const errCount = $derived(validationResult.errors?.length ?? 0)}
                  <span class="px-1.5 py-0.5 rounded text-[10px] bg-rose-500/20 text-rose-300">
                    {errCount} error{errCount === 1 ? "" : "s"}
                  </span>
                {/if}
                {#if (validationResult.warnings?.length ?? 0) > 0}
                  {const warnCount = $derived(validationResult.warnings?.length ?? 0)}
                  <span class="px-1.5 py-0.5 rounded text-[10px] bg-amber-500/20 text-amber-300">
                    {warnCount} warning{warnCount === 1 ? "" : "s"}
                  </span>
                {/if}
                {#if (validationResult.notes?.length ?? 0) > 0}
                  {const noteCount = $derived(validationResult.notes?.length ?? 0)}
                  <span class="px-1.5 py-0.5 rounded text-[10px] bg-sky-500/20 text-sky-300">
                    {noteCount} note{noteCount === 1 ? "" : "s"}
                  </span>
                {/if}
                {#if validationResult.agentPluginsSpec}
                  <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-purple-500/20 text-purple-300 border border-purple-500/30">
                    Agent Plugins spec
                  </span>
                {/if}
              </div>
              <button
                type="button"
                onclick={() => (validationResult = null)}
                class="opacity-70 hover:opacity-100 cursor-pointer"
                aria-label="Dismiss validation report"
              >
                <X size={12} />
              </button>
            </div>
            {#if validationResult.components}
              {const c = $derived(validationResult.components)}
              <div class="flex items-center flex-wrap gap-1.5 text-[10px] font-mono opacity-90">
                {#each [
                  ["skill", c.skills],
                  ["rule", c.rules],
                  ["hook", c.hooks],
                  ["agent", c.agents],
                  ["mcp", c.mcpServers],
                  ["theme", c.themes],
                  ["sidecar", c.sidecars],
                ] as [label, count]}
                  {#if Number(count) > 0}
                    <span class="px-1.5 py-0.5 rounded bg-surface/60 border border-subtle">
                      {count} {label}{Number(count) === 1 || label === "mcp" ? "" : "s"}
                    </span>
                  {/if}
                {/each}
              </div>
            {/if}
            {#if validationResult.issues.length > 0}
              <ul class="list-disc pl-5 space-y-0.5 text-[11px] font-mono">
                {#each validationResult.issues as issue}
                  <li class={issue.startsWith("[error]") ? "text-rose-300" : issue.startsWith("[warning]") ? "text-amber-300" : issue.startsWith("[note]") ? "text-sky-300" : ""}>{issue}</li>
                {/each}
              </ul>
            {:else if validationResult.rawOutput}
              <p class="text-[11px] opacity-85 font-mono">{validationResult.rawOutput}</p>
            {/if}
          </div>
        {/if}

        <!-- Tab Body Content -->
        <div class="flex-1 overflow-y-auto p-6 space-y-4">
          <!-- TAB 1: INSTALLED PLUGINS -->
          {#if activeTab === "installed"}
            {#if isLoading}
              <div class="py-16 flex flex-col items-center justify-center text-secondary-theme gap-2">
                <RefreshCw size={24} class="animate-spin text-accent-theme" />
                <span class="text-xs">Loading installed plugins...</span>
              </div>
            {:else if filteredPlugins.length === 0}
              <div class="py-16 text-center text-muted-theme space-y-2">
                <Package size={32} class="mx-auto opacity-40 mb-1" />
                <div class="text-sm font-medium text-secondary-theme">No plugins found</div>
                <div class="text-xs max-w-sm mx-auto">
                  {searchQuery ? "No installed plugins match your search query." : "No plugins are currently installed in your Antigravity environment."}
                </div>
              </div>
            {:else}
              <div class="grid grid-cols-1 gap-3">
                {#each filteredPlugins as plugin (`${plugin.name}@${plugin.source || ''}`)}
                  <div
                    class="p-4 rounded-xl border border-theme-default bg-surface hover:border-accent-theme/30 transition-all flex flex-col gap-3"
                  >
                    <div class="flex items-start justify-between gap-3">
                      <div class="flex items-start gap-3 min-w-0">
                        <div class="w-10 h-10 rounded-xl bg-surface-elevated border border-subtle flex items-center justify-center text-accent-theme font-bold font-mono text-sm shrink-0 shadow-2xs" title="Remote plugin logos are blocked by policy">
                          {plugin.name.slice(0, 2).toUpperCase()}
                        </div>
                        <div class="min-w-0">
                          <div class="flex items-center gap-2 flex-wrap">
                            <span class="font-semibold text-xs text-primary-theme truncate">
                              {plugin.displayName || plugin.name}
                            </span>
                            <span class="text-[10px] font-mono text-muted-theme">
                              {plugin.name}
                            </span>
                            {#if plugin.version}
                              <span class="text-[10px] font-mono px-1.5 py-0.2 rounded bg-surface-elevated border border-subtle text-secondary-theme">
                                v{plugin.version}
                              </span>
                            {/if}
                            {#if plugin.source}
                              <span class="text-[9px] uppercase tracking-wider font-semibold px-1.5 py-0.2 rounded bg-accent-theme/10 text-accent-theme border border-accent-theme/20">
                                {plugin.source}
                              </span>
                            {/if}
                            {#if plugin.needsReview}
                              <span class="text-[9px] uppercase tracking-wider font-semibold px-1.5 py-0.2 rounded bg-amber-500/15 text-amber-300 border border-amber-500/35">
                                needs review
                              </span>
                            {/if}
                          </div>
                          <p class="text-xs text-secondary-theme mt-1 leading-relaxed line-clamp-2">
                            {plugin.description || "No description provided."}
                          </p>
                        </div>
                      </div>

                      <!-- Enable / Disable Switch -->
                      <div class="flex items-center gap-2 shrink-0">
                        <span class="text-[11px] font-medium {plugin.enabled ? 'text-emerald-400' : 'text-muted-theme'}">
                          {plugin.enabled ? "Active" : "Disabled"}
                        </span>
                        <button
                          type="button"
                          role="switch"
                          aria-label={plugin.enabled ? `Disable ${plugin.displayName || plugin.name}` : `Enable ${plugin.displayName || plugin.name}`}
                          aria-checked={plugin.enabled}
                          disabled={isSubmitting}
                          onclick={() => handleTogglePlugin(plugin)}
                          class="w-9 h-5 rounded-full transition-colors relative cursor-pointer disabled:opacity-50 {plugin.enabled ? 'bg-accent-theme' : 'bg-surface-elevated border border-subtle'}"
                        >
                          <span
                            class="absolute top-0.5 left-0.5 w-4 h-4 rounded-full bg-white transition-transform {plugin.enabled ? 'translate-x-4' : 'translate-x-0'}"
                          ></span>
                        </button>
                      </div>
                    </div>

                    {#if plugin.name === "akbo" && (mcpDiagnostics?.admin_blocked || akboCliOnlyMode)}
                      <div class="px-3 py-2 rounded-lg text-[11px] flex items-start gap-2 {mcpDiagnostics?.admin_blocked ? 'bg-amber-500/10 border border-amber-500/25 text-amber-300' : 'bg-sky-500/10 border border-sky-500/25 text-sky-300'}">
                        <AlertCircle size={13} class="shrink-0 mt-0.5 {mcpDiagnostics?.admin_blocked ? 'text-amber-400' : 'text-sky-400'}" />
                        <span>
                          {#if mcpDiagnostics?.admin_blocked}
                            <strong>MCP Blocked by BAIC Admin Controls:</strong> Antigravity policy restricts MCP tools. AKBO automatically operates via <code class="font-mono">cli.cjs</code> + <code class="font-mono">SessionStart</code>/<code class="font-mono">Stop</code> hooks (<code class="font-mono">akbo-cli@{AKBO_CLI_VERSION}</code>).
                          {:else}
                            <strong>CLI-Only Mode Active:</strong> <code class="font-mono">mcp_config.json</code> is omitted; AKBO runs via <code class="font-mono">cli.cjs</code> + <code class="font-mono">SessionStart</code>/<code class="font-mono">Stop</code> hooks.
                          {/if}
                        </span>
                      </div>
                    {/if}

                    <!-- Component Pills & Actions -->
                    <div class="pt-2 border-t border-subtle/60 flex flex-wrap items-center justify-between gap-2 text-[11px]">
                      <div class="flex flex-wrap items-center gap-2">
                        {#if plugin.skills && plugin.skills.length > 0}
                          <Tooltip text={`Skills: ${plugin.skills.join(', ')}`} position="top">
                            <span class="flex items-center gap-1 px-2 py-0.5 rounded-md bg-surface-elevated text-secondary-theme border border-subtle">
                              <BookOpen size={11} class="text-accent-theme" />
                              <span>{plugin.skills.length} {plugin.skills.length === 1 ? 'Skill' : 'Skills'}</span>
                            </span>
                          </Tooltip>
                        {/if}
                        {#if plugin.mcpServers && plugin.mcpServers.length > 0}
                          <Tooltip text={`MCP: ${plugin.mcpServers.join(', ')}`} position="top">
                            <span class="flex items-center gap-1 px-2 py-0.5 rounded-md bg-surface-elevated text-secondary-theme border border-subtle">
                              <Server size={11} class="text-emerald-400" />
                              <span>{plugin.mcpServers.length} MCP</span>
                            </span>
                          </Tooltip>
                        {/if}
                        {#if plugin.rules && plugin.rules.length > 0}
                          <span class="flex items-center gap-1 px-2 py-0.5 rounded-md bg-surface-elevated text-secondary-theme border border-subtle">
                            <Shield size={11} class="text-sky-400" />
                            <span>Rules</span>
                          </span>
                        {/if}
                        {#if plugin.hooks && plugin.hooks.length > 0}
                          {const pluginKey = $derived(`${plugin.name}@${plugin.source || ''}`)}
                          <button
                            type="button"
                            onclick={() => (expandedHooksPluginKey = expandedHooksPluginKey === pluginKey ? null : pluginKey)}
                            class="flex items-center gap-1 px-2 py-0.5 rounded-md bg-amber-500/10 hover:bg-amber-500/20 text-amber-300 border border-amber-500/30 cursor-pointer transition-colors"
                            title="Inspect read-only plugin hooks and commands"
                          >
                            <AlertCircle size={11} />
                            <span>{plugin.hooks.length} {plugin.hooks.length === 1 ? 'Hook' : 'Hooks'} (read-only)</span>
                          </button>
                        {/if}
                        {#if plugin.name === "akbo" && akboCliStatus}
                          <Tooltip
                            text={akboCliStatus.localInstalled
                              ? isLocalAkboOutdated
                                ? `Local plugin runtime is v${akboCliStatus.localVersion}; update to v${AKBO_CLI_VERSION} in Configure Pool`
                                : `Offline plugin runtime ready (v${akboCliStatus.localVersion || AKBO_CLI_VERSION})`
                              : akboCliStatus.globalAkboAvailable
                                ? "Using global akbo binary on PATH"
                                : "No local or global akbo binary found; falls back to npx (requires npm registry access)"}
                            position="top"
                          >
                            <span class="flex items-center gap-1 px-2 py-0.5 rounded-md bg-surface-elevated border border-subtle {akboCliStatus.localInstalled ? (isLocalAkboOutdated ? 'text-amber-300' : 'text-emerald-400') : akboCliStatus.globalAkboAvailable ? 'text-sky-400' : 'text-amber-300'}">
                              <CheckCircle2 size={11} />
                              <span>
                                {#if akboCliStatus.localInstalled}
                                  Offline CLI {akboCliStatus.localVersion ? `v${akboCliStatus.localVersion}` : 'Ready'}{isLocalAkboOutdated ? ' (Update)' : ''}
                                {:else if akboCliStatus.globalAkboAvailable}
                                  Global CLI
                                {:else}
                                  CLI via npx
                                {/if}
                              </span>
                            </span>
                          </Tooltip>
                        {/if}
                      </div>

                      <div class="flex items-center gap-1.5 ml-auto">
                        {#if plugin.name === "akbo"}
                          <Tooltip text="Update / Repair AKBO scripts, rules, and hooks (keeps pool config)" position="top">
                            <button
                              type="button"
                              onclick={() => handleInstallTarget("akbo")}
                              disabled={isSubmitting}
                              class="flex items-center gap-1 px-2 py-1 rounded hover:bg-surface-elevated text-secondary-theme hover:text-accent-theme transition-colors cursor-pointer disabled:opacity-50"
                            >
                              <RefreshCw size={12} />
                              <span>Repair / Update</span>
                            </button>
                          </Tooltip>
                          <Tooltip text="Configure Central Knowledge Pool directory & dreaming" position="top">
                            <button
                              onclick={() => {
                                loadAkboPoolConfig();
                                loadStagedAkboProposals();
                                isPoolConfigOpen = !isPoolConfigOpen;
                              }}
                              class="flex items-center gap-1 px-2 py-1 rounded bg-accent-theme/10 hover:bg-accent-theme/20 text-accent-theme border border-accent-theme/30 transition-colors cursor-pointer text-xs"
                            >
                              <Sliders size={12} />
                              <span>Configure Pool</span>
                              {#if stagedProposals.length > 0}
                                <span class="px-1.5 py-0.2 rounded-full bg-amber-500/20 text-amber-300 border border-amber-500/35 text-[10px] font-mono">
                                  {stagedProposals.length} staged
                                </span>
                              {/if}
                            </button>
                          </Tooltip>
                        {/if}
                        {#if plugin.path}
                          <Tooltip text="Reveal folder in Windows File Explorer" position="top">
                            <button
                              onclick={() => handleOpenDir(plugin.path)}
                              class="flex items-center gap-1 px-2 py-1 rounded hover:bg-surface-elevated text-secondary-theme hover:text-primary-theme transition-colors cursor-pointer"
                            >
                              <Folder size={12} />
                              <span>Folder</span>
                            </button>
                          </Tooltip>
                        {/if}
                        <Tooltip text="Validate plugin manifest, skills, hooks, auth.json, and themes (agy plugin validate)" position="top">
                          <button
                            type="button"
                            onclick={() => handleValidatePlugin(plugin, false)}
                            disabled={isValidating || isSubmitting}
                            class="flex items-center gap-1 px-2 py-1 rounded hover:bg-surface-elevated text-secondary-theme hover:text-accent-theme transition-colors cursor-pointer disabled:opacity-50"
                          >
                            <CheckCircle2 size={12} class="text-sky-400" />
                            <span>Validate</span>
                          </button>
                        </Tooltip>
                        <Tooltip text="Strict validation: fail on warnings too (--strict)" position="top">
                          <button
                            type="button"
                            onclick={() => handleValidatePlugin(plugin, true)}
                            disabled={isValidating || isSubmitting}
                            class="flex items-center gap-1 px-2 py-1 rounded hover:bg-surface-elevated text-secondary-theme hover:text-amber-400 transition-colors cursor-pointer disabled:opacity-50"
                          >
                            <Shield size={11} class="text-amber-400" />
                            <span>Strict</span>
                          </button>
                        </Tooltip>
                        {#if plugin.source !== "antigravity-plugins-official"}
                          <Tooltip text="Uninstall plugin" position="top">
                            <button
                              onclick={() => handleUninstall(plugin)}
                              disabled={isSubmitting}
                              class="p-1 hover:text-rose-400 text-muted-theme rounded hover:bg-surface-elevated transition-colors cursor-pointer disabled:opacity-50"
                            >
                              <Trash2 size={13} />
                            </button>
                          </Tooltip>
                        {/if}
                      </div>
                    </div>

                    {#if plugin.hooks && plugin.hooks.length > 0 && expandedHooksPluginKey === `${plugin.name}@${plugin.source || ''}`}
                      <div class="p-3 rounded-lg bg-app border border-amber-500/25 space-y-1.5 text-[11px]">
                        <div class="flex items-center justify-between">
                          <span class="font-semibold text-amber-300">Read-Only Hook Commands (hooks.json)</span>
                          <span class="text-[10px] text-muted-theme">Executed on local events</span>
                        </div>
                        <div class="space-y-1 max-h-40 overflow-y-auto font-mono">
                          {#each plugin.hooks as hook}
                            <div class="px-2 py-1 rounded bg-surface border border-subtle text-[10px] text-secondary-theme flex items-start gap-2">
                              <span class="px-1.5 py-0.2 rounded bg-amber-500/15 text-amber-300 shrink-0">{hook.event}</span>
                              <span class="break-all select-all text-primary-theme">{hook.command}</span>
                            </div>
                          {/each}
                        </div>
                      </div>
                    {/if}

                    {#if plugin.name === "akbo" && isPoolConfigOpen}
                      <div class="mt-2 p-3.5 rounded-xl bg-surface-elevated/70 border border-subtle space-y-3">
                        <div class="flex items-center justify-between">
                          <span class="font-semibold text-xs text-primary-theme flex items-center gap-1.5">
                            <Sliders size={13} class="text-accent-theme" />
                            Central Knowledge Pool Configuration
                          </span>
                          <button
                            onclick={() => (isPoolConfigOpen = false)}
                            class="text-muted-theme hover:text-primary-theme cursor-pointer"
                          >
                            <X size={12} />
                          </button>
                        </div>

                        <div>
                          <label for="akbo-pool-dir-input" class="block text-[11px] font-medium text-secondary-theme mb-1">
                            Central Pool Directory (mirrors <code class="text-accent-theme">projects/&lt;project-name&gt;/</code>)
                          </label>
                          <input
                            id="akbo-pool-dir-input"
                            type="text"
                            bind:value={akboPoolDir}
                            placeholder="e.g. C:\Users\user\.akb\central-pool"
                            class="w-full px-2.5 py-1.5 rounded-md bg-surface border border-theme-default text-xs text-primary-theme placeholder:text-muted-theme focus:outline-hidden focus:border-accent-theme/60 font-mono transition-colors"
                          />
                        </div>

                        <div class="flex items-center justify-between pt-1">
                          <div class="text-[11px]">
                            <span class="font-medium text-primary-theme">Review Proposals (<code class="text-xs">--stage-only</code>)</span>
                            <p class="text-muted-theme text-[10px]">When ON, Stop-hook dreaming stages drafts into <code class="text-[10px]">.akb/staged/</code> instead of writing directly to <code class="text-[10px]">knowledge/*.yaml</code>.</p>
                          </div>
                          <button
                            type="button"
                            role="switch"
                            aria-label="Toggle stage-only mode"
                            aria-checked={akboStageOnly}
                            onclick={() => (akboStageOnly = !akboStageOnly)}
                            class="w-8 h-4.5 rounded-full transition-colors relative cursor-pointer {akboStageOnly ? 'bg-accent-theme' : 'bg-surface border border-subtle'}"
                          >
                            <span
                              class="absolute top-0.5 left-0.5 w-3.5 h-3.5 rounded-full bg-white transition-transform {akboStageOnly ? 'translate-x-3.5' : 'translate-x-0'}"
                            ></span>
                          </button>
                        </div>

                        <div class="flex items-center justify-between pt-1">
                          <div class="text-[11px]">
                            <span class="font-medium text-primary-theme">CLI-Only Mode (Disable MCP server)</span>
                            <p class="text-muted-theme text-[10px]">When ON, omits <code class="text-[10px]">mcp_config.json</code> so Antigravity skips MCP preloading (recommended when BAIC blocks MCP) and uses <code class="text-[10px]">cli.cjs</code> + Hooks exclusively.</p>
                          </div>
                          <button
                            type="button"
                            role="switch"
                            aria-label="Toggle CLI-only mode"
                            aria-checked={akboCliOnlyMode}
                            onclick={() => (akboCliOnlyMode = !akboCliOnlyMode)}
                            class="w-8 h-4.5 rounded-full transition-colors relative cursor-pointer {akboCliOnlyMode ? 'bg-accent-theme' : 'bg-surface border border-subtle'}"
                          >
                            <span
                              class="absolute top-0.5 left-0.5 w-3.5 h-3.5 rounded-full bg-white transition-transform {akboCliOnlyMode ? 'translate-x-3.5' : 'translate-x-0'}"
                            ></span>
                          </button>
                        </div>

                        <div class="pt-2 border-t border-subtle/60 flex flex-wrap items-center justify-between gap-2">
                          <div class="text-[11px]">
                            <span class="font-medium text-primary-theme">Offline Plugin CLI Runtime (<code class="text-xs">akbo-cli@{AKBO_CLI_VERSION}</code>)</span>
                            <p class="text-muted-theme text-[10px]">
                              {#if akboCliStatus?.localInstalled && isLocalAkboOutdated}
                                Local plugin runtime is <code class="text-[10px]">v{akboCliStatus.localVersion}</code> — update to <code class="text-[10px]">v{AKBO_CLI_VERSION}</code> for single-parse AST, indexed CKG, security hardening, and deletion-aware cache fixes.
                              {:else if akboCliStatus?.localInstalled}
                                Installed locally in plugin (<code class="text-[10px]">v{akboCliStatus.localVersion || AKBO_CLI_VERSION}</code>) — zero <code class="text-[10px]">npx</code> or proxy calls needed.
                              {:else}
                                Install once into <code class="text-[10px]">plugins/akbo/node_modules</code> for offline/proxy-free <code class="text-[10px]">cli.cjs</code> and hook execution.
                              {/if}
                            </p>
                          </div>
                          <button
                            type="button"
                            onclick={handleInstallAkboCliLocal}
                            disabled={isInstallingAkboCli || isSubmitting}
                            class="px-2.5 py-1.5 rounded-lg bg-surface hover:bg-surface-hover border border-theme-default text-xs font-medium text-primary-theme transition-colors cursor-pointer disabled:opacity-50 flex items-center gap-1.5 shrink-0"
                          >
                            <Download size={12} class={isInstallingAkboCli ? "animate-spin text-accent-theme" : "text-accent-theme"} />
                            <span>
                              {#if isInstallingAkboCli}
                                Installing...
                              {:else if isLocalAkboOutdated}
                                Update to v{AKBO_CLI_VERSION}
                              {:else if akboCliStatus?.localInstalled}
                                Reinstall Offline CLI
                              {:else}
                                Install Offline CLI
                              {/if}
                            </span>
                          </button>
                        </div>

                        <div class="flex justify-end pt-1">
                          <button
                            onclick={handleSaveAkboPoolConfig}
                            disabled={isSavingPoolConfig}
                            class="px-3 py-1.5 rounded-lg bg-accent-theme text-white text-xs font-medium hover:opacity-90 transition-opacity cursor-pointer disabled:opacity-50 flex items-center gap-1.5"
                          >
                            <Check size={12} />
                            <span>Save Pool Config</span>
                          </button>
                        </div>

                        <!-- Pending Staged Memory ("Dream") Proposals -->
                        <div class="pt-3 mt-2 border-t border-subtle space-y-2">
                          <div class="flex items-center justify-between gap-2 flex-wrap">
                            <div class="flex items-center gap-2">
                              <span class="text-xs font-semibold text-primary-theme">
                                Pending Dream Memory Proposals
                              </span>
                              <span class="px-1.5 py-0.5 rounded bg-surface text-[10px] font-mono text-muted-theme border border-subtle">
                                {stagedProposals.length}
                              </span>
                            </div>
                            <div class="flex items-center gap-1.5">
                              {#if stagedProposals.length > 1}
                                <button
                                  type="button"
                                  onclick={() => handleResolveStagedProposal("all", true)}
                                  disabled={Boolean(resolvingProposalId)}
                                  class="px-2 py-1 rounded bg-emerald-500/15 hover:bg-emerald-500/25 text-emerald-400 border border-emerald-500/30 text-[11px] font-medium cursor-pointer disabled:opacity-45"
                                >
                                  {resolvingProposalId === "all" ? "Approving..." : "Approve All"}
                                </button>
                              {/if}
                              <button
                                type="button"
                                onclick={loadStagedAkboProposals}
                                disabled={isLoadingStagedProposals || !activeWorkspace?.path}
                                class="flex items-center gap-1 px-2 py-1 rounded bg-surface hover:bg-surface-hover text-secondary-theme border border-subtle text-[11px] cursor-pointer disabled:opacity-45"
                              >
                                <RefreshCw size={11} class={isLoadingStagedProposals ? "animate-spin" : ""} />
                                <span>Refresh</span>
                              </button>
                            </div>
                          </div>

                          {#if !activeWorkspace?.path}
                            <p class="text-[11px] text-muted-theme">
                              Select an active workspace to inspect or approve its staged AKBO memory proposals.
                            </p>
                          {:else if isLoadingStagedProposals}
                            <p class="text-[11px] text-muted-theme">Loading staged memory proposals...</p>
                          {:else if stagedProposals.length === 0}
                            <p class="text-[11px] text-muted-theme">
                              No pending staged memory proposals for this workspace.
                            </p>
                          {:else}
                            <div class="space-y-2 max-h-56 overflow-y-auto pr-1">
                              {#each stagedProposals as prop (prop.id)}
                                <div class="p-2.5 rounded-lg bg-app border border-subtle space-y-1">
                                  <div class="flex items-start justify-between gap-2">
                                    <div class="min-w-0">
                                      <div class="flex items-center gap-1.5 flex-wrap">
                                        <span class="font-mono text-[10px] px-1.5 py-0.5 rounded bg-accent-theme/12 text-accent-theme border border-accent-theme/25">
                                          {prop.targetUnitId}
                                        </span>
                                        <span class="text-[10px] text-muted-theme">{prop.domain} · {prop.action}</span>
                                      </div>
                                      <div class="text-xs font-medium text-primary-theme mt-1">{prop.title}</div>
                                    </div>
                                    <div class="flex items-center gap-1 shrink-0">
                                      <button
                                        type="button"
                                        onclick={() => handleResolveStagedProposal(prop.id, true)}
                                        disabled={Boolean(resolvingProposalId)}
                                        class="px-2 py-1 rounded bg-emerald-500/15 hover:bg-emerald-500/25 text-emerald-400 border border-emerald-500/30 text-[10px] font-medium cursor-pointer disabled:opacity-45"
                                        title="Approve proposal into knowledge/"
                                      >
                                        Approve
                                      </button>
                                      <button
                                        type="button"
                                        onclick={() => handleResolveStagedProposal(prop.id, false)}
                                        disabled={Boolean(resolvingProposalId)}
                                        class="px-2 py-1 rounded bg-rose-500/12 hover:bg-rose-500/20 text-rose-400 border border-rose-500/25 text-[10px] font-medium cursor-pointer disabled:opacity-45"
                                        title="Reject proposal"
                                      >
                                        Reject
                                      </button>
                                    </div>
                                  </div>
                                  {#if prop.proposedRule}
                                    <div class="text-[11px] text-secondary-theme leading-snug">{prop.proposedRule}</div>
                                  {/if}
                                  {#if prop.reason}
                                    <div class="text-[10px] text-muted-theme leading-snug break-words">{prop.reason}</div>
                                  {/if}
                                </div>
                              {/each}
                            </div>
                          {/if}
                        </div>
                      </div>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}

          <!-- TAB 2: EXPLORE CATALOG -->
          {:else if activeTab === "catalog"}
            <div class="space-y-4">
              <!-- Custom Install Bar -->
              <div class="p-4 rounded-xl border border-subtle bg-surface/60 flex items-center gap-3">
                <input
                  type="text"
                  bind:value={customInstallTarget}
                  placeholder="Plugin name (no @marketplace needed), user/repo, or https://github.com/owner/repo..."
                  class="flex-1 px-3 py-2 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme placeholder:text-muted-theme focus:outline-hidden focus:border-accent-theme/60 transition-colors"
                />
                <button
                  onclick={() => handleInstallTarget(customInstallTarget)}
                  disabled={isSubmitting || !customInstallTarget.trim()}
                  class="px-4 py-2 rounded-lg bg-accent-theme text-white text-xs font-semibold hover:opacity-90 transition-opacity cursor-pointer disabled:opacity-50 flex items-center gap-1.5 shrink-0"
                >
                  <Download size={13} />
                  <span>Install</span>
                </button>
              </div>

              <!-- Curated Showcase List -->
              <div class="text-[11px] font-semibold uppercase text-muted-theme tracking-wider px-1">
                Featured Official & Partner Plugins
              </div>

              <div class="grid grid-cols-1 gap-3">
                {#each CURATED_CATALOG as item (item.id)}
                  {const isInstalled = $derived(plugins.some((p) => p.name === item.id))}
                  <div class="p-4 rounded-xl border border-theme-default bg-surface flex items-start justify-between gap-4">
                    <div class="space-y-1 min-w-0">
                      <div class="flex items-center gap-2">
                        <span class="font-semibold text-xs text-primary-theme">{item.name}</span>
                        <span class="text-[10px] font-mono text-muted-theme">({item.id})</span>
                        <span class="text-[9px] uppercase tracking-wider px-1.5 py-0.2 rounded bg-surface-elevated border border-subtle text-secondary-theme">
                          {item.category}
                        </span>
                      </div>
                      <p class="text-xs text-secondary-theme leading-relaxed">
                        {item.description}
                      </p>
                      <div class="flex items-center gap-1.5 text-[10px] text-muted-theme pt-1">
                        <span>Skills included:</span>
                        {#each item.skills as s}
                          <span class="px-1.5 py-0.2 rounded bg-surface-elevated font-mono text-[10px]">{s}</span>
                        {/each}
                      </div>
                    </div>

                    <div class="shrink-0">
                      {#if isInstalled}
                        <span class="flex items-center gap-1 px-3 py-1.5 rounded-lg bg-emerald-500/10 border border-emerald-500/30 text-emerald-300 text-xs font-medium">
                          <CheckCircle2 size={13} />
                          <span>Installed</span>
                        </span>
                      {:else}
                        <button
                          onclick={() => handleInstallTarget(item.id)}
                          disabled={isSubmitting}
                          class="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-surface hover:bg-surface-hover border border-subtle hover:border-accent-theme/40 text-xs font-medium text-primary-theme transition-colors cursor-pointer disabled:opacity-50"
                        >
                          <Download size={13} class="text-accent-theme" />
                          <span>Install</span>
                        </button>
                      {/if}
                    </div>
                  </div>
                {/each}
              </div>
            </div>

          <!-- TAB 3: CREATE CUSTOM PLUGIN -->
          {:else if activeTab === "create"}
            <div class="space-y-4 max-w-2xl">
              <div class="p-4 rounded-xl border border-accent-theme/20 bg-accent-theme/5 flex items-start gap-3">
                <Sparkles size={18} class="text-accent-theme shrink-0 mt-0.5" />
                <div class="text-xs space-y-1">
                  <div class="font-semibold text-primary-theme">Create Your Custom Plugin Bundle</div>
                  <p class="text-secondary-theme leading-relaxed">
                    Packages skills, MCP servers, agent rules, and subagents into a unified bundle in <code class="text-accent-theme font-mono">%USERPROFILE%\.gemini\config\plugins\&lt;name&gt;</code>.
                  </p>
                </div>
              </div>

              <div class="space-y-3 text-xs">
                <div>
                  <label for="plugin-name-input" class="block font-medium text-primary-theme mb-1">
                    Plugin Identifier (Directory Name) *
                  </label>
                  <input
                    id="plugin-name-input"
                    type="text"
                    bind:value={formName}
                    placeholder="e.g. database-tools or my-team-assistant"
                    class="w-full px-3 py-2 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme placeholder:text-muted-theme focus:outline-hidden focus:border-accent-theme/60 transition-colors font-mono"
                  />
                  <span class="text-[10px] text-muted-theme">Lower-case alphanumeric with hyphens.</span>
                </div>

                <div>
                  <label for="plugin-display-name-input" class="block font-medium text-primary-theme mb-1">
                    Display Name
                  </label>
                  <input
                    id="plugin-display-name-input"
                    type="text"
                    bind:value={formDisplayName}
                    placeholder="e.g. Database Tools"
                    class="w-full px-3 py-2 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme placeholder:text-muted-theme focus:outline-hidden focus:border-accent-theme/60 transition-colors"
                  />
                </div>

                <div>
                  <label for="plugin-desc-input" class="block font-medium text-primary-theme mb-1">
                    Description
                  </label>
                  <textarea
                    id="plugin-desc-input"
                    bind:value={formDescription}
                    rows="2"
                    placeholder="What does this plugin do? (e.g. Custom database schemas, migration runners, and SQL review rules)"
                    class="w-full px-3 py-2 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme placeholder:text-muted-theme focus:outline-hidden focus:border-accent-theme/60 transition-colors"
                  ></textarea>
                </div>

                <!-- Capabilities Selection -->
                <div class="pt-2 border-t border-subtle space-y-2">
                  <div class="font-semibold text-primary-theme">Select Bundle Components to Scaffold:</div>

                  <label class="flex items-center gap-2 cursor-pointer select-none">
                    <input type="checkbox" bind:checked={formIncludeSkill} class="rounded text-accent-theme" />
                    <span>Include Custom Skill (<code class="font-mono text-[11px]">skills/&lt;skill&gt;/SKILL.md</code>)</span>
                  </label>
                  {#if formIncludeSkill}
                    <div class="ml-6">
                      <input
                        type="text"
                        bind:value={formSkillName}
                        placeholder="Skill Name (e.g. db-migration)"
                        class="px-2.5 py-1.5 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme w-64 font-mono"
                      />
                    </div>
                  {/if}

                  <label class="flex items-center gap-2 cursor-pointer select-none">
                    <input type="checkbox" bind:checked={formIncludeMcp} class="rounded text-accent-theme" />
                    <span>Include Local MCP Server Config (<code class="font-mono text-[11px]">mcp_config.json</code>)</span>
                  </label>
                  {#if formIncludeMcp}
                    <div class="ml-6 text-[11px] {estimatedMcpPrefixLen > 52 ? 'text-amber-400' : 'text-muted-theme'}">
                      MCP prefix budget (`agy 1.5.25` 64-char limit): <code class="font-mono">mcp_{sanitizedFormPluginId || "plugin"}_&lt;server&gt;_</code> ({Math.max(0, 64 - estimatedMcpPrefixLen)} chars remaining for tool names with 6-char server ID).
                    </div>
                  {/if}

                  <label class="flex items-center gap-2 cursor-pointer select-none">
                    <input type="checkbox" bind:checked={formIncludeRules} class="rounded text-accent-theme" />
                    <span>Include Agent Rules & Directives (<code class="font-mono text-[11px]">rules/AGENTS.md</code>)</span>
                  </label>

                  <label class="flex items-center gap-2 cursor-pointer select-none">
                    <input type="checkbox" bind:checked={formIncludeAgent} class="rounded text-accent-theme" />
                    <span>Include Specialist Subagent (<code class="font-mono text-[11px]">agents/&lt;role&gt;.md</code>)</span>
                  </label>
                  {#if formIncludeAgent}
                    <div class="ml-6">
                      <input
                        type="text"
                        bind:value={formAgentName}
                        placeholder="Agent Name (e.g. reviewer)"
                        class="px-2.5 py-1.5 rounded-lg bg-surface border border-theme-default text-xs text-primary-theme w-64 font-mono"
                      />
                    </div>
                  {/if}
                </div>

                <div class="pt-4 flex items-center justify-end gap-2">
                  <button
                    onclick={handleCreatePlugin}
                    disabled={isSubmitting || !formName.trim()}
                    class="px-5 py-2.5 rounded-xl bg-accent-theme text-white text-xs font-semibold hover:opacity-90 transition-opacity cursor-pointer disabled:opacity-50 flex items-center gap-2 shadow-sm"
                  >
                    <Plus size={14} />
                    <span>Scaffold & Enable Plugin</span>
                  </button>
                </div>
              </div>
            </div>
          {/if}
        </div>
      {/if}
</ModalShell>
