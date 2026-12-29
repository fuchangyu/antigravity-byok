# antigravity-byok

[简体中文](README.md) | [English](README_EN.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/fuchangyu/antigravity-byok)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey)](#下载)

**Antigravity 三端本地 BYOK 桌面网关**：使用 Rust（Tauri v2）构建，为 Antigravity IDE、Antigravity App 与 Antigravity CLI 提供本地模型网关，将模型请求转发到你自己的 OpenAI Chat Completions / Responses、Anthropic Messages 或 Gemini `generateContent` 兼容服务。

> 本项目与 Google 无关联；你配置的模型服务商可能收费，请自行确认 Antigravity 及上游服务商的使用条款。

## 下载

点击下方链接前往 GitHub Releases 下载最新版本：

[![macOS](https://img.shields.io/badge/macOS-Download%20DMG-000000?logo=apple&logoColor=white)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![Windows](https://img.shields.io/badge/Windows-Download%20Portable%20ZIP-0078D4?logo=windows&logoColor=white)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![Linux](https://img.shields.io/badge/Linux-Download%20AppImage%20%2F%20deb%20%2F%20rpm-FCC624?logo=linux&logoColor=black)](https://github.com/fuchangyu/antigravity-byok/releases/latest)

- **macOS**：Apple Silicon（arm64）/ Intel（x64）单架构 DMG（最低 macOS 11）
- **Windows**：x64 / ARM64 免安装便携版 ZIP（Windows 10/11，需 WebView2 Runtime）
- **Linux**：x64 / ARM64 AppImage、deb、rpm 与便携 tar.gz（glibc 2.35+）

> macOS 安装包使用 ad-hoc 签名但未经过 Apple 公证，首次打开若提示无法验证开发者，请右键选择「打开」或在「系统设置 → 隐私与安全性」中放行；如提示「已损坏」，可执行 `xattr -dr com.apple.quarantine /Applications/antigravity-byok.app`。Windows 可能出现 SmartScreen 提示。

## 软件截图

| 数据概览 | 模型配置 |
| --- | --- |
| ![数据概览](docs/images/dashboard.png) | ![模型配置](docs/images/models.png) |

![端接入](docs/images/integration.png)

## 功能特性

- **三端统一接入**：自动检测本机 Antigravity IDE / App / CLI，一键写入本地网关地址与接入凭据；支持启动、终止、重启与还原原始配置。
- **自定义模型**：支持 OpenAI Chat Completions、OpenAI Responses、Anthropic Messages、Gemini `generateContent` 四种协议；内置 DeepSeek、Kimi、智谱 GLM、火山引擎方舟、MiniMax、OpenAI、Anthropic、Gemini、OpenRouter、Ollama 预设。
- **模型配置体验**：上下文支持 `256K`、`1M` 等单位并自动换算；支持完整 URL、协议自动解析、上游模型发现、连接测试（显示生成速度）、复制 / 启停 / 删除、分组展示、拖拽或键盘排序、批量测试与取消。
- **本地协议网关**：实现 Anthropic / OpenAI / Gemini 与 Cloud Code 请求及 SSE 流式的双向转换；支持工具调用、思考 / 推理强度、Anthropic 思考预算、图片输入、自定义 Headers 与额外请求参数。
- **Apple HIG 风格控制台**：深色 / 浅色自适应，包含数据概览、调用明细、模型配置、三端接入与系统设置；调用记录与模型配置保存在本地 SQLite，API Key 仅保存在后端并以掩码展示。
- **系统托盘（Windows）**：支持最小化到托盘、关闭行为选择、静默启动与托盘菜单退出。
- **透明可逆**：接入前自动备份原始配置，可在控制台一键还原；所有最终产物统一输出到 `dist/`。

## 基本操作教学

### 1. 安装并启动

- **macOS**：打开 DMG，将 `antigravity-byok.app` 拖入「应用程序」后启动。
- **Windows**：解压便携版 ZIP，双击 `antigravity-byok.exe`。
- **Linux**：使用 AppImage / deb / rpm，或解压便携 tar.gz 后运行 `./antigravity-byok`。

启动后会自动打开本地控制台；也可以直接运行 `npm run gateway`，再访问 `http://127.0.0.1:8321/`。

### 2. 添加模型

1. 打开左侧 **模型配置**，点击 **添加模型**。
2. 选择预设服务商，或选择「自定义」并填写服务地址、协议、API Key 与模型 ID。
3. 上下文可直接输入 `128K`、`256K`、`1M` 等，保存后按相同单位回显；例如 `256K` 会换算为 `262144` Token。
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

- **数据概览 / 调用明细**：查看调用量、Token 消耗、成功率与每次调用的首字延迟、耗时和错误信息。
- **系统设置**：查看网关版本、数据目录、证书目录与数据库大小；可一键清理调用缓存并压缩 SQLite 数据库。
- 数据默认保存在 `~/.antigravity-byok/`，可通过环境变量 `BYOK_DATA_DIR` 修改；端口默认 `8321`，可通过 `PORT` 修改。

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

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
