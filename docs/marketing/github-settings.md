# GitHub 仓库设置清单（一次性，网页操作）

这些字段无法通过 git 写入，需要仓库管理员在 GitHub 网页上填写。

## About（右上角齿轮）

**Description**（复制整段）：

```text
Bring your own model (BYOK / BYOM) to Google Antigravity IDE, App & CLI — a local desktop gateway for DeepSeek, Kimi, GLM, Claude, Gemini, OpenRouter, Ollama & any OpenAI / Anthropic-compatible API. Rust + Tauri v2.
```

**Website**（首页）：

```text
https://github.com/fuchangyu/antigravity-byok/releases/latest
```

**Topics**（逐个粘贴，GitHub 上限 20 个）：

```text
antigravity
google-antigravity
byok
byom
custom-models
llm-gateway
llm-proxy
openai-compatible
anthropic
gemini
deepseek
kimi
zhipu-glm
openrouter
ollama
tauri
rust
desktop-app
macos
windows
```

> 同时勾选 **Releases**、**Packages**（如有）等显示在右侧栏的模块。

## Social preview

Settings → General → Social preview → Edit → Upload an image：

```text
docs/images/social-preview.png   (1280×640)
```

需要重新生成时（从仓库根目录执行）：

```bash
"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
  --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 \
  --window-size=1280,640 \
  --screenshot=docs/images/social-preview.png \
  "file://$(pwd)/scripts/generate-social-preview.html"
```

## Features 页

Settings → General → Features：

- [x] **Discussions**：开启后可在 README / Issue 模板里加 Discussions 链接，并建一个 “Show your setup · 晒出你的模型配置” 置顶帖。
- [x] **Issues**：已有模板，保持开启。
- [x] **Preserve this repository**（可选）：加入 GitHub Archive Program。

## 其他

- **Pin / 置顶 Issue**：可以开一个置顶 Issue 收集使用反馈和配置分享（如「你用 antigravity-byok 接了哪些模型？」），提升互动信号。
- **打标签**：确认 `bug`、`enhancement`、`documentation`、`good first issue`、`help wanted` 这些标签存在（新仓库默认有前三个）。
- **不打算改名**：保持 `antigravity-byok`，在 Description / Topics / README 首屏用「Google Antigravity / IDE · App · CLI / desktop gateway」与同名项目区分开。
