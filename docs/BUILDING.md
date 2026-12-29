# 构建与发布

发布脚本位于 `scripts/release/`，应用图标位于 `src-tauri/icons/`，可用 `python3 scripts/generate-icons.py` 重新生成。

## 测试

```bash
npm test             # = cargo test --manifest-path src-tauri/Cargo.toml
```

覆盖：OpenAI Chat / OpenAI Responses / Anthropic Messages / Gemini 请求与 SSE/JSON 翻译、工具调用双向转换、请求 URL 解析（版本路径不重复、完整 URL、Gemini 原生端点、模型发现候选）、自定义 Headers/额外参数开关与保留字段保护、推理强度与 Anthropic 思考预算、预设目录结构、模型目录解析（`Recommended` 分组与同名显示名去重）、SQLite 模型表迁移/CRUD/复制/密钥保留/严格校验、调用记录与清理缓存、集成标记、protobuf Topic 编码、JSONC 解析。

## 打包（多系统版本）

支持 **macOS（Apple Silicon / Intel 单架构）**、**Windows（x64 / ARM64 便携版）**、**Linux（x64 / ARM64 的 AppImage、deb、rpm 与便携 tar.gz）**。所有最终产物统一输出到仓库根目录的 `dist/`（`src-tauri/target/` 仅保留编译中间目录）：

| 系统 | 架构 | 命令 | 产物 |
| --- | --- | --- | --- |
| macOS | Apple Silicon | `npm run dist:mac:arm64` | `dist/antigravity-byok_<版本>_macos-arm64.dmg`（及 `dist/antigravity-byok_<版本>_macos-arm64.app`） |
| macOS | Intel | `npm run dist:mac:x64` | `dist/antigravity-byok_<版本>_macos-x64.dmg`（及 `dist/antigravity-byok_<版本>_macos-x64.app`） |
| macOS | 当前主机 | `npm run dist:mac` | `dist/antigravity-byok_<版本>_<arch>.dmg`（及同名 `.app`） |
| Windows | x64 | `npm run dist:win`（Windows）/ `npm run dist:win:cross`（macOS 交叉） | `dist/antigravity-byok_<版本>_windows-x64-portable.zip` |
| Windows | ARM64 | `npm run dist:win:arm64`（Windows ARM64 或带 ARM64 MSVC 工具链的 Windows） | `dist/antigravity-byok_<版本>_windows-arm64-portable.zip` |
| Linux | x64 / ARM64 | `npm run dist:linux`（Linux） | `dist/antigravity-byok_<版本>_linux-<arch>.AppImage` / `.deb` / `.rpm` 与 `dist/antigravity-byok_<版本>_linux-<arch>-portable.tar.gz` |
| 当前宿主全部 | — | `npm run dist:all` | macOS 上构建 arm64 / x64 与 Windows x64 交叉；Linux 上构建全部 Linux 包；并写入 `dist/SHA256SUMS.txt` |

前置条件：

- 通用：Rust stable + Node.js 20+，先执行 `npm install`。
- macOS：Xcode Command Line Tools；构建 arm64 / x64 分别需 `rustup target add aarch64-apple-darwin x86_64-apple-darwin`。
- Windows x64 交叉（在 macOS 上）：`rustup target add x86_64-pc-windows-gnu`、`brew install mingw-w64`；`.cargo/config.toml` 已配置链接器。
- Windows 原生：Visual Studio Build Tools（C++ 桌面开发）与 WebView2 Runtime；ARM64 需 `rustup target add aarch64-pc-windows-msvc`。
- Linux：`libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev patchelf rpm`。Tauri 在 Linux 上的 WebKitGTK 依赖无法从 macOS 交叉编译，请在 Linux 主机或 CI 中构建。

Windows 版是 **便携版（免安装）**：`dist/antigravity-byok_<版本>_windows-x64-portable.zip` 解压后直接双击 `antigravity-byok.exe` 即可运行，无需额外的 `WebView2Loader.dll`（MSVC 原生 / ARM64 与 GNU x64 交叉版均已静态链接 WebView2 Loader；GNU 交叉版由 `src-tauri/build.rs` 与 `src-tauri/win-shims/` 提供 MSVC 运行时兼容 shim），不写注册表、不创建开始菜单，删除文件夹即卸载。系统需自带 WebView2 Runtime（Windows 10/11 通常已内置）。

Linux 便携版解压后运行 `./antigravity-byok`，同目录附带 `antigravity-byok.desktop` 与图标，可按 `README.txt` 安装到应用菜单。AppImage / deb / rpm 由 Tauri 生成，声明依赖 `libwebkit2gtk-4.1-0`、`libgtk-3-0`（RPM 为 `webkit2gtk4.1`、`gtk3`）。

仓库自带 `.github/workflows/build.yml`：推送 `v*` tag 或手动触发时，并行构建 macOS arm64 / x64、Windows x64 / ARM64、Linux x64 / ARM64 并上传产物；推送 tag 时自动创建 GitHub Release 并附加全部安装包（Windows ARM64 与 Linux ARM64 使用 GitHub 面向公开仓库提供的 ARM64 托管 runner，私有仓库可删去对应矩阵项或改用自托管 runner）。图标可用 `python3 scripts/generate-icons.py` 重新生成。

> 说明：macOS 产物使用 ad-hoc 签名（`signingIdentity: "-"`）但未经 Apple 公证；对下载后的 App 请右键打开或在「系统设置 → 隐私与安全性」放行，必要时执行 `xattr -dr com.apple.quarantine /Applications/antigravity-byok.app`。Windows 与 Linux 产物未经代码签名，首次运行可能分别出现 SmartScreen /「未知发布者」提示；Windows 便携版需在 Windows 10/11（x64）或 Windows 11 ARM64 上运行，Linux 版需 glibc 2.35+（Ubuntu 22.04+ / Debian 12+ / Fedora 36+）。仓库的 Windows x64 交叉产物已在 Windows 11 虚拟机中用 Antigravity App 2.43.0 完成端到端冒烟验证（接入、启动与还原）；发布前建议仍在本机各平台确认。

## 分支与发布流程

- `dev`：日常开发分支；功能完成后合并到 `main`。
- `main`：稳定分支；更新版本号并推送 `vX.Y.Z` tag 后，GitHub Actions 自动构建并发布 GitHub Release。
- `.github/workflows/ci.yml` 会在 push `dev`/`main` 以及 Pull Request 到 `main` 时执行测试。

详见 [CONTRIBUTING.md](../CONTRIBUTING.md)。
