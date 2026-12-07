<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { shouldAutoApproveInAutoEdit } from "$lib/utils/permissionDiffs";
  import { parseAcpErrorNotice } from "$lib/utils/acpErrors";
  import type {
    Workspace,
    Session,
    Message,
    PromptTemplate,
    SearchResult,
    ToolPermissionPayload,
    GeminiEnvStatus,
    WorkspaceFileEntry,
    UpdateInfo,
    ApprovalMode,
    SessionStreamState,
    ParsedDebugError,
    FileSnippetResult,
    ToolCallPayload,
    ContinuationResult,
    CliEngine,
    AttachmentItem,
    DynamicAcpCommand,
    ContextUsageStats,
    TurnUsageStats,
    QueuedPromptItem,
    TurnMilestoneStep,
  } from "$lib/types";
  import { mergeContextUsage, mergeTurnUsage } from "$lib/utils/contextUsage";
  import {
    normalizeAcpPlanEntries,
    beginThinkingSegment,
    pauseThinkingSegment,
    finalizeThinkingDurationMs,
  } from "$lib/utils/toolSteps";
  import { parseDebugError } from "$lib/utils/debugParser";
  import { notifyBackgroundTaskComplete, setupNotificationActionListener } from "$lib/utils/notifications";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import ChatView from "$lib/components/ChatView.svelte";
  import SolutionExplorer from "$lib/components/SolutionExplorer.svelte";
  import SearchModal from "$lib/components/SearchModal.svelte";
  import WorkspaceModal from "$lib/components/WorkspaceModal.svelte";
  import TemplatesModal from "$lib/components/TemplatesModal.svelte";
  import ThemeModal from "$lib/components/ThemeModal.svelte";
  import McpModal from "$lib/components/McpModal.svelte";
  import PluginsModal from "$lib/components/PluginsModal.svelte";
  import CliSetupModal from "$lib/components/CliSetupModal.svelte";
  import CliSettingsModal from "$lib/components/CliSettingsModal.svelte";
  import RewindModal from "$lib/components/RewindModal.svelte";
  import CommandPaletteModal from "$lib/components/CommandPaletteModal.svelte";
  import UpdateNotificationBanner from "$lib/components/UpdateNotificationBanner.svelte";
  import { themeManager } from "$lib/theme.svelte";
  import { dialogManager } from "$lib/dialog.svelte";
  import { modalManager } from "$lib/modal.svelte";
  import { engineStore } from "$lib/stores/engineStore.svelte";
  import { getAppVersion, APP_VERSION_FALLBACK } from "$lib/version";

  const LAST_WORKSPACE_KEY = "gemini_desktop_last_workspace_id";
  const ACTIVE_ENGINE_STORAGE_KEY = "gemini_desktop_active_engine";

  // Reactive State (Svelte 5 Runes)
  let appVersion = $state(APP_VERSION_FALLBACK);
  let activeEngine = $state<CliEngine>(
    typeof window !== "undefined"
      ? (localStorage.getItem(ACTIVE_ENGINE_STORAGE_KEY) as CliEngine) || "gemini"
      : "gemini"
  );
  let workspaces = $state<Workspace[]>([]);
  let activeWorkspace = $state<Workspace | null>(null);
  let sessions = $state<Session[]>([]);
  let activeSessionId = $state<string | null>(null);
  let activeSession = $derived<Session | null>(
    sessions.find((s) => s.id === activeSessionId) ?? null
  );
  let messages = $state<Message[]>([]);
  let pendingUserMessages = $state<Record<string, Message>>({});
  let promptTemplates = $state<PromptTemplate[]>([]);
  let workspaceFiles = $state<WorkspaceFileEntry[]>([]);
  let updateInfo = $state<UpdateInfo | null>(null);
  let isCheckingUpdate = $state(false);
  let approvalMode: ApprovalMode = $derived(activeWorkspace?.approval_mode || "default");

  let streamStates = $state<Record<string, SessionStreamState>>({});

  let activeStreamState = $derived.by<SessionStreamState>(() => {
    const sid = activeSessionId;
    if (sid && streamStates[sid]) {
      return streamStates[sid];
    }
    return { streamingText: "", isStreaming: false, toolPermission: null };
  });

  let isStreaming = $derived(activeStreamState.isStreaming);
  let streamingText = $derived(activeStreamState.streamingText);
  let streamingThoughtText = $derived(activeStreamState.thoughtText || "");
  let streamingThinkingStartedAt = $derived(activeStreamState.thinkingStartedAt);
  let streamingThinkingActive = $derived(Boolean(activeStreamState.activeThinkingSegmentStart));
  let streamingThinkingActiveStart = $derived(activeStreamState.activeThinkingSegmentStart);
  let streamingThinkingDurationMs = $derived(activeStreamState.thinkingDurationMs);
  let streamingRetryNotice = $derived(activeStreamState.retryNotice || "");
  let toolPermission = $derived(activeStreamState.toolPermission);
  let pendingPermissionCount = $derived(
    (activeStreamState.toolPermissionQueue?.length || 0) || (activeStreamState.toolPermission ? 1 : 0)
  );
  let streamingToolCalls = $derived(activeStreamState.toolCalls || []);
  let streamingPlanSteps = $derived(activeStreamState.planSteps || []);

  let dynamicCommands = $state<DynamicAcpCommand[]>([]);
  let sessionContextUsage = $state<Record<string, ContextUsageStats>>({});
  let sessionQueuedPrompts = $state<Record<string, QueuedPromptItem[]>>({});
  let messageThoughts = $state<Record<string, { text: string; durationMs?: number }>>({});
  let messageMilestones = $state<Record<string, TurnMilestoneStep[]>>({});

  let activeContextUsage = $derived<ContextUsageStats | null>(
    activeSessionId ? sessionContextUsage[activeSessionId] || null : null
  );
  let activeQueuedPrompts = $derived<QueuedPromptItem[]>(
    activeSessionId ? sessionQueuedPrompts[activeSessionId] || [] : []
  );

  let generatingSessionIds = $derived(
    new Set(
      Object.entries(streamStates)
        .filter(([_, s]) => s.isStreaming)
        .map(([id]) => id)
    )
  );

  let envStatus: GeminiEnvStatus | null = $state(null);

  const SIDEBAR_OPEN_KEY = "gemini_sidebar_open";
  const EXPLORER_OPEN_KEY = "gemini_explorer_open";

  function getInitialSidebarOpen(): boolean {
    if (typeof window === "undefined") return false;
    try {
      const saved = localStorage.getItem(SIDEBAR_OPEN_KEY);
      return saved !== null ? saved === "true" : false;
    } catch {
      return false;
    }
  }

  function getInitialExplorerOpen(): boolean {
    if (typeof window === "undefined") return false;
    try {
      const saved = localStorage.getItem(EXPLORER_OPEN_KEY);
      return saved !== null ? saved === "true" : false;
    } catch {
      return false;
    }
  }

  // Panels & Drawers (default to collapsed; state persisted across app restarts)
  let showTerminalDrawer = $state(false);
  let showSolutionExplorer = $state(getInitialExplorerOpen());
  let showSidebar = $state(getInitialSidebarOpen());

  $effect(() => {
    if (typeof window !== "undefined") {
      try {
        localStorage.setItem(SIDEBAR_OPEN_KEY, String(showSidebar));
      } catch (e) {
        console.warn("Failed to persist sidebar state:", e);
      }
    }
  });

  $effect(() => {
    if (typeof window !== "undefined") {
      try {
        localStorage.setItem(EXPLORER_OPEN_KEY, String(showSolutionExplorer));
      } catch (e) {
        console.warn("Failed to persist explorer state:", e);
      }
    }
  });

  let chatViewRef = $state<ReturnType<typeof ChatView> | null>(null);
  let solutionExplorerRef = $state<ReturnType<typeof SolutionExplorer> | null>(null);

  let unlistenChunk: UnlistenFn | null = null;
  let unlistenLimitReached: UnlistenFn | null = null;
  let unlistenTool: UnlistenFn | null = null;
  let unlistenToolCall: UnlistenFn | null = null;
  let unlistenError: UnlistenFn | null = null;
  let unlistenModeUpdate: UnlistenFn | null = null;
  let unlistenStderr: UnlistenFn | null = null;
  let unlistenDebugDoctor: UnlistenFn | null = null;
  let unlistenSteer: UnlistenFn | null = null;
  let unlistenRewind: UnlistenFn | null = null;
  let unlistenAvailableCommands: UnlistenFn | null = null;
  let unlistenThought: UnlistenFn | null = null;
  let unlistenUsage: UnlistenFn | null = null;
  let unlistenTurnUsage: UnlistenFn | null = null;
  let unlistenSessionInfo: UnlistenFn | null = null;
  let unlistenPlanUpdate: UnlistenFn | null = null;
  let unlistenSessionReset: UnlistenFn | null = null;
  let unlistenRetryNotice: UnlistenFn | null = null;
  let sessionResetNotices = $state<Record<string, string>>({});
  let sessionErrorNotices = $state<Record<string, import("$lib/types").AcpErrorNotice>>({});

  // Instant Debug Doctor State
  let activeDebugError = $state<ParsedDebugError | null>(null);
  let activeFileSnippet = $state<FileSnippetResult | null>(null);
  let dismissedErrorSignature = $state<string | null>(null);
  let rewindTargetMessageId = $state<string | null>(null);

  async function refreshActiveEngine() {
    try {
      await engineStore.refresh();
      activeEngine = engineStore.activeEngine;
      if (engineStore.envStatus) {
        envStatus = engineStore.envStatus;
      }
    } catch (e) {
      console.warn("Could not fetch active CLI engine:", e);
    }
  }

  async function handleSwitchEngine(eng: CliEngine) {
    try {
      const updated = await engineStore.switchEngine(eng);
      activeEngine = updated;
      if (engineStore.envStatus) {
        envStatus = engineStore.envStatus;
      }
    } catch (err) {
      console.error("Failed to switch engine:", err);
    }
  }

  onMount(async () => {
    // 0. Initialize theme & dynamic app version
    themeManager.init();
    setupNotificationActionListener();
    getAppVersion().then((ver) => {
      if (ver) appVersion = ver;
    });
    refreshActiveEngine();

    // 1. Check Gemini environment status
    try {
      envStatus = await invoke<GeminiEnvStatus>("check_gemini_env");
    } catch (e) {
      console.warn("Could not check gemini environment:", e);
    }

    // 2. Load Workspaces
    try {
      workspaces = await invoke<Workspace[]>("get_workspaces");
      if (workspaces.length > 0) {
        let initialWs = workspaces[0];
        if (typeof window !== "undefined") {
          const lastWorkspaceId = localStorage.getItem(LAST_WORKSPACE_KEY);
          if (lastWorkspaceId) {
            const matched = workspaces.find((w) => w.id === lastWorkspaceId);
            if (matched) {
              initialWs = matched;
            }
          }
        }
        await selectWorkspace(initialWs);
      }
    } catch (e) {
      console.error("Failed to load workspaces:", e);
    }

    // 3. Load Templates
    try {
      promptTemplates = await invoke<PromptTemplate[]>("get_prompts");
    } catch (e) {
      console.error("Failed to load prompt templates:", e);
    }

    // 4. Listen to Tauri backend ACP events
    unlistenChunk = await listen<{ session_id: string; delta: string; is_done: boolean; reset?: boolean }>(
      "acp-chunk",
      (event) => {
        const { session_id, delta, is_done, reset } = event.payload;
        if (!session_id) return;

        if (!streamStates[session_id]) {
          streamStates[session_id] = {
            streamingText: "",
            isStreaming: true,
            toolPermission: null,
          };
        }

        // When a turn is canceled due to mid-flight steering, ignore ONLY the cancellation completion event
        if (streamStates[session_id].isSteering && is_done) {
          const isCancellation = (delta || "").includes("*(Prompt cancelled)*") || (streamStates[session_id]?.streamingText || "").includes("*(Prompt cancelled)*");
          if (isCancellation) {
            streamStates[session_id].isSteering = false;
            streamStates[session_id].isStreaming = true;
            return;
          }
          // Genuine completion of the steering turn
          streamStates[session_id].isSteering = false;
        }

        let cleanDelta = delta || "";
        if (cleanDelta.includes("*(Prompt cancelled)*") && (streamStates[session_id]?.steeringHints?.length || streamStates[session_id]?.isSteering)) {
          cleanDelta = "";
        }
        if (cleanDelta.includes("[MODE_UPDATE]")) {
          cleanDelta = cleanDelta.replace(/\[MODE_UPDATE\]\s*[a-zA-Z0-9_]*/g, "");
        }

        if (reset) {
          Object.assign(streamStates[session_id], pauseThinkingSegment(streamStates[session_id], Date.now()));
          streamStates[session_id].streamingText = cleanDelta;
          streamStates[session_id].retryNotice = undefined;
        } else if (cleanDelta) {
          Object.assign(streamStates[session_id], pauseThinkingSegment(streamStates[session_id], Date.now()));
          streamStates[session_id].retryNotice = undefined;
          const current = streamStates[session_id].streamingText;
          if (!current) {
            streamStates[session_id].streamingText = cleanDelta;
          } else if (cleanDelta.startsWith(current)) {
            // Full replacement if cleanDelta is the full accumulated response
            streamStates[session_id].streamingText = cleanDelta;
          } else if (!current.endsWith(cleanDelta)) {
            streamStates[session_id].streamingText += cleanDelta;
          }
        }
        streamStates[session_id].isStreaming = !is_done;

        if (is_done) {
          finishStreamingForSession(session_id);
        }
      }
    );

    unlistenModeUpdate = await listen<{ sessionId?: string; mode?: string }>(
      "acp-mode-update",
      (event) => {
        const mode = event.payload?.mode;
        if (mode && activeWorkspace) {
          const normalizedMode: ApprovalMode =
            mode === "autoEdit" || mode === "accept-edits" ? "auto_edit" :
            mode === "auto" ? "auto" :
            mode === "yolo" ? "yolo" :
            mode === "plan" ? "plan" : "default";
          if (activeWorkspace.approval_mode !== normalizedMode) {
            activeWorkspace = { ...activeWorkspace, approval_mode: normalizedMode };
          }
        }
      }
    );

    unlistenTool = await listen<ToolPermissionPayload>(
      "acp-tool-permission",
      async (event) => {
        const payload = event.payload;
        const sessionId = payload.session_id;
        const toolNameLower = (payload.tool_name || "").toLowerCase();
        const isAskQuestion =
          toolNameLower.includes("askquestion") ||
          toolNameLower.includes("ask_question") ||
          (Array.isArray(payload.questions) && payload.questions.length > 0);

        // Resolve effective approval mode specifically for the target session's workspace
        const targetSession = sessions.find((s) => s.id === sessionId);
        const targetWorkspace = targetSession
          ? workspaces.find((w) => w.id === targetSession.workspace_id)
          : activeWorkspace;
        const targetApprovalMode: ApprovalMode = targetWorkspace?.approval_mode || approvalMode || "default";

        // 1. YOLO Mode: Auto-approve all tools immediately without showing permission prompt (except AskQuestion)
        if (targetApprovalMode === "yolo" && !isAskQuestion) {
          try {
            await invoke("respond_tool_permission", {
              requestId: payload.request_id,
              allowed: true,
            });
          } catch (e) {
            console.error("Failed to auto-approve tool in YOLO mode:", e);
          }
          return;
        }

        // 2. Auto-Edit Mode: Auto-approve safe workspace inspection and normal edits,
        // respecting ACP autoReview escalations, Ask/force_ask reasons, and sensitive config paths.
        if (targetApprovalMode === "auto_edit" && shouldAutoApproveInAutoEdit(payload)) {
          try {
            await invoke("respond_tool_permission", {
              requestId: payload.request_id,
              allowed: true,
            });
          } catch (e) {
            console.error("Failed to auto-approve safe tool in auto_edit mode:", e);
          }
          return;
        }

        // 3. Ask Mode (default), Sandboxed Auto escalations, AskQuestion, or unsafe command: queue interactive UI prompt
        if (sessionId) {
          if (!streamStates[sessionId]) {
            streamStates[sessionId] = {
              streamingText: "",
              isStreaming: true,
              toolPermission: null,
              toolPermissionQueue: [],
            };
          }
          const existingQueue =
            streamStates[sessionId].toolPermissionQueue ||
            (streamStates[sessionId].toolPermission ? [streamStates[sessionId].toolPermission!] : []);
          const nextQueue = [...existingQueue, payload];
          streamStates[sessionId].toolPermissionQueue = nextQueue;
          streamStates[sessionId].toolPermission = nextQueue[0];
          streamStates = { ...streamStates };
          notifyBackgroundTaskComplete(
            isAskQuestion ? "Agent Question" : "Action Required",
            isAskQuestion
              ? `Agent has a question: ${payload.title || payload.tool_name}`
              : `Agent is requesting permission for: ${payload.tool_name || "Tool execution"}`
          );
        }
      }
    );

    unlistenToolCall = await listen<ToolCallPayload>(
      "acp-tool-call",
      (event) => {
        const payload = event.payload;
        const sessionId = payload.session_id;
        if (!sessionId) return;

        if (!streamStates[sessionId]) {
          streamStates[sessionId] = {
            streamingText: "",
            isStreaming: true,
            toolPermission: null,
            toolCalls: [],
          };
        }

        if (!streamStates[sessionId].toolCalls) {
          streamStates[sessionId].toolCalls = [];
        }

        const list = streamStates[sessionId].toolCalls!;
        let existingIdx = -1;
        if (payload.tool_call_id && payload.tool_call_id !== "tool") {
          existingIdx = list.findIndex((t) => t.id === payload.tool_call_id);
        }
        // Fallback: If tool_call_id is generic or not found by exact ID,
        // and this update is an outcome (completed or failed), match the most recent in-progress step!
        if (existingIdx < 0 && (payload.status === "completed" || payload.status === "failed")) {
          existingIdx = list.findLastIndex((t) => t.status === "in_progress" || t.status === "pending");
        }
        if (existingIdx < 0 && payload.tool_call_id === "tool") {
          existingIdx = list.findIndex((t) => t.id === "tool");
        }

        const now = Date.now();
        if (existingIdx >= 0) {
          const prev = list[existingIdx];
          const duration = prev.created_at ? now - new Date(prev.created_at).getTime() : undefined;
          list[existingIdx] = {
            ...prev,
            status: payload.status as any,
            title: payload.title || prev.title,
            tool_name: payload.tool_name || prev.tool_name,
            summary: payload.summary || prev.summary,
            error: payload.error || prev.error,
            raw_output: payload.raw_output || prev.raw_output,
            parameters: payload.parameters || prev.parameters,
            duration_ms: duration ?? prev.duration_ms,
            auto_review: payload.auto_review ?? prev.auto_review,
          };
        } else {
          list.push({
            id: payload.tool_call_id || `tool-${Date.now()}-${Math.random().toString(36).slice(2)}`,
            title: payload.title || payload.tool_name || "Task Step",
            tool_name: payload.tool_name || payload.title || "tool",
            summary: payload.summary,
            status: payload.status as any,
            error: payload.error,
            raw_output: payload.raw_output,
            parameters: payload.parameters,
            created_at: new Date(now).toISOString(),
            auto_review: payload.auto_review,
          });
        }
        streamStates[sessionId].toolCalls = [...list];
        Object.assign(streamStates[sessionId], pauseThinkingSegment(streamStates[sessionId], now));
        streamStates[sessionId].retryNotice = undefined;
        streamStates = { ...streamStates };

        // Auto-refresh Git Changes & Workspace Explorer when mutating tools complete
        if (payload.status === "completed") {
          const tName = (payload.tool_name || payload.title || "").toLowerCase();
          if (
            tName.includes("write") ||
            tName.includes("edit") ||
            tName.includes("patch") ||
            tName.includes("create") ||
            tName.includes("delete") ||
            tName.includes("terminal")
          ) {
            solutionExplorerRef?.refreshGitStatus();
            solutionExplorerRef?.refreshTree(true);
          }
        }
      }
    );

    unlistenError = await listen<any>("acp-error", (event) => {
      const payload = event.payload;
      const friendlyMsg =
        payload?.friendlyMessage ||
        payload?.error?.message ||
        payload?.message ||
        JSON.stringify(payload || "");
      const targetSid =
        payload?.sessionId ||
        payload?.session_id ||
        (activeSessionId && streamStates[activeSessionId]?.isStreaming
          ? activeSessionId
          : Object.keys(streamStates).find((id) => streamStates[id]?.isStreaming)) ||
        activeSessionId;

      if (String(friendlyMsg).toLowerCase().includes("cancel")) {
        console.warn("Ignored cancellation signal:", payload);
        if (targetSid) {
          finishStreamingForSession(targetSid);
        }
        return;
      }
      console.error("ACP Error:", payload);
      if (targetSid) {
        const notice = parseAcpErrorNotice(payload);
        sessionErrorNotices = { ...sessionErrorNotices, [targetSid]: notice };
        if (streamStates[targetSid]) {
          streamStates[targetSid].errorNotice = notice;
          streamStates[targetSid].streamingText += `\n\n> ⚠️ **Error:** ${friendlyMsg}`;
        }
        finishStreamingForSession(targetSid);
      }
    });

    unlistenStderr = await listen<string>("acp-stderr", (event) => {
      const line = event.payload;
      if (!line) return;
      const lineLower = line.toLowerCase();
      if (
        line.includes("Retrying with backoff") ||
        line.includes("503") ||
        line.includes("429") ||
        line.includes("high demand") ||
        lineLower.includes("cooling down") ||
        lineLower.includes("rate limit")
      ) {
        const sid =
          (activeSessionId && streamStates[activeSessionId]?.isStreaming
            ? activeSessionId
            : Object.keys(streamStates).find((id) => streamStates[id]?.isStreaming)) ||
          activeSessionId;
        if (sid && streamStates[sid] && streamStates[sid].isStreaming) {
          const secondsMatch = line.match(/(?:cooling down for|cooldown:?|wait(?:ing)? for|in)\s*(\d+)\s*s/i);
          const seconds = secondsMatch ? secondsMatch[1] : null;

          const noticeMsg = seconds
            ? `\n\n> ⏳ **Rate limit reached (429)** — Cooling down for **${seconds}s** before retrying...\n\n`
            : `\n\n> ⏳ *Model is currently experiencing high demand / rate limits (429), retrying with backoff...*\n\n`;

          if (
            !streamStates[sid].streamingText.includes("high demand, retrying") &&
            !streamStates[sid].streamingText.includes("Rate limit reached")
          ) {
            streamStates[sid].streamingText += noticeMsg;
          }
        }
      }
    });

    unlistenAvailableCommands = await listen<{ sessionId?: string; commands?: DynamicAcpCommand[] }>(
      "acp-available-commands",
      (event) => {
        if (Array.isArray(event.payload?.commands)) {
          dynamicCommands = event.payload.commands;
        }
      }
    );

    unlistenThought = await listen<{ sessionId: string; delta: string }>(
      "acp-thought-chunk",
      (event) => {
        const sid = event.payload?.sessionId;
        const delta = event.payload?.delta;
        if (!sid || !delta) return;
        if (!streamStates[sid]) {
          streamStates[sid] = {
            streamingText: "",
            isStreaming: true,
            toolPermission: null,
          };
        }
        streamStates[sid].retryNotice = undefined;
        Object.assign(streamStates[sid], beginThinkingSegment(streamStates[sid], Date.now()));
        streamStates[sid].thoughtText = (streamStates[sid].thoughtText || "") + delta;
        streamStates = { ...streamStates };
      }
    );

    unlistenRetryNotice = await listen<{ sessionId: string; message: string }>(
      "acp-retry-notice",
      (event) => {
        const sid = event.payload?.sessionId;
        const msg = event.payload?.message?.trim();
        if (!sid || !msg) return;
        if (!streamStates[sid]) {
          streamStates[sid] = {
            streamingText: "",
            isStreaming: true,
            toolPermission: null,
          };
        }
        streamStates[sid].retryNotice = msg;
        streamStates = { ...streamStates };
      }
    );

    unlistenUsage = await listen<{ sessionId: string; usedTokens: number; contextWindow: number; percentage: number }>(
      "acp-usage-update",
      (event) => {
        const sid = event.payload?.sessionId;
        if (!sid) return;
        const stats = mergeContextUsage(sessionContextUsage[sid], event.payload);
        sessionContextUsage[sid] = stats;
        sessionContextUsage = { ...sessionContextUsage };
        if (streamStates[sid]) {
          streamStates[sid].contextUsage = stats;
        }
      }
    );

    unlistenTurnUsage = await listen<{
      sessionId: string;
      inputTokens: number;
      outputTokens: number;
      cachedReadTokens?: number;
      thoughtTokens?: number;
      totalTokens: number;
    }>(
      "acp-turn-usage",
      (event) => {
        const sid = event.payload?.sessionId;
        if (!sid) return;
        const turnUsage: TurnUsageStats = {
          inputTokens: event.payload.inputTokens || 0,
          outputTokens: event.payload.outputTokens || 0,
          cachedReadTokens: event.payload.cachedReadTokens || 0,
          thoughtTokens: event.payload.thoughtTokens || 0,
          totalTokens: event.payload.totalTokens || 0,
        };
        const stats = mergeTurnUsage(sessionContextUsage[sid], turnUsage);
        sessionContextUsage[sid] = stats;
        sessionContextUsage = { ...sessionContextUsage };
        if (streamStates[sid]) {
          streamStates[sid].contextUsage = stats;
        }
      }
    );

    unlistenSessionInfo = await listen<{ sessionId: string; title?: string }>(
      "acp-session-info-update",
      (event) => {
        const sid = event.payload?.sessionId;
        const newTitle = event.payload?.title?.trim();
        if (!sid || !newTitle) return;
        sessions = sessions.map((s) => (s.id === sid ? { ...s, title: newTitle } : s));
      }
    );

    unlistenPlanUpdate = await listen<{ sessionId: string; entries?: any[] }>(
      "acp-plan-update",
      (event) => {
        const sid = event.payload?.sessionId;
        if (!sid) return;
        const normalized = normalizeAcpPlanEntries(event.payload?.entries);
        if (normalized.length > 0 && streamStates[sid]) {
          streamStates[sid].planSteps = normalized;
          streamStates = { ...streamStates };
        }
      }
    );

    unlistenSessionReset = await listen<{ sessionId: string; reason?: string; seededHistory?: boolean; message?: string }>(
      "acp-session-reset",
      (event) => {
        const sid = event.payload?.sessionId;
        const msg = event.payload?.message?.trim();
        if (!sid || !msg) return;
        sessionResetNotices = { ...sessionResetNotices, [sid]: msg };
      }
    );

    // 4.4. ACP Session Limit Reached (1M Token Context Ceiling)
    try {
      unlistenLimitReached = await listen<{ sessionId: string; stopReason: string }>(
        "acp-session-limit-reached",
        async (event) => {
          const exhaustedId = event.payload?.sessionId;
          if (!exhaustedId) return;

          try {
            const res = await invoke<ContinuationResult>("create_continuation_session", {
              exhaustedSessionId: exhaustedId,
              workspacePath: activeWorkspace?.path,
            });

            // Update sessions immutably and switch to new session
            sessions = [res.newSession, ...sessions];
            activeSessionId = res.newSession.id;
            messages = [res.continuationMessage];

            await invoke("show_toast_notification", {
              title: "Context Ceiling Reached (1M Tokens)",
              body: `Seamlessly continued "${res.newSession.title}" with summarized state.`,
            }).catch(() => {});
          } catch (err) {
            console.error("Failed to automatically continue session", err);
          }
        }
      );
    } catch (e) {
      console.warn("Could not setup acp-session-limit-reached listener:", e);
    }

    // 4.5. Instant Debug Doctor (Global OS Hotkey Ctrl+Alt+D & Window Focus)
    try {
      unlistenDebugDoctor = await listen("instant-debug-doctor", () => {
        checkClipboardForDebugError(true);
      });
    } catch (e) {
      console.warn("Could not setup instant-debug-doctor event listener:", e);
    }
    window.addEventListener("focus", handleWindowFocus);

    window.addEventListener("keydown", handleGlobalShortcuts);
    window.addEventListener("message", handleVsMessage);

    // 5. Check for updates on WinGet in the background (3s delay)
    setTimeout(() => {
      handleCheckUpdate(false);
    }, 3000);
  });

  function handleWindowFocus() {
    checkClipboardForDebugError(false);
    solutionExplorerRef?.refreshGitStatus();
    solutionExplorerRef?.refreshTree(true);
  }

  async function checkClipboardForDebugError(force = false) {
    let clipText = "";
    try {
      clipText = await invoke<string>("get_clipboard_text");
    } catch {
      try {
        if (typeof navigator !== "undefined" && navigator.clipboard) {
          clipText = await navigator.clipboard.readText();
        }
      } catch {}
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

    const signature = `${parsed.exceptionType}:${parsed.filePath || ""}:${parsed.lineNumber || ""}`;
    if (!force && signature === dismissedErrorSignature) {
      return;
    }

    await loadAndDisplayDebugError(parsed);
  }

  async function loadAndDisplayDebugError(parsed: ParsedDebugError) {
    activeDebugError = parsed;
    activeFileSnippet = null;

    if (parsed.filePath && parsed.lineNumber) {
      try {
        const snippet = await invoke<FileSnippetResult>("read_file_snippet", {
          filePath: parsed.filePath,
          targetLine: parsed.lineNumber,
          contextLines: 15,
          workspacePath: activeWorkspace?.path,
        });
        activeFileSnippet = snippet;
      } catch (e) {
        console.warn("Failed to load source snippet for debug exception:", e);
      }
    }
  }

  function handleDiagnoseDebugError(prompt: string) {
    activeDebugError = null;
    activeFileSnippet = null;
    handleSendPrompt(prompt);
  }

  function handlePrefillDebugError(prompt: string) {
    activeDebugError = null;
    activeFileSnippet = null;
    window.dispatchEvent(new CustomEvent("gemini-prefill-prompt", { detail: prompt }));
  }

  function handleDismissDebugError() {
    if (activeDebugError) {
      dismissedErrorSignature = `${activeDebugError.exceptionType}:${activeDebugError.filePath || ""}:${activeDebugError.lineNumber || ""}`;
    }
    activeDebugError = null;
    activeFileSnippet = null;
  }

  function handleVsMessage(event: MessageEvent) {
    const msg = event?.data;
    if (!msg || msg.type !== "event") return;
    if (msg.event === "vs-context-action" && msg.payload) {
      const payload = msg.payload;
      if (payload.action === "auto_prompt" && payload.prompt) {
        handleSendPrompt(payload.prompt);
      } else if (payload.action === "selection_context" && payload.context) {
        const ctx = payload.context;
        const note = ctx.SelectedText
          ? `Selected code from ${ctx.FileName} (lines ${ctx.StartLine}-${ctx.EndLine}):\n\`\`\`${ctx.Language || ""}\n${ctx.SelectedText}\n\`\`\`\n`
          : `Active file: ${ctx.FileName}\n`;
        window.dispatchEvent(new CustomEvent("gemini-prefill-prompt", { detail: note }));
      }
    }
  }

  async function handleCheckUpdate(manual = false) {
    if (isCheckingUpdate) return;
    isCheckingUpdate = true;
    try {
      const info = await invoke<UpdateInfo>("check_app_update");
      if (info && info.update_available) {
        const dismissed = localStorage.getItem("gemini_dismissed_update_version");
        if (manual || dismissed !== info.latest_version) {
          updateInfo = info;
        }
      } else if (manual) {
        await dialogManager.alert(
          `Gemini Desktop v${info?.current_version || appVersion} is already up to date with the latest WinGet release!`,
          "Up to Date"
        );
      }
    } catch (e) {
      console.warn("Update check failed:", e);
      if (manual) {
        await dialogManager.alert(`Could not check for updates: ${e}`, "Check Failed");
      }
    } finally {
      isCheckingUpdate = false;
    }
  }

  onDestroy(() => {
    if (unlistenChunk) unlistenChunk();
    if (unlistenTool) unlistenTool();
    if (unlistenToolCall) unlistenToolCall();
    if (unlistenError) unlistenError();
    if (unlistenModeUpdate) unlistenModeUpdate();
    if (unlistenStderr) unlistenStderr();
    if (unlistenDebugDoctor) unlistenDebugDoctor();
    if (unlistenLimitReached) unlistenLimitReached();
    if (unlistenSteer) (unlistenSteer as any)();
    if (unlistenRewind) (unlistenRewind as any)();
    if (unlistenAvailableCommands) unlistenAvailableCommands();
    if (unlistenThought) unlistenThought();
    if (unlistenUsage) unlistenUsage();
    if (unlistenTurnUsage) unlistenTurnUsage();
    if (unlistenSessionInfo) unlistenSessionInfo();
    if (unlistenPlanUpdate) unlistenPlanUpdate();
    if (unlistenSessionReset) unlistenSessionReset();
    if (unlistenRetryNotice) unlistenRetryNotice();
    window.removeEventListener("focus", handleWindowFocus);
    window.removeEventListener("keydown", handleGlobalShortcuts);
    window.removeEventListener("message", handleVsMessage);
  });

  function handleGlobalShortcuts(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && (e.key === "p" || e.key === "P")) {
      e.preventDefault();
      modalManager.toggle("palette");
    } else if ((e.ctrlKey || e.metaKey) && e.key === "n") {
      e.preventDefault();
      handleNewSession();
    } else if ((e.ctrlKey || e.metaKey) && e.key === "k") {
      e.preventDefault();
      modalManager.toggle("search");
    } else if ((e.ctrlKey || e.metaKey) && e.key === "m") {
      e.preventDefault();
      modalManager.toggle("mcp");
    } else if ((e.ctrlKey || e.metaKey) && (e.key === "`" || e.key === "~")) {
      e.preventDefault();
      showTerminalDrawer = !showTerminalDrawer;
    } else if ((e.ctrlKey || e.metaKey) && (e.key === "b" || e.key === "B")) {
      e.preventDefault();
      showSidebar = !showSidebar;
    } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && (e.key === "g" || e.key === "G")) {
      e.preventDefault();
      showSolutionExplorer = true;
      setTimeout(() => {
        solutionExplorerRef?.switchTab("git");
      }, 50);
    } else if ((e.ctrlKey || e.metaKey) && e.altKey && (e.key === "l" || e.key === "L")) {
      e.preventDefault();
      showSolutionExplorer = !showSolutionExplorer;
    } else if ((e.ctrlKey || e.metaKey) && e.altKey && (e.key === "d" || e.key === "D")) {
      e.preventDefault();
      checkClipboardForDebugError(true);
    } else if ((e.ctrlKey || e.metaKey) && e.key === ";") {
      e.preventDefault();
      if (!showSolutionExplorer) showSolutionExplorer = true;
      setTimeout(() => {
        solutionExplorerRef?.focusSearch();
      }, 50);
    }
  }

  async function loadWorkspaceFiles(wsId: string) {
    try {
      workspaceFiles = await invoke<WorkspaceFileEntry[]>("list_workspace_files", { workspaceId: wsId });
    } catch (e) {
      console.warn("Failed to list workspace files:", e);
      workspaceFiles = [];
    }
  }

  async function refreshWorkspaceFiles() {
    if (activeWorkspace) {
      await loadWorkspaceFiles(activeWorkspace.id);
    }
  }

  async function loadSessionsForWorkspace(wsId: string) {
    const loaded = await invoke<Session[]>("get_sessions", { workspaceId: wsId });
    sessions = loaded;
    if (loaded.length > 0) {
      await selectSession(loaded[0]);
    } else {
      activeSessionId = null;
      messages = [];
    }
  }

  async function selectWorkspace(ws: Workspace) {
    activeWorkspace = ws;
    if (typeof window !== "undefined") {
      try {
        localStorage.setItem(LAST_WORKSPACE_KEY, ws.id);
      } catch (e) {
        console.warn("Failed to persist last workspace id:", e);
      }
    }
    await loadSessionsForWorkspace(ws.id);
    await loadWorkspaceFiles(ws.id);
  }

  function loadSessionMilestones(sessionId: string) {
    if (typeof window === "undefined") return;
    try {
      const saved = localStorage.getItem(`gemini_msg_milestones_${sessionId}`);
      if (saved) {
        const parsed = JSON.parse(saved);
        if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
          messageMilestones = { ...messageMilestones, ...parsed };
        }
      }
    } catch (e) {
      console.warn("Failed to load message milestones:", e);
    }
  }

  async function selectSession(session: Session) {
    const targetId = session.id;
    activeSessionId = targetId;
    loadSessionMilestones(targetId);
    const loadedMessages = await invoke<Message[]>("get_session_messages", { sessionId: targetId });
    if (activeSessionId === targetId) {
      const pending = pendingUserMessages[targetId];
      if (pending && !loadedMessages.some((m) => m.role === "user" && m.content === pending.content)) {
        messages = [...loadedMessages, pending];
      } else {
        messages = loadedMessages;
      }
    }
  }

  async function handleNewSession(): Promise<Session | null> {
    if (!activeWorkspace) return null;
    const newSession = await invoke<Session>("create_session", {
      workspaceId: activeWorkspace.id,
      title: "New Conversation",
    });
    sessions = [newSession, ...sessions];
    activeSessionId = newSession.id;
    messages = [];
    return sessions.find((s) => s.id === newSession.id) ?? newSession;
  }

  async function handleRenameSession(session: Session) {
    const currentSession = sessions.find((s) => s.id === session.id) ?? session;
    const newTitle = await dialogManager.prompt("Enter new title for conversation:", currentSession.title, {
      title: "Rename Conversation",
      placeholder: "New conversation title...",
    });
    if (!newTitle || !newTitle.trim() || newTitle.trim() === currentSession.title) return;
    const trimmed = newTitle.trim();
    const now = new Date().toISOString();
    sessions = sessions.map((s) =>
      s.id === session.id ? { ...s, title: trimmed, updated_at: now } : s
    );
    await invoke("rename_session", { sessionId: session.id, title: trimmed });
  }

  async function handleDeleteSession(session: Session) {
    const currentSession = sessions.find((s) => s.id === session.id) ?? session;
    const confirmed = await dialogManager.confirm(`Delete conversation "${currentSession.title}"? This cannot be undone.`, {
      title: "Delete Conversation",
      confirmText: "Delete",
      isDestructive: true,
    });
    if (!confirmed) return;
    await invoke("delete_session", { sessionId: session.id });
    delete pendingUserMessages[session.id];
    delete sessionContextUsage[session.id];
    sessionContextUsage = { ...sessionContextUsage };
    try {
      localStorage.removeItem(`gemini_msg_milestones_${session.id}`);
    } catch {}
    sessions = sessions.filter((s) => s.id !== session.id);
    if (activeSessionId === session.id) {
      if (sessions.length > 0) {
        await selectSession(sessions[0]);
      } else {
        activeSessionId = null;
        messages = [];
      }
    }
  }

  async function handleSteerPrompt(hint: string) {
    if (!activeSessionId) return;
    const sid = activeSessionId;
    const stream = streamStates[sid];
    if (stream) {
      const current = stream.steeringHints || [];
      stream.steeringHints = [...current, hint];
      stream.isSteering = true;
      stream.streamingText += `\n\n---\n> 🎯 **Steering Injected:** *"${hint}"*\n\n`;
      streamStates = { ...streamStates };
    }
    try {
      await invoke("steer_prompt", { sessionId: sid, hint });
    } catch (e: any) {
      console.error("Failed to send steering hint:", e);
      if (streamStates[sid]) {
        streamStates[sid].isSteering = false;
        streamStates = { ...streamStates };
      }
    }
  }

  async function handleRewound(
    targetMessageId: string,
    rewoundCount: number,
    restoredFiles: string[],
    prevPrompt?: string | null
  ) {
    if (!activeSessionId) return;
    delete sessionContextUsage[activeSessionId];
    sessionContextUsage = { ...sessionContextUsage };
    const loaded = await invoke<Message[]>("get_session_messages", { sessionId: activeSessionId });
    messages = loaded;

    if (prevPrompt) {
      window.dispatchEvent(new CustomEvent("gemini-prefill-prompt", { detail: prevPrompt }));
    }
    if (restoredFiles.length > 0) {
      await refreshWorkspaceFiles();
      solutionExplorerRef?.refreshGitStatus();
      solutionExplorerRef?.refreshTree(true);
    }
    await dialogManager.alert(
      `Rewound ${rewoundCount} message(s)${restoredFiles.length > 0 ? ` and restored ${restoredFiles.length} file(s) in workspace.` : "."}`,
      "Turn Rewound"
    );
  }

  async function handleForkSession(messageId: string) {
    if (!activeSessionId) return;
    try {
      const forkedSession = await invoke<Session>("fork_session", {
        sessionId: activeSessionId,
        upToMessageId: messageId,
      });
      sessions = [forkedSession, ...sessions];
      await selectSession(forkedSession);
      await invoke("show_toast_notification", {
        title: "Session Forked",
        body: `Created branch "${forkedSession.title}".`,
      }).catch(() => {});
    } catch (e: any) {
      console.error("Failed to fork session:", e);
      await dialogManager.alert(
        `Failed to fork session: ${typeof e === "string" ? e : e?.message || "Unknown error"}`,
        "Fork Session"
      );
    }
  }

  function handleQueuePrompt(prompt: string, attachmentsList?: AttachmentItem[]) {
    if (!activeSessionId) return;
    const sid = activeSessionId;
    const prev = sessionQueuedPrompts[sid] || [];
    const item: QueuedPromptItem = {
      id: "q-" + Date.now() + "-" + Math.random().toString(36).slice(2, 6),
      prompt,
      displayText: prompt.trim().split("\n")[0],
      attachments: attachmentsList,
      createdAt: Date.now(),
    };
    sessionQueuedPrompts = {
      ...sessionQueuedPrompts,
      [sid]: [...prev, item],
    };
  }

  function handleRemoveQueuedPrompt(id: string) {
    if (!activeSessionId) return;
    const sid = activeSessionId;
    const prev = sessionQueuedPrompts[sid] || [];
    sessionQueuedPrompts = {
      ...sessionQueuedPrompts,
      [sid]: prev.filter((q) => q.id !== id),
    };
  }

  async function handleSendPrompt(prompt: string, attachmentsList?: AttachmentItem[]) {
    if (!activeWorkspace) return;

    let targetSession = activeSession;
    if (!targetSession) {
      targetSession = await handleNewSession();
    }
    if (!targetSession) return;

    const targetSessionId = targetSession.id;
    const targetWorkspaceId = activeWorkspace.id;
    const targetModel = activeWorkspace.model;
    const now = new Date().toISOString();

    // Synchronously update session title in both Sidebar (sessions) and Header (derived activeSession)
    // before any async IPC call so switching chats during streaming never reverts the name.
    let summaryToPersist: string | null = null;
    if (
      !targetSession.title ||
      targetSession.title === "New Conversation" ||
      targetSession.title === "New Chat"
    ) {
      const cleanPrompt = prompt.trim().replace(/\s+/g, " ");
      const summary = cleanPrompt.substring(0, 32) + (cleanPrompt.length > 32 ? "..." : "");
      summaryToPersist = summary;
      sessions = sessions.map((s) =>
        s.id === targetSessionId ? { ...s, title: summary, updated_at: now } : s
      );
    }

    // Intercept slash commands like /compress, /compact, /tools, /plugins, /model over ACP
    const trimmedPrompt = prompt.trim();
    const lowerPrompt = trimmedPrompt.toLowerCase();

    const isCompressionCommand =
      lowerPrompt === "/compress" ||
      lowerPrompt === "/compact";
    const isToolsCommand = lowerPrompt === "/tools";
    const isPluginsCommand = lowerPrompt === "/plugins";
    const isModelCommand = lowerPrompt === "/model";

    let promptToSend = prompt;
    let displayPrompt = prompt;

    if (isCompressionCommand) {
      promptToSend = `Please perform a context compression and milestone summary of our conversation so far:
1. Primary Objectives: What we set out to accomplish and what has been completed.
2. Modified & Touched Files: List files created, modified, or reviewed with key changes.
3. Architecture & Technical Decisions: Key decisions made and current working state.
4. Immediate Next Steps: Pending tasks or unresolved questions.

Keep this summary dense, structured, and actionable so it serves as our clean working context moving forward.`;
      displayPrompt = "🔄 /compact: Summarize and compress conversation context";
    } else if (isToolsCommand) {
      promptToSend = `Please list all currently active and available tools, functions, and Model Context Protocol (MCP) integrations you have access to in this environment.`;
      displayPrompt = "🔧 /tools: Inspect active tools and capabilities";
    } else if (isPluginsCommand) {
      promptToSend = `Please list all currently installed Antigravity plugins, extensions, and custom workspace skills active in this session.`;
      displayPrompt = "🧩 /plugins: Inspect installed plugins and skills";
    } else if (isModelCommand) {
      promptToSend = `Please tell me which model you are currently running as, along with your context limits and primary capabilities.`;
      displayPrompt = "🧠 /model: Query active model capabilities";
    }

    // Extract file/external attachments (images, audio, spreadsheets, PDFs, Office docs) for native ACP blocks
    const wsRoot = (activeWorkspace.path || "").replace(/[\\/]+$/, "");
    const resolvedAttachments = (attachmentsList || [])
      .filter((att) => (att.kind === "file" || att.kind === "external") && Boolean((att.path || "").trim()))
      .map((att) => {
        const rawPath = att.path || "";
        const isAbs = /^[a-zA-Z]:[\\/]/.test(rawPath) || rawPath.startsWith("\\\\") || rawPath.startsWith("/");
        const fullPath = isAbs || !wsRoot ? rawPath : `${wsRoot}/${rawPath.replace(/^[\\/]+/, "")}`;
        return {
          path: fullPath,
          name: att.name,
        };
      });

    // Add user message to UI immediately
    const userMsg: Message = {
      id: "msg-" + (typeof crypto !== "undefined" && crypto.randomUUID ? crypto.randomUUID() : (Date.now() + "-" + Math.random().toString(36).slice(2))),
      session_id: targetSessionId,
      role: "user",
      content: displayPrompt,
      token_count: 0,
      created_at: now,
    };
    pendingUserMessages[targetSessionId] = userMsg;
    if (activeSessionId === targetSessionId) {
      messages = [...messages, userMsg];
    }

    if (sessionErrorNotices[targetSessionId]) {
      const nextErrors = { ...sessionErrorNotices };
      delete nextErrors[targetSessionId];
      sessionErrorNotices = nextErrors;
    }

    // Initialize session stream state
    streamStates[targetSessionId] = {
      streamingText: "",
      thoughtText: "",
      isStreaming: true,
      toolPermission: null,
      toolPermissionQueue: [],
      started_at: Date.now(),
    };

    if (summaryToPersist) {
      try {
        await invoke("rename_session", { sessionId: targetSessionId, title: summaryToPersist });
      } catch (e) {
        console.error("Failed to rename session:", e);
      }
    }

    try {
      await invoke("send_prompt", {
        sessionId: targetSessionId,
        workspaceId: targetWorkspaceId,
        prompt: promptToSend,
        model: targetModel,
        approvalMode,
        messageId: userMsg.id,
        attachments: resolvedAttachments.length > 0 ? resolvedAttachments : undefined,
      });
    } catch (err: any) {
      if (streamStates[targetSessionId]) {
        streamStates[targetSessionId].streamingText = `**Error starting prompt:** ${err?.toString() || err}`;
      }
      finishStreamingForSession(targetSessionId);
    } finally {
      delete pendingUserMessages[targetSessionId];
    }
  }

  async function finishStreamingForSession(sessionId: string) {
    const stream = streamStates[sessionId];
    if (!stream) return;

    let finalText = stream.streamingText.trim();
    const finalThoughtText = (stream.thoughtText || "").trim();
    const thinkingDurationMs = finalizeThinkingDurationMs(stream, Date.now());

    // Auto-finalize any dangling tool calls or plan milestones when a turn completes
    const toolCalls = stream.toolCalls && stream.toolCalls.length > 0
      ? stream.toolCalls.map((step) => {
          if (step.status === "in_progress" || step.status === "pending") {
            return {
              ...step,
              status: "completed" as const,
              summary: step.summary || `Completed: ${step.title || step.tool_name}`,
            };
          }
          return step;
        })
      : undefined;
    const finalPlanSteps = stream.planSteps && stream.planSteps.length > 0
      ? stream.planSteps.map((m) =>
          m.status === "in_progress" || m.status === "pending"
            ? { ...m, status: "completed" as const }
            : m
        )
      : undefined;
    stream.isStreaming = false;
    delete streamStates[sessionId];
    delete pendingUserMessages[sessionId];
    streamStates = { ...streamStates };

    if (!finalText && (!toolCalls || toolCalls.length === 0)) {
      finalText = "*(Completed with no additional text response)*";
    }

    const assistantId = "msg-" + (typeof crypto !== "undefined" && crypto.randomUUID ? crypto.randomUUID() : (Date.now() + "-" + Math.random().toString(36).slice(2)));
    if (finalThoughtText) {
      messageThoughts = {
        ...messageThoughts,
        [assistantId]: { text: finalThoughtText, durationMs: thinkingDurationMs },
      };
    }
    if (finalPlanSteps) {
      messageMilestones = {
        ...messageMilestones,
        [assistantId]: finalPlanSteps,
      };
      if (typeof window !== "undefined") {
        try {
          const storageKey = `gemini_msg_milestones_${sessionId}`;
          const existingRaw = localStorage.getItem(storageKey);
          const existingMap = existingRaw ? JSON.parse(existingRaw) : {};
          const merged = existingMap && typeof existingMap === "object" ? { ...existingMap, [assistantId]: finalPlanSteps } : { [assistantId]: finalPlanSteps };
          // Cap persisted turn milestone snapshots per session to keep localStorage bounded
          const entries = Object.entries(merged).slice(-40);
          localStorage.setItem(storageKey, JSON.stringify(Object.fromEntries(entries)));
        } catch {}
      }
    }

    const assistantMsg: Message = {
      id: assistantId,
      session_id: sessionId,
      role: "assistant",
      content: finalText,
      tool_calls_json: toolCalls ? JSON.stringify(toolCalls) : undefined,
      token_count: Math.ceil(finalText.length / 4),
      created_at: new Date().toISOString(),
    };
    await invoke("save_message", { msg: assistantMsg });

    // Notify user via native Windows toast if window is backgrounded / minimized
    const wsName = activeWorkspace?.name || "Gemini Desktop";
    const cleanSnippet = finalText.replace(/[#*`_>]/g, "").trim();
    const snippet = cleanSnippet.length > 90 ? `${cleanSnippet.slice(0, 87)}...` : cleanSnippet;
    notifyBackgroundTaskComplete(`${wsName} — Response Complete`, snippet);

    // Reload latest persisted messages from SQLite to ensure 100% ID synchronization across turns
    try {
      const loaded = await invoke<Message[]>("get_session_messages", { sessionId });
      if (activeSessionId === sessionId && loaded.length > 0) {
        messages = loaded;
      } else if (activeSessionId === sessionId) {
        messages = [...messages, assistantMsg];
      }
    } catch {
      if (activeSessionId === sessionId) {
        messages = [...messages, assistantMsg];
      }
    }

    // Refresh workspace files, explorer tree & git changes count
    refreshWorkspaceFiles();
    solutionExplorerRef?.refreshGitStatus();
    solutionExplorerRef?.refreshTree(true);

    // Auto-dispatch next queued prompt for this session if present
    const pendingQueue = sessionQueuedPrompts[sessionId];
    if (pendingQueue && pendingQueue.length > 0) {
      const [nextItem, ...remaining] = pendingQueue;
      sessionQueuedPrompts = {
        ...sessionQueuedPrompts,
        [sessionId]: remaining,
      };
      setTimeout(() => {
        if (activeWorkspace && activeSessionId === sessionId) {
          handleSendPrompt(nextItem.prompt, nextItem.attachments);
        }
      }, 60);
    }
  }

  async function handleCancelPrompt() {
    if (!activeSessionId) return;
    const sid = activeSessionId;
    if (streamStates[sid]) {
      streamStates[sid].toolPermission = null;
      streamStates[sid].toolPermissionQueue = [];
    }
    try {
      await invoke("cancel_prompt", { requestId: 1, sessionId: sid });
    } catch (e) {
      console.warn("Cancel signal error:", e);
    }
    finishStreamingForSession(sid);
  }

  async function handleToolResponse(
    requestId: number | string,
    optionId?: string,
    allowed: boolean = true,
    answer?: string
  ) {
    if (activeSessionId && streamStates[activeSessionId]) {
      const prevQueue = streamStates[activeSessionId].toolPermissionQueue || [];
      const nextQueue = prevQueue.filter((item) => String(item.request_id) !== String(requestId));
      streamStates[activeSessionId].toolPermissionQueue = nextQueue;
      streamStates[activeSessionId].toolPermission = nextQueue[0] || null;
      streamStates = { ...streamStates };
    }
    try {
      await invoke("respond_tool_permission", {
        requestId,
        optionId,
        allowed,
        answer: answer || null,
      });
    } catch (e) {
      console.error("Failed to send tool response:", e);
    }
  }

  async function handleExport(format: string) {
    if (!activeSession) return;
    try {
      const exported = await invoke<string>("export_session", {
        sessionId: activeSession.id,
        format,
      });

      // Download file to user's computer
      const blob = new Blob([exported], { type: "text/plain;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${activeSession.title.replace(/[^a-zA-Z0-9]/g, "_")}.${format}`;
      a.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      await dialogManager.alert("Failed to export chat: " + e, "Export Failed");
    }
  }

  async function handleSearch(query: string): Promise<SearchResult[]> {
    return await invoke<SearchResult[]>("search_history", { query });
  }

  async function handleSaveWorkspace(ws: Workspace, switchToWorkspace = false) {
    const isNew = !workspaces.some((w) => w.id === ws.id);
    const oldMode = activeWorkspace?.approval_mode;
    await invoke("save_workspace", { workspace: ws });
    workspaces = await invoke<Workspace[]>("get_workspaces");
    if (isNew || switchToWorkspace) {
      await selectWorkspace(ws);
    } else if (activeWorkspace?.id === ws.id) {
      activeWorkspace = ws;
      await loadWorkspaceFiles(ws.id);
      if (oldMode !== ws.approval_mode) {
        const anyStreaming = Object.values(streamStates).some((s) => s.isStreaming);
        if (!anyStreaming) {
          try {
            await invoke("restart_gemini_session");
          } catch (e) {
            console.warn("Failed to reset session on mode switch:", e);
          }
        }
      }
    }
    modalManager.close();
  }

  async function handleDeleteWorkspace(id: string) {
    await invoke("delete_workspace", { id });
    workspaces = await invoke<Workspace[]>("get_workspaces");
    if (activeWorkspace?.id === id) {
      if (workspaces.length > 0) {
        await selectWorkspace(workspaces[0]);
      } else {
        activeWorkspace = null;
        sessions = [];
        activeSessionId = null;
        messages = [];
        workspaceFiles = [];
        if (typeof window !== "undefined") {
          try {
            localStorage.removeItem(LAST_WORKSPACE_KEY);
          } catch (e) {
            // ignore
          }
        }
      }
    }
    modalManager.close();
  }
</script>

<div class="flex h-screen w-screen bg-app overflow-hidden select-none">
  <!-- Left Navigation Sidebar -->
  <Sidebar
    isOpen={showSidebar}
    {workspaces}
    {activeWorkspace}
    {sessions}
    {activeSession}
    {generatingSessionIds}
    {envStatus}
    {appVersion}
    {activeEngine}
    onToggle={() => (showSidebar = !showSidebar)}
    onSelectWorkspace={selectWorkspace}
    onSelectSession={selectSession}
    onNewSession={handleNewSession}
    onRenameSession={handleRenameSession}
    onDeleteSession={handleDeleteSession}
    onOpenSearch={() => modalManager.open("search")}
    onOpenPalette={() => modalManager.open("palette")}
    onOpenTemplates={() => modalManager.open("templates")}
    onOpenWorkspaceModal={() => modalManager.open("workspace")}
    onOpenThemeModal={() => modalManager.open("theme")}
    onOpenMcpModal={() => modalManager.open("mcp")}
    onOpenPluginsModal={() => modalManager.open("plugins")}
    onOpenCliSetup={() => modalManager.open("cli-setup")}
    onOpenCliSettings={() => modalManager.open("cli-settings")}
    onToggleTerminal={() => (showTerminalDrawer = !showTerminalDrawer)}
    onToggleExplorer={() => (showSolutionExplorer = !showSolutionExplorer)}
    onCheckUpdate={() => handleCheckUpdate(true)}
    {isCheckingUpdate}
  />

  <!-- Main Chat Surface -->
  <div class="flex-1 flex flex-col min-w-0 h-full overflow-hidden">
    {#if updateInfo}
      <UpdateNotificationBanner {updateInfo} onDismiss={() => (updateInfo = null)} />
    {/if}
    <ChatView
      bind:this={chatViewRef}
      workspace={activeWorkspace}
      session={activeSession}
      {activeEngine}
      {workspaceFiles}
      {messages}
      {isStreaming}
      {streamingText}
      {streamingThoughtText}
      {streamingThinkingStartedAt}
      {streamingThinkingActive}
      {streamingThinkingActiveStart}
      {streamingThinkingDurationMs}
      {streamingRetryNotice}
      {messageThoughts}
      {messageMilestones}
      {streamingToolCalls}
      {streamingPlanSteps}
      streamingStartedAt={activeStreamState?.started_at}
      streamingSteeringHints={activeStreamState.steeringHints || []}
      {toolPermission}
      {pendingPermissionCount}
      contextUsage={activeContextUsage}
      {dynamicCommands}
      queuedPrompts={activeQueuedPrompts}
      {showSidebar}
      {approvalMode}
      onToggleSidebar={() => (showSidebar = !showSidebar)}
      bind:showTerminalDrawer
      bind:showSolutionExplorer
      {activeDebugError}
      {activeFileSnippet}
      onDiagnoseDebugError={handleDiagnoseDebugError}
      onPrefillDebugError={handlePrefillDebugError}
      onDismissDebugError={handleDismissDebugError}
      onTriggerDebugDoctor={() => checkClipboardForDebugError(true)}
      onDebugErrorDetected={(err) => loadAndDisplayDebugError(err)}
      onSendPrompt={handleSendPrompt}
      onCancelPrompt={handleCancelPrompt}
      onSteerPrompt={handleSteerPrompt}
      onQueuePrompt={handleQueuePrompt}
      onRemoveQueuedPrompt={handleRemoveQueuedPrompt}
      onToolResponse={handleToolResponse}
      onExport={handleExport}
      onOpenMcpModal={() => modalManager.open("mcp")}
      onSwitchEngine={handleSwitchEngine}
      onOpenRewindModal={(targetId?: string) => {
        rewindTargetMessageId = targetId ?? null;
        modalManager.open("rewind");
      }}
      onForkSession={handleForkSession}
      sessionResetNotice={activeSessionId ? (sessionResetNotices[activeSessionId] ?? null) : null}
      onDismissSessionResetNotice={() => {
        if (!activeSessionId) return;
        const next = { ...sessionResetNotices };
        delete next[activeSessionId];
        sessionResetNotices = next;
      }}
      errorNotice={activeSessionId ? (sessionErrorNotices[activeSessionId] ?? null) : null}
      onDismissErrorNotice={() => {
        if (!activeSessionId) return;
        const next = { ...sessionErrorNotices };
        delete next[activeSessionId];
        sessionErrorNotices = next;
      }}
      onSelectAnotherModel={() => modalManager.open("workspace")}
      onOpenUsage={() => modalManager.openWithTab("cli-setup", "diagnostics")}
      onOpenConversationRef={async (convId: string) => {
        if (!convId) return false;
        const matched = sessions.find((s) => s.id === convId || s.acp_session_id === convId);
        if (matched) {
          await selectSession(matched);
          return true;
        }
        return false;
      }}
    />
    <RewindModal
    workspace={activeWorkspace}
    session={activeSession}
    {messages}
    selectedMessageId={rewindTargetMessageId}
    onRewound={handleRewound}
  />
</div>

  <!-- Right Visual Studio 2022 Workspace Explorer -->
  <SolutionExplorer
    bind:this={solutionExplorerRef}
    workspace={activeWorkspace}
    {workspaceFiles}
    isOpen={showSolutionExplorer}
    onToggle={() => (showSolutionExplorer = !showSolutionExplorer)}
    onRefresh={refreshWorkspaceFiles}
    onInsertMention={(relPath) => {
      chatViewRef?.insertFileMention(relPath);
    }}
    onAttachItem={(relPath, isDir, name) => {
      chatViewRef?.attachItem(relPath, isDir, name);
    }}
    onAttachMultiple={(items) => {
      chatViewRef?.attachMultiple(items);
    }}
    getContextHint={() => {
      const promptDraft = chatViewRef?.getPromptText?.()?.trim();
      if (promptDraft) return promptDraft;
      for (let i = messages.length - 1; i >= 0; i--) {
        if (messages[i].role === "user" && messages[i].content?.trim()) {
          return messages[i].content.trim();
        }
      }
      if (activeSession?.title && activeSession.title !== "New Chat" && !activeSession.title.startsWith("Chat ")) {
        return activeSession.title;
      }
      return "";
    }}
  />

  <!-- Modals Consolidated with modalManager -->
  <SearchModal
    isOpen={modalManager.isOpen("search")}
    onClose={() => modalManager.close()}
    onSearch={handleSearch}
    onSelectResult={async (res) => {
      const foundSession = sessions.find((s) => s.id === res.session_id);
      if (foundSession) {
        await selectSession(foundSession);
      }
    }}
  />

  <WorkspaceModal
    isOpen={modalManager.isOpen("workspace")}
    {activeWorkspace}
    {workspaces}
    {activeEngine}
    onClose={() => modalManager.close()}
    onSaveWorkspace={handleSaveWorkspace}
    onDeleteWorkspace={handleDeleteWorkspace}
  />

  <TemplatesModal
    isOpen={modalManager.isOpen("templates")}
    templates={promptTemplates}
    onClose={() => modalManager.close()}
    onSelectTemplate={(prompt) => {
      handleSendPrompt(prompt);
    }}
  />

  <ThemeModal
    isOpen={modalManager.isOpen("theme")}
    onClose={() => modalManager.close()}
  />

  <McpModal
    isOpen={modalManager.isOpen("mcp")}
    {activeWorkspace}
    {activeEngine}
    onClose={() => modalManager.close()}
  />

  <PluginsModal
    isOpen={modalManager.isOpen("plugins")}
    {activeEngine}
    onClose={() => modalManager.close()}
  />

  <CliSetupModal
    isOpen={modalManager.isOpen("cli-setup")}
    {envStatus}
    {activeWorkspace}
    onClose={() => {
      modalManager.close();
      refreshActiveEngine();
    }}
    onEnvStatusUpdated={(newStatus) => {
      envStatus = newStatus;
    }}
  />

  <CliSettingsModal
    isOpen={modalManager.isOpen("cli-settings")}
    onClose={() => {
      modalManager.close();
      refreshActiveEngine();
    }}
  />

  <CommandPaletteModal
    isOpen={modalManager.isOpen("palette")}
    {workspaces}
    {activeWorkspace}
    {sessions}
    {activeSessionId}
    {activeEngine}
    onClose={() => modalManager.close()}
    onSelectWorkspace={selectWorkspace}
    onSelectSession={selectSession}
    onNewSession={handleNewSession}
    onSwitchEngine={handleSwitchEngine}
    onOpenTerminal={() => (showTerminalDrawer = true)}
    onOpenGitChanges={() => {
      showSolutionExplorer = true;
      setTimeout(() => solutionExplorerRef?.switchTab("git"), 50);
    }}
    onOpenDebugDoctor={() => checkClipboardForDebugError(true)}
    onOpenMcp={() => modalManager.open("mcp")}
    onOpenPlugins={() => modalManager.open("plugins")}
    onOpenCliSettings={() => modalManager.open("cli-settings")}
    onOpenCliSetup={() => modalManager.open("cli-setup")}
    onOpenTheme={() => modalManager.open("theme")}
    onTriggerCompress={() => handleSendPrompt("/compact")}
  />
</div>
