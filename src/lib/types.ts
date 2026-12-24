export interface Workspace {
  id: string;
  name: string;
  path: string;
  model: string;
  system_prompt?: string;
  approval_mode?: ApprovalMode;
  track_file_changes?: boolean;
  reasoning_effort?: string;
  sandbox_enabled?: boolean;
  agent_name?: string;
  additional_dirs?: string;
  created_at: string;
}

export interface Session {
  id: string;
  workspace_id: string;
  title: string;
  acp_session_id?: string;
  acp_engine?: string;
  created_at: string;
  updated_at: string;
}

export interface Message {
  id: string;
  session_id: string;
  role: "user" | "assistant" | "system" | "tool";
  content: string;
  tool_calls_json?: string;
  token_count: number;
  acp_message_id?: string | null;
  created_at: string;
}

export interface PromptTemplate {
  id: string;
  title: string;
  category: string;
  content: string;
}

export interface SearchResult {
  message_id: string;
  session_id: string;
  session_title: string;
  role: string;
  snippet: string;
  created_at: string;
}

export interface PermissionOption {
  option_id: string;
  name: string;
  kind: string;
}

export interface AskQuestionItem {
  id?: string;
  question: string;
  header?: string;
  multiSelect?: boolean;
  options?: { label: string; description?: string }[];
}

export interface AutoReviewMetadata {
  escalated?: boolean;
  autoApproved?: boolean;
  approved?: boolean;
  decision?: string;
  status?: string;
  outcome?: string;
  action?: string;
  verdict?: string;
  trigger?: string;
  escalationTrigger?: string;
  reason?: string;
  [key: string]: unknown;
}

export interface ToolPermissionPayload {
  request_id: number | string;
  session_id: string;
  tool_call_id?: string;
  tool_name: string;
  title?: string;
  kind?: string;
  parameters: any;
  locations?: any;
  content?: any;
  reason?: string;
  options: PermissionOption[];
  mcp_server?: string;
  questions?: AskQuestionItem[];
  auto_review?: AutoReviewMetadata | boolean | null;
  requesting_subagent?: string;
}

export interface CliModelInfo {
  id: string;
  name?: string;
  description?: string;
  input_token_limit?: number;
  output_token_limit?: number;
  is_default?: boolean;
}

export interface CliModelDiscoveryResult {
  supported: boolean;
  models: CliModelInfo[];
  message: string;
  engine?: string;
  cli_version?: string;
}

export interface ToolExecutionStep {
  id: string;
  title: string;
  tool_name: string;
  status: "in_progress" | "pending" | "completed" | "failed";
  summary?: string;
  error?: string;
  parameters?: any;
  raw_output?: string;
  created_at?: string;
  duration_ms?: number;
  auto_review?: AutoReviewMetadata | boolean | null;
}

export interface ToolCallPayload {
  session_id: string;
  tool_call_id: string;
  title: string;
  tool_name: string;
  status: string;
  summary?: string;
  error?: string;
  parameters?: any;
  raw_output?: string;
  auto_review?: AutoReviewMetadata | boolean | null;
}

export interface TurnUsageStats {
  inputTokens: number;
  outputTokens: number;
  cachedReadTokens?: number;
  thoughtTokens?: number;
  totalTokens: number;
}

export interface ContextUsageStats {
  usedTokens: number;
  contextWindow: number;
  percentage: number;
  lastTurnUsage?: TurnUsageStats;
}

export interface DynamicAcpCommand {
  name: string;
  description?: string;
  inputHint?: string;
}

export interface QueuedPromptItem {
  id: string;
  prompt: string;
  displayText?: string;
  attachments?: AttachmentItem[];
  createdAt: number;
}

export type PlanStepStatus = "pending" | "in_progress" | "completed" | "failed";

export interface TurnMilestoneStep {
  id: string;
  title: string;
  status: PlanStepStatus;
  priority?: string;
}

export type AcpErrorCategory =
  | "rolling_quota"
  | "prepaid_empty"
  | "quota"
  | "forbidden_tos"
  | "proxy_auth"
  | "auth_required"
  | "network_tls"
  | "model_unavailable"
  | "timeout"
  | "sandbox_npm_missing"
  | "reasoning_output_limit"
  | "generic";

export interface AcpSessionCapabilitiesPayload {
  sessionId?: string;
  models?: {
    availableModels?: Array<{
      modelId?: string;
      id?: string;
      name?: string;
      description?: string;
    }>;
    currentModelId?: string;
  };
  modes?: {
    availableModes?: Array<{
      id?: string;
      name?: string;
      description?: string;
    }>;
    currentModeId?: string;
  };
}

export interface AcpErrorNotice {
  category: AcpErrorCategory;
  headline: string;
  details: string;
  actionUrl?: string;
  actionLabel?: string;
  canSelectAnotherModel: boolean;
  retryable?: boolean;
}

export interface SessionStreamState {
  streamingText: string;
  thoughtText?: string;
  thinkingStartedAt?: number;
  activeThinkingSegmentStart?: number;
  thinkingDurationMs?: number;
  retryNotice?: string;
  errorNotice?: AcpErrorNotice | null;
  isStreaming: boolean;
  toolPermission: ToolPermissionPayload | null;
  toolPermissionQueue?: ToolPermissionPayload[];
  toolCalls?: ToolExecutionStep[];
  planSteps?: TurnMilestoneStep[];
  steeringHints?: string[];
  isSteering?: boolean;
  started_at?: number;
  acpMessageId?: string;
  contextUsage?: ContextUsageStats;
  queuedPrompts?: QueuedPromptItem[];
}

export interface GeminiEnvStatus {
  installed: boolean;
  path?: string;
  version?: string;
  details: string;
}

export interface WorkspaceFileEntry {
  name: string;
  relative_path: string;
  is_dir: boolean;
  extension?: string;
}

export interface TreeNode {
  name: string;
  path: string;
  isDir: boolean;
  extension?: string;
  children: TreeNode[];
  isLoaded?: boolean;
  isLoading?: boolean;
}

export type AttachmentKind =
  | "file"
  | "directory"
  | "git"
  | "external"
  | "rule"
  | "conversation"
  | "terminal"
  | "quote"
  | "url"
  | "agent";

export interface AttachmentItem {
  id: string;
  name: string;
  path: string;
  kind: AttachmentKind;
  previewUrl?: string;
  contextContent?: string;
  subtitle?: string;
}

export type MentionOptionKind =
  | "category"
  | "file"
  | "directory"
  | "git"
  | "rule"
  | "conversation"
  | "terminal"
  | "agent";

export interface MentionOption {
  id: string;
  label: string;
  insertText: string;
  title: string;
  subtitle: string;
  kind: MentionOptionKind;
  keepOpen?: boolean;
  attachItem?: Omit<AttachmentItem, "id">;
}

export interface ContextRuleItem {
  id: string;
  name: string;
  description?: string | null;
  trigger?: string | null;
  scope: "workspace" | "global" | "plugin" | string;
  filePath: string;
  preview: string;
  content: string;
}

export interface SessionMentionMatch {
  sessionId: string;
  workspaceId: string;
  title: string;
  snippet: string;
  updatedAt: string;
}

export interface TerminalContextSnippet {
  id: string;
  command: string;
  content: string;
  exitCode: number;
  timestamp: string;
}

export interface SlashCommandOption {
  id: string;
  label: string;
  insertText: string;
  title: string;
  description: string;
  category: "action" | "tool" | "mode" | "config";
  engine?: CliEngine | "all";
}

export interface McpServerConfig {
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  cwd?: string;
  url?: string;
  httpUrl?: string;
  serverUrl?: string;
  headers?: Record<string, string>;
  eager?: boolean;
  disabled?: boolean;
  trust?: boolean;
  timeout?: number;
  includeTools?: string[];
  excludeTools?: string[];
}

export interface McpConfigResponse {
  file_path: string;
  mcp_servers: Record<string, McpServerConfig>;
}

export interface TerminalCommandResult {
  stdout: string;
  stderr: string;
  exit_code: number;
  duration_ms: number;
}

export interface UpdateInfo {
  update_available: boolean;
  current_version: string;
  latest_version: string;
  package_id: string;
  release_url?: string;
}

export type ApprovalMode = "default" | "auto_edit" | "auto" | "yolo" | "plan";

export type GeminiAuthMode = "api_key" | "vertex_ai";

export interface GeminiAuthConfig {
  auth_mode: GeminiAuthMode;
  api_key?: string;
  google_cloud_project?: string;
  google_cloud_location?: string;
  google_app_credentials?: string;
  agy_adc_auth?: boolean;
}

export interface UserEnvVarStatus {
  name: string;
  value?: string;
  isSet: boolean;
}

export interface UserEnvSyncRequest {
  googleCloudProject?: string;
  googleCloudLocation?: string;
  googleGenaiUseVertexai?: boolean;
  agyAdcAuth?: boolean;
  clearUnspecified?: boolean;
}

export interface UserEnvSyncResult {
  success: boolean;
  message: string;
  updatedVars: string[];
  removedVars: string[];
  vars: UserEnvVarStatus[];
}

export interface CliInstallResult {
  success: boolean;
  message: string;
  installed_path?: string;
  version?: string;
}

export interface CliTestResult {
  success: boolean;
  latency_ms: number;
  message: string;
  details?: string;
}

export interface GCloudStatus {
  installed: boolean;
  active_project?: string;
  active_account?: string;
  has_adc: boolean;
  has_gemini_oauth?: boolean;
  path?: string;
}

export interface WorkspacePathValidation {
  is_valid: boolean;
  exists: boolean;
  error_message?: string;
}

export interface WorkspaceContextProbe {
  validation: WorkspacePathValidation;
  suggested_name: string;
  has_git: boolean;
  has_gemini_md: boolean;
  has_agents_md: boolean;
  has_gemini_skills: boolean;
  has_agents_skills: boolean;
  has_dot_agent?: boolean;
  has_global_agents_skills?: boolean;
  has_global_gemini_skills?: boolean;
  detected_stack: string[];
}

export interface FileSnippetResult {
  file_path: string;
  file_name: string;
  target_line: number;
  start_line: number;
  end_line: number;
  snippet: string;
  total_lines: number;
  exists: boolean;
  language: string;
}

export interface ParsedDebugError {
  exceptionType: string;
  message: string;
  filePath?: string;
  fileName?: string;
  lineNumber?: number;
  columnNumber?: number;
  rawTrace: string;
  sourceFramework?: "dotnet" | "cpp" | "node" | "python" | "rust" | "generic";
}

export interface RewindResult {
  rewound_messages_count: number;
  restored_files: string[];
  previous_prompt?: string | null;
}

export interface SessionFileChange {
  file_path: string;
  status: "created" | "modified" | "deleted";
  additions: number;
  deletions: number;
  diff_text: string;
  original_content: string;
  current_content: string;
}

export interface ChatCompressionConfig {
  enabled: boolean;
  contextPercentageThreshold: number;
}

export interface FileFilteringConfig {
  respectGitIgnore: boolean;
  respectGeminiIgnore: boolean;
}

export interface SessionRetentionConfig {
  enabled: boolean;
  maxAge: string;
  maxCount?: number;
}

export interface GitFileItem {
  path: string;
  status: "modified" | "added" | "deleted" | "untracked" | "renamed" | "conflict";
  is_staged: boolean;
}

export interface GitStatusResult {
  is_git_repo: boolean;
  repo_name: string;
  active_branch: string;
  ahead?: number;
  behind?: number;
  staged: GitFileItem[];
  unstaged: GitFileItem[];
  repo_root?: string;
  error_kind?: string;
  error_message?: string;
}

export interface AgyPermissionsConfig {
  allow: string[];
  deny: string[];
  ask: string[];
}

export interface GlobalCliSettings {
  filePath: string;
  chatCompression: ChatCompressionConfig;
  maxSessionTurns: number;
  requestTimeoutMs?: number;
  fileFiltering: FileFilteringConfig;
  sessionRetention: SessionRetentionConfig;
  rawJson: string;
  agyAgentMode?: string;
  showThinking?: boolean;
  orchestrator?: Record<string, any> | null;
  usageIndicators?: string[] | null;
  permissions?: AgyPermissionsConfig | null;
  useG1Credits?: boolean;
  showHeadlessSessions?: boolean;
  terminalTitle?: boolean | Record<string, any> | string | null;
  agyAutoCompactOverride?: string;
  agyDisableEmbeddedRipgrep?: boolean;
}

export interface SaveGlobalCliSettingsPayload {
  chatCompression?: ChatCompressionConfig;
  maxSessionTurns?: number;
  requestTimeoutMs?: number;
  fileFiltering?: FileFilteringConfig;
  sessionRetention?: SessionRetentionConfig;
  rawJson?: string;
  agyAgentMode?: string;
  showThinking?: boolean;
  orchestrator?: Record<string, any> | null;
  usageIndicators?: string[] | null;
  permissions?: AgyPermissionsConfig | null;
  useG1Credits?: boolean;
  showHeadlessSessions?: boolean;
  terminalTitle?: boolean | Record<string, any> | string | null;
  agyAutoCompactOverride?: string;
  agyDisableEmbeddedRipgrep?: boolean;
}

export interface AgyPluginComponentCounts {
  agents: number;
  hooks: number;
  mcpServers: number;
  rules: number;
  sidecars: number;
  skills: number;
  themes: number;
}

export interface AgyPluginValidationResult {
  success: boolean;
  target: string;
  strict: boolean;
  issues: string[];
  errors?: string[];
  warnings?: string[];
  notes?: string[];
  agentPluginsSpec?: boolean | null;
  components?: AgyPluginComponentCounts | null;
  rawOutput: string;
}

export interface AcpAuthMethod {
  id: string;
  name: string;
  description?: string | null;
}

export interface AgentCapabilitiesState {
  supportsResume: boolean;
  supportsClose?: boolean;
  supportsLoad?: boolean;
  supportsList?: boolean;
  supportsFork?: boolean;
  supportsImage: boolean;
  supportsAudio?: boolean;
  supportsEmbeddedContext: boolean;
  supportsAdditionalDirs: boolean;
  supportsSystemPromptAppend: boolean;
  supportsAutoReview?: boolean;
  supportsAuthLogout?: boolean;
  agentName?: string | null;
  agentVersion?: string | null;
  authMethods?: AcpAuthMethod[];
}

export interface ContinuationResult {
  newSession: Session;
  continuationMessage: Message;
}

export type CliEngine = string;

export interface EngineCapabilities {
  transport: string;
  supportsPlugins: boolean;
  supportsLiveModelDiscovery: boolean;
  supportsMcpConfig: boolean;
  supportsMcpImportFromGemini: boolean;
  supportsSkillSync: boolean;
  supportsReasoningEffort: boolean;
  supportsAgentPersona: boolean;
  supportsOrchestratorSettings: boolean;
  supportsNativeCompress: boolean;
  supportsCliInstall: boolean;
  supportsLoginLaunch: boolean;
  supportsSystemPromptAppend: boolean;
  supportsConcurrentSteer: boolean;
}

export interface ModelOptionDto {
  value: string;
  label: string;
}

export interface ModelOptionGroupDto {
  group: string;
  options: ModelOptionDto[];
}

export interface EngineSlashCommandMeta {
  id: string;
  label: string;
  title: string;
  description: string;
  category: string;
}

export interface EngineDescriptor {
  id: string;
  displayName: string;
  shortName: string;
  badgeIcon: string;
  description: string;
  defaultModel: string;
  fallbackTestModel: string;
  globalSettingsHint: string;
  workspaceInstructionsHint: string;
  installHint: string;
  installed: boolean;
  binaryPath?: string | null;
  binaryDir?: string | null;
  inUserPath: boolean;
  cliVersion?: string | null;
  capabilities: EngineCapabilities;
  modelGroups: ModelOptionGroupDto[];
  extraSlashCommands: EngineSlashCommandMeta[];
}

export interface CliEnginesStatus {
  activeEngine: CliEngine;
  geminiInstalled: boolean;
  geminiPath?: string;
  agyInstalled: boolean;
  agyPath?: string;
}

export interface CliPathStatus {
  geminiPath?: string;
  geminiDir?: string;
  geminiInUserPath: boolean;
  agyPath?: string;
  agyDir?: string;
  agyInUserPath: boolean;
}

export interface PathAddResult {
  success: boolean;
  message: string;
  targetDir: string;
  alreadyInPath: boolean;
}

export interface AgyPluginHookEntry {
  event: string;
  command: string;
  hookName?: string;
}

export interface AgyPluginInfo {
  name: string;
  enabled: boolean;
  version?: string;
  displayName?: string;
  description?: string;
  source?: string;
  path?: string;
  skills?: string[];
  rules?: string[];
  mcpServers?: string[];
  logo?: string;
  hooks?: AgyPluginHookEntry[];
  needsReview?: boolean;
}

export interface AgyPluginOpResult {
  success: boolean;
  message: string;
}

export interface CreateCustomPluginRequest {
  name: string;
  displayName?: string;
  description?: string;
  includeSkill: boolean;
  skillName?: string;
  includeMcp: boolean;
  includeRules: boolean;
  includeAgent: boolean;
  agentName?: string;
}

export interface AkboPoolConfig {
  centralPoolDir: string;
  stageOnly: boolean;
  cliOnlyMode?: boolean;
}

export interface AkboCliInstallStatus {
  localInstalled: boolean;
  localVersion?: string | null;
  globalAkboAvailable: boolean;
  pluginDir: string;
  standaloneInstalled?: boolean;
  standaloneVersion?: string | null;
  standaloneDir?: string;
}

export interface McpRuntimeDiagnostics {
  engine: string;
  active_servers: string[];
  preloaded_count: number | null;
  admin_blocked: boolean;
  preload_timeout: boolean;
  server_errors: string[];
  latest_log_path: string | null;
}

export interface AgyUsageBucket {
  id: string;
  name: string;
  description: string;
  window: string;
  remainingFraction?: number | null;
  remainingAmount?: number | null;
  resetTime?: string | null;
}

export interface AgyUsageGroup {
  name: string;
  description: string;
  buckets: AgyUsageBucket[];
}

export interface AgyUsageReport {
  success: boolean;
  description?: string | null;
  groups: AgyUsageGroup[];
  error?: string | null;
  fetchedAt: string;
}

export interface AgyLoginStatus {
  signedIn: boolean;
  summary: string;
  rawOutput: string;
}

export interface AgyConversationItem {
  id: string;
  size: string;
  modified: string;
  status: string;
  title: string;
}

export interface AgyConversationsListResult {
  totalCount: number;
  totalSize: string;
  items: AgyConversationItem[];
  rawOutput: string;
}

export interface AgyConversationOpResult {
  success: boolean;
  message: string;
  output: string;
}

export type {
  AgentSaveScope,
  SuggestedAgentDraft,
  SuggestWorkspaceAgentsResult,
} from "./utils/agentSuggestions";

export interface PowerToolStatus {
  id: string;
  displayName: string;
  binaryName: string;
  description: string;
  installed: boolean;
  source: string;
  binaryPath?: string | null;
  version?: string | null;
  wingetId: string;
  githubRepo: string;
  manualInstallCommand: string;
  updateAvailable?: boolean;
  pinnedVersion?: string | null;
}

export interface PowerToolInstallResult {
  success: boolean;
  toolId: string;
  method: string;
  message: string;
  status: PowerToolStatus;
}

export interface SecretFinding {
  file: string;
  line: number;
  ruleId: string;
  matchPreview: string;
  engine: string;
}

export interface SecretScanReport {
  findings: SecretFinding[];
  scannerUsed: string;
  scannedFiles: number;
}

export interface AgyAgentPersona {
  name: string;
  description?: string | null;
  source: string;
  scope?: string | null;
  filePath?: string | null;
  model?: string | null;
  tools?: string[];
  subagent?: boolean | null;
  mainAgent?: boolean | null;
  commandExecutionPolicy?: string | null;
  body?: string | null;
  extraFrontmatter?: string | null;
}

export interface GeminiSandboxReadiness {
  hasSandboxDockerfile: boolean;
  sandboxDockerfilePath: string;
  npxMcpServers: string[];
  customSandboxImageConfigured: boolean;
  recommendedDockerfile: string;
}

export interface GeminiExtensionInfo {
  name: string;
  version?: string | null;
  description?: string | null;
  path: string;
  scope: string;
  isSymlink: boolean;
  contextFileName?: string | null;
  mcpServers: string[];
  hasHooks: boolean;
  excludeToolsCount: number;
}

export interface DailyTokenStat {
  date: string;
  tokens: number;
  turns: number;
}

export interface PolicyRuleWarning {
  file: string;
  scope: string;
  line: number;
  message: string;
}

export interface ThemeJsonInfo {
  exists: boolean;
  path: string;
  themeNames: string[];
}

export interface GeminiRuntimeInsights {
  heatmapDays: DailyTokenStat[];
  totalTokens: number;
  activeDays: number;
  currentStreak: number;
  tmpFilesCount: number;
  tmpTotalBytes: number;
  themeJson: ThemeJsonInfo;
  policyWarnings: PolicyRuleWarning[];
  policyFilesScanned: number;
}

export interface GitPreflightAkboIssue {
  file: string;
  ruleId: string;
  title: string;
  severity: string;
  matchedRule: string;
}

export interface GitPreflightReport {
  passed: boolean;
  scannerSecrets: string;
  akboAvailable: boolean;
  akboCheckedFiles: number;
  secretFindings: SecretFinding[];
  akboViolations: GitPreflightAkboIssue[];
  summary: string;
}

export interface GitDiffReviewReport {
  reviewMarkdown: string;
  filesReviewed: string[];
  usedAkboInvariants: boolean;
  durationMs: number;
  engine: string;
  model: string;
}

export interface DraftWorkspaceInstructionsResult {
  content: string;
  source: string;
  durationMs: number;
  engine: string;
  model: string;
}

export interface AkboImpactFilesResult {
  targetFile: string;
  relatedFiles: string[];
  akboAvailable: boolean;
  source: string;
}

export interface AkboStagedProposal {
  id: string;
  targetUnitId: string;
  domain: string;
  action: string;
  title: string;
  proposedRule: string;
  reason: string;
  timestamp: string;
  status: string;
}

export interface AkboStagedListResult {
  akboAvailable: boolean;
  proposals: AkboStagedProposal[];
  workspacePath: string;
}

export interface QuickExplainResult {
  explanationMarkdown: string;
  usedAkboInvariants: boolean;
  durationMs: number;
  engine: string;
  model: string;
}

export interface SessionHandoffSummaryResult {
  summaryMarkdown: string;
  filesCount: number;
  durationMs: number;
  engine: string;
  model: string;
}

export interface GeneratedSkillResult {
  skillName: string;
  skillMarkdown: string;
  source: string;
  durationMs: number;
  engine: string;
  model: string;
}

export interface CodeSearchMatch {
  file: string;
  line: number;
  column: number;
  snippet: string;
}

export interface CodeSearchReport {
  engine: string;
  matches: CodeSearchMatch[];
  truncated: boolean;
  toolInstalled: boolean;
  message?: string | null;
}

export interface OsvVulnerabilityItem {
  packageName: string;
  installedVersion: string;
  fixedVersion: string;
  vulnId: string;
  severity: string;
  summary: string;
  sourcePath: string;
}

export interface OsvAuditReport {
  toolInstalled: boolean;
  findings: OsvVulnerabilityItem[];
  message: string;
  aiUpgradePlan?: string | null;
  engine?: string | null;
  model?: string | null;
}






