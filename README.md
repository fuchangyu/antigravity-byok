<div align="center">

<img src="src-tauri/icons/icon.png" width="96" alt="antigravity-byok logo" />

# antigravity-byok

**用你自己的模型跑 Google Antigravity。**

Google Antigravity IDE / App / CLI 三端本地 BYOK 桌面网关 —— 一键接入 DeepSeek、Kimi、智谱 GLM、Claude、Gemini、OpenAI、OpenRouter、Ollama 或任意 OpenAI / Anthropic / Gemini 兼容服务，随时一键还原。

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/fuchangyu/antigravity-byok?sort=semver)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![CI](https://github.com/fuchangyu/antigravity-byok/actions/workflows/ci.yml/badge.svg)](https://github.com/fuchangyu/antigravity-byok/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey)](#下载)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](CONTRIBUTING.md)
[![GitHub stars](https://img.shields.io/github/stars/fuchangyu/antigravity-byok?style=social)](https://github.com/fuchangyu/antigravity-byok/stargazers)

[简体中文](README.md) | [English](README_EN.md)

[下载](#下载) · [为什么选它](#为什么选-antigravity-byok) · [功能特性](#功能特性) · [软件截图](#软件截图) · [常见问题](#常见问题) · [文档与构建](#文档与构建)

</div>

> [!NOTE]
> 本项目与 Google 无关联，是独立实现；不修改 Antigravity 安装包。你配置的模型服务商可能收费，请自行确认 Antigravity 及上游服务商的使用条款。

## 下载

[![macOS](https://img.shields.io/badge/macOS-Download%20DMG-000000?logo=apple&logoColor=white)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![Windows](https://img.shields.io/badge/Windows-Download%20Portable%20ZIP-0078D4?logo=windows&logoColor=white)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![Linux](https://img.shields.io/badge/Linux-Download%20AppImage%20%2F%20deb%20%2F%20rpm-FCC624?logo=linux&logoColor=black)](https://github.com/fuchangyu/antigravity-byok/releases/latest)

- **macOS**：Apple Silicon（arm64）/ Intel（x64）单架构 DMG（最低 macOS 11）
- **Windows**：x64 / ARM64 免安装便携版 ZIP（Windows 10/11，需 WebView2 Runtime）
- **Linux**：x64 / ARM64 AppImage、deb、rpm 与便携 tar.gz（glibc 2.35+）

> macOS 安装包使用 ad-hoc 签名但未经过 Apple 公证，首次打开若提示无法验证开发者，请右键选择「打开」或在「系统设置 → 隐私与安全性」中放行；如提示「已损坏」，可执行 `xattr -dr com.apple.quarantine /Applications/antigravity-byok.app`。Windows 可能出现 SmartScreen 提示，选择「更多信息 → 仍要运行」即可。

## 为什么选 antigravity-byok

| 你关心的问题 | antigravity-byok 的做法 |
| --- | --- |
| **三种 Antigravity 客户端都要能接** | IDE、App、CLI 自动检测，控制台一键写入网关地址与凭据；接入前自动备份，一键还原 |
| **我用的服务商都能接** | 内置 DeepSeek、Kimi、智谱 GLM、火山引擎方舟、MiniMax、OpenAI、Anthropic、Gemini、OpenRouter、Ollama 预设，也支持任意兼容服务 |
| **不想手改 JSON / 不会排错** | 图形化模型配置：协议自动解析、获取上游模型、测试连接并显示生成速度、批量测试、拖拽排序 |
| **担心 API Key 和聊天记录泄露** | 网关只监听 `127.0.0.1`；模型配置、API Key 与调用记录保存在 ChaCha20-Poly1305 加密的本地 SQLite 中，界面只显示掩码 |
| **想知道模型花了多少 Token、快不快** | 数据概览、调用明细、首字延迟、Token 消耗、成功率，详细模式可查看每次调用的输入与输出 |
| **桌面原生体验** | Rust + Tauri v2，常驻内存约 27 MB；Apple HIG 风格控制台，支持浅色 / 深色主题与开机自启；Windows 支持系统托盘 |

> 以上为项目自身能力说明；不同方案各有取舍，请按自己的需求选择。

## 软件截图

| 数据概览 | 模型配置 |
| --- | --- |
| ![数据概览](docs/images/dashboard.png) | ![模型配置](docs/images/models.png) |

![端接入](docs/images/integration.png)

## 功能特性

- **三端统一接入**：自动检测本机 Antigravity IDE / App / CLI，一键写入本地网关地址与接入凭据；支持启动、终止、重启与还原原始配置。
- **自定义模型**：支持 OpenAI Chat Completions、OpenAI Responses、Anthropic Messages、Gemini `generateContent` 四种协议；内置 DeepSeek、Kimi、智谱 GLM、火山引擎方舟、MiniMax、OpenAI、Anthropic、Gemini、OpenRouter、Ollama 预设。
- **模型配置体验**：上下文与最大输出均支持 `256K`、`1M` 等单位并自动换算，默认 `1M` 上下文与 `128K` 最大输出；支持完整 URL、协议自动解析、上游模型发现、连接测试（显示生成速度）、复制 / 启停 / 删除、分组展示、拖拽或键盘排序、批量测试与取消。
- **本地协议网关**：实现 Anthropic / OpenAI / Gemini 与 Cloud Code 请求及 SSE 流式的双向转换；支持工具调用、思考 / 推理强度、Anthropic 思考预算、图片输入、自定义 Headers 与额外请求参数。
- **Apple HIG 风格控制台**：主题支持跟随系统、浅色与深色模式，包含数据概览、调用明细、模型配置、三端接入与系统设置；调用记录与模型配置保存在本地加密 SQLite，API Key 仅保存在后端并以掩码展示。
- **开机自启**：系统设置中可一键开启 / 关闭开机自启（macOS LaunchAgent、Windows 当前用户启动项、Linux XDG autostart）。
- **详细模式与调用详情**：系统设置可开启「详细模式」，记录每次调用的输入与输出数据；在「调用详细」中点击任意记录即可查看完整输入、输出与耗时 / Token 信息。
- **配置导入导出**：支持将模型配置与系统设置导出为 JSON，也可导入恢复；支持「合并（保留现有模型）」与「覆盖（清空现有模型）」两种方式。
- **本地数据加密**：SQLite 数据库整库使用 ChaCha20-Poly1305 加密，首次启动动态生成唯一的 256 位随机密钥；详见下方「数据安全与本地加密」。
- **系统托盘（Windows）**：支持最小化到托盘、关闭行为选择、静默启动与托盘菜单退出。
- **透明可逆**：接入前自动备份原始配置，可在控制台一键还原；所有最终产物统一输出到 `dist/`。

## 数据安全与本地加密

- **SQLite 整库加密**：本地 `byok.db` 不保存明文 SQLite / WAL 文件。首次启动会在数据目录动态生成唯一的 256 位随机密钥并写入 `byok.key`，之后运行期间的数据库只存在于内存中，每次写入都会用 ChaCha20-Poly1305 加密并以原子替换方式落盘。磁盘上的 `byok.db` 只包含密文，无法直接读取模型配置、API Key 或调用内容。旧版明文数据库会在首次启动时自动迁移为加密格式。
- **密钥保护**：`byok.key` 与 `byok.db` 在 Unix 系统上权限为 `0600`（仅当前用户可读）。密钥与数据库位于同一数据目录，用于防止数据库文件被直接查看或单独拷贝时泄露明文；若设备或系统账号可能被他人控制，建议同时启用系统磁盘加密（FileVault / BitLocker 等）并保护系统账号。
- **API Key 与调用内容**：API Key 仅在后端保存，控制台列表只返回 `••••abcd` 掩码；详细模式默认关闭，开启后才记录输入与输出（单字段上限 512 KB，随数据库一并加密），可随时关闭或在「系统设置 → 数据与存储」清理调用记录。
- **本地回环**：网关仅监听 `127.0.0.1`，并校验 Host 头，仅接受本机请求。
- **导出提醒**：配置导出文件包含模型 API Key 明文，仅用于本地备份或迁移，请妥善保管，不要上传到公共位置。

## 基本操作教学

### 1. 安装并启动

- **macOS**：打开 DMG，将 `antigravity-byok.app` 拖入「应用程序」后启动。
- **Windows**：解压便携版 ZIP，双击 `antigravity-byok.exe`。
- **Linux**：使用 AppImage / deb / rpm，或解压便携 tar.gz 后运行 `./antigravity-byok`。

启动后会自动打开本地控制台；也可以直接运行 `npm run gateway`，再访问 `http://127.0.0.1:8321/`。

### 2. 添加模型

1. 打开左侧 **模型配置**，点击 **添加模型**。
2. 选择预设服务商，或选择「自定义」并填写服务地址、协议、API Key 与模型 ID。
3. 上下文与最大输出可直接输入 `128K`、`256K`、`1M` 等，保存后按相同单位回显；例如 `256K` 会换算为 `262144` Token。默认值为上下文 `1M`、最大输出 `128K`。
4. 点击 **测试连接** 查看生成速度，失败时仅显示「失败」，然后保存。
5. 在列表中可继续测试、编辑、复制、启停或删除模型；拖动左侧手柄或聚焦后按 `↑` / `↓` 可调整顺序。

### 3. 接入 Antigravity

1. 在左侧选择 **Antigravity IDE**、**Antigravity App** 或 **Antigravity CLI**。
2. 先完全退出对应客户端，点击 **一键接入**。
3. 点击 **启动应用**（IDE / App）或 **生成启动脚本**（CLI）；应用运行中会显示 **终止应用** 与 **重启应用**。
4. CLI 可通过生成的启动脚本运行：

   ```bash
   ~/.antigravity-byok/bin/antigravity-byok-cli new-conversation --model=<模型目录ID> "hello"
   ```

5. 如需恢复原始配置，先终止对应客户端，再点击 **还原**。

### 4. 查看数据与维护

- **数据概览 / 调用明细**：查看调用量、Token 消耗、成功率与每次调用的首字延迟、耗时和错误信息。开启「详细模式」后，在「调用详细」中点击任意记录或「查看」即可查看该次调用的输入与输出数据。
- **系统设置**：查看网关版本、数据目录、证书目录与数据库大小；可切换主题（跟随系统 / 浅色 / 深色）、开启 / 关闭开机自启与详细模式，或清理调用缓存并压缩 SQLite 数据库。
- **配置导入导出**：在「系统设置 → 配置导入导出」中点击「导出」保存模型与系统设置；点击「导入」选择之前导出的 JSON 文件，并选择「合并」或「覆盖」方式。导出文件包含 API Key 明文，请妥善保管。
- 数据默认保存在 `~/.antigravity-byok/`，可通过环境变量 `BYOK_DATA_DIR` 修改；端口默认 `8321`，可通过 `PORT` 修改。

## 常见问题

<details>
<summary><b>会把我的 API Key、提示词或对话上传到任何地方吗？</b></summary>

不会。本项目不提供任何中转服务器：网关只监听 `127.0.0.1`，请求直接发往你自己配置的模型服务商。模型配置、API Key 与调用记录保存在本地加密数据库；详细模式默认关闭，只有你主动开启后才会记录输入与输出。
</details>

<details>
<summary><b>使用它会导致 Antigravity 账号异常吗？</b></summary>

本项目与 Google 无关联，也不修改 Antigravity 安装包，只按客户端原有方式写入本地网关配置，并在接入前自动备份、可随时还原。但它并非 Google 官方支持的功能，请自行评估并遵守 Antigravity 及上游模型服务商的使用条款。
</details>

<details>
<summary><b>和手动改配置文件 / 纯命令行代理相比有什么不同？</b></summary>

除了本地协议网关，它还提供图形化模型管理、连接速度测试、三端一键接入与还原、调用明细与 Token 统计，以及整库加密的本地存储。不想记配置字段、同时用多个客户端或需要随时切回官方模型时会更省事。
</details>

<details>
<summary><b>收费吗？</b></summary>

本项目基于 MIT 协议免费开源。你使用的第三方模型服务可能收费，费用由对应服务商收取，与本项目无关。
</details>

<details>
<summary><b>如何还原或彻底卸载？</b></summary>

先在对应客户端页面终止应用，再点击 **还原** 恢复原始配置；随后退出 antigravity-byok（如开启开机自启，请先在系统设置中关闭）。需要彻底清理时，删除应用本体与数据目录 `~/.antigravity-byok/` 即可。数据目录里包含你的模型配置与 API Key，删除前请确认不再需要。
</details>

<details>
<summary><b>macOS 提示「无法验证开发者」或「已损坏」怎么办？</b></summary>

安装包为 ad-hoc 签名、未经 Apple 公证：提示无法验证时右键选择「打开」，或到「系统设置 → 隐私与安全性」放行；提示已损坏时执行 `xattr -dr com.apple.quarantine /Applications/antigravity-byok.app`。Windows 的 SmartScreen 提示可点击「更多信息 → 仍要运行」。
</details>

## 性能测试

测试环境：Apple M3（arm64）、macOS 26.6.2、Rust release 构建、Node.js v24.18.1。使用本地零延迟 Mock OpenAI 兼容上游（返回 32 个 SSE chunk），通过 `POST /v1internal:streamGenerateContent?alt=sse` 进行完整流式协议转换与转发，预热后统计：

| 并发 | 请求数 | 成功率 | 吞吐 | P50 | P95 | P99 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 300 | 100% | 404 req/s | 2.1 ms | 4.4 ms | 5.7 ms |
| 16 | 1,200 | 100% | 6,697 req/s | 2.0 ms | 4.6 ms | 6.5 ms |

网关进程常驻内存（RSS）约 **27 MB**。该结果反映本地协议转换与转发开销，不代表真实模型服务的响应延迟；可用以下命令复现：

```bash
cargo build --manifest-path src-tauri/Cargo.toml --release --bin gateway --features gateway-bin
node scripts/benchmark/gateway-bench.mjs
```

## 文档与构建

- [使用说明](docs/USAGE.md)：快速开始、模型配置与 Windows 托盘说明
- [架构说明](docs/ARCHITECTURE.md)：三端接入、调用链路、模块职责与已知边界
- [构建与发布](docs/BUILDING.md)：测试、多平台打包与 GitHub Actions 发布
- [贡献指南](CONTRIBUTING.md)：开发分支、合并与发布流程

```bash
npm install          # 安装 @tauri-apps/cli
npm run dev          # 开发模式运行桌面应用
npm test             # Rust 单元测试与集成测试
npm run dist:all     # 构建当前宿主可产出的全部平台产物
```

## 参与贡献

欢迎提交 Issue 反馈问题、提出建议，或直接提交 Pull Request。开始之前请先阅读 [贡献指南](CONTRIBUTING.md)。

- 遇到 Bug 或有功能建议：[提交 Issue](https://github.com/fuchangyu/antigravity-byok/issues)
- 如果这个项目帮你用上了更顺手的模型，欢迎点一个 ⭐ **Star**，让更多人发现它。

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
