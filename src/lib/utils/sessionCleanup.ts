/**
 * Pure session-scoped state cleanup utilities.
 * Zero framework or Tauri imports so Node unit tests can import directly.
 */

export interface SessionStateMaps<
  TPending = unknown,
  TUsage = unknown,
  TReset = unknown,
  TError = unknown,
  TQueue = unknown,
  TStream = unknown,
  TThought = unknown,
  TMilestone = unknown,
> {
  pendingUserMessages: Record<string, TPending>;
  sessionContextUsage: Record<string, TUsage>;
  sessionResetNotices: Record<string, TReset>;
  sessionErrorNotices: Record<string, TError>;
  sessionQueuedPrompts: Record<string, TQueue>;
  streamStates: Record<string, TStream>;
  messageThoughts: Record<string, TThought>;
  messageMilestones: Record<string, TMilestone>;
}

/**
 * Returns a shallow copy of `record` omitting every key in `keys`.
 * Returns the original object reference when no keys matched to avoid unnecessary state updates.
 */
export function omitKeys<T>(
  record: Record<string, T>,
  keys: Iterable<string>
): Record<string, T> {
  const toRemove = keys instanceof Set ? keys : new Set(keys);
  if (toRemove.size === 0) return record;

  let changed = false;
  const next: Record<string, T> = {};
  for (const [key, value] of Object.entries(record)) {
    if (toRemove.has(key)) {
      changed = true;
      continue;
    }
    next[key] = value;
  }
  return changed ? next : record;
}

/**
 * Prunes all per-session and per-message frontend state maps when a session is deleted.
 */
export function pruneSessionRecords<
  TPending,
  TUsage,
  TReset,
  TError,
  TQueue,
  TStream,
  TThought,
  TMilestone,
>(
  maps: SessionStateMaps<
    TPending,
    TUsage,
    TReset,
    TError,
    TQueue,
    TStream,
    TThought,
    TMilestone
  >,
  sessionId: string,
  messageIds: Iterable<string> = []
): SessionStateMaps<
  TPending,
  TUsage,
  TReset,
  TError,
  TQueue,
  TStream,
  TThought,
  TMilestone
> {
  const sessionKeys = [sessionId];
  const msgKeys = messageIds instanceof Set ? messageIds : new Set(messageIds);

  return {
    pendingUserMessages: omitKeys(maps.pendingUserMessages, sessionKeys),
    sessionContextUsage: omitKeys(maps.sessionContextUsage, sessionKeys),
    sessionResetNotices: omitKeys(maps.sessionResetNotices, sessionKeys),
    sessionErrorNotices: omitKeys(maps.sessionErrorNotices, sessionKeys),
    sessionQueuedPrompts: omitKeys(maps.sessionQueuedPrompts, sessionKeys),
    streamStates: omitKeys(maps.streamStates, sessionKeys),
    messageThoughts: omitKeys(maps.messageThoughts, msgKeys),
    messageMilestones: omitKeys(maps.messageMilestones, msgKeys),
  };
}

export function getSessionMilestoneStorageKey(sessionId: string): string {
  return `gemini_msg_milestones_${sessionId}`;
}

export function clearLocalSessionMilestones(
  sessionId: string,
  storage: Pick<Storage, "removeItem"> | null | undefined =
    typeof localStorage !== "undefined" ? localStorage : null
): void {
  if (!storage) return;
  try {
    storage.removeItem(getSessionMilestoneStorageKey(sessionId));
  } catch {
    // Ignore storage access errors during session cleanup
  }
}
