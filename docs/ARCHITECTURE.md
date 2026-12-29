# 架构说明

本文补充控制台与网关的内部结构、三端接入原理及已知边界。

## Rust 模块

| 模块 | 职责 |
| --- | --- |
| `src-tauri/src/main.rs` / `lib.rs` | 桌面入口：启动本地网关，窗口导航到 `127.0.0.1` 控制台 |
| `src-tauri/src/desktop.rs` | Windows 系统托盘、关闭提示/静默启动、窗口生命周期与配置导出保存 |
| `src-tauri/src/bin/gateway.rs` | 无桌面壳，仅启动网关（调试 / 浏览器访问） |
| `gateway/mod.rs` | 启动与端口选择 |
| `gateway/api.rs` | `/api/*` 管理接口 + 内嵌静态控制台 |
| `gateway/settings.rs` | 系统设置（主题 / 静默启动 / 关闭按钮行为 / 详细模式），持久化到 `settings` 表 |
| `gateway/autostart.rs` | 开机自启：macOS LaunchAgent / Windows Run 注册表 / Linux XDG autostart |
| `gateway/backup.rs` | 配置导入导出（模型与系统设置，支持合并 / 覆盖） |
| `gateway/security.rs` | 本地 SQLite 整库加密（ChaCha20-Poly1305）与唯一随机密钥管理 |
| `gateway/hosts.rs` | 三端编排：状态 / 接入 / 还原 / 启动 / 终止 / 重启、`CLOUD_CODE_URL`、CLI 启动脚本 |
| `gateway/platform.rs` | 平台层：Win32 环境变量 / 进程 / 安装检测，macOS/Linux 安装检测 |
| `gateway/ide.rs` | IDE 接入：`settings.json`（`jetski.cloudCodeUrl`）+ `state.vscdb` |
| `gateway/keychain.rs` | App/CLI 接入：macOS 钥匙串 / Windows 凭据管理器伪 OAuth token 备份与注入 |
| `gateway/proto.rs` | 最小 protobuf 编码（Topic / Row / OAuthTokenInfo） |
| `gateway/mitm.rs` | 本地 CONNECT 代理 + 自签 CA/leaf（rcgen + rustls），仅拦截 googleapis userinfo |
| `gateway/cloudcode.rs` | Cloud Code 数据面：账户/目录 stub + 生成请求路由 + 调用记录 |
| `gateway/catalog.rs` | 配置模型 → `FetchAvailableModelsResponse`，模型 ID 双向解析 |
| `gateway/model_config.rs` | 协议/推理强度规范化、请求 URL 解析、模型发现候选 URL、预设服务商目录 |
| `gateway/translator.rs` | Gemini ↔ OpenAI Chat / OpenAI Responses / Anthropic / Gemini 请求与 SSE 流式双向转换 |
| `gateway/upstream.rs` | 上游转发、SSE 解析、模型发现与连通性测试 |
| `gateway/store.rs` | rusqlite（bundled + serialize）：内存数据库 + 加密落盘，模型表迁移 / CRUD / 复制排序 / 调用记录（含详细模式输入输出）/ 原始配置归属 |
| `gateway/config.rs` | 路径解析：IDE 配置、状态库、数据目录、前端资源目录 |

## 三端接入方式

```text
[桌面窗口 / 浏览器控制台] ── /api/* ──┐
                                      ▼
IDE / App / CLI ─► 127.0.0.1:8321 (/v1internal:*)
  │ IDE: settings.json + state.vscdb  │ 生成请求转协议 → 你的模型 API
  │ App/CLI: CLOUD_CODE_URL + 系统凭据 │ SSE → Cloud Code candidates
  └─ HTTPS_PROXY → 仅 userinfo 本地应答（本地 CA，NODE_EXTRA_CA_CERTS / SSL_CERT_FILE）
```

| 端 | 后端指向 | 接入凭据 | 启动方式 |
| --- | --- | --- | --- |
| Antigravity IDE | `settings.json` 的 `jetski.cloudCodeUrl` | `state.vscdb` 的本地接入记录 | 控制台「一键接入」后点「启动应用」 |
| Antigravity App | 用户会话 `CLOUD_CODE_URL` | macOS 钥匙串 `gemini / antigravity-unified`；Windows 凭据管理器 `gemini:antigravity-unified` 与 `gemini:antigravity` | 控制台「一键接入」后点「启动应用」 |
| Antigravity CLI | 同上 `CLOUD_CODE_URL` | 同上系统凭据 | 终端运行 `~/.antigravity-byok/bin/antigravity-byok-cli`（Windows 为 `.cmd`）或在控制台生成启动脚本 |

客户端访问 `https://www.googleapis.com` 时，Rust 后端用 `rcgen` 生成仅用于该域名的本地 CA/证书（保存在 `~/.antigravity-byok/cert`），启动对应端时注入 `HTTPS_PROXY` + `HTTP_PROXY` + `NODE_EXTRA_CA_CERTS`（Node）与 `SSL_CERT_FILE` + `GODEBUG=x509usefallbackroots=1`（Go），本地代理仅返回接入所需的本机应答；其他域名的 CONNECT 请求透明隧道转发。三端原始配置均备份在 `~/.antigravity-byok/byok.db`，可分别一键还原。

控制台会自动检测三端是否已安装（Windows 查询常见安装目录、卸载注册表项与 App Paths；macOS 检查 `/Applications` 与 `~/Applications`）。未安装的端会标记「未安装」并禁用接入/启动按钮。Windows 下所有环境变量、进程检测与启动都通过 Win32 API 或不带控制台窗口的进程调用完成（`RegGetValueW`/`RegSetKeyValueW`、`CreateToolhelp32Snapshot`、`CREATE_NO_WINDOW`），不会反复弹出命令行窗口。

## 调用链路

- **启动**：`jetski.cloudCodeUrl`（IDE）或 `CLOUD_CODE_URL`（App/CLI）指向本机网关；客户端通过本地接入配置选择已配置的自定义模型。
- **模型列表**：`POST /v1internal:fetchAvailableModels` 从 SQLite 读取启用模型，生成 `models` 映射、`defaultAgentModelId` 与 `agentModelSorts`；每个模型分配唯一 `enum_id`，请求中的 slug / `MODEL_PLACEHOLDER_M<id>` 都映射回同一配置。
- **每次生成**：`POST /v1internal:streamGenerateContent?alt=sse` 或 `/v1internal:generateContent` 解析 `{model, request}` → 按 `apiFormat` 转为上游协议 → 流式读取上游 SSE/JSON → 转回 Cloud Code `{"response":{"candidates":[...]},"traceId":"","metadata":{}}` 事件 → 记录首字延迟、耗时、Token 与错误到 `calls` 表。

## 已知边界

- **平台与实测**：macOS 与 Windows 下三端本地接入均已实现。App/CLI 的接入凭据在 macOS 写入钥匙串 `gemini / antigravity-unified`，在 Windows 通过 Credential Manager 写入 `gemini:antigravity-unified`（统一登录）与 `gemini:antigravity`（个人登录）两个槽位，接入/还原均先备份原值，还原成功后清理旧备份以便下次接入重新快照。已在 **Windows 11 虚拟机（Parallels，x64 兼容）** 用 Antigravity App 2.43.0 完成端到端实测：自动识别 App 已安装（IDE / CLI 未安装并给出明确提示）→ 一键接入 → 控制台启动 → 进入引导页 → 还原 → 恢复原始环境；Windows 控制台无命令行闪窗。测试虚拟机未安装 IDE 与 CLI，因此 Windows 下这两端的完整接入链路尚未端到端实测（安装检测、禁用按钮与错误提示已验证）。Linux 下 IDE 端可用，App/CLI 目前需已有登录凭据。证书由 `rcgen` 纯 Rust 生成，不再依赖 `openssl`。
- **启动方式**：App/IDE 必须从控制台点「启动应用」，代理与 CA 环境变量才会注入；运行中可直接「终止应用」或「重启应用」。手动从开始菜单/Finder 启动不会经过本地代理，身份校验请求可能失败。CLI 请使用生成的启动脚本，或自行导出上文所述的环境变量。
- **工具调用**：已实现 `functionCall` / `functionResponse` 与 OpenAI Chat / Responses、Anthropic Messages 之间的双向映射与 schema 规范化；部分厂商的 XML/DSML 工具格式未做专门适配。Gemini 原生请求保持 Gemini 结构，只注入 `thinkingConfig` 与顶层额外参数。
- **测试与发现**：连接测试使用最大 32 输出 Token 的流式探针，要求上游返回 SSE 或 JSON；部分只支持非流式的自定义网关可能测试失败但仍可用于普通请求（普通请求按客户端是否流式选择）。Anthropic 思考预算受模型 `max_tokens` 约束，已在注入时自动抬高 `max_tokens`。
- **图片输入**：支持 Gemini `inlineData` / `fileData(data:)` 转 OpenAI `image_url` 与 Anthropic `image`；需要在模型配置中勾选「图片输入」才会向客户端声明图片能力。
- **官方模型**：本工具不转发 Google 官方模型；如需使用官方模型，请点对应端的「还原」并用 Google 账号登录。
- **客户端升级**：Antigravity 更新后若调整凭据存储键名、安装路径或 Cloud Code 协议，需要同步更新 `platform.rs` / `ide.rs` / `keychain.rs` / `cloudcode.rs`；接入与还原均可逆。
