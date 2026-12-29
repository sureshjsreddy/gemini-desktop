#!/usr/bin/env node
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');

function emitEmpty() {
  process.stdout.write('{}');
}

function isSameDir(a, b) {
  const ra = path.resolve(a);
  const rb = path.resolve(b);
  return process.platform === 'win32' ? ra.toLowerCase() === rb.toLowerCase() : ra === rb;
}

function extractOriginRepoName(gitConfigText) {
  const remoteMatch = gitConfigText.match(/\[remote\s+"origin"\]([\s\S]*?)(?:\r?\n\[|$)/i);
  if (!remoteMatch) return null;
  const urlMatch = remoteMatch[1].match(/^\s*url\s*=\s*(.+)$/im);
  if (!urlMatch) return null;
  const url = urlMatch[1].trim();
  const nameMatch = url.match(/[:\/]([^\/:]+?)(\.git)?$/);
  return nameMatch && nameMatch[1] ? nameMatch[1] : null;
}

function resolveProjectNameFast(targetDir) {
  const absTarget = path.resolve(targetDir);
  let cur = absTarget;
  while (true) {
    const dotGit = path.join(cur, '.git');
    try {
      const st = fs.statSync(dotGit);
      if (st.isDirectory()) {
        const cfgPath = path.join(dotGit, 'config');
        if (fs.existsSync(cfgPath)) {
          const name = extractOriginRepoName(fs.readFileSync(cfgPath, 'utf-8'));
          if (name) return name;
        }
        const topBase = path.basename(cur);
        return topBase && topBase !== '.' && topBase !== '..' ? topBase : 'root';
      }
      if (st.isFile()) {
        // Git worktree or submodule: fall back to git CLI
        break;
      }
    } catch {}
    const parent = path.dirname(cur);
    if (parent === cur) {
      const base = path.basename(absTarget);
      return base && base !== '.' && base !== '..' ? base : 'root';
    }
    cur = parent;
  }

  let projectName = path.basename(absTarget);
  if (fs.existsSync(absTarget)) {
    try {
      const gitRemote = execFileSync('git', ['config', '--get', 'remote.origin.url'], {
        cwd: absTarget,
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 2000
      }).toString().trim();
      if (gitRemote) {
        const match = gitRemote.match(/[:\/]([^\/:]+?)(\.git)?$/);
        if (match && match[1]) return match[1];
      }
    } catch {}
    try {
      const topLevel = execFileSync('git', ['rev-parse', '--show-toplevel'], {
        cwd: absTarget,
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 2000
      }).toString().trim();
      if (topLevel) {
        const topBase = path.basename(path.resolve(topLevel));
        if (topBase) projectName = topBase;
      }
    } catch {}
  }
  return projectName && projectName !== '.' && projectName !== '..' ? projectName : 'root';
}

function countKnowledgeUnitFiles(dir, seenRel, baseDir = dir) {
  if (!fs.existsSync(dir)) return;
  try {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        countKnowledgeUnitFiles(full, seenRel, baseDir);
      } else if (
        entry.isFile() &&
        (entry.name.endsWith('.yaml') || entry.name.endsWith('.yml')) &&
        entry.name.toLowerCase() !== 'index.yaml'
      ) {
        seenRel.add(path.relative(baseDir, full).replace(/\\/g, '/').toLowerCase());
      }
    }
  } catch {}
}

function quickMirrorLocalKnowledge(targetDir, targetPoolDir) {
  try {
    const localKDir = path.join(targetDir, 'knowledge');
    if (!fs.existsSync(localKDir) || isSameDir(targetDir, targetPoolDir)) return;
    const poolKDir = path.join(targetPoolDir, 'knowledge');
    let hasPoolOnlyUnits = false;
    if (fs.existsSync(poolKDir)) {
      const scanPool = (dir, relBase = '') => {
        for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
          const rel = relBase ? path.join(relBase, entry.name) : entry.name;
          const full = path.join(dir, entry.name);
          if (entry.isDirectory()) scanPool(full, rel);
          else if (
            entry.isFile() &&
            (entry.name.endsWith('.yaml') || entry.name.endsWith('.yml')) &&
            entry.name.toLowerCase() !== 'index.yaml' &&
            !fs.existsSync(path.join(localKDir, rel))
          ) {
            hasPoolOnlyUnits = true;
          }
        }
      };
      scanPool(poolKDir);
    }
    const mirror = (srcDir, destDir, relBase = '') => {
      fs.mkdirSync(destDir, { recursive: true });
      for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
        const rel = relBase ? path.join(relBase, entry.name) : entry.name;
        const srcPath = path.join(srcDir, entry.name);
        const destPath = path.join(destDir, entry.name);
        if (entry.isDirectory()) {
          mirror(srcPath, destPath, rel);
          continue;
        }
        if (!entry.isFile() || (!entry.name.endsWith('.yaml') && !entry.name.endsWith('.yml'))) continue;
        if (rel.toLowerCase() === 'index.yaml' && fs.existsSync(destPath) && hasPoolOnlyUnits) continue;
        let shouldCopy = !fs.existsSync(destPath);
        if (!shouldCopy) {
          try {
            if (fs.statSync(srcPath).mtimeMs > fs.statSync(destPath).mtimeMs + 1) shouldCopy = true;
          } catch {
            shouldCopy = true;
          }
        }
        if (shouldCopy) fs.copyFileSync(srcPath, destPath);
      }
    };
    mirror(localKDir, poolKDir);
  } catch {}
}

function main() {
  let rawInput = '';
  try {
    rawInput = fs.readFileSync(0, 'utf-8');
  } catch {
    emitEmpty();
    return;
  }

  if (!rawInput.trim()) {
    emitEmpty();
    return;
  }

  let payload = {};
  try {
    payload = JSON.parse(rawInput);
  } catch {
    emitEmpty();
    return;
  }

  const rawWorkspace = (payload.workspacePaths && payload.workspacePaths[0]) || payload.cwd;
  const resolvedPluginDir = path.resolve(process.env.PLUGIN_ROOT || path.join(__dirname, '..'));
  if (!rawWorkspace || isSameDir(rawWorkspace, resolvedPluginDir) || !fs.existsSync(rawWorkspace)) {
    emitEmpty();
    return;
  }

  const workspacePath = path.resolve(rawWorkspace);
  const cliWrapper = path.join(resolvedPluginDir, 'cli.cjs');

  // Resolve local/global akbo-cli synchronously without ever calling npx during SessionStart
  let localCliEntry = null;
  try {
    const pkgPath = path.join(workspacePath, 'package.json');
    const wsCli = path.join(workspacePath, 'dist', 'cli.js');
    if (fs.existsSync(pkgPath) && fs.existsSync(wsCli)) {
      const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf-8'));
      if (pkg && pkg.name === 'akbo-cli') localCliEntry = wsCli;
    }
  } catch {}

  if (!localCliEntry) {
    const pluginCli = path.join(resolvedPluginDir, 'node_modules', 'akbo-cli', 'dist', 'cli.js');
    if (fs.existsSync(pluginCli)) localCliEntry = pluginCli;
  }

  let globalBin = null;
  if (!localCliEntry) {
    try {
      const checkCmd = process.platform === 'win32' ? 'where.exe' : 'which';
      const out = execFileSync(checkCmd, ['akbo'], { stdio: ['ignore', 'pipe', 'ignore'], timeout: 2000 }).toString().trim();
      if (out) globalBin = out.split(/\r?\n/)[0].trim();
    } catch {}
  }

  const existingDisallowed = process.env.AKBO_DISALLOW_DIRS
    ? process.env.AKBO_DISALLOW_DIRS.split(',').map(s => s.trim()).filter(Boolean)
    : [];
  if (!existingDisallowed.some(d => isSameDir(d, resolvedPluginDir))) {
    existingDisallowed.push(resolvedPluginDir);
  }
  const env = { ...process.env, AKBO_DISALLOW_DIRS: existingDisallowed.join(',') };
  let syncSummary = null;

  if (localCliEntry) {
    try {
      const out = execFileSync(process.execPath, [localCliEntry, 'pool-sync', workspacePath, '-j'], {
        cwd: workspacePath,
        stdio: ['ignore', 'pipe', 'ignore'],
        timeout: 5000,
        env
      }).toString().trim();
      syncSummary = JSON.parse(out);
    } catch {}
  } else if (globalBin) {
    try {
      const siblingCli = path.join(path.dirname(globalBin), 'node_modules', 'akbo-cli', 'dist', 'cli.js');
      const out = fs.existsSync(siblingCli)
        ? execFileSync(process.execPath, [siblingCli, 'pool-sync', workspacePath, '-j'], {
            cwd: workspacePath,
            stdio: ['ignore', 'pipe', 'ignore'],
            timeout: 5000,
            env
          }).toString().trim()
        : execFileSync(
            process.platform === 'win32' ? 'akbo' : globalBin,
            process.platform === 'win32'
              ? ['pool-sync', `"${workspacePath.replace(/"/g, '\\"')}"`, '-j']
              : ['pool-sync', workspacePath, '-j'],
            {
              cwd: workspacePath,
              stdio: ['ignore', 'pipe', 'ignore'],
              timeout: 5000,
              shell: process.platform === 'win32',
              env
            }
          ).toString().trim();
      syncSummary = JSON.parse(out);
    } catch {}
  } else {
    // Fast pure-Node fallback mirror without spawning npx or git.exe
    const userHome = process.env.USERPROFILE || process.env.HOME || '';
    const cfgPath = path.join(userHome, '.gemini', 'config', 'akbo_pool.json');
    let centralRoot = process.env.AKBO_CENTRAL_POOL_DIR || '';
    if (!centralRoot && fs.existsSync(cfgPath)) {
      try {
        const cfg = JSON.parse(fs.readFileSync(cfgPath, 'utf-8').replace(/^\uFEFF/, ''));
        if (cfg.centralPoolDir && cfg.centralPoolDir.trim()) centralRoot = cfg.centralPoolDir.trim();
      } catch {}
    }
    if (!centralRoot) centralRoot = path.join(userHome, '.akb', 'central-pool');
    const targetPool = path.join(path.resolve(centralRoot), 'projects', resolveProjectNameFast(workspacePath));
    quickMirrorLocalKnowledge(workspacePath, targetPool);

    const seenUnits = new Set();
    countKnowledgeUnitFiles(path.join(workspacePath, 'knowledge'), seenUnits);
    countKnowledgeUnitFiles(path.join(targetPool, 'knowledge'), seenUnits);
    const cacheDir = path.join(targetPool, '.akb', 'caches');
    let hasSqlite = false;
    try {
      if (fs.existsSync(cacheDir)) {
        hasSqlite = fs.readdirSync(cacheDir).some(f => f.endsWith('.sqlite'));
      }
    } catch {}
    syncSummary = {
      poolDir: targetPool,
      writable: true,
      indexed: hasSqlite,
      indexedFiles: 0,
      invariantsCount: seenUnits.size,
      offlineBinaryMissing: true
    };
  }

  const parts = [];
  if (syncSummary && syncSummary.poolDir) parts.push(`pool: ${syncSummary.poolDir}`);
  if (syncSummary) parts.push(`writable: ${syncSummary.writable !== false}${syncSummary.writable === false && syncSummary.writeError ? ` [${syncSummary.writeError}]` : ''}`);
  if (syncSummary && typeof syncSummary.indexed === 'boolean') {
    parts.push(syncSummary.indexed ? `indexed: true${syncSummary.indexedFiles ? ` (${syncSummary.indexedFiles} files)` : ''}` : 'indexed: false');
  }
  if (syncSummary && typeof syncSummary.invariantsCount === 'number') {
    parts.push(`invariants: ${syncSummary.invariantsCount}`);
  }
  const poolNote = parts.length > 0 ? ` (${parts.join(', ')})` : '';
  const indexHint =
    syncSummary && syncSummary.indexed === false
      ? ' CKG index not built yet: run "harvest" (or pass --path <subfolder>) before calling search/context/impact.'
      : syncSummary && syncSummary.indexed === true
        ? ' Tip: pass --no-refresh on read-only CLI lookups.'
        : '';
  const offlineHint = syncSummary && syncSummary.offlineBinaryMissing
    ? ' Note: install akbo-cli@4.0.0 locally in Plugins -> AKBO for offline speed.'
    : '';

  const message =
    `AKBO CLI fallback: node "${cliWrapper}" <cmd> "${workspacePath}"${poolNote}. ` +
    `Use akbo_* MCP tools if present; otherwise activate skill "akbo" (skills/akbo/SKILL.md).${indexHint}${offlineHint}`;

  process.stdout.write(JSON.stringify({
    injectSteps: [
      {
        systemMessage: {
          systemMessage: message
        }
      }
    ]
  }));
}

try {
  main();
} catch {
  emitEmpty();
}
