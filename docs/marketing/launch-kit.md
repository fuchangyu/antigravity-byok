# 发布与分享文案（Launch Kit）

配合 README 改版与 Social Preview 使用。**发布前先确认**：

- [ ] 已按 `docs/marketing/github-settings.md` 填好 Description、Topics、Homepage、Social Preview
- [ ] 已开启 Discussions
- [ ] 录好一段 10–15 秒的录屏（模型配置 → 一键接入 → 在 Antigravity 模型选择器里选中自定义模型 → 发一句话）
- [ ] 当前版本已在 Releases 页可下载，Release 说明包含中英双语与下载指引
- [ ] 置顶 Issue 已创建（示例：`你用 antigravity-byok 接了哪些模型？`）

同一段录屏 + 同一组截图复用即可，不要每个平台重做素材。各平台统一用 README 里的下载链接。

---

## 1. V2EX · 分享创造

**标题**：`[分享] antigravity-byok：用 DeepSeek / Kimi / Claude 等自己的模型跑 Antigravity IDE / App / CLI`

**正文**：

```text
最近在用 Google Antigravity，想把模型换成自己的 DeepSeek / Kimi / GLM，顺手做了个开源桌面工具 antigravity-byok（Rust + Tauri v2）。

它做的事：
- 自动检测本机 Antigravity IDE / App / CLI，一键写入本地网关配置，接入前自动备份、可随时还原
- 支持 OpenAI Chat Completions / Responses、Anthropic Messages、Gemini generateContent 四类协议
- 内置 DeepSeek、Kimi、智谱 GLM、火山引擎方舟、MiniMax、OpenAI、Anthropic、Gemini、OpenRouter、Ollama 预设
- 本地网关支持工具调用、思考强度、Anthropic 思考预算、图片输入、自定义 Headers
- 配置、API Key、调用记录都只存在本机（网关只监听 127.0.0.1，SQLite 整库 ChaCha20-Poly1305 加密，Key 以掩码展示）
- 带图形控制台：数据概览、调用明细、Token 统计、连接测速、开机自启、深色模式

支持 macOS（arm64 / x64）、Windows（x64 / ARM64 便携版）、Linux（x64 / ARM64）。

和 Google 官方无关，不修改客户端安装包，协议转换逻辑也是自己实现的。目前还是早期版本，欢迎试用、提 Issue 或 PR。

下载和截图：https://github.com/fuchangyu/antigravity-byok
```

---

## 2. 少数派（或 matrix 社区）

**标题**：`Antigravity 自定义模型完整指南：用 antigravity-byok 接入 DeepSeek、Kimi 与 Claude`

**结构**（用截图 + 录屏，不要大段文字）：

1. 为什么折腾：Antigravity 自带模型不够用 / 想用更便宜的 API / 想统一三端配置
2. 它长什么样（3 张截图）
3. 三步上手：安装 → 添加模型并测速 → 退出客户端后一键接入
4. 几个我在意的细节：一键还原、本地整库加密、Token 与首字延迟统计
5. 已知限制与下载链接（说明 macOS 未公证、Windows 未签名，需要手动放行）

---

## 3. 小红书 / 即刻（短图文）

**标题备选**：

- `Antigravity 怎么用上自己的 DeepSeek / Kimi？`
- `把 Antigravity 的模型换成自己的：一个开源小工具`
- `别再手动改配置了：Antigravity 三端一键接入`

**正文**：

```text
给 Antigravity 换模型的桌面小工具，开源免费 🆓

✅ IDE / App / CLI 三端一键接入
✅ 接 DeepSeek、Kimi、GLM、Claude、Gemini、OpenRouter、Ollama
✅ 模型配置、测速、Token 统计全在图形界面里
✅ 接入前自动备份，一键还原官方配置
✅ 网关只监听本机，Key 和记录本地加密保存
✅ macOS / Windows / Linux 都能用

项目：antigravity-byok（GitHub 搜索）
🔗 链接放评论区
```

---

## 4. B 站

- **标题**：`3 分钟给 Antigravity 接上自己的模型（DeepSeek / Kimi / Claude）｜antigravity-byok`
- **封面**：模型配置页截图 + 大字「三端一键接入」
- **简介**：放三步操作时间戳 + GitHub 链接 + 免费开源 + 与 Google 无关声明
- **置顶评论**：下载链接、当前支持的平台、遇到问题在哪提 Issue

---

## 5. 知乎 / 贴吧 / 群聊回答

**问题类型**：`Antigravity 怎么自定义模型？` / `Antigravity 能用 DeepSeek 吗？`

```text
可以用本地网关方案把 Antigravity 的请求转给任意 OpenAI / Anthropic / Gemini 兼容服务。我自己写了一个开源桌面工具 antigravity-byok，支持 IDE / App / CLI 三端，内置 DeepSeek、Kimi、GLM、OpenRouter、Ollama 等预设，一键接入和还原，配置与 API Key 本地加密保存。

下载：https://github.com/fuchangyu/antigravity-byok

注意它不是 Google 官方功能，使用前请自行评估账号与上游服务条款；我这边只是按客户端既有方式写本地配置，并提供一键还原。
```

> 先在相关回答下认真回答问题，链接放在末尾，不要只贴链接。

---

## 6. X / Twitter（英文）

```text
Bring your own model to Google Antigravity (IDE · App · CLI).

antigravity-byok is a local BYOK desktop gateway written in Rust + Tauri:
→ DeepSeek, Kimi, GLM, Claude, Gemini, OpenRouter, Ollama & any compatible API
→ one-click connect + one-click restore for all three clients
→ keys stay on your machine, encrypted SQLite
→ macOS / Windows / Linux

Open source (MIT) 👇
https://github.com/fuchangyu/antigravity-byok

#antigravity #byok #rust #tauri #llm
```

配 1 张 Social Preview 图或 15 秒录屏；再用 2–3 条回复贴截图和下载指引。

---

## 7. Reddit（r/LocalLLaMA / r/antigravity 等，先看版规）

**标题**：`[Open Source] antigravity-byok — use your own models (DeepSeek, Kimi, Claude, Ollama...) in Google Antigravity IDE / App / CLI`

```text
Hi all, I built an open-source desktop app that lets you use your own model providers in Google Antigravity across all three clients: IDE, App, and CLI.

What it does:
- One-click integration that detects the local client, backs up the original config, and restores it when you're done
- Local gateway translating between OpenAI Chat Completions / Responses, Anthropic Messages, Gemini generateContent, and the client's Cloud Code protocol (streaming, tool calls, reasoning effort, image input)
- GUI for model presets, model discovery, latency/speed tests, token/call stats, dark mode, launch at login
- Everything stays local: 127.0.0.1 only, encrypted local SQLite, masked API keys
- Rust + Tauri v2, ~27 MB RAM, builds for macOS (arm64/x64), Windows (x64/ARM64), Linux (x64/ARM64)

It's independent and not affiliated with Google; it doesn't patch the client. macOS builds are ad-hoc signed (not notarized) for now.

Repo + downloads: https://github.com/fuchangyu/antigravity-byok
Feedback and PRs welcome.
```

---

## 8. Hacker News · Show HN（英文，工作日美西时间早上发布）

**标题**：`Show HN: Local BYOK gateway for Google Antigravity (IDE, App, CLI)`

正文 3–5 句即可：解决什么问题、技术栈（Rust + Tauri v2，协议双向转换、本地加密 SQLite）、与 Google 无关、请求反馈。第一段评论里贴 GitHub 链接和限制（未公证、仍在早期）。

---

## 9. 评论 / Issue 高频问题口径

| 问题 | 回答要点 |
| --- | --- |
| 会不会上传 Key？ | 不会，网关只监听 127.0.0.1，请求直达你配置的服务商，数据本地加密 |
| 会不会封号？ | 非官方功能，不改客户端安装包；接入前备份可一键还原；自行评估条款 |
| 和 xx 插件比有什么不同？ | 桌面 GUI 三端统一管理 + 一键还原 + 整库加密 + 调用统计，不评价其他项目 |
| 为什么 macOS 打不开？ | ad-hoc 签名未公证，右键打开或放行，已损坏用 README 里的 xattr 命令 |
| 会做一键安装脚本 / 包管理器吗？ | 已列入路线图，欢迎关注或提 PR（不要承诺具体时间） |

---

## 10. 节奏建议

- 改版完成后先发 V2EX + 即刻 + X，观察 24 小时阅读→下载转化；
- 一周内发少数派 / B 站教程、知乎回答（偏长尾搜索）；
- Reddit / HN 放在有英文 Release 说明和至少 2–3 个已回复 Issue 之后，避免“冷启动空仓库”印象；
- 版本合并到每周一次，Release Notes 中英双语 + 截图；
- 每次内容发布后记录来源（点击、下载、Star），下个版本只复用表现最好的两个渠道。
