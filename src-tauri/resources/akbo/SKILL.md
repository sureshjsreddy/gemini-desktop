---
name: akbo
description: Centralized Codebase Knowledge Graph (CKG), No-MCP CLI fallback (--central, search, impact, pool-sync), out-of-band memory consolidation (dreaming), and architectural invariant management.
---

# AKBO Knowledge Oracle & Central Memory Pool

Use this skill when inspecting architectural invariants, querying the Codebase Knowledge Graph (CKG), recording observations, running guardrails, or executing **No-MCP CLI Fallback** commands (`akbo-cli@4.0.0`, requires Node `>=22.13.0`).

## Transport Selection (MCP vs. CLI Fallback)
- **When `akbo_*` MCP tools are present:** Use the MCP tools directly (`akbo_context` uses the warm in-memory MCP graph cache watching `.akb/standards.*`, `.akb/custom-extractors.*`, and `.akb/ignore`). When running from plugin fallback mode without `WORKSPACE_DIR`, always pass `dir` explicitly.
- **When MCP tools are absent** (e.g., blocked by corporate/BAIC admin policy): Execute the equivalent commands via the plugin wrapper:
  ```powershell
  node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" <command> ...
  ```
  (Or `akbo <command> ... --central` if `akbo-cli@4.0.0` is installed globally on `PATH`; standalone `akbo-mcp --central` also resolves the central pool.)
  `cli.cjs` resolves `~/.gemini/config/akbo_pool.json`, mirrors repo-local `knowledge/` into the central pool, rejects scanning the plugin folder itself, and preserves zero `.akb/` workspace pollution.

## 1:1 MCP-to-CLI Command Mapping (`akbo-cli@4.0.0`)

| MCP Tool | CLI Equivalent (`node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" ...`) |
| :--- | :--- |
| `akbo_context` | `context <target> <dir> --brief --raw` (add `--scope symbol --depth 1`, `--no-refresh`, `--path <sub/>`, or `-j`) |
| `akbo_search` | `search <query> <dir> [--type all\|project\|endpoint\|handler\|schema\|message\|invariant] [--domain <d>] [--limit 20] [--no-refresh] [--path <sub/>] -j` |
| `akbo_impact` | `impact <target> <dir> [--depth 3] [--scope all\|architectural\|symbol] [--no-refresh] [--path <sub/>] -j` |
| `akbo_list_invariants` | `invariants <dir> [-f <file>] [-d <domain>] [-q <query>] [-s all\|local\|pool] --brief --raw` (or `--compact -j`) |
| `akbo_harvest` | `harvest <dir> --summary --no-write-skeleton [--path <sub/>] [--no-workers] -j` |
| `akbo_guard` | `guard <file> <dir> -c "<code_or_diff>" -j` (or `--file-content <path>`) |
| `akbo_record_observation` | `observe <dir> -t "<topic>" -f "<finding>" [--fix "<fix>"] [--files "<csv>"] [--agent "<id>"] -j` |
| `akbo_upsert_unit` / `akbo_upsert_units` | `upsert <dir> --from-file <temp.json> -j` |
| `akbo_get_unit` | `get-unit <id> <dir> -j` |
| `akbo_delete_unit` | `delete-unit <id> <dir> -j` |
| `akbo_validate` | `validate <dir> -j` |
| `akbo_filter` | `filter <nodes\|edges\|invariants> <dir> -p "<expr>" [--fields id,label,file] [--no-refresh] -j` |
| `akbo_scratchpad` | `scratchpad <dir> [--agent <id>] [--set "<text>" \| --append "<text>"] -j` |
| `akbo_dream` | `dream <dir> [--stage-only \| --list-staged \| --approve <id\|all> \| --reject <id> \| --auto-approve] -j` |
| *(Pool sync & index status)* | `pool-sync <dir> -j` (reports `indexed`, `indexedFiles`, `hasInvariants`, `invariantsCount`, `writable`) |
| *(Staged git CI gate)* | `check <dir> --staged -j` |
| *(Bootstrap pool hooks)* | `init-hooks <dir> [--pool <path>]` |

## Large Repos, SQLite+FTS5 & Incremental Flags (`v4.0.0`)
- **Embedded SQLite+FTS5 cache:** Stored at `<pool>/.akb/caches/<slug>-<hash8>.sqlite` (built-in `node:sqlite`, WAL mode with automatic `DELETE` fallback, zero native addons).
- **Fail-fast guard:** Unindexed repos with `>2,000` candidate files fail fast with exit code `2` and structured JSON listing `topDirectories`, `solutions`, and `suggestedCommands`. Override with `--max-files <n>` (`0` disables) or run `harvest` explicitly.
- **Read-only instant queries:** Pass `--no-refresh` (alias `--stale-ok`, or `AKBO_NO_REFRESH=1`) to `search`, `context`, `impact`, `graph`, or `filter` to query SQLite read-only with zero git/filesystem walks.
- **Subfolder flag:** Use `--path <subfolder>` to scope indexing/queries to a subdirectory (`--scope` remains reserved for edge scope `architectural|symbol|all`).
- **Git incremental & workers:** Inside git repos, refreshes use `git --no-optional-locks` (`ls-files -z`, `diff --name-status -z`, `status --porcelain=v1 -z -uall`) plus stored dirty snapshots. Cold/large non-TS harvests (`>=200` dirty files) shard across `worker_threads` (`--no-workers` disables).

## Baseline Knowledge Onboarding & Unit Schemas
- `akbo_harvest` only builds deterministic code topology in the central pool (0 LLM tokens); it does **not** create Knowledge Units (`knowledge/*.yaml`).
- Existing repo-local `knowledge/` files are mirrored non-destructively into the central pool; never delete or overwrite them.
- When onboarding a project with no invariants, inspect key manifests/modules and persist baseline Knowledge Units via `akbo_upsert_units` / `upsert --from-file` (plain `id`/`domain` names without `/`, `\`, or `..`):
  - **Standard units** (`architecture_standard`, `development_standard`, `product_rule`): require `id` (e.g. `ARCH-SYS-001`), `type`, `title`, `domain` (`architecture` | `development` | `product`), `status` (`"approved"`), `applies_to` (`string[]`), `rule`, `do` (`string[]`, min 1), `dont` (`string[]`, min 1), `reason`.
  - **Decision units** (`architecture_decision`): require `id` (e.g. `ADR-001`), `type` (`"architecture_decision"`), `title`, `domain` (`"decisions"`), `status` (`"approved"`), `decision`, `context`, `applies_to` (`string[]`).

## Out-of-Band Observation Recording
- `topic`: Target subsystem, endpoint, file, or library (required)
- `finding`: Concrete technical insight, trap, or bug workaround (required)
- `reproducible_fix`: Actionable do/dont solution or pattern (optional)
- `associated_files`: Relevant relative file paths involved (optional)
- `observe` writes `<pool>/.akb/sessions/.pending`, which `on-stop.cjs` checks first to exit in `<5 ms` when no observations are waiting.

## Windows PowerShell, Security & Sandbox Notes
- **Upserts without quoting bugs:** Write the JSON unit or array to a temporary file inside your scratch/artifact directory and pass `--from-file <path> -j` (BOM stripping is automatic).
- **Safe IDs, rollback & federated catalogs:** Unit `id`, `domain`, and staged `proposalId` must be plain segment names without `/`, `\`, or `..`. Batch `upsert` rolls back atomically on partial failure; `get-unit` / `delete-unit` resolve federated `domains[].catalog` sub-catalogs recursively; unit mutations invalidate SQLite `knowledge_signature` immediately without re-parsing source files.
- **Hardened `filter` sandbox:** Predicates run inside an isolated `Object.create(null)` V8 VM context with a 500ms loop timeout.
- **Windows Sandbox boundary:** If `pool-sync -j` reports `"writable": false` or `stderr` prints `EPERM`/`EACCES`, either request unsandboxed execution for `cli.cjs` or set `centralPoolDir` in `~/.gemini/config/akbo_pool.json` to an IT-whitelisted writable path.

## Common Workflows

### 1. Pre-Edit Grounding & Blast-Radius
```powershell
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" context <symbol_or_file> . --brief --raw --no-refresh
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" context <symbol_or_file> . --scope symbol --depth 1 --brief --raw
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" search <query> . --no-refresh -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" impact <target> . --scope symbol --depth 2 --no-refresh -j
```

### 2. Onboarding Harvest & Convention Guardrails
```powershell
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" harvest . --summary --no-write-skeleton -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" invariants . --brief --raw
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" guard <file> . --file-content <proposed_file_or_diff> -j
```

### 3. Memory Consolidation (`/dream`)
```powershell
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" dream . --stage-only -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" dream . --list-staged -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" dream . --approve all -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" dream . --auto-approve -j
```
