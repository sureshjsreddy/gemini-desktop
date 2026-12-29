<script lang="ts">
  import type {
    Workspace,
    Session,
    Message,
    ToolPermissionPayload,
    WorkspaceFileEntry,
    ApprovalMode,
    ParsedDebugError,
    FileSnippetResult,
    ToolExecutionStep,
    TurnMilestoneStep,
    SessionFileChange,
    CliEngine,
    AttachmentItem,
    DynamicAcpCommand,
    ContextUsageStats,
    QueuedPromptItem,
    AcpErrorNotice,
  } from "#lib/types.ts";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import ToolCallGroup from "#lib/components/ToolCallGroup.svelte";
  import { parseToolSteps, cleanMessageContent, formatDuration } from "#lib/utils/toolSteps.ts";
  import ToolPermissionCard from "#lib/components/ToolPermissionCard.svelte";
  import DebugDoctorBanner from "#lib/components/DebugDoctorBanner.svelte";
  import ChatPromptComposer from "#lib/components/ChatPromptComposer.svelte";
  import { modalManager } from "#lib/modal.svelte.ts";
  import EngineSwitcher from "#lib/components/EngineSwitcher.svelte";
  import { engineStore } from "#lib/stores/engineStore.svelte.ts";
  import { getEffectiveModel } from "#lib/utils/engineModels.ts";
  import { formatTokenCount, estimateSessionFallbackTokens } from "#lib/utils/contextUsage.ts";
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { renderMarkdown, renderStreamingMarkdown } from "#lib/markdown.ts";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { dialogManager } from "#lib/dialog.svelte.ts";
  import { getModeConfig } from "#lib/utils/approvalModes.ts";
  import {
    evaluateEscEscRewind,
    extractConversationId,
  } from "#lib/utils/markdownMath.ts";
  import {
    Download,
    Sparkles,
    User,
    Copy,
    Check,
    RotateCcw,
    History,
    Compass,
    Edit3,
    ArrowDown,
    ArrowUp,
    PanelLeftClose,
    PanelLeftOpen,
    FileText,
    FileDiff,
    Minimize2,
    GitFork,
    Upload,
    Brain,
    ChevronRight,
    Quote,
    RefreshCw,
    X,
    AlertTriangle,
    ExternalLink,
    SlidersHorizontal,
    Gauge,
  } from "lucide-svelte";
  import { tick, onMount, onDestroy } from "svelte";

  let {
    workspace = null,
    session = null,
    workspaceFiles = [],
    messages = [],
    isStreaming = false,
    streamingText = "",
    streamingThoughtText = "",
    streamingThinkingStartedAt = undefined,
    streamingThinkingActive = false,
    streamingThinkingActiveStart = undefined,
    streamingThinkingDurationMs = undefined,
    streamingRetryNotice = "",
    messageThoughts = {},
    messageMilestones = {},
    streamingToolCalls = [],
    streamingPlanSteps = [],
    streamingSteeringHints = [],
    streamingStartedAt = undefined,
    toolPermission = null,
    pendingPermissionCount = 0,
    contextUsage = null,
    dynamicCommands = [],
    queuedPrompts = [],
    showSidebar = false,
    onToggleSidebar,
    showTerminalDrawer = $bindable(false),
    showSolutionExplorer = $bindable(true),
    approvalMode = "default",
    activeEngine = "gemini",
    onSendPrompt,
    onCancelPrompt,
    onSteerPrompt,
    onQueuePrompt,
    onRemoveQueuedPrompt,
    onToolResponse,
    onExport,
    onOpenMcpModal,
    onSwitchEngine,
    onOpenRewindModal,
    onOpenTemplatesModal,
    onForkSession,
    onOpenConversationRef,
    sessionResetNotice = null,
    onDismissSessionResetNotice,
    errorNotice = null,
    onDismissErrorNotice,
    onSelectAnotherModel,
    hasAlternateModelFamily = true,
    onOpenUsage,
    activeDebugError = null,
    activeFileSnippet = null,
    onDiagnoseDebugError,
    onPrefillDebugError,
    onDismissDebugError,
    onTriggerDebugDoctor,
    onDebugErrorDetected,
  }: {
    workspace: Workspace | null;
    session: Session | null;
    workspaceFiles?: WorkspaceFileEntry[];
    messages: Message[];
    isStreaming: boolean;
    streamingText: string;
    streamingThoughtText?: string;
    streamingThinkingStartedAt?: number;
    streamingThinkingActive?: boolean;
    streamingThinkingActiveStart?: number;
    streamingThinkingDurationMs?: number;
    streamingRetryNotice?: string;
    messageThoughts?: Record<string, { text: string; durationMs?: number }>;
    messageMilestones?: Record<string, TurnMilestoneStep[]>;
    streamingToolCalls?: ToolExecutionStep[];
    streamingPlanSteps?: TurnMilestoneStep[];
    streamingSteeringHints?: string[];
    streamingStartedAt?: number;
    toolPermission: ToolPermissionPayload | null;
    pendingPermissionCount?: number;
    contextUsage?: ContextUsageStats | null;
    dynamicCommands?: DynamicAcpCommand[];
    queuedPrompts?: QueuedPromptItem[];
    showSidebar?: boolean;
    onToggleSidebar?: () => void;
    showTerminalDrawer?: boolean;
    showSolutionExplorer?: boolean;
    approvalMode?: ApprovalMode;
    activeEngine?: CliEngine;
    onSendPrompt: (prompt: string, attachments?: AttachmentItem[]) => void;
    onCancelPrompt: () => void;
    onSteerPrompt?: (hint: string) => void;
    onQueuePrompt?: (prompt: string, attachments?: AttachmentItem[]) => void;
    onRemoveQueuedPrompt?: (id: string) => void;
    onToolResponse: (requestId: number | string, optionId?: string, allowed?: boolean, answer?: string) => void;
    onExport: (format: string) => void;
    onOpenMcpModal?: () => void;
    onSwitchEngine?: (engine: CliEngine) => void | Promise<void>;
    onOpenRewindModal?: (targetId?: string) => void;
    onOpenTemplatesModal?: () => void;
    onForkSession?: (messageId: string) => void;
    onOpenConversationRef?: (conversationId: string) => boolean | void | Promise<boolean | void>;
    sessionResetNotice?: string | null;
    onDismissSessionResetNotice?: () => void;
    errorNotice?: AcpErrorNotice | null;
    onDismissErrorNotice?: () => void;
    onSelectAnotherModel?: () => void;
    hasAlternateModelFamily?: boolean;
    onOpenUsage?: () => void;
    activeDebugError?: ParsedDebugError | null;
    activeFileSnippet?: FileSnippetResult | null;
    onDiagnoseDebugError?: (prompt: string) => void;
    onPrefillDebugError?: (prompt: string) => void;
    onDismissDebugError?: () => void;
    onTriggerDebugDoctor?: () => void;
    onDebugErrorDetected?: (error: ParsedDebugError) => void;
  } = $props();

  let composerRef: ReturnType<typeof ChatPromptComposer> | null = $state(null);
  let chatViewport: HTMLDivElement | null = $state(null);
  let showExportMenu = $state(false);
  let isUserScrolledUp = $state(false);
  let copiedMessageId = $state<string | null>(null);
  let expandedThinkingMap = $state<Record<string, boolean>>({});
  let currentPromptJumpIdx = $state(-1);
  let nowTickMs = $state(Date.now());

  $effect(() => {
    if (!isStreaming || !streamingThinkingActive) return;
    nowTickMs = Date.now();
    const id = setInterval(() => {
      nowTickMs = Date.now();
    }, 1000);
    return () => clearInterval(id);
  });

  let liveThinkingElapsedMs = $derived.by(() => {
    const accumulated = streamingThinkingDurationMs ?? 0;
    if (streamingThinkingActive && streamingThinkingActiveStart !== undefined) {
      return accumulated + Math.max(0, nowTickMs - streamingThinkingActiveStart);
    }
    if (accumulated > 0) return accumulated;
    if (streamingThinkingStartedAt && streamingThinkingActive) {
      return Math.max(0, nowTickMs - streamingThinkingStartedAt);
    }
    return 0;
  });

  const INITIAL_VISIBLE_MESSAGES = 60;
  let visibleMessageCount = $state(INITIAL_VISIBLE_MESSAGES);
  let msgWindowOffset = $derived(Math.max(0, messages.length - visibleMessageCount));
  let hiddenMessageCount = $derived(msgWindowOffset);
  let visibleMessages = $derived(
    msgWindowOffset > 0 ? messages.slice(msgWindowOffset) : messages
  );

  let currentSessionId = $derived(session?.id || "");

  let sessionChanges = $state<SessionFileChange[]>([]);
  let isChangesModalOpen = $state(false);
  let hasFullDiffs = false;
  let hasOpenedTerminal = $state(false);

  $effect(() => {
    if (showTerminalDrawer) {
      hasOpenedTerminal = true;
    }
  });

  let lastAssistantMessageId = $derived.by(() => {
    for (let i = messages.length - 1; i >= 0; i--) {
      if (messages[i].role === "assistant") {
        return messages[i].id;
      }
    }
    return null;
  });

  let totalAdditions = $derived(sessionChanges.reduce((acc, c) => acc + c.additions, 0));
  let totalDeletions = $derived(sessionChanges.reduce((acc, c) => acc + c.deletions, 0));

  let totalSessionTokens = $derived(
    estimateSessionFallbackTokens(messages)
  );

  let displayedUsedTokens = $derived(
    contextUsage && contextUsage.usedTokens > 0 ? contextUsage.usedTokens : totalSessionTokens
  );
  let displayedContextWindow = $derived(
    contextUsage && contextUsage.contextWindow > 0 ? contextUsage.contextWindow : 1_000_000
  );

  let contextUsageRatio = $derived(
    Math.min(1, displayedContextWindow > 0 ? displayedUsedTokens / displayedContextWindow : 0)
  );
  let isNearContextCeiling = $derived(contextUsageRatio >= 0.75);

  async function loadSessionChanges(includeDiffs = isChangesModalOpen) {
    if (!workspace?.track_file_changes || !currentSessionId || !workspace?.path) {
      sessionChanges = [];
      hasFullDiffs = false;
      return;
    }
    try {
      const res = await invoke<SessionFileChange[]>("get_session_file_changes", {
        sessionId: currentSessionId,
        workspacePath: workspace.path,
        includeDiffs,
      });
      hasFullDiffs = includeDiffs;
      sessionChanges = res || [];
    } catch (e) {
      console.warn("Failed to load session file changes", e);
    }
  }

  $effect(() => {
    const _len = messages.length;
    const _streaming = isStreaming;
    if (workspace?.track_file_changes && currentSessionId && workspace?.path) {
      loadSessionChanges(isChangesModalOpen);
    } else {
      sessionChanges = [];
      hasFullDiffs = false;
    }
  });

  $effect(() => {
    if (
      isChangesModalOpen &&
      !hasFullDiffs &&
      workspace?.track_file_changes &&
      currentSessionId &&
      workspace?.path
    ) {
      loadSessionChanges(true);
    }
  });

  let unlistenFileUpdates: UnlistenFn | null = null;
  function handleDocClick(e: MouseEvent) {
    handleChatClick(e);
  }

  function jumpUserPrompt(direction: -1 | 1) {
    if (!chatViewport) return;
    const nodes = Array.from(chatViewport.querySelectorAll<HTMLElement>("[data-user-turn-idx]"));
    if (nodes.length === 0) return;
    if (currentPromptJumpIdx < 0 || currentPromptJumpIdx >= nodes.length) {
      currentPromptJumpIdx = direction === -1 ? nodes.length - 1 : 0;
    } else {
      currentPromptJumpIdx = Math.max(0, Math.min(nodes.length - 1, currentPromptJumpIdx + direction));
    }
    nodes[currentPromptJumpIdx]?.scrollIntoView({ behavior: "smooth", block: "center" });
  }

  function handleQuoteSelectionOrText(rawText: string) {
    const selected = typeof window !== "undefined" ? window.getSelection()?.toString().trim() : "";
    const snippet = selected || rawText.trim().slice(0, 1200);
    if (!snippet) return;
    const oneLine = snippet.replace(/\s+/g, " ").trim();
    const label = oneLine.length > 34 ? `quote: "${oneLine.slice(0, 31)}..."` : `quote: "${oneLine}"`;
    if (composerRef?.attachContextChip) {
      composerRef.attachContextChip({
        name: label,
        path: `quote-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
        kind: "quote",
        subtitle: snippet.slice(0, 180),
        contextContent: snippet,
      });
    } else {
      const quoted = snippet
        .split("\n")
        .map((l) => `> ${l}`)
        .join("\n") + "\n\n";
      window.dispatchEvent(new CustomEvent("gemini-prefill-prompt", { detail: quoted }));
    }
  }

  onMount(async () => {
    document.addEventListener("click", handleDocClick);
    try {
      unlistenFileUpdates = await listen<{ session_id: string }>("session-files-updated", (event: { payload: { session_id: string } }) => {
        if (workspace?.track_file_changes && (!event.payload?.session_id || event.payload.session_id === currentSessionId)) {
          loadSessionChanges();
        }
      });
    } catch (e) {
      console.warn("Failed to setup session-files-updated listener", e);
    }
  });

  onDestroy(() => {
    document.removeEventListener("click", handleDocClick);
    if (unlistenFileUpdates) {
      unlistenFileUpdates();
    }
    if (streamRafId !== null && typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(streamRafId);
      streamRafId = null;
    }
  });

  async function handleRevertFile(filePath: string) {
    if (!currentSessionId || !workspace?.path) return;
    try {
      await invoke("revert_session_file", {
        sessionId: currentSessionId,
        workspacePath: workspace.path,
        filePath,
      });
      await loadSessionChanges();
    } catch (e) {
      console.error("Failed to revert file", e);
    }
  }

  async function handleRevertAll() {
    if (!currentSessionId || !workspace?.path) return;
    try {
      await invoke("revert_all_session_files", {
        sessionId: currentSessionId,
        workspacePath: workspace.path,
      });
      await loadSessionChanges();
    } catch (e) {
      console.error("Failed to revert all files", e);
    }
  }

  // Reset message windowing when active session changes
  let prevSessionId = $state("");
  $effect(() => {
    const sid = currentSessionId;
    if (sid !== prevSessionId) {
      prevSessionId = sid;
      visibleMessageCount = INITIAL_VISIBLE_MESSAGES;
    }
  });

  let lastEscTime = 0;
  function handleEscEsc(e: KeyboardEvent) {
    const targetEl = e.target as HTMLElement | null;
    const hasBlockingOverlay =
      isChangesModalOpen ||
      showExportMenu ||
      showTerminalDrawer ||
      Boolean(targetEl?.closest?.('[role="dialog"], [role="menu"]')) ||
      (typeof document !== "undefined" && Boolean(document.querySelector('[role="dialog"], [role="menu"]')));

    const check = evaluateEscEscRewind({
      key: e.key,
      isStreaming,
      defaultPrevented: e.defaultPrevented,
      repeat: e.repeat,
      activeModal: modalManager.active,
      dialogOpen: dialogManager.isOpen,
      hasBlockingOverlay,
      nowMs: Date.now(),
      lastEscTimeMs: lastEscTime,
    });
    lastEscTime = check.nextLastEscTimeMs;
    if (check.shouldOpenRewind) {
      modalManager.open("rewind");
    }
  }

  $effect(() => {
    if (
      modalManager.active !== null ||
      dialogManager.isOpen ||
      isChangesModalOpen ||
      showExportMenu ||
      showTerminalDrawer
    ) {
      lastEscTime = 0;
    }
  });

  $effect(() => {
    window.addEventListener("keydown", handleEscEsc);
    return () => {
      window.removeEventListener("keydown", handleEscEsc);
    };
  });

  let effectiveApprovalMode = $derived(
    workspace?.approval_mode || approvalMode || "default"
  );
  let currentModeConfig = $derived(getModeConfig(effectiveApprovalMode));
  let ModeIcon = $derived(currentModeConfig.icon);

  export function getPromptText(): string {
    return composerRef?.getPrompt?.() || "";
  }

  export function insertFileMention(relPath: string) {
    composerRef?.insertFileMention(relPath);
  }

  export function attachItem(path: string, isDir: boolean, name?: string) {
    composerRef?.attachItem(path, isDir, name);
  }

  export function attachMultiple(items: { path: string; isDir: boolean; name?: string }[]) {
    composerRef?.attachMultiple(items);
  }

  function handleScroll() {
    if (!chatViewport) return;
    const { scrollTop, scrollHeight, clientHeight } = chatViewport;
    const distanceFromBottom = scrollHeight - scrollTop - clientHeight;
    isUserScrolledUp = distanceFromBottom > 80;
  }

  function scrollToBottom(smooth: boolean = false) {
    if (!chatViewport) return;
    isUserScrolledUp = false;
    if (smooth) {
      chatViewport.scrollTo({ top: chatViewport.scrollHeight, behavior: "smooth" });
    } else {
      chatViewport.scrollTop = chatViewport.scrollHeight;
    }
  }

  let renderedStreamingText = $state("");
  let streamRafId: number | null = null;
  let lastStreamRenderAt = 0;

  $effect(() => {
    const raw = streamingText;
    const active = isStreaming;
    if (!active || !raw) {
      if (streamRafId !== null && typeof cancelAnimationFrame === "function") {
        cancelAnimationFrame(streamRafId);
        streamRafId = null;
      }
      renderedStreamingText = raw;
      lastStreamRenderAt = typeof performance !== "undefined" ? performance.now() : 0;
      return;
    }

    if (typeof requestAnimationFrame !== "function") {
      renderedStreamingText = raw;
      return;
    }

    if (streamRafId === null) {
      const flush = () => {
        const now = typeof performance !== "undefined" ? performance.now() : 0;
        if (now - lastStreamRenderAt < 32 && isStreaming) {
          streamRafId = requestAnimationFrame(flush);
          return;
        }
        streamRafId = null;
        lastStreamRenderAt = now;
        renderedStreamingText = streamingText;
      };
      streamRafId = requestAnimationFrame(flush);
    }
  });

  $effect(() => {
    // React to painted tokens, messages, or streaming state changes
    const _txt = renderedStreamingText;
    const _count = messages.length;
    const _stream = isStreaming;

    if (!isUserScrolledUp && chatViewport) {
      tick().then(() => {
        if (!isUserScrolledUp && chatViewport) {
          chatViewport.scrollTop = chatViewport.scrollHeight;
        }
      });
    }
  });

  function formatTime(isoStr?: string): string {
    if (!isoStr) return "";
    try {
      const d = new Date(isoStr);
      return d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
    } catch {
      return "";
    }
  }

  function getTurnDurationMs(msgIndex: number, currentMsg: Message): number | undefined {
    if (currentMsg.role !== "assistant" || !currentMsg.created_at) return undefined;
    for (let j = msgIndex - 1; j >= 0; j--) {
      const prev = messages[j];
      if (prev.role === "user" && prev.created_at) {
        const start = new Date(prev.created_at).getTime();
        const end = new Date(currentMsg.created_at).getTime();
        if (!isNaN(start) && !isNaN(end) && end >= start) {
          return end - start;
        }
        break;
      }
    }
    return undefined;
  }

  async function handleCopyMessage(id: string, content: string) {
    try {
      await navigator.clipboard.writeText(content);
      copiedMessageId = id;
      setTimeout(() => {
        if (copiedMessageId === id) {
          copiedMessageId = null;
        }
      }, 2000);
    } catch (e) {
      console.error("Failed to copy message:", e);
    }
  }

  function handleEditPrompt(promptText: string) {
    composerRef?.setPrompt(promptText);
  }

  async function handleOpenResource(rawTarget: string) {
    if (!rawTarget) return;
    let target = rawTarget.trim();
    // Strip leading 📄 or trailing ↗ in case textContent was used as fallback
    target = target.replace(/^📄\s*/, "").replace(/\s*↗$/, "").trim();
    if (!target) return;

    // 1. Web links: http://, https://, mailto:
    const targetLower = target.toLowerCase();
    if (targetLower.startsWith("http://") || targetLower.startsWith("https://") || targetLower.startsWith("mailto:")) {
      try {
        await openUrl(target);
      } catch {
        // Fallback to backend open_workspace_file
        try {
          await invoke("open_workspace_file", { path: target, workspacePath: workspace?.path });
        } catch (err) {
          console.error("Failed to open URL:", err);
        }
      }
      return;
    }

    // 1b. Antigravity conversation links: conversation://<id>
    if (targetLower.startsWith("conversation://") || targetLower.startsWith("conversation:")) {
      const convId = extractConversationId(target);
      try {
        const handled = await onOpenConversationRef?.(convId);
        if (handled === true) return;
      } catch (err) {
        console.warn("Failed to navigate to referenced conversation:", err);
      }

      if (convId) {
        try {
          await navigator.clipboard.writeText(convId);
        } catch {}
      }

      await dialogManager.alert(
        convId
          ? `Antigravity conversation ID: ${convId}\n(Copied to clipboard)\n\nTo resume this trajectory in CLI:\nagy --conversation ${convId}`
          : `Conversation reference: ${target}`,
        "Conversation Reference"
      );
      return;
    }

    // 2. Local file / file:/// URI / relative path / Antigravity brain artifact
    try {
      await invoke("open_workspace_file", {
        path: target,
        workspacePath: workspace?.path,
      });
    } catch (err: any) {
      console.warn("Cannot open file directly:", err);
      const errMsg = err instanceof Error ? err.message : String(err);

      // If the file does not exist on disk, offer to create and open it
      if (errMsg.toLowerCase().includes("does not exist") || errMsg.toLowerCase().includes("not found")) {
        const shouldCreate = await dialogManager.confirm(
          `The referenced file was not found in your workspace or on disk:\n\n${target}\n\nWould you like to create this file and open it in your editor?`,
          {
            title: "File Not Found",
            confirmText: "Create & Open",
          }
        );
        if (shouldCreate) {
          try {
            await invoke("open_workspace_file", {
              path: target,
              workspacePath: workspace?.path,
              createIfMissing: true,
            });
          } catch (createErr: any) {
            const cMsg = createErr instanceof Error ? createErr.message : String(createErr);
            await dialogManager.alert(
              `Failed to create or open file:\n\n${cMsg}`,
              "Error"
            );
          }
        }
        return;
      }

      await dialogManager.alert(
        `Unable to open file:\n\n${target}\n\n${errMsg}`,
        "Cannot Open File"
      );
    }
  }

  function handleChatClick(e: MouseEvent) {
    const copyTarget = (e.target as HTMLElement)?.closest(".copy-code-btn");
    if (copyTarget) {
      e.preventDefault();
      const rawCode = copyTarget.getAttribute("data-code");
      if (rawCode) {
        try {
          const code = decodeURIComponent(rawCode);
          navigator.clipboard.writeText(code).then(() => {
            const orig = copyTarget.textContent;
            copyTarget.textContent = "Copied!";
            setTimeout(() => {
              copyTarget.textContent = orig || "Copy";
            }, 1500);
          }).catch((err) => {
            console.warn("Failed to copy code block:", err);
          });
        } catch (err) {
          console.warn("Failed to decode code block:", err);
        }
      }
      return;
    }

    // Intercept markdown link clicks (web URLs, file://, relative files)
    const linkTarget = (e.target as HTMLElement)?.closest("a");
    if (linkTarget) {
      const rawTarget = linkTarget.getAttribute("data-path")
        || linkTarget.getAttribute("href")
        || linkTarget.textContent?.trim();
      if (rawTarget) {
        e.preventDefault();
        e.stopPropagation();
        handleOpenResource(rawTarget);
      }
    }
  }

  function handleRegenerate() {
    if (isStreaming) return;
    const lastUserMsg = [...messages].reverse().find((m) => m.role === "user");
    if (lastUserMsg) {
      isUserScrolledUp = false;
      tick().then(() => scrollToBottom(true));
      onSendPrompt(lastUserMsg.content);
    }
  }
  let isDraggingFiles = $state(false);
  let dragCounter = 0;

  function handleDragEnter(e: DragEvent) {
    e.preventDefault();
    dragCounter++;
    if (e.dataTransfer?.types?.includes("Files")) {
      isDraggingFiles = true;
    }
  }

  function handleDragOver(e: DragEvent) {
    e.preventDefault();
    if (e.dataTransfer) {
      e.dataTransfer.dropEffect = "copy";
    }
  }

  function handleDragLeave(e: DragEvent) {
    e.preventDefault();
    dragCounter--;
    if (dragCounter <= 0) {
      dragCounter = 0;
      isDraggingFiles = false;
    }
  }

  async function handleDrop(e: DragEvent) {
    e.preventDefault();
    dragCounter = 0;
    isDraggingFiles = false;
    if (e.dataTransfer?.files && e.dataTransfer.files.length > 0) {
      await composerRef?.handleDroppedFiles(e.dataTransfer.files);
    }
  }
</script>

<div
  class="flex-1 h-screen flex flex-col bg-app text-primary-theme overflow-hidden relative"
  ondragenter={handleDragEnter}
  ondragover={handleDragOver}
  ondragleave={handleDragLeave}
  ondrop={handleDrop}
  role="region"
  aria-label="Chat and context drop zone"
>
  <!-- Drag-and-drop file attachment overlay -->
  {#if isDraggingFiles}
    <div class="absolute inset-0 z-50 bg-app/80 backdrop-blur-sm flex flex-col items-center justify-center p-8 pointer-events-none transition-all duration-200">
      <div class="w-full max-w-lg p-10 rounded-2xl border-2 border-dashed border-accent-theme/80 bg-surface/95 shadow-2xl flex flex-col items-center justify-center text-center gap-3">
        <div class="w-14 h-14 rounded-2xl bg-accent-subtle flex items-center justify-center text-accent-theme animate-bounce">
          <Upload size={28} />
        </div>
        <h3 class="text-base font-semibold text-primary-theme">Drop files to attach to conversation</h3>
        <p class="text-xs text-secondary-theme max-w-sm">
          Drag and drop code files, documents, or screenshots to attach them as context.
        </p>
      </div>
    </div>
  {/if}
  <!-- Top Bar -->
  <header class="h-14 px-6 border-b border-subtle flex items-center justify-between gap-3 bg-surface/70 backdrop-blur-xs relative z-30">
    <div class="flex items-center gap-3 min-w-0">
      {#if onToggleSidebar}
        <Tooltip
          text={showSidebar ? "Collapse Sidebar" : "Expand Sidebar"}
          shortcut="Ctrl+B"
          position="bottom"
        >
          <button
            type="button"
            onclick={onToggleSidebar}
            class="p-1.5 rounded-lg text-secondary-theme hover:text-primary-theme hover:bg-surface transition-colors cursor-pointer border border-theme-default flex items-center justify-center shrink-0 {showSidebar ? '' : 'bg-surface-elevated text-accent-theme'}"
            aria-label="Toggle navigation sidebar"
          >
            {#if showSidebar}
              <PanelLeftClose size={15} />
            {:else}
              <PanelLeftOpen size={15} class="text-accent-theme" />
            {/if}
          </button>
        </Tooltip>
      {/if}
      <h2 class="font-medium text-sm text-primary-theme truncate">
        {session?.title || "Select or start a new session"}
      </h2>
      <EngineSwitcher variant="compact-pill" onSwitch={onSwitchEngine} />
      {#if workspace}
        <span class="text-[11px] px-2 py-0.5 rounded-full bg-surface-elevated text-accent-theme font-mono border border-subtle shrink-0 hidden sm:inline-block">
          {workspace.name} &bull; {getEffectiveModel(workspace.model, activeEngine)}
        </span>
      {/if}
    </div>

    <div class="flex items-center gap-2 shrink-0">
      <!-- Execution Approval Mode Status Badge (Static indicator, configured in Workspace Settings) -->
      <Tooltip
        text={`Policy Approval Mode: ${currentModeConfig.label}`}
        subtext={`${currentModeConfig.description} (Change in Workspace Settings)`}
        position="bottom"
      >
        <div
          class="flex items-center gap-1.5 px-2.5 py-1.5 text-xs rounded-lg border font-semibold shadow-xs select-none cursor-default {currentModeConfig.badgeClass}"
        >
          <ModeIcon size={13} class={currentModeConfig.iconClass} />
          <span>{currentModeConfig.shortLabel}</span>
        </div>
      </Tooltip>

      <!-- Session File Changes Badge (Works in non-git Windows folders when enabled in Workspace Settings) -->
      {#if workspace?.track_file_changes && sessionChanges.length > 0}
        <Tooltip
          text="Inspect Session File Changes"
          subtext={`${sessionChanges.length} file(s) modified in this session (+${totalAdditions} -${totalDeletions})`}
          position="bottom"
        >
          <button
            type="button"
            onclick={() => (isChangesModalOpen = true)}
            class="flex items-center gap-1.5 px-2.5 py-1.5 text-xs rounded-lg border font-medium shadow-xs transition-colors cursor-pointer bg-amber-500/10 border-amber-500/30 text-amber-300 hover:bg-amber-500/20"
          >
            <FileDiff size={13} class="text-amber-400" />
            <span>Changes</span>
            <span class="px-1.5 py-0.2 rounded-full text-[10px] bg-amber-500/20 text-amber-200 font-semibold font-mono">
              {sessionChanges.length}
            </span>
            {#if totalAdditions > 0 || totalDeletions > 0}
              <span class="text-[10px] font-mono opacity-80 hidden md:inline">
                <span class="text-emerald-400">+{totalAdditions}</span>
                <span class="text-rose-400">-{totalDeletions}</span>
              </span>
            {/if}
          </button>
        </Tooltip>
      {/if}

      <!-- Prompt Turn Jump Controls -->
      {#if messages.some((m) => m.role === "user")}
        <div class="hidden md:flex items-center rounded-lg border border-subtle bg-surface overflow-hidden text-xs">
          <Tooltip text="Jump to Previous User Prompt" position="bottom">
            <button
              type="button"
              onclick={() => jumpUserPrompt(-1)}
              class="p-1.5 text-secondary-theme hover:text-primary-theme hover:bg-surface-hover transition-colors cursor-pointer"
              aria-label="Previous user prompt"
            >
              <ArrowUp size={13} />
            </button>
          </Tooltip>
          <div class="w-px h-4 bg-subtle"></div>
          <Tooltip text="Jump to Next User Prompt" position="bottom">
            <button
              type="button"
              onclick={() => jumpUserPrompt(1)}
              class="p-1.5 text-secondary-theme hover:text-primary-theme hover:bg-surface-hover transition-colors cursor-pointer"
              aria-label="Next user prompt"
            >
              <ArrowDown size={13} />
            </button>
          </Tooltip>
        </div>
      {/if}

      <!-- Context Window / Token Meter Gauge (Live ACP Telemetry + Fallback Estimate) -->
      {#if displayedUsedTokens > 0}
        <Tooltip
          text={`Context Usage: ${displayedUsedTokens.toLocaleString()} / ${displayedContextWindow.toLocaleString()} tokens (${(contextUsageRatio * 100).toFixed(1)}%)`}
          subtext={isNearContextCeiling
            ? "⚠️ Approaching context window ceiling. Consider running /compact or Export > Compress Context."
            : contextUsage && contextUsage.usedTokens > 0
              ? contextUsage.lastTurnUsage && contextUsage.lastTurnUsage.totalTokens > 0
                ? `Live context window reported by active ACP runtime. Last turn total across steps: ${contextUsage.lastTurnUsage.totalTokens.toLocaleString()} tokens.`
                : "Live context window reported by active ACP runtime."
              : "Estimated tokens across persisted conversation messages."}
          position="bottom"
        >
          <div
            class="flex items-center gap-1.5 px-2.5 py-1.5 text-xs rounded-lg border font-mono font-medium shadow-xs select-none transition-colors {isNearContextCeiling ? 'bg-amber-500/15 border-amber-500/40 text-amber-300' : 'bg-surface hover:bg-surface-hover border-subtle text-secondary-theme'}"
          >
            <span class="inline-block w-2 h-2 rounded-full {isNearContextCeiling ? 'bg-amber-400 animate-pulse' : 'bg-accent-theme/70'}"></span>
            <span class="text-[11px] {isNearContextCeiling ? 'text-amber-300 font-bold' : 'text-primary-theme'}">
              {formatTokenCount(displayedUsedTokens)}
            </span>
            <span class="text-[10px] text-muted-theme">/ {formatTokenCount(displayedContextWindow)}</span>
          </div>
        </Tooltip>
      {/if}

      <!-- Export Menu -->
      <div class="relative">
        <Tooltip
          text="Export Conversation & Actions"
          subtext="Save this conversation thread or compress context"
          position="bottom"
        >
          <button
            onclick={() => (showExportMenu = !showExportMenu)}
            class="flex items-center gap-1.5 px-2.5 py-1.5 text-xs text-secondary-theme hover:text-primary-theme rounded-lg bg-surface hover:bg-surface-hover transition-colors border border-theme-default cursor-pointer"
          >
            <Download size={14} />
            <span>Export</span>
          </button>
        </Tooltip>

      {#if showExportMenu}
        <!-- Backdrop to close export dropdown on click outside -->
        <div
          class="fixed inset-0 z-30"
          onclick={() => (showExportMenu = false)}
          role="presentation"
        ></div>
        <div class="absolute right-0 mt-1.5 w-48 bg-surface-elevated border border-subtle rounded-lg shadow-xl py-1 z-40 text-xs">
          <button
            onclick={() => {
              showExportMenu = false;
              onExport("md");
            }}
            class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-secondary-theme hover:text-primary-theme flex items-center gap-2 cursor-pointer"
          >
            <FileText size={14} class="text-accent-theme" />
            <span>Markdown (.md)</span>
          </button>
          <button
            onclick={() => {
              showExportMenu = false;
              onExport("txt");
            }}
            class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-secondary-theme hover:text-primary-theme flex items-center gap-2 cursor-pointer"
          >
            <FileText size={14} class="text-muted-theme" />
            <span>Plaintext (.txt)</span>
          </button>
          <button
            onclick={() => {
              showExportMenu = false;
              onExport("json");
            }}
            class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-secondary-theme hover:text-primary-theme flex items-center gap-2 cursor-pointer"
          >
            <FileText size={14} class="text-emerald-400" />
            <span>Raw JSON</span>
          </button>

          {#if messages.length >= 2}
            <div class="border-t border-subtle my-1"></div>
            <button
              onclick={() => {
                showExportMenu = false;
                onSendPrompt("/compress");
              }}
              disabled={isStreaming}
              class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-secondary-theme hover:text-accent-theme flex items-center justify-between cursor-pointer disabled:opacity-50"
            >
              <div class="flex items-center gap-2">
                <Minimize2 size={14} class="text-accent-theme" />
                <span>Compress Context</span>
              </div>
              <span class="text-[10px] text-muted-theme font-mono">/compress</span>
            </button>
          {/if}
        </div>
      {/if}
      </div>
    </div>
  </header>

  <!-- Messages Viewport -->
  <div bind:this={chatViewport} onscroll={handleScroll} class="flex-1 overflow-y-auto p-4 sm:p-6 relative z-0">
    {#if messages.length === 0 && !isStreaming}
      <div class="h-full flex flex-col items-center justify-center text-center max-w-xl lg:max-w-2xl xl:max-w-3xl mx-auto py-16 text-muted-theme">
        <div class="w-12 h-12 rounded-2xl bg-accent-subtle border border-accent-subtle flex items-center justify-center text-accent-theme mb-4 shadow-inner">
          <Sparkles size={24} />
        </div>
        <h3 class="text-base font-semibold text-primary-theme mb-1">What would you like to build?</h3>
        <p class="text-xs text-secondary-theme leading-relaxed mb-6">
          Start a conversation in the <span class="text-accent-theme font-medium">{workspace?.name || "active"}</span> workspace. {engineStore.getDescriptor(activeEngine).displayName} will automatically use this directory's files and context.
        </p>

        <!-- Quick Starter Action Cards -->
        <div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 w-full text-left">
          <button
            type="button"
            onclick={() => onSendPrompt("Explain the architecture, folder structure, and tech stack of this workspace")}
            class="p-3 rounded-xl bg-surface hover:bg-surface-hover border border-subtle hover:border-accent-theme/40 transition-all text-xs text-primary-theme group cursor-pointer shadow-xs"
          >
            <div class="font-semibold text-accent-theme mb-1 flex items-center gap-1.5">
              <span>🔍 Architecture</span>
            </div>
            <div class="text-[11px] text-muted-theme group-hover:text-secondary-theme leading-snug">
              Explain workspace structure & stack
            </div>
          </button>

          <button
            type="button"
            onclick={() => onSendPrompt("Inspect git status, summarize uncommitted changes, and identify what needs attention")}
            class="p-3 rounded-xl bg-surface hover:bg-surface-hover border border-subtle hover:border-amber-400/40 transition-all text-xs text-primary-theme group cursor-pointer shadow-xs"
          >
            <div class="font-semibold text-amber-400 mb-1 flex items-center gap-1.5">
              <span>⚡ Git Changes</span>
            </div>
            <div class="text-[11px] text-muted-theme group-hover:text-secondary-theme leading-snug">
              Inspect git status & uncommitted diffs
            </div>
          </button>

          <button
            type="button"
            onclick={() => onSendPrompt("Analyze this codebase and outline a concrete implementation plan for my next feature or refactoring task")}
            class="p-3 rounded-xl bg-surface hover:bg-surface-hover border border-subtle hover:border-sky-400/40 transition-all text-xs text-primary-theme group cursor-pointer shadow-xs"
          >
            <div class="font-semibold text-sky-400 mb-1 flex items-center gap-1.5">
              <span>📝 Feature Plan</span>
            </div>
            <div class="text-[11px] text-muted-theme group-hover:text-secondary-theme leading-snug">
              Analyze architecture and outline a step-by-step plan
            </div>
          </button>
        </div>
      </div>
    {:else}
      <div class="w-full max-w-4xl lg:max-w-5xl xl:max-w-6xl 2xl:max-w-7xl mx-auto space-y-6">
        {#if hiddenMessageCount > 0}
          <div class="flex items-center justify-center gap-2 py-1">
            <button
              type="button"
              onclick={() => (visibleMessageCount += 60)}
              class="px-3 py-1 rounded-full bg-surface-elevated hover:bg-surface-hover border border-subtle text-[11px] text-secondary-theme hover:text-primary-theme transition-colors cursor-pointer"
            >
              Show earlier messages ({hiddenMessageCount} hidden)
            </button>
            <button
              type="button"
              onclick={() => (visibleMessageCount = messages.length)}
              class="px-2.5 py-1 rounded-full bg-surface hover:bg-surface-hover border border-subtle text-[11px] text-accent-theme transition-colors cursor-pointer"
            >
              Load all ({messages.length})
            </button>
          </div>
        {/if}

        {#each visibleMessages as msg, i (msg.id)}
          {const absIdx = $derived(msgWindowOffset + i)}
          <div
            data-user-turn-idx={msg.role === "user" ? absIdx : undefined}
            class="flex gap-3.5 {msg.role === 'user' ? 'justify-end' : 'justify-start'}"
          >
            {#if msg.role !== 'user'}
              <div class="w-7 h-7 rounded-lg bg-accent-subtle text-accent-theme border border-accent-subtle flex items-center justify-center shrink-0 mt-1">
                <Sparkles size={14} />
              </div>
            {/if}

            <div class="group {msg.role === 'user' ? 'max-w-xl sm:max-w-2xl lg:max-w-3xl bg-bubble-user border border-bubble-user text-primary-theme rounded-2xl rounded-tr-sm px-4 py-2.5 text-xs shadow-xs' : 'bg-bubble-assistant border border-bubble-assistant rounded-2xl rounded-tl-sm px-5 py-4 text-xs text-primary-theme shadow-xs w-full min-w-0'}">
          {#if msg.role === 'user'}
            <div class="whitespace-pre-wrap leading-relaxed select-text">{msg.content}</div>
            <div class="mt-1.5 flex items-center justify-end gap-1.5 text-[10px] text-muted-theme select-none opacity-0 group-hover:opacity-100 transition-opacity">
              {#if msg.created_at}
                <span class="mr-1">{formatTime(msg.created_at)}</span>
              {/if}
              <Tooltip text="Quote in reply" position="top">
                <button
                  type="button"
                  onclick={() => handleQuoteSelectionOrText(msg.content)}
                  class="p-1 rounded hover:bg-surface-elevated text-secondary-theme hover:text-primary-theme transition-colors cursor-pointer flex items-center gap-1"
                  aria-label="Quote prompt"
                >
                  <Quote size={11} />
                </button>
              </Tooltip>
              <Tooltip text={copiedMessageId === msg.id ? "Copied!" : "Copy prompt"} position="top">
                <button
                  type="button"
                  onclick={() => handleCopyMessage(msg.id, msg.content)}
                  class="p-1 rounded hover:bg-surface-elevated text-secondary-theme hover:text-primary-theme transition-colors cursor-pointer flex items-center gap-1"
                  aria-label="Copy prompt"
                >
                  {#if copiedMessageId === msg.id}
                    <Check size={11} class="text-emerald-400" />
                    <span class="text-emerald-400 font-medium">Copied</span>
                  {:else}
                    <Copy size={11} />
                  {/if}
                </button>
              </Tooltip>
              <Tooltip text="Rewind conversation to this turn (Esc Esc)" position="top">
                <button
                  type="button"
                  onclick={() => onOpenRewindModal ? onOpenRewindModal(msg.id) : modalManager.open("rewind")}
                  class="p-1 rounded hover:bg-surface-elevated text-secondary-theme hover:text-amber-400 transition-colors cursor-pointer flex items-center gap-1"
                  aria-label="Rewind to prompt"
                >
                  <History size={11} />
                </button>
              </Tooltip>
              <Tooltip text="Edit prompt" position="top">
                <button
                  type="button"
                  onclick={() => handleEditPrompt(msg.content)}
                  class="p-1 rounded hover:bg-surface-elevated text-secondary-theme hover:text-primary-theme transition-colors cursor-pointer flex items-center gap-1"
                  aria-label="Edit prompt"
                >
                  <Edit3 size={11} />
                </button>
              </Tooltip>
            </div>
          {:else}
            {const toolSteps = $derived(parseToolSteps(msg))}
            {const msgMilestones = $derived(messageMilestones?.[msg.id] || [])}
            {const cleanContent = $derived(cleanMessageContent(msg.content, toolSteps.length > 0))}
            {const turnDurationMs = $derived(getTurnDurationMs(absIdx, msg))}
            {const msgThought = $derived(messageThoughts?.[msg.id])}

            {#if msgThought && msgThought.text}
              <div class="mb-3 rounded-lg border border-subtle/80 bg-surface/60 overflow-hidden text-xs">
                <button
                  type="button"
                  onclick={() => {
                    expandedThinkingMap = { ...expandedThinkingMap, [msg.id]: !expandedThinkingMap[msg.id] };
                  }}
                  class="w-full px-3 py-1.5 flex items-center gap-2 text-left text-[11px] text-secondary-theme hover:text-primary-theme hover:bg-surface-hover/60 transition-colors cursor-pointer"
                >
                  <ChevronRight size={13} class="transition-transform {expandedThinkingMap[msg.id] ? 'rotate-90' : ''}" />
                  <Brain size={12} class="text-purple-400" />
                  <span class="font-medium">
                    Thought{msgThought.durationMs ? ` for ${formatDuration(msgThought.durationMs)}` : ""}
                  </span>
                </button>
                {#if expandedThinkingMap[msg.id]}
                  <div class="px-3 pb-2.5 pt-1 border-t border-subtle/60 text-[11px] text-muted-theme whitespace-pre-wrap leading-relaxed max-h-60 overflow-y-auto">
                    {msgThought.text}
                  </div>
                {/if}
              </div>
            {/if}

            {#if toolSteps.length > 0 || msgMilestones.length > 0}
              <div class="mb-3">
                <ToolCallGroup
                  steps={toolSteps}
                  milestones={msgMilestones}
                  isStreaming={false}
                  {turnDurationMs}
                  onInspectFile={workspace?.track_file_changes ? () => (isChangesModalOpen = true) : undefined}
                />
              </div>
            {/if}

            {#if cleanContent}
              <div class="markdown-body">
                {@html renderMarkdown(cleanContent)}
              </div>
            {/if}

            <div class="mt-2.5 pt-2 border-t border-subtle/50 flex items-center justify-between text-[11px] text-muted-theme select-none">
              <div class="flex items-center gap-2">
                {#if msg.created_at}
                  <span>{formatTime(msg.created_at)}</span>
                {/if}
                {#if turnDurationMs && turnDurationMs > 0}
                  <span>&bull; {formatDuration(turnDurationMs)}</span>
                {/if}
                {#if msg.token_count > 0}
                  <span>&bull; ~{msg.token_count} tokens</span>
                {/if}
              </div>
              <div class="flex items-center gap-1 opacity-0 group-hover:opacity-100 transition-opacity">
                <Tooltip text="Quote selection or message into composer" position="top">
                  <button
                    type="button"
                    onclick={() => handleQuoteSelectionOrText(cleanContent || msg.content)}
                    class="p-1 rounded hover:bg-surface-hover text-secondary-theme hover:text-primary-theme transition-colors cursor-pointer flex items-center gap-1 text-[11px]"
                    aria-label="Quote response"
                  >
                    <Quote size={13} />
                    <span>Quote</span>
                  </button>
                </Tooltip>
                <Tooltip text="Rewind to this turn (Esc Esc)" position="top">
                  <button
                    type="button"
                    onclick={() => onOpenRewindModal ? onOpenRewindModal(msg.id) : modalManager.open("rewind")}
                    class="p-1 rounded hover:bg-surface-hover text-secondary-theme hover:text-amber-400 transition-colors cursor-pointer flex items-center gap-1 text-[11px]"
                    aria-label="Rewind to this turn"
                  >
                    <History size={13} />
                    <span>Rewind</span>
                  </button>
                </Tooltip>
                {#if onForkSession}
                  <Tooltip text="Fork conversation into new session from this turn" position="top">
                    <button
                      type="button"
                      onclick={() => onForkSession && onForkSession(msg.id)}
                      class="p-1 rounded hover:bg-surface-hover text-secondary-theme hover:text-sky-400 transition-colors cursor-pointer flex items-center gap-1 text-[11px]"
                      aria-label="Fork session from this turn"
                    >
                      <GitFork size={13} />
                      <span>Fork</span>
                    </button>
                  </Tooltip>
                {/if}
                <Tooltip text={copiedMessageId === msg.id ? "Copied!" : "Copy response"} position="top">
                  <button
                    type="button"
                    onclick={() => handleCopyMessage(msg.id, msg.content)}
                    class="p-1 rounded hover:bg-surface-hover text-secondary-theme hover:text-primary-theme transition-colors cursor-pointer flex items-center gap-1 text-[11px]"
                    aria-label="Copy response"
                  >
                    {#if copiedMessageId === msg.id}
                      <Check size={13} class="text-emerald-400" />
                      <span class="text-emerald-400 font-medium">Copied</span>
                    {:else}
                      <Copy size={13} />
                      <span>Copy</span>
                    {/if}
                  </button>
                </Tooltip>

                {#if msg.id === lastAssistantMessageId && !isStreaming}
                  <Tooltip text="Regenerate this response" position="top">
                    <button
                      type="button"
                      onclick={handleRegenerate}
                      class="p-1 rounded hover:bg-surface-hover text-secondary-theme hover:text-primary-theme transition-colors cursor-pointer flex items-center gap-1 text-[11px]"
                      aria-label="Regenerate response"
                    >
                      <RotateCcw size={13} />
                      <span>Retry</span>
                    </button>
                  </Tooltip>
                {/if}
              </div>
            </div>
          {/if}
        </div>

        {#if msg.role === 'user'}
          <div class="w-7 h-7 rounded-lg bg-surface-elevated text-secondary-theme border border-subtle flex items-center justify-center shrink-0 mt-1">
            <User size={14} />
          </div>
        {/if}
      </div>
    {/each}

    <!-- Live Streaming Response -->
    {#if isStreaming}
      <div class="flex gap-3.5 justify-start">
        <div class="w-7 h-7 rounded-lg bg-accent-subtle text-accent-theme border border-accent-subtle flex items-center justify-center shrink-0 mt-1 animate-pulse">
          <Sparkles size={14} />
        </div>
        <div class="w-full min-w-0 bg-bubble-assistant border border-bubble-assistant rounded-2xl rounded-tl-sm px-5 py-4 text-xs text-primary-theme shadow-xs">
          {#if streamingSteeringHints && streamingSteeringHints.length > 0}
            <div class="mb-3 space-y-1.5">
              {#each streamingSteeringHints as hint}
                <div class="flex items-center gap-2 px-3 py-1.5 rounded-lg bg-amber-500/10 border border-amber-500/30 text-amber-300 text-xs">
                  <Compass size={13} class="text-amber-400 shrink-0" />
                  <span class="font-semibold text-amber-400">Steering injected:</span>
                  <span class="truncate">{hint}</span>
                </div>
              {/each}
            </div>
          {/if}

          {#if streamingRetryNotice}
            <div class="mb-3 flex items-center gap-2 px-3 py-2 rounded-lg bg-amber-500/10 border border-amber-500/30 text-amber-300 text-xs">
              <RefreshCw size={13} class="text-amber-400 shrink-0 animate-spin" />
              <span class="font-medium break-words">{streamingRetryNotice}</span>
            </div>
          {/if}

          {#if streamingThoughtText}
            {const liveExpanded = $derived(expandedThinkingMap["__live__"] ?? false)}
            <div class="mb-3 rounded-lg border border-purple-500/30 bg-purple-500/5 overflow-hidden text-xs">
              <button
                type="button"
                onclick={() => {
                  expandedThinkingMap = { ...expandedThinkingMap, __live__: !liveExpanded };
                }}
                class="w-full px-3 py-1.5 flex items-center justify-between gap-2 text-left text-[11px] text-purple-300 hover:bg-purple-500/10 transition-colors cursor-pointer"
              >
                <div class="flex items-center gap-2">
                  <ChevronRight size={13} class="transition-transform {liveExpanded ? 'rotate-90' : ''}" />
                  <Brain size={12} class="text-purple-400 animate-pulse" />
                  <span class="font-medium">
                    {streamingThinkingActive ? "Reasoning / Thinking..." : "Reasoned"}
                  </span>
                </div>
                {#if liveThinkingElapsedMs > 0}
                  <span class="font-mono text-[10px] opacity-80">{formatDuration(liveThinkingElapsedMs)}</span>
                {:else if streamingThinkingStartedAt}
                  <span class="font-mono text-[10px] opacity-80">live</span>
                {/if}
              </button>
              {#if liveExpanded}
                <div class="px-3 pb-2.5 pt-1 border-t border-purple-500/20 text-[11px] text-secondary-theme whitespace-pre-wrap leading-relaxed max-h-60 overflow-y-auto">
                  {streamingThoughtText}
                </div>
              {/if}
            </div>
          {/if}

          {#if (streamingToolCalls && streamingToolCalls.length > 0) || (streamingPlanSteps && streamingPlanSteps.length > 0)}
            <div class="mb-3">
              <ToolCallGroup
                steps={streamingToolCalls}
                milestones={streamingPlanSteps}
                isStreaming={true}
                {streamingStartedAt}
                onInspectFile={workspace?.track_file_changes ? () => (isChangesModalOpen = true) : undefined}
              />
            </div>
          {/if}

          {#if renderedStreamingText}
            <div class="markdown-body">
              {@html renderStreamingMarkdown(renderedStreamingText)}
            </div>
          {:else if (!streamingToolCalls || streamingToolCalls.length === 0) && (!streamingPlanSteps || streamingPlanSteps.length === 0) && !streamingThoughtText}
            <div class="flex items-center gap-2 text-muted-theme italic">
              <span class="inline-block w-2 h-2 rounded-full bg-accent-theme animate-ping"></span>
              Thinking...
            </div>
          {/if}
        </div>
      </div>
    {/if}
    </div>
    {/if}

    <!-- Floating Scroll to Bottom Button -->
    {#if isUserScrolledUp}
      <div class="sticky bottom-2 flex justify-center pointer-events-none z-20">
        <Tooltip text="Scroll to bottom" position="top">
          <button
            type="button"
            onclick={() => scrollToBottom(true)}
            class="pointer-events-auto flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-surface-elevated hover:bg-surface-hover border border-theme-default shadow-lg text-xs text-primary-theme font-medium transition-all hover:scale-105 cursor-pointer animate-fade-in"
            aria-label="Scroll to bottom"
          >
            <ArrowDown size={13} class="text-accent-theme animate-bounce" />
            <span>Latest messages</span>
          </button>
        </Tooltip>
      </div>
    {/if}
  </div>

  <!-- ACP Actionable Error Banner (5h quota, prepaid credits, HTTP 403 appeal, reasoning limits) -->
  {#if errorNotice}
    <div class="px-4 sm:px-6 pt-2">
      <div class="max-w-4xl lg:max-w-5xl xl:max-w-6xl 2xl:max-w-7xl mx-auto px-3.5 py-2.5 rounded-xl bg-rose-500/10 border border-rose-500/30 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5 text-xs text-rose-700 dark:text-rose-200 shadow-2xs">
        <div class="flex items-start gap-2 min-w-0">
          <AlertTriangle size={14} class="shrink-0 text-rose-500 mt-0.5" />
          <div class="min-w-0 space-y-0.5">
            <div class="font-semibold text-primary-theme">{errorNotice.headline}</div>
            {#if errorNotice.details && errorNotice.details !== errorNotice.headline}
              <div class="text-[11px] text-secondary-theme break-words leading-snug">{errorNotice.details}</div>
            {/if}
          </div>
        </div>
        <div class="flex items-center gap-1.5 shrink-0 flex-wrap">
          {#if errorNotice.actionUrl}
            <button
              type="button"
              onclick={() => errorNotice?.actionUrl && openUrl(errorNotice.actionUrl)}
              class="px-2.5 py-1 rounded-md bg-rose-500/20 hover:bg-rose-500/30 text-rose-300 border border-rose-500/30 text-[11px] font-medium flex items-center gap-1 transition-colors cursor-pointer"
            >
              <span>{errorNotice.actionLabel || "Learn more"}</span>
              <ExternalLink size={11} />
            </button>
          {/if}
          {#if errorNotice.canSelectAnotherModel}
            {#if onOpenUsage}
              <button
                type="button"
                onclick={() => onOpenUsage?.()}
                class="px-2.5 py-1 rounded-md bg-surface-elevated hover:bg-surface-hover text-primary-theme border border-subtle text-[11px] font-medium flex items-center gap-1 transition-colors cursor-pointer"
              >
                <Gauge size={11} class="text-accent-theme" />
                <span>Check Usage</span>
              </button>
            {/if}
            {#if onSelectAnotherModel && hasAlternateModelFamily}
              <button
                type="button"
                onclick={() => onSelectAnotherModel?.()}
                class="px-2.5 py-1 rounded-md bg-accent-theme hover:bg-accent-hover text-white text-[11px] font-medium flex items-center gap-1 transition-colors cursor-pointer"
              >
                <SlidersHorizontal size={11} />
                <span>Select another model</span>
              </button>
            {/if}
          {/if}
          <button
            type="button"
            onclick={() => onDismissErrorNotice?.()}
            class="p-1 rounded-md hover:bg-rose-500/20 text-rose-500 transition-colors cursor-pointer"
            aria-label="Dismiss error banner"
          >
            <X size={13} />
          </button>
        </div>
      </div>
    </div>
  {/if}

  <!-- ACP Session Reset / Recovery Banner -->
  {#if sessionResetNotice}
    <div class="px-4 sm:px-6 pt-2">
      <div class="max-w-4xl lg:max-w-5xl xl:max-w-6xl 2xl:max-w-7xl mx-auto px-3.5 py-2 rounded-xl bg-amber-500/10 border border-amber-500/25 flex items-center justify-between gap-3 text-xs text-amber-700 dark:text-amber-300 shadow-2xs">
        <div class="flex items-center gap-2 min-w-0">
          <RotateCcw size={13} class="shrink-0 text-amber-500" />
          <span class="leading-snug">{sessionResetNotice}</span>
        </div>
        <button
          type="button"
          onclick={() => onDismissSessionResetNotice?.()}
          class="p-1 rounded-md hover:bg-amber-500/20 text-amber-600 dark:text-amber-300 transition-colors cursor-pointer shrink-0"
          aria-label="Dismiss session recovery notice"
        >
          <X size={13} />
        </button>
      </div>
    </div>
  {/if}

  <!-- Tool Permission Confirmation Banner (ACP) -->
  {#if toolPermission}
    <div class="px-4 sm:px-6">
      <ToolPermissionCard {toolPermission} pendingCount={pendingPermissionCount} onRespond={onToolResponse} />
    </div>
  {/if}

  <!-- Instant Debug Doctor Diagnostic Banner -->
  {#if activeDebugError}
    <div class="px-4 sm:px-6 pt-2">
      <DebugDoctorBanner
        debugError={activeDebugError}
        fileSnippet={activeFileSnippet}
        workspacePath={workspace?.path ?? null}
        onDiagnose={(prompt) => onDiagnoseDebugError?.(prompt)}
        onPrefill={(prompt) => onPrefillDebugError?.(prompt)}
        onDismiss={() => onDismissDebugError?.()}
      />
    </div>
  {/if}

  <!-- Prompt Input Bar -->
  <ChatPromptComposer
    bind:this={composerRef}
    {workspace}
    {workspaceFiles}
    {isStreaming}
    {approvalMode}
    {activeEngine}
    {dynamicCommands}
    {queuedPrompts}
    {onQueuePrompt}
    {onRemoveQueuedPrompt}
    {onTriggerDebugDoctor}
    {onDebugErrorDetected}
    {onSteerPrompt}
    onOpenDiffModal={() => (isChangesModalOpen = true)}
    onToggleTerminal={() => (showTerminalDrawer = !showTerminalDrawer)}
    onOpenMcpModal={onOpenMcpModal}
    onOpenRewindModal={onOpenRewindModal}
    onOpenTemplatesModal={onOpenTemplatesModal}
    onSendPrompt={(prompt, atts) => {
      isUserScrolledUp = false;
      tick().then(() => scrollToBottom(true));
      onSendPrompt(prompt, atts);
    }}
    onCancelPrompt={() => {
      onCancelPrompt();
    }}
  />

  <!-- Terminal Drawer (lazy-loaded on first open) -->
  {#if hasOpenedTerminal || showTerminalDrawer}
    {#await import("#lib/components/TerminalDrawer.svelte") then { default: TerminalDrawer }}
      <TerminalDrawer bind:isOpen={showTerminalDrawer} {workspace} {activeEngine} />
    {/await}
  {/if}

  <!-- Session Changes & Visual Diff Modal (lazy-loaded on open) -->
  {#if isChangesModalOpen}
    {#await import("#lib/components/SessionChangesModal.svelte") then { default: SessionChangesModal }}
      <SessionChangesModal
        isOpen={isChangesModalOpen}
        changes={sessionChanges}
        workspacePath={workspace?.path}
        onClose={() => (isChangesModalOpen = false)}
        onRevertFile={handleRevertFile}
        onRevertAll={handleRevertAll}
      />
    {/await}
  {/if}
</div>
