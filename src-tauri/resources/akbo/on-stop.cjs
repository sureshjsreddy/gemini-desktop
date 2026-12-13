#!/usr/bin/env node
const fs = require('fs');
const path = require('path');
const { execSync } = require('child_process');

function allowStop() {
  // Antigravity CLI parses hook stdout via protojson; emit an empty JSON object when allowing stop.
  process.stdout.write('{}');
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

  let centralPoolRoot = process.env.AKBO_CENTRAL_POOL_DIR || process.env.AKBO_POOL_DIR;
  let stageOnly = true;

  if (fs.existsSync(configFile)) {
    try {
      const cfg = JSON.parse(fs.readFileSync(configFile, 'utf-8'));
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

  let projectName = path.basename(path.resolve(workspacePath));
  try {
    const gitRemote = execSync('git config --get remote.origin.url', {
      cwd: workspacePath,
      stdio: ['ignore', 'pipe', 'ignore'],
      timeout: 3000
    }).toString().trim();

    if (gitRemote) {
      const match = gitRemote.match(/\/([^\/]+?)(\.git)?$/);
      if (match && match[1]) {
        projectName = match[1];
      }
    }
  } catch {}

  const targetProjectPool = path.join(centralPoolRoot, 'projects', projectName);
  try {
    fs.mkdirSync(targetProjectPool, { recursive: true });
  } catch {}

  // Migrate any leftover workspace session files into central pool and purge workspace .akb
  try {
    const wsAkb = path.join(workspacePath, '.akb');
    if (fs.existsSync(wsAkb)) {
      const wsSessions = path.join(wsAkb, 'sessions');
      const poolSessions = path.join(targetProjectPool, '.akb', 'sessions');
      if (fs.existsSync(wsSessions)) {
        fs.mkdirSync(poolSessions, { recursive: true });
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
                }
              } catch {}
            }
            fs.writeFileSync(destObs, destLines.join('\n') + '\n', 'utf8');
          }
        }
      }
      fs.rmSync(wsAkb, { recursive: true, force: true });
    }
  } catch {}

  // Mirror repo-local knowledge/ non-destructively into the central pool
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

  // Skip spawning CLI entirely if there are no pending unconsolidated observations
  let hasPendingObservations = false;
  try {
    const poolSessions = path.join(targetProjectPool, '.akb', 'sessions');
    if (fs.existsSync(poolSessions)) {
      for (const agent of fs.readdirSync(poolSessions)) {
        const obsFile = path.join(poolSessions, agent, 'observations.jsonl');
        if (!fs.existsSync(obsFile)) continue;
        const lines = fs.readFileSync(obsFile, 'utf-8').split('\n').filter(Boolean);
        for (const line of lines) {
          try {
            const parsed = JSON.parse(line);
            if (!parsed.status || parsed.status === 'recorded') {
              hasPendingObservations = true;
              break;
            }
          } catch {}
        }
        if (hasPendingObservations) break;
      }
    }
  } catch {}

  if (!hasPendingObservations) {
    allowStop();
    return;
  }

  // Run dreaming exclusively in targetProjectPool
  try {
    const stageArg = stageOnly ? ' --stage-only' : ' --auto-approve';
    const PINNED_PKG = 'akbo-cli@3.6.1';
    let runner = `npx -y ${PINNED_PKG}`;

    try {
      const pkgJsonPath = path.join(workspacePath, 'package.json');
      const localCli = path.join(workspacePath, 'dist', 'cli.js');
      if (fs.existsSync(pkgJsonPath) && fs.existsSync(localCli)) {
        const pkg = JSON.parse(fs.readFileSync(pkgJsonPath, 'utf-8'));
        if (pkg && pkg.name === 'akbo-cli') {
          runner = `"${process.execPath}" "${localCli}"`;
        }
      }
    } catch {}

    if (runner.startsWith('npx')) {
      const pluginLocalCli = path.join(resolvedPluginDir, 'node_modules', 'akbo-cli', 'dist', 'cli.js');
      if (fs.existsSync(pluginLocalCli)) {
        runner = `"${process.execPath}" "${pluginLocalCli}"`;
      }
    }

    if (runner.startsWith('npx')) {
      try {
        const checkCmd = process.platform === 'win32' ? 'where akbo' : 'which akbo';
        execSync(checkCmd, { stdio: 'ignore', timeout: 2000 });
        runner = 'akbo';
      } catch {}
    }

    const cmd = `${runner} dream "${workspacePath}" --pool "${targetProjectPool}"${stageArg} --json`;

    execSync(cmd, {
      cwd: workspacePath,
      stdio: ['ignore', 'pipe', 'pipe'],
      timeout: 30000,
      env: { ...process.env, AKBO_POOL_DIR: targetProjectPool }
    });

    // Ensure workspace remains unpolluted (clean any stray .akb created during dream)
    try {
      const wsAkb = path.join(workspacePath, '.akb');
      if (fs.existsSync(wsAkb)) {
        fs.rmSync(wsAkb, { recursive: true, force: true });
      }
    } catch {}
  } catch (err) {
    console.error('[akbo-central-pool-sync] dream deferred:', err && err.message ? err.message : String(err));
  }

  allowStop();
}

main();
