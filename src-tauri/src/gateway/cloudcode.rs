use crate::gateway::catalog::{build_catalog, resolve_model_from_request};
use crate::gateway::settings::detail_mode_enabled;
use crate::gateway::store::{record_call, NewCall};
use crate::gateway::upstream::stream_upstream;
use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::convert::Infallible;
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;

const PROJECT: &str = "byok-local";
const DETAIL_LIMIT_BYTES: usize = 512 * 1024;

/// Serialize detail data with a safety cap so a very large request/response
/// cannot bloat the local database. Oversized values are stored as a marked
/// preview object instead of invalid truncated JSON.
fn detail_json(value: &Value) -> Option<String> {
    let text = serde_json::to_string(value).ok()?;
    if text.len() <= DETAIL_LIMIT_BYTES {
        return Some(text);
    }
    let mut end = DETAIL_LIMIT_BYTES;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    Some(
        json!({
            "truncated": true,
            "limitBytes": DETAIL_LIMIT_BYTES,
            "preview": &text[..end],
        })
        .to_string(),
    )
}

fn detail_from_value(value: &Value, enabled: bool) -> Option<String> {
    if enabled {
        detail_json(value)
    } else {
        None
    }
}

fn tier() -> Value {
    json!({
        "id": "byok-local-tier",
        "name": "BYOK Local",
        "description": "本地自定义模型通道",
        "isDefault": true,
        "usesGcpTos": false,
    })
}

fn stub(action: &str, body: &Value) -> Option<Value> {
    let t = tier();
    match action {
        "v1internal:loadCodeAssist" => Some(json!({
            "currentTier": t,
            "paidTier": t,
            "allowedTiers": [t],
            "cloudaicompanionProject": PROJECT,
        })),
        "v1internal:onboardUser" => Some(json!({
            "done": true,
            "response": {"cloudaicompanionProject": {"id": PROJECT}},
        })),
        "v1internal:fetchAvailableModels" => build_catalog().ok(),
        "v1internal:fetchUserInfo" | "v1internal:getCodeAssistGlobalUserSetting" => Some(json!({
            "userSettings": {"telemetryEnabled": false, "userDataCollectionForceDisabled": true}
        })),
        "v1internal:fetchAdminControls" => Some(json!({})),
        "v1internal:listExperiments" => Some(json!({"flags": []})),
        "v1internal:retrieveUserQuota" => Some(json!({"buckets": []})),
        "v1internal:retrieveUserQuotaSummary" => Some(json!({
            "buckets": [], "groups": [], "description": "BYOK local"
        })),
        "v1internal:countTokens" => {
            let contents = body
                .get("request")
                .and_then(|r| r.get("contents"))
                .or_else(|| body.get("contents"))
                .unwrap_or(&Value::Null);
            let chars = contents.to_string().len();
            Some(json!({"totalTokens": (chars + 3) / 4}))
        }
        "v1internal:fetchCodeCustomizationState" => Some(json!({"customizationState": "DISABLED"})),
        "v1internal:listRemoteRepositories" => Some(json!({"remoteRepositories": []})),
        "v1internal:listModelConfigs" => Some(json!({"modelConfigs": []})),
        "v1internal:checkUrlAntivirus" => Some(json!({"safe": true})),
        "v1internal:checkUrlDenylist" => Some(json!({"denied": false})),
        "v1internal:recordCodeAssistMetrics" | "v1internal:recordTrajectoryAnalytics"
        | "v1internal:completeCode" | "v1internal:tabChat" => Some(json!({})),
        "v1internal:setUserSettings" => Some(json!({"userSettings": {}})),
        _ => None,
    }
}

fn json_error(status: StatusCode, message: impl AsRef<str>) -> Response<Body> {
    (status, Json(json!({"error": {"message": message.as_ref()}}))).into_response()
}

fn merge_responses(responses: &[Value]) -> Value {
    let mut parts = Vec::new();
    let mut finish_reason = "STOP".to_string();
    let mut usage_metadata = None;
    for response in responses {
        if let Some(cands) = response.get("candidates").and_then(|v| v.as_array()) {
            for candidate in cands {
                if let Some(p) = candidate.pointer("/content/parts").and_then(|v| v.as_array()) {
                    parts.extend(p.iter().cloned());
                }
                if let Some(reason) = candidate.get("finishReason").and_then(|v| v.as_str()) {
                    if reason != "OTHER" {
                        finish_reason = reason.to_string();
                    }
                }
            }
        }
        if let Some(u) = response.get("usageMetadata") {
            usage_metadata = Some(u.clone());
        }
    }
    let mut merged = json!({
        "candidates": [{
            "content": {"parts": parts, "role": "model"},
            "finishReason": finish_reason,
            "index": 0,
        }]
    });
    if let Some(u) = usage_metadata {
        merged["usageMetadata"] = u;
    }
    merged
}

async fn handle_generation(body: Value, stream: bool) -> Response<Body> {
    let Ok(Some(model)) = resolve_model_from_request(&body) else {
        return json_error(
            StatusCode::BAD_REQUEST,
            "找不到已启用的自定义模型，请先在控制台添加并启用模型。",
        );
    };
    if !model.enabled {
        return json_error(
            StatusCode::BAD_REQUEST,
            "找不到已启用的自定义模型，请先在控制台添加并启用模型。",
        );
    }
    let gemini = body.get("request").cloned().unwrap_or(body.clone());
    let model_id = model.id.clone();
    let model_name = model.display_name.clone();
    let detail_mode = detail_mode_enabled();
    let request_data = detail_from_value(&gemini, detail_mode);

    if stream {
        let (tx, rx) = mpsc::unbounded_channel::<Result<Event, Infallible>>();
        let model_for_task = model.clone();
        let request_detail = request_data.clone();
        tokio::spawn(async move {
            let started = std::time::Instant::now();
            let mut emitted = false;
            let mut ttft_ms: Option<i64> = None;
            let mut responses: Vec<Value> = Vec::new();
            let result = stream_upstream(
                &model_for_task,
                &gemini,
                true,
                None,
                &mut |envelope| {
                    if !emitted {
                        ttft_ms = Some(started.elapsed().as_millis() as i64);
                        emitted = true;
                    }
                    if detail_mode {
                        if let Some(response) = envelope.get("response") {
                            responses.push(response.clone());
                        }
                    }
                    let event = Event::default().json_data(envelope).unwrap_or_else(|_| {
                        Event::default().data("{}")
                    });
                    let _ = tx.send(Ok(event));
                },
            )
            .await;
            match result {
                Ok((metrics, _)) => {
                    let response_data = if detail_mode {
                        detail_json(&merge_responses(&responses))
                    } else {
                        None
                    };
                    let _ = record_call(&NewCall {
                        model_id: Some(model_id.clone()),
                        model_name: Some(model_name.clone()),
                        status: 200,
                        stream: true,
                        ttft_ms,
                        duration_ms: Some(metrics.duration_ms),
                        prompt_tokens: metrics.prompt_tokens,
                        completion_tokens: metrics.completion_tokens,
                        error: if emitted { None } else { Some("上游未返回任何内容".to_string()) },
                        request_data: request_detail,
                        response_data,
                    });
                }
                Err(err) => {
                    let message_text = err.to_string();
                    let response_data = detail_json(&json!({"error": message_text}));
                    let _ = record_call(&NewCall {
                        model_id: Some(model_id.clone()),
                        model_name: Some(model_name.clone()),
                        status: err.status as i64,
                        stream: true,
                        ttft_ms,
                        duration_ms: ttft_ms,
                        prompt_tokens: 0,
                        completion_tokens: 0,
                        error: Some(message_text.clone()),
                        request_data: request_detail,
                        response_data: if detail_mode { response_data } else { None },
                    });
                    let message = json!({"error": {"message": message_text}}).to_string();
                    let _ = tx.send(Ok(Event::default().event("error").data(message)));
                }
            }
        });
        let sse = Sse::new(UnboundedReceiverStream::new(rx));
        let mut resp = sse.into_response();
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("no-cache"),
        );
        resp.headers_mut().insert(
            "x-accel-buffering",
            header::HeaderValue::from_static("no"),
        );
        resp
    } else {
        let mut chunks: Vec<Value> = Vec::new();
        let mut emitted = false;
        let mut ttft_ms: Option<i64> = None;
        match stream_upstream(
            &model,
            &gemini,
            false,
            None,
            &mut |envelope| {
                if !emitted {
                    ttft_ms = Some(chrono::Utc::now().timestamp_millis());
                    emitted = true;
                }
                chunks.push(envelope["response"].clone());
            },
        )
        .await
        {
            Ok((metrics, _)) => {
                let merged = merge_responses(&chunks);
                let response_data = detail_from_value(&merged, detail_mode);
                let _ = record_call(&NewCall {
                    model_id: Some(model_id.clone()),
                    model_name: Some(model_name.clone()),
                    status: 200,
                    stream: false,
                    ttft_ms: metrics.ttft_ms.or(ttft_ms),
                    duration_ms: Some(metrics.duration_ms),
                    prompt_tokens: metrics.prompt_tokens,
                    completion_tokens: metrics.completion_tokens,
                    error: if emitted { None } else { Some("上游未返回任何内容".to_string()) },
                    request_data,
                    response_data,
                });
                (
                    StatusCode::OK,
                    Json(json!({"response": merged, "traceId": "", "metadata": {}})),
                )
                    .into_response()
            }
            Err(err) => {
                let message_text = err.to_string();
                let response_data = detail_from_value(&json!({"error": message_text}), detail_mode);
                let _ = record_call(&NewCall {
                    model_id: Some(model_id.clone()),
                    model_name: Some(model_name.clone()),
                    status: err.status as i64,
                    stream: false,
                    ttft_ms,
                    duration_ms: ttft_ms,
                    prompt_tokens: 0,
                    completion_tokens: 0,
                    error: Some(message_text),
                    request_data,
                    response_data,
                });
                json_error(
                    StatusCode::from_u16(err.status).unwrap_or(StatusCode::BAD_GATEWAY),
                    err.to_string(),
                )
            }
        }
    }
}

/// Handle all requests under `/v1internal:*` and `/v1internal/*`.
pub async fn handle_cloudcode(req: Request<Body>) -> Response<Body> {
    let uri = req.uri().clone();
    let action = uri.path().trim_start_matches('/').to_string();
    let query = uri.query().unwrap_or("");
    let body: Value = if req.method() == axum::http::Method::POST {
        match to_bytes(req.into_body(), 16 * 1024 * 1024).await {
            Ok(bytes) if bytes.is_empty() => json!({}),
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(v) => v,
                Err(_) => return json_error(StatusCode::BAD_REQUEST, "无效的请求 JSON"),
            },
            Err(_) => return json_error(StatusCode::PAYLOAD_TOO_LARGE, "请求体超过 16MB 上限"),
        }
    } else {
        json!({})
    };

    if action == "v1internal:generateContent" || action == "v1internal:streamGenerateContent" {
        let stream = action.ends_with("streamGenerateContent")
            || query.contains("alt=sse")
            || query.split('&').any(|p| p == "alt=sse");
        return handle_generation(body, stream).await;
    }
    if let Some(response) = stub(&action, &body) {
        return (StatusCode::OK, Json(response)).into_response();
    }
    if uri.path().starts_with("/v1internal/") {
        return (StatusCode::OK, Json(json!({"done": true}))).into_response();
    }
    json_error(
        StatusCode::NOT_FOUND,
        format!("未知的 Cloud Code 接口：{}", uri.path()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_json_keeps_small_values_and_marks_oversized_payloads() {
        let small = detail_json(&json!({"text": "hello"})).unwrap();
        assert_eq!(small, r#"{"text":"hello"}"#);
        let large = detail_json(&json!({"text": "你".repeat(300_000)})).unwrap();
        let parsed: Value = serde_json::from_str(&large).unwrap();
        assert_eq!(parsed["truncated"], true);
        assert_eq!(parsed["limitBytes"], DETAIL_LIMIT_BYTES);
        assert!(parsed["preview"].as_str().unwrap().len() <= DETAIL_LIMIT_BYTES);
        assert!(detail_from_value(&json!({"a": 1}), false).is_none());
    }
}
