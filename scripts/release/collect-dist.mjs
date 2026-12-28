#!/usr/bin/env node
// Copy Tauri bundle outputs into dist/ so every final artifact lives in one place:
//   macOS   -> dist/antigravity-byok_<version>_macos-<arch>.dmg 与同名 .app
//   Linux   -> dist/antigravity-byok_<version>_linux-<arch>.AppImage / .deb / .rpm
//   Windows -> 便携 zip 由 package-win-portable.mjs 直接写入 dist/
//
// Usage: node scripts/release/collect-dist.mjs [--target <rust-target-triple>] [--platform darwin|linux|win32]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const pkg = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));
const version = pkg.version;

const argv = process.argv.slice(2);
function flagValue(name) {
  const index = argv.indexOf(name);
  return index >= 0 ? argv[index + 1] || '' : '';
}
const target = flagValue('--target');
const platform = flagValue('--platform') || process.platform;
const releaseDir = target
  ? path.join(root, 'src-tauri', 'target', target, 'release')
  : path.join(root, 'src-tauri', 'target', 'release');
const bundleDir = path.join(releaseDir, 'bundle');
const distDir = path.join(root, 'dist');
fs.mkdirSync(distDir, { recursive: true });

const copied = [];
function copyFileToDist(src, destName) {
  const dest = path.join(distDir, destName);
  fs.rmSync(dest, { recursive: true, force: true });
  fs.copyFileSync(src, dest);
  copied.push(path.relative(root, dest));
}
function copyDirToDist(src, destName) {
  const dest = path.join(distDir, destName);
  fs.rmSync(dest, { recursive: true, force: true });
  fs.cpSync(src, dest, { recursive: true, dereference: false, verbatimSymlinks: true });
  copied.push(path.relative(root, dest));
}

function targetArch() {
  if (target.startsWith('x86_64') || target.startsWith('amd64')) return 'x64';
  if (target.startsWith('aarch64') || target.startsWith('arm64')) return 'arm64';
  return process.arch === 'arm64' ? 'arm64' : 'x64';
}

if (platform === 'darwin') {
  const arch = targetArch();
  const dmgDir = path.join(bundleDir, 'dmg');
  const appDir = path.join(bundleDir, 'macos');
  if (fs.existsSync(dmgDir)) {
    for (const file of fs.readdirSync(dmgDir).filter((name) => name.endsWith('.dmg')).sort()) {
      const full = path.join(dmgDir, file);
      if (fs.statSync(full).isFile()) {
        copyFileToDist(full, `antigravity-byok_${version}_macos-${arch}.dmg`);
      }
    }
  }
  if (fs.existsSync(appDir)) {
    const app = fs.readdirSync(appDir).find((name) => name.endsWith('.app'));
    if (app && fs.statSync(path.join(appDir, app)).isDirectory()) {
      copyDirToDist(path.join(appDir, app), `antigravity-byok_${version}_macos-${arch}.app`);
    }
  }
} else if (platform === 'linux') {
  const arch = targetArch();
  const groups = [
    ['appimage', '.AppImage'],
    ['deb', '.deb'],
    ['rpm', '.rpm'],
  ];
  for (const [subdir, ext] of groups) {
    const dir = path.join(bundleDir, subdir);
    if (!fs.existsSync(dir)) continue;
    for (const file of fs.readdirSync(dir).filter((name) => name.endsWith(ext)).sort()) {
      const full = path.join(dir, file);
      if (fs.statSync(full).isFile()) {
        copyFileToDist(full, `antigravity-byok_${version}_linux-${arch}${ext}`);
      }
    }
  }
} else if (platform === 'win32') {
  // Windows 便携版由 package-win-portable.mjs 直接生成在 dist/，这里无需复制。
} else {
  console.error(`collect-dist: 不支持的平台 ${platform}`);
  process.exit(1);
}

if (copied.length) {
  console.log(`已收集 ${copied.length} 项产物到 dist/:`);
  for (const item of copied) console.log(`  ${item}`);
} else {
  console.log(`未在 ${path.relative(root, bundleDir)} 找到待收集的产物`);
}
