<div align="center">

<img src="src-tauri/icons/icon.png" width="96" alt="antigravity-byok logo" />

# antigravity-byok

**Bring your own model to Google Antigravity.**

A local BYOK desktop gateway for Google Antigravity IDE, App, and CLI — connect DeepSeek, Kimi, Zhipu GLM, Claude, Gemini, OpenAI, OpenRouter, Ollama, or any OpenAI / Anthropic / Gemini-compatible API in one click, and restore the original setup just as easily.

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/fuchangyu/antigravity-byok?sort=semver)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![CI](https://github.com/fuchangyu/antigravity-byok/actions/workflows/ci.yml/badge.svg)](https://github.com/fuchangyu/antigravity-byok/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey)](#download)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](CONTRIBUTING.md)
[![GitHub stars](https://img.shields.io/github/stars/fuchangyu/antigravity-byok?style=social)](https://github.com/fuchangyu/antigravity-byok/stargazers)

[简体中文](README.md) | English

[Download](#download) · [Why this project](#why-antigravity-byok) · [Features](#features) · [Screenshots](#screenshots) · [FAQ](#faq) · [Docs & Build](#documentation-and-build)

</div>

> [!NOTE]
> This project is an independent implementation and is not affiliated with Google. It does not patch Antigravity. Your configured model providers may charge fees; please review the terms of Antigravity and your upstream providers.

## Download

[![macOS](https://img.shields.io/badge/macOS-Download%20DMG-000000?logo=apple&logoColor=white)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![Windows](https://img.shields.io/badge/Windows-Download%20Portable%20ZIP-0078D4?logo=windows&logoColor=white)](https://github.com/fuchangyu/antigravity-byok/releases/latest)
[![Linux](https://img.shields.io/badge/Linux-Download%20AppImage%20%2F%20deb%20%2F%20rpm-FCC624?logo=linux&logoColor=black)](https://github.com/fuchangyu/antigravity-byok/releases/latest)

- **macOS**: Separate Apple Silicon (arm64) / Intel (x64) DMGs (macOS 11+)
- **Windows**: x64 / ARM64 portable ZIP (Windows 10/11, WebView2 Runtime required)
- **Linux**: x64 / ARM64 AppImage, deb, rpm, and portable tar.gz (glibc 2.35+)

> macOS builds are ad-hoc signed but not notarized by Apple. On first launch, right-click Open or allow it in System Settings → Privacy & Security. If macOS reports the app is damaged, run `xattr -dr com.apple.quarantine /Applications/antigravity-byok.app`. Windows may show a SmartScreen prompt — click More info → Run anyway.

## Why antigravity-byok

| What you care about | How antigravity-byok handles it |
| --- | --- |
| **All three Antigravity clients** | Auto-detects IDE, App, and CLI; writes the local gateway URL and credentials in one click; backs up the original config and restores it in one click |
| **Your provider works** | Presets for DeepSeek, Kimi, Zhipu GLM, Volcengine Ark, MiniMax, OpenAI, Anthropic, Gemini, OpenRouter, and Ollama — plus any compatible endpoint |
| **No hand-editing JSON** | Visual model setup: protocol auto-detection, upstream model discovery, connection tests with tokens/s, batch tests, and drag-and-drop ordering |
| **API keys and chat history stay private** | Gateway listens on `127.0.0.1` only; models, API keys, and call history live in a ChaCha20-Poly1305-encrypted local SQLite database, with keys only shown masked |
| **See token usage and speed** | Dashboard, call details, time-to-first-token, token usage, success rate, and an optional Detailed Mode with full inputs and outputs per call |
| **Native desktop experience** | Rust + Tauri v2, ~27 MB resident memory; Apple HIG-style console with light/dark themes and launch at login; Windows system tray |

> These are capabilities of this project. Every tool has trade-offs — choose what fits your workflow.

## Screenshots

| Dashboard | Model Configuration |
| --- | --- |
| ![Dashboard](docs/images/dashboard.png) | ![Models](docs/images/models.png) |

![Integration](docs/images/integration.png)

## Features

- **One integration flow for all three clients**: Detects Antigravity IDE / App / CLI locally and writes the local gateway URL and access credentials in one click; supports launch, terminate, restart, and restoring the original configuration.
- **Bring your own models**: Supports OpenAI Chat Completions, OpenAI Responses, Anthropic Messages, and Gemini `generateContent`; includes presets for DeepSeek, Kimi, Zhipu GLM, Volcengine Ark, MiniMax, OpenAI, Anthropic, Gemini, OpenRouter, and Ollama.
- **Model configuration experience**: Both context size and max output accept `256K`, `1M`, and similar units with automatic conversion; defaults are `1M` context and `128K` max output. Supports full URLs, protocol auto-detection, upstream model discovery, connectivity tests with tokens/s readout, duplicate / enable / disable / delete, grouping, drag-and-drop or keyboard reordering, and batch tests with cancellation.
- **Local protocol gateway**: Two-way translation between Anthropic / OpenAI / Gemini and Cloud Code requests and SSE streams; supports tool calls, thinking / reasoning effort, Anthropic thinking budgets, image input, custom headers, and extra request parameters.
- **Apple HIG-style console**: Theme supports Follow System, Light, and Dark modes, with dashboard, call details, model configuration, client integration, and system settings. Call history and models are stored in an encrypted local SQLite database; API keys remain on the backend and are only exposed as masked values.
- **Launch at login**: Toggle startup on login from System Settings (macOS LaunchAgent, Windows current-user Run key, Linux XDG autostart).
- **Detailed mode and call details**: Enable Detailed Mode in System Settings to record each call's input and output; click any call in Call Details to inspect the full input, output, timing, and token usage.
- **Configuration import / export**: Export model and system settings as JSON and restore them later; import supports Merge (keep existing models) and Replace (clear existing models first).
- **Local data encryption**: The entire SQLite database is encrypted with ChaCha20-Poly1305 using a unique random 256-bit key generated on first launch; see "Data Security and Local Encryption" below.
- **Windows system tray**: Minimize to tray, configurable close behavior, silent startup, and quit from the tray menu.
- **Reversible and transparent**: Original configurations are backed up before integration and can be restored in one click; all release artifacts are collected in `dist/`.

## Data Security and Local Encryption

- **Full-database encryption**: The local `byok.db` never stores a plaintext SQLite or WAL file. On first launch, a unique random 256-bit key is generated in the data directory as `byok.key`. While running, the database exists only in memory, and every write is encrypted with ChaCha20-Poly1305 and atomically persisted. On disk, `byok.db` contains ciphertext only and cannot be read directly for model configurations, API keys, or call contents. A legacy plaintext database is upgraded to the encrypted format automatically on first launch.
- **Key protection**: On Unix systems, both `byok.key` and `byok.db` are restricted to `0600` (current user only). The key and database live in the same data directory, which protects against direct database inspection or copying the database file alone; if the device or OS account may be accessible to others, also enable full-disk encryption (FileVault / BitLocker, etc.) and protect the account.
- **API keys and call contents**: API keys stay on the backend and the console only receives a `••••abcd` mask. Detailed Mode is off by default; when enabled it records inputs and outputs (capped at 512 KB per field, encrypted with the database), and can be disabled at any time or cleared from System Settings → Data & Storage.
- **Loopback only**: The gateway listens on `127.0.0.1` only and validates the Host header so only local requests are accepted.
- **Export warning**: Exported configuration files contain plaintext model API keys for local backup or migration only. Keep them safe and do not upload them to public locations.

## Getting Started

### 1. Install and launch

- **macOS**: Open the DMG, drag `antigravity-byok.app` to Applications, then launch it.
- **Windows**: Extract the portable ZIP and run `antigravity-byok.exe`.
- **Linux**: Use AppImage / deb / rpm, or extract the portable tar.gz and run `./antigravity-byok`.

The local console opens automatically. You can also run `npm run gateway` and visit `http://127.0.0.1:8321/`.

### 2. Add a model

1. Open **模型配置 (Model Configuration)** in the sidebar and click **添加模型 (Add Model)**.
2. Pick a provider preset, or choose Custom and fill in the base URL, API format, API key, and model ID.
3. Enter the context window and max output as `128K`, `256K`, `1M`, etc. They are stored as tokens and displayed back in the same unit (`256K` → `262144`). Defaults are `1M` context and `128K` max output.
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

- **Dashboard / Call Details**: Inspect request volume, token usage, success rate, time-to-first-token, duration, and errors. With Detailed Mode enabled, click any call or its View button in Call Details to inspect the saved input and output.
- **System Settings**: View the gateway version, data directory, certificate directory, and database size; switch the theme (Follow System / Light / Dark), toggle launch at login and Detailed Mode, or clear call history and compact the SQLite database.
- **Configuration import / export**: In System Settings → Configuration Import/Export, click Export to save models and system settings as JSON. Click Import to choose a previously exported file and pick Merge or Replace. Exported files contain plaintext API keys — keep them safe.
- Data is stored in `~/.antigravity-byok/` by default (override with `BYOK_DATA_DIR`). The gateway listens on port `8321` by default (override with `PORT`).

## FAQ

<details>
<summary><b>Does it upload my API keys, prompts, or chats anywhere?</b></summary>

No. The project runs no relay server: the gateway listens on `127.0.0.1` only, and requests go directly to the provider you configured. Models, API keys, and call history stay in an encrypted local database. Detailed Mode is off by default and only records inputs and outputs if you turn it on.
</details>

<details>
<summary><b>Could using it get my Antigravity account flagged?</b></summary>

This project is not affiliated with Google and does not patch Antigravity; it configures the client through its normal local gateway settings, backs up the original config first, and can restore it at any time. That said, this is not an officially supported Google feature — evaluate the risk yourself and follow Antigravity's and your upstream provider's terms.
</details>

<details>
<summary><b>How is this different from editing config files or a CLI-only proxy?</b></summary>

Besides the local protocol gateway, it offers visual model management, speed tests, one-click integration and restore for all three clients, call details with token stats, and an encrypted local store. That saves time when you switch between clients, don't want to memorize config fields, or need to switch back to official models quickly.
</details>

<details>
<summary><b>Is it free?</b></summary>

Yes — free and open source under MIT. Third-party model providers may charge for usage; those fees are billed by the provider and are unrelated to this project.
</details>

<details>
<summary><b>How do I restore or uninstall it?</b></summary>

Terminate the client on its page first, then click **Restore (还原)** to bring back the original configuration. Quit antigravity-byok afterwards (turn off launch at login in System Settings first if you enabled it). To remove everything, delete the app and the data directory `~/.antigravity-byok/`. The data directory holds your model configs and API keys, so make sure you no longer need it before deleting.
</details>

<details>
<summary><b>macOS says the developer cannot be verified, or the app is damaged. What now?</b></summary>

Builds are ad-hoc signed and not notarized by Apple. If macOS cannot verify the developer, right-click the app and choose Open, or allow it under System Settings → Privacy & Security. If it reports the app is damaged, run `xattr -dr com.apple.quarantine /Applications/antigravity-byok.app`. On Windows, click More info → Run anyway in the SmartScreen prompt.
</details>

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

## Contributing

Issues and pull requests are welcome — please read the [Contributing Guide](CONTRIBUTING.md) first.

- Found a bug or have an idea? [Open an issue](https://github.com/fuchangyu/antigravity-byok/issues)
- If this project helps you run the models you want, consider giving it a ⭐ **Star** so more people can find it.

## License

Licensed under the [MIT License](LICENSE).
