#!/usr/bin/env node
const fs = require('fs');
const path = require('path');
const { spawn, execFileSync } = require('child_process');

function samePath(a, b) {
  const ra = path.resolve(a);
  const rb = path.resolve(b);
  return process.platform === 'win32' ? ra.toLowerCase() === rb.toLowerCase() : ra === rb;
}

const rawEnvWorkspace =
  (process.env.WORKSPACE_DIR && process.env.WORKSPACE_DIR.trim()) ||
  (process.env.PROJECT_DIR && process.env.PROJECT_DIR.trim()) ||
  '';
const resolvedPluginDir = path.resolve(__dirname);
const resolvedCwd = path.resolve(process.cwd());
const workspacePath = rawEnvWorkspace ? path.resolve(rawEnvWorkspace) : resolvedCwd;
const isPluginFallback = !rawEnvWorkspace && samePath(workspacePath, resolvedPluginDir);

const userHome = process.env.USERPROFILE || process.env.HOME || '';
const configFile = path.join(userHome, '.gemini', 'config', 'akbo_pool.json');

let centralPoolRoot = process.env.AKBO_CENTRAL_POOL_DIR || '';
if (!centralPoolRoot && !isPluginFallback && process.env.AKBO_POOL_DIR && process.env.AKBO_POOL_DIR.trim()) {
  centralPoolRoot = process.env.AKBO_POOL_DIR.trim();
}
if (fs.existsSync(configFile)) {
  try {
    const cfg = JSON.parse(fs.readFileSync(configFile, 'utf-8').replace(/^\uFEFF/, ''));
    if (cfg.centralPoolDir && cfg.centralPoolDir.trim()) {
      centralPoolRoot = cfg.centralPoolDir.trim();
    }
  } catch {}
}

if (!centralPoolRoot) {
  centralPoolRoot = path.join(userHome, '.akb', 'central-pool');
}
centralPoolRoot = path.resolve(centralPoolRoot);

const projectPoolCache = new Map();

function resolveProjectName(targetDir) {
  const absTarget = path.resolve(targetDir);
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
        if (match && match[1]) {
          return match[1];
        }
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
        if (topBase) {
          projectName = topBase;
        }
      }
    } catch {}
  }

  return projectName && projectName !== '.' && projectName !== '..' ? projectName : 'root';
}

function migrateWorkspaceAkb(targetDir, targetProjectPool) {
  try {
    const wsAkb = path.join(targetDir, '.akb');
    if (fs.existsSync(wsAkb)) {
      const wsSessions = path.join(wsAkb, 'sessions');
      const poolSessions = path.join(targetProjectPool, '.akb', 'sessions');
      if (fs.existsSync(wsSessions)) {
        fs.mkdirSync(poolSessions, { recursive: true });
        for (const agent of fs.readdirSync(wsSessions)) {
          const srcAgentDir = path.join(wsSessions, agent);
          const destAgentDir = path.join(poolSessions, agent);
          if (!fs.statSync(srcAgentDir).isDirectory()) continue;
          fs.mkdirSync(destAgentDir, { recursive: true });
          const srcObs = path.join(srcAgentDir, 'observations.jsonl');
          const destObs = path.join(destAgentDir, 'observations.jsonl');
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
}

function mirrorLocalKnowledge(targetDir, targetProjectPool) {
  try {
    const localKDir = path.join(targetDir, 'knowledge');
    if (!fs.existsSync(localKDir) || samePath(targetDir, targetProjectPool)) {
      return;
    }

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
  } catch {}
}

function prepareProjectPool(targetDir) {
  const absTarget = path.resolve(targetDir);
  const cacheKey = process.platform === 'win32' ? absTarget.toLowerCase() : absTarget;
  if (projectPoolCache.has(cacheKey)) {
    return projectPoolCache.get(cacheKey);
  }

  const projectName = resolveProjectName(absTarget);
  const targetProjectPool = path.join(centralPoolRoot, 'projects', projectName);
  if (fs.existsSync(absTarget)) {
    try {
      fs.mkdirSync(targetProjectPool, { recursive: true });
    } catch {}
    migrateWorkspaceAkb(absTarget, targetProjectPool);
    mirrorLocalKnowledge(absTarget, targetProjectPool);
  }

  projectPoolCache.set(cacheKey, targetProjectPool);
  return targetProjectPool;
}

const env = {
  ...process.env,
  AKBO_CENTRAL_POOL_DIR: centralPoolRoot
};

const existingDisallowed = env.AKBO_DISALLOW_DIRS
  ? env.AKBO_DISALLOW_DIRS.split(',').map(s => s.trim()).filter(Boolean)
  : [];
if ((isPluginFallback || !samePath(workspacePath, resolvedPluginDir)) && !existingDisallowed.some(d => samePath(d, resolvedPluginDir))) {
  existingDisallowed.push(resolvedPluginDir);
}
if (existingDisallowed.length > 0) {
  env.AKBO_DISALLOW_DIRS = existingDisallowed.join(',');
}

let pinnedProjectPool = null;
if (isPluginFallback) {
  // Do not pin AKBO_POOL_DIR to projects/akbo when launched from the plugin directory without WORKSPACE_DIR/PROJECT_DIR.
  delete env.AKBO_POOL_DIR;
} else {
  pinnedProjectPool = prepareProjectPool(workspacePath);
  env.AKBO_POOL_DIR = pinnedProjectPool;
}

const PINNED_PKG = 'akbo-cli@3.7.0';
let command = 'npx';
let args = pinnedProjectPool
  ? ['-y', PINNED_PKG, 'mcp', workspacePath, '--pool', pinnedProjectPool]
  : ['-y', PINNED_PKG, 'mcp', workspacePath];
let useShell = true;

try {
  const pkgJsonPath = path.join(workspacePath, 'package.json');
  const localCli = path.join(workspacePath, 'dist', 'cli.js');
  if (fs.existsSync(pkgJsonPath) && fs.existsSync(localCli)) {
    const pkg = JSON.parse(fs.readFileSync(pkgJsonPath, 'utf-8'));
    if (pkg && pkg.name === 'akbo-cli') {
      command = process.execPath;
      args = pinnedProjectPool
        ? [localCli, 'mcp', workspacePath, '--pool', pinnedProjectPool]
        : [localCli, 'mcp', workspacePath];
      useShell = false;
    }
  }
} catch {}

if (command === 'npx') {
  const pluginLocalCli = path.join(resolvedPluginDir, 'node_modules', 'akbo-cli', 'dist', 'cli.js');
  if (fs.existsSync(pluginLocalCli)) {
    command = process.execPath;
    args = pinnedProjectPool
      ? [pluginLocalCli, 'mcp', workspacePath, '--pool', pinnedProjectPool]
      : [pluginLocalCli, 'mcp', workspacePath];
    useShell = false;
  }
}

if (command === 'npx') {
  try {
    const checkCmd = process.platform === 'win32' ? 'where.exe' : 'which';
    const foundOut = execFileSync(checkCmd, ['akbo-mcp'], { stdio: ['ignore', 'pipe', 'ignore'], timeout: 2000 }).toString().trim();
    const firstBin = foundOut.split(/\r?\n/).map(s => s.trim()).find(Boolean);
    if (firstBin) {
      const siblingCli = path.join(path.dirname(firstBin), 'node_modules', 'akbo-cli', 'dist', 'cli.js');
      if (fs.existsSync(siblingCli)) {
        command = process.execPath;
        args = pinnedProjectPool
          ? [siblingCli, 'mcp', workspacePath, '--pool', pinnedProjectPool]
          : [siblingCli, 'mcp', workspacePath];
        useShell = false;
      } else {
        command = 'akbo-mcp';
        args = pinnedProjectPool
          ? [workspacePath, '--pool', pinnedProjectPool]
          : [workspacePath];
        useShell = process.platform === 'win32';
      }
    }
  } catch {}
}

const wrapMcpWinArg = (a) => {
  const s = String(a);
  if (s === '') return '""';
  return /[\s"&|<>^()]/.test(s) ? `"${s.replace(/"/g, '\\"')}"` : s;
};

const child = useShell
  ? spawn([command, ...args.map(wrapMcpWinArg)].join(' '), {
      shell: true,
      stdio: isPluginFallback ? ['pipe', 'pipe', 'inherit'] : 'inherit',
      env
    })
  : spawn(command, args, {
      shell: false,
      stdio: isPluginFallback ? ['pipe', 'pipe', 'inherit'] : 'inherit',
      env
    });

if (isPluginFallback) {
  const TOOLS_REQUIRING_DIR_IN_FALLBACK = new Set([
    'akbo_validate',
    'akbo_list_invariants',
    'akbo_upsert_unit',
    'akbo_upsert_units',
    'akbo_get_unit',
    'akbo_delete_unit',
    'akbo_import_skills',
    'akbo_record_observation',
    'akbo_scratchpad',
    'akbo_dream',
    'akbo_guard',
    'akbo_filter',
    'akbo_context',
    'akbo_search',
    'akbo_impact',
    'akbo_harvest',
    'akbo_graph',
    'akbo_query'
  ]);

  child.stdout.pipe(process.stdout);
  child.stdin.on('error', () => {});

  let stdinBuffer = '';
  process.stdin.setEncoding('utf8');
  process.stdin.on('data', (chunk) => {
    stdinBuffer += chunk;
    let newlineIdx;
    while ((newlineIdx = stdinBuffer.indexOf('\n')) !== -1) {
      const rawLine = stdinBuffer.slice(0, newlineIdx).replace(/\r$/, '');
      stdinBuffer = stdinBuffer.slice(newlineIdx + 1);
      if (!rawLine.trim()) continue;

      let outLine = rawLine;
      try {
        const msg = JSON.parse(rawLine);
        if (msg && msg.method === 'tools/call' && msg.params && typeof msg.params === 'object') {
          const toolName = msg.params.name;
          const toolArgs =
            msg.params.arguments && typeof msg.params.arguments === 'object' && !Array.isArray(msg.params.arguments)
              ? { ...msg.params.arguments }
              : {};

          const hasExplicitPool = typeof toolArgs.pool === 'string' && toolArgs.pool.trim().length > 0;
          const rawDir = typeof toolArgs.dir === 'string' ? toolArgs.dir.trim() : '';
          const resolvedArgDir = rawDir ? path.resolve(rawDir) : '';
          const dirIsPluginFallback = !resolvedArgDir || samePath(resolvedArgDir, resolvedPluginDir);

          if (!hasExplicitPool && !dirIsPluginFallback) {
            toolArgs.pool = prepareProjectPool(resolvedArgDir);
            msg.params.arguments = toolArgs;
            outLine = JSON.stringify(msg);
          } else if (dirIsPluginFallback && TOOLS_REQUIRING_DIR_IN_FALLBACK.has(toolName) && msg.id !== undefined) {
            const errResp = {
              jsonrpc: '2.0',
              id: msg.id,
              result: {
                content: [
                  {
                    type: 'text',
                    text: `Error: Tool "${toolName}" requires an explicit "dir" (project workspace path) when AKBO MCP is started from the plugin directory without WORKSPACE_DIR/PROJECT_DIR.`
                  }
                ],
                isError: true
              }
            };
            process.stdout.write(JSON.stringify(errResp) + '\n');
            continue;
          }
        }
      } catch {}

      if (child.stdin && !child.stdin.destroyed) {
        child.stdin.write(outLine + '\n');
      }
    }
  });

  process.stdin.on('end', () => {
    if (child.stdin && !child.stdin.destroyed) {
      child.stdin.end();
    }
  });
}

process.on('SIGTERM', () => child.kill());
process.on('SIGINT', () => child.kill());

child.on('exit', (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
  } else {
    process.exit(code || 0);
  }
});
