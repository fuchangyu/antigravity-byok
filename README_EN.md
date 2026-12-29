# antigravity-byok

[简体中文](README.md) | English

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/fuchangyu/antigravity-byok)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey)](#download)

**A local BYOK desktop gateway for Antigravity IDE, App, and CLI.** Built with Rust and Tauri v2, it runs a local model gateway that routes requests to your own OpenAI Chat Completions / Responses, Anthropic Messages, or Gemini `generateContent`-compatible providers.

> This project is an independent implementation and is not affiliated with Google. Your configured model providers may charge fees; please review the terms of Antigravity and your upstream providers.

## Download

Click a platform button to download the latest release from GitHub Releases:

[![macOS](https://img.shields.io/badge/macOS-Download%20DMG-000000?logo=apple&logoColor=white)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![Windows](https://img.shields.io/badge/Windows-Download%20Portable%20ZIP-0078D4?logo=windows&logoColor=white)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![Linux](https://img.shields.io/badge/Linux-Download%20AppImage%20%2F%20deb%20%2F%20rpm-FCC624?logo=linux&logoColor=black)](https://github.com/fuchangyu/antigravity-byok/releases/latest)

- **macOS**: Separate Apple Silicon (arm64) / Intel (x64) DMGs (macOS 11+)
- **Windows**: x64 / ARM64 portable ZIP (Windows 10/11, WebView2 Runtime required)
- **Linux**: x64 / ARM64 AppImage, deb, rpm, and portable tar.gz (glibc 2.35+)

> macOS builds are ad-hoc signed but not notarized by Apple. On first launch, right-click Open or allow it in System Settings → Privacy & Security. If macOS reports the app is damaged, run `xattr -dr com.apple.quarantine /Applications/antigravity-byok.app`. Windows may show a SmartScreen prompt.

## Screenshots

| Dashboard | Model Configuration |
| --- | --- |
| ![Dashboard](docs/images/dashboard.png) | ![Models](docs/images/models.png) |

![Integration](docs/images/integration.png)

## Features

- **One integration flow for all three clients**: Detects Antigravity IDE / App / CLI locally and writes the local gateway URL and access credentials in one click; supports launch, terminate, restart, and restoring the original configuration.
- **Bring your own models**: Supports OpenAI Chat Completions, OpenAI Responses, Anthropic Messages, and Gemini `generateContent`; includes presets for DeepSeek, Kimi, Zhipu GLM, Volcengine Ark, MiniMax, OpenAI, Anthropic, Gemini, OpenRouter, and Ollama.
- **Model configuration experience**: Context size accepts `256K`, `1M`, and similar units with automatic conversion; supports full URLs, protocol auto-detection, upstream model discovery, connectivity tests with tokens/s readout, duplicate / enable / disable / delete, grouping, drag-and-drop or keyboard reordering, and batch tests with cancellation.
- **Local protocol gateway**: Two-way translation between Anthropic / OpenAI / Gemini and Cloud Code requests and SSE streams; supports tool calls, thinking / reasoning effort, Anthropic thinking budgets, image input, custom headers, and extra request parameters.
- **Apple HIG-style console**: Adaptive dark / light themes with dashboard, call details, model configuration, client integration, and system settings. Call history and models are stored in local SQLite; API keys remain on the backend and are only exposed as masked values.
- **Windows system tray**: Minimize to tray, configurable close behavior, silent startup, and quit from the tray menu.
- **Reversible and transparent**: Original configurations are backed up before integration and can be restored in one click; all release artifacts are collected in `dist/`.

## Getting Started

### 1. Install and launch

- **macOS**: Open the DMG, drag `antigravity-byok.app` to Applications, then launch it.
- **Windows**: Extract the portable ZIP and run `antigravity-byok.exe`.
- **Linux**: Use AppImage / deb / rpm, or extract the portable tar.gz and run `./antigravity-byok`.

The local console opens automatically. You can also run `npm run gateway` and visit `http://127.0.0.1:8321/`.

### 2. Add a model

1. Open **模型配置 (Model Configuration)** in the sidebar and click **添加模型 (Add Model)**.
2. Pick a provider preset, or choose Custom and fill in the base URL, API format, API key, and model ID.
3. Enter the context window as `128K`, `256K`, `1M`, etc. It is stored as tokens and displayed back in the same unit (`256K` → `262144`).
4. Click **测试连接 (Test Connection)** to check generation speed; failures are shown simply as a failure state, then save.
5. In the list you can test, edit, duplicate, enable/disable, or delete models. Drag the left handle or focus it and press `↑` / `↓` to reorder.

### 3. Integrate Antigravity

1. Select **Antigravity IDE**, **Antigravity App**, or **Antigravity CLI** in the sidebar.
2. Fully quit the target client, then click **一键接入 (One-click Integrate)**.
3. Click **启动应用 (Launch App)** for IDE/App, or **生成启动脚本 (Generate Launch Script)** for CLI. While running, **终止应用 (Terminate)** and **重启应用 (Restart)** are available.
4. Run the CLI through the generated launcher script:

   ```bash
   ~/.antigravity-byok/bin/antigravity-byok-cli new-conversation --model=<model-catalog-id> "hello"
   ```

5. To restore the original configuration, terminate the client first and click **还原 (Restore)**.

### 4. Monitor and maintain

- **Dashboard / Call Details**: Inspect request volume, token usage, success rate, time-to-first-token, duration, and errors.
- **System Settings**: View the gateway version, data directory, certificate directory, and database size; clear call history and compact the SQLite database in one click.
- Data is stored in `~/.antigravity-byok/` by default (override with `BYOK_DATA_DIR`). The gateway listens on port `8321` by default (override with `PORT`).

## Performance

Environment: Apple M3 (arm64), macOS 26.6.2, Rust release build, Node.js v24.18.1. A local zero-latency mock OpenAI-compatible upstream returning 32 SSE chunks was used with `POST /v1internal:streamGenerateContent?alt=sse`, exercising full streaming translation and forwarding after warm-up:

| Concurrency | Requests | Success | Throughput | P50 | P95 | P99 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 300 | 100% | 404 req/s | 2.1 ms | 4.4 ms | 5.7 ms |
| 16 | 1,200 | 100% | 6,697 req/s | 2.0 ms | 4.6 ms | 6.5 ms |

Resident memory (RSS) of the gateway process is about **27 MB**. These numbers measure local translation and forwarding overhead, not real model latency. Reproduce with:

```bash
cargo build --manifest-path src-tauri/Cargo.toml --release --bin gateway --features gateway-bin
node scripts/benchmark/gateway-bench.mjs
```

## Documentation and Build

Detailed reference docs are available in Chinese:

- [Usage](docs/USAGE.md) — quick start, model configuration, and Windows tray behavior
- [Architecture](docs/ARCHITECTURE.md) — client integration, request flow, modules, and known limits
- [Building and Release](docs/BUILDING.md) — tests, multi-platform packaging, and GitHub Actions
- [Contributing Guide](CONTRIBUTING.md) (Chinese) — development branch, merge, and release workflow

```bash
npm install          # installs @tauri-apps/cli
npm run dev          # run the desktop app in development
npm test             # Rust unit and integration tests
npm run dist:all     # build all artifacts supported on the current host
```

## License

Licensed under the [MIT License](LICENSE).
