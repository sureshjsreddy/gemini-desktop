---
trigger: always_on
description: AKBO Central Knowledge Pool pointer (load skill "akbo" for full usage).
---

# AKBO Knowledge Pool
- Use `akbo_*` MCP tools when present; otherwise run `node "<pluginDir>/cli.cjs" <cmd> "<dir>"` (activate skill `akbo` for command reference and unit schemas).
- Check the SessionStart `indexed` and `invariants` fields before calling `search`/`context`/`impact`; if `indexed: false`, do not trigger auto-scans on huge repos—run `harvest` (or pass `--path <subfolder>`).
- Use `--no-refresh` (`--stale-ok`) on read-only CLI lookups (`search`, `context`, `impact`) for instant cached queries.
- Record non-obvious conventions or traps with `akbo_record_observation` / `observe`; keep all state in the central pool (never create `.akb/` inside the workspace).
