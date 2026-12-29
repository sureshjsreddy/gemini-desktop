<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import type {
    Workspace,
    Session,
    Message,
    PromptTemplate,
    SearchResult,
    GeminiEnvStatus,
    WorkspaceFileEntry,
    CliModelInfo,
    UpdateInfo,
    ApprovalMode,
    SessionStreamState,
    CliEngine,
    AttachmentItem,
    DynamicAcpCommand,
    ContextUsageStats,
    QueuedPromptItem,
    TurnMilestoneStep,
    AcpErrorNotice,
  } from "#lib/types.ts";
  import { finalizeThinkingDurationMs } from "#lib/utils/toolSteps.ts";
  import { notifyBackgroundTaskComplete, setupNotificationActionListener } from "#lib/utils/notifications.ts";
  import { pruneSessionRecords, clearLocalSessionMilestones } from "#lib/utils/sessionCleanup.ts";
  import Sidebar from "#lib/components/Sidebar.svelte";
  import ChatView from "#lib/components/ChatView.svelte";
  import SolutionExplorer from "#lib/components/SolutionExplorer.svelte";
  import UpdateNotificationBanner from "#lib/components/UpdateNotificationBanner.svelte";
  import { themeManager } from "#lib/theme.svelte.ts";
  import { dialogManager } from "#lib/dialog.svelte.ts";
  import { modalManager } from "#lib/modal.svelte.ts";
  import { engineStore } from "#lib/stores/engineStore.svelte.ts";
  import { debugDoctorStore } from "#lib/stores/debugDoctorStore.svelte.ts";
  import { createAcpEventBridge } from "#lib/stores/acpBridge.ts";
  import { getAppVersion, APP_VERSION_FALLBACK } from "#lib/version.ts";
  import {
    hasAlternateModelFamily,
    resolveDualEngineSlashPromptExpansion,
    parseSlashModelCommand,
    sanitizeModelForEngine,
    saveRememberedWorkspaceModel,
    shouldAutoTitleFromPrompt,
  } from "#lib/utils/engineModels.ts";
  import { formatAttachmentFallbackLabel } from "#lib/utils/mentionFilter.ts";

  const LAST_WORKSPACE_KEY = "gemini_desktop_last_workspace_id";

  // Reactive State (Svelte 5 Runes)
  let appVersion = $state(APP_VERSION_FALLBACK);
  let activeEngine = $derived<CliEngine>(engineStore.activeEngine);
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

  let sessionResetNotices = $state<Record<string, string>>({});
  let sessionErrorNotices = $state<Record<string, AcpErrorNotice>>({});
  let manuallyRenamedSessionIds = $state<Set<string>>(new Set());
  let rewindTargetMessageId = $state<string | null>(null);

  const acpBridge = createAcpEventBridge({
    getStreamStates: () => streamStates,
    syncStreamStates: () => {
      streamStates = { ...streamStates };
    },
    getSessions: () => sessions,
    getWorkspaces: () => workspaces,
    getActiveWorkspace: () => activeWorkspace,
    setActiveWorkspace: (ws) => {
      activeWorkspace = ws;
    },
    getActiveSessionId: () => activeSessionId,
    getApprovalMode: () => approvalMode,
    getSessionContextUsage: (sid) => sessionContextUsage[sid],
    setSessionContextUsage: (sid, stats) => {
      sessionContextUsage[sid] = stats;
      sessionContextUsage = { ...sessionContextUsage };
    },
    setDynamicCommands: (cmds) => {
      dynamicCommands = cmds;
    },
    setSessionErrorNotice: (sid, notice) => {
      sessionErrorNotices = { ...sessionErrorNotices, [sid]: notice };
    },
    setSessionResetNotice: (sid, msg) => {
      sessionResetNotices = { ...sessionResetNotices, [sid]: msg };
    },
    updateSessionTitle: (sid, title) => {
      if (manuallyRenamedSessionIds.has(sid)) return;
      sessions = sessions.map((s) => (s.id === sid ? { ...s, title } : s));
    },
    onSessionCapabilities: (_payload, acpModels) => {
      if (acpModels.length > 0 && typeof window !== "undefined") {
        try {
          const cacheKey = `gemini_desktop_discovered_models_${activeEngine}`;
          const existingRaw = localStorage.getItem(cacheKey);
          const existing: CliModelInfo[] = existingRaw ? JSON.parse(existingRaw) : [];
          const byId = new Map<string, CliModelInfo>();
          if (Array.isArray(existing)) {
            for (const m of existing) {
              if (m?.id) byId.set(m.id, m);
            }
          }
          for (const m of acpModels) {
            const prev = byId.get(m.id);
            byId.set(m.id, {
              ...prev,
              ...m,
              input_token_limit: prev?.input_token_limit,
              output_token_limit: prev?.output_token_limit,
            });
          }
          localStorage.setItem(cacheKey, JSON.stringify(Array.from(byId.values())));
        } catch {
          // Ignore storage cache errors
        }
      }
    },
    onStreamFinished: (sid) => finishStreamingForSession(sid),
    onWorkspaceMutated: () => {
      solutionExplorerRef?.refreshGitStatus();
      solutionExplorerRef?.refreshTree(true);
    },
    onContinuationSession: (res) => {
      sessions = [res.newSession, ...sessions];
      activeSessionId = res.newSession.id;
      messages = [res.continuationMessage];
    },
    onDebugDoctorHotkey: () => debugDoctorStore.checkClipboard(true, activeWorkspace?.path),
  });

  async function refreshActiveEngine() {
    try {
      await engineStore.refresh();
      if (engineStore.envStatus) {
        envStatus = engineStore.envStatus;
      }
    } catch (e) {
      console.warn("Could not fetch active CLI engine:", e);
    }
  }

  async function handleSwitchEngine(eng: CliEngine) {
    try {
      await engineStore.switchEngine(eng);
      if (engineStore.envStatus) {
        envStatus = engineStore.envStatus;
      }
    } catch (err) {
      console.error("Failed to switch engine:", err);
    }
  }

  onMount(async () => {
    // 0. Initialize theme & dynamic app version, and kick off engine/prompts concurrently
    themeManager.init();
    setupNotificationActionListener();
    getAppVersion().then((ver) => {
      if (ver) appVersion = ver;
    });
    const engineReady = refreshActiveEngine();
    const promptsPromise = invoke<PromptTemplate[]>("get_prompts").catch((e) => {
      console.error("Failed to load prompt templates:", e);
      return [] as PromptTemplate[];
    });

    // 1. Load Workspaces (without blocking first workspace paint on CLI env probes)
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

    const [, loadedPrompts] = await Promise.all([engineReady, promptsPromise]);
    promptTemplates = loadedPrompts;

    // 4. Listen to Tauri backend ACP events & Debug Doctor hotkeys
    await acpBridge.start();
    window.addEventListener("focus", handleWindowFocus);

    window.addEventListener("keydown", handleGlobalShortcuts);
    window.addEventListener("message", handleVsMessage);

    // 5. Check for updates on WinGet in the background (3s delay)
    setTimeout(() => {
      handleCheckUpdate(false);
    }, 3000);
  });

  let lastWindowFocusAt = 0;
  const WINDOW_FOCUS_COOLDOWN_MS = 1500;

  function handleWindowFocus() {
    const now = Date.now();
    if (now - lastWindowFocusAt < WINDOW_FOCUS_COOLDOWN_MS) {
      return;
    }
    lastWindowFocusAt = now;
    debugDoctorStore.checkClipboard(false, activeWorkspace?.path);
    solutionExplorerRef?.refreshGitStatus();
    solutionExplorerRef?.refreshTree(true);
  }

  function handleDiagnoseDebugError(prompt: string) {
    debugDoctorStore.clear();
    handleSendPrompt(prompt);
  }

  function handlePrefillDebugError(prompt: string) {
    debugDoctorStore.clear();
    window.dispatchEvent(new CustomEvent("gemini-prefill-prompt", { detail: prompt }));
  }

  function handleDismissDebugError() {
    debugDoctorStore.dismiss();
  }

  function handleVsMessage(event: MessageEvent) {
    const msg = event?.data;
    if (!msg || msg.type !== "event") return;
    if (msg.event === "vs-context-action" && msg.payload) {
      const payload = msg.payload;
      if (payload.action === "auto_prompt" && payload.prompt) {
        handleSendPrompt(payload.prompt);
      } else if (payload.action === "selection_context" && payload.context) {
        const note = debugDoctorStore.formatVsSelectionPrompt(payload.context);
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
    acpBridge.dispose();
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
      debugDoctorStore.checkClipboard(true, activeWorkspace?.path);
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
    await Promise.all([
      loadSessionsForWorkspace(ws.id),
      loadWorkspaceFiles(ws.id),
    ]);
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
    const nextRenamed = new Set(manuallyRenamedSessionIds);
    nextRenamed.add(session.id);
    manuallyRenamedSessionIds = nextRenamed;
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

    const sessionMessageIds =
      activeSessionId === session.id
        ? messages.map((m) => m.id)
        : (await invoke<Message[]>("get_messages", { sessionId: session.id }).catch(() => [])).map((m) => m.id);

    await invoke("delete_session", { sessionId: session.id });

    const cleaned = pruneSessionRecords(
      {
        pendingUserMessages,
        sessionContextUsage,
        sessionResetNotices,
        sessionErrorNotices,
        sessionQueuedPrompts,
        streamStates,
        messageThoughts,
        messageMilestones,
      },
      session.id,
      sessionMessageIds
    );
    pendingUserMessages = cleaned.pendingUserMessages;
    sessionContextUsage = cleaned.sessionContextUsage;
    sessionResetNotices = cleaned.sessionResetNotices;
    sessionErrorNotices = cleaned.sessionErrorNotices;
    sessionQueuedPrompts = cleaned.sessionQueuedPrompts;
    streamStates = cleaned.streamStates;
    messageThoughts = cleaned.messageThoughts;
    messageMilestones = cleaned.messageMilestones;
    clearLocalSessionMilestones(session.id);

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
      displayText:
        prompt.trim().split("\n")[0] || formatAttachmentFallbackLabel(attachmentsList),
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

    const trimmedPrompt = prompt.trim();
    const lowerPrompt = trimmedPrompt.toLowerCase();
    const parsedModelCmd = parseSlashModelCommand(trimmedPrompt);

    if (parsedModelCmd?.invalidReason) {
      await dialogManager.alert(parsedModelCmd.invalidReason, "Switch Model (/model)");
      return;
    }

    let targetSession = activeSession;
    if (!targetSession) {
      targetSession = await handleNewSession();
    }
    if (!targetSession) return;

    const targetSessionId = targetSession.id;
    const targetWorkspaceId = activeWorkspace.id;
    const targetModel = activeWorkspace.model;
    const now = new Date().toISOString();

    if (parsedModelCmd?.requestedModel) {
      const requested = parsedModelCmd.requestedModel;
      const sanitized = sanitizeModelForEngine(requested, activeEngine);
      const updatedWs: Workspace = { ...activeWorkspace, model: sanitized };
      await invoke("save_workspace", { workspace: updatedWs });
      workspaces = await invoke<Workspace[]>("get_workspaces");
      activeWorkspace = updatedWs;
      saveRememberedWorkspaceModel(updatedWs.id, activeEngine, sanitized);

      if (sanitized === "auto") {
        await invoke("restart_gemini_session").catch(() => {});
      } else {
        await invoke("set_active_session_model", {
          sessionId: targetSessionId,
          model: sanitized,
        }).catch((e) => console.warn("Failed to set ACP session model:", e));
      }

      const fallbackSuffix =
        sanitized === "auto" && requested.toLowerCase() !== "auto"
          ? ` (\`${requested}\` is not native to ${engineStore.getDescriptor(activeEngine).shortName}; fell back to \`auto\`)`
          : "";
      const confirmMsg: Message = {
        id: "msg-" + (typeof crypto !== "undefined" && crypto.randomUUID ? crypto.randomUUID() : (Date.now() + "-" + Math.random().toString(36).slice(2))),
        session_id: targetSessionId,
        role: "assistant",
        content: `Model switched to \`${sanitized}\`${fallbackSuffix} for workspace **${updatedWs.name}**.`,
        token_count: 0,
        created_at: now,
      };
      await invoke("save_message", { msg: confirmMsg });
      if (activeSessionId === targetSessionId) {
        messages = [...messages, confirmMsg];
      }
      return;
    }

    // Synchronously update session title in both Sidebar (sessions) and Header (derived activeSession)
    // before any async IPC call so switching chats during streaming never reverts the name.
    let summaryToPersist: string | null = null;
    if (
      !targetSession.title ||
      targetSession.title === "New Conversation" ||
      targetSession.title === "New Chat"
    ) {
      const hasAttachments = Boolean(attachmentsList && attachmentsList.length > 0);
      if (shouldAutoTitleFromPrompt(trimmedPrompt, hasAttachments)) {
        const cleanPrompt = trimmedPrompt.replace(/\s+/g, " ");
        const fallbackTitle =
          attachmentsList?.find((a) => a.name?.trim())?.name?.trim() ||
          formatAttachmentFallbackLabel(attachmentsList);
        const baseTitle = cleanPrompt || fallbackTitle;
        if (baseTitle) {
          const summary = baseTitle.substring(0, 32) + (baseTitle.length > 32 ? "..." : "");
          summaryToPersist = summary;
          sessions = sessions.map((s) =>
            s.id === targetSessionId ? { ...s, title: summary, updated_at: now } : s
          );
        }
      }
    }

    // Intercept slash commands like /compress, /compact, /tools, /plugins, /model over ACP
    const isCompressionCommand =
      lowerPrompt === "/compress" ||
      lowerPrompt === "/compact";
    const isToolsCommand = lowerPrompt === "/tools";
    const isPluginsCommand = lowerPrompt === "/plugins";
    const isModelCommand = parsedModelCmd !== null && !parsedModelCmd.requestedModel;

    const dualEngineExpanded = resolveDualEngineSlashPromptExpansion(trimmedPrompt, activeEngine);

    let promptToSend = prompt;
    let displayPrompt = prompt || formatAttachmentFallbackLabel(attachmentsList);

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
    } else if (dualEngineExpanded) {
      promptToSend = dualEngineExpanded;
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
      acp_message_id: stream.acpMessageId || undefined,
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
      if (!allowed && answer?.trim() && activeSessionId) {
        // ACP `cancelled` outcomes drop free-form text, so queue the user's amendment note as the follow-up message.
        handleQueuePrompt(`Rejected edit — please amend:\n${answer.trim()}`);
      }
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
    const oldAgent = activeWorkspace?.agent_name;
    await invoke("save_workspace", { workspace: ws });
    workspaces = await invoke<Workspace[]>("get_workspaces");
    if (isNew || switchToWorkspace) {
      await selectWorkspace(ws);
    } else if (activeWorkspace?.id === ws.id) {
      activeWorkspace = ws;
      await loadWorkspaceFiles(ws.id);
      if (oldMode !== ws.approval_mode || (oldAgent || "") !== (ws.agent_name || "")) {
        const anyStreaming = Object.values(streamStates).some((s) => s.isStreaming);
        if (!anyStreaming) {
          try {
            await invoke("restart_gemini_session");
          } catch (e) {
            console.warn("Failed to reset session on mode/agent switch:", e);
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
    onOpenAgentsModal={() => modalManager.open("agents")}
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
      activeDebugError={debugDoctorStore.activeError}
      activeFileSnippet={debugDoctorStore.activeFileSnippet}
      onDiagnoseDebugError={handleDiagnoseDebugError}
      onPrefillDebugError={handlePrefillDebugError}
      onDismissDebugError={handleDismissDebugError}
      onTriggerDebugDoctor={() => debugDoctorStore.checkClipboard(true, activeWorkspace?.path)}
      onDebugErrorDetected={(err) => debugDoctorStore.loadError(err, activeWorkspace?.path)}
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
      onOpenTemplatesModal={() => modalManager.open("templates")}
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
      hasAlternateModelFamily={hasAlternateModelFamily(
        engineStore.activeDescriptor.modelGroups,
        activeWorkspace?.model
      )}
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
    {#if modalManager.isOpen("rewind")}
      {#await import("#lib/components/RewindModal.svelte") then { default: RewindModal }}
        <RewindModal
          isOpen={true}
          workspace={activeWorkspace}
          session={activeSession}
          {messages}
          selectedMessageId={rewindTargetMessageId}
          onClose={() => modalManager.close()}
          onRewound={handleRewound}
        />
      {/await}
    {/if}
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

  <!-- Modals Consolidated with modalManager (lazy-loaded chunks) -->
  {#if modalManager.isOpen("search")}
    {#await import("#lib/components/SearchModal.svelte") then { default: SearchModal }}
      <SearchModal
        isOpen={true}
        onClose={() => modalManager.close()}
        onSearch={handleSearch}
        onSelectResult={async (res) => {
          const foundSession = sessions.find((s) => s.id === res.session_id);
          if (foundSession) {
            await selectSession(foundSession);
          }
        }}
      />
    {/await}
  {/if}

  {#if modalManager.isOpen("workspace")}
    {#await import("#lib/components/WorkspaceModal.svelte") then { default: WorkspaceModal }}
      <WorkspaceModal
        isOpen={true}
        {activeWorkspace}
        {workspaces}
        {activeEngine}
        onClose={() => modalManager.close()}
        onSaveWorkspace={handleSaveWorkspace}
        onDeleteWorkspace={handleDeleteWorkspace}
      />
    {/await}
  {/if}

  {#if modalManager.isOpen("templates")}
    {#await import("#lib/components/TemplatesModal.svelte") then { default: TemplatesModal }}
      <TemplatesModal
        isOpen={true}
        templates={promptTemplates}
        {activeWorkspace}
        onClose={() => modalManager.close()}
        onSelectTemplate={(prompt) => {
          handleSendPrompt(prompt);
        }}
      />
    {/await}
  {/if}

  {#if modalManager.isOpen("theme")}
    {#await import("#lib/components/ThemeModal.svelte") then { default: ThemeModal }}
      <ThemeModal
        isOpen={true}
        onClose={() => modalManager.close()}
      />
    {/await}
  {/if}

  {#if modalManager.isOpen("mcp")}
    {#await import("#lib/components/McpModal.svelte") then { default: McpModal }}
      <McpModal
        isOpen={true}
        {activeWorkspace}
        {activeEngine}
        onClose={() => modalManager.close()}
      />
    {/await}
  {/if}

  {#if modalManager.isOpen("plugins")}
    {#await import("#lib/components/PluginsModal.svelte") then { default: PluginsModal }}
      <PluginsModal
        isOpen={true}
        {activeEngine}
        {activeWorkspace}
        onClose={() => modalManager.close()}
      />
    {/await}
  {/if}

  {#if modalManager.isOpen("agents")}
    {#await import("#lib/components/AgentsModal.svelte") then { default: AgentsModal }}
      <AgentsModal
        isOpen={true}
        {activeWorkspace}
        {activeEngine}
        onClose={() => modalManager.close()}
        onSelectActiveAgent={async (agentName) => {
          if (!activeWorkspace) return;
          const updated: Workspace = { ...activeWorkspace, agent_name: agentName };
          await invoke("save_workspace", { workspace: updated });
          workspaces = await invoke<Workspace[]>("get_workspaces");
          activeWorkspace = updated;
          const anyStreaming = Object.values(streamStates).some((s) => s.isStreaming);
          if (!anyStreaming) {
            await invoke("restart_gemini_session").catch(() => {});
          }
        }}
      />
    {/await}
  {/if}

  {#if modalManager.isOpen("cli-setup")}
    {#await import("#lib/components/CliSetupModal.svelte") then { default: CliSetupModal }}
      <CliSetupModal
        isOpen={true}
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
    {/await}
  {/if}

  {#if modalManager.isOpen("cli-settings")}
    {#await import("#lib/components/CliSettingsModal.svelte") then { default: CliSettingsModal }}
      <CliSettingsModal
        isOpen={true}
        {activeWorkspace}
        onClose={() => {
          modalManager.close();
          refreshActiveEngine();
        }}
      />
    {/await}
  {/if}

  {#if modalManager.isOpen("palette")}
    {#await import("#lib/components/CommandPaletteModal.svelte") then { default: CommandPaletteModal }}
      <CommandPaletteModal
        isOpen={true}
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
        onOpenDebugDoctor={() => debugDoctorStore.checkClipboard(true, activeWorkspace?.path)}
        onOpenMcp={() => modalManager.open("mcp")}
        onOpenPlugins={() => modalManager.open("plugins")}
        onOpenAgents={() => modalManager.open("agents")}
        onOpenCliSettings={() => modalManager.open("cli-settings")}
        onOpenCliSetup={() => modalManager.open("cli-setup")}
        onOpenTheme={() => modalManager.open("theme")}
        onTriggerCompress={() => handleSendPrompt("/compact")}
      />
    {/await}
  {/if}
</div>
