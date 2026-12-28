#!/usr/bin/env node
// Assemble a portable Windows build (no installer):
//   dist/antigravity-byok_<version>_windows-<arch>-portable/{antigravity-byok.exe, WebView2Loader.dll?, README.txt}
//   dist/antigravity-byok_<version>_windows-<arch>-portable.zip
//
// Usage: node scripts/release/package-win-portable.mjs [--target <rust-target-triple>]
// Expects a prior `tauri build --no-bundle [--target ...]` so the executable already exists
// under src-tauri/target/. All supported Windows builds (MSVC and GNU x64) statically link
// WebView2Loader, so WebView2Loader.dll is normally not bundled; it is only included if a
// build falls back to the dynamic import library and the DLL is present next to the exe.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const pkg = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));

const args = process.argv.slice(2);
const ti = args.indexOf('--target');
const target = ti >= 0 ? args[ti + 1] || '' : '';

const ARCH_MAP = { x86_64: 'x64', aarch64: 'arm64', i686: 'x86' };
const rawArch = target ? target.split('-')[0] : process.arch;
const arch = ARCH_MAP[rawArch] || rawArch;
const archLabel = arch === 'arm64' ? 'ARM64' : arch === 'x64' ? 'x64' : arch;

const candidates = [
  target && path.join(root, 'src-tauri', 'target', target, 'release'),
  path.join(root, 'src-tauri', 'target', 'release'),
].filter(Boolean);

const releaseDir = candidates.find((dir) => fs.existsSync(path.join(dir, 'antigravity-byok.exe')));
if (!releaseDir) {
  console.error('找不到 antigravity-byok.exe，请先执行：npx tauri build --no-bundle');
  process.exit(1);
}
const exePath = path.join(releaseDir, 'antigravity-byok.exe');
const dllPath = path.join(releaseDir, 'WebView2Loader.dll');
// 以 exe 是否真的导入 WebView2Loader.dll 为准：Tauri CLI 在 GNU 目标上仍会把
// 该 DLL 复制到 release 目录，但静态链接后的 exe 并不需要它，不应打进便携包。
const exeBytes = fs.readFileSync(exePath);
const needsWebView2Dll = exeBytes.includes(Buffer.from('WebView2Loader.dll\0', 'latin1'));
if (needsWebView2Dll && !fs.existsSync(dllPath)) {
  console.error('antigravity-byok.exe 仍动态依赖 WebView2Loader.dll，但 release 目录中找不到该 DLL。');
  process.exit(1);
}
const hasDll = needsWebView2Dll && fs.existsSync(dllPath);

const name = `antigravity-byok_${pkg.version}_windows-${arch}-portable`;
const distDir = path.join(root, 'dist');
const stageDir = path.join(distDir, name);
fs.rmSync(stageDir, { recursive: true, force: true });
fs.mkdirSync(stageDir, { recursive: true });
fs.copyFileSync(exePath, path.join(stageDir, 'antigravity-byok.exe'));
if (hasDll) {
  fs.copyFileSync(dllPath, path.join(stageDir, 'WebView2Loader.dll'));
}
const dllNote = hasDll
  ? '2. antigravity-byok.exe 必须与 WebView2Loader.dll 放在同一目录，请勿单独移动 exe。'
  : '2. 已静态链接 WebView2 Loader，无需额外的 DLL；直接运行 antigravity-byok.exe。';
fs.writeFileSync(
  path.join(stageDir, 'README.txt'),
  [
    `\ufeffantigravity-byok — Windows 便携版（免安装，${archLabel}）`,
    '',
    '1. 解压整个文件夹，双击 antigravity-byok.exe 直接运行。',
    dllNote,
    '3. 点击窗口关闭按钮可选择「最小化到系统托盘」或「直接关闭」，可勾选记住选择；托盘右键菜单可打开主界面或退出。',
    '4. 在控制台「系统设置 → 启动与系统托盘」开启「静默启动」后，启动时不显示主窗口、直接驻留系统托盘；',
    '   也可用 antigravity-byok.exe --silent 临时静默启动。',
    '5. 需要系统带有 Microsoft Edge WebView2 Runtime（Windows 10/11 通常已自带；',
    '   若缺失，请从微软官网安装 "WebView2 Runtime"）。',
    '6. 本程序未做代码签名，首次运行若出现 SmartScreen 提示，点「更多信息」→「仍要运行」。',
    '7. 控制台默认监听 http://127.0.0.1:8321/，数据保存在 %USERPROFILE%\\.antigravity-byok。',
    '8. 首次使用请先在控制台完成「一键接入」，再点「启动应用」；直接双击官方客户端的快捷方式不会注入代理环境，可能停在登录页。',
    '',
    '免安装版删除整个文件夹即可卸载；不会写入系统目录或创建开始菜单项（接入/还原只读写当前用户的 CLOUD_CODE_URL 环境变量与 Windows 凭据管理器，还原后恢复原值）。',
    '',
  ].join('\r\n'),
);

const zipPath = path.join(distDir, `${name}.zip`);
fs.rmSync(zipPath, { force: true });
if (process.platform === 'win32') {
  execFileSync(
    'powershell',
    ['-NoProfile', '-Command', `Compress-Archive -Path '${stageDir}' -DestinationPath '${zipPath}' -Force`],
    { stdio: 'inherit' },
  );
} else {
  execFileSync('zip', ['-rq', path.basename(zipPath), name], { cwd: distDir, stdio: 'inherit' });
}
console.log(`portable folder: ${stageDir}`);
console.log(`portable zip:    ${zipPath} (${(fs.statSync(zipPath).size / 1024 / 1024).toFixed(2)} MiB)`);
