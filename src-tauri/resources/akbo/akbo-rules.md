---
trigger: always_on
description: AKBO Central Knowledge Pool rules for codebase graph lookups, invariants, and out-of-band dreaming.
---

# 🧠 AKBO Centralized Knowledge & Memory Rules

## 0. Transport Mode (MCP vs. No-MCP CLI Fallback)
- Use `akbo_*` MCP tools whenever they are present in your active toolset.
- If `akbo_*` MCP tools are absent (for example, blocked by corporate/BAIC license policy), activate/read the `akbo` skill (`skills/akbo/SKILL.md`) and execute the equivalent `akbo` CLI commands via `node "<pluginDir>/cli.cjs"` (or `akbo ... --central`).

## 1. Pre-Execution Grounding
- Before proposing code modifications, investigating unfamiliar project architectures, or querying dependencies, pass the active project workspace root as `dir` when calling `akbo_context`, `akbo_search`, or `akbo_list_invariants` to retrieve the project's Codebase Knowledge Graph (CKG) and approved architectural constraints with 0 token waste (`akbo_context` returns compact file-level context from the warm MCP graph cache by default; pass `brief: true` for minimal target-scoped rules, or `scope: "symbol"` / `hops: 1` when symbol call/import edges are needed).
- Never perform speculative raw file grepping if high-level architectural standards exist in the central knowledge pool.

## 2. Project Analysis & Baseline Knowledge Onboarding
- `akbo_harvest` only scans deterministic code topology into `.akb/caches/` (0 LLM tokens); it does **not** create Knowledge Units (`knowledge/*.yaml`, `index.yaml`).
- When a repository already has a tracked repo-local `knowledge/` folder, `mcp.cjs` and `on-stop.cjs` mirror it non-destructively into `~/.akb/central-pool/projects/<project>/knowledge/`, and `akbo_list_invariants` reports the resolved source (`local`, `pool`, or `local+pool`). Never delete or overwrite the repository's own `knowledge/` files.
- When analyzing, documenting, or onboarding a project—especially when `akbo_list_invariants` returns empty (`[]`), no `knowledge/index.yaml` exists yet, or units only exist locally (`source: "local"`) without a central pool entry—run `akbo_harvest` with `dir`, inspect key manifests/modules, and persist baseline Knowledge Units into the central pool via `akbo_upsert_units` (passing `dir`, optional `pool`, and plain `id`/`domain` names without `/`, `\`, or `..`):
  - Standard units (`architecture_standard`, `development_standard`, `product_rule`): require `id` (e.g. `ARCH-SYS-001`), `type`, `title`, `domain` (`architecture` | `development` | `product`), `status` (`"approved"`), `applies_to` (`string[]`), `rule`, `do` (`string[]`, min 1), `dont` (`string[]`, min 1), `reason`.
  - Decision units (`architecture_decision`): require `id` (e.g. `ADR-001`), `type` (`"architecture_decision"`), `title`, `domain` (`"decisions"`), `status` (`"approved"`), `decision`, `context`, `applies_to` (`string[]`).

## 3. Out-of-Band Observation Recording
- Whenever you encounter an undocumented convention, resolve a tricky bug, or identify a runtime trap, immediately call `akbo_record_observation` using its exact schema parameters:
  - `topic`: Target subsystem, endpoint, file, or library (required)
  - `finding`: Concrete technical insight, trap, or bug workaround (required)
  - `reproducible_fix`: Actionable do/dont solution or pattern to adhere to (optional)
  - `associated_files`: Relevant relative file paths involved (optional)
- Do not write extensive runbooks into conversation replies; the Stop hook runs `akbo dream` in the central pool (`--stage-only` writes proposals to `.akb/staged/` unless `stageOnly: false` is enabled or approved via `akbo_dream`).

## 4. Runtime Guardrails
- Before making significant modifications to core files or schemas, call `akbo_guard` to verify that proposed changes do not violate active `dont:` directives or deprecated standards.

## 5. Central Pool Isolation (Zero Workspace Pollution)
- All session observations (`.akb/sessions/`), Codebase Knowledge Graph caches (`.akb/caches/`), and durable knowledge units (`knowledge/`, `ADR-xxx.yaml`, `index.yaml`) reside exclusively in the external Central Knowledge Pool (`~/.akb/central-pool/projects/<project>/`).
- Never create or write `.akb/` folders or ephemeral session caches directly into the active project workspace.
