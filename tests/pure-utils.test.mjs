import test from "node:test";
import assert from "node:assert/strict";

import {
  sanitizeModelForEngine,
  getEffectiveModel,
  formatContextLimitLabel,
  supportsAcpUsageCommand,
  resolveDirectSubmitSlashCommand,
} from "../src/lib/utils/engineModels.ts";
import { parseDebugError } from "../src/lib/utils/debugParser.ts";
import { isHiddenOrIgnored, isNodeVisible } from "../src/lib/utils/fileFilters.ts";
import {
  buildMcpPresets,
  PINNED_AKBO_CLI_VERSION,
  isAkboCliVersionOutdated,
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
} from "../src/lib/utils/permissionDiffs.ts";
import { parseAcpErrorNotice, isSafeHttpsUrl } from "../src/lib/utils/acpErrors.ts";
import { resolveEffectiveTheme } from "../src/lib/utils/themeResolver.ts";
import {
  ALLOWED_MARKDOWN_URI_REGEXP,
  classifyMarkdownLink,
  extractConversationId,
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

test("engineModels: cross-engine sanitization & fallback labels", () => {
  assert.equal(sanitizeModelForEngine("gemini-2.5-pro", "agy"), "auto");
  assert.equal(sanitizeModelForEngine("gemini-3.8-flash", "agy"), "auto");
  assert.equal(sanitizeModelForEngine("claude-sonnet-4-6", "agy"), "claude-sonnet-4-6");

  assert.equal(sanitizeModelForEngine("claude-sonnet-4-6", "gemini"), "auto");
  assert.equal(sanitizeModelForEngine("gemini-4", "gemini"), "auto");
  assert.equal(sanitizeModelForEngine("gemini-4-argon", "gemini"), "auto");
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
  assert.equal(formatContextLimitLabel(null), "");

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

test("mcpPresets: AKBO preset pins akbo-cli@3.7.0, respects workspacePath, and flags outdated offline installs", () => {
  assert.equal(PINNED_AKBO_CLI_VERSION, "3.7.0");
  const presets = buildMcpPresets("C:\\repos\\sample-app");
  const akbo = presets.find((p) => p.id === "akbo");
  assert.ok(akbo, "akbo preset should exist");
  assert.equal(akbo.config.command, "npx");
  assert.deepEqual(akbo.config.args, ["-y", "akbo-cli@3.7.0", "mcp"]);
  assert.ok(!akbo.config.args.some((a) => a.includes("@latest") || a.includes("3.6.1") || a.includes("3.6.0") || a.includes("3.5.0") || a.includes("3.4.0") || a.includes("3.3.0")));

  assert.equal(isAkboCliVersionOutdated(null), false);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: false, localVersion: "3.6.1" }), false);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: null }), false);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: "3.7.0" }), false);
  assert.equal(isAkboCliVersionOutdated({ localInstalled: true, localVersion: " 3.7.0 " }), false);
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
