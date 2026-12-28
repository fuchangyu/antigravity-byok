#!/usr/bin/env node
// Assemble a portable Linux tarball (no package manager):
//   dist/antigravity-byok_<version>_linux-<arch>-portable/
//     antigravity-byok, antigravity-byok.desktop, antigravity-byok.png, README.txt
//   dist/antigravity-byok_<version>_linux-<arch>-portable.tar.gz
//
// Usage: node scripts/release/package-linux-portable.mjs [--target <rust-target-triple>]
// Expects a prior `tauri build [--target ...] --bundles appimage,deb,rpm` (or `--no-bundle`).
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const pkg = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));

const args = process.argv.slice(2);
const ti = args.indexOf('--target');
const target = ti >= 0 ? args[ti + 1] || '' : '';

const ARCH_MAP = { x86_64: 'x64', aarch64: 'arm64', arm64: 'arm64', amd64: 'x64' };
const rawArch = target ? target.split('-')[0] : process.arch;
const arch = ARCH_MAP[rawArch] || rawArch;

const candidates = [
  target && path.join(root, 'src-tauri', 'target', target, 'release'),
  path.join(root, 'src-tauri', 'target', 'release'),
].filter(Boolean);

const releaseDir = candidates.find((dir) => fs.existsSync(path.join(dir, 'antigravity-byok')));
if (!releaseDir) {
  console.error('找不到 Linux 可执行文件 antigravity-byok，请先执行：npx tauri build');
  process.exit(1);
}

const name = `antigravity-byok_${pkg.version}_linux-${arch}-portable`;
const distDir = path.join(root, 'dist');
const stageDir = path.join(distDir, name);
fs.rmSync(stageDir, { recursive: true, force: true });
fs.mkdirSync(stageDir, { recursive: true });

const stagedBin = path.join(stageDir, 'antigravity-byok');
fs.copyFileSync(path.join(releaseDir, 'antigravity-byok'), stagedBin);
fs.chmodSync(stagedBin, 0o755);

const iconSrc = path.join(root, 'src-tauri', 'icons', 'icon.png');
if (fs.existsSync(iconSrc)) {
  fs.copyFileSync(iconSrc, path.join(stageDir, 'antigravity-byok.png'));
}

fs.writeFileSync(
  path.join(stageDir, 'antigravity-byok.desktop'),
  [
    '[Desktop Entry]',
    'Type=Application',
    'Name=Antigravity BYOK',
    'Name[zh_CN]=Antigravity BYOK 网关',
    'Comment=Antigravity 三端本地 BYOK 网关',
    'Exec=antigravity-byok',
    'TryExec=antigravity-byok',
    'Icon=antigravity-byok',
    'Terminal=false',
    'Categories=Development;Utility;',
    'StartupNotify=true',
    '',
  ].join('\n'),
);

fs.writeFileSync(
  path.join(stageDir, 'README.txt'),
  [
    `antigravity-byok — Linux 便携版（免安装，${arch}）`,
    '',
    '1. 解压后进入目录运行 ./antigravity-byok，然后打开 http://127.0.0.1:8321/。',
    '2. 运行依赖（多数桌面发行版已自带）：',
    '   Debian / Ubuntu: sudo apt install libwebkit2gtk-4.1-0 libgtk-3-0',
    '   Fedora:          sudo dnf install webkit2gtk4.1 gtk3',
    '   需要 glibc 2.35 及以上（Ubuntu 22.04+ / Debian 12+ / Fedora 36+）。',
    '3. 控制台默认监听 http://127.0.0.1:8321/，数据保存在 ~/.antigravity-byok。',
    '4. 若要把程序加入应用菜单：',
    '   mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/512x512/apps',
    '   install -m755 antigravity-byok ~/.local/bin/',
    '   install -m644 antigravity-byok.desktop ~/.local/share/applications/',
    '   install -m644 antigravity-byok.png ~/.local/share/icons/hicolor/512x512/apps/antigravity-byok.png',
    '5. 当前 Linux 端支持 Antigravity IDE 接入与本地网关全部功能；App / CLI 的自动凭据注入',
    '   仅支持 macOS 与 Windows，Linux 下需要已有登录凭据。',
    '',
    '删除解压后的文件夹即可卸载；不会写入系统目录。',
    '',
  ].join('\n'),
);

const tarPath = path.join(distDir, `${name}.tar.gz`);
fs.rmSync(tarPath, { force: true });
execFileSync('tar', ['-czf', path.basename(tarPath), name], { cwd: distDir, stdio: 'inherit' });
console.log(`portable folder: ${stageDir}`);
console.log(`portable tar:    ${tarPath} (${(fs.statSync(tarPath).size / 1024 / 1024).toFixed(2)} MiB)`);
