use crate::gateway::model_config::discovery_urls;
use crate::gateway::store::ModelConfig;
use crate::gateway::translator::{auth_headers, build_upstream_request, Translator};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::fmt;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct UpstreamError {
    pub status: u16,
    pub message: String,
    pub body: String,
}

impl UpstreamError {
    pub fn new(message: impl Into<String>, status: u16, body: impl Into<String>) -> Self {
        let body: String = body.into();
        Self {
            status,
            message: message.into(),
            body: body.chars().take(2000).collect(),
        }
    }
}

impl fmt::Display for UpstreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.body.is_empty() {
            write!(f, "{}", self.message)
        } else {
            write!(f, "{} · {}", self.message, self.body)
        }
    }
}

impl std::error::Error for UpstreamError {}

#[derive(Debug, Clone, Default)]
pub struct UpstreamMetrics {
    pub ttft_ms: Option<i64>,
    pub duration_ms: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
}

fn client() -> reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(300))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        })
        .clone()
}

async fn read_body_limited(
    resp: reqwest::Response,
    limit: usize,
) -> Result<String, UpstreamError> {
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| UpstreamError::new(format!("读取上游响应失败：{}", e), 502, ""))?;
    if bytes.len() > limit {
        return Err(UpstreamError::new("上游响应超过大小上限", 502, ""));
    }
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

/// Send one Cloud Code generation to the selected upstream provider and emit
/// Cloud Code candidate envelopes via `on_candidate`.
pub async fn stream_upstream(
    model: &ModelConfig,
    gemini: &Value,
    stream: bool,
    cancel: Option<tokio::sync::watch::Receiver<bool>>,
    on_candidate: &mut (dyn FnMut(Value) + Send),
) -> Result<(UpstreamMetrics, String), UpstreamError> {
    stream_upstream_inner(model, gemini, stream, cancel, false, on_candidate).await
}

async fn stream_upstream_inner(
    model: &ModelConfig,
    gemini: &Value,
    stream: bool,
    cancel: Option<tokio::sync::watch::Receiver<bool>>,
    include_usage: bool,
    on_candidate: &mut (dyn FnMut(Value) + Send),
) -> Result<(UpstreamMetrics, String), UpstreamError> {
    let started = Instant::now();
    let req = build_upstream_request(model, gemini, stream, include_usage);
    let mut metrics = UpstreamMetrics::default();
    let http = client();
    let mut builder = http
        .post(&req.url)
        .header("Content-Type", "application/json")
        .json(&req.payload);
    for (k, v) in &req.headers {
        if k.eq_ignore_ascii_case("content-type") {
            continue;
        }
        builder = builder.header(k.as_str(), v.as_str());
    }
    let response = builder
        .send()
        .await
        .map_err(|e| UpstreamError::new(format!("无法连接上游服务 {}: {}", req.url, e), 502, ""))?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = read_body_limited(response, 4 * 1024 * 1024).await?;
        return Err(UpstreamError::new(
            format!("上游返回 HTTP {}", status),
            status,
            body,
        ));
    }

    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let is_sse = content_type.contains("text/event-stream") || req.payload["stream"] == true;

    let terminal_seen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let first_emitted = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(-1));
    {
        let ts = terminal_seen.clone();
        let fe = first_emitted.clone();
        let mut translator = Translator::new(req.format.clone(), move |envelope| {
            let candidate = envelope
                .pointer("/response/candidates/0");
            if let Some(reason) = candidate.and_then(|c| c.get("finishReason")).and_then(|v| v.as_str()) {
                if reason != "OTHER" {
                    ts.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            if fe.load(std::sync::atomic::Ordering::Relaxed) < 0 {
                fe.store(started.elapsed().as_millis() as i64, std::sync::atomic::Ordering::Relaxed);
            }
            on_candidate(envelope);
        });

        if is_sse && content_type.contains("text/event-stream") {
            let mut buffer = String::new();
            let mut data_lines: Vec<String> = Vec::new();
            let dispatch = |data_lines: &mut Vec<String>, translator: &mut Translator<'_>| -> Result<(), UpstreamError> {
                let data = data_lines.join("\n");
                data_lines.clear();
                if data.is_empty() {
                    return Ok(());
                }
                if data.trim() == "[DONE]" {
                    terminal_seen.store(true, std::sync::atomic::Ordering::Relaxed);
                    return Ok(());
                }
                translator
                    .handle_stream_event(&data)
                    .map_err(|e| UpstreamError::new(e, 502, ""))?;
                Ok(())
            };
            let mut body = response.bytes_stream();
            loop {
                if let Some(rx) = cancel.as_ref() {
                    if *rx.borrow() {
                        return Ok((metrics, req.format));
                    }
                }
                let next = tokio::select! {
                    item = body.next() => item,
                    _ = async {
                        if let Some(mut rx) = cancel.clone() {
                            let _ = rx.changed().await;
                        } else {
                            std::future::pending::<()>().await;
                        }
                    } => {
                        return Ok((metrics, req.format));
                    }
                };
                let Some(chunk) = next else { break };
                let chunk = chunk.map_err(|e| UpstreamError::new(format!("上游流式读取失败：{}", e), 502, ""))?;
                buffer.push_str(&String::from_utf8_lossy(&chunk));
                if buffer.len() > 4 * 1024 * 1024 {
                    return Err(UpstreamError::new("上游 SSE 缓冲过大", 502, ""));
                }
                while let Some(pos) = buffer.find('\n') {
                    let line: String = buffer.drain(..=pos).collect();
                    let line = line.trim_end_matches(['\n', '\r']);
                    if line.is_empty() {
                        dispatch(&mut data_lines, &mut translator)?;
                    } else if let Some(data) = line.strip_prefix("data:") {
                        data_lines.push(data.strip_prefix(' ').unwrap_or(data).to_string());
                    }
                }
            }
            if !buffer.is_empty() {
                buffer.push('\n');
                while let Some(pos) = buffer.find('\n') {
                    let line: String = buffer.drain(..=pos).collect();
                    let line = line.trim_end_matches(['\n', '\r']);
                    if line.is_empty() {
                        dispatch(&mut data_lines, &mut translator)?;
                    } else if let Some(data) = line.strip_prefix("data:") {
                        data_lines.push(data.strip_prefix(' ').unwrap_or(data).to_string());
                    }
                }
            }
            dispatch(&mut data_lines, &mut translator)?;
        } else {
            let raw = read_body_limited(response, 4 * 1024 * 1024).await?;
            let json: Value = serde_json::from_str(&raw)
                .map_err(|_| UpstreamError::new("上游返回了非 JSON 响应", 502, raw))?;
            translator
                .handle_json(&json)
                .map_err(|e| UpstreamError::new(e, 502, ""))?;
        }

        if !terminal_seen.load(std::sync::atomic::Ordering::Relaxed) {
            translator.finish("STOP");
        }
        let usage = translator.usage();
        metrics.prompt_tokens = usage.prompt_tokens;
        metrics.completion_tokens = usage.completion_tokens;
    }
    metrics.duration_ms = started.elapsed().as_millis() as i64;
    let ttft = first_emitted.load(std::sync::atomic::Ordering::Relaxed);
    metrics.ttft_ms = Some(if ttft >= 0 { ttft } else { metrics.duration_ms });
    Ok((metrics, req.format))
}

fn push_unique_id(out: &mut Vec<String>, raw: &str) {
    let clean = raw.trim().trim_start_matches("models/").trim();
    if !clean.is_empty() && !out.iter().any(|existing| existing == clean) {
        out.push(clean.to_string());
    }
}

fn parse_model_list(json: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(data) = json.get("data").and_then(|v| v.as_array()) {
        for item in data {
            if let Some(id) = item
                .get("id")
                .or_else(|| item.get("name"))
                .and_then(|v| v.as_str())
            {
                push_unique_id(&mut out, id);
            }
        }
    }
    if let Some(models) = json.get("models").and_then(|v| v.as_array()) {
        for item in models {
            if let Some(id) = item
                .get("name")
                .or_else(|| item.get("id"))
                .and_then(|v| v.as_str())
            {
                push_unique_id(&mut out, id);
            }
        }
    }
    if let Some(arr) = json.as_array() {
        for item in arr {
            if let Some(id) = item
                .get("name")
                .or_else(|| item.get("id"))
                .and_then(|v| v.as_str())
            {
                push_unique_id(&mut out, id);
            }
        }
    }
    out
}

/// Fetch available model IDs from candidate listing URLs derived from the
/// configured protocol, endpoint and base URL.
pub async fn discover_models(model: &ModelConfig) -> Result<Vec<String>, UpstreamError> {
    let format = if model.api_format.is_empty() { "chat" } else { model.api_format.as_str() };
    let urls = discovery_urls(format, &model.base_url).map_err(|e| UpstreamError::new(e, 400, ""))?;
    let headers = auth_headers(model, format);
    let http = client();
    let mut last_error: Option<UpstreamError> = None;
    for url in urls {
        let mut builder = http.get(&url);
        for (key, value) in &headers {
            if key.eq_ignore_ascii_case("content-type") {
                continue;
            }
            builder = builder.header(key.as_str(), value.as_str());
        }
        let resp = match builder.send().await {
            Ok(resp) => resp,
            Err(e) => {
                last_error = Some(UpstreamError::new(
                    format!("获取模型列表失败：{}", e),
                    502,
                    "",
                ));
                continue;
            }
        };
        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let body = read_body_limited(resp, 4 * 1024 * 1024)
                .await
                .unwrap_or_default();
            last_error = Some(UpstreamError::new(
                format!("获取模型列表失败：HTTP {}", status),
                status,
                body,
            ));
            continue;
        }
        let body = read_body_limited(resp, 4 * 1024 * 1024).await?;
        let json: Value = match serde_json::from_str(&body) {
            Ok(json) => json,
            Err(_) => {
                last_error = Some(UpstreamError::new("上游模型列表不是有效的 JSON", 502, body));
                continue;
            }
        };
        let models = parse_model_list(&json);
        if !models.is_empty() {
            return Ok(models);
        }
        last_error = Some(UpstreamError::new("上游未返回任何模型", 502, body));
    }
    Err(last_error.unwrap_or_else(|| UpstreamError::new("没有可用的模型列表地址", 404, "")))
}

/// Output tokens divided by decode time (excluding first-token latency).
fn speed_tokens_per_second(metrics: &UpstreamMetrics) -> f64 {
    if metrics.completion_tokens <= 0 {
        return 0.0;
    }
    let total_ms = metrics.duration_ms.max(1);
    let decode_ms = match metrics.ttft_ms {
        Some(ttft) if ttft >= 0 && total_ms.saturating_sub(ttft) >= 20 => total_ms - ttft,
        _ => total_ms,
    };
    ((metrics.completion_tokens as f64 * 1000.0 / decode_ms as f64) * 10.0).round() / 10.0
}

/// Rough token estimate used only when a provider omits streaming usage.
fn estimate_tokens(text: &str) -> i64 {
    let mut cjk = 0.0;
    let mut words = 0;
    let mut in_word = false;
    for ch in text.chars() {
        if is_cjk(ch) {
            cjk += 1.0;
            in_word = false;
        } else if ch.is_alphanumeric() {
            if !in_word {
                words += 1;
                in_word = true;
            }
        } else {
            in_word = false;
        }
    }
    (cjk + words as f64 * 1.3).round() as i64
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2FA1F
    )
}

async fn run_speed_probe(
    model: &ModelConfig,
    include_usage: bool,
) -> Result<(UpstreamMetrics, String), UpstreamError> {
    let gemini = json!({
        "contents": [{
            "role": "user",
            "parts": [{"text": "Write a 150-word description of a sunrise over the ocean. Output only the description."}]
        }],
        "generationConfig": {"maxOutputTokens": 512, "temperature": 0},
    });
    let mut output = String::new();
    let result = stream_upstream_inner(
        model,
        &gemini,
        true,
        None,
        include_usage,
        &mut |envelope| {
            if let Some(parts) = envelope
                .pointer("/response/candidates/0/content/parts")
                .and_then(|v| v.as_array())
            {
                for part in parts {
                    if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                        output.push_str(text);
                    }
                }
            }
        },
    )
    .await;
    result.map(|(metrics, _)| (metrics, output))
}

/// Run a generation probe long enough to measure decoding speed, not latency.
pub async fn test_model(model: &ModelConfig) -> Result<Value, UpstreamError> {
    // Speed tests measure plain decoding, so disable the model's thinking settings.
    let mut probe = model.clone();
    probe.supports_thinking = false;
    probe.reasoning_effort.clear();
    probe.thinking_effort.clear();
    probe.thinking_budget_tokens = 0;
    let format = if probe.api_format.is_empty() {
        "chat"
    } else {
        probe.api_format.as_str()
    };
    let ask_usage = format == "chat";
    let (mut metrics, output) = match run_speed_probe(&probe, ask_usage).await {
        Ok(v) => v,
        Err(e) if ask_usage && matches!(e.status, 400 | 422) => run_speed_probe(&probe, false).await?,
        Err(e) => return Err(e),
    };
    if metrics.completion_tokens <= 0 {
        metrics.completion_tokens = estimate_tokens(&output);
    }
    let tokens_per_second = speed_tokens_per_second(&metrics);
    Ok(json!({"ok": true, "tokensPerSecond": tokens_per_second}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics(tokens: i64, total_ms: i64, ttft_ms: Option<i64>) -> UpstreamMetrics {
        UpstreamMetrics {
            ttft_ms,
            duration_ms: total_ms,
            prompt_tokens: 0,
            completion_tokens: tokens,
        }
    }

    #[test]
    fn speed_excludes_first_token_latency() {
        assert_eq!(speed_tokens_per_second(&metrics(200, 1500, Some(500))), 200.0);
    }

    #[test]
    fn speed_falls_back_to_total_time_without_streaming_window() {
        assert_eq!(speed_tokens_per_second(&metrics(200, 1000, Some(1000))), 200.0);
        assert_eq!(speed_tokens_per_second(&metrics(200, 1000, Some(995))), 200.0);
    }

    #[test]
    fn speed_is_zero_without_tokens() {
        assert_eq!(speed_tokens_per_second(&metrics(0, 1000, Some(100))), 0.0);
    }

    #[test]
    fn estimates_tokens_for_english_and_chinese() {
        assert_eq!(estimate_tokens("one two three four five six seven eight nine ten"), 13);
        assert_eq!(estimate_tokens("你好，世界"), 4);
        assert_eq!(estimate_tokens(""), 0);
    }
}
