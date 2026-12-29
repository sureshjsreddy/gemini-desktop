import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AcpErrorNotice,
  AcpSessionCapabilitiesPayload,
  ApprovalMode,
  CliModelInfo,
  ContextUsageStats,
  ContinuationResult,
  DynamicAcpCommand,
  Session,
  SessionStreamState,
  ToolCallPayload,
  ToolPermissionPayload,
  TurnUsageStats,
  Workspace,
} from "#lib/types.ts";
import { parseAcpErrorNotice } from "#lib/utils/acpErrors.ts";
import { mergeContextUsage, mergeTurnUsage } from "#lib/utils/contextUsage.ts";
import { notifyBackgroundTaskComplete } from "#lib/utils/notifications.ts";
import { enqueueToolPermission, shouldAutoApproveInAutoEdit } from "#lib/utils/permissionDiffs.ts";
import {
  beginThinkingSegment,
  normalizeAcpPlanEntries,
  pauseThinkingSegment,
} from "#lib/utils/toolSteps.ts";

export interface AcpBridgeDeps {
  getStreamStates: () => Record<string, SessionStreamState>;
  syncStreamStates: () => void;
  getSessions: () => Session[];
  getWorkspaces: () => Workspace[];
  getActiveWorkspace: () => Workspace | null;
  setActiveWorkspace: (workspace: Workspace) => void;
  getActiveSessionId: () => string | null;
  getApprovalMode: () => ApprovalMode;
  getSessionContextUsage: (sessionId: string) => ContextUsageStats | undefined;
  setSessionContextUsage: (sessionId: string, stats: ContextUsageStats) => void;
  setDynamicCommands: (commands: DynamicAcpCommand[]) => void;
  setSessionErrorNotice: (sessionId: string, notice: AcpErrorNotice) => void;
  setSessionResetNotice: (sessionId: string, message: string) => void;
  updateSessionTitle: (sessionId: string, title: string) => void;
  onSessionCapabilities?: (payload: AcpSessionCapabilitiesPayload, models: CliModelInfo[]) => void;
  onStreamFinished: (sessionId: string) => void;
  onWorkspaceMutated: () => void;
  onContinuationSession: (res: ContinuationResult) => void;
  onDebugDoctorHotkey: () => void;
}

const MUTATING_TOOL_KEYWORDS = ["write", "edit", "patch", "create", "delete", "terminal"];

function ensureStreamState(
  states: Record<string, SessionStreamState>,
  sessionId: string,
  extra?: Partial<SessionStreamState>
): SessionStreamState {
  if (!states[sessionId]) {
    states[sessionId] = {
      streamingText: "",
      isStreaming: true,
      toolPermission: null,
      ...extra,
    };
  }
  return states[sessionId];
}

function resolveFallbackSessionId(
  states: Record<string, SessionStreamState>,
  activeSessionId: string | null,
  explicitSessionId?: string
): string | null {
  return (
    explicitSessionId ||
    (activeSessionId && states[activeSessionId]?.isStreaming
      ? activeSessionId
      : Object.keys(states).find((id) => states[id]?.isStreaming)) ||
    activeSessionId
  );
}

function normalizeApprovalMode(mode: string): ApprovalMode {
  if (mode === "autoEdit" || mode === "accept-edits") return "auto_edit";
  if (mode === "auto") return "auto";
  if (mode === "yolo") return "yolo";
  if (mode === "plan") return "plan";
  return "default";
}

export function createAcpEventBridge(deps: AcpBridgeDeps): {
  start: () => Promise<void>;
  dispose: () => void;
} {
  let disposed = false;
  const unlisteners: UnlistenFn[] = [];

  async function register<T>(event: string, handler: (payload: T) => void | Promise<void>) {
    const unlisten = await listen<T>(event, (ev) => handler(ev.payload));
    if (disposed) {
      unlisten();
      return;
    }
    unlisteners.push(unlisten);
  }

  async function registerOptional<T>(
    event: string,
    handler: (payload: T) => void | Promise<void>,
    warnLabel: string
  ) {
    try {
      await register<T>(event, handler);
    } catch (e) {
      console.warn(warnLabel, e);
    }
  }

  return {
    async start() {
      await register<{ sessionId?: string; messageId?: string }>(
        "acp-message-id",
        (payload) => {
          const sid = payload?.sessionId;
          const mid = payload?.messageId?.trim();
          if (!sid || !mid) return;
          const streamStates = deps.getStreamStates();
          const state = ensureStreamState(streamStates, sid);
          state.acpMessageId = mid;
        }
      );

      await register<{ session_id: string; delta: string; is_done: boolean; reset?: boolean }>(
        "acp-chunk",
        (payload) => {
          const { session_id, delta, is_done, reset } = payload;
          if (!session_id) return;

          const streamStates = deps.getStreamStates();
          const state = ensureStreamState(streamStates, session_id);

          // When a turn is canceled due to mid-flight steering, ignore ONLY the cancellation completion event
          if (state.isSteering && is_done) {
            const isCancellation =
              (delta || "").includes("*(Prompt cancelled)*") ||
              (state.streamingText || "").includes("*(Prompt cancelled)*");
            if (isCancellation) {
              state.isSteering = false;
              state.isStreaming = true;
              return;
            }
            state.isSteering = false;
          }

          let cleanDelta = delta || "";
          if (
            cleanDelta.includes("*(Prompt cancelled)*") &&
            (state.steeringHints?.length || state.isSteering)
          ) {
            cleanDelta = "";
          }
          if (cleanDelta.includes("[MODE_UPDATE]")) {
            cleanDelta = cleanDelta.replace(/\[MODE_UPDATE\]\s*[a-zA-Z0-9_]*/g, "");
          }

          if (reset) {
            Object.assign(state, pauseThinkingSegment(state, Date.now()));
            state.streamingText = cleanDelta;
            state.retryNotice = undefined;
          } else if (cleanDelta) {
            Object.assign(state, pauseThinkingSegment(state, Date.now()));
            state.retryNotice = undefined;
            const current = state.streamingText;
            if (!current || cleanDelta.startsWith(current)) {
              state.streamingText = cleanDelta;
            } else if (!(is_done && current.endsWith(cleanDelta))) {
              // Append incremental chunks unconditionally while ignoring duplicate final echoes on turn end.
              state.streamingText += cleanDelta;
            }
          }
          state.isStreaming = !is_done;

          if (is_done) {
            deps.onStreamFinished(session_id);
          }
        }
      );

      await register<{ sessionId?: string; mode?: string }>("acp-mode-update", (payload) => {
        const mode = payload?.mode;
        const activeWorkspace = deps.getActiveWorkspace();
        if (mode && activeWorkspace) {
          const normalizedMode = normalizeApprovalMode(mode);
          if (activeWorkspace.approval_mode !== normalizedMode) {
            deps.setActiveWorkspace({ ...activeWorkspace, approval_mode: normalizedMode });
          }
        }
      });

      await register<ToolPermissionPayload>("acp-tool-permission", async (payload) => {
        const sessionId = payload.session_id;
        const toolNameLower = (payload.tool_name || "").toLowerCase();
        const isAskQuestion =
          toolNameLower.includes("askquestion") ||
          toolNameLower.includes("ask_question") ||
          (Array.isArray(payload.questions) && payload.questions.length > 0);

        const targetSession = deps.getSessions().find((s) => s.id === sessionId);
        const targetWorkspace = targetSession
          ? deps.getWorkspaces().find((w) => w.id === targetSession.workspace_id)
          : deps.getActiveWorkspace();
        const targetApprovalMode: ApprovalMode =
          targetWorkspace?.approval_mode || deps.getApprovalMode() || "default";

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

        if (sessionId) {
          const streamStates = deps.getStreamStates();
          const state = ensureStreamState(streamStates, sessionId, { toolPermissionQueue: [] });
          const existingQueue =
            state.toolPermissionQueue || (state.toolPermission ? [state.toolPermission] : []);
          const nextQueue = enqueueToolPermission(existingQueue, payload, isAskQuestion);
          state.toolPermissionQueue = nextQueue;
          state.toolPermission = nextQueue[0];
          deps.syncStreamStates();
          notifyBackgroundTaskComplete(
            isAskQuestion ? "Agent Question" : "Action Required",
            isAskQuestion
              ? `Agent has a question: ${payload.title || payload.tool_name}`
              : `Agent is requesting permission for: ${payload.tool_name || "Tool execution"}`
          );
        }
      });

      await register<ToolCallPayload>("acp-tool-call", (payload) => {
        const sessionId = payload.session_id;
        if (!sessionId) return;

        const streamStates = deps.getStreamStates();
        const state = ensureStreamState(streamStates, sessionId, { toolCalls: [] });
        if (!state.toolCalls) state.toolCalls = [];

        const list = state.toolCalls;
        let existingIdx = -1;
        if (payload.tool_call_id && payload.tool_call_id !== "tool") {
          existingIdx = list.findIndex((t) => t.id === payload.tool_call_id);
        }
        if (existingIdx < 0 && (payload.status === "completed" || payload.status === "failed")) {
          existingIdx = list.findLastIndex(
            (t) => t.status === "in_progress" || t.status === "pending"
          );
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
            parameters: payload.parameters ?? prev.parameters,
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
        state.toolCalls = [...list];
        Object.assign(state, pauseThinkingSegment(state, now));
        state.retryNotice = undefined;
        deps.syncStreamStates();

        if (payload.status === "completed") {
          const tName = (payload.tool_name || payload.title || "").toLowerCase();
          if (MUTATING_TOOL_KEYWORDS.some((kw) => tName.includes(kw))) {
            deps.onWorkspaceMutated();
          }
        }
      });

      await register<any>("acp-error", (payload) => {
        const friendlyMsg =
          payload?.friendlyMessage ||
          payload?.error?.message ||
          payload?.message ||
          JSON.stringify(payload || "");
        const streamStates = deps.getStreamStates();
        const targetSid = resolveFallbackSessionId(
          streamStates,
          deps.getActiveSessionId(),
          payload?.sessionId || payload?.session_id
        );

        if (String(friendlyMsg).toLowerCase().includes("cancel")) {
          console.warn("Ignored cancellation signal:", payload);
          if (targetSid) {
            deps.onStreamFinished(targetSid);
          }
          return;
        }
        console.error("ACP Error:", payload);
        if (targetSid) {
          const notice = parseAcpErrorNotice(payload);
          deps.setSessionErrorNotice(targetSid, notice);
          if (streamStates[targetSid]) {
            streamStates[targetSid].errorNotice = notice;
            streamStates[targetSid].streamingText += `\n\n> ⚠️ **Error:** ${friendlyMsg}`;
          }
          deps.onStreamFinished(targetSid);
        }
      });

      await register<string>("acp-stderr", (line) => {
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
          const streamStates = deps.getStreamStates();
          const sid = resolveFallbackSessionId(streamStates, deps.getActiveSessionId());
          if (sid && streamStates[sid] && streamStates[sid].isStreaming) {
            const secondsMatch = line.match(
              /(?:cooling down for|cooldown:?|wait(?:ing)? for|in)\s*(\d+)\s*s/i
            );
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

      await register<{ sessionId?: string; commands?: DynamicAcpCommand[] }>(
        "acp-available-commands",
        (payload) => {
          if (Array.isArray(payload?.commands)) {
            deps.setDynamicCommands(payload.commands);
          }
        }
      );

      await registerOptional<AcpSessionCapabilitiesPayload>(
        "acp-session-capabilities",
        (payload) => {
          if (!payload || !deps.onSessionCapabilities) return;
          const rawModels = Array.isArray(payload.models?.availableModels)
            ? payload.models.availableModels
            : [];
          const seen = new Set<string>();
          const currentId = payload.models?.currentModelId?.trim();
          const normalized: CliModelInfo[] = [];
          for (const item of rawModels) {
            const id = (item.modelId || item.id || "").trim();
            if (!id || seen.has(id)) continue;
            seen.add(id);
            normalized.push({
              id,
              name: item.name?.trim() || undefined,
              description: item.description?.trim() || undefined,
              is_default: currentId ? id === currentId : undefined,
            });
          }
          deps.onSessionCapabilities(payload, normalized);
        },
        "Failed to handle acp-session-capabilities"
      );

      await register<{ sessionId: string; delta: string }>("acp-thought-chunk", (payload) => {
        const sid = payload?.sessionId;
        const delta = payload?.delta;
        if (!sid || !delta) return;
        const streamStates = deps.getStreamStates();
        const state = ensureStreamState(streamStates, sid);
        state.retryNotice = undefined;
        Object.assign(state, beginThinkingSegment(state, Date.now()));
        state.thoughtText = (state.thoughtText || "") + delta;
        deps.syncStreamStates();
      });

      await register<{ sessionId: string; message: string }>("acp-retry-notice", (payload) => {
        const sid = payload?.sessionId;
        const msg = payload?.message?.trim();
        if (!sid || !msg) return;
        const streamStates = deps.getStreamStates();
        const state = ensureStreamState(streamStates, sid);
        state.retryNotice = msg;
        deps.syncStreamStates();
      });

      await register<{
        sessionId: string;
        usedTokens: number;
        contextWindow: number;
        percentage: number;
      }>("acp-usage-update", (payload) => {
        const sid = payload?.sessionId;
        if (!sid) return;
        const stats = mergeContextUsage(deps.getSessionContextUsage(sid), payload);
        deps.setSessionContextUsage(sid, stats);
        const streamStates = deps.getStreamStates();
        if (streamStates[sid]) {
          streamStates[sid].contextUsage = stats;
        }
      });

      await register<{
        sessionId: string;
        inputTokens: number;
        outputTokens: number;
        cachedReadTokens?: number;
        thoughtTokens?: number;
        totalTokens: number;
      }>("acp-turn-usage", (payload) => {
        const sid = payload?.sessionId;
        if (!sid) return;
        const turnUsage: TurnUsageStats = {
          inputTokens: payload.inputTokens || 0,
          outputTokens: payload.outputTokens || 0,
          cachedReadTokens: payload.cachedReadTokens || 0,
          thoughtTokens: payload.thoughtTokens || 0,
          totalTokens: payload.totalTokens || 0,
        };
        const stats = mergeTurnUsage(deps.getSessionContextUsage(sid), turnUsage);
        deps.setSessionContextUsage(sid, stats);
        const streamStates = deps.getStreamStates();
        if (streamStates[sid]) {
          streamStates[sid].contextUsage = stats;
        }
      });

      await register<{ sessionId: string; title?: string }>(
        "acp-session-info-update",
        (payload) => {
          const sid = payload?.sessionId;
          const newTitle = payload?.title?.trim();
          if (!sid || !newTitle) return;
          deps.updateSessionTitle(sid, newTitle);
        }
      );

      await register<{ sessionId: string; entries?: any[] }>("acp-plan-update", (payload) => {
        const sid = payload?.sessionId;
        if (!sid) return;
        const normalized = normalizeAcpPlanEntries(payload?.entries);
        const streamStates = deps.getStreamStates();
        if (normalized.length > 0 && streamStates[sid]) {
          streamStates[sid].planSteps = normalized;
          deps.syncStreamStates();
        }
      });

      await register<{
        sessionId: string;
        reason?: string;
        seededHistory?: boolean;
        message?: string;
      }>("acp-session-reset", (payload) => {
        const sid = payload?.sessionId;
        const msg = payload?.message?.trim();
        if (!sid || !msg) return;
        deps.setSessionResetNotice(sid, msg);
      });

      await registerOptional<{ sessionId: string; stopReason: string }>(
        "acp-session-limit-reached",
        async (payload) => {
          const exhaustedId = payload?.sessionId;
          if (!exhaustedId) return;
          try {
            const res = await invoke<ContinuationResult>("create_continuation_session", {
              exhaustedSessionId: exhaustedId,
              workspacePath: deps.getActiveWorkspace()?.path,
            });
            deps.onContinuationSession(res);
            await invoke("show_toast_notification", {
              title: "Context Ceiling Reached (1M Tokens)",
              body: `Seamlessly continued "${res.newSession.title}" with summarized state.`,
            }).catch(() => {});
          } catch (err) {
            console.error("Failed to automatically continue session", err);
          }
        },
        "Could not setup acp-session-limit-reached listener:"
      );

      await registerOptional<unknown>(
        "instant-debug-doctor",
        () => deps.onDebugDoctorHotkey(),
        "Could not setup instant-debug-doctor event listener:"
      );
    },

    dispose() {
      disposed = true;
      while (unlisteners.length > 0) {
        const unlisten = unlisteners.pop();
        if (unlisten) unlisten();
      }
    },
  };
}
