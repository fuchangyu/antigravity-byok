# 使用说明

## 快速开始

要求 Rust stable（`rustup`，建议 1.80+）；本机已安装 Antigravity 系列客户端。macOS/Windows/Linux 均可。

```bash
npm install          # 仅安装 @tauri-apps/cli（打包用）
npm run dev          # 开发模式运行桌面应用
npm run gateway      # 仅启动网关（Rust 二进制），浏览器访问 http://127.0.0.1:8321/
```

1. 完全退出要接入的 Antigravity 端（IDE / App / CLI 进程）。
2. 在控制台对应页面点 **一键接入**（App 与 CLI 共用同一份凭据，接入一次即可）。
3. 在 **模型配置** 中点「添加模型」，选择预设（自动带入协议端点、推荐模型与默认 Headers）或自定义填写；可切换协议、完整 URL 开关、「获取模型」发现上游模型、「测试连接」检测是否连通，保存后在列表内可继续测试/编辑/复制/启停/删除、切换分组或拖动左侧手柄（或聚焦手柄后按 ↑ / ↓）排序。
4. 点该端的 **启动应用**；CLI 可直接在终端运行：
   ```bash
   ~/.antigravity-byok/bin/antigravity-byok-cli new-conversation --model=<模型目录ID> "hello"
   ```
5. 在新对话的模型选择器中选中自定义模型。

> **务必通过控制台「启动应用」启动 App / IDE。** `HTTPS_PROXY`、`SSL_CERT_FILE`、`NODE_EXTRA_CA_CERTS` 只注入到控制台启动的进程；从开始菜单、桌面快捷方式或 Finder 直接启动不会继承这些变量，可能仍停在 Google 登录页。应用运行中时，控制台会显示「终止应用」和「重启应用」。还原前需要先终止对应应用。

可选环境变量：`PORT`（起始端口，默认 8321）、`BYOK_DATA_DIR`（数据目录，默认 `~/.antigravity-byok`）、`BYOK_TEST_KEYCHAIN=1`（测试用伪钥匙串，自测时使用）。

## 模型配置说明

- **协议与 URL**：`apiFormat` 支持 `chat`（OpenAI Chat Completions）、`responses`（OpenAI Responses）、`messages`（Anthropic Messages）、`generateContent`（Gemini）。关闭「完整请求 URL」时自动追加标准端点（未带版本号时补 `/v1`，已带 `v1`/`v3` 等版本段不重复；Gemini 自动补 `/v1beta/models/<模型>:generateContent|:streamGenerateContent?alt=sse`）。打开后直接使用填写的完整地址。`/chat/completions`、`/responses`、`/messages`、`/models` 结尾的地址会自动剥离后再按当前协议拼接，切换协议不会叠路径。
- **推理参数**：Chat / Responses 发送 `reasoning_effort`（选默认则不发送）；Gemini 原生将推理强度映射为 `generationConfig.thinkingConfig.thinkingBudget` 与 `includeThoughts`；Anthropic Messages 发送 `output_config.effort`，`supportsThinking` 开启且预算为 0 时使用 adaptive thinking，预算大于 0 时使用 `thinking: {type:"enabled", budget_tokens}` 并自动保证 `max_tokens` 大于预算。
- **自定义 Headers 与额外参数**：两者各自带「启用」开关；关闭后不会注入请求。自定义 Headers 要求 JSON 对象且值为字符串，不会覆盖网关的 `Authorization` / `x-api-key` / `x-goog-api-key` / `Content-Type` 与逐跳头；额外参数要求 JSON 对象且不能覆盖 `model`、`stream`、`messages`、`input`、`tools`、`system`、`instructions`、`contents`、`systemInstruction`、`prompt_cache_key` 等网关管理字段。
- **模型发现**：按当前协议与地址生成候选列表 URL（`.../v1/models` 优先，根路径无版本时回退 `.../models`；Gemini 使用 `/v1beta/models?pageSize=1000`），逐个尝试直到取到模型列表。
- **API Key 保护**：`GET /api/models` 与 `GET /api/models/{id}` 只返回形如 `••••abcd` 的掩码和 `hasApiKey`；编辑保存时 Key 留空保持原值；`复制` 在后端复制密钥，不经过前端；对已有模型做「测试连接」「获取模型」时若 Key 留空，后端会临时复用已保存的 Key。
- **批量测试**：列表内「全部测试」以最多 3 个并发探测所有模型，内联显示连接成功或失败原因；「取消测试」会中止未完成的请求并保留已完成结果。
- **Antigravity 模型列表**：`/v1internal:fetchAvailableModels` 会把所有已启用模型放进 `Recommended` 排序的第一组（Antigravity 选择器只读取该分组，且按 `label` 索引模型）；若多个模型的显示名称相同，目录输出会自动为后续模型追加 ` (2)`、` (3)` 后缀，避免同名覆盖导致只显示一个模型。控制台列表仍保留你填写的原始显示名称。
- **调用记录**：每次调用写入 SQLite `calls` 表；可在「系统设置 → 数据与存储 → 调用缓存」清理（或 `POST /api/cache/clear`），只删除调用记录并压缩数据库。

## Windows 托盘与静默启动

Windows 桌面版启动后会创建系统托盘图标（左键单击或右键菜单「打开主界面」显示窗口，右键「退出 antigravity-byok」停止网关并退出应用）：

- 点击窗口关闭按钮时的默认行为是弹出选择框：**最小化到系统托盘**（隐藏窗口，网关继续运行）、**直接关闭**（停止网关并退出）或弹窗内取消；勾选「记住我的选择，下次不再询问」后会把选择写入 `~/.antigravity-byok/byok.db` 的 `settings` 表，后续可在「系统设置 → 启动与系统托盘」重新改为「每次询问 / 最小化到系统托盘 / 直接关闭应用」。
- 「系统设置 → 启动与系统托盘 → 静默启动」开启后，正常启动应用时不会显示主窗口，而是直接驻留系统托盘；也可在命令行追加 `--silent`（例如 `antigravity-byok.exe --silent`）临时静默启动。设置读写通过本机接口 `GET/PUT /api/desktop/settings`（`{ "silentStart": bool, "closeAction": "ask"|"tray"|"exit" }`）完成。
- 这些托盘行为仅在 Windows 启用；macOS / Linux 仍保持关闭窗口即退出应用的原有行为。
