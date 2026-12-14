#!/usr/bin/env node
const fs = require('fs');
const path = require('path');
const { spawn, execFileSync } = require('child_process');

function samePath(a, b) {
  const ra = path.resolve(a);
  const rb = path.resolve(b);
  return process.platform === 'win32' ? ra.toLowerCase() === rb.toLowerCase() : ra === rb;
}

function wrapWinShellArg(arg) {
  if (arg === '') return '""';
  if (!/[\s"&|<>^()]/.test(arg)) return arg;
  return `"${String(arg).replace(/"/g, '\\"')}"`;
}

function isLocalAkboRepo(candidateDir) {
  try {
    const pkgPath = path.join(candidateDir, 'package.json');
    const distCli = path.join(candidateDir, 'dist', 'cli.js');
    if (fs.existsSync(pkgPath) && fs.existsSync(distCli)) {
      const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf-8'));
      if (pkg && pkg.name === 'akbo-cli') return distCli;
    }
  } catch {}
  return null;
}

const resolvedPluginDir = path.resolve(__dirname);
const resolvedCwd = path.resolve(process.cwd());
const rawArgs = process.argv.slice(2);

const NON_CENTRAL_COMMANDS = new Set(['version', '--version', '-v', '-V', '--help', '-h', 'help', 'mcp', 'pool-sync']);
const firstArg = rawArgs[0] || '';
const hasExplicitPoolFlag = rawArgs.some(a => a === '--pool' || a.startsWith('--pool=') || a === '--central');
const shouldInjectCentral =
  rawArgs.length > 0 &&
  !hasExplicitPoolFlag &&
  !NON_CENTRAL_COMMANDS.has(firstArg);

const forwardedArgs = shouldInjectCentral ? ['--central', ...rawArgs] : [...rawArgs];

// Guard plugin directory from accidental scanning via AKBO_DISALLOW_DIRS
const env = { ...process.env };
const existingDisallowed = env.AKBO_DISALLOW_DIRS
  ? env.AKBO_DISALLOW_DIRS.split(',').map(s => s.trim()).filter(Boolean)
  : [];
if (!existingDisallowed.some(d => samePath(d, resolvedPluginDir))) {
  existingDisallowed.push(resolvedPluginDir);
}
env.AKBO_DISALLOW_DIRS = existingDisallowed.join(',');

// Resolve akbo-cli runner: workspace repo -> plugin-local node_modules -> global akbo -> npx pinned 3.7.0
const PINNED_PKG = 'akbo-cli@3.7.0';
let command = null;
let args = [];
let useShell = false;

const wsCli = isLocalAkboRepo(resolvedCwd);
if (wsCli) {
  command = process.execPath;
  args = [wsCli, ...forwardedArgs];
}

if (!command) {
  const pluginLocalCli = path.join(resolvedPluginDir, 'node_modules', 'akbo-cli', 'dist', 'cli.js');
  if (fs.existsSync(pluginLocalCli)) {
    command = process.execPath;
    args = [pluginLocalCli, ...forwardedArgs];
  }
}

if (!command) {
  try {
    const checkCmd = process.platform === 'win32' ? 'where.exe' : 'which';
    const foundOut = execFileSync(checkCmd, ['akbo'], { stdio: ['ignore', 'pipe', 'ignore'], timeout: 2000 }).toString().trim();
    const firstBin = foundOut.split(/\r?\n/).map(s => s.trim()).find(Boolean);
    if (firstBin) {
      // On Windows global npm installs, prefer direct node invocation of sibling dist/cli.js to avoid cmd.exe quoting issues
      const siblingCli = path.join(path.dirname(firstBin), 'node_modules', 'akbo-cli', 'dist', 'cli.js');
      if (fs.existsSync(siblingCli)) {
        command = process.execPath;
        args = [siblingCli, ...forwardedArgs];
      } else {
        command = 'akbo';
        args = process.platform === 'win32' ? forwardedArgs.map(wrapWinShellArg) : forwardedArgs;
        useShell = process.platform === 'win32';
      }
    }
  } catch {}
}

if (!command) {
  command = 'npx';
  const npxArgs = ['-y', PINNED_PKG, ...forwardedArgs];
  args = process.platform === 'win32' ? npxArgs.map(wrapWinShellArg) : npxArgs;
  useShell = true;
}

const child = useShell
  ? spawn([command, ...args].join(' '), {
      shell: true,
      stdio: 'inherit',
      env
    })
  : spawn(command, args, {
      shell: false,
      stdio: 'inherit',
      env
    });

process.on('SIGTERM', () => child.kill());
process.on('SIGINT', () => child.kill());

child.on('exit', (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
  } else {
    process.exit(code ?? 0);
  }
});
