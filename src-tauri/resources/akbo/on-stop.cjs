#!/usr/bin/env node
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');

function allowStop() {
  // Antigravity CLI parses hook stdout via protojson; emit an empty JSON object when allowing stop.
  process.stdout.write('{}');
}

function wrapWinShellArg(arg) {
  if (arg === '') return '""';
  if (!/[\s"&|<>^()]/.test(arg)) return arg;
  return `"${String(arg).replace(/"/g, '\\"')}"`;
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
        timeout: 3000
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
        timeout: 3000
      }).toString().trim();
      if (topLevel) {
        const topBase = path.basename(path.resolve(topLevel));
        if (topBase) projectName = topBase;
      }
    } catch {}
  }
  return projectName && projectName !== '.' && projectName !== '..' ? projectName : 'root';
}

function hasPendingObservationsFast(poolSessionsDir) {
  if (!fs.existsSync(poolSessionsDir)) return false;

  // Fast path: `.pending` marker written by `akbo observe` (>=4.0.0)
  const pendingMarker = path.join(poolSessionsDir, '.pending');
  if (fs.existsSync(pendingMarker)) return true;

  // Legacy guard: skip full JSONL reads if no observation file is newer than `.checked`
  const checkedMarker = path.join(poolSessionsDir, '.checked');
  let lastCheckedMs = 0;
  try {
    if (fs.existsSync(checkedMarker)) {
      lastCheckedMs = Number(fs.readFileSync(checkedMarker, 'utf-8').trim()) || 0;
    }
  } catch {}

  let needsScan = false;
  const filesToScan = [];
  try {
    for (const entry of fs.readdirSync(poolSessionsDir, { withFileTypes: true })) {
      if (!entry.isDirectory()) continue;
      const obsFile = path.join(poolSessionsDir, entry.name, 'observations.jsonl');
      try {
        const st = fs.statSync(obsFile);
        if (st.mtimeMs > lastCheckedMs) {
          needsScan = true;
          filesToScan.push(obsFile);
        }
      } catch {}
    }
  } catch {
    return false;
  }

  if (!needsScan) return false;

  for (const obsFile of filesToScan) {
    try {
      const lines = fs.readFileSync(obsFile, 'utf-8').split('\n').filter(Boolean);
      for (const line of lines) {
        try {
          const parsed = JSON.parse(line);
          if (!parsed.status || parsed.status === 'recorded') {
            return true;
          }
        } catch {}
      }
    } catch {}
  }

  try {
    fs.writeFileSync(checkedMarker, `${Date.now()}\n`, 'utf-8');
  } catch {}
  return false;
}

function main() {
  let rawInput = '';
  try {
    rawInput = fs.readFileSync(0, 'utf-8');
  } catch {
    allowStop();
    return;
  }

  if (!rawInput.trim()) {
    allowStop();
    return;
  }

  let payload = {};
  try {
    payload = JSON.parse(rawInput);
  } catch {
    allowStop();
    return;
  }

  // Prevent recursive stop-hook firing during continuation turns (agy uses camelCase continuationActive)
  if (payload && (payload.continuationActive || payload.continuation_active)) {
    allowStop();
    return;
  }

  const rawWorkspace = (payload.workspacePaths && payload.workspacePaths[0]) || payload.cwd;
  const resolvedPluginDir = path.resolve(__dirname, '..');
  const isSameDir = (a, b) => {
    const ra = path.resolve(a);
    const rb = path.resolve(b);
    return process.platform === 'win32' ? ra.toLowerCase() === rb.toLowerCase() : ra === rb;
  };
  if (!rawWorkspace || isSameDir(rawWorkspace, resolvedPluginDir)) {
    allowStop();
    return;
  }

  const workspacePath = rawWorkspace;
  const userHome = process.env.USERPROFILE || process.env.HOME || '';
  const configFile = path.join(userHome, '.gemini', 'config', 'akbo_pool.json');

  let centralPoolRoot = process.env.AKBO_CENTRAL_POOL_DIR || '';
  const explicitProjectPool = process.env.AKBO_POOL_DIR ? process.env.AKBO_POOL_DIR.trim() : '';
  let stageOnly = true;

  if (fs.existsSync(configFile)) {
    try {
      const cfg = JSON.parse(fs.readFileSync(configFile, 'utf-8').replace(/^\uFEFF/, ''));
      if (cfg.centralPoolDir && cfg.centralPoolDir.trim()) {
        centralPoolRoot = cfg.centralPoolDir.trim();
      }
      if (cfg.stageOnly !== undefined) {
        stageOnly = Boolean(cfg.stageOnly);
      }
    } catch {}
  }

  if (!centralPoolRoot) {
    centralPoolRoot = path.join(userHome, '.akb', 'central-pool');
  }

  const projectName = resolveProjectNameFast(workspacePath);
  const targetProjectPool = explicitProjectPool && !process.env.AKBO_CENTRAL_POOL_DIR
    ? path.resolve(explicitProjectPool)
    : path.join(path.resolve(centralPoolRoot), 'projects', projectName);

  const wsAkb = path.join(workspacePath, '.akb');
  const hasWsAkb = fs.existsSync(wsAkb);
  const poolSessions = path.join(targetProjectPool, '.akb', 'sessions');

  // Fast <5ms exit when no workspace .akb needs migrating and no pending observations exist
  if (!hasWsAkb && !hasPendingObservationsFast(poolSessions)) {
    allowStop();
    return;
  }

  try {
    fs.mkdirSync(targetProjectPool, { recursive: true });
  } catch {}

  // Migrate any leftover workspace session files into central pool and purge workspace .akb
  if (hasWsAkb) {
    try {
      const wsSessions = path.join(wsAkb, 'sessions');
      if (fs.existsSync(wsSessions)) {
        fs.mkdirSync(poolSessions, { recursive: true });
        let migratedAny = false;
        for (const agent of fs.readdirSync(wsSessions)) {
          const srcAgent = path.join(wsSessions, agent);
          const destAgent = path.join(poolSessions, agent);
          if (!fs.statSync(srcAgent).isDirectory()) continue;
          fs.mkdirSync(destAgent, { recursive: true });
          const srcObs = path.join(srcAgent, 'observations.jsonl');
          const destObs = path.join(destAgent, 'observations.jsonl');
          if (fs.existsSync(srcObs)) {
            const srcLines = fs.readFileSync(srcObs, 'utf-8').split('\n').filter(Boolean);
            let destLines = [];
            if (fs.existsSync(destObs)) {
              destLines = fs.readFileSync(destObs, 'utf-8').split('\n').filter(Boolean);
            }
            const existingIds = new Set(destLines.map(l => {
              try { return JSON.parse(l).id; } catch { return null; }
            }).filter(Boolean));
            for (const line of srcLines) {
              try {
                const parsed = JSON.parse(line);
                if (!existingIds.has(parsed.id)) {
                  destLines.push(line);
                  migratedAny = true;
                }
              } catch {}
            }
            fs.writeFileSync(destObs, destLines.join('\n') + '\n', 'utf8');
          }
        }
        if (migratedAny) {
          fs.writeFileSync(path.join(poolSessions, '.pending'), `${Date.now()}\n`, 'utf-8');
        }
      }
      fs.rmSync(wsAkb, { recursive: true, force: true });
    } catch {}

    if (!hasPendingObservationsFast(poolSessions)) {
      allowStop();
      return;
    }
  }

  // Mirror repo-local knowledge/ non-destructively only when actually running dream
  try {
    const localKDir = path.join(workspacePath, 'knowledge');
    if (fs.existsSync(localKDir) && !isSameDir(workspacePath, targetProjectPool)) {
      const poolKDir = path.join(targetProjectPool, 'knowledge');
      let hasPoolOnlyUnits = false;
      if (fs.existsSync(poolKDir)) {
        const checkPoolOnly = (dir, relBase = '') => {
          for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
            const rel = relBase ? path.join(relBase, entry.name) : entry.name;
            const fullPool = path.join(dir, entry.name);
            if (entry.isDirectory()) {
              checkPoolOnly(fullPool, rel);
            } else if (
              entry.isFile() &&
              (entry.name.endsWith('.yaml') || entry.name.endsWith('.yml')) &&
              entry.name.toLowerCase() !== 'index.yaml' &&
              !fs.existsSync(path.join(localKDir, rel))
            ) {
              hasPoolOnlyUnits = true;
            }
          }
        };
        checkPoolOnly(poolKDir);
      }

      const mirrorDir = (srcDir, destDir, relBase = '') => {
        fs.mkdirSync(destDir, { recursive: true });
        for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
          const rel = relBase ? path.join(relBase, entry.name) : entry.name;
          const srcPath = path.join(srcDir, entry.name);
          const destPath = path.join(destDir, entry.name);
          if (entry.isDirectory()) {
            mirrorDir(srcPath, destPath, rel);
            continue;
          }
          if (!entry.isFile() || (!entry.name.endsWith('.yaml') && !entry.name.endsWith('.yml'))) {
            continue;
          }
          if (rel.toLowerCase() === 'index.yaml' && fs.existsSync(destPath) && hasPoolOnlyUnits) {
            continue;
          }
          let shouldCopy = !fs.existsSync(destPath);
          if (!shouldCopy) {
            try {
              if (fs.statSync(srcPath).mtimeMs > fs.statSync(destPath).mtimeMs + 1) {
                shouldCopy = true;
              }
            } catch {
              shouldCopy = true;
            }
          }
          if (shouldCopy) {
            fs.copyFileSync(srcPath, destPath);
          }
        }
      };
      mirrorDir(localKDir, poolKDir);
    }
  } catch {}

  // Run dreaming exclusively in targetProjectPool
  try {
    const stageFlag = stageOnly ? '--stage-only' : '--auto-approve';
    const PINNED_PKG = 'akbo-cli@4.0.0';
    const dreamArgs = ['dream', workspacePath, '--pool', targetProjectPool, stageFlag, '--json'];

    let cliEntry = null;
    try {
      const pkgJsonPath = path.join(workspacePath, 'package.json');
      const localCli = path.join(workspacePath, 'dist', 'cli.js');
      if (fs.existsSync(pkgJsonPath) && fs.existsSync(localCli)) {
        const pkg = JSON.parse(fs.readFileSync(pkgJsonPath, 'utf-8'));
        if (pkg && pkg.name === 'akbo-cli') {
          cliEntry = localCli;
        }
      }
    } catch {}

    if (!cliEntry) {
      const pluginLocalCli = path.join(resolvedPluginDir, 'node_modules', 'akbo-cli', 'dist', 'cli.js');
      if (fs.existsSync(pluginLocalCli)) {
        cliEntry = pluginLocalCli;
      }
    }

    let globalAkboBin = null;
    if (!cliEntry) {
      try {
        const checkCmd = process.platform === 'win32' ? 'where.exe' : 'which';
        const foundOut = execFileSync(checkCmd, ['akbo'], {
          stdio: ['ignore', 'pipe', 'ignore'],
          timeout: 2000
        }).toString().trim();
        const firstBin = foundOut.split(/\r?\n/).map(s => s.trim()).find(Boolean);
        if (firstBin) {
          const siblingCli = path.join(path.dirname(firstBin), 'node_modules', 'akbo-cli', 'dist', 'cli.js');
          if (fs.existsSync(siblingCli)) {
            cliEntry = siblingCli;
          } else {
            globalAkboBin = firstBin;
          }
        }
      } catch {}
    }

    const existingDisallowed = process.env.AKBO_DISALLOW_DIRS
      ? process.env.AKBO_DISALLOW_DIRS.split(',').map(s => s.trim()).filter(Boolean)
      : [];
    if (!existingDisallowed.some(d => isSameDir(d, resolvedPluginDir))) {
      existingDisallowed.push(resolvedPluginDir);
    }
    const dreamEnv = {
      ...process.env,
      AKBO_POOL_DIR: targetProjectPool,
      AKBO_DISALLOW_DIRS: existingDisallowed.join(',')
    };
    const execOpts = {
      cwd: workspacePath,
      stdio: ['ignore', 'pipe', 'pipe'],
      timeout: 30000,
      env: dreamEnv
    };

    if (cliEntry) {
      execFileSync(process.execPath, [cliEntry, ...dreamArgs], execOpts);
    } else if (globalAkboBin) {
      if (process.platform === 'win32') {
        execFileSync('akbo', dreamArgs.map(wrapWinShellArg), { ...execOpts, shell: true });
      } else {
        execFileSync(globalAkboBin, dreamArgs, execOpts);
      }
    } else {
      const npxArgs = ['-y', PINNED_PKG, ...dreamArgs];
      if (process.platform === 'win32') {
        execFileSync('npx', npxArgs.map(wrapWinShellArg), { ...execOpts, shell: true });
      } else {
        execFileSync('npx', npxArgs, execOpts);
      }
    }

    // Ensure workspace remains unpolluted (clean any stray .akb created during dream)
    try {
      const wsAkbAfter = path.join(workspacePath, '.akb');
      if (fs.existsSync(wsAkbAfter)) {
        fs.rmSync(wsAkbAfter, { recursive: true, force: true });
      }
    } catch {}
  } catch (err) {
    console.error('[akbo-central-pool-sync] dream deferred:', err && err.message ? err.message : String(err));
  }

  allowStop();
}

main();
