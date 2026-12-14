---
name: akbo
description: Centralized Codebase Knowledge Graph (CKG), No-MCP CLI fallback (--central, search, impact, pool-sync), out-of-band memory consolidation (dreaming), and architectural invariant management.
---

# AKBO Knowledge Oracle & Central Memory Pool

Use this skill when inspecting architectural invariants, querying the Codebase Knowledge Graph (CKG), recording observations, running guardrails, or executing **No-MCP CLI Fallback** commands (`akbo-cli@3.7.0`).

## Transport Selection (MCP vs. CLI Fallback)
- **When `akbo_*` MCP tools are present:** Use the MCP tools directly (`akbo_context` uses the warm in-memory MCP graph cache watching `.akb/standards.*`, `.akb/custom-extractors.*`, and `.akb/ignore`). When running from plugin fallback mode without `WORKSPACE_DIR`, always pass `dir` explicitly.
- **When MCP tools are absent** (e.g., blocked by corporate/BAIC admin policy): Execute the equivalent commands via the plugin wrapper:
  ```powershell
  node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" <command> ...
  ```
  (Or `akbo <command> ... --central` if `akbo-cli@3.7.0` is installed globally on `PATH`; standalone `akbo-mcp --central` also resolves the central pool.)
  `cli.cjs` resolves `~/.gemini/config/akbo_pool.json`, mirrors repo-local `knowledge/` into the central pool, rejects scanning the plugin folder itself, and preserves zero `.akb/` workspace pollution.

## 1:1 MCP-to-CLI Command Mapping (`akbo-cli@3.7.0`)

| MCP Tool | CLI Equivalent (`node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" ...`) |
| :--- | :--- |
| `akbo_context` | `context <target> <dir> --brief --raw` (add `--scope symbol --depth 1` or `-j`) |
| `akbo_search` | `search <query> <dir> [--type all\|project\|endpoint\|handler\|schema\|message\|invariant] [--domain <d>] [--limit 20] -j` |
| `akbo_impact` | `impact <target> <dir> [--depth 3] [--scope all\|architectural\|symbol] -j` |
| `akbo_list_invariants` | `invariants <dir> [-f <file>] [-d <domain>] [-q <query>] [-s all\|local\|pool] --brief --raw` (or `--compact -j`) |
| `akbo_harvest` | `harvest <dir> --summary --no-write-skeleton -j` |
| `akbo_guard` | `guard <file> <dir> -c "<code_or_diff>" -j` (or `--file-content <path>`) |
| `akbo_record_observation` | `observe <dir> -t "<topic>" -f "<finding>" [--fix "<fix>"] [--files "<csv>"] [--agent "<id>"] -j` |
| `akbo_upsert_unit` / `akbo_upsert_units` | `upsert <dir> --from-file <temp.json> -j` |
| `akbo_get_unit` | `get-unit <id> <dir> -j` |
| `akbo_delete_unit` | `delete-unit <id> <dir> -j` |
| `akbo_validate` | `validate <dir> -j` |
| `akbo_filter` | `filter <nodes\|edges\|invariants> <dir> -p "<expr>" [--fields id,label,file] -j` |
| `akbo_scratchpad` | `scratchpad <dir> [--agent <id>] [--set "<text>" \| --append "<text>"] -j` |
| `akbo_dream` | `dream <dir> [--stage-only \| --list-staged \| --approve <id\|all> \| --reject <id> \| --auto-approve] -j` |
| *(Pool sync & sandbox check)* | `pool-sync <dir> -j` |
| *(Staged git CI gate)* | `check <dir> --staged -j` |
| *(Bootstrap pool hooks)* | `init-hooks <dir> [--pool <path>]` |

## Windows PowerShell, Security & Catalog Notes (`v3.7.0`)
- **Upserts without quoting bugs:** Write the JSON unit or array to a temporary file inside your scratch/artifact directory (e.g., `<appDataDir>/brain/<conversation-id>/scratch/unit.json`) and pass `--from-file <path> -j` (BOM stripping is automatic).
- **Safe IDs, rollback & federated catalogs:** Unit `id`, `domain`, and staged `proposalId` must be plain segment names without `/`, `\`, or `..`. Batch `upsert` rolls back atomically on partial write failure; `get-unit` / `delete-unit` resolve federated `domains[].catalog` sub-catalogs recursively; and unit deletions invalidate CKG caches immediately.
- **Hardened `filter` sandbox & AST indexing:** `filter` predicates run inside an isolated `Object.create(null)` V8 VM context with a 500ms loop timeout. TypeScript CKG indexing captures exported arrow/function expressions (`export const fn = () => ...`) with module-scoped call resolution alongside single-parse `web-tree-sitter` WASM AST.
- **Windows Sandbox boundary:** Antigravity's terminal sandbox may block writes outside the workspace (`C:\Users\<you>\.akb\central-pool`). If `pool-sync -j` reports `"writable": false` or `stderr` prints `EPERM`/`EACCES`, either request unsandboxed execution for `cli.cjs` or set `centralPoolDir` in `~/.gemini/config/akbo_pool.json` (or `Plugins -> AKBO -> Configure Pool`) to an IT-whitelisted writable path.

## Common Workflows

### 1. Pre-Edit Grounding & Blast-Radius
```powershell
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" context <symbol_or_file> . --brief --raw
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" context <symbol_or_file> . --scope symbol --depth 1 --brief --raw
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" search <query> . -j
node "$env:USERPROFILE\.gemini\config\plugins\akbo\cli.cjs" impact <target> . --scope symbol --depth 2 -j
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
