use crate::gateway::store::ModelConfig;
use reqwest::Url;
use serde_json::{json, Value};

pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Output protocol → provider label used in descriptions and catalog entries.
pub fn provider_for_format(format: &str) -> &'static str {
    match format {
        "messages" => "anthropic",
        "generateContent" => "gemini",
        _ => "openai",
    }
}

pub fn normalize_api_format(value: &str) -> Result<String, String> {
    match value.trim() {
        "" | "chat" | "openai-chat" | "openai_chat" | "openai" | "/v1/chat/completions"
        | "chat/completions" => Ok("chat".to_string()),
        "responses" | "openai-responses" | "openai_responses" | "/v1/responses" => {
            Ok("responses".to_string())
        }
        "messages" | "anthropic" | "anthropic-messages" => Ok("messages".to_string()),
        "generateContent" | "gemini" | "generate_content" => Ok("generateContent".to_string()),
        other => Err(format!(
            "不支持的协议：{other}（可选 chat / responses / messages / generateContent）"
        )),
    }
}

/// Extra request parameters must not replace the fields the gateway owns.
pub const RESERVED_EXTRA_KEYS: [&str; 10] = [
    "model",
    "stream",
    "messages",
    "input",
    "tools",
    "system",
    "instructions",
    "contents",
    "systemInstruction",
    "prompt_cache_key",
];

pub fn reserved_extra_key(key: &str) -> bool {
    RESERVED_EXTRA_KEYS.iter().any(|reserved| *reserved == key)
}

/// Local Ollama / LM Studio endpoints do not require an API key.
pub fn is_local_url(value: &str) -> bool {
    let Ok(url) = Url::parse(value.trim()) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1" | "0.0.0.0")
}

pub fn normalize_effort(value: &str, label: &str) -> Result<String, String> {
    let clean = value.trim().to_ascii_lowercase();
    if clean.is_empty() || EFFORTS.contains(&clean.as_str()) {
        Ok(clean)
    } else {
        Err(format!("{label}不受支持：{clean}（可选 low / medium / high / xhigh / max）"))
    }
}

fn version_segment(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    bytes.len() >= 2 && bytes[0] == b'v' && bytes[1..].iter().all(u8::is_ascii_digit)
}

fn gemini_version_segment(segment: &str) -> bool {
    version_segment(segment) || matches!(segment, "v1beta" | "v1alpha")
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn parse_http_url(value: &str) -> Result<Url, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("请填写服务地址".to_string());
    }
    let url = Url::parse(trimmed).map_err(|e| format!("服务地址不是有效的 URL：{e}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("服务地址必须以 http:// 或 https:// 开头".to_string());
    }
    if url.host_str().is_none() {
        return Err("服务地址缺少主机名".to_string());
    }
    if url.fragment().is_some() {
        return Err("服务地址不能包含 # 片段".to_string());
    }
    Ok(url)
}

/// Keep the configured server address as entered (trimmed, no trailing slash).
pub fn normalize_base_url(value: &str) -> Result<String, String> {
    parse_http_url(value)?;
    Ok(value.trim().trim_end_matches('/').to_string())
}

/// Resolve the actual upstream request URL using the same rules as the
/// cursor-byok model configuration: standard endpoints are appended unless
/// `use_full_url` is enabled, and version segments are not duplicated.
fn apply_gemini_query(url: &mut Url, stream: bool) {
    // Preserve user supplied query parameters (for example `?key=...`) while
    // adding/removing the SSE `alt=sse` flag.
    let mut pairs: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| key != "alt")
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if stream {
        pairs.push(("alt".to_string(), "sse".to_string()));
    }
    if pairs.is_empty() {
        url.set_query(None);
    } else {
        let query = pairs
            .iter()
            .map(|(key, value)| format!("{}={}", url_encode(key), url_encode(value)))
            .collect::<Vec<_>>()
            .join("&");
        url.set_query(Some(&query));
    }
}

pub fn request_url_for(
    format: &str,
    base_url: &str,
    use_full_url: bool,
    model_id: &str,
    stream: bool,
) -> Result<String, String> {
    let base = normalize_base_url(base_url)?;
    let mut url = parse_http_url(&base)?;
    let path = url.path().trim_end_matches('/').to_string();

    match format {
        "generateContent" => {
            let method = if stream { "streamGenerateContent" } else { "generateContent" };
            if path.ends_with(":generateContent") || path.ends_with(":streamGenerateContent") {
                // Base URL already points at a full Gemini endpoint; keep it but
                // align the method and SSE flag with the requested mode.
                if !use_full_url || stream {
                    let stem = path.rsplit_once(':').map(|(s, _)| s).unwrap_or(&path);
                    url.set_path(&format!("{stem}:{method}"));
                    apply_gemini_query(&mut url, stream);
                }
                return Ok(url.to_string());
            }
            if use_full_url {
                return Ok(base);
            }
            let last = path.rsplit('/').next().unwrap_or("");
            let new_path = if path.ends_with("/models") {
                format!("{path}/{}:{}", url_encode(model_id), method)
            } else if gemini_version_segment(last) {
                format!("{path}/models/{}:{}", url_encode(model_id), method)
            } else {
                format!("{path}/v1beta/models/{}:{}", url_encode(model_id), method)
            };
            url.set_path(&new_path);
            apply_gemini_query(&mut url, stream);
            Ok(url.to_string())
        }
        _ => {
            if use_full_url {
                return Ok(base);
            }
            let endpoint = match format {
                "messages" => "messages",
                "responses" => "responses",
                _ => "chat/completions",
            };
            // A base URL may already include an endpoint path (for example a
            // user pasted .../v1/chat/completions and forgot the full-URL
            // toggle). Strip the known endpoint suffix so switching protocol
            // still resolves to that protocol's endpoint instead of appending
            // a second path.
            let lower_path = path.to_ascii_lowercase();
            let root_path = ["/chat/completions", "/responses", "/messages", "/models"]
                .iter()
                .find_map(|suffix| {
                    lower_path
                        .ends_with(suffix)
                        .then(|| path[..path.len() - suffix.len()].to_string())
                })
                .unwrap_or_else(|| path.clone());
            let last = root_path.rsplit('/').next().unwrap_or("");
            let new_path = if version_segment(last) {
                format!("{root_path}/{endpoint}")
            } else {
                format!("{root_path}/v1/{endpoint}")
            };
            url.set_path(&new_path);
            Ok(url.to_string())
        }
    }
}

pub fn request_url(model: &ModelConfig, stream: bool) -> Result<String, String> {
    request_url_for(
        &model.api_format,
        &model.base_url,
        model.use_full_url,
        &model.model_id,
        stream,
    )
}

/// Candidate model-list URLs for discovery. The primary URL follows the
/// configured path; a secondary URL without `/v1` is added for custom gateways
/// that mount the OpenAI-compatible API at the root.
pub fn discovery_urls(format: &str, base_url: &str) -> Result<Vec<String>, String> {
    let base = normalize_base_url(base_url)?;
    let mut url = parse_http_url(&base)?;
    let path = url.path().trim_end_matches('/').to_string();

    if format == "generateContent" {
        // Accept a base URL, a `/models` collection URL, or a full
        // `/models/<id>:generateContent` request URL.
        let collection = path
            .split_once(":generateContent")
            .map(|(prefix, _)| prefix.to_string())
            .or_else(|| {
                path.split_once(":streamGenerateContent")
                    .map(|(prefix, _)| prefix.to_string())
            })
            .unwrap_or_else(|| path.clone());
        let new_path = if collection.ends_with("/models") {
            collection
        } else if let Some((prefix, _)) = collection.rsplit_once("/models/") {
            format!("{prefix}/models")
        } else {
            let last = collection.rsplit('/').next().unwrap_or("");
            if gemini_version_segment(last) {
                format!("{collection}/models")
            } else {
                format!("{collection}/v1beta/models")
            }
        };
        url.set_path(&new_path);
        url.set_query(Some("pageSize=1000"));
        url.set_fragment(None);
        return Ok(vec![url.to_string()]);
    }

    let lower = path.to_ascii_lowercase();
    let endpoint_suffixes = [
        "/chat/completions",
        "/responses",
        "/messages",
        "/completions",
    ];
    if lower.ends_with("/models") || lower.ends_with("/model") {
        url.set_query(None);
        url.set_fragment(None);
        return Ok(vec![url.to_string()]);
    }

    let stripped = endpoint_suffixes
        .iter()
        .find_map(|suffix| path.strip_suffix(suffix).map(|p| p.to_string()));
    let complete_request_url = stripped.is_some();
    let path_for_primary = stripped.unwrap_or_else(|| path.clone());
    let last = path_for_primary.rsplit('/').next().unwrap_or("");
    let primary_path = if path_for_primary.is_empty() {
        "/v1/models".to_string()
    } else if version_segment(last) {
        format!("{path_for_primary}/models")
    } else {
        format!("{path_for_primary}/v1/models")
    };
    let mut primary = url.clone();
    primary.set_path(&primary_path);
    primary.set_query(None);
    primary.set_fragment(None);

    let mut urls = vec![primary.to_string()];
    if !complete_request_url && !version_segment(last) {
        let fallback_path = if path_for_primary.is_empty() {
            "/models".to_string()
        } else {
            format!("{path_for_primary}/models")
        };
        let mut fallback = url;
        fallback.set_path(&fallback_path);
        fallback.set_query(None);
        fallback.set_fragment(None);
        let fallback = fallback.to_string();
        if !urls.contains(&fallback) {
            urls.push(fallback);
        }
    }
    Ok(urls)
}

fn claude_headers() -> Value {
    // Same default headers as cursor-byok's Anthropic presets (claude-cli
    // compatible clients require them on several Coding Plan endpoints).
    json!({
        "User-Agent": "claude-cli/2.1.177 (external, cli)",
        "anthropic-beta": "claude-code-20250219,context-1m-2025-08-07,interleaved-thinking-2025-05-14,redact-thinking-2026-02-12,context-management-2025-06-27,prompt-caching-scope-2026-01-05,mid-conversation-system-2026-04-07,effort-2025-11-24"
    })
}

fn endpoint(base: &str, use_full_url: bool) -> Value {
    json!({"baseUrl": base, "useFullUrl": use_full_url})
}

fn anthropic_endpoint(base: &str) -> Value {
    json!({"baseUrl": base, "useFullUrl": false, "customHeaders": claude_headers()})
}

fn entry(model_id: &str, display_name: &str, context_window: i64, max_output_tokens: i64) -> Value {
    json!({
        "modelId": model_id,
        "displayName": display_name,
        "contextWindow": context_window,
        "maxOutputTokens": max_output_tokens,
    })
}

/// Provider presets shown as chips in the model editor. Endpoints are keyed by
/// `apiFormat` so switching protocol can reuse the same provider's endpoint.
pub fn presets() -> Value {
    json!([
        {
            "id": "deepseek",
            "label": "DeepSeek",
            "keyHint": "platform.deepseek.com → API Keys",
            "defaultFormat": "chat",
            "endpoints": {
                "chat": endpoint("https://api.deepseek.com", false),
                "responses": endpoint("https://api.deepseek.com", false),
                "messages": anthropic_endpoint("https://api.deepseek.com/anthropic")
            },
            "models": [
                entry("deepseek-flash", "DeepSeek V4.1 Flash", 1048576, 393216),
                entry("deepseek-v4-pro", "DeepSeek V4 Pro", 1048576, 393216),
                entry("deepseek-v4-flash", "DeepSeek V4 Flash", 1048576, 393216),
                entry("deepseek-v4-flash-vision-exp", "DeepSeek V4 Flash Vision Exp", 1048576, 393216)
            ]
        },
        {
            "id": "kimi",
            "label": "Kimi (Moonshot)",
            "keyHint": "Kimi Code 编程套餐页获取 API Key（api.kimi.com/coding 端点）",
            "defaultFormat": "chat",
            "endpoints": {
                "chat": endpoint("https://api.kimi.com/coding", false),
                "responses": endpoint("https://api.kimi.com/coding", false),
                "messages": anthropic_endpoint("https://api.kimi.com/coding")
            },
            "models": [
                entry("k3.2-flash", "Kimi K3.2 Flash", 1048576, 1048576),
                entry("k3.1-pro", "Kimi K3.1 Pro", 1048576, 1048576),
                entry("k3.1-pro-highspeed", "Kimi K3.1 Pro Highspeed", 1048576, 1048576),
                entry("kimi-for-coding", "Kimi K2.8 Coding", 1048576, 32768)
            ]
        },
        {
            "id": "zhipu",
            "label": "智谱 GLM",
            "keyHint": "bigmodel.cn → GLM Coding Plan → API Key（套餐 Key 与普通 Key 不通用）",
            "defaultFormat": "chat",
            "endpoints": {
                "chat": endpoint("https://open.bigmodel.cn/api/coding/paas/v4/chat/completions", true),
                "responses": endpoint("https://open.bigmodel.cn/api/coding/paas/v4", false),
                "messages": anthropic_endpoint("https://open.bigmodel.cn/api/anthropic")
            },
            "models": [
                entry("glm-5.4", "GLM-5.4", 1000000, 131072),
                entry("glm-5.3", "GLM-5.3", 1000000, 131072),
                entry("glm-5.3-flash", "GLM-5.3-Flash", 1000000, 131072)
            ]
        },
        {
            "id": "volcengine",
            "label": "火山引擎方舟",
            "keyHint": "火山方舟 Coding Plan（ark-code-latest 路由多款代码模型）",
            "defaultFormat": "chat",
            "endpoints": {
                "chat": endpoint("https://ark.cn-beijing.volces.com/api/coding/v3/chat/completions", true),
                "responses": endpoint("https://ark.cn-beijing.volces.com/api/coding/v3", false),
                "messages": anthropic_endpoint("https://ark.cn-beijing.volces.com/api/coding")
            },
            "models": [
                entry("ark-code-latest", "Ark Code Latest", 256000, 32768),
                entry("doubao-seed-2.2-turbo", "Seed 2.2 Turbo", 1048576, 262144),
                entry("doubao-seed-evolving", "Seed Evolving", 1048576, 262144),
                entry("deepseek-v4.1-flash", "DeepSeek V4.1 Flash", 1048576, 393216),
                entry("kimi-k3.2-flash", "Kimi K3.2 Flash", 1048576, 1048576),
                entry("glm-5.4", "GLM-5.4", 1048576, 131072)
            ]
        },
        {
            "id": "minimax",
            "label": "MiniMax",
            "keyHint": "platform.minimaxi.com → 订阅 Coding Plan → API Key",
            "defaultFormat": "responses",
            "endpoints": {
                "chat": endpoint("https://api.minimaxi.com", false),
                "responses": endpoint("https://api.minimaxi.com", false),
                "messages": anthropic_endpoint("https://api.minimaxi.com/anthropic")
            },
            "models": [
                entry("MiniMax-M4", "MiniMax M4", 1000000, 262144),
                entry("MiniMax-M4-Highspeed", "MiniMax M4 Highspeed", 1000000, 262144),
                entry("MiniMax-M3.1-Flash", "MiniMax M3.1 Flash", 1000000, 524288)
            ]
        },
        {
            "id": "openai",
            "label": "OpenAI",
            "keyHint": "platform.openai.com → API keys",
            "defaultFormat": "responses",
            "endpoints": {
                "chat": endpoint("https://api.openai.com", false),
                "responses": endpoint("https://api.openai.com", false)
            },
            "models": [
                entry("gpt-6.3-astra", "GPT-6.3 Astra", 1050000, 128000),
                entry("gpt-6.2-sol", "GPT-6.2 Sol", 1050000, 128000),
                entry("gpt-6.2-astra", "GPT-6.2 Astra", 1050000, 128000),
                entry("gpt-6.1-terra", "GPT-6.1 Terra", 1050000, 128000)
            ]
        },
        {
            "id": "anthropic",
            "label": "Anthropic",
            "keyHint": "console.anthropic.com → API keys",
            "defaultFormat": "messages",
            "endpoints": {
                "messages": anthropic_endpoint("https://api.anthropic.com")
            },
            "models": [
                entry("claude-opus-5-6", "Claude Opus 5.6", 1000000, 128000),
                entry("claude-sonnet-5-6", "Claude Sonnet 5.6", 1000000, 128000),
                entry("claude-fable-5-2", "Claude Fable 5.2", 1000000, 128000),
                entry("claude-haiku-5-5", "Claude Haiku 5.5", 1000000, 128000)
            ]
        },
        {
            "id": "gemini",
            "label": "Gemini",
            "keyHint": "aistudio.google.com → API keys",
            "defaultFormat": "generateContent",
            "endpoints": {
                "generateContent": endpoint("https://generativelanguage.googleapis.com", false)
            },
            "models": [
                entry("gemini-helium", "Gemini Helium", 1048576, 65536),
                entry("gemini-4-neon", "Gemini 4 Neon", 1048576, 65536),
                entry("gemini-4-hydrogen", "Gemini 4 Hydrogen", 1048576, 65536),
                entry("gemini-4-carbon", "Gemini 4 Carbon", 1048576, 65536)
            ]
        },
        {
            "id": "openrouter",
            "label": "OpenRouter",
            "keyHint": "openrouter.ai → Keys",
            "defaultFormat": "chat",
            "endpoints": {
                "chat": endpoint("https://openrouter.ai/api", false),
                "responses": endpoint("https://openrouter.ai/api", false)
            },
            "models": [
                entry("anthropic/claude-opus-5.6", "Claude Opus 5.6", 1000000, 128000),
                entry("openai/gpt-6.3-astra", "GPT-6.3 Astra", 1050000, 128000),
                entry("google/gemini-helium", "Gemini Helium", 1048576, 65536),
                entry("moonshotai/kimi-k3.2-flash", "Kimi K3.2 Flash", 1048576, 1048576),
                entry("z-ai/glm-5.4", "GLM-5.4", 1048576, 131072)
            ]
        },
        {
            "id": "ollama",
            "label": "Ollama (本地)",
            "keyHint": "本地 Ollama，无需 API Key",
            "defaultFormat": "chat",
            "endpoints": {
                "chat": endpoint("http://127.0.0.1:11434", false),
                "responses": endpoint("http://127.0.0.1:11434", false)
            },
            "models": [
                entry("qwen4:latest", "Qwen 4", 1048576, 32768),
                entry("qwen3.8:latest", "Qwen3.8 27B", 262144, 32768),
                entry("gemma4:latest", "Gemma 4", 131072, 16384)
            ]
        }
    ])
}
