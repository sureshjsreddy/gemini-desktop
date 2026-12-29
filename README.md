# 🚀 Gemini Desktop

[![Release](https://img.shields.io/github/v/release/sureshjsreddy/gemini-desktop?style=flat-square&color=38bdf8)](https://github.com/sureshjsreddy/gemini-desktop/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg?style=flat-square)](LICENSE)
[![Tauri v2](https://img.shields.io/badge/Tauri-v2-blue?style=flat-square&logo=tauri)](https://v2.tauri.app)
[![Svelte 5](https://img.shields.io/badge/Svelte-5-FF3E00?style=flat-square&logo=svelte)](https://svelte.dev)
[![Rust](https://img.shields.io/badge/Rust-2024-black?style=flat-square&logo=rust)](https://www.rust-lang.org)
[![Tailwind CSS v4](https://img.shields.io/badge/Tailwind-v4-38bdf8?style=flat-square&logo=tailwindcss)](https://tailwindcss.com)

A modern, blazing-fast native desktop application for interacting with **Gemini CLI (`gemini`)** and **Antigravity CLI (`agy`)** via a pluggable engine/transport runtime and the **Agent Client Protocol (ACP)** over standard I/O (JSON-RPC). Built from the ground up with **Tauri v2**, **Rust**, and **SvelteKit / Svelte 5**.

---

## ✨ Features

- **🔌 Pluggable Multi-CLI Engine, Quota & Trajectory Maintenance**
  - **1-Click Engine Switching**: Switch seamlessly between **Gemini CLI (`gemini`)** and **Antigravity CLI (`agy`)** directly from the chat header pill (`<EngineSwitcher />`), sidebar footer badge, or setup/settings modals, backed by the extensible Rust `CliEngineAdapter` registry (`src-tauri/src/engines/`, encapsulating CLI args, workspace trust, and env injection) and `TransportProtocol` seam (`src-tauri/src/transports/`).
  - **Live CLI Model Catalogs, ACP Capabilities & `/model` Switching**: Queries live model catalogs (`agy models` with ANSI-stripped stderr error surfacing on `agy 1.6.5+` / Gemini CLI v0.67+–v0.75+ `outputTokens` & `gemma-4-31b-it` / `Gemma 4` catalog updates) plus live ACP `acp-session-capabilities` model discovery (reloaded automatically when reopening Workspace Settings) from a single `engineStore` catalog source, displays context & output limits (`formatContextLimitLabel`), supports mid-session `/model <name>` switching (`set_active_session_model`, never forwarding `"auto"`), supports Antigravity `orchestrator` + **`Gemini Helium`** (`gemini-helium-xhigh`/`high`/`medium`/`low`) + thinking/effort presets + `gemini-4-*` frontier tiers, remembers workspace models per engine, defaults Gemini connection probes to `auto`, and displays safe `auto (fallback)` labels consistently across header, sidebar footer, and modals.
  - **Account Quota, Login Lifecycle, Global Settings & Runtime Insights (`agy` 1.5.26–1.6.4+ / Gemini CLI v0.69–v0.75+)**: Sign in/out natively via top-level `agy login` (`noBrowser`), `agy login --status`, and `agy logout` (`CliSetupModal.svelte`), monitor 5-hour/weekly quota windows (fractional `remaining_fraction`, count-based `remainingAmount`, `"Quota info unavailable"` fallback, informational tier groups, and `/usage` passthrough to ACP on `agy 1.5.31+` alongside local `/quota`), inspect ACP server `agentInfo` & `authMethods`, configure `agentMode` (incl. `default` / `request review`), opt-in `useG1Credits` (off by default), `showHeadlessSessions` (`on` by default), opt-in `terminalTitle` (`off` by default, preserving custom non-boolean objects), `orchestrator.planner`/`executor` (case-insensitive model IDs with legacy fallback and key-preserving merge), `usageIndicators`, `permissions` (`allow`/`ask`/`deny` rules with live `ask`-overrides-`allow` conflict warnings), and proxy settings with automatic `[REDACTED]` credential masking/preservation on save (plus shared JSONC comment/trailing-comma parsing, Windows lock-retry reads/renames, corrupt-read overwrite guards across `settings.json`/`mcp_config.json`/auth sync, and atomic symlink-preserving writes), tune Gemini CLI `model.requestTimeoutMs` (60s/3m/5m/15m presets), inspect/compact/prune saved Antigravity CLI trajectories (with automatic summary DB compaction/vacuum in `agy 1.6.4+`), or open the **Runtime & Usage** tab in Gemini CLI mode (`CliSettingsModal.svelte`) to view a 16-week daily token heatmap, `~/.gemini/theme.json` status, `~/.gemini/tmp/` storage usage, and `.gemini/policies/*.toml` RE2/`commandRegex` lint diagnostics.
  - **Instant PATH Health Banner, Setup Power Tools & Windows User Env Sync**: Scopes binary status and `PATH` checks strictly to the selected engine with 1-click user `PATH` repair (`<CliPathStatusBanner />`), non-secret Google Cloud User Environment sync (`GOOGLE_CLOUD_PROJECT` with `GOOGLE_CLOUD_PROJECT_ID` fallback, syntax-validated `GOOGLE_CLOUD_LOCATION` incl. `us`/`eu` multi-regions, `GOOGLE_GENAI_USE_VERTEXAI`, `AGY_ADC_AUTH`), 1-click CLI login launchers (`gemini` / `agy`), native Service Account JSON picking, hardened `--disable-slash-commands` / `--print-timeout` live checks, unified `--list-models` fallback auth/CWD execution, HTTP `403`/`407`, `ALL_PROXY`, TLS/HTTPS, and Vertex region diagnostics, plus a dedicated **Power Tools** tab (`CliSetupModal.svelte`, deep-linkable via `modalManager.openWithTab("cli-setup", "tools")`) to detect and install optional zero-token local tools—standalone `akbo-cli@4.0.0` (`npm`, zero plugin files), `gitleaks`, `osv-scanner`, `ast-grep`, and `ripgrep` (WinGet first with TLS 1.2 SHA256-verified GitHub Release fallback into `%LOCALAPPDATA%\GeminiDesktop\tools\`).

- **🔗 Universal Code Location, `conversation://` & Resource Link Navigation**
  - **Interactive File Link Pills**: Click any code reference (e.g. `api/main.py:179`, `file.ts:42`, `PROJECT_ANALYSIS.md`) directly within the chat to immediately open it in your preferred editor.
  - **`conversation://` Trajectory References**: Recognizes `conversation://` links natively, switching to matching local sessions or copying the conversation ID with `agy --conversation` CLI guidance without triggering missing-file dialogs.
  - **Line & Column Goto**: Seamlessly parses `:line`, `:line:col`, `:line-line2`, and `#Lline`, launching VS Code (`code`), Cursor (`cursor`), or Windsurf (`windsurf`) via `-r -g` jumping directly to the targeted line without console flashing.
  - **Fuzzy Workspace Search**: Automatically locates referenced files across subdirectories (e.g. `backend/api/main.py`) when relative paths omit parent folders.
  - **Antigravity Brain Artifact Resolution**: Opens internal session reports and deliverables stored in `.gemini/antigravity/brain/...` without repository pollution.
  - **DOMPurify Link Target Protection**: Protected `data-path` embedding guarantees clicks are never dropped due to HTML sanitizer URI filtering.
  - **Interactive "Create & Open"**: Automatically offers to scaffold missing directories and files on demand when clicking references to uncreated files.

- **⚡ Native Agent Client Protocol (ACP) & Resilient Engine Runtime**
  - Full bidirectional JSON-RPC streaming directly over the child CLI process `stdin`/`stdout`, with ACP `session/close` lifecycle cleanup (`sessionCapabilities.close` on delete, rewind, and continuation), native upstream `session/fork` (`sessionCapabilities.fork` on both full-tail forks and per-turn forks via `messages.acp_message_id` / `_meta.jetbrains.air.fork.messageId`), advertised `agentCapabilities` tracking (`supports_load`, `supports_list`, `supports_auth_logout`, `agentInfo`, `authMethods`, plus live `acp-session-capabilities` model updates and `/model` runtime switching), `_meta.antigravity.eagerMcpServers` eager MCP preloading, `-32002` recovery across `session/resume`, `session/set_model`, and `session/set_mode`, live retry status banners (`[Retry ...]` extracted from `agent_thought_chunk` into `acp-retry-notice`), actionable error banners (5-hour rolling quota `Select another model` gated on alternate model family availability & `Check Usage`, empty organization prepaid / `Out of AI credits` `Learn more`, `third-party quota reached`, repeated `"quota quota"` deduplication, `plan-locked` / `/upgrade` plan limits, GCP org policy / paid billing region restrictions, non-retryable `model_unavailable`, retryable `timeout`, HTTP 403 appeal links, `ALL_PROXY` proxy hints, `GOOGLE_CLOUD_LOCATION` region errors, fast-failed Node/Go/Schannel TLS/network `network_tls` and sandbox `npx`/`npm` `sandbox_npm_missing` banners, media rejection details, combined reasoning/output limits), and `session/resume` recovery that seeds recent prior SQLite turns when falling back to `session/new`.
  - Resilient JSON-RPC ID parsing and `stopReason: "end_turn"` completion handling across Gemini CLI and Antigravity CLI (`agy`) inside the modular `src-tauri/src/acp_client/` runtime and `acpBridge.ts` frontend listener bridge (forwarding `PreToolUse`-rewritten `tool_call_update` parameters, appending consecutive identical streaming chunks without dropping them, and clearing superseded same-`tool_call_id` queued prompts when `ask_question` arrives), cleanly separating successful tool outputs from `status === "failed"` errors, hardening ACP `fs/read_text_file` & `fs/write_text_file` against unsafe UNC/device paths, NTFS Alternate Data Streams (`:stream`), reserved Windows DOS device names, symlink/junction escapes, and sensitive writes (`.env*`, `.vscode`, `.git`, `mcp_config.json`, `oauth_creds.json`, `hooks.json`), validating canonical MCP HTTP URLs and framing headers without echoing credentialed URLs (`agy 1.6.4+`), normalizing two-slash `file://C:/...` URIs, shared ANSI/control-char stripping, and UTF-8 truncations safely (`truncate_utf8_with_ellipsis`), and executing ACP `terminal/create` under Win32 Job Objects with bounded timeout termination and PowerShell quoting.
  - Non-blocking real-time model steering mid-flight with mode-aware steering prompts.
  - Interactive **Tool Execution Permission Intercepts & Persistent Grant Guards** — parse `agentCapabilities._meta.antigravity.autoReview`, never auto-approve sensitive paths (`.env*`, `.git`, `.vscode`, `.gemini`, `hooks.json`, `mcp_config.json`, `mcp.json`, `config.json`), `Ask`/`force_ask` reasons, or `autoReview` escalations in `auto_edit` mode; strip persistent `"Always allow"` options on escalated/sensitive/root/wildcard/read-to-write/inline env-var override prompts (`filter_permission_options_for_request`) with `Sensitive Target` / `One-time only` badges; display requesting subagent badges (`requesting_subagent`); reject edit approvals with a growing **Amend & Reject...** note queued as follow-up guidance; and inspect escalation trigger badges, hunk-aware `--`/`++` `edit_file` diffs, MCP `server_name`/`tool_name` metadata (`_meta['gemini-cli'].mcp`), decoded `file:///` target paths, and shell commands (`CommandLine`/`command`/`cmd`) before changes occur on your machine.

- **🎛️ Unified Command Palette (`Ctrl+P` / `Ctrl+Shift+P`) & Composer Actions (`/`)**
  - Instant fuzzy discovery and execution of navigation targets, tools, and actions across the workspace.
  - Quick-switch between active conversations, trigger slash actions (`/plan`, `/browser`, `/templates`, `/agents`, `/diff`, `/terminal`, `/mcp`, `/usage`, `/quota`, `/plugins`, `/compact`, `/setup`, `/settings`, `/doctor`), and toggle color themes (`Dark`, `Light`, `System`), both by typing `/` in the composer and from **Add Context (`+`) -> Actions**.
  - Accessible via global hotkeys `Ctrl+P` / `Ctrl+Shift+P` and sidebar search button with full keyboard arrow navigation.

- **🌿 Conversation Forking & Branching from Any Turn**
  - Branch any active discussion from any assistant response into an independent session without modifying original conversation history (using native ACP `session/fork` on full-tail forks when advertised by the CLI, or clean SQLite branching + context seeding on partial-history forks).
  - Dedicated `Fork` action button on each turn generates an atomic cloned session in SQLite with all preceding context and prompt history intact.

- **✨ Living Now Capsule, 1-Line Work Receipt & Progress Inspector**
  - **Living Now Capsule**: Displays a calm, jump-free progress capsule (`ToolCallGroup.svelte`) during active agent turns—combining a compact phase/ACP milestone stepper (preserving 4-state `pending` / `in_progress` / `completed` / `failed` task states), single-line live focus with read/search burst grouping, wall-clock elapsed timer, and clickable modified-file / command chips.
  - **1-Line Work Receipt & Subagent Cards**: Collapses completed turns into a clean summary receipt (`✓ Updated 2 files • Ran 2 commands • 1m 42s`) with an expandable `[Inspect]` timeline drawer offering `All`, `Files`, `Commands`, `Subagents`, and `Errors` filter pills, dedicated subagent & swarm step cards (`invoke_subagent`, `define_subagent`, `swarm` with role, workspace mode, model badges, and brief previews), plus one-click `Expand All / Collapse All`.
  - Semantic human-friendly task titles (`resolveHumanFriendlyTitle`) extracted dynamically from task parameters (`cargo test`, `CliSetupModal.svelte`) without raw machine identifiers or emoji clutter.
  - True thinking-only duration accumulation (`beginThinkingSegment`/`pauseThinkingSegment`/`finalizeThinkingDurationMs`, excluding tool runs and streaming text) alongside wall-clock turn duration tracking ($\Delta t = t_{\text{assistant}} - t_{\text{user}}$), live ticking elapsed counters on active thinking and running tool steps (`ToolCallNode.svelte`), and human-readable formatting (`formatDuration`: `0.4s`, `24s`, `2m 15s`, `1h 12m`).
  - Comprehensive turn metadata in the message footer (`3:45 PM • 2m 15s • ~1,450 tokens`).

- **📎 Antigravity-Style Add Context (`+`), Rich `@` Mentions, Browser & Multimodal Attachments**
  - **Unified Add Context (`+`) Hub**: Organize attachments and workflows into **Files & Folders**, **Mentions (`@`)**, **Actions (`/`)**, and **Browser (`/browser`)** directly inside `ChatPromptComposer.svelte`.
  - **Expanded `@` Mentions with Subsequence Fuzzy Search**: Type `@` to browse or fuzzy-filter (`@cpc` → `ChatPromptComposer.svelte`) across workspace files/folders, **`@rules:`** (workspace `AGENTS.md`, `GEMINI.md`, `.agents/rules/*.md`, global `~/.gemini/` & plugin `rules/`, capped at 24 KB via `list_context_rules`), **`@conversation:`** (FTS5 & title search over past chats via `search_mention_sessions` + bounded chronological transcripts), **`@terminal:`** (8 KB capped output from the integrated terminal), **`@agent:`** custom personas, and Git context presets (`@git:diff`, `@git:staged`, `@git:status`).
  - **Compact Quote & Web URL Context Chips**: Clicking **Quote** on any message or selection (`ChatView.svelte`) attaches a compact `quote` chip instead of flooding the prompt box with raw markdown, while **Add Context → Browser → Attach URL / Localhost** validates `http://` / `https://` URLs (`normalizeAttachUrl`) as clickable `url` chips.
  - **Browser Automation (`/browser`)**: Invoke `/browser <task>` natively via Antigravity CLI's built-in `chrome_devtools` subagent (`npx chrome-devtools-mcp`) or expand cleanly for Gemini CLI browser MCPs, paired with 1-click **Chrome DevTools** (`chrome-devtools-mcp@latest`) and **Playwright** MCP presets.
  - **Drag-and-Drop, Screenshot Pasting, Media-Only Prompts & OpenDocument Support**: Drag and drop code files, PDFs, spreadsheets, Microsoft Office and **OpenDocument** (`.odt`, `.ods`, `.odp`) files, audio clips, videos (`mp4`, `mov`, `webm` within an 8 MiB cap and ISO BMFF non-zero duration validation), or screenshots (`Win+Shift+S` / `Ctrl+V` saved to `.gemini/attachments/`) onto the chat canvas; supports **media-only prompts** without text (omitting empty ACP `text` blocks and labeling queues/titles as `"(attached media)"`), dispatches capability-gated ACP `image` (32,768px header cap; HEIC/HEIF ISO-BMFF `ftyp` validation on `agy 1.6.5+`), `audio`, `video`, and `resource` blocks, and automatically falls back oversized non-image/non-audio files (>512 KiB text or >8 MiB binary/video) to `@path` references so large files never abort turns.
  - **Pre-Send Secret Shield (`scan_attachment_secrets`)**: Automatically screens attached text files in `ChatPromptComposer.svelte` on submit/queue via `gitleaks` or the built-in secret regex scanner and prompts for confirmation before sending flagged API keys or credentials.
  - Removable badge chips row with individual and "Clear All" dismiss controls.

- **📊 Context Window & Per-Turn Usage Telemetry**
  - Live session context occupancy meter in the chat header separating true context window occupancy (`usage_update`) from cumulative multi-step billing metrics against the 1M ceiling.
  - Visual color indicator and warning notification when approaching 750,000+ tokens with one-click recommendation to compact context.

- **💬 Empty-Only Prompt History Recall, Shell-Safe Math & Sanitized Markdown**
  - `↑` and `↓` arrow navigation (`promptHistory.ts` + `ChatPromptComposer.svelte`) cycles through past sent prompts when starting from an empty composer without clobbering active drafts.
  - XSS-safe markdown and `KaTeX` math rendering (`markdownMath.ts`, `streamingMarkdown.ts`, `DOMPurify`) with curated `highlight.js/lib/core` languages, `requestAnimationFrame`-coalesced incremental block streaming (`renderStreamingMarkdown`) to keep long responses fast, shell-variable safety (`$PATH`, `${VAR}` are never mistaken for inline math), safe `\label{}` macro support, safe `<agent-embed>` Markdown link conversion (`preprocessAgentEmbedTags`), and event-delegated code block copy buttons.

- **🎨 Adaptive OS Theme, Hover Live Preview & Syntax Highlighting**
  - **Adaptive (System Auto)** mode tracking Windows Light/Dark appearance (`prefers-color-scheme`) across configurable dark palettes + **Platinum Light**, alongside 6 tailored schemes (**Soft Dark (Eye Comfort, default)**, **Warm Dusk (Sepia Dark)**, **Platinum Dark**, **Gemini Aurora**, **Cyber Emerald**, and **Platinum Light**), live hover preview (`Esc` reverts), and comfortable text scaling.
  - Full theme-adaptive `highlight.js` syntax highlighting palette tuned for readable light and dark contrast.
  - Modernized theme-adaptive tool execution authorization banners.

- **🗂️ Workspace Explorer, Structural AST Search & Visual Studio-Style Git Changes (`Ctrl+Alt+L` / `Ctrl+Shift+G`)**
  - **Streamlined Right Dock Explorer**: Single-chrome tabbed right dock (`Explorer` / `Git`) with persisted panel width and active tab, live Git status badges (`M`, `A`, `U`, `D`, `R`, `!`) & folder activity dots directly in the tree, keyboard arrow navigation, preserved expanded directories across live refreshes, **Files / Text (`ripgrep` or built-in fallback) / AST (`ast-grep`)** search modes (`Ctrl+;`, excluding Markdown prose files by default when `lang` is unset, normalizing dotted `--lang` values like `.py` → `py`, surfacing `ERROR node`/warning/truncation notices with `N+ hits` indicators, and supporting Enter/Escape on the language filter), 1-click **Attach + Direct Callers** via AKBO (`get_akbo_impacted_files` using `akbo context --scope symbol --depth 1`), and attach / `@mention` / diff inspection.
  - **Cross-Version Git Changes Tool Window**: Compatible across Git `1.8` – `2.54+` (including unborn repositories and monorepo subdirectories) with single-spawn `git status --porcelain=v1 --branch` status polling, shared `<DiffViewer>` inspection, theme-adaptive UI, Staged/Unstaged diffing, 1-click Pull/Push/Commit & Push, AI Conventional Commit generation, **Pre-Commit Guard** (`git_preflight_guard`: 0-token `gitleaks`/built-in secret scan + `akbo check --staged`), **AI Review** (`git_review_diff_with_ai`: 1-turn code review grounded in `akbo invariants -f`), file filtering, `Working tree clean` summary, path-traversal guards on `git_undo_change`, and actionable recovery for `safe.directory` (`Trust Repository`) and non-Git folders (`Initialize Git Repository`).

- **📁 Split-Pane Workspace Workbench, AI Agent Suggester (`/agents`), CVE Audit & Dream Memory Review**
  - Searchable split-pane Workspace Management modal (`WorkspaceModal.svelte`) with native folder picking, 1-click EDR-safe folder creation (`create_workspace_directory`), live stack/Git/`GEMINI.md`/`AGENTS.md`/`.agent/` & global `~/.agents/skills` vs `~/.gemini/skills` precedence probing (`probe_workspace_context`), Gemini CLI v0.74+ sandbox `npm`/`npx` readiness checks & 1-click `.gemini/sandbox.Dockerfile` generation (`check_gemini_sandbox_npm_readiness`, `write_gemini_sandbox_dockerfile`), single-row Execution Approval Policy selector, 1-turn **Draft with AI** & **Save to `AGENTS.md`** (`draft_workspace_instructions` / `write_workspace_agents_md`), offline **Dependency Vulnerability Audit** (`audit_workspace_dependencies` via `osv-scanner` + optional 1-turn AI upgrade plan), and unsaved-change misclick guards.
  - Dedicated **Agents & Custom Personas (`/agents`) Modal** (`AgentsModal.svelte`) discovering flat `.md`, nested `<name>/agent.md`, symlinked `.gemini/agents/*.md`, and `agents.json` manifests across `.agents/agents/`, `.gemini/agents/`, `~/.gemini/config/agents/`, plugins, and `agy agent` CLI output—with an **AI Suggest** tab (`suggest_workspace_agents`) using 0-token `akbo harvest` + `invariants` digests into a 1-turn headless suggestion flow (`headless_ai.rs`, seamlessly using standalone `%LOCALAPPDATA%\GeminiDesktop\tools\akbo-cli` even when the `akbo` plugin is uninstalled), 1-click active `--agent` switching, in-place flat `.md` editing with preserved unrecognized YAML frontmatter (`extra_frontmatter`, `existing_file_path`), YAML/Markdown prompt authoring (`save_custom_agent_definition`), presets, local `agy 1.6.4+` 5-level subagent nesting notice, and safe directory-contained deletion.
  - **PR / Handoff Summaries & Debug Doctor Quick Explain**: Draft copyable PR/handoff notes from session or Git diffs (`summarize_session_changes` in `SessionChangesModal.svelte`), and request isolated inline **Quick Explain (1-Turn)** error breakdowns grounded in code snippets and `akbo invariants` in `DebugDoctorBanner.svelte` (`quick_explain_debug_error`) without cluttering persistent chat history.
  - Customize preferred models and custom system instructions per workspace profile.

- **💬 Multi-Session Chat & History**
  - Seamlessly switch between multiple conversation threads per workspace; skips auto-titling greetings/single non-code words in both Svelte and SQLite (`shouldAutoTitleFromPrompt`) and guards manual renames against `acp-session-info-update` overwrites.
  - Rename, export (Markdown/JSON), and delete sessions with ease.

- **🔍 Full-Text Search (SQLite FTS5)**
  - Embedded local-first SQLite database with `WAL` journal mode, composite session/message indexes, poison-safe locking, and transactional fork/rewind mutations.
  - Instant full-text search across previous conversations, code snippets, and responses with XSS-safe `<b>` highlight segment rendering (`parseHighlightSnippet`), plus full session-state pruning (`sessionCleanup.ts`) and mutex-serialized snapshot diffs (`session_diff.rs`).

- **📚 Reusable Prompt Templates & AI `SKILL.md` Generator**
  - Built-in prompt library for common developer workflows (Architecture Analysis, Test Generation, Code Refactoring, Documentation, Dead Code Detection), plus an inline 1-turn **Skill Generator** (`generate_workspace_skill` / `save_workspace_skill` in `TemplatesModal.svelte`) to draft and save workspace (`.agents/skills/<slug>/SKILL.md`) or global Antigravity skills grounded in repository context.
  - Add your own custom prompt templates with category filtering.

- **🖥️ Integrated Workspace Terminal Drawer (`Ctrl+` `)**
  - Toggleable PowerShell terminal drawer docked directly inside the desktop window (`Ctrl+` ` or status toggle).
  - Automatically executes commands inside the active workspace root with exit codes, execution duration, and full stdout/stderr capture.
  - Interactive history recall (`↑`/`↓`), clear commands (`clear`/`cls`), per-command **Attach** buttons (`terminalContextStore`, 8 KB cap) for `@terminal:` chat context chips, and engine-aware quick-action shortcuts (`git status`, `git diff --stat`, `dir`, plus `agy usage`, `agy agent`, `agy models`, `agy mcp`, `agy plugins` when running Antigravity CLI).
  - Height adjustment controls (standard drawer vs. expanded 65vh view).
  - 1-click **"Reload Gemini"** environment sync action (`restart_gemini_session`) to reload modified `.env` values into the AI session immediately.

- **🌱 Workspace `.env` & `.env.local` Auto-Injection**
  - Native parsing and security-filtered automatic injection of `.env` and `.env.local` variables located in the active workspace root.
  - Automatically passes secrets, custom tokens, and configuration variables directly to both Gemini CLI ACP processes and terminal commands while excluding untrusted proxy (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`) and TLS (`NODE_EXTRA_CA_CERTS`, `NODE_TLS_REJECT_UNAUTHORIZED`) overrides plus invalid `GOOGLE_CLOUD_LOCATION` values (`collect_workspace_dotenv_envs`).

- **🔒 Custom App Dialogs & Accessible Tooltips**
  - Sleek, non-blocking theme-adaptive modal dialogs (`alert`, `confirm`, `prompt`) replacing webview-freezing browser popups.
  - Full keyboard accessibility, destructive action warnings, and clean input prompts.
  - Universal tooltip framework with rich contextual guidance across all icon actions, sidebar controls, and tool intercept triggers.

- **🛡️ Process Management & Safety**
  - Strict non-null WebView Content Security Policy (`tauri.conf.json`) paired with native **Windows Job Objects** (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`).
  - Zero-process-spawn environment diagnostics using native Win32 Registry APIs (`RegOpenKeyExW`), single-pass `PATH` lookup + in-memory executable path caching (`CLI_PATH_CACHE`), and non-blocking `spawn_blocking` command execution without console window flashing (`hide_window` `CREATE_NO_WINDOW`).
  - Guarantees child CLI processes are terminated cleanly on exit without leaving orphaned background tasks.
  - Fallback mock / offline mode when the CLI is in standby.

- **🔌 Model Context Protocol (MCP) & Plugin Tool Aggregation**
  - Connect AI agents to local and remote tools, databases, and services via Model Context Protocol (MCP 2.0), supporting Gemini CLI `httpUrl`, `trust`, `timeout`, `includeTools`, and `excludeTools` fields alongside stdio and HTTP servers.
  - Dynamic multi-layer server aggregation across enabled Antigravity plugins, global settings (`mcp_config.json`), and workspace profiles (`.agents/mcp_config.json`), with strict ACP schema normalization (`httpUrl` / `env` / `headers` arrays) and single-pass plugin namespacing.
  - Automatic plugin argument path resolution and execution scoping, ensuring sidecar scripts and bundled MCP tools launch seamlessly in ACP mode, plus automatic ACP session reset when saving MCP or plugin changes.
  - Built-in 1-click presets for **Chrome DevTools** (`chrome-devtools-mcp@latest`), **Playwright Browser** (`@playwright/mcp`), **AKBO Knowledge & Dreaming** (`akbo-cli@4.0.0`), Local Filesystem, GitHub Docker, Postgres, Memory, and Brave Search.
  - Live MCP runtime diagnostics (`diagnose_mcp_runtime`) detecting Antigravity BAIC admin policy blocks, 5-second preload timeouts, and Gemini CLI `diagnose_gemini_mcp_entries` checks (non-local `http://` HTTPS warnings, missing host binary, `npx` sandbox readiness, and `mcp.allowed`/`excluded` blocks) directly in `McpModal.svelte` and `PluginsModal.svelte`.
  - Dual guided-form and monospaced raw JSON editors with live status toggle switches (`disabled: true`).

- **🧩 Plugins Hub, Gemini CLI Extensions Viewer & AKBO Central Knowledge Pool**
  - Dual-engine hub in `PluginsModal.svelte`: in **Gemini CLI (`gemini`)** mode, discovers user and project `~/.gemini/extensions/` & `.gemini/extensions/` (`gemini-extension.json` via `list_gemini_extensions`) with version, scope, symlink badges, `contextFileName`, MCP server pills, host-only hook warnings, and folder open controls; in **Antigravity CLI (`agy`)** mode, manages discovering (parsing both `agy 1.6.4+` string hook group names and structured hook entries before enriching commands from `hooks.json`), installing, repairing/updating, validating (`agy plugin validate --json` parsing `findings`, `errors`, `warnings`, and `notes` with `--strict` mode), enabling, importing (`--force` overwrite option for Claude/Gemini imports in `PluginsModal.svelte` / `CliSetupModal.svelte`), safely uninstalling with strict path-traversal rejection, and scaffolding Antigravity CLI (`agy`) plugins with YAML `description:` frontmatter in generated `rules/AGENTS.md` and live `mcp_<plugin>_<server>_` 64-character prefix budget warnings.
  - Built-in 1-click installation & **Repair / Update** for **AKBO Knowledge Oracle & Central Memory Pool** (`akbo`, backed by editable hooks/launchers/rules in `src-tauri/resources/akbo/`) bundling Hybrid AST Codebase Knowledge Graph (CKG) tools (Incremental TS `ts.Program`/`TypeChecker` + single-parse WASM tree-sitter, indexed $O(1)$ edge linking, hardened `node:vm` filter sandbox, deletion-aware watched MCP graph caching) + **No-MCP CLI fallback** (`cli.cjs` injecting `--central`, `search`, `impact`, `context --brief --raw`, `harvest --summary --no-write-skeleton`, `pool-sync`), lean `rules/AGENTS.md` pointer + `skills/akbo/SKILL.md` 1:1 CLI mapping, argument-safe `execFileSync` `SessionStart` turn-1 pool sync reporting `indexed`/`invariants` (`hooks/on-session-start.cjs`), fast `<5ms` Stop hook using `.pending` + pure-JS `.git/config` (`hooks/on-stop.cjs`), IDE fallback dynamic per-project pool routing (`AKBO_CENTRAL_POOL_DIR`, `AKBO_DISALLOW_DIRS`, dynamic `tools/call` `pool` injection & fallback `dir` guards), non-destructive repo-local `knowledge/` mirroring, workspace/plugin-local `node_modules`/global binary resolution before pinned `akbo-cli@4.0.0`, and `protojson`-compliant staged post-turn memory consolidation ("dreaming").
  - **Central Knowledge Pool, Dream Memory Review & Corporate No-MCP GUI Configuration**: Customize central memory repository paths (`~/.gemini/config/akbo_pool.json`), toggle `--stage-only` proposal review mode, inspect and **Approve / Approve All / Reject** pending `akbo dream` memory proposals directly in `PluginsModal.svelte` (`list_akbo_staged_proposals`, `resolve_akbo_staged_proposal`), toggle **CLI-Only Mode** (`cliOnlyMode`, omitting `mcp_config.json` when corporate BAIC policy disables MCP), inspect BAIC runtime blocks, detect outdated local installs (`Update to v4.0.0`), and install/update `akbo-cli@4.0.0` inside the plugin for offline/proxy-free plugin hook execution (or use standalone `akbo-cli` in **Power Tools** when you don't want plugin hooks/MCP).
  - Clean lifecycle uninstallation and disk directory cleanup.

---

## ⌨️ Keyboard Shortcuts

| Shortcut | Action | Scope |
| :--- | :--- | :--- |
| **`Ctrl + P`** / **`Ctrl + Shift + P`** | Open Unified Command Palette | Global |
| **`Ctrl + Alt + L`** | Toggle Right Dock (Workspace Explorer / Git Changes) | Global |
| **`Ctrl + Shift + G`** | Open Git Changes Tool Window | Global |
| **`Ctrl + ;`** | Focus Workspace Explorer File Search | Global |
| **`Ctrl + ` `** / **`Ctrl + ~`** | Toggle Integrated Workspace Terminal Drawer | Global |
| **`Ctrl + M`** | Toggle MCP Server Manager | Global |
| **`Ctrl + K`** | Open Full-Text SQLite FTS5 Search | Global |
| **`Ctrl + N`** | Start New Chat Session | Global |
| **`↑` / `↓`** | Navigate Prompt History (when prompt is empty or browsing history) | Prompt Textarea |
| **`/`** | Trigger Tools, Workflows (`/plan`, `/browser`, `/templates`) & Slash Commands Palette | Prompt Textarea |
| **`@`** | Trigger Context Mentions (`@rules:`, `@conversation:`, `@terminal:`, `@agent:`, `@git:`, Fuzzy Files) | Prompt Textarea |
| **`Enter`** | Send Prompt / Execute Terminal Command | Prompt / Terminal |
| **`Shift + Enter`** | Insert Newline in Prompt | Prompt Textarea |
| **`Esc` (×2 within 650ms)** | Guarded Prompt/Checkpoint Rewind (Prefills Empty Draft; Blocked While Streaming or Modal Open) | Chat Workspace |
| **`Esc`** | Close Open Modals / Autocomplete Popover | Global |

## 📥 Installation & Downloads

### 📦 Windows Package Manager (WinGet)

The recommended way to install and keep Gemini Desktop updated on Windows:

```powershell
# Install Gemini Desktop
winget install SureshJanakiReddy.GeminiDesktop

# Upgrade to latest release
winget upgrade SureshJanakiReddy.GeminiDesktop
```

### 💾 Direct Binary Downloads

Pre-built Windows binaries are automatically generated on every release:

1. Visit the [**Latest Releases**](https://github.com/sureshjsreddy/gemini-desktop/releases/latest) page.
2. Download either:
   - **`Gemini.Desktop_<version>_x64-setup.exe`**: Standard Windows setup installer (NSIS).
   - **`Gemini.Desktop_<version>_x64_en-US.msi`**: Windows WiX MSI installer.
   - **`GeminiDesktop-Portable.exe`**: Portable standalone executable (no installation required).
3. Run the installer or portable binary.

### Prerequisites
- **Operating System**: Windows 10/11 (64-bit).
- **Supported CLI Runtime(s)**: Ensure Google Gemini CLI (`gemini`) and/or Antigravity CLI (`agy`) are installed and accessible in your system `PATH` (or install/configure them from Setup Wizard / Settings).

---

## 🛠️ Tech Stack

| Layer | Technology |
| :--- | :--- |
| **Desktop Framework** | [Tauri v2](https://v2.tauri.app) |
| **Backend Language** | [Rust](https://www.rust-lang.org) (2024 Edition) |
| **Frontend Framework** | [SvelteKit 3](https://kit.svelte.dev) + [Svelte 5](https://svelte.dev) (Runes) |
| **Language** | [TypeScript 7](https://www.typescriptlang.org) |
| **Styling** | [Tailwind CSS v4](https://tailwindcss.com) + [Lucide Icons](https://lucide.dev) |
| **Markdown, Math & Syntax** | `marked`, `highlight.js`, `katex`, `DOMPurify` |
| **Database** | Embedded SQLite with FTS5 via `rusqlite` `0.44` (`bundled`) |

---

## 💻 Local Development Setup

### 1. Prerequisites
- **Node.js**: `v22.17` or later (`v24` used in CI)
- **Rust**: Latest stable toolchain ([rustup.rs](https://rustup.rs))
- **Tauri CLI**: Installed via npm or cargo

### 2. Clone & Install
```bash
git clone https://github.com/sureshjsreddy/gemini-desktop.git
cd gemini-desktop

# Install frontend dependencies
npm install
```

### 3. Run Development Server
```bash
npm run tauri dev
```
This boots Vite with hot-module reloading on `localhost:1420` and spawns the native Tauri desktop window.

### 4. Code Quality & Verification
```bash
# Run pure TypeScript utility unit tests
npm test

# Type check Svelte & TypeScript
npm run check

# Run Rust unit tests & Clippy lints
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --no-deps

# Validate Knowledge Base
akbo validate . -j
```

### 5. Build for Production
```bash
npm run tauri build
```
Compiled binaries and installers will be output to `src-tauri/target/release/bundle/`.

---

## 🤖 CI / CD

Automated builds and releases are managed via **GitHub Actions** (`.github/workflows/release.yml`):
- Pushing any tag matching `v*` (e.g. `v0.1.0`) triggers a build on `windows-latest`.
- Compiles the SvelteKit frontend and Rust release binary with LTO optimizations.
- Automatically publishes the release and attaches `.exe` installers, `.msi` packages, and standalone portable executables (`GeminiDesktop-Portable.exe`) to GitHub Releases.
- Manual triggers are also supported via `workflow_dispatch` in the GitHub Actions tab.

---

## 📄 License

This project is licensed under the [MIT License](LICENSE).
