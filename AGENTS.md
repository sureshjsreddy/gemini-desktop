<!-- akbo:start -->
# Gemini Desktop — Agent Guide

Do **not** preload `knowledge/index.yaml` or bulk-read unrelated KB units upfront. Query only what applies to the files you touch.

## On-Demand Context & Rule Lookups (`akbo-cli`)
- **Scoped rules for any file:** `akbo invariants -f <rel-path> --brief --raw`
- **Symbol / `.svelte` / RPC search:** `akbo search <query> --central -j`
- **Symbol slice / blast radius:** `akbo context <symbol> --central --scope symbol --depth 1 --brief --raw` | `akbo impact <target> --central --scope architectural -j`
- **Cross-cutting lookup:** Inspect [`knowledge/index.yaml`](knowledge/index.yaml) (29 units) and read only the 1–2 relevant files.
- **Note:** Requires `akbo-cli@3.7.0+` and `--central` on `search`/`context`/`impact` so caches stay in `~/.akb/central-pool` (never commit `.akb/`). `akbo` indexes Rust, `.ts`/`.js` (including exported arrow/function expressions), `.svelte` `<script>` components/imports, and Tauri `invoke()` RPC calls; use normal search/read for `.svelte` HTML template markup.

## Core Invariants
- **Stack:** Tauri v2 (Rust 2024) + SvelteKit 3 (Svelte 5 runes, `adapter-static` v4) + local SQLite FTS5 (`gemini_desktop.db`).
- **Dual-Engine & Safety:** Global `active_cli_engine` (`gemini` vs `agy`) with isolated configs (`~/.gemini/settings.json` vs `~/.gemini/antigravity-cli/settings.json`). Spawned CLI/child processes require Win32 Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`), ACP tool permission gating, and EDR-safe CWDs (never `%TEMP%` or `C:\Program Files`).
- **Verification Gate:** Pass `npm test`, `npm run check` (0 errors, 0 warnings), `cargo test --lib`, and `akbo validate . -j` (if `knowledge/` changed). For native desktop builds/releases, always run `npm run tauri build` (never stop at `npm run build`).
<!-- akbo:end -->
