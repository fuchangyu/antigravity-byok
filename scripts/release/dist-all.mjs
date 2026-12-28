#!/usr/bin/env node
// Build every distributable target available on the current host:
//   macOS   -> arm64 / x64 / universal (app + dmg) + Windows x64 portable (if cross toolchain present)
//   Windows -> portable zip for the host architecture
//   Linux   -> AppImage / deb / rpm + portable tar.gz
//
// Usage: npm run dist:all [-- --no-windows]
import { spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const pkg = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));
const version = pkg.version;
const flags = new Set(process.argv.slice(2));
const env = { ...process.env };
if (process.platform === 'darwin') {
  env.PATH = `${path.join(os.homedir(), '.cargo', 'bin')}:${env.PATH || ''}`;
}

function log(message) {
  console.log(`\n[dist:all] ${message}`);
}
function runNpm(script) {
  log(`npm run ${script}`);
  const result = spawnSync('npm', ['run', script], {
    cwd: root,
    env,
    stdio: 'inherit',
    shell: process.platform === 'win32',
  });
  if (result.status !== 0) {
    console.error(`[dist:all] ${script} 失败（退出码 ${result.status ?? 1}）`);
    process.exit(result.status ?? 1);
  }
}
function installedRustTargets() {
  const result = spawnSync('rustup', ['target', 'list', '--installed'], { env, encoding: 'utf8' });
  if (result.status !== 0) return [];
  return result.stdout
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}
function onPath(command) {
  const dirs = (env.PATH || '').split(path.delimiter).filter(Boolean);
  return dirs.some((dir) => fs.existsSync(path.join(dir, command)));
}

const distDir = path.join(root, 'dist');
const ARTIFACT_PATTERN = /\.(dmg|zip|tar\.gz|AppImage|deb|rpm)$/;
const artifacts = [];
function addDistArtifacts() {
  if (!fs.existsSync(distDir)) return;
  for (const entry of fs.readdirSync(distDir)) {
    if (entry === 'SHA256SUMS.txt' || entry.startsWith('.')) continue;
    const full = path.join(distDir, entry);
    if (ARTIFACT_PATTERN.test(entry) && fs.statSync(full).isFile()) artifacts.push(full);
  }
}

if (process.platform === 'darwin') {
  const targets = installedRustTargets();
  const required = ['aarch64-apple-darwin', 'x86_64-apple-darwin'];
  const missing = required.filter((t) => !targets.includes(t));
  if (missing.length) {
    console.error(
      `缺少 macOS 编译目标：${missing.join(', ')}\n请先执行：rustup target add ${missing.join(' ')}`,
    );
    process.exit(1);
  }
  runNpm('dist:mac:arm64');
  runNpm('dist:mac:x64');
  runNpm('dist:mac:universal');

  if (flags.has('--no-windows')) {
    log('已跳过 Windows 交叉编译（--no-windows）');
  } else if (!targets.includes('x86_64-pc-windows-gnu') || !onPath('x86_64-w64-mingw32-gcc')) {
    log(
      '跳过 Windows 交叉编译：需要 rustup target add x86_64-pc-windows-gnu 以及 mingw-w64（x86_64-w64-mingw32-gcc）',
    );
  } else {
    runNpm('dist:win:cross');
  }
} else if (process.platform === 'win32') {
  runNpm('dist:win');
} else if (process.platform === 'linux') {
  runNpm('dist:linux');
} else {
  console.error(`暂不支持在 ${process.platform} 上一键构建`);
  process.exit(1);
}

addDistArtifacts();

function sha256(file) {
  return crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
}

const unique = [...new Set(artifacts.map((file) => path.resolve(file)))].sort();
if (unique.length) {
  const rows = unique.map((file) => {
    const stat = fs.statSync(file);
    return {
      path: path.relative(root, file),
      size: stat.size,
      sha: sha256(file),
    };
  });
  const width = Math.max(...rows.map((row) => row.path.length));
  console.log('\n构建产物：');
  for (const row of rows) {
    const mib = (row.size / 1024 / 1024).toFixed(2).padStart(6);
    console.log(`  ${row.path.padEnd(width)}  ${mib} MiB  ${row.sha}`);
  }
  const sumsPath = path.join(distDir, 'SHA256SUMS.txt');
  fs.mkdirSync(distDir, { recursive: true });
  fs.writeFileSync(sumsPath, rows.map((row) => `${row.sha}  ${row.path}`).join('\n') + '\n');
  console.log(`\n校验和清单：${path.relative(root, sumsPath)}`);
} else {
  console.log('\n未找到构建产物');
  process.exit(1);
}
