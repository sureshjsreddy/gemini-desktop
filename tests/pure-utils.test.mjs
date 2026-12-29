import test from "node:test";
import assert from "node:assert/strict";

import {
  sanitizeModelForEngine,
  getEffectiveModel,
  formatContextLimitLabel,
  parseSlashModelCommand,
  supportsAcpUsageCommand,
  resolveDirectSubmitSlashCommand,
  resolveDualEngineSlashPromptExpansion,
  shouldAutoTitleFromPrompt,
  getModelFamilyKey,
  hasAlternateModelFamily,
} from "../src/lib/utils/engineModels.ts";
import { parseDebugError } from "../src/lib/utils/debugParser.ts";
import { isHiddenOrIgnored, isNodeVisible } from "../src/lib/utils/fileFilters.ts";
import { getFileIconMeta } from "../src/lib/utils/fileIcons.ts";
import {
  buildMcpPresets,
  PINNED_AKBO_CLI_VERSION,
  isAkboCliVersionOutdated,
  validateMcpHttpUrl,
  findInvalidMcpHeaders,
} from "../src/lib/utils/mcpPresets.ts";
import {
  mergeContextUsage,
  mergeTurnUsage,
  formatTokenCount,
  estimateSessionFallbackTokens,
} from "../src/lib/utils/contextUsage.ts";
import {
  normalizeWorkspaceDraft,
  isWorkspaceDraftDirty,
  suggestWorkspaceNameFromPath,
  shouldAutoSyncProfileName,
} from "../src/lib/utils/workspaceDraft.ts";
import {
  normalizeAuthDraft,
  isAuthDraftDirty,
  buildUserEnvComparison,
  evaluateConnectionDiagnostics,
  isValidVertexLocation,
} from "../src/lib/utils/cliSetup.ts";
import { resolvePromptHistoryNavigation } from "../src/lib/utils/promptHistory.ts";
import {
  normalizeAcpPlanEntries,
  extractTodoMilestonesFromToolStep,
  deriveProgressPhases,
  buildLiveWorkFocus,
  extractImpactChips,
  buildTurnReceiptSummary,
  stripToolEmojiPrefix,
  beginThinkingSegment,
  pauseThinkingSegment,
  finalizeThinkingDurationMs,
  classifyToolStep,
  extractSubagentMeta,
  resolveHumanFriendlyTitle,
} from "../src/lib/utils/toolSteps.ts";
import {
  toWorkspaceRelativeGitPath,
  buildGitStatusMaps,
  getGitStatusBadge,
  splitGitFilePath,
} from "../src/lib/utils/gitStatus.ts";
import {
  formatPermissionLocation,
  extractPermissionPreviewData,
  extractAutoReviewEscalationTrigger,
  shouldAutoApproveInAutoEdit,
  isSensitivePermissionPath,
  hasUnsafeWindowsPathSegment,
  restrictsPersistentPermissionGrant,
  enqueueToolPermission,
} from "../src/lib/utils/permissionDiffs.ts";
import {
  parseAcpErrorNotice,
  isSafeHttpsUrl,
  dedupeAdjacentQuotaWord,
} from "../src/lib/utils/acpErrors.ts";
import { resolveEffectiveTheme } from "../src/lib/utils/themeResolver.ts";
import {
  ALLOWED_MARKDOWN_URI_REGEXP,
  classifyMarkdownLink,
  extractConversationId,
  preprocessAgentEmbedTags,
  stripLatexLabels,
  transformMathSegments,
  evaluateEscEscRewind,
} from "../src/lib/utils/markdownMath.ts";
import {
  resolveWorkspaceFilePath,
  parseUnifiedDiff,
} from "../src/lib/utils/diffViewer.ts";
import {
  omitKeys,
  pruneSessionRecords,
  getSessionMilestoneStorageKey,
  clearLocalSessionMilestones,
} from "../src/lib/utils/sessionCleanup.ts";
import {
  isSafeStreamingBlockStart,
  findSafeStreamingSplitIndex,
} from "../src/lib/utils/streamingMarkdown.ts";
import {
  fuzzySubsequenceScore,
  isSafeAttachUrl,
  normalizeAttachUrl,
  truncateTerminalContext,
  buildMentionOptions,
  composePromptWithContextChips,
  formatAttachmentFallbackLabel,
  parseHighlightSnippet,
} from "../src/lib/utils/mentionFilter.ts";
import {
  evaluateAkboGate,
  resolveSuggestedSaveScope,
  estimateApproxTokensFromChars,
  buildSavePayloadFromSuggestion,
  getCachedWorkspaceSuggestions,
  setCachedWorkspaceSuggestions,
  clearCachedWorkspaceSuggestions,
} from "../src/lib/utils/agentSuggestions.ts";

test("engineModels: cross-engine sanitization & fallback labels", () => {
  assert.equal(sanitizeModelForEngine("gemini-2.5-pro", "agy"), "auto");
  assert.equal(sanitizeModelForEngine("gemini-3.8-flash", "agy"), "auto");
  assert.equal(sanitizeModelForEngine("claude-sonnet-4-6", "agy"), "claude-sonnet-4-6");

  assert.equal(sanitizeModelForEngine("claude-sonnet-4-6", "gemini"), "auto");
  assert.equal(sanitizeModelForEngine("gemini-4", "gemini"), "auto");
  assert.equal(sanitizeModelForEngine("gemini-4-argon", "gemini"), "auto");
  assert.equal(sanitizeModelForEngine("gemini-helium", "gemini"), "auto");
  assert.equal(sanitizeModelForEngine("gemini-helium-xhigh", "gemini"), "auto");
  assert.equal(sanitizeModelForEngine("gemini-helium-high", "agy"), "gemini-helium-high");
  assert.equal(getEffectiveModel("gemini-4", "gemini"), "auto (fallback)");
  assert.equal(sanitizeModelForEngine("gemini-3.8-flash", "gemini"), "gemini-3.8-flash");

  // Unknown future engine preserves custom models cleanly
  assert.equal(sanitizeModelForEngine("claude-opus-4-6", "claude"), "claude-opus-4-6");
  assert.equal(getEffectiveModel("gemini-2.5-pro", "agy"), "auto (fallback)");
  assert.equal(getEffectiveModel("auto", "gemini"), "auto");
  assert.equal(getEffectiveModel("", "agy"), "auto");
  assert.equal(getEffectiveModel("orchestrator", "agy"), "orchestrator");
  assert.equal(getEffectiveModel("orchestrator", "gemini"), "auto (fallback)");
  assert.equal(getEffectiveModel("gemini-3.8-flash", "gemini"), "gemini-3.8-flash");
  assert.equal(formatContextLimitLabel(1048576), "1049k ctx");
  assert.equal(formatContextLimitLabel(1048576, 65536), "1049k ctx · 66k out");
  assert.equal(formatContextLimitLabel(null), "");

  assert.deepEqual(parseSlashModelCommand("/model"), { isModelCommand: true, requestedModel: null });
  assert.deepEqual(parseSlashModelCommand("/model gemini-3.5-flash"), {
    isModelCommand: true,
    requestedModel: "gemini-3.5-flash",
  });
  assert.deepEqual(parseSlashModelCommand("/model set gemini-2.5-pro --persist"), {
    isModelCommand: true,
    requestedModel: "gemini-2.5-pro",
  });
  assert.ok(parseSlashModelCommand("/model bad two tokens")?.invalidReason);

  assert.equal(isValidVertexLocation("us-central1"), true);
  assert.equal(isValidVertexLocation("global"), true);
  assert.equal(isValidVertexLocation("attacker.example.com/v1"), false);
  assert.equal(isValidVertexLocation(""), false);

  // agy ACP /usage passthrough gating (1.5.31+)
  assert.equal(supportsAcpUsageCommand("agy", "1.5.31", []), true);
  assert.equal(supportsAcpUsageCommand("agy", "1.5.30", []), false);
  assert.equal(supportsAcpUsageCommand("agy", "1.5.30", [{ name: "usage" }]), true);
  assert.equal(supportsAcpUsageCommand("agy", "1.5.31", [{ name: "compact" }]), false);
  assert.equal(supportsAcpUsageCommand("gemini", "0.72.0", []), false);

  // Local modal slash command interception (never forwarded as regular chat text)
  assert.equal(resolveDirectSubmitSlashCommand("/agents", true), "agents");
  assert.equal(resolveDirectSubmitSlashCommand(" /plugins ", false), "plugins");
  assert.equal(resolveDirectSubmitSlashCommand("/mcp", false), "mcp");
  assert.equal(resolveDirectSubmitSlashCommand("/usage", false), "usage");
  assert.equal(resolveDirectSubmitSlashCommand("/usage", true), null);
  assert.equal(resolveDirectSubmitSlashCommand("/compact", true), null);
  assert.equal(resolveDirectSubmitSlashCommand("/agents explain this", true), null);
});

test("debugParser: parses stack trace error frame", () => {
  const sample = `System.NullReferenceException: Object reference not set
   at MyApp.Program.Main() in C:\\src\\Program.cs:line 42`;
  const parsed = parseDebugError(sample);
  assert.ok(parsed);
  assert.equal(parsed.fileName, "Program.cs");
  assert.equal(parsed.lineNumber, 42);
});

test("fileFilters: filters ignored and hidden paths cleanly", () => {
  assert.equal(isHiddenOrIgnored("node_modules/pkg/index.js"), true);
  assert.equal(isHiddenOrIgnored("src/.git/HEAD"), true);
  assert.equal(isHiddenOrIgnored("src/lib/types.ts"), false);
  assert.equal(isNodeVisible(".env", false), false);
  assert.equal(isNodeVisible(".env", true), true);
  assert.equal(isNodeVisible("README.md", false), true);
});

test("mcpPresets: AKBO preset pins akbo-cli@4.0.0, respects workspacePath, and flags outdated offline installs", () => {
  assert.equal(PINNED_AKBO_CLI_VERSION, "4.0.0");
  const presets = buildMcpPresets("C:\\repos\\sample-app");
  const akbo = presets.find((p) => p.id === "akbo");
  assert.ok(akbo, "akbo preset should exist");
  assert.equal(akbo.config.command, "npx");
  assert.deepEqual(akbo.config.args, ["-y", "akbo-cli@4.0.0", "mcp"]);
  assert.ok(!akbo.config.args.some((a) => a.includes("@latest") || a.includes("3.7.0") || a.includes("3.6.1") || a.includes("3.6.0") || a.includes("3.5.0") || a.includes("3.4.0") || a.includes("3.3.0")));

  assert.equal(isAkboCliVersionOutdated(null), false);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: false, localVersion: "3.7.0" }), false);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: null }), false);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: "4.0.0" }), false);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: " 4.0.0 " }), false);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: "3.7.0" }), true);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: "3.6.1" }), true);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: "3.6.0" }), true);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: "3.5.0" }), true);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: "3.4.0" }), true);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: "3.3.0" }), true);

  const fsPreset = presets.find((p) => p.id === "filesystem");
  assert.ok(fsPreset);
  assert.equal(fsPreset.config.args[2], "C:\\repos\\sample-app");

  const defaultFsPreset = buildMcpPresets().find((p) => p.id === "filesystem");
  assert.equal(defaultFsPreset?.config.args[2], "C:\\projects");
});

test("contextUsage: merges live context window updates without clobbering on zero or turn totals", () => {
  // 1. Initial turn-start notification with used=0, size=1048576
  const initial = mergeContextUsage(null, { usedTokens: 0, contextWindow: 1048576, percentage: 0 });
  assert.equal(initial.usedTokens, 0);
  assert.equal(initial.contextWindow, 1048576);

  // 2. Step completes with real context occupancy 24693
  const step1 = mergeContextUsage(initial, { usedTokens: 24693, contextWindow: 1048576 });
  assert.equal(step1.usedTokens, 24693);
  assert.equal(step1.contextWindow, 1048576);
  assert.ok(step1.percentage > 2.3 && step1.percentage < 2.4);

  // 3. Turn end reports cumulative multi-step API total (e.g. 3.8M) via mergeTurnUsage;
  // context window occupancy MUST remain 24693, never jumping to 3.8M
  const afterTurnEnd = mergeTurnUsage(step1, {
    inputTokens: 3200000,
    outputTokens: 15000,
    cachedReadTokens: 600000,
    thoughtTokens: 4000,
    totalTokens: 3815000,
  });
  assert.equal(afterTurnEnd.usedTokens, 24693);
  assert.equal(afterTurnEnd.contextWindow, 1048576);
  assert.equal(afterTurnEnd.lastTurnUsage?.totalTokens, 3815000);

  // 4. Next turn start emits used=0 placeholder; prior usedTokens (24693) and lastTurnUsage are preserved
  const turn2Start = mergeContextUsage(afterTurnEnd, { usedTokens: 0, contextWindow: 1048576 });
  assert.equal(turn2Start.usedTokens, 24693);
  assert.equal(turn2Start.contextWindow, 1048576);
  assert.equal(turn2Start.lastTurnUsage?.totalTokens, 3815000);

  // 5. Compaction reduces context window occupancy to a smaller non-zero value
  const compacted = mergeContextUsage(turn2Start, { usedTokens: 4200, contextWindow: 0 });
  assert.equal(compacted.usedTokens, 4200);
  assert.equal(compacted.contextWindow, 1048576);

  // 6. Formatting & fallback estimation
  assert.equal(formatTokenCount(3800), "3.8k");
  assert.equal(formatTokenCount(1048576), "1.0M");
  assert.equal(
    estimateSessionFallbackTokens([
      { token_count: 0, content: "Hello world!" }, // 12 chars -> 3 tokens
      { token_count: 150, content: "ignored" },
    ]),
    153
  );
});

test("workspaceDraft: normalizes fields, tracks dirty state accurately, and auto-syncs folder names", () => {
  const baseline = normalizeWorkspaceDraft({
    id: "ws-1",
    name: "gemini-desktop",
    path: "C:\\AIFiles\\gemini-desktop",
    model: "auto",
  });

  // Unchanged copy must not be dirty even if optional booleans/strings were undefined
  const untouched = normalizeWorkspaceDraft({ ...baseline, additional_dirs: undefined, sandbox_enabled: undefined });
  assert.equal(isWorkspaceDraftDirty(untouched, baseline, false), false);

  // Modifying a single option marks dirty
  assert.equal(
    isWorkspaceDraftDirty({ ...untouched, sandbox_enabled: true }, baseline, false),
    true
  );

  // New draft with empty name/path is not dirty yet; with user input is dirty
  const blankDraft = normalizeWorkspaceDraft({ id: "ws-new", name: "", path: "" });
  assert.equal(isWorkspaceDraftDirty(blankDraft, null, true), false);
  assert.equal(
    isWorkspaceDraftDirty({ ...blankDraft, path: "C:\\Projects\\api" }, null, true),
    true
  );

  // Folder name suggestion & auto-sync rules
  assert.equal(suggestWorkspaceNameFromPath("C:\\repos\\billing-service\\"), "billing-service");
  assert.equal(suggestWorkspaceNameFromPath("C:\\"), "");
  assert.equal(shouldAutoSyncProfileName("New Workspace", "", true), true);
  assert.equal(shouldAutoSyncProfileName("old-name", "old-name", true), true);
  assert.equal(shouldAutoSyncProfileName("Custom Profile", "old-name", true), false);
  assert.equal(shouldAutoSyncProfileName("New Workspace", "", false), false);
});

test("cliSetup: dirty check, User Env comparison, and engine-aware diagnostics", () => {
  const base = normalizeAuthDraft({
    authMode: "vertex_ai",
    googleCloudProject: "corp-proj-1",
    googleCloudLocation: "us-central1",
    agyAdcAuth: false,
  });
  assert.equal(isAuthDraftDirty({ ...base, googleCloudProject: " corp-proj-1 " }, base), false);
  assert.equal(isAuthDraftDirty({ ...base, googleCloudProject: "corp-proj-2" }, base), true);
  assert.equal(isAuthDraftDirty({ ...base, agyAdcAuth: true }, base), true);

  // User Env comparison highlights unsynced and mismatched vars without touching secrets
  const plan = buildUserEnvComparison(
    {
      activeEngine: "agy",
      authMode: "vertex_ai",
      googleCloudProject: "corp-proj-2",
      googleCloudLocation: "us-central1",
      agyAdcAuth: true,
    },
    [
      { name: "GOOGLE_CLOUD_PROJECT", value: "corp-proj-1", isSet: true },
      { name: "GOOGLE_CLOUD_LOCATION", value: "us-central1", isSet: true },
      { name: "GOOGLE_GENAI_USE_VERTEXAI", value: undefined, isSet: false },
      { name: "AGY_ADC_AUTH", value: undefined, isSet: false },
    ],
  );
  assert.equal(plan.hasPendingSync, true);
  assert.equal(plan.detectedUserProject, "corp-proj-1");
  assert.equal(plan.rows.find((r) => r.name === "GOOGLE_CLOUD_PROJECT")?.state, "differs");
  assert.equal(plan.rows.find((r) => r.name === "GOOGLE_CLOUD_LOCATION")?.state, "synced");
  assert.equal(plan.rows.find((r) => r.name === "AGY_ADC_AUTH")?.state, "unset_in_windows");

  // Diagnostics for agy should reflect keyring OAuth / agy model instead of gemini-3.8-flash
  const agyDiag = evaluateConnectionDiagnostics({
    activeEngine: "agy",
    effectiveEnvStatus: { installed: true, version: "1.6.0", details: "OK" },
    enginesStatus: {
      activeEngine: "agy",
      geminiInstalled: true,
      agyInstalled: true,
    },
    authMode: "vertex_ai",
    apiKey: "",
    googleCloudProject: "",
    googleAppCredentials: "",
    agyAdcAuth: false,
    gcloudStatus: null,
    testModel: "gemini-3.8-flash",
    testResult: null,
  });
  assert.equal(agyDiag.binary.status, "ok");
  assert.equal(agyDiag.auth.detail, "Antigravity OAuth (Keyring + OS System Proxy fallback)");
  assert.equal(agyDiag.model.detail, "auto (agy) (Ready)");

  // AGY_ADC_AUTH unset in Windows and unchecked must leave syncRequest.agyAdcAuth undefined
  const unsetAdcPlan = buildUserEnvComparison(
    {
      activeEngine: "agy",
      authMode: "vertex_ai",
      googleCloudProject: "my-proj",
      googleCloudLocation: "us-central1",
      agyAdcAuth: false,
      includeUseVertexFlag: false,
    },
    [],
  );
  assert.equal(unsetAdcPlan.syncRequest.agyAdcAuth, undefined);
  assert.equal(unsetAdcPlan.syncRequest.googleGenaiUseVertexai, undefined);

  // Enterprise ADC requires GCP project when agyAdcAuth=true
  const adcMissingProj = evaluateConnectionDiagnostics({
    activeEngine: "agy",
    effectiveEnvStatus: { installed: true, version: "1.6.0", details: "OK" },
    enginesStatus: { activeEngine: "agy", geminiInstalled: true, agyInstalled: true },
    authMode: "vertex_ai",
    apiKey: "",
    googleCloudProject: "",
    googleAppCredentials: "",
    agyAdcAuth: true,
    gcloudStatus: null,
    testModel: "auto",
    testResult: null,
  });
  assert.equal(adcMissingProj.auth.status, "warn");
  assert.equal(adcMissingProj.auth.detail, "Enterprise ADC (Set GCP Project)");
});

test("promptHistory: ArrowUp/ArrowDown only navigates history when starting from an empty composer", () => {
  const history = ["first prompt", "second prompt", "multi\nline prompt"];

  // Active draft text (even single line or whitespace) must NOT enter prompt history
  const withDraft = resolvePromptHistoryNavigation({
    key: "ArrowUp",
    inputPrompt: "draft in progress",
    selectionStart: 5,
    selectionEnd: 5,
    historyIndex: -1,
    promptHistory: history,
  });
  assert.equal(withDraft.handled, false);
  assert.equal(withDraft.nextHistoryIndex, -1);
  assert.equal(withDraft.nextPrompt, "draft in progress");

  const withSpaces = resolvePromptHistoryNavigation({
    key: "ArrowUp",
    inputPrompt: " ",
    selectionStart: 1,
    selectionEnd: 1,
    historyIndex: -1,
    promptHistory: history,
  });
  assert.equal(withSpaces.handled, false);

  // Empty composer enters history cleanly on ArrowUp
  const enter = resolvePromptHistoryNavigation({
    key: "ArrowUp",
    inputPrompt: "",
    selectionStart: 0,
    selectionEnd: 0,
    historyIndex: -1,
    promptHistory: history,
  });
  assert.equal(enter.handled, true);
  assert.equal(enter.nextHistoryIndex, 0);
  assert.equal(enter.nextPrompt, "multi\nline prompt");

  // On line 2 of recalled multi-line prompt, ArrowUp lets cursor move up inside the prompt first
  const insideMultiLine = resolvePromptHistoryNavigation({
    key: "ArrowUp",
    inputPrompt: enter.nextPrompt,
    selectionStart: enter.nextPrompt.length,
    selectionEnd: enter.nextPrompt.length,
    historyIndex: 0,
    promptHistory: history,
  });
  assert.equal(insideMultiLine.handled, false);

  // Once cursor is on line 1, ArrowUp moves to older entry
  const stepOlder = resolvePromptHistoryNavigation({
    key: "ArrowUp",
    inputPrompt: enter.nextPrompt,
    selectionStart: 2,
    selectionEnd: 2,
    historyIndex: 0,
    promptHistory: history,
  });
  assert.equal(stepOlder.handled, true);
  assert.equal(stepOlder.nextHistoryIndex, 1);
  assert.equal(stepOlder.nextPrompt, "second prompt");

  // ArrowDown steps forward and then clears back to empty
  const stepNewer = resolvePromptHistoryNavigation({
    key: "ArrowDown",
    inputPrompt: stepOlder.nextPrompt,
    selectionStart: stepOlder.nextPrompt.length,
    selectionEnd: stepOlder.nextPrompt.length,
    historyIndex: 1,
    promptHistory: history,
  });
  assert.equal(stepNewer.handled, true);
  assert.equal(stepNewer.nextHistoryIndex, 0);
  assert.equal(stepNewer.nextPrompt, "multi\nline prompt");

  const exitToEmpty = resolvePromptHistoryNavigation({
    key: "ArrowDown",
    inputPrompt: stepNewer.nextPrompt,
    selectionStart: stepNewer.nextPrompt.length,
    selectionEnd: stepNewer.nextPrompt.length,
    historyIndex: 0,
    promptHistory: history,
  });
  assert.equal(exitToEmpty.handled, true);
  assert.equal(exitToEmpty.nextHistoryIndex, -1);
  assert.equal(exitToEmpty.nextPrompt, "");

  // Shift+ArrowUp (selection) must never hijack cursor
  const shiftSel = resolvePromptHistoryNavigation({
    key: "ArrowUp",
    inputPrompt: "",
    selectionStart: 0,
    selectionEnd: 0,
    historyIndex: 0,
    promptHistory: history,
    hasModifiers: true,
  });
  assert.equal(shiftSel.handled, false);

  // ArrowDown on empty composer outside history does nothing
  const downAtRest = resolvePromptHistoryNavigation({
    key: "ArrowDown",
    inputPrompt: "",
    selectionStart: 0,
    selectionEnd: 0,
    historyIndex: -1,
    promptHistory: history,
  });
  assert.equal(downAtRest.handled, false);

  // ArrowDown on line 1 of recalled multi-line prompt moves cursor within text before exiting
  const downInsideMulti = resolvePromptHistoryNavigation({
    key: "ArrowDown",
    inputPrompt: "multi\nline prompt",
    selectionStart: 1,
    selectionEnd: 1,
    historyIndex: 0,
    promptHistory: history,
  });
  assert.equal(downInsideMulti.handled, false);
});

test("turnProgress: Living Now Capsule narrative, ACP milestones, and 1-Line Work Receipt", () => {
  assert.equal(stripToolEmojiPrefix("✅ Ran: cargo test"), "Ran: cargo test");

  // 1. ACP plan entries retain 4 states without losing in_progress
  const acpPlan = normalizeAcpPlanEntries([
    { id: "1", content: "Inspect contracts", status: "completed" },
    { id: "2", content: "Update UI capsule", status: "in_progress" },
    { id: "3", content: "Build installers", status: "pending" },
  ]);
  assert.equal(acpPlan.length, 3);
  assert.equal(acpPlan[0].status, "completed");
  assert.equal(acpPlan[1].status, "in_progress");
  assert.equal(acpPlan[2].status, "pending");

  // 2. Auto-derived phases & burst-grouped live focus when no explicit ACP plan exists
  const steps = [
    { id: "t1", title: "src/lib/types.ts", tool_name: "read_file", status: "completed", parameters: { Path: "C:\\repo\\src\\lib\\types.ts" } },
    { id: "t2", title: "src/lib/utils/toolSteps.ts", tool_name: "read_file", status: "completed", parameters: { Path: "C:\\repo\\src\\lib\\utils\\toolSteps.ts" } },
    { id: "t3", title: "ToolCallGroup.svelte", tool_name: "edit_file", status: "completed", parameters: { Path: "C:\\repo\\src\\lib\\components\\ToolCallGroup.svelte" } },
    { id: "t4", title: "npm run check", tool_name: "run_command", status: "in_progress", parameters: { CommandLine: "npm run check" } },
  ];

  const derivedPhases = deriveProgressPhases(steps, [], true);
  assert.deepEqual(
    derivedPhases.map((p) => `${p.label}:${p.status}`),
    [
      "Reviewed codebase:completed",
      "Updated files:completed",
      "Verifying & running:in_progress",
    ],
  );

  const liveFocus = buildLiveWorkFocus(steps, true);
  assert.equal(liveFocus?.verb, "Running");
  assert.equal(liveFocus?.target, "npm run check");

  const impact = extractImpactChips(steps);
  assert.deepEqual(impact.editedFiles, ["ToolCallGroup.svelte"]);
  assert.equal(impact.chips[0].kind, "file");

  // 3. Finished turn collapses into crisp 1-Line Work Receipt
  const completedSteps = steps.map((s) => ({ ...s, status: "completed" }));
  const receipt = buildTurnReceiptSummary(completedSteps, []);
  assert.equal(receipt.hasFailure, false);
  assert.equal(receipt.headline, "Updated ToolCallGroup.svelte • Ran 1 command");

  const failedSteps = [
    ...completedSteps.slice(0, 3),
    { id: "t4", title: "npm run check", tool_name: "run_command", status: "failed", error: "Type error" },
  ];
  const failedReceipt = buildTurnReceiptSummary(failedSteps, []);
  assert.equal(failedReceipt.hasFailure, true);
  assert.equal(failedReceipt.headline, "1 step failed • Updated ToolCallGroup.svelte");

  // 4. Extracts structured TODO milestones emitted as tool_call when ACP plan update isn't used
  const todoExtracted = extractTodoMilestonesFromToolStep({
    id: "todo-1",
    title: "update_steps",
    tool_name: "update_steps",
    status: "completed",
    parameters: { steps: [{ title: "Step A", status: "done" }, { title: "Step B", status: "in_progress" }] },
  });
  assert.equal(todoExtracted?.length, 2);
  assert.equal(todoExtracted?.[0].status, "completed");
  assert.equal(todoExtracted?.[1].status, "in_progress");

  // 5. Single-step turn skips redundant phase stepper strip & supports milestone-only receipts
  const singleStepPhases = deriveProgressPhases([steps[0]], [], true);
  assert.equal(singleStepPhases.length, 0);

  const milestoneOnlyReceipt = buildTurnReceiptSummary([], acpPlan.map((m) => ({ ...m, status: "completed" })));
  assert.equal(milestoneOnlyReceipt.headline, "3/3 tasks completed");
  assert.equal(milestoneOnlyReceipt.milestoneDone, 3);
  assert.equal(milestoneOnlyReceipt.milestoneTotal, 3);

  // 6. Subagent & swarm tool calls extract metadata, classify as 'subagent', and surface receipt counts
  const subStep = {
    id: "sub-1",
    title: "",
    tool_name: "invoke_subagent",
    status: "in_progress",
    parameters: {
      TypeName: "research",
      Role: "Auth Tracer",
      Workspace: "branch",
      Model: "flash",
      Prompt: "Trace auth token expiry paths",
    },
  };
  assert.equal(classifyToolStep(subStep), "subagent");
  const subMeta = extractSubagentMeta(subStep);
  assert.equal(subMeta?.role, "Auth Tracer");
  assert.equal(subMeta?.typeName, "research");
  assert.equal(subMeta?.workspaceMode, "branch");
  assert.equal(subMeta?.model, "flash");
  assert.equal(resolveHumanFriendlyTitle(subStep), "Auth Tracer (research)");

  const subFocus = buildLiveWorkFocus([subStep], true);
  assert.equal(subFocus?.verb, "Delegating");
  assert.equal(subFocus?.target, "Auth Tracer (research)");

  const subImpact = extractImpactChips([{ ...subStep, status: "completed" }]);
  assert.equal(subImpact.chips[0].kind, "subagent_summary");
  assert.equal(subImpact.chips[0].label, "1 subagent");

  const subReceipt = buildTurnReceiptSummary([{ ...subStep, status: "completed" }], []);
  assert.equal(subReceipt.subagentCount, 1);
  assert.equal(subReceipt.headline, "1 subagent");
});

test("gitStatus: maps repo-relative paths, monorepo subpaths, and priority badges cleanly", () => {
  // 1. Standard repo-root workspace
  assert.equal(
    toWorkspaceRelativeGitPath("src/lib/App.svelte", "C:\\repo", "C:\\repo"),
    "src/lib/App.svelte",
  );

  // 2. Monorepo subdirectory workspace maps nested files and ignores sibling packages
  assert.equal(
    toWorkspaceRelativeGitPath("packages/web/src/App.svelte", "C:\\repo\\packages\\web", "C:\\repo"),
    "src/App.svelte",
  );
  assert.equal(
    toWorkspaceRelativeGitPath("packages/api/main.rs", "C:\\repo\\packages\\web", "C:\\repo"),
    null,
  );

  // 3. Builds file & ancestor folder maps with conflict > modified > untracked priority
  const maps = buildGitStatusMaps(
    {
      is_git_repo: true,
      repo_name: "repo",
      repo_root: "C:\\repo",
      active_branch: "main",
      staged: [{ path: "src/App.svelte", status: "added", is_staged: true }],
      unstaged: [
        { path: "src/App.svelte", status: "modified", is_staged: false },
        { path: "src/new/util.ts", status: "untracked", is_staged: false },
      ],
    },
    "C:\\repo",
  );

  assert.equal(maps.fileStatusMap.get("src/App.svelte")?.status, "modified");
  assert.equal(maps.fileStatusMap.get("src/new/util.ts")?.status, "untracked");
  assert.equal(maps.dirtyDirs.has("src"), true);
  assert.equal(maps.dirtyDirs.has("src/new"), true);
  assert.equal(maps.dirtyDirs.has("other"), false);

  // 4. Non-git or null status returns empty maps cleanly, and conflict overrides modified priority
  const emptyMaps = buildGitStatusMaps(null, "C:\\repo");
  assert.equal(emptyMaps.fileStatusMap.size, 0);
  assert.equal(emptyMaps.dirtyDirs.size, 0);

  const conflictMaps = buildGitStatusMaps(
    {
      is_git_repo: true,
      repo_name: "repo",
      active_branch: "main",
      staged: [{ path: "src/merge.ts", status: "modified", is_staged: true }],
      unstaged: [{ path: "src/merge.ts", status: "conflict", is_staged: false }],
    },
    "C:\\repo",
  );
  assert.equal(conflictMaps.fileStatusMap.get("src/merge.ts")?.status, "conflict");

  // 5. Badge and path split helpers
  assert.equal(getGitStatusBadge("conflict").letter, "!");
  assert.equal(getGitStatusBadge("untracked").letter, "U");
  assert.equal(getGitStatusBadge("deleted").letter, "D");
  assert.equal(getGitStatusBadge("renamed").letter, "R");
  assert.equal(getGitStatusBadge("added").letter, "A");
  assert.equal(getGitStatusBadge("modified").letter, "M");
  assert.deepEqual(splitGitFilePath("src/lib/types.ts"), { name: "types.ts", dir: "src/lib" });
  assert.deepEqual(splitGitFilePath("README.md"), { name: "README.md", dir: "" });
});

test("permissionDiffs formats file URIs and extracts per-hunk diffs cleanly", () => {
  // 1. URI and location formatting
  assert.equal(
    formatPermissionLocation("file:///C:/Users/dev/my%20app/src/main.ts"),
    "C:/Users/dev/my app/src/main.ts",
  );
  assert.equal(formatPermissionLocation("file://localhost/C:/repo/file.ts"), "C:/repo/file.ts");
  assert.equal(
    formatPermissionLocation({ path: "file:///C:/repo/app.svelte", line: 42 }),
    "C:/repo/app.svelte:42",
  );
  assert.equal(
    formatPermissionLocation("file://server/share/doc.txt"),
    "file://server/share/doc.txt",
  );
  assert.equal(
    formatPermissionLocation("file://C:/repo/app%20file.ts"),
    "C:/repo/app file.ts",
  );
  assert.equal(isSensitivePermissionPath("file://C:/repo/src/index.ts"), false);
  assert.equal(isSensitivePermissionPath("file://C:/repo/src/index.ts:42"), false);
  assert.equal(isSensitivePermissionPath("file://C:/repo/.env.local"), true);
  assert.equal(isSensitivePermissionPath("file://remote-server/share/doc.txt"), true);
  assert.equal(isSensitivePermissionPath("file://localhost/c$/Windows/win.ini"), true);
  assert.equal(isSensitivePermissionPath("C:/repo/file.txt:Zone.Identifier"), true);
  assert.equal(isSensitivePermissionPath("C:/repo/NUL.json"), true);
  assert.equal(isSensitivePermissionPath("C:/repo/file.txt."), true);
  assert.equal(isSensitivePermissionPath("C:/repo/dir /file.txt"), true);
  assert.equal(isSensitivePermissionPath('"C:/repo/file.txt "'), true);
  assert.equal(hasUnsafeWindowsPathSegment("src/main.rs"), false);
  assert.equal(hasUnsafeWindowsPathSegment("C:/repo/foo:$DATA"), true);

  assert.equal(
    restrictsPersistentPermissionGrant({
      tool_name: "run_command",
      kind: "execute",
      parameters: { CommandLine: "git *" },
    }),
    true,
  );
  assert.equal(
    restrictsPersistentPermissionGrant({
      tool_name: "edit_file",
      kind: "edit",
      parameters: { path: "src/app.ts" },
    }),
    false,
  );

  // Deleted lines starting with -- and added lines starting with ++ inside hunks must not be treated as headers
  const doublePrefixPreview = extractPermissionPreviewData(undefined, {
    path: "query.sql",
    diff: "--- a/query.sql\n+++ b/query.sql\n@@ -1,2 +1,2 @@\n--- deleted comment\n---removed-flag\n+++addedCount\n+++ added comment\n",
  });
  assert.equal(doublePrefixPreview.diffs.length, 1);
  assert.equal(doublePrefixPreview.diffs[0].removedCount, 2);
  assert.equal(doublePrefixPreview.diffs[0].addedCount, 2);

  // 2. Multi-hunk ACP content diff + text block (agy 1.5.22 edit_file format)
  const preview = extractPermissionPreviewData(
    [
      {
        type: "diff",
        path: "file:///C:/repo/src/lib.rs",
        oldText: "fn a() {\n    let x = 1;\n    println!(\"{}\", x);\n}",
        newText: "fn a() {\n    let x = 2;\n    println!(\"{}\", x);\n}",
      },
      {
        type: "diff",
        path: "file:///C:/repo/src/lib.rs",
        oldText: "const V: u32 = 1;",
        newText: "const V: u32 = 2;",
      },
      {
        type: "content",
        content: { type: "text", text: "Applying 2 hunks cleanly" },
      },
    ],
    { TargetFile: "C:/repo/src/lib.rs" },
  );

  assert.equal(preview.diffs.length, 2);
  assert.equal(preview.diffs[0].path, "C:/repo/src/lib.rs");
  assert.equal(preview.diffs[0].removedCount, 1);
  assert.equal(preview.diffs[0].addedCount, 1);
  assert.equal(
    preview.diffs[0].lines.some((l) => l.kind === "removed" && l.text.includes("let x = 1")),
    true,
  );
  assert.equal(
    preview.diffs[0].lines.some((l) => l.kind === "added" && l.text.includes("let x = 2")),
    true,
  );
  assert.equal(preview.diffs[1].removedCount, 1);
  assert.equal(preview.diffs[1].addedCount, 1);
  assert.deepEqual(preview.texts, ["Applying 2 hunks cleanly"]);

  // 3. Fallback from parameters.edits when content is absent
  const fallbackEdits = extractPermissionPreviewData(undefined, {
    TargetFile: "src/app.ts",
    edits: [{ Target: "oldCall()", Replacement: "newCall()" }],
  });
  assert.equal(fallbackEdits.diffs.length, 1);
  assert.equal(fallbackEdits.diffs[0].path, "src/app.ts");
  assert.equal(fallbackEdits.diffs[0].removedCount, 1);
  assert.equal(fallbackEdits.diffs[0].addedCount, 1);

  // 4. Unified patch string fallback + truncation cap
  const manyNewLines = Array.from({ length: 100 }, (_, i) => `line_${i}`).join("\n");
  const largeDiff = extractPermissionPreviewData(
    [{ type: "diff", path: "big.txt", oldText: "initial", newText: manyNewLines }],
    null,
  );
  assert.equal(largeDiff.diffs.length, 1);
  assert.equal(largeDiff.diffs[0].truncated, true);
  assert.equal(largeDiff.diffs[0].lines[largeDiff.diffs[0].lines.length - 1].kind, "truncated");
});

test("markdownMath handles conversation links, label stripping, shell-safe inline math, and Esc-Esc guards", () => {
  // 1. URI classification & DOMPurify allowlist
  assert.equal(ALLOWED_MARKDOWN_URI_REGEXP.test("conversation://7f8571b5-b38b"), true);
  assert.equal(classifyMarkdownLink("conversation://7f8571b5-b38b"), "conversation");
  assert.equal(extractConversationId("conversation://7f8571b5-b38b"), "7f8571b5-b38b");
  assert.equal(classifyMarkdownLink("file:///C:/repo/src/lib.rs"), "file");
  assert.equal(classifyMarkdownLink("docs/budget.ods"), "file");
  assert.equal(classifyMarkdownLink("https://github.com/google-antigravity"), "web");

  // 2. \label{...} stripping inside math segments
  assert.equal(stripLatexLabels("\\label{eq:one}\n  a^2 + b^2 = c^2  "), "a^2 + b^2 = c^2");

  const captured = [];
  const rendered = transformMathSegments(
    "Inline $E = mc^2$, pair ($a$,$b$), labeled $$\\label{eq:einstein} E = mc^2$$, URL http://$host:${port}/api, path $src_dir/${name}, range $50-$100, expanded ${src}/${dst} and $(a)/$(b), code `$x + y$`.",
    (expr, display) => {
      captured.push({ expr, display });
      return `[[M:${display ? "D" : "I"}:${expr}]]`;
    },
  );

  assert.deepEqual(captured, [
    { expr: "E = mc^2", display: true },
    { expr: "E = mc^2", display: false },
    { expr: "a", display: false },
    { expr: "b", display: false },
  ]);
  assert.equal(rendered.includes("http://$host:${port}/api"), true);
  assert.equal(rendered.includes("$src_dir/${name}"), true);
  assert.equal(rendered.includes("$50-$100"), true);
  assert.equal(rendered.includes("${src}/${dst}"), true);
  assert.equal(rendered.includes("$(a)/$(b)"), true);
  assert.equal(rendered.includes("`$x + y$`"), true);

  // 3. Esc-Esc rewind guard when modals, dialogs, popovers, or streaming are active
  const firstIdle = evaluateEscEscRewind({
    key: "Escape",
    isStreaming: false,
    defaultPrevented: false,
    repeat: false,
    activeModal: null,
    dialogOpen: false,
    hasBlockingOverlay: false,
    nowMs: 1000,
    lastEscTimeMs: 0,
  });
  assert.deepEqual(firstIdle, { nextLastEscTimeMs: 1000, shouldOpenRewind: false });

  const secondIdle = evaluateEscEscRewind({
    key: "Escape",
    isStreaming: false,
    defaultPrevented: false,
    repeat: false,
    activeModal: null,
    dialogOpen: false,
    hasBlockingOverlay: false,
    nowMs: 1250,
    lastEscTimeMs: firstIdle.nextLastEscTimeMs,
  });
  assert.deepEqual(secondIdle, { nextLastEscTimeMs: 0, shouldOpenRewind: true });

  const blockedModal = evaluateEscEscRewind({
    key: "Escape",
    isStreaming: false,
    defaultPrevented: false,
    repeat: false,
    activeModal: "search",
    dialogOpen: false,
    hasBlockingOverlay: false,
    nowMs: 1200,
    lastEscTimeMs: 1000,
  });
  assert.deepEqual(blockedModal, { nextLastEscTimeMs: 0, shouldOpenRewind: false });

  const blockedOverlay = evaluateEscEscRewind({
    key: "Escape",
    isStreaming: false,
    defaultPrevented: true,
    repeat: false,
    activeModal: null,
    dialogOpen: false,
    hasBlockingOverlay: true,
    nowMs: 1200,
    lastEscTimeMs: 1000,
  });
  assert.deepEqual(blockedOverlay, { nextLastEscTimeMs: 0, shouldOpenRewind: false });

  // Additional edge cases: streaming cancellation & open dialog reset Esc-Esc timer, unified patch & object uri location
  const blockedStreaming = evaluateEscEscRewind({
    key: "Escape",
    isStreaming: true,
    defaultPrevented: false,
    repeat: false,
    activeModal: null,
    dialogOpen: false,
    hasBlockingOverlay: false,
    nowMs: 1200,
    lastEscTimeMs: 1000,
  });
  assert.deepEqual(blockedStreaming, { nextLastEscTimeMs: 0, shouldOpenRewind: false });

  assert.equal(
    formatPermissionLocation({ uri: "file:///workspace/foo%20bar.rs", line: 12 }),
    "/workspace/foo bar.rs:12"
  );
  const patchPreview = extractPermissionPreviewData(undefined, {
    path: "src/main.rs",
    diff: "--- a/src/main.rs\n+++ b/src/main.rs\n-old()\n+new()\n",
  });
  assert.equal(patchPreview.diffs.length, 1);
  assert.equal(patchPreview.diffs[0].removedCount, 1);
  assert.equal(patchPreview.diffs[0].addedCount, 1);

  // GOOGLE_CLOUD_PROJECT_ID fallback detection and default auto test model label
  const fallbackProjPlan = buildUserEnvComparison(
    {
      activeEngine: "gemini",
      authMode: "vertex_ai",
      googleCloudProject: "",
      googleCloudLocation: "us-central1",
      agyAdcAuth: false,
    },
    [
      { name: "GOOGLE_CLOUD_PROJECT_ID", value: "fallback-gcp-id", isSet: true },
    ],
  );
  assert.equal(fallbackProjPlan.detectedUserProject, "fallback-gcp-id");

  const geminiDefaultDiag = evaluateConnectionDiagnostics({
    activeEngine: "gemini",
    effectiveEnvStatus: { installed: true, version: "0.72.0", details: "OK" },
    enginesStatus: { activeEngine: "gemini", geminiInstalled: true, agyInstalled: false },
    authMode: "api_key",
    apiKey: "AIzaDummy",
    googleCloudProject: "",
    googleAppCredentials: "",
    agyAdcAuth: false,
    gcloudStatus: null,
    testModel: "",
    testResult: null,
  });
  assert.equal(geminiDefaultDiag.model.detail, "auto (Ready)");

  // Phase 1: auto_edit security guards (sensitive paths & autoReview escalation)
  assert.equal(
    shouldAutoApproveInAutoEdit({
      tool_name: "edit_file",
      kind: "edit",
      parameters: { path: "src/lib/app.ts" },
    }),
    true
  );
  assert.equal(
    shouldAutoApproveInAutoEdit({
      tool_name: "read_file",
      kind: "read",
      parameters: { path: ".env.local" },
    }),
    false
  );
  assert.equal(
    shouldAutoApproveInAutoEdit({
      tool_name: "edit_file",
      kind: "edit",
      locations: [{ uri: "file:///C:/repo/.git/config" }],
    }),
    false
  );
  assert.equal(
    shouldAutoApproveInAutoEdit({
      tool_name: "edit_file",
      kind: "edit",
      parameters: { path: "src/index.ts" },
      auto_review: { escalated: true, trigger: "Protected policy rule" },
    }),
    false
  );
  assert.equal(
    extractAutoReviewEscalationTrigger({ decision: "escalate", trigger: "force_ask hook" }),
    "force_ask hook"
  );

  // Phase 2: ACP error notice classification & URL extraction
  const prepaidNotice = parseAcpErrorNotice({
    errorInfo: {
      category: "prepaid_empty",
      headline: "Organization prepaid AI credits are empty",
      details: "Your org prepaid balance is empty.",
      actionUrl: "https://cloud.google.com/billing/docs",
      actionLabel: "Learn more",
      canSelectAnotherModel: true,
    },
  });
  assert.equal(prepaidNotice.category, "prepaid_empty");
  assert.equal(prepaidNotice.actionUrl, "https://cloud.google.com/billing/docs");
  assert.equal(prepaidNotice.canSelectAnotherModel, true);

  const fallback403 = parseAcpErrorNotice({
    friendlyMessage: "HTTP 403 suspended. Appeal at https://support.google.com/appeal",
  });
  assert.equal(fallback403.category, "forbidden_tos");
  assert.equal(fallback403.actionUrl, "https://support.google.com/appeal");
});

test("acpErrors: rolling quota, reasoning limits, and unsafe URL filtering", () => {
  assert.equal(isSafeHttpsUrl("https://example.com/appeal"), true);
  assert.equal(isSafeHttpsUrl("http://example.com"), false);
  assert.equal(isSafeHttpsUrl("javascript:alert(1)"), false);

  const rolling = parseAcpErrorNotice({
    friendlyMessage: "5-hour usage limit reached for gemini-4",
  });
  assert.equal(rolling.category, "rolling_quota");
  assert.equal(rolling.canSelectAnotherModel, true);

  const reasoning = parseAcpErrorNotice({
    friendlyMessage: "Exceeded combined reasoning and output tokens",
  });
  assert.equal(reasoning.category, "reasoning_output_limit");
  assert.equal(reasoning.canSelectAnotherModel, true);

  const tlsErr = parseAcpErrorNotice({
    friendlyMessage: "TypeError: fetch failed (SELF_SIGNED_CERT_IN_CHAIN)",
  });
  assert.equal(tlsErr.category, "network_tls");

  const sandboxErr = parseAcpErrorNotice({
    friendlyMessage: "Container sandbox failed: npx ENOENT",
  });
  assert.equal(sandboxErr.category, "sandbox_npm_missing");

  const vertexErr = parseAcpErrorNotice({
    friendlyMessage: "Invalid GOOGLE_CLOUD_LOCATION \"evil.com/v1\"",
  });
  assert.equal(vertexErr.category, "auth_required");
});

test("themeResolver: adaptive OS preference and Esc-revertable live preview", () => {
  assert.equal(
    resolveEffectiveTheme({
      selected: "adaptive",
      preview: null,
      prefersDark: true,
      darkTheme: "warm-dusk",
      lightTheme: "platinum-white",
    }),
    "warm-dusk"
  );
  assert.equal(
    resolveEffectiveTheme({
      selected: "adaptive",
      preview: null,
      prefersDark: false,
      darkTheme: "warm-dusk",
      lightTheme: "platinum-white",
    }),
    "platinum-white"
  );
  assert.equal(
    resolveEffectiveTheme({
      selected: "adaptive",
      preview: "cyber-emerald",
      prefersDark: false,
      darkTheme: "soft-dark",
      lightTheme: "platinum-white",
    }),
    "cyber-emerald"
  );
  assert.equal(
    resolveEffectiveTheme({
      selected: "gemini-aurora",
      preview: null,
      prefersDark: false,
      darkTheme: "soft-dark",
      lightTheme: "platinum-white",
    }),
    "gemini-aurora"
  );
});

test("toolSteps: thinking-only duration pauses cleanly during tools and streaming", () => {
  let tState = {};
  tState = beginThinkingSegment(tState, 1000);
  tState = beginThinkingSegment(tState, 2500);
  assert.equal(tState.thinkingStartedAt, 1000);
  tState = pauseThinkingSegment(tState, 4000);
  assert.equal(tState.thinkingDurationMs, 3000);
  assert.equal(tState.activeThinkingSegmentStart, undefined);
  // Idempotent pause while already paused
  tState = pauseThinkingSegment(tState, 9000);
  assert.equal(tState.thinkingDurationMs, 3000);
  // Simulate 20s tool execution, then 2s more thinking, then 5s text streaming
  tState = beginThinkingSegment(tState, 24000);
  tState = pauseThinkingSegment(tState, 26000);
  assert.equal(finalizeThinkingDurationMs(tState, 31000), 5000);
});

test("diffViewer resolves workspace paths across Windows/POSIX and parses unified diffs", () => {
  assert.equal(resolveWorkspaceFilePath("", "C:\\repo"), "");
  assert.equal(resolveWorkspaceFilePath("C:\\repo\\src\\main.rs", "C:\\other"), "C:\\repo\\src\\main.rs");
  assert.equal(resolveWorkspaceFilePath("/tmp/test.ts", "C:\\repo"), "/tmp/test.ts");
  assert.equal(resolveWorkspaceFilePath("\\\\server\\share\\file.txt", "C:\\repo"), "\\\\server\\share\\file.txt");
  assert.equal(resolveWorkspaceFilePath("./src/lib/a.ts", "C:\\repo\\"), "C:\\repo\\src\\lib\\a.ts");
  assert.equal(resolveWorkspaceFilePath("src\\main.rs", ""), "src\\main.rs");

  assert.deepEqual(parseUnifiedDiff(""), []);
  assert.deepEqual(parseUnifiedDiff("No substantive changes"), []);
  const parsed = parseUnifiedDiff([
    "diff --git a/foo.ts b/foo.ts",
    "index 111..222 100644",
    "--- a/foo.ts",
    "+++ b/foo.ts",
    "@@ -10,3 +10,4 @@ function demo() {",
    " const keep = 1;",
    "-const oldVal = 2;",
    "+const newVal = 3;",
    "+const extra = 4;",
    "\\ No newline at end of file",
  ].join("\n"));

  assert.deepEqual(
    parsed.map((l) => [l.type, l.oldLine, l.newLine, l.content]),
    [
      ["header", undefined, undefined, "@@ -10,3 +10,4 @@ function demo() {"],
      ["context", 10, 10, "const keep = 1;"],
      ["delete", 11, undefined, "const oldVal = 2;"],
      ["add", undefined, 11, "const newVal = 3;"],
      ["add", undefined, 12, "const extra = 4;"],
    ]
  );

  // Deleted -- lines (---...) and added ++ lines (+++...) inside hunks must be preserved with accurate line numbers
  const doublePrefixDiff = parseUnifiedDiff([
    "diff --git a/query.sql b/query.sql",
    "index 111..222 100644",
    "--- a/query.sql",
    "+++ b/query.sql",
    "@@ -1,3 +1,3 @@",
    "--- old sql comment",
    "---old-flag",
    "+++addedCount",
    "+++ new sql comment",
    " keep",
  ].join("\n"));
  assert.deepEqual(
    doublePrefixDiff.map((l) => [l.type, l.oldLine, l.newLine, l.content]),
    [
      ["header", undefined, undefined, "@@ -1,3 +1,3 @@"],
      ["delete", 1, undefined, "-- old sql comment"],
      ["delete", 2, undefined, "--old-flag"],
      ["add", undefined, 1, "++addedCount"],
      ["add", undefined, 2, "++ new sql comment"],
      ["context", 3, 3, "keep"],
    ]
  );
});

test("sessionCleanup prunes all session and message state maps and clears milestone storage", () => {
  const original = { a: 1, b: 2 };
  assert.equal(omitKeys(original, ["missing"]), original);
  assert.deepEqual(omitKeys(original, ["a"]), { b: 2 });

  const state = {
    pendingUserMessages: { s1: { id: "u1" }, s2: { id: "u2" } },
    sessionContextUsage: { s1: { totalTokens: 10 }, s2: { totalTokens: 20 } },
    sessionResetNotices: { s1: "reset", s2: "keep" },
    sessionErrorNotices: { s1: { title: "err" } },
    sessionQueuedPrompts: { s1: [{ text: "q1" }], s2: [{ text: "q2" }] },
    streamStates: { s1: { streamingText: "hi" }, s2: { streamingText: "ok" } },
    messageThoughts: { m1: { text: "t1" }, m2: { text: "t2" }, m3: { text: "t3" } },
    messageMilestones: { m1: [{ title: "s1" }], m3: [{ title: "s2" }] },
  };

  const pruned = pruneSessionRecords(state, "s1", ["m1", "m2"]);
  assert.deepEqual(Object.keys(pruned.pendingUserMessages), ["s2"]);
  assert.deepEqual(Object.keys(pruned.sessionContextUsage), ["s2"]);
  assert.deepEqual(Object.keys(pruned.sessionResetNotices), ["s2"]);
  assert.deepEqual(Object.keys(pruned.sessionErrorNotices), []);
  assert.deepEqual(Object.keys(pruned.sessionQueuedPrompts), ["s2"]);
  assert.deepEqual(Object.keys(pruned.streamStates), ["s2"]);
  assert.deepEqual(Object.keys(pruned.messageThoughts), ["m3"]);
  assert.deepEqual(Object.keys(pruned.messageMilestones), ["m3"]);

  assert.equal(getSessionMilestoneStorageKey("s1"), "gemini_msg_milestones_s1");

  const removedKeys = [];
  clearLocalSessionMilestones("s1", {
    removeItem(key) {
      removedKeys.push(key);
    },
  });
  assert.deepEqual(removedKeys, ["gemini_msg_milestones_s1"]);

  // Swallows storage exceptions cleanly
  clearLocalSessionMilestones("s1", {
    removeItem() {
      throw new Error("storage disabled");
    },
  });
});

test("streamingMarkdown splits only on safe top-level boundaries outside fences and display math", () => {
  assert.equal(findSafeStreamingSplitIndex("Short reply\n\nSecond short paragraph."), 0);

  assert.equal(isSafeStreamingBlockStart("## Heading"), true);
  assert.equal(isSafeStreamingBlockStart("  indented"), false);
  assert.equal(isSafeStreamingBlockStart("> blockquote"), false);
  assert.equal(isSafeStreamingBlockStart("- list item"), false);
  assert.equal(isSafeStreamingBlockStart("1. numbered item"), false);
  assert.equal(isSafeStreamingBlockStart("| table | row |"), false);

  const para1 = "A".repeat(130);
  const para2 = "B".repeat(130);
  const trailing = "Trailing paragraph still streaming into the composer view.";
  const doc = `${para1}\n\n${para2}\n\n${trailing}`;
  const splitIdx = findSafeStreamingSplitIndex(doc);
  assert.equal(doc.slice(splitIdx), trailing);

  // Never split inside an unclosed code fence (backticks or tildes), even across blank lines
  const unclosedFence = `${para1}\n\n\`\`\`ts\nconst a = 1;\n\nconst b = 2;\n${"x".repeat(120)}`;
  assert.equal(findSafeStreamingSplitIndex(unclosedFence), `${para1}\n\n`.length);

  // Closing a tilde fence restores splitting after subsequent blank lines
  const longCode = "const value = " + "1".repeat(80) + ";";
  const closedTilde = `${para1}\n\n~~~\n${longCode}\n\nmore code\n~~~\n\n${trailing}`;
  const closedIdx = findSafeStreamingSplitIndex(closedTilde);
  assert.equal(closedTilde.slice(closedIdx), trailing);

  // Multiline $$ display math suppresses splitting until closed; single-line $$x$$ closes immediately
  const unclosedMath = `${para1}\n\n$$\nx = 1\n\ny = 2\n${"z".repeat(120)}`;
  assert.equal(findSafeStreamingSplitIndex(unclosedMath), `${para1}\n\n`.length);

  const singleLineMath = `${para1}\n\n${para2}\n\n$$E = mc^2$$\n\n${trailing}`;
  assert.equal(singleLineMath.slice(findSafeStreamingSplitIndex(singleLineMath)), trailing);
});

test("mcpPresets & engineModels include Chrome DevTools preset and /templates direct modal", () => {
  const presets = buildMcpPresets("C:\\repos\\app");
  const devtools = presets.find((p) => p.id === "chrome-devtools");
  assert.ok(devtools, "chrome-devtools preset should exist");
  assert.equal(devtools.config.command, "npx");
  assert.deepEqual(devtools.config.args, ["-y", "chrome-devtools-mcp@latest"]);

  assert.equal(resolveDirectSubmitSlashCommand("/templates", true), "templates");
  assert.equal(resolveDirectSubmitSlashCommand("/browser inspect localhost", true), null);

  // Dual-engine /plan and /browser expansion: agy passes natively (null), gemini expands cleanly
  assert.equal(resolveDualEngineSlashPromptExpansion("/plan refactor auth", "agy"), null);
  assert.equal(resolveDualEngineSlashPromptExpansion("/browser check http://localhost:5173", "agy"), null);
  assert.ok(
    resolveDualEngineSlashPromptExpansion("/plan refactor auth", "gemini")?.includes("Task: refactor auth"),
  );
  assert.ok(
    resolveDualEngineSlashPromptExpansion("/plan", "gemini")?.includes("step-by-step implementation plan"),
  );
  assert.ok(
    resolveDualEngineSlashPromptExpansion("/browser check http://localhost:5173", "gemini")?.includes(
      "[Browser Task]",
    ),
  );
  assert.ok(resolveDualEngineSlashPromptExpansion("/browser", "gemini")?.includes("browser MCP tools"));
});

test("mentionFilter: fuzzy matching, scoped categories, URL normalization, and prompt composition", () => {
  assert.ok(fuzzySubsequenceScore("cpc", "ChatPromptComposer.svelte") > 0);
  assert.ok(fuzzySubsequenceScore("bkmk", "src/routes/bookmarks.js") > 0);
  assert.equal(fuzzySubsequenceScore("xyz", "README.md"), -1);

  assert.equal(isSafeAttachUrl("https://antigravity.google/docs"), true);
  assert.equal(isSafeAttachUrl("http://localhost:5173/test"), true);
  assert.equal(isSafeAttachUrl("javascript:alert(1)"), false);
  assert.equal(isSafeAttachUrl("file:///C:/secret.txt"), false);
  assert.equal(isSafeAttachUrl("https://user:pass@example.com"), false);
  assert.equal(normalizeAttachUrl("localhost:5173/app"), "http://localhost:5173/app");
  assert.equal(normalizeAttachUrl("127.0.0.1:8080/api"), "http://127.0.0.1:8080/api");
  assert.equal(normalizeAttachUrl("http://user:pass@localhost:3000"), null);
  assert.equal(normalizeAttachUrl("http://localhost:3000/bad path"), null);
  assert.equal(normalizeAttachUrl("ftp://example.com"), null);

  const hugeTerm = "line\n".repeat(3000);
  const capped = truncateTerminalContext(hugeTerm, 500);
  assert.ok(capped.includes("[truncated older terminal output]"));
  assert.ok(capped.length < 600);

  const files = [
    { name: "ChatPromptComposer.svelte", relative_path: "src/lib/components/ChatPromptComposer.svelte", is_dir: false },
    { name: "bookmarks.js", relative_path: "src/routes/bookmarks.js", is_dir: false },
  ];
  const rules = [
    {
      id: "r1",
      name: "release-checklist",
      description: "Manual release verification",
      trigger: "manual",
      scope: "workspace",
      filePath: ".agents/rules/release.md",
      preview: "Run cargo test",
      content: "Always run cargo test --lib before tagging.",
    },
  ];
  const sessions = [
    {
      sessionId: "sess-42",
      workspaceId: "ws-1",
      title: "Rate Limiter Design",
      snippet: "Sliding window counter",
      updatedAt: "2026-12-01T10:00:00Z",
    },
  ];
  const agents = [{ name: "reviewer", description: "Code reviewer", source: "local", scope: "workspace" }];
  const terminalSnippets = [
    { id: "t1", command: "npm test", content: "$ npm test\nall passed", exitCode: 0, timestamp: "10:00" },
  ];
  const gitOptions = [
    { id: "git-diff", label: "@git:diff", insertText: "@git:diff ", title: "Git Diff", subtitle: "Unstaged", kind: "git" },
  ];

  // Bare '@' lists categories first
  const bare = buildMentionOptions({
    query: "",
    workspaceFiles: files,
    rules,
    sessions,
    agents,
    terminalSnippets,
    gitOptions,
  });
  assert.equal(bare[0].kind, "category");
  assert.ok(bare.some((o) => o.label === "@rules:"));
  assert.ok(bare.some((o) => o.label === "@conversation:"));

  // Scoped '@rules:' returns rule chips
  const ruleMatches = buildMentionOptions({
    query: "rules:rel",
    workspaceFiles: files,
    rules,
    sessions,
    agents,
    terminalSnippets,
    gitOptions,
  });
  assert.equal(ruleMatches.length, 1);
  assert.equal(ruleMatches[0].kind, "rule");
  assert.equal(ruleMatches[0].attachItem?.kind, "rule");

  // Scoped '@conversation:' returns session chips
  const convMatches = buildMentionOptions({
    query: "conversation:rate",
    workspaceFiles: files,
    rules,
    sessions,
    agents,
    terminalSnippets,
    gitOptions,
  });
  assert.equal(convMatches.length, 1);
  assert.equal(convMatches[0].attachItem?.path, "sess-42");

  // Fuzzy file match '@cpc' resolves ChatPromptComposer.svelte
  const fuzzyFiles = buildMentionOptions({
    query: "cpc",
    workspaceFiles: files,
    rules,
    sessions,
    agents,
    terminalSnippets,
    gitOptions,
  });
  assert.ok(fuzzyFiles.some((o) => o.label === "@src/lib/components/ChatPromptComposer.svelte"));

  // Scoped '@terminal:' filtering + empty terminal fallback
  const termMatches = buildMentionOptions({
    query: "terminal:npm",
    workspaceFiles: files,
    rules,
    sessions,
    agents,
    terminalSnippets,
    gitOptions,
  });
  assert.equal(termMatches.length, 1);
  assert.equal(termMatches[0].attachItem?.kind, "terminal");

  const emptyTerm = buildMentionOptions({
    query: "terminal",
    workspaceFiles: files,
    rules,
    sessions,
    agents,
    terminalSnippets: [],
    gitOptions,
  });
  assert.equal(emptyTerm.length, 1);
  assert.equal(emptyTerm[0].id, "term-empty");

  // Scoped '@agent:' & '@git:' filtering
  const agentMatches = buildMentionOptions({
    query: "agent:rev",
    workspaceFiles: files,
    rules,
    sessions,
    agents,
    terminalSnippets,
    gitOptions,
  });
  assert.equal(agentMatches.length, 1);
  assert.equal(agentMatches[0].attachItem?.kind, "agent");

  const gitMatches = buildMentionOptions({
    query: "git:diff",
    workspaceFiles: files,
    rules,
    sessions,
    agents,
    terminalSnippets,
    gitOptions,
  });
  assert.equal(gitMatches.length, 1);
  assert.equal(gitMatches[0].id, "git-diff");

  // Compose prompt preserves fileAttachments and expands rule/conversation/terminal/quote/url/agent chips
  const composed = composePromptWithContextChips(
    "Review these updates",
    [
      { id: "a1", name: "App.svelte", path: "src/App.svelte", kind: "file" },
      { id: "a2", name: "rule:release", path: ".agents/rules/release.md", kind: "rule", contextContent: "Run tests." },
      { id: "a3", name: "chat:Rate Limiter", path: "sess-42", kind: "conversation" },
      { id: "a4", name: "terminal:npm test", path: "terminal:t1", kind: "terminal", contextContent: "$ npm test\nok" },
      { id: "a5", name: "quote:snippet", path: "quote:1", kind: "quote", contextContent: "line 1\nline 2" },
      { id: "a6", name: "http://localhost:5173", path: "http://localhost:5173", kind: "url" },
      { id: "a7", name: "agent:reviewer", path: ".agents/agents/reviewer.md", kind: "agent", contextContent: "Audit carefully." },
    ],
    { "sess-42": "[Referenced Past Conversation: \"Rate Limiter\"]\n[User]: Check bucket" },
  );
  assert.equal(composed.fileAttachments.length, 1);
  assert.equal(composed.fileAttachments[0].path, "src/App.svelte");
  assert.ok(composed.finalPrompt.includes("@src/App.svelte"));
  assert.ok(composed.finalPrompt.includes("[Attached Rule: rule:release (.agents/rules/release.md)]"));
  assert.ok(composed.finalPrompt.includes("[Referenced Past Conversation: \"Rate Limiter\"]"));
  assert.ok(composed.finalPrompt.includes("[Attached Terminal Output: terminal:npm test]"));
  assert.ok(composed.finalPrompt.includes("> line 1\n> line 2"));
  assert.ok(composed.finalPrompt.includes("[Attached URL: http://localhost:5173]"));
  assert.ok(composed.finalPrompt.includes("[Referenced Agent Persona: agent:reviewer]"));
});

test("agentSuggestions: akbo gating, scope resolution, token estimation, and caching", () => {
  assert.deepEqual(evaluateAkboGate(null), {
    ready: false,
    sourceLabel: "missing",
    version: null,
  });
  assert.deepEqual(
    evaluateAkboGate({ localInstalled: false, localVersion: null, globalAkboAvailable: false }),
    { ready: false, sourceLabel: "missing", version: null },
  );
  assert.deepEqual(
    evaluateAkboGate({ localInstalled: true, localVersion: "3.7.0", globalAkboAvailable: true }),
    { ready: true, sourceLabel: "local_plugin", version: "3.7.0" },
  );
  assert.deepEqual(
    evaluateAkboGate({
      standaloneInstalled: true,
      standaloneVersion: "3.7.0",
      localInstalled: false,
      localVersion: null,
      globalAkboAvailable: false,
    }),
    { ready: true, sourceLabel: "standalone_cli", version: "3.7.0" },
  );
  assert.deepEqual(
    evaluateAkboGate({ localInstalled: false, localVersion: null, globalAkboAvailable: true }),
    { ready: true, sourceLabel: "global_cli", version: null },
  );

  assert.equal(resolveSuggestedSaveScope(undefined, "workspace", true), "workspace");
  assert.equal(resolveSuggestedSaveScope(undefined, "global", true), "global");
  assert.equal(resolveSuggestedSaveScope("global", "workspace", true), "global");
  assert.equal(resolveSuggestedSaveScope("workspace", "global", false), "global");

  assert.equal(estimateApproxTokensFromChars(0), 0);
  assert.equal(estimateApproxTokensFromChars(3500), 875);

  const payload = buildSavePayloadFromSuggestion(
    {
      name: "legacy-dotnet-reviewer",
      description: "Reviews C# 7.3 diffs",
      rationale: "EF6 solution detected",
      recommendedScope: "workspace",
      model: "inherit",
      tools: ["read_file", "run_command", "send_message"],
      subagent: true,
      mainAgent: false,
      commandExecutionPolicy: "sandbox",
      body: "# System Prompt\nAudit C# diffs.",
    },
    "workspace",
    "C:\\repos\\Erp",
  );
  assert.equal(payload.scope, "workspace");
  assert.equal(payload.workspacePath, "C:\\repos\\Erp");
  assert.equal(payload.model, null);
  assert.equal(payload.commandExecutionPolicy, "sandbox");

  const globalPayload = buildSavePayloadFromSuggestion(
    {
      name: "sql-reviewer",
      description: "SQL checks",
      rationale: "Shared DB checks",
      recommendedScope: "global",
      model: "flash",
      tools: ["read_file", "send_message"],
      subagent: true,
      mainAgent: true,
      commandExecutionPolicy: null,
      body: "# System Prompt\nCheck SQL.",
    },
    "global",
    "C:\\repos\\Erp",
  );
  assert.equal(globalPayload.scope, "global");
  assert.equal(globalPayload.workspacePath, null);
  assert.equal(globalPayload.model, "flash");

  clearCachedWorkspaceSuggestions("C:\\repos\\Erp");
  assert.equal(getCachedWorkspaceSuggestions("C:\\repos\\Erp"), null);
  setCachedWorkspaceSuggestions("C:\\repos\\Erp", {
    suggestions: [],
    engine: "agy",
    modelUsed: "gemini-4-hydrogen-low",
    akboSource: "local_plugin",
    digestCharCount: 1200,
    digestPreview: "Workspace: Erp",
    existingAgentsCount: 0,
    cacheFile: null,
  });
  assert.equal(getCachedWorkspaceSuggestions("c:/repos/erp/")?.digestCharCount, 1200);
  clearCachedWorkspaceSuggestions("C:\\repos\\Erp");

  assert.equal(formatAttachmentFallbackLabel([]), "");
  assert.equal(formatAttachmentFallbackLabel([{ name: "photo.png", kind: "file" }]), "(attached media)");

  // Safe FTS5 snippet segmentation keeps arbitrary HTML as plain text
  assert.deepEqual(parseHighlightSnippet("plain text"), [{ text: "plain text", bold: false }]);
  assert.deepEqual(parseHighlightSnippet("<div>x</div><b>match</b> and <b>two</b>"), [
    { text: "<div>x</div>", bold: false },
    { text: "match", bold: true },
    { text: " and ", bold: false },
    { text: "two", bold: true },
  ]);
  assert.deepEqual(parseHighlightSnippet(""), []);
});

test("agy 1.6.1-1.6.3 alignment helpers: error classes, inline env guard, titles, and agent-embed", () => {
  // Error classifications: model_unavailable, timeout, Go/Schannel TLS, org policy / billing region
  const unavail = parseAcpErrorNotice({ message: "Requested model is unavailable for your license" });
  assert.equal(unavail.category, "model_unavailable");
  assert.equal(unavail.canSelectAnotherModel, true);
  assert.equal(unavail.retryable, false);

  const timedOut = parseAcpErrorNotice({ message: "context deadline exceeded while contacting endpoint" });
  assert.equal(timedOut.category, "timeout");
  assert.equal(timedOut.retryable, true);

  const goTls = parseAcpErrorNotice({ message: "x509: certificate signed by unknown authority" });
  assert.equal(goTls.category, "network_tls");
  assert.equal(goTls.retryable, false);

  const orgPolicy = parseAcpErrorNotice({ message: "Google Cloud organization policy blocks this model" });
  assert.equal(orgPolicy.category, "forbidden_tos");
  assert.equal(orgPolicy.canSelectAnotherModel, true);

  // Inline env var persistent grant restriction (agy 1.6.1)
  assert.equal(
    restrictsPersistentPermissionGrant({
      tool_name: "run_command",
      kind: "execute",
      parameters: { CommandLine: "HGMERGE=evil hg merge" },
    }),
    true,
  );
  assert.equal(
    restrictsPersistentPermissionGrant({
      tool_name: "run_command",
      kind: "execute",
      parameters: { CommandLine: "PYTHONBREAKPOINT=pdb.set_trace pytest" },
    }),
    true,
  );
  assert.equal(
    restrictsPersistentPermissionGrant({
      tool_name: "run_command",
      kind: "execute",
      parameters: { CommandLine: "git status" },
    }),
    false,
  );

  // Greeting-skipping auto-title (agy 1.6.3)
  assert.equal(shouldAutoTitleFromPrompt("hi", false), false);
  assert.equal(shouldAutoTitleFromPrompt("Hello!", false), false);
  assert.equal(shouldAutoTitleFromPrompt("thanks", false), false);
  assert.equal(shouldAutoTitleFromPrompt("Refactor", false), false);
  assert.equal(shouldAutoTitleFromPrompt("src/main.rs", false), true);
  assert.equal(shouldAutoTitleFromPrompt("Fix auth token expiry", false), true);
  assert.equal(shouldAutoTitleFromPrompt("", true), true);

  // <agent-embed> safe Markdown link conversion (agy 1.6.2) + balanced-paren file links (agy 1.6.1)
  assert.equal(
    preprocessAgentEmbedTags('See <agent-embed src="C:/tmp/report (1).html" title="Report" />'),
    "See [Report](C:/tmp/report %281%29.html)",
  );
  assert.equal(
    preprocessAgentEmbedTags('`<agent-embed src="ignore.html" />`'),
    '`<agent-embed src="ignore.html" />`',
  );
  assert.equal(classifyMarkdownLink("file:///C:/app/(dashboard)/page.tsx"), "file");
  assert.equal(classifyMarkdownLink("file:///C:/docs/notes (1).md"), "file");
});

test("agy 1.6.4 alignment helpers: MCP URL/header guards, ask_question queue dedup, quota dedup, model families", () => {
  // Canonical MCP HTTP URL validation (never echoes credentials)
  assert.equal(validateMcpHttpUrl("https://mcp.example.com/sse").isValid, true);
  assert.equal(validateMcpHttpUrl("http://127.0.0.1:8080/mcp").warnings.length, 0);
  const plainRemote = validateMcpHttpUrl("http://api.example.com/mcp");
  assert.equal(plainRemote.isValid, true);
  assert.equal(plainRemote.warnings.length, 1);
  assert.match(plainRemote.warnings[0], /OAuth|agy 1\.6\.4/i);

  const credCheck = validateMcpHttpUrl("https://bob:supersecret@mcp.example.com/sse");
  assert.equal(credCheck.isValid, false);
  assert.match(credCheck.error || "", /credentials/i);
  assert.equal((credCheck.error || "").includes("supersecret"), false);
  assert.equal((credCheck.error || "").includes("bob"), false);

  assert.equal(validateMcpHttpUrl("https://mcp.example.com:/sse").isValid, false);
  assert.equal(validateMcpHttpUrl("https://mcp.example.com:99999/sse").isValid, false);
  assert.equal(validateMcpHttpUrl("https://münchen.example.com/sse").isValid, false);
  assert.equal(validateMcpHttpUrl("https://[::1]:9000/mcp").isValid, true);
  assert.equal(validateMcpHttpUrl("https://[::1]:/mcp").isValid, false);

  // Header validation drops framing/control-char/invalid-name/oversized headers while keeping X-Goog-User-Project
  const badHeaders = findInvalidMcpHeaders([
    { key: "X-Goog-User-Project", value: "corp-proj" },
    { key: "Content-Length", value: "42" },
    { key: "Host", value: "evil.example" },
    { key: "Bad Header", value: "oops" },
    { key: "X-Injected", value: "a\nb" },
    { key: "X-Huge", value: "x".repeat(9000) },
  ]);
  assert.equal(badHeaders.length, 5);
  assert.equal(badHeaders.some((w) => w.includes("X-Goog-User-Project")), false);

  // ask_question clears superseded earlier prompt for the same session + tool_call_id
  const queued = [
    { session_id: "s1", request_id: 1, tool_call_id: "tc-ask" },
    { session_id: "s1", request_id: 2, tool_call_id: "tc-other" },
    { session_id: "s2", request_id: 3, tool_call_id: "tc-ask" },
  ];
  const afterAsk = enqueueToolPermission(
    queued,
    { session_id: "s1", request_id: 4, tool_call_id: "tc-ask" },
    true,
  );
  assert.deepEqual(
    afterAsk.map((x) => x.request_id),
    [2, 3, 4],
  );
  // Duplicate request_id is replaced rather than duplicated
  const afterDup = enqueueToolPermission(
    afterAsk,
    { session_id: "s1", request_id: 4, tool_call_id: "tc-ask" },
    true,
  );
  assert.deepEqual(
    afterDup.map((x) => x.request_id),
    [2, 3, 4],
  );

  // Quota deduplication & model family switching check
  assert.equal(dedupeAdjacentQuotaWord("Plan Quota quota reached"), "Plan Quota reached");
  const parsedQuota = parseAcpErrorNotice({ message: "Team Quota quota reached" });
  assert.equal(parsedQuota.details.toLowerCase().includes("quota quota"), false);

  assert.equal(getModelFamilyKey("gemini-helium-xhigh"), "gemini-helium");
  assert.equal(getModelFamilyKey("gemini-4-hydrogen-low"), "gemini-4-hydrogen");
  assert.equal(getModelFamilyKey("claude-sonnet-4-6"), "claude-sonnet");
  assert.equal(
    hasAlternateModelFamily([{ options: [{ value: "gemini-helium-high" }, { value: "gemini-helium-low" }] }], "gemini-helium-high"),
    false,
  );
  assert.equal(
    hasAlternateModelFamily([{ options: [{ value: "gemini-helium-high" }, { value: "claude-sonnet-4-6" }] }], "gemini-helium-high"),
    true,
  );
  assert.equal(hasAlternateModelFamily([], "gemini-helium-high"), true);
});

test("fileIcons: recognizes HEIC and HEIF image extensions (agy 1.6.5+)", () => {
  assert.deepEqual(getFileIconMeta({ name: "photo.heic" }), {
    type: "image",
    color: "#c084fc",
    badge: "IMG",
  });
  assert.deepEqual(getFileIconMeta({ name: "PHOTO.HEIF" }), {
    type: "image",
    color: "#c084fc",
    badge: "IMG",
  });
  assert.deepEqual(getFileIconMeta({ name: "avatar.webp" }), {
    type: "image",
    color: "#c084fc",
    badge: "IMG",
  });
});
