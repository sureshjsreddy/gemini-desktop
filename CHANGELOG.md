# Changelog

All notable changes to Gemini Desktop are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [0.26.0] - 2026-12-29

### Added
- **Antigravity CLI (`agy 1.6.5`) Alignment**:
  - **HEIC / HEIF Image Attachments (`commands/session.rs`, `ChatPromptComposer.svelte`, `src/lib/utils/fileIcons.ts`)**: Added `image/heic` and `image/heif` MIME handling, `is_valid_heif_ftyp()` ISO-BMFF container brand validation inside `check_image_dimensions_within_limit()` (returning `Ok((0, 0))` for valid HEIC/HEIF containers), drag/drop and chip preview matching, and `IMG` badge icon metadata.
  - **`agy models` Failure Error Surfacing (`commands/setup.rs`)**: Added `format_agy_models_failure()` so `discover_gemini_models` surfaces ANSI-stripped single-line `stderr` (or non-zero `stdout`) errors instead of a generic empty-model message.

### Changed
- **Frontend Stack Modernization (0 `npm audit` Vulnerabilities)**:
  - Upgraded to **SvelteKit `3.7.0`** and **`@sveltejs/adapter-static` `4.0.2`** via `sv migrate sveltekit-3` (migrated `svelte.config.js` into `vite.config.js`, switched `$lib/*` to native `#lib/*` subpath imports in `package.json`, extended `$app/tsconfig` in `tsconfig.json`, and removed `tests/` from `tsconfig.json` `include`).
  - Upgraded **TypeScript** from `6.0.3` to **`7.1.2`** with `@sveltejs/ts-content-mapper` `0.2.2` configured in `tsconfig.json`; removed unused `export type { TreeNode };` re-export from `SolutionExplorer.svelte`.
  - Upgraded `svelte` (`5.63.0`, migrating 58 deprecated `{@const}` tags to `{const ... = $derived(...)}` across 15 `.svelte` files), `vite` (`8.4.6`), `svelte-check` (`4.8.2`), `@tauri-apps/cli` (`2.13.1`), `@tauri-apps/api` (`2.13.0`), `tailwindcss` (`4.3.5`), `dompurify` (`3.5.2`), `marked` (`18.4.5`), `katex` (`0.19.4`), and `highlight.js` (`11.13.0`), clearing all `npm audit` findings (`0` vulnerabilities).
  - Updated GitHub Actions release workflow (`.github/workflows/release.yml`) from `node-version: 20` to `24`.
- **Rust Stack & Edition 2024 Modernization (`src-tauri/Cargo.toml`, `commands/workspace.rs`, `commands/setup.rs`)**:
  - Updated Tauri crates together (`tauri 2.13.1`, `tauri-build 2.8.1`, `tauri-plugin-notification 2.8.1`, `tauri-plugin-opener 2.7.3`, `static_vcruntime 3.0.0`), resolving the `STATIC_VCRUNTIME` build warning.
  - Upgraded `rusqlite` `0.31` (`bundled-full`) → **`0.44`** (`bundled`, `libsqlite3-sys v0.41.0`), `similar` `2.6` → **`3.3`** (`inline`), `base64` `0.22` → **`0.23`**, and trimmed `tokio` from `full` to `["rt-multi-thread", "macros", "sync", "time", "fs", "process"]`.
  - Upgraded `windows-sys` `0.59` → **`0.101.0`** and bumped crate edition from `2021` to **`2024`** (renamed reserved keyword `gen` → `generation` in `commands/workspace.rs`, wrapped `std::env::set_var`/`remove_var` in `unsafe` blocks with `// SAFETY:` comments in `commands/setup.rs`).
- **Knowledge Base, Docs & Version Alignment**:
  - Minor bump from `0.25.0` to `0.26.0` across `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and `src-tauri/tauri.conf.json`.
  - Updated `README.md`, `AGENTS.md`, `ARCH-SYS-001` (`v1.3.0`), `ADR-001` (`v1.2.0`), `DEV-SVELTE-001` (`v1.24.0`), `DEV-RUST-001` (`v1.4.0`), `DEV-TEST-001` (`v1.27.0`), `PROD-ATTACH-001` (`v1.7.0`), `PROD-SETUP-001` (`v1.14.0`), and `knowledge/index.yaml`; preserved `PROD-UPDATE-001` (`v1.4.0`) WinGet `v1.28.0` PR title convention (`New version: SureshJanakiReddy.GeminiDesktop version <VER>`).
- **Test Coverage**:
  - Added Rust unit tests for HEIC/HEIF `ftyp` validation and HEIC ACP `image` block serialization (`commands/session.rs`) and `test_format_agy_models_failure_strips_ansi_and_surfaces_stderr` (`commands/setup.rs`).
  - Added frontend unit test covering `getFileIconMeta` for `.heic`, `.heif`, and `.webp` (`tests/pure-utils.test.mjs`).

---

## [0.25.0] - 2026-12-29

### Changed
- **AKBO `v4.0.0` Plugin Bundle, Preset & Power Tools Alignment (`src-tauri/resources/akbo/`, `commands/plugins.rs`, `commands/power_tools.rs`, `src/lib/utils/mcpPresets.ts`)**:
  - Bumped pinned `akbo-cli` from `3.7.0` to **`4.0.0`** across `AKBO_CLI_VERSION`, `PINNED_AKBO_CLI_VERSION` (`mcpPresets.ts`, propagating to `PluginsModal.svelte` and `AgentsModal.svelte`), `power_tools.rs` (`manual_cmd`), `plugin.json` manifest metadata, `cli.cjs`, `mcp.cjs`, `hooks/on-session-start.cjs`, `hooks/on-stop.cjs`, and `skills/akbo/SKILL.md` (requires Node `>=22.13.0` for built-in `node:sqlite` + FTS5 caching, git incremental invalidation, fail-fast large-repo guards, `--no-refresh`/`--stale-ok`, `--path`, and parallel WASM tree-sitter harvesting).
  - Slimmed always-on `src-tauri/resources/akbo/akbo-rules.md` (`rules/AGENTS.md`) by ~81.5% (`4,285` chars / ~`1,071` tokens -> `794` chars / ~`198` tokens), moving full command tables, `v4.0.0` flags, unit schemas, and `observe` parameters into on-demand `skills/akbo/SKILL.md`.
- **Fast Stop Hook & Index-Aware SessionStart Hook (`src-tauri/resources/akbo/on-stop.cjs`, `src-tauri/resources/akbo/on-session-start.cjs`)**:
  - Added pure-JS `.git/config` `resolveProjectNameFast()` to both hooks (falling back to `git` only for `.git` worktree/submodule files) to avoid spawning `git.exe` on every hook execution.
  - Updated `hooks/on-stop.cjs` to check `workspace/.akb` and `<pool>/.akb/sessions/.pending` (with `.checked` mtime fallback for legacy JSONL files) **before** creating pool directories or mirroring `knowledge/`, avoiding unnecessary disk walks on idle turns.
  - Updated `hooks/on-session-start.cjs` to surface `indexed: true/false`, `indexedFiles`, and `invariants` counts from `pool-sync` (or cheap pure-Node fallback), advising agents to run `harvest` / `--path` on unindexed repos and `--no-refresh` on indexed repos.
- **Version Alignment & Docs**: Minor bump from `0.24.1` to `0.25.0` across `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and `src-tauri/tauri.conf.json`; updated `README.md`, `PROD-PLUGIN-001` (`v1.19.0`), `PROD-MCP-001` (`v1.13.0`), and `knowledge/index.yaml` (`last_updated: "2026-12-29"`).
- **Test Coverage**: Updated `tests/pure-utils.test.mjs`, `commands/power_tools.rs`, and `commands/plugins.rs` assertions for `akbo-cli@4.0.0`, slim `rules/AGENTS.md` size/content, `.pending` marker, and `indexed`/`invariants` SessionStart reporting; added runtime assertions covering `indexed: false` / `invariants: 1`, idle Stop no-op (zero `.akb/` creation), and `.pending` dream triggering.

---

## [0.24.1] - 2026-12-28

### Fixed
- **Antigravity CLI (`agy 1.6.4`) Plugin List Hook Deserialization (`commands/plugins.rs`)**:
  - `agy plugin list --json` emits `"hooks"` as an array of hook group name strings (e.g. `["akbo-central-pool-sync"]`) instead of `AgyPluginHookEntry` objects, which caused Plugins Hub loading to fail with a JSON deserialization error whenever any plugin declared hooks.
  - Added `RawAgyPluginHook` (`#[serde(untagged)]`) and `deserialize_plugin_hooks` on `AgyPluginInfo.hooks` to accept both string hook group names and structured `AgyPluginHookEntry` entries while keeping the Tauri IPC contract unchanged. String-only entries deserialize to `None` so `parse_plugin_hooks_json` still enriches full read-only `SessionStart`/`Stop` command entries from `hooks.json`.
  - Extracted `parse_agy_plugin_list_json` and updated the enrichment check to `plugin.hooks.as_deref().unwrap_or_default().is_empty()`.
- **Standalone Power Tools `akbo-cli` Resolution in Harvest Digest (`commands/headless_ai.rs`)**:
  - `collect_akbo_harvest_digest` previously called `resolve_akbo_runner_for_home` (`standalone_tools_root = None`), causing AI agent suggestions (`suggest_workspace_agents`) to report `akbo-cli is not installed locally or on PATH`—and workspace rule/skill generation (`workspace.rs`) to silently fall back to `"lightweight"`—when the `akbo` plugin was uninstalled and standalone `akbo-cli` was installed via Power Tools.
  - Added `collect_akbo_harvest_digest_in_roots` and routed `collect_akbo_harvest_digest` to pass `Some(&power_tools::local_tools_root_dir())`.
  - Gated the now test-only `resolve_akbo_runner_for_home` helper with `#[cfg(test)]` to eliminate the release build `dead_code` warning.

### Changed & Verified
- **Version Alignment**: Patch bump from `0.24.0` to `0.24.1` across `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and `src-tauri/tauri.conf.json`; updated `README.md` with standalone `akbo-cli` harvest and `agy 1.6.4` string hook parsing notes.
- **Test Coverage**: Added `test_parse_agy_plugin_list_json_accepts_string_hook_names_and_entries` (`commands/plugins.rs`) and `test_collect_akbo_harvest_digest_in_roots_uses_standalone_cli_without_plugin` (`commands/headless_ai.rs`).
- **Verification**: Verified `npm test` (23/23 passing), `npm run check` (0 errors, 0 warnings), `cargo test --lib` (238/238 passing), `cargo check --release --bin gemini-desktop` (0 warnings), and `akbo validate . -j`.
- **Knowledge Base**: Updated `PROD-PLUGIN-001` (`v1.18.0`), `PROD-WS-001` (`v1.18.0`), `DEV-TEST-001` (`v1.26.0`), and `knowledge/index.yaml` (`last_updated: "2026-12-28"`).

---

## [0.24.0] - 2026-12-24

### Added
- **Antigravity CLI (`agy`) `v1.6.4` Parity & Validation Hardening**:
  - **Global CLI Settings (`commands/settings.rs`, `CliSettingsModal.svelte`, `types.ts`)**:
    - Added `showHeadlessSessions` (`on` by default) and opt-in `terminalTitle` (`off` by default) toggles in `CliSettingsModal.svelte` backed by `GlobalCliSettings` / `SaveGlobalCliSettingsPayload` and `apply_agy_structured_settings`. Non-boolean custom `terminalTitle` values are preserved untouched with a read-only Raw JSON / `/config` notice.
  - **Plugin Validation Component Counts & Themes (`commands/plugins.rs`, `PluginsModal.svelte`, `types.ts`)**:
    - Added `AgyPluginComponentCounts` (`agents`, `hooks`, `mcpServers`, `rules`, `sidecars`, `skills`, `themes`) and `agentPluginsSpec` parsing in `parse_plugin_validation_output`.
    - Rendered component count pills and `Agent Plugins spec` badges in the `PluginsModal.svelte` validation banner and updated the Validate tooltip to cover `auth.json` and themes.
  - **Canonical MCP HTTP URL & Framing-Header Validation (`mcpPresets.ts`, `commands/mcp.rs`, `McpModal.svelte`)**:
    - Added `validateMcpHttpUrl` / `validate_mcp_http_url` rejecting whitespace/control characters, non-HTTP(S) schemes, embedded credentials (without echoing raw URLs), empty trailing ports, invalid ports, and non-ASCII hostnames, and warning on non-local `http://` for both Gemini CLI v0.74+ and `agy 1.6.4+` OAuth HTTPS downgrade protection.
    - Added `findInvalidMcpHeaders` / `diagnose_agy_mcp_entries` flagging HTTP framing/hop-by-hop headers, invalid header names, control characters, and values exceeding 8192 bytes while permitting explicit `X-Goog-User-Project` headers; wired live errors/warnings and save-time gating into `McpModal.svelte` alongside same-origin OAuth header guidance.
  - **`ask_question` Queue Deduplication & Quota Recovery Polish (`permissionDiffs.ts`, `acpBridge.ts`, `acp_client/errors.rs`, `acpErrors.ts`, `engineModels.ts`, `ChatView.svelte`, `+page.svelte`, `AgentsModal.svelte`)**:
    - Added `enqueueToolPermission` to deduplicate identical `request_id` entries and clear superseded queued prompts sharing `session_id` + `tool_call_id` when an `ask_question` arrives.
    - Added `dedupe_adjacent_quota_word` / `dedupeAdjacentQuotaWord` and `format_quota_headline` to avoid repeated `"quota quota"` text.
    - Added `getModelFamilyKey` / `hasAlternateModelFamily` and gated the `"Select another model"` button in `ChatView.svelte` so it hides when no alternate selectable model family is available.
    - Documented `agy 1.6.4+`'s 5-level default local subagent nesting cap in `AgentsModal.svelte`.

### Fixed
- **`orchestrator` Schema Key Mismatch & Silent Overwrite (`commands/settings.rs`, `CliSettingsModal.svelte`)**:
  - Switched `CliSettingsModal.svelte` reads/writes from `orchestrator.plannerModel` / `orchestrator.executorModel` to `orchestrator.planner` / `orchestrator.executor` (with legacy fallback display and migration cleanup on save).
  - Added `merge_agy_orchestrator_settings` so structured saves merge onto the existing `orchestrator` object—preserving unrecognized keys such as `plannerEffort` / `executorEffort` written by `agy`'s `/model` picker—and delete keys explicitly sent as `null`.

### Changed & Verified
- **Version Alignment**: Bumped `gemini-desktop` to `0.24.0` across `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and `src-tauri/tauri.conf.json`; updated `README.md` with v0.24.0 capabilities.
- **Test Coverage**: Added Rust unit tests for `merge_agy_orchestrator_settings`, `showHeadlessSessions`, `terminalTitle` set/clear (`commands/settings.rs`), `components` / `themes` / `agentPluginsSpec` + `auth.json` validation (`commands/plugins.rs`), `validate_mcp_http_url` & `diagnose_agy_mcp_entries` (`commands/mcp.rs`), and `dedupe_adjacent_quota_word` (`acp_client/tests.rs`), plus frontend tests for URL/port/header guards, `enqueueToolPermission`, `dedupeAdjacentQuotaWord`, `getModelFamilyKey`, and `hasAlternateModelFamily` (`tests/pure-utils.test.mjs`).
- **Verification**: Verified `npm test` (23/23 passing), `npm run check` (0 errors, 0 warnings), `cargo test --lib` (236/236 passing), and `akbo validate . -j`.
- **Knowledge Base**: Updated `ARCH-ACP-001` (`v1.26.0`), `DEV-TEST-001` (`v1.25.0`), `PROD-MCP-001` (`v1.12.0`), `PROD-MODEL-001` (`v1.11.0`), `PROD-PLUGIN-001` (`v1.17.0`), `PROD-SETTINGS-001` (`v1.10.0`), `PROD-TOOL-001` (`v2.5.0`), `PROD-WS-001` (`v1.17.0`), and `knowledge/index.yaml` (`last_updated: "2026-12-24"`).

---

## [0.23.0] - 2026-12-23

### Added
- **Antigravity CLI (`agy`) `v1.6.1–v1.6.3` Parity & Security Hardening**:
  - **Plugin Hooks Review & Remote Logo Blocking (`commands/plugins.rs`, `PluginsModal.svelte`)**:
    - Blocked remote plugin logo rendering in `PluginsModal.svelte` (keeping `tauri.conf.json` CSP `img-src` strict without external `https:`; displaying monogram badges with zero CSP warnings) and added `sanitize_plugin_logo_url` in Rust to drop non-`https://`, credentialed, whitespace, and control-character URLs.
    - Added read-only `hooks.json` / `hooks/hooks.json` parsing (`AgyPluginHookEntry`, supporting both Antigravity named-group and portable Agent Plugins 1.1.0 formats) with JSONC support and plugin-root confinement (`is_path_confined_to_root`), plus `needs review` badges, an expandable read-only hook command viewer, and a pre-enable review confirmation prompt.
    - Updated the catalog install bar placeholder to document bare names (no `@<marketplace>` required) and `github.com` URLs.
  - **CLI Settings Alignment (`commands/settings.rs`, `CliSettingsModal.svelte`)**:
    - Added `default (request review)` option to `agyAgentMode`, opt-in `useG1Credits` toggle (off by default, with paid-credits notice), and `ask`-overrides-`allow` documentation with live duplicate-pattern conflict warnings.
  - **Expanded Error Classification & `retryable` Hints (`acp_client/errors.rs`, `acpErrors.ts`, `commands/setup.rs`, `types.ts`)**:
    - Added `retryable` field plus `model_unavailable` (non-retryable), `timeout` (retryable), Go/Schannel TLS patterns (`x509:`, `SEC_E_UNTRUSTED_ROOT`, `certificate verify failed`, `tls: failed to verify`, `unknown authority`), and GCP organization policy / paid billing region classification across ACP turns and `classify_agy_test_error`.
  - **Permission Card & Inline Env-Var Guards (`acp_client/policy.rs`, `acp_client/types.rs`, `acp_client/mod.rs`, `permissionDiffs.ts`, `ToolPermissionCard.svelte`, `+page.svelte`)**:
    - Mirrored `agy 1.6.1`'s dangerous inline env-var override guard (`HGMERGE`, `HG`, `CHGHG`, `P4*`, `DIFF`, `MERGE`, `PWD`, `PYTHONUSERBASE`, `PYTHONEXECUTABLE`, `PYTHONBREAKPOINT`, `RUNFILES_DIR`, `JAVABIN`, `JVM_FLAGS`) across Rust and TypeScript to disallow persistent `"Always allow"` grants.
    - Extracted and displayed `requesting_subagent` badges on ACP permission cards.
    - Added a growing (up to 5-row) **Amend & Reject...** textarea on edit approvals, queueing rejected feedback as a follow-up prompt since ACP `cancelled` outcomes drop free-form text.
  - **Greeting-Skipping Auto-Titles & `<agent-embed>` Links (`engineModels.ts`, `database.rs`, `+page.svelte`, `markdownMath.ts`, `markdown.ts`)**:
    - Added `shouldAutoTitleFromPrompt` (mirrored in SQLite `DbManager::should_auto_title_from_prompt`) to leave greetings, pleasantries, and single non-code words untitled, and tracked `manuallyRenamedSessionIds` so `acp-session-info-update` never overwrites user renames.
    - Added `preprocessAgentEmbedTags` to convert `<agent-embed>` tags outside code blocks/spans into safe clickable Markdown links instead of letting DOMPurify drop them silently.
- **In-Place Custom Agent Editing & Extra YAML Preservation (`commands/workspace.rs`, `commands/agent_suggest.rs`, `AgentsModal.svelte`)**:
  - Preserved unrecognized top-level YAML frontmatter blocks (`extra_frontmatter`, e.g., `agents:`, `skills:`, `rules:`, `plugins:`, `hooks:`, `mcpServers:`, `excludeDefaultComponents:`, `inheritCustomizations:`, and comments) when editing custom agent Markdown files via `AgentsModal.svelte`.
  - Added `existing_file_path` support in `save_custom_agent_definition_internal` to update flat `<name>.md` files in place while enforcing scope-root canonicalization and `.md` extension checks, plus custom model/policy option preservation and an `extra yaml` preview banner in `AgentsModal.svelte`.

### Fixed & Hardened
- **Shared JSONC Parser, Windows Lock Retries & Atomic Safe-Write Paths (`commands/mod.rs`, `commands/mcp.rs`, `commands/setup.rs`, `commands/settings.rs`, `commands/plugins.rs`)**:
  - Added shared `strip_jsonc`, `parse_jsonc_value`, `read_file_with_retry`, `rename_with_retry`, `read_existing_jsonc_for_merge`, and `write_file_preserving_symlink`.
  - Closed silent `{}` overwrite paths in `save_mcp_config_internal` and `save_gemini_auth_config`, added plugin-root symlink confinement (`is_path_confined_to_root`) during MCP bundle discovery, and switched config/manifest/hook reads to JSONC + retry.
- **Windows Plugin Lock Safety & Uninstall Reporting (`PluginsModal.svelte`, `commands/plugins.rs`)**:
  - Moved `restart_gemini_session` **before** `toggle_agy_plugin`, `install_agy_plugin`, `uninstall_agy_plugin`, and `import_claude_plugins_via_agy` so running plugin MCP servers release Windows directory locks prior to mutation.
  - Tightened `uninstall_agy_plugin_internal` so failed uninstalls are never masked when no local directory was actually removed.
- **ACP `tool_call_update` Rewrite Forwarding & Streaming Dedup (`acp_client/mod.rs`, `acpBridge.ts`)**:
  - Forwarded non-null `params` on `tool_call_update` so `PreToolUse` hook-rewritten arguments reach the UI (`payload.parameters ?? prev.parameters`).
  - Changed incremental streaming dedup from `!current.endsWith(cleanDelta)` to `!(is_done && current.endsWith(cleanDelta))` so repeated consecutive chunks are never dropped mid-stream.

### Changed & Verified
- **Version Alignment**: Bumped `gemini-desktop` to `0.23.0` across `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and `src-tauri/tauri.conf.json`; updated `README.md` with v0.23.0 capabilities.
- **Test Coverage**: Added tests for JSONC parsing (`commands/mod.rs`), `sanitize_plugin_logo_url` + portable `hooks.json` JSONC + root confinement (`commands/plugins.rs`), MCP JSONC + corrupt-write guard (`commands/mcp.rs`), `useG1Credits` (`commands/settings.rs`), `classify_agy_test_error` (`commands/setup.rs`), `model_unavailable`/`timeout`/Go TLS/org policy + inline env-var guard + `requesting_subagent` (`acp_client/tests.rs`), greeting-skipping DB auto-titles (`database.rs`), flat `.md` in-place editing + `extra_frontmatter` preservation (`commands/workspace.rs`), and frontend error/env-guard/title/`<agent-embed>`/balanced-paren `file://` helpers (`tests/pure-utils.test.mjs`).
- **Verification**: Verified `npm test` (22/22 passing), `npm run check` (0 errors, 0 warnings), `cargo test --lib` (233/233 passing), `akbo validate . -j` (29/29 valid units, 0 errors/warnings), and `npm run tauri build` (MSI & NSIS bundles generated).
- **Knowledge Base**: Updated `ARCH-ACP-001` (`v1.25.0`), `DEV-SVELTE-001` (`v1.23.0`), `DEV-TEST-001` (`v1.24.0`), `PROD-MCP-001` (`v1.11.0`), `PROD-PLUGIN-001` (`v1.16.0`), `PROD-SETTINGS-001` (`v1.9.0`), `PROD-SETUP-001` (`v1.13.0`), `PROD-TOOL-001` (`v2.4.0`), `PROD-WS-001` (`v1.16.0`), and `knowledge/index.yaml` (`last_updated: "2026-12-23"`).

---

## [0.22.0] - 2026-12-19

### Added
- **`Gemini Helium` Model Catalog & Live ACP Cache Refresh (`engines/agy.rs`, `engines/gemini.rs`, `engineModels.ts`, `WorkspaceModal.svelte`, `PROD-MODEL-001.yaml`)**:
  - Added the **Gemini Helium (Frontier)** model group (`gemini-helium-xhigh`, `gemini-helium-high`, `gemini-helium-medium`, `gemini-helium-low`) to `AgyEngineAdapter::static_descriptor`.
  - Added explicit `gemini-helium` / `gemini-helium-*` cross-engine fallback guards in `GeminiEngineAdapter::sanitize_model` and `sanitizeModelForEngine` so Helium IDs safely revert to `auto` when switching to `gemini`.
  - Updated `WorkspaceModal.svelte` to reload cached live/ACP discovered models (`gemini_desktop_discovered_models_<engine>`) whenever the modal opens and refreshed the custom model placeholder.
- **Media-Only Prompts & OpenDocument Attachments (`commands/session.rs`, `mentionFilter.ts`, `markdownMath.ts`, `+page.svelte`)**:
  - Added OpenDocument MIME mappings (`.odt`, `.ods`, `.odp`) in `build_attachment_acp_block_with_mime` and added `.pdf`, `.docx`, `.xlsx`, `.pptx`, `.odt`, `.ods`, and `.odp` to `FILE_EXT_PATTERN` so document links render as clickable file chips.
  - Added `build_acp_prompt_blocks` to omit empty leading `text` blocks on media-only ACP `session/prompt` payloads (`agy 1.6.1` alignment).
  - Added `formatAttachmentFallbackLabel` (`"(attached media)"`) in `mentionFilter.ts` so queued rows, user turns, and auto-generated titles for new conversations never appear blank on media-only submissions.
- **Expanded Quota, AI Credits & Plan-Locked Error Classification (`acp_client/errors.rs`, `commands/setup.rs`)**:
  - Classified `"Out of AI credits"` (`prepaid_empty`), `"third-party quota reached"` (`Third-party model quota reached`), and `"plan-locked"` / `"run /upgrade"` / `"Upgrade to keep going"` (`Plan or quota limit reached`) with model-switch guidance across both `classify_acp_error` and `classify_agy_test_error`.

### Fixed & Hardened
- **`ast-grep` Structural Search Filtering, Warnings & Truncation UX (`commands/power_tools.rs`, `SolutionExplorer.svelte`)**:
  - Added `build_ast_grep_run_args` to exclude Markdown prose globs (`!*.md`, `!*.mdx`, `!*.markdown`, `!*.MD`, `!*.MDX`) when `--lang` is omitted—preventing tree-sitter Markdown from matching `_` tokens inside code patterns across `CHANGELOG.md` / `*.md`—while normalizing leading `.` on explicit `--lang` filters (e.g. `.py` → `py`) and preserving explicit Markdown searches.
  - Added `build_ast_grep_notice` to surface `ERROR node`, `Warning:`/`error:` stderr guidance, and truncation warnings.
  - Added `codeSearchTruncated` tracking (`N+ hits` badge + truncation banner for Text and AST modes), `Enter`/`Escape` keyboard handlers on the `astLangFilter` input, and an inline AST syntax tip on empty results.
- **Settings File Corruption Guard & Atomic Symlink-Preserving Writes (`commands/settings.rs`)**:
  - Added `read_existing_settings_for_merge` so structured settings saves return an error instead of falling back to `{}` and overwriting unreadable or corrupt `settings.json` files (`agy 1.6.1` alignment).
  - Added `write_settings_preserving_symlink` to reject non-regular targets and write atomically through resolved symlinks via temp file + rename (POSIX `0o600`), preserving symlinked configs (`agy 1.5.32` alignment).
- **Search History Popup Raw HTML Leak & XSS Fix (`SearchModal.svelte`, `mentionFilter.ts`)**:
  - Removed stray `role="dialog" aria-modal="true" tabindex="-1" >` attributes left inside `<ModalShell>` that rendered as raw text in the Search History popup header.
  - Extracted `parseHighlightSnippet` and replaced `{@html res.snippet}` with safe bold/plain text segments so FTS5 `<b>...</b>` matches highlight cleanly without injecting raw HTML from conversation content.

### Changed & Verified
- **Version Alignment**: Bumped `gemini-desktop` to `0.22.0` across `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and `src-tauri/tauri.conf.json`; updated `README.md` with v0.22.0 capabilities.
- **Test Coverage**: Added unit tests for `gemini-helium` sanitization/presets, `formatAttachmentFallbackLabel`, `parseHighlightSnippet` (incl. raw HTML safety), `.ods` link classification (`tests/pure-utils.test.mjs`), `test_ast_grep_args_and_notice_helpers` (`power_tools.rs`), `test_settings_merge_guard_refuses_to_overwrite_corrupt_settings` (`settings.rs`), OpenDocument `.odt`/`.ods`/`.odp` + `build_acp_prompt_blocks` (`session.rs`), and AI credits / `third-party quota` / `plan-locked` classification (`acp_client/tests.rs`, `setup.rs`).
- **Verification**: Verified `npm test` (21/21 passing), `npm run check` (0 errors, 0 warnings), `cargo test --lib` (228/228 passing), and `akbo validate . -j` (29/29 valid units, 0 errors/warnings).
- **Knowledge Base**: Updated `ARCH-ACP-001` (`v1.24.0`), `DEV-SVELTE-001` (`v1.22.0`), `DEV-TEST-001` (`v1.23.0`), `PROD-MODEL-001` (`v1.10.0`), `PROD-EXPLORER-001` (`v1.10.0`), `PROD-SETTINGS-001` (`v1.8.0`), `PROD-ATTACH-001` (`v1.6.0`), `PROD-SETUP-001` (`v1.12.0`), and `knowledge/index.yaml` (`last_updated: "2026-12-19"`).

---

## [0.21.0] - 2026-12-18

### Added
- **Dedicated Power Tools Tab & Standalone `akbo-cli` Installer (`CliSetupModal`, `power_tools.rs`, `plugins.rs`)**: Added a 4th **Power Tools** tab in CLI & Tooling Setup to inspect, install, and update optional CLI tools (`akbo-cli@3.7.0`, `ripgrep`/`rg`, `ast-grep`/`sg`, `gitleaks`, `osv-scanner`) via official npm/winget/Scoop/Cargo installers, with standalone offline-capable `akbo-cli` management isolated from full AKBO plugin files.
- **Workspace AI Agent Suggester (`AgentsModal`, `agent_suggest.rs`, `agentSuggestions.ts`)**: Added token-bounded, single-turn AI specialist agent suggestions grounded in `akbo` context and bounded workspace digests, supporting workspace (`.agents/agents/<name>/agent.md`) and global agent creation.
- **Git Pre-Commit Guard & 1-Turn AI Diff Review (`GitChangesWindow`, `git.rs`)**: Added optional pre-commit secret scanning (`gitleaks` or regex fallback), AKBO invariant checks, and single-turn AI diff review grounded in repository invariants for changed files.
- **Workspace Governance, CVE Audit & Skill Generator (`WorkspaceModal`, `TemplatesModal`, `workspace.rs`)**: Added `AGENTS.md` draft generation, `osv-scanner` dependency vulnerability auditing, and single-turn Skill generation in the Templates modal.
- **Explorer Search Modes & Call-Graph Context (`SolutionExplorer`, `ExplorerContextMenu`, `power_tools.rs`)**: Added built-in / `ripgrep` / `ast-grep` structural content search modes and an **Attach + Direct Callers** context menu action powered by `akbo` impact edges.
- **Composer Secret Shield, Debug Doctor Quick Explain, PR/Handoff Summary & Dream Review (`ChatPromptComposer`, `DebugDoctorBanner`, `SessionChangesModal`, `PluginsModal`)**: Added outbound prompt secret detection warnings, 1-turn Debug Doctor error explanations grounded in stack frames + snippets + AKBO invariants, crisp 1-turn PR/Handoff summaries, and staged AKBO `dream` proposal review.

### Changed & Refactored
- **Shared Headless AI & Truncation Helpers (`headless_ai.rs`, `debug_doctor.rs`, `session_diff.rs`, `git.rs`)**: Centralized single-turn headless engine execution, JSON envelope unwrapping (`extract_json_value_from_text` with nested-array span tracking), and shared UTF-8 boundary truncation (`truncate_with_notice`), removing duplicate truncation helpers across modules.
- **Version Alignment & Documentation**: Bumped `gemini-desktop` to `0.21.0` across `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, and `src-tauri/tauri.conf.json`, and updated `README.md` with new v0.21.0 capabilities.
- **Test Coverage Expansion**: Added unit tests across `tests/pure-utils.test.mjs`, `headless_ai.rs`, `plugins.rs`, `power_tools.rs`, `workspace.rs`, `git.rs`, `debug_doctor.rs`, and `agent_suggest.rs`.

### Verification & Knowledge Base
- Verified `npm test` (21/21 passing), `npm run check` (0 errors, 0 warnings), `cargo check --bin gemini-desktop` (0 warnings), `cargo test --lib` (226/226 passing), `akbo validate . -j` (29/29 valid units, 0 errors/warnings), and `npm run tauri build` (MSI & NSIS bundles generated).
- Updated knowledge base units `ARCH-PROC-001` (`v1.8.0`), `DEV-SVELTE-001` (`v1.21.0`), `DEV-TEST-001` (`v1.22.0`), `PROD-WS-001` (`v1.15.0`), `PROD-SETUP-001` (`v1.11.0`), `PROD-GIT-001` (`v1.9.0`), `PROD-DEBUG-001` (`v1.2.0`), `PROD-DIFF-001` (`v1.10.0`), `PROD-ATTACH-001` (`v1.5.0`), `PROD-EXPLORER-001` (`v1.9.0`), `PROD-PLUGIN-001` (`v1.15.0`), and `knowledge/index.yaml` (`last_updated: "2026-12-18"`).

---

## [0.20.0] - 2026-12-16

### Added
- **Gemini CLI Extensions Viewer (`plugins.rs`, `PluginsModal.svelte`, `+page.svelte`, `lib.rs`, `types.ts`)**:
  - Added `list_gemini_extensions` scanning user (`~/.gemini/extensions/`) and workspace (`.gemini/extensions/`) `gemini-extension.json` manifests (including symlinked local extensions).
  - Replaced the Gemini-mode placeholder in `PluginsModal.svelte` with an interactive Extensions viewer displaying version tags, `project`/`user` scope badges, `symlink` indicator, `contextFileName`, bundled MCP servers, host-only hook warnings for sandboxed runs, and direct folder launch via `open_plugin_directory`.
- **Gemini CLI Runtime & Usage Insights (`settings.rs`, `database.rs`, `CliSettingsModal.svelte`, `lib.rs`, `types.ts`)**:
  - Added `DbManager::list_all_message_daily_stats` and `get_gemini_runtime_insights` plus a **Runtime & Usage** tab in `CliSettingsModal.svelte` when `gemini` is active.
  - Displays a 16-week (112-day) daily token & turn activity heatmap with active-day/streak counters, `~/.gemini/theme.json` custom theme detection, `~/.gemini/tmp/` temp storage file count & byte usage, and `lint_policy_toml_content` scanning `~/.gemini/policies/*.toml` & `.gemini/policies/*.toml` for RE2-incompatible lookarounds/backreferences and unanchored `commandRegex` rules.
- **ACP Live Model Capabilities, `/model <name>` Switching & Gemma 4 (`acpBridge.ts`, `engineModels.ts`, `gemini.rs`, `session.rs`, `WorkspaceModal.svelte`, `+page.svelte`)**:
  - Wired `"acp-session-capabilities"` updates from `acpBridge.ts` into `+page.svelte` to merge and cache live discovered models (`gemini_desktop_discovered_models_<engine>`).
  - Added `parseSlashModelCommand` in `engineModels.ts` and `set_active_session_model` (`should_forward_session_model_to_acp`) in `commands/session.rs` to handle mid-session `/model <name>` and `/model set <name>` commands without forwarding `"auto"` to ACP `session/set_model`.
  - Replaced the retired `Gemini 1.5` static model group in `engines/gemini.rs` with `Gemma 4 (Gemini API)` (`gemma-4-31b-it`), and extended `formatContextLimitLabel(inputTokens, outputTokens)` in `engineModels.ts` & `WorkspaceModal.svelte` to surface output token limits cleanly.
- **Expanded Gemini MCP Config, Diagnostics & Sandbox Dockerfile Generator (`mcp.rs`, `McpModal.svelte`, `workspace.rs`, `WorkspaceModal.svelte`)**:
  - Added `httpUrl`, `trust`, `timeout`, `includeTools`, and `excludeTools` support to `McpServerConfig`, `build_acp_mcp_entry`, and `McpModal.svelte`.
  - Added `diagnose_gemini_mcp_entries` inside `diagnose_mcp_runtime_internal` checking non-local `http://` HTTPS warnings, missing host binaries, `npx` usage without `.gemini/sandbox.Dockerfile`, and `mcp.allowed`/`excluded` blocks, paired with inline HTTPS warnings and sandbox `npx`/`npm` notices in `McpModal.svelte`.
  - Added `check_gemini_sandbox_npm_readiness` and `write_gemini_sandbox_dockerfile` (`workspace.rs`, registered in `lib.rs`) plus a v0.74+ `INCLUDE_NPM=false` readiness warning and 1-click `.gemini/sandbox.Dockerfile` generator in `WorkspaceModal.svelte`.

### Changed & Hardened
- **Workspace `.env` Proxy/TLS Filtering & Vertex AI Region Validation (`process_manager.rs`, `terminal.rs`, `setup.rs`, `session.rs`, `cliSetup.ts`, `CliSetupModal.svelte`)**:
  - Added `RESTRICTED_WORKSPACE_DOTENV_VARS` (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`, `NODE_EXTRA_CA_CERTS`, `NODE_TLS_REJECT_UNAUTHORIZED`) and `is_valid_vertex_location_syntax` (`^[a-zA-Z0-9-]{1,63}$`) in `collect_workspace_dotenv_envs`, enforced across both `spawn_agent` and `run_terminal_command`.
  - Added `validate_vertex_location` (`setup.rs`) and `isValidVertexLocation` (`cliSetup.ts`), added `us` and `eu` multi-regions to `VERTEX_LOCATIONS`, validated `google_cloud_location` across setup save, User Env sync, login, and prompt launch, and unified `discover_gemini_models` `--list-models` fallback auth envs, `resolve_effective_google_cloud_project`, `fallback_safe_dir` CWD, and `CREATE_NO_WINDOW`.
- **TLS, Network & Container Sandbox Error Classification + Symlinked Agent Discovery (`acp_client/errors.rs`, `acpErrors.ts`, `workspace.rs`, `AgentsModal.svelte`)**:
  - Added `ALL_PROXY` hint to `proxy_auth` and classified Vertex region errors, fast-failed TLS/HTTPS/`GoogleCredentialProvider` errors (`network_tls`), and container sandbox `npm`/`npx` `ENOENT` failures (`sandbox_npm_missing`) in both Rust and TypeScript.
  - Added unit test verification for symlinked `.gemini/agents/*.md` subagent discovery (`test_collect_local_agent_personas_discovers_symlinked_gemini_markdown_agents`) and clarified `.gemini/agents/` subagent discovery vs `agy --agent` flag behavior in `AgentsModal.svelte`.

### Verification & Knowledge Base
- Verified `tests/pure-utils.test.mjs` (**20/20** passing, including `parseSlashModelCommand`, `formatContextLimitLabel` output tokens, `isValidVertexLocation`, `network_tls`, `sandbox_npm_missing`, and `GOOGLE_CLOUD_LOCATION` error notices) and Rust library tests (**202/202** passing across `process_manager.rs`, `commands/terminal.rs`, `commands/setup.rs`, `commands/workspace.rs`, `commands/mcp.rs`, `commands/plugins.rs`, `commands/settings.rs`, `commands/session.rs`, `engines/gemini.rs`, `acp_client/tests.rs`, and `database.rs`).
- Verified `npm run check` (`0` errors, `0` warnings), `akbo validate . -j` (`29/29` units valid), `cargo clippy --manifest-path src-tauri/Cargo.toml --no-deps`, and native Windows `npm run tauri build` (`v0.20.0`).
- Updated Knowledge Units [`ARCH-ACP-001.yaml`](knowledge/architecture/ARCH-ACP-001.yaml) (v1.23.0), [`ARCH-PROC-001.yaml`](knowledge/architecture/ARCH-PROC-001.yaml) (v1.7.0), [`ARCH-DATA-001.yaml`](knowledge/architecture/ARCH-DATA-001.yaml) (v1.6.0), [`DEV-SVELTE-001.yaml`](knowledge/development/DEV-SVELTE-001.yaml) (v1.20.0), [`DEV-TEST-001.yaml`](knowledge/development/DEV-TEST-001.yaml) (v1.21.0), [`PROD-MODEL-001.yaml`](knowledge/product/PROD-MODEL-001.yaml) (v1.9.0), [`PROD-SETUP-001.yaml`](knowledge/product/PROD-SETUP-001.yaml) (v1.10.0), [`PROD-WS-001.yaml`](knowledge/product/PROD-WS-001.yaml) (v1.13.0), [`PROD-MCP-001.yaml`](knowledge/product/PROD-MCP-001.yaml) (v1.10.0), [`PROD-SETTINGS-001.yaml`](knowledge/product/PROD-SETTINGS-001.yaml) (v1.7.0), [`PROD-PLUGIN-001.yaml`](knowledge/product/PROD-PLUGIN-001.yaml) (v1.14.0), [`knowledge/index.yaml`](knowledge/index.yaml), and [`README.md`](README.md).

---

## [0.19.0] - 2026-12-15

### Added
- **Unified Add Context (`+`) Composer Hub (`ChatPromptComposer.svelte`, `ChatSlashPopover.svelte`, `ChatView.svelte`)**:
  - Replaced the single-purpose Attach dropdown with a categorized **Add Context (`+`)** menu organized into **Files & Folders**, **Mentions (`@`)**, **Actions (`/`)**, and **Browser (`/browser`)** sections.
  - Added direct `+` menu launchers for `@rules:`, `@conversation:`, `@terminal:`, `@agent:`, `/` slash commands, `/plan`, **Prompt Templates** (`TemplatesModal.svelte`), `/browser` task insertion, validated URL/localhost chip attachment, and Browser MCP configuration.
- **Expanded `@` Mentions & Structured Context Chips (`mentionFilter.ts`, `ChatMentionPopover.svelte`, `workspace.rs`, `database.rs`, `commands/db.rs`, `terminalContextStore.svelte.ts`, `TerminalDrawer.svelte`)**:
  - **Subsequence Fuzzy Matching & Category Drill-Down**: Added pure TypeScript `fuzzySubsequenceScore` and `buildMentionOptions` (`@cpc` → `ChatPromptComposer.svelte`), plus category browse rows on bare `@` (`@rules:`, `@conversation:`, `@terminal:`, `@agent:`).
  - **Rules Mentions (`@rules:`)**: Added `collect_context_rules` / `list_context_rules` scanning workspace (`AGENTS.md`, `GEMINI.md`, `.agents/rules/*.md`, `.agent/rules/*.md`, `.gemini/rules/*.md`), global (`~/.gemini/`), and plugin `rules/` files off-thread (`spawn_blocking`) with YAML frontmatter parsing, UNC/ADS path checks, and a UTF-8 char-boundary-safe 24 KB cap.
  - **Past Conversation Mentions (`@conversation:`)**: Added `search_mention_sessions` (title + SQLite FTS5 `messages_fts` search with punctuation-safe `LIKE` fallback and active-workspace ranking) and `get_session_context_excerpt` (chronological bounded recap up to 8 KB).
  - **Terminal Output Mentions (`@terminal:`)**: Added `terminalContextStore.svelte.ts` (recording executed commands capped at 8 KB tail output) and per-command **Attach** buttons in `TerminalDrawer.svelte` (`gemini-attach-context`).
  - **Agent Personas (`@agent:`) & Compact Quote Chips**: Surfaced configured custom agents via `list_agy_agents`, and upgraded `handleQuoteSelectionOrText` in `ChatView.svelte` to attach compact `quote` chips instead of inserting raw `> ` markdown into the prompt textarea.
- **Actions (`/`) & Browser Integration (`engineModels.ts`, `mcpPresets.ts`, `+page.svelte`)**:
  - Added `/plan`, `/browser`, and `/templates` to `ChatSlashPopover.svelte` and `getDirectModalSlashActionIds`, plus `resolveDualEngineSlashPromptExpansion` in `engineModels.ts` so `agy` runs `/plan` and `/browser` natively while `gemini` receives structured planning and browser-MCP task instructions.
  - Added a 1-click **Chrome DevTools** (`npx -y chrome-devtools-mcp@latest`) MCP preset alongside Playwright in `mcpPresets.ts`, plus strict `http://`/`https://` URL chip validation (`normalizeAttachUrl` / `isSafeAttachUrl` blocking unsafe schemes and embedded credentials).

### Changed
- **Large-File Attachment Fallback (`commands/session.rs`)**: Updated `build_attachment_acp_block_with_mime` so oversized non-image/non-audio files (>512 KiB text or >8 MiB binary/video) return `Ok(None)` and remain as `@path` prompt references rather than aborting `send_prompt`, while preserving image dimension (32,768px / 10 MiB), audio (10 MiB), and non-zero MP4/MOV duration checks.

### Verification & Knowledge Base
- Expanded `tests/pure-utils.test.mjs` (**20/20** test cases passing, adding `mentionFilter`, `chrome-devtools` preset, `/templates` direct routing, and `resolveDualEngineSlashPromptExpansion` coverage) and Rust unit tests across `commands/workspace.rs`, `database.rs`, and `commands/session.rs` (**196/196** passing).
- Verified `npm run check` (`0` errors, `0` warnings), `akbo validate . -j` (`29/29` units valid), `cargo clippy --no-deps`, and native Windows `npm run tauri build` (`v0.19.0`).
- Updated Knowledge Units [`PROD-ATTACH-001.yaml`](knowledge/product/PROD-ATTACH-001.yaml) (v1.4.0), [`PROD-MCP-001.yaml`](knowledge/product/PROD-MCP-001.yaml) (v1.9.0), [`PROD-TERM-001.yaml`](knowledge/product/PROD-TERM-001.yaml) (v1.5.0), [`ARCH-DATA-001.yaml`](knowledge/architecture/ARCH-DATA-001.yaml) (v1.5.0), [`DEV-SVELTE-001.yaml`](knowledge/development/DEV-SVELTE-001.yaml) (v1.19.0), [`DEV-TEST-001.yaml`](knowledge/development/DEV-TEST-001.yaml) (v1.20.0), [`knowledge/index.yaml`](knowledge/index.yaml), and [`README.md`](README.md).

---

## [0.18.0] - 2026-12-15

### Added
- **Agents & Custom Personas (`/agents`) Studio + Subagent Timeline Cards (`AgentsModal.svelte`, `workspace.rs`, `toolSteps.ts`, `ToolCallNode.svelte`, `ToolCallGroup.svelte`, `acp_client/tools.rs`)**:
  - Added **Agents & Custom Personas (`/agents`)** modal (`modalManager.open("agents")`), Sidebar/Command Palette entry points, and Workspace Settings shortcut to browse, search, filter by scope (`workspace`, `global`, `plugin`, `cli`), and switch active workspace `--agent` personas (triggering an idle ACP session reset on switch), plus a YAML/Markdown editor with starter presets (`Code Auditor`, `Test Verifier`, `Docs Researcher`) and Tauri CRUD commands (`save_custom_agent_definition`, `delete_custom_agent_definition`, `open_agents_directory`).
  - Expanded `collect_local_agent_personas` and `parse_agent_markdown_metadata` to scan `~/.gemini/config/agents/`, `<name>/agent.md` nested folders, and `.agents/agents.json` / `~/.gemini/config/agents.json` manifests while parsing `tools`, `model`, `subagent`, `mainAgent`, `commandExecutionPolicy`, and prompt bodies.
  - Added `"subagent"` classification (`extractSubagentMeta`), human-friendly titles (`resolve_human_friendly_tool_title`), indigo `Bot` cards with `swarm` / `TypeName` / `Workspace` / `Model` pills and **Delegated Prompt / Swarm Brief** previews in `ToolCallNode.svelte`, and a `Subagents (N)` filter pill & impact chip in `ToolCallGroup.svelte`.
- **Antigravity CLI (`agy`) v1.5.26–v1.5.31 Protocol, Auth, Media & Settings Alignment**:
  - **First-Class `agy login` / `logout_agy` & ACP Runtime Identity (`setup.rs`, `acp_client/types.rs`, `CliSetupModal.svelte`, `lib.rs`)**: Added top-level `launch_agy_login` (`agy login`, optional `--no-browser`), `get_agy_login_status` (`agy login --status`), and `logout_agy` (`agy logout` + clearing active `agy` sessions/children), parsed ACP `agentInfo.{name,version}`, `authMethods`, `loadSession`/`sessionCapabilities.{load,list}`, and `auth.logout` into `AgentCapabilitiesState`, and exposed `get_acp_runtime_info` in Setup Diagnostics.
  - **Per-Turn ACP `session/fork` (`database.rs`, `commands/db.rs`, `acp_client/mod.rs`, `acpBridge.ts`, `+page.svelte`)**: Added `messages.acp_message_id` SQLite schema migration, `acp-message-id` streaming event capture, and `UpstreamAcpForkTarget::AtMessageId` dispatching `_meta.jetbrains.air.fork.messageId` on mid-conversation forks when supported.
  - **Multimodal `video/*` Attachments & ISO BMFF Duration Check (`commands/session.rs`, `acp_client/errors.rs`)**: Added `video/*` attachment ingestion (`mp4`, `mov`, `webm`) with an 8 MiB limit, `check_mp4_mov_non_zero_duration` rejecting empty non-fragmented `mvhd` boxes (while permitting fragmented `mvex` streams), and specific ACP `-32602` media rejection error messages.
  - **ACP `/usage` Passthrough & Structured `agy` Usage/Settings (`setup.rs`, `engineModels.ts`, `ChatPromptComposer.svelte`, `settings.rs`, `CliSettingsModal.svelte`)**: Routed `/usage` straight to ACP on `agy 1.5.31+` or dynamically advertised `usage` (`supportsAcpUsageCommand`) while keeping local `/quota`; extended `AgyUsageBucket` with `remaining_fraction: Option<f64>` and `remaining_amount: Option<f64>` plus informational empty-bucket groups; added structured `usageIndicators` and `permissions` (`allow`, `ask`, `deny`) UI editors; and injected `apply_agy_auth_envs` consistently into `discover_gemini_models` (`agy`), `test_agy_cli`, and `get_agy_usage`.
  - **Eager MCP Session Metadata (`commands/mcp.rs`, `commands/session.rs`, `commands/db.rs`, `McpModal.svelte`)**: Removed non-standard `eager` fields from ACP `mcpServers` entries and moved eager server names into `_meta.antigravity.eagerMcpServers` via `ActiveMcpSessionBundle` and `build_agy_acp_session_meta` across `session/new`, `session/resume`, and `session/fork`.

### Fixed & Hardened
- **Windows Path, Symlink & Persistent Permission Hardening (`acp_client/policy.rs`, `acp_client/mod.rs`, `commands/workspace.rs`, `permissionDiffs.ts`, `ToolPermissionCard.svelte`)**:
  - Added `has_unsafe_windows_path_segment` / `hasUnsafeWindowsPathSegment` blocking NTFS Alternate Data Streams (`:stream`, `:$DATA`), reserved DOS device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`), trailing dots/spaces, and loopback admin shares (`localhost\c$`, `file://localhost/c$/...`), and added `canonicalize_best_effort` in `resolve_safe_acp_fs_path` to stop symlink/junction escapes into protected directories or outside the active workspace.
  - Added `filter_permission_options_for_request` and `restrictsPersistentPermissionGrant` stripping persistent `"Always allow"` (`allow_always` / `proceed_always*`) options on `autoReview` escalations, `Ask`/`force_ask` reasons, sensitive/root/wildcard path targets, wildcard shell commands, `AskQuestion` prompts, and `read_file`-scoped grants on mutating/exec prompts; tightened `build_permission_response_with_answer` to disallow unlisted `proceed_always*` IDs; and surfaced **Sensitive Target** and **One-time only** badges in `ToolPermissionCard.svelte`.
- **Hunk-Aware Unified Diffs, Two-Slash `file://` URIs & Local `#`/`?`/`%XX` Links (`diffViewer.ts`, `permissionDiffs.ts`, `commands/git.rs`, `commands/session_diff.rs`, `commands/workspace.rs`)**:
  - Updated unified diff parsing and `count_unified_diff_changes` to track hunk state so deleted `--` lines and added `++` lines are counted accurately.
  - Added two-slash `file://C:/...` Windows drive normalization in `normalizeLocationUri`, `isSensitivePermissionPath`, and `normalize_file_uri_or_path`; prevented `~backup` false tilde expansion and parent-folder `#`/`?` truncation in `normalize_open_target` & `parse_target_line_col`; and upgraded `percent_decode` to single-pass UTF-8 decoding.
- **Shared ANSI Stripping, Plugins `@marketplace` Disambiguation, MCP `0o600` & Settings Redaction (`commands/mod.rs`, `setup.rs`, `git.rs`, `plugins.rs`, `PluginsModal.svelte`, `mcp.rs`, `settings.rs`, `CliSettingsModal.svelte`)**:
  - Consolidated `strip_ansi_and_control_chars` into `commands/mod.rs` and applied it across `check_gemini_env`, `clean_commit_output`, `parse_plugin_validation_output`, plugin ops, and `agy conversations` outputs.
  - Added `<name>@<marketplace>` disambiguation (`is_safe_plugin_target_identifier`) and explicit error/warning/note count badges in `PluginsModal.svelte`, POSIX `0o600` permissions in `mcp.rs` & `settings.rs` (`save_mcp_config_internal`, `save_global_cli_settings`), and end-to-end `[REDACTED]` masking/preservation for `/sandboxProxy/http/password` in `get_global_cli_settings` / `preserve_redacted_sensitive_cli_settings` with a Raw JSON preview notice banner.
- **Direct Slash Command Interception (`engineModels.ts`, `ChatPromptComposer.svelte`)**:
  - Extracted shared `getDirectModalSlashActionIds` / `resolveDirectSubmitSlashCommand` helpers so `/agents` and `/plugins` always open their UI modals directly instead of submitting as plain chat messages.

### Verification & Knowledge Base
- Expanded `tests/pure-utils.test.mjs` (**18/18** test suites passing, adding `/agents` & `/plugins` slash-command routing, subagent `toolSteps` parsing, hunk diff `--`/`++`, two-slash `file://` URIs, Windows ADS/DOS devices, persistent grant restrictions, and `supportsAcpUsageCommand`) and Rust unit tests across `acp_client/`, `commands/db.rs`, `commands/setup.rs`, `commands/session.rs`, `commands/git.rs`, `commands/mcp.rs`, `commands/plugins.rs`, `commands/settings.rs`, `commands/workspace.rs`, and `commands/mod.rs` (**194/194** passing).
- Verified `npm run check` (`0` errors, `0` warnings), `akbo validate . -j` (`29/29` units valid), `cargo clippy --no-deps`, and native Windows `npm run tauri build` (`v0.18.0`, `0` Rust compiler warnings).
- Updated Knowledge Units across `knowledge/architecture/`, `knowledge/development/`, `knowledge/product/`, `knowledge/index.yaml`, and [`README.md`](README.md).

---

## [0.17.2] - 2026-12-14

### Changed
- **AKBO CLI v3.7.0 Plugin, MCP Preset & Documentation Alignment (`plugins.rs`, `resources/akbo/*`, `PluginsModal.svelte`, `mcpPresets.ts`, `AGENTS.md`, `README.md`)**:
  - Upgraded the bundled AKBO plugin manifest (`version: "3.7.0"`), offline local installer (`AKBO_CLI_VERSION`), launchers (`mcp.cjs`, `cli.cjs`), lifecycle hooks (`on-session-start.cjs`, `on-stop.cjs`), `SKILL.md` (adding `check --staged` and `init-hooks [--pool]` plus v3.7.0 catalog/sandbox/AST notes), `akbo-rules.md` (`brief: true` & plain segment ID guidance), `PluginsModal.svelte`, and the 1-click MCP preset (`PINNED_AKBO_CLI_VERSION`) to `akbo-cli@3.7.0`.
  - Updated [`AGENTS.md`](AGENTS.md) and [`README.md`](README.md) to reflect `akbo-cli@3.7.0+` capabilities (single-parse WASM tree-sitter + incremental TS `ts.Program`/exported arrow functions, indexed $O(1)$ CKG linking, hardened `node:vm` filter sandbox, deletion-aware cache keys, and argument-safe hook execution).

### Fixed & Hardened
- **Argument-Safe Hook Subprocesses, BOM Resilience & Fallback Tool Guards (`resources/akbo/mcp.cjs`, `cli.cjs`, `on-session-start.cjs`, `on-stop.cjs`)**:
  - Replaced shell-interpolated `execSync` calls across Git remote/toplevel probes, `where.exe`/`which` lookups, `on-session-start.cjs` global `pool-sync`, and `on-stop.cjs` `dream` execution with argument-safe `execFileSync` (preferring direct `node` execution of sibling `dist/cli.js` over Windows `.cmd` shell spawns) while preserving pre-existing `AKBO_DISALLOW_DIRS` entries.
  - Added UTF-8 BOM stripping when reading `~/.gemini/config/akbo_pool.json` in `mcp.cjs` and `on-stop.cjs`, aligned `on-stop.cjs` project-name resolution (`resolveProjectName` with SSH remotes + `git rev-parse --show-toplevel`) and `AKBO_POOL_DIR` vs `AKBO_CENTRAL_POOL_DIR` handling with `KnowledgePoolResolver`, and extended `mcp.cjs` plugin-fallback `dir` guards (`TOOLS_REQUIRING_DIR_IN_FALLBACK`) across all 18 `akbo_*` tools to match `akbo-cli@3.7.0` `checkScanAllowed`.

### Verification & Knowledge Base
- Updated/expanded tests in `tests/pure-utils.test.mjs` (`mcpPresets` `akbo-cli@3.7.0` pinning & outdated local install detection — **18/18** passing) and `src-tauri/src/commands/plugins.rs` (including BOM-stripped `akbo_pool.json` + argument-safe `execFileSync` runtime tests for `on-stop.cjs`, `on-session-start.cjs`, and `mcp.cjs` — **186/186** Rust tests passing); verified `npm run check` (`0` errors, `0` warnings), `cargo clippy --no-deps`, `npx -y akbo-cli@3.7.0 validate . -j` (**29/29** units valid), and native Windows `npm run tauri build` (`v0.17.2`).
- Updated Knowledge Units [`PROD-PLUGIN-001.yaml`](knowledge/product/PROD-PLUGIN-001.yaml) (v1.12.0) and [`knowledge/index.yaml`](knowledge/index.yaml).

---

## [0.17.1] - 2026-12-14

### Fixed & Hardened
- **Safe `rewind_turn` Target Resolution (`commands/session.rs`)**: Extracted `collect_rewind_target_files` reusing `git::parse_porcelain_v1` so leading spaces in unstaged `git status --porcelain` lines no longer slice filenames incorrectly, and removed chat prose scanning so mentioned files are never mistakenly reverted.
- **Snapshot Manifest Concurrency Guard (`commands/session_diff.rs`)**: Added per-session `SESSION_SNAPSHOT_LOCKS` (`with_session_snapshot_lock`) and atomic temp-file manifest writes across snapshot, revert, and summary inspection paths.
- **ACP `initialize` Serialization, Terminal Supervision & Sensitive-Path Parity (`commands/session.rs`, `acp_client/`, `tauri.conf.json`)**: Serialized process spawn and `initialize` under `active_process_workspace` before dropping the lock (failing cleanly on `initialize` error), attached ACP `terminal/create` subprocesses to Win32 Job Objects with kill-on-timeout and live `terminal/kill` termination, aligned `resolve_safe_acp_fs_path` to block `.env*`, `.vscode`, `mcp_config.json`, `oauth_creds.json`, `.git`, and `hooks.json`, and enabled a strict non-null Content Security Policy in `src-tauri/tauri.conf.json`.
- **Database Resilience & Path-Traversal Validation (`database.rs`, `commands/plugins.rs`, `commands/git.rs`, `commands/workspace.rs`)**: Replaced `.unwrap()` DB mutex locks with poison-safe `lock_conn()`, added `ensure_column_exists` migration checks and explicit SQLite transactions in `fork_session`/`delete_messages_from`, and added strict `..` / path-separator validation in `uninstall_agy_plugin_internal`, `git_undo_change`, and `read_workspace_dir_internal` (including nonexistent paths).

### Performance
- **Smaller Initial JS Bundle & Incremental Streaming Markdown (`markdown.ts`, `streamingMarkdown.ts`, `ChatView.svelte`, `+page.svelte`)**: Switched `markdown.ts` to curated `highlight.js/lib/core` language registration, lazy-loaded modal components via dynamic `import()`, coalesced streaming Markdown renders with `requestAnimationFrame`, and added safe block-boundary splitting (`findSafeStreamingSplitIndex`) to avoid re-parsing completed blocks or thrashing `markdownCache`.
- **SQLite WAL, Indexes, Single-Spawn Git Status & Async Offloading (`database.rs`, `commands/git.rs`, `commands/session_diff.rs`, `commands/workspace.rs`, `commands/terminal.rs`, `commands/settings.rs`, `commands/mcp.rs`, `SolutionExplorer.svelte`)**: Enabled SQLite `WAL`, `synchronous = NORMAL`, `busy_timeout = 5000`, and composite indexes (`idx_sessions_workspace_updated`, `idx_messages_session_created`); consolidated `git_get_status` onto single-spawn `git status --porcelain=v1 --branch` (`parse_porcelain_branch_line`); added summary-only `include_diffs: Some(false)` queries for `ChatView` change badges; parallelized `SolutionExplorer` expanded subtree hydration; and offloaded synchronous filesystem/CLI work (`run_terminal_command`, `list_workspace_files`, `get_session_file_changes`, `get_global_cli_settings`, `diagnose_mcp_runtime`) via `spawn_blocking`.

### Changed & Refactored
- **Backend Architecture & Resource Extraction (`acp_client/`, `engines/`, `process_manager.rs`, `commands/`, `resources/akbo/`)**: Decomposed monolithic `acp_client.rs` into focused submodules (`mod.rs`, `types.rs`, `policy.rs`, `tools.rs`, `errors.rs`, `usage.rs`, `tests.rs`), moved ACP spawn arg partitioning, workspace trust prep, and env injection behind `CliEngineAdapter`, deduplicated ACP `session/new` + `-32002` recovery (`create_new_acp_session` / `apply_session_model_and_mode`), centralized `hide_window` / `hide_tokio_window` / `resolve_app_data_dir` and shared Git execution wrappers, and moved embedded AKBO scripts/markdown resources into `src-tauri/resources/akbo/` via `include_str!`.
- **Frontend Component & Store Extraction (`ModalShell.svelte`, `DiffViewer.svelte`, `diffViewer.ts`, `acpBridge.ts`, `debugDoctorStore.svelte.ts`, `sessionCleanup.ts`, `+page.svelte`, `WorkspaceModal.svelte`)**: Removed unused `@lucide/svelte`, extracted shared `<ModalShell>` (migrated across all 11 modals and unified `RewindModal` props), `<DiffViewer>`, `acpBridge.ts`, `debugDoctorStore.svelte.ts`, and `sessionCleanup.ts` (`pruneSessionRecords` preventing `messageThoughts`, `messageMilestones`, notice, queue, and `streamStates` leaks in `handleDeleteSession`), derived `activeEngine` directly from `engineStore`, and eliminated duplicate model catalogs in `WorkspaceModal.svelte`.

### Verification & Knowledge Base
- Added unit tests for `diffViewer`, `sessionCleanup`, and `streamingMarkdown` in `tests/pure-utils.test.mjs` (**18/18** passing), plus Rust unit tests across `commands/git.rs`, `commands/plugins.rs`, `commands/session.rs`, `commands/session_diff.rs`, `commands/workspace.rs`, `engines/`, and `acp_client/` (**186/186** passing); verified `npm run check` (`0` errors, `0` warnings), `akbo validate . -j` (**29/29** units valid), `cargo clippy --no-deps`, and native Windows `npm run tauri build` (`v0.17.1`).
- Updated Knowledge Units [`ARCH-SYS-001.yaml`](knowledge/architecture/ARCH-SYS-001.yaml) (v1.2.0), [`ARCH-ENGINE-001.yaml`](knowledge/architecture/ARCH-ENGINE-001.yaml) (v2.3.0), [`ARCH-ACP-001.yaml`](knowledge/architecture/ARCH-ACP-001.yaml) (v1.21.0), [`ARCH-PROC-001.yaml`](knowledge/architecture/ARCH-PROC-001.yaml) (v1.6.0), [`ARCH-DATA-001.yaml`](knowledge/architecture/ARCH-DATA-001.yaml) (v1.3.0), [`DEV-SVELTE-001.yaml`](knowledge/development/DEV-SVELTE-001.yaml) (v1.17.0), [`DEV-TEST-001.yaml`](knowledge/development/DEV-TEST-001.yaml) (v1.18.0), [`PROD-DIFF-001.yaml`](knowledge/product/PROD-DIFF-001.yaml) (v1.8.0), [`PROD-PLUGIN-001.yaml`](knowledge/product/PROD-PLUGIN-001.yaml) (v1.11.0), [`PROD-WS-001.yaml`](knowledge/product/PROD-WS-001.yaml) (v1.11.0), [`PROD-GIT-001.yaml`](knowledge/product/PROD-GIT-001.yaml) (v1.7.0), [`knowledge/index.yaml`](knowledge/index.yaml), and [`README.md`](README.md).

---

## [0.17.0] - 2026-12-07

### Added
- **Antigravity CLI (`agy`) v1.5.21–v1.5.25 Protocol, Multimodal & UX Alignment (`ARCH-ACP-001`, `PROD-TOOL-001`, `PROD-PLUGIN-001`, `PROD-ATTACH-001`, `PROD-WS-001`, `PROD-SETUP-001`, `DEV-SVELTE-001`, `DEV-TEST-001`)**:
  - **ACP `session/fork` & Stale `-32002` Recovery (`acp_client.rs`, `commands/db.rs`, `commands/session.rs`)**: Parsed `sessionCapabilities.fork` (`supports_fork`), converted `db::fork_session` to `async` using `should_use_upstream_acp_fork` to branch live upstream ACP trajectories on full-tail forks while keeping SQLite branching + `build_resume_fallback_context_prefix` for partial-history forks, and added `-32002` session recovery across `session/set_model` and `session/set_mode`.
  - **Actionable Quota, Prepaid & HTTP 403 Error Banner (`acp_client.rs`, `acpErrors.ts`, `ChatView.svelte`, `+page.svelte`, `types.ts`)**: Added `classify_acp_error` and `parseAcpErrorNotice` distinguishing 5-hour rolling usage limits (`Select another model` + `Check Usage`), empty organization prepaid AI credits (`Learn more`), HTTP 403 ToS/suspension appeal URLs (`https://`), and combined reasoning + output token exhaustion in a dismissible UI banner.
  - **Multimodal ACP Blocks & 32,768px Image Cap (`acp_client.rs`, `commands/session.rs`, `+page.svelte`)**: Parsed `promptCapabilities.audio` (`supports_audio`), added pure-Rust PNG/JPEG/GIF/WebP header inspection (`check_image_dimensions_within_limit`, `32,768px` ceiling) in `build_attachment_acp_block`, and emitted ACP `audio` and `resource` (`embeddedContext`) blocks alongside images.
  - **Adaptive OS Theme & Hover Live-Preview (`themeResolver.ts`, `theme.svelte.ts`, `ThemeModal.svelte`)**: Added `'adaptive'` mode tracking OS dark/light preference (`prefers-color-scheme`) across configurable dark schemes + **Platinum Light**, plus temporary hover live-preview with `Esc`/close revert via `resolveEffectiveTheme`.
  - **Thinking-Only Timers, Global Skills & Proxy Note (`toolSteps.ts`, `ChatView.svelte`, `ToolCallNode.svelte`, `workspace.rs`, `WorkspaceModal.svelte`, `cliSetup.ts`)**: Separated thinking-only duration (`beginThinkingSegment` / `pauseThinkingSegment` / `finalizeThinkingDurationMs`) from tool runs and response streaming, added 1s live elapsed counters on active reasoning & tool steps, surfaced `~/.agents/skills` vs `~/.gemini/skills` precedence in workspace probes, and added Windows OS system-proxy fallback diagnostics copy.

### Fixed & Hardened
- **ACP `autoReview` Escalations & `auto_edit` Sensitive-Path Guard (`acp_client.rs`, `permissionDiffs.ts`, `ToolPermissionCard.svelte`, `+page.svelte`)**: Parsed `agentCapabilities._meta.antigravity.autoReview`, forwarded `auto_review` metadata across `tool_call` and permission prompts, added `should_auto_approve_in_auto_edit` / `shouldAutoApproveInAutoEdit` blocking client-side auto-approval on `.env*`, `.git`, `.vscode`, `.gemini`, `hooks.json`, `mcp_config.json`, `mcp.json`, `config.json`, `Ask`/`force_ask` reasons, and `autoReview` escalations, and surfaced `Auto Review` trigger badges in permission cards.
- **ACP `fs/*` Path Hardening & Safe UTF-8 Truncation (`acp_client.rs`, `commands/mod.rs`, `commands/session.rs`)**: Added `resolve_safe_acp_fs_path` to block unsafe Windows UNC/device paths and direct writes into `.git/` internals, `hooks.json`, or user credential/config directories, and replaced raw UTF-8 byte-index slicing with char-boundary `truncate_utf8_with_ellipsis` (preserving CJK, emoji, and `U+200C` ZWNJ).
- **Plugin Validator Schema, Rules Frontmatter & `--force` Import (`commands/plugins.rs`, `commands/setup.rs`, `PluginsModal.svelte`, `CliSetupModal.svelte`)**: Fixed `parse_plugin_validation_output` to ingest `agy plugin validate --json` `findings` (with `file` paths) plus `issues`, `errors`, `warnings`, and `notes`; exposed a `--strict` validate button, 64-character `mcp_<plugin>_<server>_` prefix budget meter, `--force` overwrite options for Claude/Gemini plugin imports, and YAML `description:` frontmatter in generated `rules/AGENTS.md` files (`create_custom_plugin_in_home`, `akbo_rules_markdown`).

### Verification & Knowledge Base
- Added/updated pure TypeScript unit tests (`permissionDiffs`, `acpErrors`, `themeResolver`, `toolSteps`, `cliSetup`) in `tests/pure-utils.test.mjs` (**15/15** passing), `npm run check` (`svelte-check` `0` errors, `0` warnings), Rust unit tests across `acp_client.rs`, `commands/mod.rs`, `commands/db.rs`, `commands/session.rs`, and `commands/plugins.rs` (**179/179** passing), `akbo validate . -j` (**29/29** units valid), and native Windows `npm run tauri build`.
- Updated Knowledge Units [`ARCH-ACP-001.yaml`](knowledge/architecture/ARCH-ACP-001.yaml) (v1.20.0), [`PROD-TOOL-001.yaml`](knowledge/product/PROD-TOOL-001.yaml) (v2.2.0), [`PROD-PLUGIN-001.yaml`](knowledge/product/PROD-PLUGIN-001.yaml) (v1.10.0), [`PROD-ATTACH-001.yaml`](knowledge/product/PROD-ATTACH-001.yaml) (v1.2.0), [`PROD-WS-001.yaml`](knowledge/product/PROD-WS-001.yaml) (v1.10.0), [`PROD-SETUP-001.yaml`](knowledge/product/PROD-SETUP-001.yaml) (v1.8.0), [`DEV-SVELTE-001.yaml`](knowledge/development/DEV-SVELTE-001.yaml) (v1.16.0), [`DEV-TEST-001.yaml`](knowledge/development/DEV-TEST-001.yaml) (v1.17.0), [`knowledge/index.yaml`](knowledge/index.yaml), and [`README.md`](README.md).

---

## [0.16.0] - 2026-12-03

### Added
- **Gemini CLI v0.64–v0.73 Protocol & Configuration Alignment (`ARCH-ACP-001`, `PROD-SETTINGS-001`, `PROD-SETUP-001`, `PROD-MODEL-001`, `PROD-TOOL-001`)**:
  - **ACP `session/close` Lifecycle Cleanup (`acp_client.rs`, `db.rs`, `session.rs`)**: Parsed `agentCapabilities.sessionCapabilities.close` (`supports_close`) into `AgentCapabilitiesState` and added 3s-bounded best-effort `close_session_if_supported` RPC cleanup across `delete_session` (converted to `async`), `rewind_turn`, and `create_continuation_session`.
  - **Live ACP Retry Status Banner (`acp_client.rs`, `transports/mod.rs`, `+page.svelte`, `ChatView.svelte`, `types.ts`)**: Added `split_acp_retry_from_thought` to separate `[Retry ...]` notices emitted on `agent_thought_chunk` into `NormalizedAgentEvent::RetryNotice` (`acp-retry-notice`), displaying a live amber status banner above collapsed reasoning without polluting thought history and clearing automatically when chunks, thoughts, or tool calls resume.
  - **Global CLI Settings `model.requestTimeoutMs` UI (`settings.rs`, `CliSettingsModal.svelte`, `types.ts`)**: Added `extract_request_timeout_ms` and `apply_gemini_structured_settings` supporting `model.requestTimeoutMs` overrides across all auth modes (with `Default (60s)`, `3 min`, `5 min`, `15 min` quick presets and clear-to-default removal on `<= 0` or empty input).
  - **Vertex AI, Model Discovery & MCP Metadata Polish (`setup.rs`, `session.rs`, `acp_client.rs`, `engines/gemini.rs`, `cliSetup.ts`, `CliSetupModal.svelte`, `engineStore.svelte.ts`)**: Added `GOOGLE_CLOUD_PROJECT_ID` fallback (`resolve_google_cloud_project_from`, `.env.local` cleanup, User Env `detectedUserProject`), `toolCall._meta['gemini-cli'].mcp.tool_name` permission fallback extraction (`extract_permission_tool_name`), `gemma-` plain-text fallback parsing in `parse_cli_models_json`, and updated Gemini CLI connection probe defaults (`fallback_test_model` / `testModel`) from `gemini-3.8-flash` to `auto`.

### Changed & Removed
- **AKBO CLI v3.6.1 Upgrade & Token-Efficient Knowledge Setup (`plugins.rs`, `mcpPresets.ts`, `AGENTS.md`, `GEMINI.md`, `knowledge/**`, `README.md`, `pure-utils.test.mjs`)**:
  - Upgraded the bundled AKBO plugin manifest, offline local installer, hooks/launchers, and 1-click MCP preset (`PINNED_AKBO_CLI_VERSION`) to `akbo-cli@3.6.1`, refactored `AGENTS.md` / `GEMINI.md` to slim on-demand `akbo invariants -f <rel-path> --brief --raw` and `--central` workflows, and streamlined all 29 knowledge base units (`knowledge/index.yaml`).
- **Removed `PlanWorkbench` Floating Modal (`PlanWorkbench.svelte`, `planParser.ts`, `CommandPaletteModal.svelte`, `ChatPromptComposer.svelte`, `ChatSlashPopover.svelte`, `+page.svelte`, `ChatView.svelte`, `PROD-PLAN-001.yaml`)**:
  - Removed the floating Plan Workbench modal, `/plan` slash command, `parseStructuredPlan` parser, and `PROD-PLAN-001` KB unit that could hang the UI, standardizing on the inline Living Now Capsule & ACP milestone tracker inside `ChatView.svelte`.

### Verification & Knowledge Base
- Added/updated Rust unit tests in `acp_client.rs` (`test_session_close_capability_retry_split_and_mcp_tool_name`, `test_close_session_if_supported_clears_mapping_safely`), `commands/settings.rs` (`test_apply_gemini_structured_settings_request_timeout_ms`), `commands/setup.rs` (`test_google_cloud_project_id_fallback_and_gemma_model_parsing`), `engines/gemini.rs`, and `commands/plugins.rs` (**173/173** passing).
- Added/updated frontend utility tests in `tests/pure-utils.test.mjs` (**12/12** suites passing), verified `npm run check` (`svelte-check` `0` errors, `0` warnings), validated **29** KB units via `akbo validate . -j`, and built native Windows installers via `npm run tauri build`.
- Updated Knowledge Units [`ARCH-ACP-001.yaml`](knowledge/architecture/ARCH-ACP-001.yaml) (v1.19.0), [`PROD-SETTINGS-001.yaml`](knowledge/product/PROD-SETTINGS-001.yaml) (v1.5.0), [`PROD-SETUP-001.yaml`](knowledge/product/PROD-SETUP-001.yaml) (v1.7.0), [`PROD-MODEL-001.yaml`](knowledge/product/PROD-MODEL-001.yaml) (v1.8.0), [`PROD-TOOL-001.yaml`](knowledge/product/PROD-TOOL-001.yaml) (v2.1.0), [`PROD-PLUGIN-001.yaml`](knowledge/product/PROD-PLUGIN-001.yaml) (v1.9.0), deleted deprecated `PROD-PLAN-001.yaml`, and refreshed [`knowledge/index.yaml`](knowledge/index.yaml) & `README.md`.

---

## [0.15.0] - 2026-12-03

### Added
- **Antigravity CLI v1.5.18–v1.5.22 Protocol & Feature Alignment**:
  - **Account Quota & Rate Windows (`setup.rs`, `CliSetupModal.svelte`, `agy.rs`, `ChatPromptComposer.svelte`, `ChatSlashPopover.svelte`, `modal.svelte.ts`)**: Added `get_agy_usage` / `parse_agy_usage_json` querying `agy usage --json`, displaying 5-hour and weekly quota progress bars, reset timestamps, manual refresh, empty-state handling, and last-known snapshot fallback when refreshes fail, plus the `/usage` slash command (`openWithTab`) for instant quota inspection.
  - **CLI Trajectory Storage Manager (`settings.rs`, `CliSettingsModal.svelte`, `lib.rs`, `types.ts`)**: Added `list_agy_conversations`, `compact_agy_conversations`, and `clean_agy_conversations` (`--yes` / `--dry-run` safety, multi-space table parsing), surfaced in a **CLI Trajectories** tab in `CliSettingsModal.svelte` with `size`/`age` sorting, per-row compact/delete controls, and confirmed bulk pruning (`Clean > 30d`, `Keep 20 Recent`).
  - **Per-Hunk `edit_file` Diff Previews & Location Normalization (`permissionDiffs.ts`, `ToolPermissionCard.svelte`)**: Render structured per-hunk `oldText`/`newText` diffs (`Hunk X of Y` badges, `+`/`-` counters, truncation cap), unified patch/`edits` fallbacks, `CommandLine` support, and decoded `file:///` URI locations in interactive permission cards.
  - **Workspace `.agent/` Parity & Agent Persona Autocomplete (`workspace.rs`, `WorkspaceModal.svelte`)**: Extended `probe_workspace_context` (`probe_directory_signals`) to detect `.agent/`, `.agent/AGENTS.md`, and `.agent/skills/`, and added `list_agy_agents` (`agy agent` + `.agent/agents/*.md` / `.agents/agents/*.md` / plugin agents) powering `<datalist>` autocomplete and quick-pick persona pills for `--agent`.
  - **ACP `session/resume` `-32002` Trajectory Recovery (`session.rs`, `+page.svelte`, `ChatView.svelte`)**: When `session/resume` rejects with `-32002` or an error, cleanly fall back to `session/new`, seed bounded prior SQLite conversation context into the new trajectory (`build_resume_fallback_context_prefix`), and emit `acp-session-reset` with a dismissible recovery banner.
  - **`conversation://` Link & KaTeX Safety (`markdownMath.ts`, `markdown.ts`, `ChatView.svelte`)**: Allowed `conversation://` links in `DOMPurify`, rendered dedicated conversation reference badges that switch to matching local sessions or copy the trajectory ID with `agy --conversation` instructions (never invoking `open_workspace_file`), stripped `\label{...}` before KaTeX rendering, and tightened inline `$...$` delimiters against shell variables, URLs, and currency ranges (`$src_dir/${name}`, `http://$host:${port}/api`, `$50-$100`).

### Fixed & Hardened
- **ACP Tool Output vs. Error Separation (`acp_client.rs`, `ToolCallNode.svelte`, `ToolCallGroup.svelte`)**: Guarded `extract_tool_call_error` strictly on `status == "failed"` while routing successful MCP/`read_file` text and `diff` blocks via `extract_tool_call_output_text` to `raw_output`, and gated UI Error Details on `step.error && step.status === "failed"`.
- **Snapshot URI Decoding & ACP Terminal Quoting (`session_diff.rs`, `acp_client.rs`)**: Added `normalize_file_uri_or_path` (`file:///` and `file://localhost/` UTF-8 percent-decoding with remote UNC `file://server/...` rejection) across snapshot path normalization, ACP `content` `diff` blocks, and PascalCase `Path` keys, and quoted structured PowerShell `terminal/create` arguments via `build_acp_terminal_command_line`.
- **Headless Print-Mode Safety & HTTP `403`/`407` Classification (`git.rs`, `setup.rs`, `acp_client.rs`)**: Added `--disable-slash-commands` and `--print-timeout` (`build_agy_commit_print_args`, `build_agy_live_probe_args`), parsed JSON `status`/`error`/`result.error` envelopes in `parse_agy_probe_json_result`, and classified HTTP `403` (forbidden/suspended), `407` (proxy auth), and timeout errors across setup verification and ACP error formatting.
- **Terminal & Shortcut Fixes (`TerminalDrawer.svelte`, `ChatView.svelte`, `markdownMath.ts`)**: Changed broken `agy agent list` quick-action button to `agy agent`, added `agy usage`, and guarded `Esc Esc` rewind hotkey (`evaluateEscEscRewind`) against active modals, dialogs, streaming cancellation, `defaultPrevented`, and popovers.

### Verification & Knowledge Base
- Added pure TypeScript tests (`permissionDiffs`, `markdownMath`) in `tests/pure-utils.test.mjs` (**13/13** passing), `svelte-check` (`0` errors, `0` warnings), Rust unit tests across `acp_client.rs`, `session_diff.rs`, `git.rs`, `setup.rs`, `settings.rs`, `session.rs`, `workspace.rs`, and `engines/agy.rs` (**169/169** passing), `npx -y akbo-cli@3.5.0 validate .`, and native Windows `npm run tauri build`.
- Updated Knowledge Units [`ARCH-ACP-001.yaml`](knowledge/architecture/ARCH-ACP-001.yaml) (v1.17.0), [`ARCH-ENGINE-001.yaml`](knowledge/architecture/ARCH-ENGINE-001.yaml) (v2.1.0), [`PROD-TOOL-001.yaml`](knowledge/product/PROD-TOOL-001.yaml) (v1.9.0), [`PROD-DIFF-001.yaml`](knowledge/product/PROD-DIFF-001.yaml) (v1.6.0), [`PROD-SETUP-001.yaml`](knowledge/product/PROD-SETUP-001.yaml) (v1.5.0), [`PROD-SETTINGS-001.yaml`](knowledge/product/PROD-SETTINGS-001.yaml) (v1.3.0), [`PROD-WS-001.yaml`](knowledge/product/PROD-WS-001.yaml) (v1.8.0), [`PROD-TERM-001.yaml`](knowledge/product/PROD-TERM-001.yaml) (v1.3.0), [`DEV-SVELTE-001.yaml`](knowledge/development/DEV-SVELTE-001.yaml) (v1.14.0), [`DEV-TEST-001.yaml`](knowledge/development/DEV-TEST-001.yaml) (v1.15.0), [`knowledge/index.yaml`](knowledge/index.yaml), and `README.md`.

---

## [0.14.0] - 2026-12-01

### Added & Changed
- **AKBO CLI v3.5.0 Upgrade & Outdated Offline-Runtime Detection (`plugins.rs`, `PluginsModal.svelte`, `mcpPresets.ts`)**:
  - Upgraded the built-in `akbo` plugin manifest (`version: "3.5.0"`, `AKBO_CLI_VERSION`, updated description for incremental `ts.Program`/`TypeChecker` AST reuse and filtered 5-minute watched `McpGraphCache`), local offline installer (`install_akbo_cli_local_internal`), launchers (`mcp.cjs`, `cli.cjs`, `hooks/on-stop.cjs`, `hooks/on-session-start.cjs`), `skills/akbo/SKILL.md`, and 1-click MCP preset (`PINNED_AKBO_CLI_VERSION` in `src/lib/utils/mcpPresets.ts`) to pin `akbo-cli@3.5.0`.
  - Added version-mismatch detection (`isAkboCliVersionOutdated`) in `mcpPresets.ts` / `PluginsModal.svelte` so existing local `plugins/akbo/node_modules/akbo-cli` installs older than `v3.5.0` display an amber update badge (`Offline CLI v<ver> (Update)`) and an `Update to v3.5.0` action button.
- **AKBO CLI v3.4.0 Corporate No-MCP CLI Fallback (`plugins.rs`, `PluginsModal.svelte`, `lib.rs`, `types.ts`)**:
  - Upgraded launchers (`mcp.cjs`, `hooks/on-stop.cjs`), and 1-click MCP preset to check plugin-local `node_modules/akbo-cli/dist/cli.js` and global `akbo` binaries before falling back to `npx`.
  - Added `cli.cjs` (`akbo_cli_script`) to the AKBO plugin bundle, forwarding `AKBO_DISALLOW_DIRS` and `--central` so every fallback CLI call (`search`, `impact`, `context --raw`, `harvest --summary --no-write-skeleton`, `invariants`, `guard`, `observe`, `upsert --from-file`, `dream`, `pool-sync`) preserves Central Pool Isolation with zero `.akb/` workspace pollution.
  - Added `hooks/on-session-start.cjs` (`SessionStart` hook in `hooks.json`) to mirror repo-local `knowledge/` on turn 1 even when MCP never launches (without calling `npx`) and inject a compact fallback path/writability notice.
  - Kept `rules/AGENTS.md` lean with a 3-line **Transport Mode (MCP vs. No-MCP CLI Fallback)** rule while placing the full 1:1 MCP-to-CLI mapping table, Windows PowerShell `--from-file` pattern, and sandbox boundary notes into `skills/akbo/SKILL.md`.
  - Added `cliOnlyMode` (`~/.gemini/config/akbo_pool.json` + `sync_akbo_mcp_config_file` omitting `mcp_config.json`), `get_akbo_cli_status` / `get_akbo_cli_status_for_home`, `install_akbo_cli_local`, BAIC policy diagnostics banner, offline CLI status pill, and **Install Offline CLI** / **CLI-Only Mode** controls in `PluginsModal.svelte`.

### Verification & Knowledge Base
- Added/updated Rust unit tests in `src-tauri/src/commands/plugins.rs` (including runtime tests for `cli.cjs` `--central`/skip flags, `on-session-start.cjs`, `cliOnlyMode`, `get_akbo_cli_status_for_home`, and `3.5.0` bundle contracts — **156/156** Rust tests) and `tests/pure-utils.test.mjs` (`mcpPresets` + `isAkboCliVersionOutdated` — **11/11** frontend suites), validated with `npm run check`, `npm test`, `cargo test --lib`, `npx -y akbo-cli@3.5.0 validate .`, and `npm run tauri build`.
- Updated [`PROD-PLUGIN-001.yaml`](knowledge/product/PROD-PLUGIN-001.yaml) (v1.8.0), [`DEV-TEST-001.yaml`](knowledge/development/DEV-TEST-001.yaml) (v1.14.0), [`knowledge/index.yaml`](knowledge/index.yaml), and `README.md`.

---

## [0.13.1] - 2026-11-29

### Changed
- **AKBO CLI v3.3.0 Upgrade (`plugins.rs`, `mcpPresets.ts`, `PluginsModal.svelte`)**:
  - Updated the built-in AKBO plugin installer manifest (`version: "3.3.0"`, updated description for warm in-memory MCP graph caching and file-level compact context), `mcp.cjs` launcher, `hooks/on-stop.cjs`, generated `rules/AGENTS.md` (documenting compact file-level `akbo_context` defaults and `scope: "symbol"` / `hops: 1` edge expansion), and generated `skills/akbo/SKILL.md` (`akbo_skill_markdown` with `--scope symbol --depth 1` and warm MCP graph cache guidance) to pin `akbo-cli@3.3.0`.
  - Updated the 1-click **AKBO AI Knowledge & Dreaming** preset in `src/lib/utils/mcpPresets.ts` to `npx -y akbo-cli@3.3.0 mcp` and refreshed the curated `akbo` catalog description in `src/lib/components/PluginsModal.svelte`.

### Verification & Knowledge Base
- Updated Rust unit tests in `src-tauri/src/commands/plugins.rs` (`test_akbo_on_stop_script_syntax`, `test_akbo_manifest_and_rules_contracts`, `test_akbo_mcp_wrapper_syntax`, `test_write_builtin_akbo_plugin_bundle_generates_3_3_0_and_preserves_pool_config`) and frontend preset tests in `tests/pure-utils.test.mjs` (**11/11** JS/TS suites & **155/155** Rust tests).
- Updated Knowledge Units [`PROD-PLUGIN-001.yaml`](knowledge/product/PROD-PLUGIN-001.yaml) (v1.6.0), [`DEV-TEST-001.yaml`](knowledge/development/DEV-TEST-001.yaml) (v1.12.0), [`knowledge/index.yaml`](knowledge/index.yaml), and `README.md`, verified via `npx -y akbo-cli@3.3.0 validate .` (**30 units**).

## [0.13.0] - 2026-11-28

### Added & Redesigned
- **Streamlined Side Workspace Explorer (`SolutionExplorer.svelte`, `ExplorerTreeRow.svelte`, `ExplorerContextMenu.svelte`, `gitStatus.ts`, `workspace.rs`)**:
  - Removed the redundant double header and duplicate collapse button in favor of a single `Explorer` / `Git` tool-window tab bar + compact workspace toolbar, saving vertical space while persisting panel width (`explorerWidth`) and active tab (`activeTab`) in `localStorage`.
  - Surfaced live Git status badges (`M`, `A`, `U`, `D`, `R`, `!`) on changed files and activity dots on ancestor folders directly inside the Explorer tree via `buildGitStatusMaps` without spawning extra Git subprocesses, plus a live change count pill on the collapsed right dock.
  - Simplified row hover actions to a clean 3-button pill (`Attach`, `@Mention`, `More ...`) so filenames remain legible on narrow widths, added full keyboard arrow navigation (`ArrowUp`, `ArrowDown`, `ArrowRight`, `ArrowLeft`, `Enter`, `Space`), and added `View Git Diff`, `Refresh Folder`, and `Copy Full Path` to the context menu.
  - Upgraded `refreshTree(true)` (with deferred `needsTreeRefresh` while collapsed) to preserve expanded folders across manual refreshes and automatic refreshes triggered on mutating tool completions, turn completions, window focus, and turn rewinds.
  - Enhanced `walk_search_dir` to match path-qualified queries containing `/` or `\` against `relative_path` while preserving strict filename matching for plain queries, and added an inline `"Show N hidden matches"` prompt when search results match hidden dotfiles.
- **Theme-Harmonized Git Changes UX & Repository Actions (`GitChangesWindow.svelte`, `git.rs`, `lib.rs`, `types.ts`)**:
  - Harmonized `GitChangesWindow.svelte` with theme CSS tokens (`bg-sidebar`, `bg-surface`, `bg-app`, `text-primary-theme`, `text-secondary-theme`, `text-muted-theme`, `border-subtle`) across all 6 dark and light themes (`soft-dark`, `warm-dusk`, `platinum-dark`, `platinum-white`, `gemini-aurora`, `cyber-emerald`).
  - Added a clean `"Working tree clean"` view with quick Push/Pull controls when ahead/behind, a live filter bar when 6+ files are changed, discoverable section actions (`Stage All`, `Unstage All`, `Undo All`), right-click `Attach to Chat` / `Mention in Prompt (@)`, and fixed tooltip positioning and deleted-file menu guards.
  - Added actionable diagnostic recovery commands and UI cards for missing Git binaries (`git_not_found`), Git 2.35+ ownership blocks (`dubious_ownership` with 1-click `git_trust_repository`), and non-Git folders (1-click `git_init_repo`).

### Fixed
- **Cross-Version Git Reliability (`src-tauri/src/commands/git.rs`)**:
  - Replaced `git status --porcelain=v1` (Git 2.11+) with version-universal `git -c core.quotepath=false status --porcelain -uall`, added C-escape/octal UTF-8 unescaping (`unescape_git_path`) and `T` typechange parsing in `parse_porcelain_v1`.
  - Updated `get_git_active_branch` to query `git symbolic-ref --short -q HEAD` first (Git 1.8+ including unborn repos with 0 commits) before falling back to `git branch --show-current` (Git 2.22+) and detached `HEAD` hashes.
  - Fixed `git_unstage_file` and `git_unstage_all` to fall back from `git restore --staged` (Git 2.23+) to `git reset -q HEAD`, and use `git rm --cached` on unborn repositories without failing on missing `HEAD`.
  - Added `run_git_diff_compat` to disable external diff drivers and mnemonic prefixes (`--no-ext-diff -c diff.noprefix=false -c diff.mnemonicPrefix=false -M`) and fall back cleanly from `--ignore-cr-at-eol` (Git 2.16+) to `-w -U3`; added untracked binary detection via `is_binary_content`.
  - Added `resolve_git_workdir` / `normalize_git_toplevel_path` (including Windows MSYS2 `/c/...` normalization) so monorepo subdirectory workspaces work cleanly, plus `GIT_OPTIONAL_LOCKS=0`, English diagnostic locale vars, standard Windows Git path fallbacks, dynamic remote resolution in `git_push`, and `handleCommitAndPush` commit-success gating.

### Verification & Knowledge Base
- Added Rust tests in `git.rs` (`test_parse_porcelain_v1_typechange_and_octal_utf8`, `test_normalize_git_toplevel_path`, `test_git_unborn_repo_unstage_and_subdirectory_status`, `test_git_init_repo_and_file_diff_binary_and_text`), backslash path-qualified test in `workspace.rs`, and `gitStatus` unit tests in `tests/pure-utils.test.mjs` (**11/11** JS/TS suites & **155/155** Rust tests).
- Updated Knowledge Units [`PROD-EXPLORER-001.yaml`](knowledge/product/PROD-EXPLORER-001.yaml) (v1.7.0), [`PROD-GIT-001.yaml`](knowledge/product/PROD-GIT-001.yaml) (v1.5.0), [`DEV-SVELTE-001.yaml`](knowledge/development/DEV-SVELTE-001.yaml) (v1.13.0), [`DEV-TEST-001.yaml`](knowledge/development/DEV-TEST-001.yaml) (v1.11.0), and `README.md`.

## [0.12.0] - 2026-11-28

### Added & Redesigned
- **Living Now Capsule & 1-Line Work Receipt (`ToolCallGroup.svelte`, `ToolCallNode.svelte`, `toolSteps.ts`, `ChatView.svelte`, `+page.svelte`)**:
  - Replaced cluttered stacked tool boxes and emoji-prefixed labels with a calm **Living Now Capsule** while streaming: shows a compact horizontal phase/milestone stepper (`visiblePhases`), single-line active work focus with automatic read/search burst grouping (`Reviewing files (N checked)`), live elapsed clock, and clickable edited-file / command outcome impact chips.
  - Collapses completed turns cleanly into a **1-Line Work Receipt** (`Updated cliSetup.ts • Ran 2 commands` / `N/M tasks completed`), expanding on click into an `[Inspect]` timeline drawer with `All`, `Files`, `Commands`, and `Errors` filters plus `Expand All / Collapse All`.
  - Preserves 4-state ACP `sessionUpdate: "plan"` milestones (`pending` | `in_progress` | `completed` | `failed`) and structured TODO tool updates per conversation turn (`gemini_msg_milestones_${sessionId}`), cleaned up automatically on session deletion.
- **Split-Pane Workspace Management Workbench (`WorkspaceModal.svelte`, `workspace.rs`, `workspaceDraft.ts`, `lib.rs`)**:
  - Redesigned workspace setup into a searchable left profile list + right configuration editor with native folder picking (`pick_workspace_directory`), explicit 1-click directory creation with parent/EDR checks (`create_workspace_directory`), instant stack/git/instructions probing (`probe_workspace_context`), a single-row segmented Execution Approval Policy selector, and dirty-state (`isWorkspaceDraftDirty`) backdrop/close discard protection.
- **Engine-Scoped CLI & Auth Setup + Windows User Environment Sync (`CliSetupModal.svelte`, `CliPathStatusBanner.svelte`, `cliSetup.ts`, `engineStore.svelte.ts`, `setup.rs`, `session.rs`, `lib.rs`)**:
  - Scoped modal header, tabs, diagnostics, and `<CliPathStatusBanner />` strictly to the currently selected CLI engine (`gemini` or `agy`) with per-engine PATH feedback (`pathAddResultByEngine`).
  - Added zero-subprocess Win32 Registry inspection (`get_user_env_vars_status`) and safe allowlisted Windows User Environment sync/clear (`sync_user_env_vars` for non-secret `GOOGLE_CLOUD_PROJECT`, `GOOGLE_CLOUD_LOCATION`, `GOOGLE_GENAI_USE_VERTEXAI`, and `AGY_ADC_AUTH`), 1-click Gemini CLI browser login (`launch_gemini_login`), native Service Account `.json` file picker (`pick_credentials_file`), `AGY_ADC_AUTH` session/test propagation, and Tab 2 default checkbox selection (`syncToUserEnvOnSave = true`, optional exports/workspace `.env.local` unselected by default).

### Fixed
- **Accurate Context Window Token Gauge (`acp_client.rs`, `contextUsage.ts`, `types.ts`, `+page.svelte`, `ChatView.svelte`)**:
  - Separated live context window occupancy (`usage_update` `used`/`size`) from cumulative multi-step turn billing usage (`lastTurnUsage`) so heavy tool turns no longer inflate the 1M context meter to 3M–5M tokens; preserves non-zero occupancy across interim turn-start resets via `mergeContextUsage`.
- **Empty-Only Prompt History Navigation (`promptHistory.ts`, `ChatPromptComposer.svelte`)**:
  - Updated `ArrowUp` / `ArrowDown` prompt history navigation (`resolvePromptHistoryNavigation`) to enter history only when starting from an empty prompt (`inputPrompt.length === 0`) without modifier keys or active text selection, preserving unsent drafts and prefilled/rewound text.
- **Cleared Auth Field Persistence (`setup.rs`)**:
  - Refactored `get_gemini_auth_config` / `save_gemini_auth_config` (`read_auth_config_from_db`, `write_auth_config_to_db`, `build_env_local_content`) so clearing optional fields persists empty strings in SQLite instead of leaving stale values behind.

### Verification & Knowledge Base
- Added Rust unit tests in `setup.rs` (`test_build_managed_user_env_plan_non_secret_gcp_vars`, `test_auth_config_db_clear_and_env_local_merge`), `workspace.rs` (`test_probe_workspace_context_and_create_directory`), and `acp_client.rs` (`test_extract_context_usage_from_update_and_prompt_result_separation`), plus expanded `tests/pure-utils.test.mjs` across `contextUsage`, `workspaceDraft`, `cliSetup`, `promptHistory`, and `turnProgress` (10 JS/TS tests & 151 Rust tests).
- Updated Knowledge Units [`ARCH-ACP-001.yaml`](knowledge/architecture/ARCH-ACP-001.yaml) (v1.16.0), [`PROD-WS-001.yaml`](knowledge/product/PROD-WS-001.yaml) (v1.7.0), [`PROD-SETUP-001.yaml`](knowledge/product/PROD-SETUP-001.yaml) (v1.4.0), [`DEV-SVELTE-001.yaml`](knowledge/development/DEV-SVELTE-001.yaml) (v1.12.0), [`DEV-TEST-001.yaml`](knowledge/development/DEV-TEST-001.yaml) (v1.10.0), and [`knowledge/index.yaml`](knowledge/index.yaml).

## [0.11.2] - 2026-11-26

### Changed
- **AKBO CLI v3.2.0 Upgrade (`plugins.rs`, `mcpPresets.ts`, `McpModal.svelte`)**:
  - Updated the built-in AKBO plugin installer manifest (`version: "3.2.0"`, updated description for Semantic TS `ts.Program`/`TypeChecker` + WASM tree-sitter AST extraction), `mcp.cjs` launcher, `hooks/on-stop.cjs`, and generated `skills/akbo/SKILL.md` (`akbo_skill_markdown`) to pin `akbo-cli@3.2.0`.
  - Extracted `buildMcpPresets` into `src/lib/utils/mcpPresets.ts` and updated the 1-click **AKBO AI Knowledge & Dreaming** MCP preset to `npx -y akbo-cli@3.2.0 mcp`.
- **Tests, Knowledge Base & Documentation**:
  - Extracted `write_builtin_akbo_plugin_bundle` in `plugins.rs` and added end-to-end installer test coverage (`test_write_builtin_akbo_plugin_bundle_generates_3_2_0_and_preserves_pool_config`) verifying all 7 generated bundle files, `akbo-cli@3.2.0` version pinning, and `akbo_pool.json` preservation on Repair / Update, alongside updated `akbo_manifest_and_rules_contracts` / `on-stop` / `mcp.cjs` assertions (147/147 Rust tests).
  - Added `mcpPresets` unit test in `tests/pure-utils.test.mjs` verifying `akbo-cli@3.2.0` pinning and workspace path routing (5/5 frontend tests).
  - Updated `PROD-PLUGIN-001.yaml` (v1.5.0), `DEV-TEST-001.yaml` (v1.9.0), and `README.md`.

## [0.11.1] - 2026-11-26

### Fixed & Changed
- **AKBO IDE Fallback Dynamic Pool Routing (`plugins.rs` `mcp.cjs` & `on-stop.cjs`)**: Fixed central pool resolution when Antigravity IDE launches `mcp.cjs` without `WORKSPACE_DIR`/`PROJECT_DIR` (falling back to the plugin directory). Instead of pinning `AKBO_POOL_DIR` to `projects/akbo`, `mcp.cjs` now exports `AKBO_CENTRAL_POOL_DIR` and `AKBO_DISALLOW_DIRS`, fails fast with `isError: true` when write/context tools omit `dir`, and dynamically injects `pool` (`<centralPoolRoot>/projects/<project>`) per `tools/call`. `hooks/on-stop.cjs` now ignores plugin-directory fallback turns to prevent spurious `projects/plugin-akbo` creation.
- **Non-Destructive Repo-Local `knowledge/` Mirroring & Provenance Rules (`plugins.rs`)**: Both `mcp.cjs` and `hooks/on-stop.cjs` non-destructively mirror existing repo-local `knowledge/` files into `~/.akb/central-pool/projects/<project>/knowledge/` while preserving repository files untouched. Updated `rules/AGENTS.md` with explicit `dir` passing and `local+pool` provenance guidance.
- **AKBO CLI v3.1.0 Pinning (`plugins.rs` & `McpModal.svelte`)**: Updated the built-in AKBO plugin manifest (`version: "3.1.0"`), `mcp.cjs` launcher, `hooks/on-stop.cjs`, `skills/akbo/SKILL.md`, and the `McpModal.svelte` AKBO preset to pinned `akbo-cli@3.1.0`.
- **Tests & Knowledge Base**: Added Rust/Node runtime verification tests in `plugins.rs` (`test_akbo_scripts_node_syntax_and_on_stop_fallback_mirroring` and `test_akbo_mcp_script_fallback_routing_and_error_guards`) and updated `PROD-PLUGIN-001.yaml` and `DEV-TEST-001.yaml`.

## [0.11.0] - 2026-11-26

### Added & Architectural
- **Pluggable Multi-CLI Engine Registry & Transport Abstraction (`src-tauri/src/engines/`, `src-tauri/src/transports/`, `engineStore.svelte.ts`)**:
  - Replaced hardcoded `activeEngine === "agy"` branching across Rust backend and Svelte frontend with a centralized `CliEngineAdapter` trait (`GeminiEngineAdapter`, `AgyEngineAdapter`), `EngineCapabilities` flags, and `TransportProtocol` (`Acp`, `StreamJson`, `CodexRpc`) + `AgentTransport` abstractions so future CLIs (e.g., Claude Code, Codex) require only registering a new adapter.
  - Added unified `ProcessSupervisor::build_cli_command` helper for Windows `.cmd`/native CLI spawning across session, setup, git, and plugin commands.
  - Added reactive frontend `engineStore` (`src/lib/stores/engineStore.svelte.ts`), reusable `<EngineSwitcher />` (`compact-pill`, `toggle-bar`, `cards`), and `<CliPathStatusBanner />` for 1-click header/settings engine switching and user `PATH` repair.
  - Added `engineModels.ts` (`sanitizeModelForEngine`, `getEffectiveModel`, per-(workspace, engine) remembered model storage in `localStorage`) and synchronized effective fallback labels (`auto (fallback)`) consistently across `ChatView` header, `Sidebar` footer & workspace dropdown, and `WorkspaceModal` list.
- **Antigravity CLI v0.1.33+ & Gemini CLI v0.71.1 Alignment**:
  - Added Antigravity `orchestrator` mode, `gemini-4-hydrogen-*` / `carbon` / `neon` / `argon` catalog presets, `--effort` / `--agent` / `--sandbox` / `--add-dir` flags, live turn steering (`steer_active_turn`) and prompt queuing, native `--compress` / `/compact` support, and active-engine routing for AI commit message generation (`generate_commit_message_with_llm_for_engine`).
  - Aligned Gemini CLI v0.71.1 runtime compatibility (`settings.json` schema handling, `--include-directories`, ACP `_meta` permission reset pointer preservation, and nested context-window token parsing in `setup.rs`).
- **Performance & Rendering**:
  - Added message windowing ("Show earlier messages" pagination) in `ChatView.svelte` and bounded LRU caching (`MAX_MARKDOWN_CACHE = 300`) in `markdown.ts`.

### Fixed
- **Sidebar Footer & Cross-Engine Model Display (`Sidebar.svelte`, `WorkspaceModal.svelte`, `engineModels.ts`, `gemini.rs`)**:
  - Fixed the sidebar footer near the version display still showing `agy`-specific models (such as `gemini-4` / `gemini-4-argon`) after switching engines to `gemini`; all workspace model displays now resolve through `getEffectiveModel`.
- **AKBO Plugin Installer, Hook Contract & Onboarding Rules (`plugins.rs`, `PluginsModal.svelte`)**:
  - Removed non-manifest `"skills"`, `"rules"`, `"mcpServers"` fields from generated `plugin.json` (eliminating `agy plugin validate` warnings and runtime `customization.go` path errors; `agy` auto-discovers directories automatically).
  - Fixed `hooks/on-stop.cjs` to emit valid empty `protojson` `{}` on `stdout` instead of `{"status": ...}` (resolving `unknown field "status"` hook failures in `agy`) and check camelCase `payload.continuationActive || payload.continuation_active`.
  - Updated generated `rules/AGENTS.md` with initial codebase analysis onboarding (`akbo_harvest` + `akbo_upsert_units`) and corrected `akbo_record_observation` schema fields (`topic`, `finding`, `reproducible_fix`, `associated_files`).
  - Added 1-click **Repair / Update** action on the installed AKBO card in `PluginsModal.svelte` (preserving `akbo_pool.json`) and clarified `--stage-only` staging behavior.
- **Knowledge Base & Automated Verification**:
  - Fixed existing YAML syntax errors in `ARCH-ENGINE-001.yaml` and `PROD-EXPLORER-001.yaml`, added `ADR-005.yaml`, and updated `ARCH-ENGINE-001`, `PROD-MODEL-001`, `PROD-PLUGIN-001`, `DEV-SVELTE-001`, `DEV-TEST-001`, and `knowledge/index.yaml` (verified via `npx -y akbo-cli@3.0.0 validate .`).
  - Added `tests/pure-utils.test.mjs` (`npm test`) and Rust unit tests in `transports/mod.rs`, `engines/agy.rs`, `engines/gemini.rs`, `engines/mod.rs`, `plugins.rs`, `session.rs`, `settings.rs`, `setup.rs`, `acp_client.rs`, and `database.rs`.

---

## [0.10.2] - 2026-11-25

### Fixed & Enhanced
- **Strict ACP MCP Schema Normalization, Session Reset & Runtime Diagnostics (`mcp.rs`, `McpModal.svelte`, `PluginsModal.svelte`, `lib.rs`)**:
  - **ACP `McpServerStdio` & `McpServerHttp` Schema Compliance**: Added `format_acp_kv_array` and `build_acp_mcp_entry` in `mcp.rs` to normalize `env` and `headers` maps (`{K: V}`) into the strict ACP `Array<{ name, value }>` format, always emit `args` and `env` arrays on stdio servers (resolving `gemini --acp` `session/new` `-32603` Zod validation failures), emit `type: "http"` with `headers` arrays for `url`/`serverUrl` servers, and fall back from `agy-node` to `node` when `agy-node` is absent from `PATH`.
  - **Eliminated Duplicate Plugin MCP Spawns**: Removed un-namespaced duplicate plugin server aliases in `get_active_mcp_servers_for_session` so enabled plugin servers preload once (`<plugin>_<server>`) without doubling work inside `agy`'s 5-second preload deadline.
  - **Automatic ACP Session Reset on MCP & Plugin Changes**: Saving MCP settings in `McpModal.svelte` or toggling/installing/uninstalling plugins in `PluginsModal.svelte` now calls `restart_gemini_session`, ensuring the next prompt initializes a fresh `session/new` with updated tools.
  - **Playwright Preset & Runtime Diagnostics**: Added a 1-click **Playwright Browser** preset (`npx -y @playwright/mcp@latest`) and `diagnose_mcp_runtime` Tauri command to scan the latest `agy` `acp-server-*.log` for BAIC admin policy blocks (`mcp disabled by BAIC admin controls`), 5-second preload timeouts (`context deadline exceeded`), and server spawn errors.
  - **AKBO CLI v3.0.0 Pinning (`plugins.rs`)**: Updated built-in AKBO plugin manifest, `mcp.cjs` launcher, `hooks/on-stop.cjs`, and `skills/akbo/SKILL.md` to pinned `akbo-cli@3.0.0` (Hybrid AST CKG & diff-aware guardrails).
  - **Standards & Verification**: Updated [PROD-MCP-001.yaml](file:///c:/AIFiles/gemini-desktop/knowledge/product/PROD-MCP-001.yaml) (v1.6.0) and expanded unit tests (`test_acp_mcp_env_and_http_normalization`, `test_diagnose_agy_log_content_admin_and_timeout`), bringing Rust backend tests to **125/125 passing**.

---

## [0.10.1] - 2026-11-25

### Changed & Fixed
- **AKBO Plugin Stability, Version Pinning & Safe Staged Dreaming (`plugins.rs`, `PluginsModal.svelte`, `McpModal.svelte`)**:
  - **Safe Staged Consolidation by Default (`stageOnly: true`)**: Updated `get_akbo_pool_config_internal`, `install_builtin_akbo_plugin`, `hooks/on-stop.cjs`, and `PluginsModal.svelte` to default `stageOnly` to `true`, staging candidate ADRs in `.akb/staged/` for user review instead of auto-approving immediately; explicitly passes `--auto-approve` when staging is disabled.
  - **Deterministic Runner Resolution & `akbo-cli@2.0.0` Pinning**: Replaced floating `akbo-cli@latest` / unpinned `akbo-cli` invocations across `mcp.cjs`, `hooks/on-stop.cjs`, `skills/akbo/SKILL.md`, and the `McpModal.svelte` AKBO preset with a three-tier resolver: workspace-local `dist/cli.js` (when `package.json` `name === 'akbo-cli'`) -> globally installed `akbo-mcp` / `akbo` on `PATH` -> pinned `npx -y akbo-cli@2.0.0`.
  - **Zero-Overhead `on-stop.cjs` Observation Gating**: Added an observation scan across `<central_pool>/projects/<project>/.akb/sessions/*/observations.jsonl` in `hooks/on-stop.cjs` to immediately return `no_pending_observations` and skip spawning the CLI on turns without unconsolidated observations.
  - **Updated AKBO Metadata & Skill Playbook**: Updated plugin/catalog descriptions to **Structural Codebase Knowledge Graph (CKG)** and refreshed `skills/akbo/SKILL.md` with `--list-staged`, `--approve all`, and `context <symbol_or_file>` boundary blast-radius commands.
  - **Standards & Verification**: Updated [PROD-PLUGIN-001.yaml](file:///c:/AIFiles/gemini-desktop/knowledge/product/PROD-PLUGIN-001.yaml) (v1.2.0) and unit tests (`test_akbo_on_stop_script_syntax`, `test_akbo_mcp_wrapper_syntax`).

---

## [0.10.0] - 2026-11-24

### Added & Enhanced
- **Universal Code Location, Line Goto & Resource Link Navigation (`workspace.rs`, `markdown.ts`, `ChatView.svelte`)**:
  - Implemented `normalize_open_target`, `parse_target_line_col`, and `find_matching_file_in_workspace` in the Rust backend to universally handle code locations with line numbers, fragments, query strings, and parenthesized annotations (e.g. `api/main.py:179`, `file.py:179:15`, `file.py:179-185`, `#L179-L185`, `file.py(179)`, `file.py (upload_file)`).
  - Preserved Windows drive colons (`C:\...` at index 1 or `/C:\...` at index 2) so drive letter colons are never confused with line numbers.
  - Resolved Antigravity Brain session artifacts (`.gemini/antigravity/brain/...` and `<appDataDir>\brain\<conversation-id>\...`) and home paths (`~`).
  - Implemented fuzzy workspace subdirectory search: relative targets such as `api/main.py` are automatically discovered inside workspace subdirectories (e.g. `backend/api/main.py` or `src/api/main.py`) when omitted from the root.
  - Multi-tier editor launching:
    - **Tier 1 (Direct Goto)**: When line numbers are present, executes `cmd.exe /c <editor> -r -g "<path>:<line>"` with `CREATE_NO_WINDOW (0x08000000)` across VS Code (`code`), Cursor (`cursor`), and Windsurf (`windsurf`) to open and jump directly to the target line without terminal window flashing.
    - **Tier 2 (Default Application)**: Opens via Windows ShellExecute (`open::that_detached` / `cmd.exe /c start "" "<path>"`) using the registered default app.
    - **Tier 3 (Notepad Fallback)**: Automatically falls back to Notepad for unassociated file extensions on Windows.
  - **Interactive "Create & Open" Confirmation**: When a referenced file does not exist on disk, prompts the user via `dialogManager.confirm` to create missing parent folders and files on demand.

- **DOMPurify Link Target Protection & Rich Markdown Pills (`markdown.ts`, `ChatView.svelte`)**:
  - Fixed a critical silent click-drop bug where DOMPurify stripped the `href` attribute on non-web URIs (`file:///...` and paths with colons `api/main.py:179`), leaving empty `<a>` tags with null click targets.
  - Embedded protected `data-path="${cleanHref}"` and `data-raw-path` attributes on all rendered markdown links, whitelisting them in DOMPurify's `ADD_ATTR`.
  - Configured DOMPurify `ALLOWED_URI_REGEXP` to whitelist `file:`, relative paths, and colon-delimited line numbers.
  - Upgraded the chat click interceptor in `ChatView.svelte` with multi-attribute fallbacks (`data-path` -> `data-raw-path` -> `href` -> `textContent`), guaranteeing clicks are captured reliably.
  - Rendered interactive **File Link Pills** with `📄` file emoji and `↗` indicator, with hover tooltips (`"Open <file:line> in default app"`).
  - Autolinked standalone file mentions like `📄 filename.ext:line` into interactive link pills.

- **ACP Streaming Completion & Lingering Tool Call Supervisor (`acp_client.rs`, `toolSteps.ts`, `+page.svelte`)**:
  - Resolved the persistent issue where the UI remained in a "working/streaming" spinning state even though the underlying CLI finished its execution.
  - Implemented strict turn-end evaluation in `acp_client.rs`, ensuring `stopReason: "end_turn"` or prompt return immediately emits `is_done: true` and cleans up session tracking.
  - Implemented proactive tool call step cleanup, transitioning any lingering `in_progress` steps to `completed` upon turn completion.

- **Automated Verification & Standards**:
  - Expanded backend unit test suite in `src-tauri/src/commands/workspace.rs` with line and column parsing, Windows drive line handling, fuzzy workspace matching, and create-if-missing tests (`test_normalize_open_target_line_and_col_numbers`, `test_fuzzy_workspace_search_and_line_stripping`, `test_open_workspace_file_create_if_missing`).
  - Total automated unit tests increased to **122/122 passing**.
  - Updated [ARCH-ACP-001.yaml](file:///c:/AIFiles/gemini-desktop/knowledge/architecture/ARCH-ACP-001.yaml) (v1.15.0) and [PROD-EXPLORER-001.yaml](file:///c:/AIFiles/gemini-desktop/knowledge/product/PROD-EXPLORER-001.yaml) (v1.6.0).

---

## [0.9.0] - 2026-11-24

### Added & Enhanced
- **1-Click AKBO Knowledge Oracle & Central Memory Pool Plugin Installer (`PluginsModal.svelte`, `plugins.rs`)**:
  - Added native 1-click installation for the AKBO Knowledge Oracle plugin directly within the Plugins & Extensions Catalog.
  - Automatically scaffolds and enables the complete bundle in `%USERPROFILE%\.gemini\config\plugins\akbo\`:
    - `plugin.json`: Version 2.0.0 manifest referencing skills, rules, MCP servers, and lifecycle hooks.
    - `mcp_config.json`: Bundles `npx -y akbo-cli mcp` for zero-token AST Codebase Knowledge Graph (CKG) queries.
    - `hooks.json` & `on-stop.cjs`: Post-turn `Stop` lifecycle hook for autonomous out-of-band memory consolidation ("dreaming").
    - `rules/AGENTS.md`: Agent guidelines for pre-execution CKG grounding, out-of-band observation recording, and safety guardrails.
    - `skills/akbo/SKILL.md`: Reusable playbook for `/dream`, `/invariants`, `/harvest`, and impact analysis.
  - Implemented `install_builtin_akbo_plugin` in Rust backend, mapped to `install_agy_plugin` for target `akbo`.

- **Central Knowledge Pool GUI Configuration (`PluginsModal.svelte`, `plugins.rs`)**:
  - Added an expandable configuration drawer on the installed AKBO card in `PluginsModal.svelte`.
  - Added Tauri IPC commands `get_akbo_pool_config` and `save_akbo_pool_config`, persisting settings to `%USERPROFILE%\.gemini\config\akbo_pool.json`.
  - Configurable Central Knowledge Pool directory (mirroring project structures under `<central_pool>/projects/<project-name>/`).
  - Interactive switch to toggle `--stage-only` proposal review mode vs. autonomous auto-approve mode.

- **Clean Plugin Uninstallation & Disk Cleanup**:
  - Enhanced `uninstall_agy_plugin_internal` to cleanly remove plugin files from `%USERPROFILE%\.gemini\config\plugins\<name>` upon uninstallation.

- **Automated Verification & Standards**:
  - Updated [PROD-PLUGIN-001.yaml](file:///c:/AIFiles/gemini-desktop/knowledge/product/PROD-PLUGIN-001.yaml) (v1.1.0) with AKBO plugin installation and Central Knowledge Pool GUI standards.
  - Added unit test suites verifying AKBO pool configuration serialization and defaults (`test_akbo_pool_config_serialization`, `test_akbo_pool_config_defaults`) bringing backend tests to 115/115 passing.

---

## [0.8.1] - 2026-11-24

### Fixed & Enhanced
- **Dynamic MCP Server & Plugin Tool Aggregation in ACP Mode (`mcp.rs`, `session.rs`)**:
  - Fixed a critical Agent Client Protocol (ACP) session bootstrapping gap where `mcpServers: []` was hardcoded in `session/new`, causing Antigravity CLI (`agy acp`) to drop all configured session MCP servers.
  - Implemented `get_active_mcp_servers_for_session` to dynamically aggregate and format active MCP servers across enabled Antigravity plugins, global configuration, and workspace configuration into the official ACP `mcpServers` array.
  - Resolved plugin sidecar module resolution failures by resolving relative path arguments in plugin manifests to absolute paths against the plugin root and automatically injecting the plugin directory as `cwd`.
  - Added namespaced plugin server registration (`<plugin>_<server>`) alongside direct aliases to ensure compatibility with skill definitions and corporate multi-agent workflows.
  - Preserved workspace precedence and explicit tool suppression (`disabled: true`).
  - Added `get_session_mcp_servers` Tauri IPC command for frontend introspection and automated test harnesses.

- **AKBO AI Knowledge Base & Memory Dreaming MCP Preset (`McpModal.svelte`)**:
  - Added a 1-click **AKBO AI Knowledge & Dreaming (MCP)** preset (`npx -y akbo-cli mcp`) to `PRESETS` in `McpModal.svelte`.
  - Enables zero-token AST Codebase Knowledge Graph (CKG) search, blast-radius calculation, runtime observation recording, and out-of-band memory consolidation ("dreaming") across Gemini CLI and Antigravity CLI sessions.

- **Architecture Standard & Automated Verification**:
  - Updated [PROD-MCP-001.yaml](file:///c:/AIFiles/gemini-desktop/knowledge/product/PROD-MCP-001.yaml) (v1.5.0) to standardize ACP multi-layer MCP server aggregation and plugin path resolution.
  - Added unit test suites verifying workspace server filtering, disabled tool suppression, and plugin argument resolution (`test_get_active_mcp_servers_for_session_workspace_and_filtering`, `test_plugin_mcp_args_resolution_and_cwd_injection`).

---

## [0.8.0] - 2026-11-22

### Added & Enhanced
- **Unified Command Palette (`Ctrl+P` / `Ctrl+Shift+P`, `CommandPaletteModal.svelte`)**:
  - Global hotkeys `Ctrl+P` and `Ctrl+Shift+P` plus a dedicated search button in `Sidebar.svelte` for fast keyboard-driven navigation.
  - Interactive fuzzy search across slash tools (`/plan`, `/diff`, `/terminal`, `/mcp`, `/compact`, `/setup`, `/settings`, `/doctor`), active conversation switching, and instant theme selection (`Dark`, `Light`, `System`).
  - Integrated with `modalManager` (`src/lib/modal.svelte.ts`) with keyboard arrow navigation, active item selection, and backdrop dismissal.

- **Conversation Forking & Branching from Any Turn (`fork_session`)**:
  - Fork any conversation from any assistant response in `ChatView.svelte` into a new independent session without altering or losing the original discussion history.
  - Added `fork_session` in `database.rs` and exposed Tauri command `fork_session` in `commands/db.rs` copying messages up to the chosen turn with new UUIDs and custom branch titles (`Original Session (Fork)`).
  - Added comprehensive backend unit tests (`test_fork_session`, `test_fork_session_entire_history_and_custom_title`).

- **Direct File & Screenshot Drag-and-Drop Attachment (`ChatView.svelte`, `ChatPromptComposer.svelte`)**:
  - Interactive HTML5 drag-and-drop zone with animated glassmorphism dashed overlay.
  - Automatically processes dropped image files (`.png`, `.jpg`, `.webp`, `.gif`, `.svg`) via `save_clipboard_image` into `.gemini/attachments/` and generates preview thumbnail chips.
  - Resolves dropped workspace source code files and documents relative to the active workspace into standard `@path` references.

- **Tool Execution Tree Multi-Toggle & Error Filtering (`ToolCallGroup.svelte`, `ToolCallNode.svelte`)**:
  - Added filter pills: **"All (N)"** vs **"Errors Only (M)"** to isolate failed tool calls immediately.
  - Added **"Expand All / Collapse All"** button (`ChevronsUpDown` / `ChevronsDownUp`) to expand or collapse all step parameters, raw stdout, and error traces simultaneously.
  - Propagated `forceExpanded` property to `ToolCallNode.svelte` while preserving manual per-card click toggling.

- **Session Context Token & Ceiling Meter**:
  - Live token consumption meter in the chat header tracking active tokens against the 1M ceiling.
  - Visual warning badge and compact suggestion when approaching 750,000+ tokens.

- **Clipboard Image & Screenshot Pasting**:
  - Paste screenshots directly (`Win+Shift+S` or image copy via `Ctrl+V`) into composer.
  - Backend `save_clipboard_image` command saves images into `.gemini/attachments/` and renders preview thumbnail chips.

- **Prompt History Navigation**:
  - `↑` and `↓` arrow navigation in `ChatPromptComposer.svelte` cycling through past sent prompts while preserving active in-progress drafts.

- **Markdown Sanitization & Safe Code Block Copy**:
  - Integrated `DOMPurify` to sanitize rendered HTML and prevent XSS.
  - Replaced inline `onclick` string handlers on code block copy buttons with safe delegated event listeners in `ChatView.svelte`.

---

## [0.7.7] - 2026-11-21

### Added & Enhanced
- **Standalone Portable Executable Distribution (`.github/workflows/release.yml`, `README.md`)**:
  - Re-introduced automated publishing of `GeminiDesktop-Portable.exe` in the GitHub Actions release workflow.
  - Generates and attaches the zero-install standalone Windows executable (`GeminiDesktop-Portable.exe`) alongside official WiX MSI (`.msi`) and NSIS (`-setup.exe`) installers.
  - Implemented resilient release asset upload step with automatic retries in CI/CD pipeline.
  - Updated download and installation instructions in `README.md`.

---

## [0.7.6] - 2026-11-21

### Added & Enhanced
- **Adaptive Fluid Width & Visible Area Scaling (`ChatView.svelte`, `ChatPromptComposer.svelte`)**:
  - Replaced the fixed `max-w-3xl` (768px) message constraint with a fluid, responsive container (`w-full max-w-4xl lg:max-w-5xl xl:max-w-6xl 2xl:max-w-7xl mx-auto`).
  - Conversation blocks, code blocks, diffs, tables, and tool progress trees now seamlessly expand to utilize the full visible canvas on larger screens and when collateral navigation panels (Left Sidebar and Right Solution Explorer) are collapsed.
  - Automatically re-adjusts between reading comfort (`896px` / `1024px`) when sidebars are open and expanded width (`1152px` / `1280px`) when panels are collapsed.
  - Sized user prompt bubbles proportionally (`max-w-xl sm:max-w-2xl lg:max-w-3xl`) right-aligned to maintain balanced typography, while assistant messages utilize `w-full min-w-0` across the conversation column.
  - Synchronized width scaling across the entire chat surface:
    - **Prompt Composer** (`ChatPromptComposer.svelte`): Scaled to `max-w-4xl lg:max-w-5xl xl:max-w-6xl 2xl:max-w-7xl mx-auto`.
    - **Plan Mode Workbench** (`PlanWorkbench.svelte`): Wrapped in coordinated responsive width container.
    - **ACP Tool Permission Intercept Card** (`ToolPermissionCard.svelte`): Centered and aligned to fluid container.
    - **Instant Debug Doctor Diagnostic Banner** (`DebugDoctorBanner.svelte`): Expanded to match conversation width.
    - **Empty State Starter Cards** (`ChatView.svelte`): Increased grid width to `max-w-xl lg:max-w-2xl xl:max-w-3xl` for improved card proportions.

---

## [0.7.5] - 2026-11-20

### Added
- **True Wall-Clock Turn Duration & Human-Friendly Telemetry**:
  - Replaced isolated tool subprocess runtime summation with accurate wall-clock turn duration ($\Delta t = t_{\text{assistant}} - t_{\text{user}}$) for conversation history, accurately reflecting total thinking, searching, and synthesis time.
  - Added live elapsed timer (`started_at`) that increments reactively every second during active streaming with a pulse indicator (`Executing tasks (2/4 completed)... 1m 15s`).
  - Added `formatDuration(ms)` helper in `toolSteps.ts` formatting durations concisely across thresholds: `< 10s` (e.g. `0.4s`, `4.8s`), `10s - 59s` (e.g. `24s`, `58s`), `60s+` (e.g. `2m 15s`, `3m`), and `60m+` (e.g. `1h 12m`).
  - Integrated turn duration metrics directly into the assistant message footer alongside token usage (`3:45 PM • 2m 15s • ~1,450 tokens`).
- **Antigravity-Inspired Hierarchical Tool Execution Progress Tree (`ToolCallGroup.svelte`)**:
  - Multi-step tool runs are now dynamically grouped into an expandable progress tree component inspired by modern agentic IDEs.
  - While an agent is working, completed steps are tucked away into an accordion header (`[▶] Executing tasks (N/M completed)...`) displaying only the currently active working step underneath to eliminate visual clutter.
  - When all tasks finish, steps collapse into a single compact header (`[▶] N steps completed • 2m 15s`) with a one-click toggleable tree view (`View tree` / `Hide tree`).
  - Individual tool cards in `ToolCallNode.svelte` now display human-readable duration badges (`formatDuration(step.duration_ms)`).

---

## [0.7.4] - 2026-11-20

### Fixed & Optimized
- **Antigravity CLI (`agy`) ACP Turn Completion & Hanging Fix**:
  - Resolved an issue where ACP turns with `agy-cli` occasionally remained stuck showing "working" after completion.
  - Added resilient JSON-RPC ID parsing supporting both numeric and string integer IDs (`as_u64()` and string parsing).
  - Enhanced the ACP fallback result detector in `acp_client.rs` to explicitly match `val.pointer("/result/stopReason")` and fall back to `get_active_local_session()` if `take_prompt_session(id)` misses, guaranteeing that `agy` turn completions (which send `stopReason: "end_turn"` without redundant content fields) always emit `is_done: true`.
  - Added `has_pending_prompt_for_session` to accurately track in-flight prompt turns and avoid spurious session cancellations on idle engines.
- **Steering Response Completion & Clean Guiding**:
  - Fixed a frontend race condition in `+page.svelte` where genuine steering response completions were trapped and swallowed as prompt cancellations, causing an infinite "is work completed?" cycle.
  - Conditioned user steering prompt generation in `session.rs` so plan task classifications (`ADD_TASK`, `MODIFY_TASK`, `CANCEL_TASK`) are only applied in Plan Mode, eliminating steering prompt poisoning during standard chat/code turns.

### Changed & Refactored
- **Prompt Composer Toolbar Decluttering (`ChatPromptComposer.svelte`)**:
  - Removed duplicate Policy Approval Mode badge from the input bar (already displayed prominently in the top header and configured in workspace settings), eliminating horizontal wrapping on narrower windows.
  - Moved standalone *Debug Doctor* button into the **Attach** quick menu (keeping `Ctrl+Alt+D`, `/doctor`, and automatic clipboard paste detection fully functional), giving the working directory chip and send controls a clean, uncluttered layout.
- **Empty State Interactive Onboarding (`ChatView.svelte`)**:
  - Replaced static text with dynamic CLI engine identification (`Antigravity CLI (agy)` vs `Gemini CLI`).
  - Added 3 one-click interactive starter prompt cards:
    - 🔍 **Architecture**: *"Explain the architecture, folder structure, and tech stack of this workspace"*
    - ⚡ **Git Changes**: *"Inspect git status, summarize uncommitted changes, and identify what needs attention"*
    - 📝 **Feature Plan**: *"/plan Create an implementation plan for my next feature or refactoring task"*
- **Header Bar Streamlining (`ChatView.svelte`)**:
  - Integrated "Compress Context" into the **Export & Actions** dropdown menu with its `/compress` shortcut, decluttering the top header bar and keeping it focused on chat title, active model, and session diff badges.
- **Hierarchical Tool Execution Tree & Progress Stack (`ToolCallGroup.svelte`)**:
  - Replaced the flat vertical stack of individual tool cards with a collapsible hierarchical tree component inspired by modern agentic IDEs.
  - While an agent is working, completed steps are tucked into a compact accordion header (`[▶] Executing tasks (N/M completed)...`) while displaying only the single active running step underneath with a live spinner.
  - When execution finishes, all steps collapse into a single clean summary (`[▶] N steps completed (X.Xs)`), leaving the assistant's final Markdown response clean and fully readable without terminal card clutter.
  - Interactive "View tree" / "Hide tree" toggle allows users to expand the tree hierarchy with tree-branch connectors, status checkmarks, and duration badges at any time.
- **Semantic Human-Friendly Task Summaries (`resolve_human_friendly_tool_title`)**:
  - Eliminated robotic machine identifiers (`call_0`, `call_1`, `tool`) from tool cards.
  - Dynamically extracts semantic user intent from `parameters` (`toolSummary`, `CommandLine`, `Path`, `query`), formatting natural action titles like `Run cargo test --lib`, `Read knowledge/index.yaml`, and `Edited src/acp_client.rs`.

---

## [0.7.3] - 2026-11-18

### Added
- **Antigravity CLI (`agy`) Plugins & Extensions Hub (`PluginsModal.svelte`)**:
  - Full native GUI management for Antigravity agent plugins and modular extension bundles.
  - **Installed Plugins (`Manage`)**: Live queries installed plugins via `list_agy_plugins` (`agy plugin list --json`), displaying skill counts, MCP server attachments, and active rules, with live 1-click Enable / Disable switches (`toggle_agy_plugin`), Explorer folder access, and uninstallation.
  - **Explore Catalog**: Curated directory of official and partner plugins (`android-cli-plugin`, `chrome-devtools-plugin`, `firebase`, `science`, `google-antigravity-sdk`) with 1-click installation and custom target install (`install_agy_plugin`).
  - **Custom Plugin Studio (`+ Create Custom`)**: Interactive scaffolding wizard to generate and activate custom plugin bundles in `%USERPROFILE%\.gemini\config\plugins\<name>\` (`create_custom_plugin`), pre-configuring `plugin.json`, `README.md`, skills, MCP tools, agent rules (`rules/AGENTS.md`), and specialist subagents.
  - **Dual-Engine Awareness**: Seamlessly displays an educational banner when `gemini` CLI is active, informing users that plugins are an `agy` agentic feature without disruptive conversion prompts.
- **Backend Rust Plugin IPC Commands**:
  - Implemented `list_agy_plugins`, `toggle_agy_plugin`, `install_agy_plugin`, `uninstall_agy_plugin`, `create_custom_plugin`, and `open_plugin_directory` in `src-tauri/src/commands/plugins.rs` with full unit test coverage.

### Changed & Refactored
- **Sidebar UX Architecture Redesign (Pinned Chat Hero + Bottom Settings Hub)**:
  - Eliminated the 9-button vertical stack in `Sidebar.svelte` that pushed recent conversations below the fold on standard and laptop screens.
  - Assigned primary vertical height (`flex-1 min-h-0 overflow-y-auto`) to **Recent Chats**, keeping 10–15+ conversations immediately visible without scrolling.
  - Placed compact high-frequency chat actions (`+ New Chat` and `Search History`) directly beneath the Workspace Selector.
  - Reorganized secondary tools into a compact bottom toolbar:
    - Side-by-side Developer Drawer toggles: `Terminal` (`Ctrl+\``) and `Workspace Explorer` (`Ctrl+Alt+L`).
    - Unified **Tools & Settings** launcher opening a sleek upward-floating popover for `Prompt Library`, `MCP Servers`, `Plugins & Extensions`, `CLI & Auth Setup`, `CLI Settings`, and `Theme & Colors`.

---

## [0.7.2] - 2026-11-17

### Added
- **Interactive `/` Tools & Slash Commands Autocomplete Palette**:
  - Introduced an interactive `/` tools and commands autocomplete popover (`ChatSlashPopover.svelte`) in the chat prompt composer.
  - Dynamically adapts available tools based on the active CLI engine (`gemini` vs `agy`):
    - **Antigravity CLI (`agy`)**: Surfaces `/plugins` (browse marketplace plugins, custom skills, and extensions).
    - **Gemini CLI (`gemini`)**: Surfaces `/compress` (prompt context compression).
    - **Core Desktop Tools**: Surfaces `/plan` (Plan Mode Workbench), `/diff` (Visual Diff & File Changes), `/terminal` (Integrated Terminal Drawer), `/mcp` (MCP Server Manager), `/doctor` (Instant Debug Doctor), `/compact` (Session Context Compaction), `/tools` (List Agent Capabilities), `/model` (Model Parameters), `/settings` (Global CLI Settings), `/setup` (CLI Environment & Auth Setup), `/rewind` (Turn Rewind), and `/clear` (Clear Messages).
  - Full keyboard navigation with `↑`/`↓` arrow keys, `Enter`/`Tab` execution, and `Esc` dismissal, with instant GUI action dispatch and ACP command expansion.

### Fixed & Optimized
- **Zero-Process-Spawn CLI Diagnostics & Process Optimization**:
  - Eliminated process flooding (`cmd.exe`, `where.exe`, `powershell.exe`) previously spawned every time the CLI Setup or Settings modals were opened.
  - Implemented thread-safe in-memory cache `CLI_PATH_CACHE` with `invalidate_cli_path_cache()` in `process_manager.rs`, checking well-known directories and in-memory `PATH` without spawning external shell processes.
  - Replaced PowerShell child process execution with native Win32 Registry reading (`HKCU\Environment\Path`) using `windows-sys` (`RegOpenKeyExW` / `RegQueryValueExW`) for instantaneous path validation.
  - Replaced `cmd.exe /c where.exe gcloud` with direct disk inspection of Google Cloud configuration files.
  - Applied Windows `CREATE_NO_WINDOW` (flag `0x08000000`) across all child process executions to prevent console window flashing.
  - Cached environment checks in `CliSetupModal.svelte` to prevent redundant invocations when engine state has not changed.
- **Dual-Engine MCP Server Routing & Diagnostics**:
  - Documented and verified configuration isolation between Gemini CLI (`%USERPROFILE%/.gemini/settings.json`) and Antigravity CLI (`%USERPROFILE%/.gemini/config/mcp_config.json`).
  - Verified Playwright MCP browser automation and tool schema generation across both engines.

---

## [0.7.1] - 2026-11-16

### Fixed
- **Engine-Aware Dynamic Model Discovery Branding**:
  - Enhanced `discover_gemini_models` Tauri IPC command to return `engine` and `cli_version` metadata alongside discovered models.
  - Resolved issue in `WorkspaceModal` where discovering models under Antigravity CLI (`agy`) displayed hardcoded Gemini CLI version notifications (`via Gemini CLI (v0.67+)`).
  - Discovery notification banner, button title/label (`Discover Live Models (agy)` vs `Discover Live Models (v0.67+)`), and dropdown optgroup headers now dynamically adapt to the active CLI engine.
  - Automatically resets discovered live models state when switching between `gemini` and `agy` engines.

---

## [0.7.0] - 2026-11-12

### Added
- **Dual-Engine CLI Runtime Architecture**:
  - Full support for switching between official Gemini CLI (`gemini`) and Antigravity CLI (`agy`) at application level with persistent SQLite storage.
  - Cross-engine model sanitization fallback (`sanitize_model_for_engine`) preventing incompatible model crashes.
  - Windows Job Objects supervision with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` applied across both engines.
  - Configuration isolation between `~/.gemini/settings.json` and `~/.gemini/antigravity-cli/settings.json`.
  - Seamless 1-click workspace skill synchronization from `.gemini/skills/` to `.agents/skills/`.

---

## [0.6.0] - 2026-11-07

### Added
- **Dynamic Model Discovery (Gemini CLI v0.67+ Alignment)**:
  - Implemented `discover_gemini_models` Rust Tauri command invoking `gemini models --output-format json` (with `--list-models` and plaintext fallback for pre-v0.67 installations).
  - Queries active environment credentials and extracts model display names, descriptions, and input/output token limits.
  - Added interactive "Discover Live Models (v0.67+)" button with refresh animation in `WorkspaceModal` to dynamically populate available models.
- **Model Context Protocol (MCP) Server Transparency in Tool Permissions**:
  - Enhanced ACP client JSON-RPC parser to extract source MCP server metadata (`/params/toolCall/server`, `/params/server`).
  - Added dedicated `🔌 MCP: <server>` badge to `ToolPermissionCard` allowing users to distinguish MCP-driven system calls from built-in CLI operations before approving permissions.
- **Rate-Limit 429 Awareness & Countdown Notices**:
  - Added real-time regex parsing on ACP stream stderr to detect HTTP 429 rate limit responses and `cooling down for (\d+)s` intervals.
  - Surfaced live in-stream countdown notices warning users of temporary rate limits instead of displaying silent timeouts or generic failures.
- **Automated Verification**:
  - Expanded Cargo unit test suite to 90 passing tests covering JSON array, JSON object, and plaintext fallback parsing for dynamic model discovery.

### Changed
- **Gemini Model Routing & Lifecycle Alignment**:
  - Deprecated legacy Gemini 1.5 series across model selectors, default options, and documentation per Google AI Studio deprecation schedule.
  - Aligned model presets with Gemini 3.5 / 3.8 and active Gemini 2.5 series (`gemini-3.8-flash`, `gemini-3.5-flash`, `gemini-3.5-flash-lite`, `gemini-2.5-pro`, `gemini-2.5-flash`).
  - Updated deprecated model error handling to surface actionable upgrade instructions.

---

## [0.5.2] - 2026-11-05

### Fixed
- **AI Conventional Commit Generation via Stdin Streaming**:
  - Switched Gemini CLI commit prompt generation from command line arguments (`-p <diff>`) to standard input streaming (`stdin.write_all`), completely eliminating the Windows 8,191-character command line buffer overflow limit on large Git diffs.
  - Added direct Node.js execution of `gemini.js` when running on Windows with npm batch wrapper scripts (`gemini.cmd`), preventing `cmd.exe` escape errors and quote mangling.
- **AI Refusal & Excuse Filtering**:
  - Added `is_valid_commit_message` validation in the Rust backend to intercept and reject LLM refusal messages (e.g., *"no git diff was included in your message, and direct shell execution is not enabled"* or apologetic excuses).
  - Automatically falls back to deterministic heuristic commit message synthesis when LLM generation is unavailable or rejected.
  - Added frontend detection in `GitChangesWindow` to block model refusal phrases and surface an actionable error banner prompting the user to stage or save changes.
- **Synthetic Git Diffs for Untracked Files**:
  - Automatically reads and synthesizes Git diff hunks for newly created untracked files (`--- /dev/null +++ b/<path>`), allowing Gemini CLI to generate accurate commit messages even when changes consist purely of untracked files.

---

## [0.5.1] - 2026-11-03

### Fixed
- **Universal Git Undo & Revert Compatibility**:
  - Resolved `pathspec did not match any file(s) known to git` error when discarding newly added (`[A]`) files by unstaging from Git index and purging safely from disk.
  - Replaced `git restore` with universal `git reset HEAD` and `git checkout HEAD` to ensure full compatibility with older Git CLI versions (< 2.23).
  - Hardened `git_undo_all` using universal `git reset --hard HEAD` and `git clean -fd` to cleanly discard all modifications, deletions, and untracked files.
- **CRLF vs. LF Line Ending Normalization**:
  - Fixed false-positive whole-file deletions in visual diff where all lines appeared deleted and re-added due to Windows carriage return (`\r\n`) mismatches against Git LF baselines.
- **Whitespace & Indentation Suppression**:
  - Integrated `-w` (`--ignore-all-space`) and `--ignore-cr-at-eol` into Git diff execution so that whitespace, indentation, and formatting changes are cleanly ignored, surfacing only genuine code modifications.
  - Added user-friendly notice card in `SessionChangesModal` when file differences are purely formatting or line endings.

---

## [0.5.0] - 2026-11-02

### Added
- **Remote Git Synchronization (Pull, Push & Commit-and-Push)**:
  - Implemented `git_pull` in Rust backend with `GIT_TERMINAL_PROMPT=0` to prevent hanging on missing credentials and gracefully handle merge conflicts and auth failures.
  - Implemented `git_push` with automatic upstream branch configuration fallback (`git push -u origin <branch>`).
  - Added dedicated `[↓ Pull]` and `[↑ Push]` top bar buttons with live unpulled (`↓behind`) and unpushed (`↑ahead`) commit badges and animated status states.
  - Added 1-click `[Commit & Push]` composite action in the commit row for atomic check-in and remote synchronization in a single developer turn.
- **Context-Aware AI Conventional Commit Generation via Gemini CLI**:
  - Enhanced `git_generate_commit_message` to dispatch to the local Gemini CLI (`gemini-3.8-flash`) using active chat turns, draft prompts, and issue/story references (`PROJ-104`, `#42`).
  - Integrated resilient local heuristic fallback (`synthesize_heuristic_commit_message`) when Gemini CLI is unavailable or offline.
- **Defensive Toolbar Layout for Long Branch Names**:
  - Implemented `shrink-0` flexbox styling on action buttons (`Pull`, `Push`, `Refresh`, `More options`) ensuring they never compress or get displaced.
  - Added bounded width and ellipsis truncation (`min-w-0 max-w-[125px] sm:max-w-[150px] truncate`) on active branch tags with full native hover tooltip inspection.

---

## [0.4.1] - 2026-11-01

### Added
- **Upstream Ahead / Behind Git Sync Indicators**:
  - Implemented `get_git_ahead_behind` in Rust backend tracking unpushed (`↑`) and unpulled (`↓`) commits against upstream tracking branches (`HEAD...@{upstream}`).
  - Added colored glyph counters directly on the active branch pill in the Git Changes top bar.
- **Interactive Working Tree Undo in Diff Modal**:
  - Enhanced `SessionChangesModal` with customizable modal title, description, and action button labels.
  - Wired direct "Undo Changes" action (`git_undo_change`) from the Git diff comparison modal with confirmation dialogs.
  - Automatically hidden whole-session "Revert All" button when viewing individual Git diff comparisons.
- **Visible Error Feedback for Git Staging & Discard Operations**:
  - Added immediate UI error feedback banners alerting users if Git commands fail due to index locks or permission restrictions.

### Changed
- **Multi-Line Commit Message Ergonomics**:
  - Updated commit textarea keydown handler in `GitChangesWindow` to require `Ctrl+Enter` / `Cmd+Enter` for commit submission, enabling natural `Enter` keypresses for multi-line commit descriptions and bulleted summaries.

---

## [0.4.0] - 2026-10-31

### Added
- **Visual Studio Git Changes Tool Window**:
  - Full-featured check-in tool window accessible via tab switching on the right dock or keyboard shortcut `Ctrl+Shift+G`.
  - Staged Changes and Changes (unstaged) partitioned sections with collapsible accordions and item counters.
  - 1-click `[+]` Stage All / `[-]` Unstage All and individual Stage/Unstage quick action buttons.
  - Color-coded change type glyph badges matching Visual Studio 2022:
    - `[A]` Added (emerald)
    - `[M]` Modified (sky)
    - `[D]` Deleted (rose with strikethrough font styling)
    - `[U]` Untracked (olive/emerald)
    - `[R]` Renamed (amber)
    - `[!]` Merge Conflict (red)
  - Hover tooltips clarifying status definitions and file extension icons matching Solution Explorer.
  - Visual Studio commit priority logic: commits only staged files if staged items exist (`git commit -m`), or all tracked working tree changes if none are staged (`git commit -a -m`). Dynamic commit button labels (`Commit Staged (N)` vs `Commit All (N)`).
  - 1-click `[✨ AI Generate]` Conventional Commit message generator analyzing active diffs.
  - Line-by-line unified diff comparisons against `HEAD` (for staged files) or unmodified baselines (for unstaged files).
  - Right-click context menu with status header, system default app opener, Windows Notepad launcher, File Explorer reveal, and path copy actions.
  - Reactive auto-refresh synchronization on turn completion, mutating tool updates, and window focus events.
- **Automated Verification Suite**:
  - Added unit tests for Git porcelain status parsing, staged/unstaged partitioning, and whitespace handling.
  - Expanded test coverage to 76 automated Cargo unit tests.

### Fixed
- **Session File Changes Revert Resurrection**:
  - Implemented `reverted_files: HashSet<String>` in `SnapshotManifest` to prevent message history re-scans from resurrecting reverted files as phantom "deleted" items with 0 lines or "created" items.
  - Reverting newly created files deletes them from disk and cleanly eliminates them from the changes window.
  - Reverting pre-existing modified files restores baseline snapshot content without re-tracking as newly created.
  - "Revert All" cleanly drops the changes counter to 0, hides the header badge, and closes/resets the changes modal.
- **Per-Conversation Snapshot Isolation**:
  - Strictly isolated snapshots and manifests into `%LOCALAPPDATA%\GeminiDesktop\snapshots\<session_id>\manifest.json` per conversation.
- **Subsequent Turn Re-edits**:
  - Automatically un-reverts and establishes a fresh tracking baseline when the agent modifies a previously reverted file in a subsequent turn.

---

## [0.3.0] - 2026-10-30

### Added
- **Global Gemini CLI Settings GUI**: Full visual configuration for model defaults, telemetry, output limits, and system prompt templates.
- **Session Context Compaction**: Continuation and recovery standard for long-running conversation turns approaching 1M token ceilings.
- **Git-Aware Change Tracking**: Zero-overhead change tracking integrating with Git HEAD baselines.

---

## [0.2.0] - 2026-10-15

### Added
- **Interactive Plan Mode Workbench**: Structured task extraction, checklist tracking, and step-by-step progress sync.
- **Windows Job Objects Process Supervision**: Kernel-level child process termination (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) to eliminate zombie background processes.
- **Native Notifications & Toast Alerts**: AppUserModelID-based Windows toast notifications for long-running background completions.
- **Local-First SQLite Persistence with FTS5**: Millisecond full-text search across conversations, prompt templates, and workspace profiles.
