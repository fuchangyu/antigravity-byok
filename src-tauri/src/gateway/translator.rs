use crate::gateway::model_config::{request_url, reserved_extra_key};
use crate::gateway::store::ModelConfig;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use uuid::Uuid;

pub struct UpstreamRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub payload: Value,
    pub format: String,
}

pub struct Usage {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
}

fn get<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.get(key).unwrap_or(&Value::Null)
}

fn as_str(v: &Value) -> Option<&str> {
    v.as_str()
}

fn normalize_schema(schema: &Value) -> Value {
    if !schema.is_object() {
        return json!({"type": "object", "properties": {}});
    }
    let mut clone = schema.clone();
    fn walk(node: &mut Value) {
        let Some(obj) = node.as_object_mut() else { return };
        if let Some(t) = obj.get("type").and_then(|v| v.as_str()).map(|s| s.to_lowercase()) {
            obj.insert("type".to_string(), json!(t));
        }
        for key in ["minLength", "maxLength", "minItems", "maxItems", "minProperties", "maxProperties"] {
            if let Some(s) = obj.get(key).and_then(|v| v.as_str()) {
                if let Ok(n) = s.parse::<i64>() {
                    obj.insert(key.to_string(), json!(n));
                }
            }
        }
        if let Some(props) = obj.get_mut("properties").and_then(|v| v.as_object_mut()) {
            for value in props.values_mut() {
                walk(value);
            }
        }
        if let Some(items) = obj.get_mut("items") {
            if let Some(arr) = items.as_array_mut() {
                for item in arr {
                    walk(item);
                }
            } else if items.is_object() {
                walk(items);
            }
        }
        for key in ["allOf", "anyOf", "oneOf"] {
            if let Some(arr) = obj.get_mut(key).and_then(|v| v.as_array_mut()) {
                for item in arr {
                    walk(item);
                }
            }
        }
    }
    walk(&mut clone);
    if clone["type"] == "object" && clone.get("properties").is_none() {
        clone["properties"] = json!({});
    }
    clone
}

fn text_of(parts: &Value) -> String {
    let mut out = String::new();
    if let Some(arr) = parts.as_array() {
        for p in arr {
            if p.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                continue;
            }
            if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                out.push_str(t);
            }
        }
    }
    out
}

fn image_source(part: &Value) -> Option<(String, String)> {
    if let Some(data) = part.pointer("/inlineData/data").and_then(|v| v.as_str()) {
        let media_type = part
            .pointer("/inlineData/mimeType")
            .and_then(|v| v.as_str())
            .unwrap_or("image/png")
            .to_string();
        return Some((media_type, data.to_string()));
    }
    let uri = part.pointer("/fileData/fileUri").and_then(|v| v.as_str())?;
    let rest = uri.strip_prefix("data:")?;
    let (media_type, data) = rest.split_once(";base64,")?;
    Some((media_type.to_string(), data.to_string()))
}

fn stringify(value: &Value) -> String {
    match value {
        Value::Null => "{}".to_string(),
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn parse_args(value: &Value) -> Value {
    match value {
        Value::String(s) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
        Value::Object(_) => value.clone(),
        _ => json!({}),
    }
}

fn tool_declarations(gemini: &Value) -> Vec<Value> {
    let mut list = Vec::new();
    if let Some(tools) = get(gemini, "tools").as_array() {
        for group in tools {
            if let Some(fns) = group.get("functionDeclarations").and_then(|v| v.as_array()) {
                for f in fns {
                    let Some(name) = f.get("name").and_then(|v| v.as_str()) else { continue };
                    let params = f
                        .get("parametersJsonSchema")
                        .or_else(|| f.get("parameters"));
                    list.push(json!({
                        "name": name,
                        "description": as_str(get(f, "description")).unwrap_or(""),
                        "parameters": normalize_schema(params.unwrap_or(&Value::Null)),
                    }));
                }
            }
        }
    }
    list
}

fn short_uuid() -> String {
    Uuid::new_v4().simple().to_string()[..12].to_string()
}

fn response_item_text(item: &Value) -> Option<String> {
    let content = item.get("content")?.as_array()?;
    let mut text = String::new();
    for part in content {
        match part.get("type").and_then(|v| v.as_str()) {
            Some("output_text") | Some("text") | Some("input_text") | None => {
                if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                    text.push_str(t);
                }
            }
            _ => {}
        }
    }
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Gemini GenerateContentRequest → OpenAI Chat Completions request body.
pub fn gemini_to_openai(gemini: &Value, model: &ModelConfig) -> Value {
    let mut messages = Vec::new();
    if let Some(system) = gemini.pointer("/systemInstruction/parts") {
        let text = text_of(system);
        if !text.is_empty() {
            messages.push(json!({"role": "system", "content": text}));
        }
    }
    let mut pending_tool_call_ids: BTreeMap<String, String> = BTreeMap::new();
    if let Some(contents) = get(gemini, "contents").as_array() {
        for item in contents {
            let parts = get(item, "parts").as_array().cloned().unwrap_or_default();
            let role = if as_str(get(item, "role")) == Some("model") { "assistant" } else { "user" };
            let has_call = parts.iter().any(|p| p.get("functionCall").is_some());
            let has_response = parts.iter().any(|p| p.get("functionResponse").is_some());
            if has_call && role == "assistant" {
                let content = text_of(&Value::Array(parts.clone()));
                let reasoning: String = parts
                    .iter()
                    .filter(|p| p.get("thought").and_then(|v| v.as_bool()).unwrap_or(false))
                    .filter_map(|p| p.get("text").and_then(|v| v.as_str()))
                    .collect();
                let mut tool_calls = Vec::new();
                for part in &parts {
                    let Some(call) = part.get("functionCall") else { continue };
                    let id = as_str(get(call, "id"))
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("call_{}", short_uuid()));
                    if let Some(name) = as_str(get(call, "name")) {
                        if get(call, "id").as_str().is_some() {
                            pending_tool_call_ids.insert(name.to_string(), id.clone());
                        }
                    }
                    tool_calls.push(json!({
                        "id": id,
                        "type": "function",
                        "function": {
                            "name": as_str(get(call, "name")).unwrap_or(""),
                            "arguments": stringify(get(call, "args")),
                        }
                    }));
                }
                let mut msg = json!({
                    "role": "assistant",
                    "content": if content.is_empty() { Value::Null } else { json!(content) },
                    "tool_calls": tool_calls,
                });
                if !reasoning.is_empty() {
                    msg["reasoning_content"] = json!(reasoning);
                }
                messages.push(msg);
            } else if has_response {
                for part in &parts {
                    if let Some(resp) = part.get("functionResponse") {
                        let id = as_str(get(resp, "id"))
                            .map(|s| s.to_string())
                            .or_else(|| as_str(get(resp, "name")).and_then(|n| pending_tool_call_ids.get(n).cloned()))
                            .unwrap_or_else(|| format!("call_{}", as_str(get(resp, "name")).unwrap_or("")));
                        messages.push(json!({
                            "role": "tool",
                            "tool_call_id": id,
                            "content": stringify(get(resp, "response")),
                        }));
                    } else if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                        if !part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                            messages.push(json!({"role": "user", "content": text}));
                        }
                    }
                }
            } else {
                let mut content = Vec::new();
                for part in &parts {
                    if part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                        continue;
                    }
                    if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                        content.push(json!({"type": "text", "text": text}));
                    }
                    if let Some((media_type, data)) = image_source(part) {
                        content.push(json!({
                            "type": "image_url",
                            "image_url": {"url": format!("data:{};base64,{}", media_type, data)}
                        }));
                    }
                }
                if !content.is_empty() {
                    let only_text = content.iter().all(|c| c["type"] == "text");
                    let body = if only_text {
                        Value::String(
                            content.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n"),
                        )
                    } else {
                        Value::Array(content)
                    };
                    messages.push(json!({"role": role, "content": body}));
                }
            }
        }
    }

    let cfg = get(gemini, "generationConfig");
    let max_tokens = cfg
        .get("maxOutputTokens")
        .and_then(|v| v.as_i64())
        .unwrap_or(model.max_output_tokens);
    let declarations = tool_declarations(gemini);
    let mut payload = json!({
        "model": model.model_id,
        "messages": messages,
        "stream": true,
        "max_tokens": max_tokens,
    });
    if let Some(t) = cfg.get("temperature") {
        payload["temperature"] = t.clone();
    }
    if let Some(t) = cfg.get("topP") {
        payload["top_p"] = t.clone();
    }
    if let Some(s) = cfg.get("stopSequences") {
        payload["stop"] = s.clone();
    }
    if !declarations.is_empty() {
        payload["tools"] = Value::Array(
            declarations
                .iter()
                .map(|f| json!({"type": "function", "function": f}))
                .collect(),
        );
    }
    if !model.reasoning_effort.is_empty() {
        payload["reasoning_effort"] = json!(model.reasoning_effort);
    } else if model.supports_thinking
        && cfg.pointer("/thinkingConfig/thinkingBudget").and_then(|v| v.as_i64()).unwrap_or(0) > 0
    {
        let budget = cfg.pointer("/thinkingConfig/thinkingBudget").and_then(|v| v.as_i64()).unwrap_or(0);
        payload["reasoning_effort"] = json!(if budget >= 8192 { "high" } else { "medium" });
    }
    match gemini.pointer("/toolConfig/functionCallingConfig/mode").and_then(|v| v.as_str()) {
        Some("ANY") => { payload["tool_choice"] = json!("required"); }
        Some("NONE") => {
            if let Some(m) = payload.as_object_mut() {
                m.remove("tools");
            }
        }
        _ => {}
    };
    payload
}

fn responses_input(gemini: &Value) -> Vec<Value> {
    let mut items = Vec::new();
    let mut pending_ids: BTreeMap<String, String> = BTreeMap::new();
    let Some(contents) = get(gemini, "contents").as_array() else {
        return items;
    };
    for content in contents {
        let parts = get(content, "parts").as_array().cloned().unwrap_or_default();
        let is_model = as_str(get(content, "role")) == Some("model");
        let mut text = String::new();
        let mut images: Vec<Value> = Vec::new();
        let mut calls: Vec<Value> = Vec::new();
        let mut outputs: Vec<Value> = Vec::new();
        for part in &parts {
            if let Some(call) = part.get("functionCall") {
                let id = as_str(get(call, "id"))
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("call_{}", short_uuid()));
                if let Some(name) = as_str(get(call, "name")) {
                    pending_ids.insert(name.to_string(), id.clone());
                }
                calls.push(json!({
                    "type": "function_call",
                    "call_id": id,
                    "name": as_str(get(call, "name")).unwrap_or(""),
                    "arguments": stringify(get(call, "args")),
                }));
            } else if let Some(resp) = part.get("functionResponse") {
                let id = as_str(get(resp, "id"))
                    .map(|s| s.to_string())
                    .or_else(|| {
                        as_str(get(resp, "name")).and_then(|name| pending_ids.get(name).cloned())
                    })
                    .unwrap_or_else(|| format!("call_{}", short_uuid()));
                outputs.push(json!({
                    "type": "function_call_output",
                    "call_id": id,
                    "output": stringify(get(resp, "response")),
                }));
            } else if part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                continue;
            } else if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                text.push_str(t);
            } else if let Some((media_type, data)) = image_source(part) {
                images.push(json!({
                    "type": "input_image",
                    "image_url": format!("data:{};base64,{}", media_type, data),
                }));
            }
        }
        if is_model {
            if !text.is_empty() {
                items.push(json!({
                    "role": "assistant",
                    "content": [{"type": "output_text", "text": text}],
                }));
            }
            items.extend(calls);
            items.extend(outputs);
        } else {
            if !images.is_empty() {
                let mut content = Vec::new();
                if !text.is_empty() {
                    content.push(json!({"type": "input_text", "text": text}));
                }
                content.extend(images);
                items.push(json!({"role": "user", "content": content}));
            } else if !text.is_empty() {
                items.push(json!({"role": "user", "content": text}));
            }
            items.extend(outputs);
            items.extend(calls);
        }
    }
    items
}

/// Gemini GenerateContentRequest → OpenAI Responses API request body.
pub fn gemini_to_responses(gemini: &Value, model: &ModelConfig) -> Value {
    let instructions = gemini
        .get("systemInstruction")
        .map(|s| text_of(get(s, "parts")))
        .unwrap_or_default();
    let cfg = get(gemini, "generationConfig");
    let max_tokens = cfg
        .get("maxOutputTokens")
        .and_then(|v| v.as_i64())
        .unwrap_or(model.max_output_tokens);
    let declarations = tool_declarations(gemini);
    let mut payload = json!({
        "model": model.model_id,
        "input": responses_input(gemini),
        "stream": true,
        "max_output_tokens": max_tokens,
    });
    if !instructions.is_empty() {
        payload["instructions"] = json!(instructions);
    }
    if let Some(t) = cfg.get("temperature") {
        payload["temperature"] = t.clone();
    }
    if let Some(t) = cfg.get("topP") {
        payload["top_p"] = t.clone();
    }
    if !declarations.is_empty() {
        payload["tools"] = Value::Array(
            declarations
                .iter()
                .map(|f| {
                    json!({
                        "type": "function",
                        "name": f["name"],
                        "description": f["description"],
                        "parameters": f["parameters"],
                        "strict": false,
                    })
                })
                .collect(),
        );
    }
    let effort = if !model.reasoning_effort.is_empty() {
        model.reasoning_effort.clone()
    } else if model.supports_thinking {
        let budget = cfg
            .pointer("/thinkingConfig/thinkingBudget")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if budget > 0 {
            if budget >= 8192 { "high".to_string() } else { "medium".to_string() }
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    if !effort.is_empty() {
        payload["reasoning"] = json!({"effort": effort, "summary": "auto"});
    }
    match gemini.pointer("/toolConfig/functionCallingConfig/mode").and_then(|v| v.as_str()) {
        Some("ANY") if !declarations.is_empty() => {
            payload["tool_choice"] = json!("required");
        }
        Some("NONE") => {
            if let Some(obj) = payload.as_object_mut() {
                obj.remove("tools");
            }
        }
        _ => {}
    }
    payload
}

/// Gemini GenerateContentRequest → Anthropic Messages request body.
pub fn gemini_to_anthropic(gemini: &Value, model: &ModelConfig) -> Value {
    let system = gemini
        .get("systemInstruction")
        .map(|s| text_of(get(s, "parts")))
        .unwrap_or_default();
    let mut messages = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();
    let flush = |messages: &mut Vec<Value>, pending: &mut Vec<Value>| {
        if !pending.is_empty() {
            messages.push(json!({"role": "user", "content": std::mem::take(pending)}));
        }
    };
    if let Some(contents) = get(gemini, "contents").as_array() {
        for item in contents {
            let parts = get(item, "parts").as_array().cloned().unwrap_or_default();
            let role = if as_str(get(item, "role")) == Some("model") { "assistant" } else { "user" };
            if !parts.iter().any(|p| p.get("functionResponse").is_some()) {
                flush(&mut messages, &mut pending_tool_results);
            }
            let mut content = Vec::new();
            for part in &parts {
                if let Some(call) = part.get("functionCall") {
                    let id = as_str(get(call, "id"))
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("toolu_{}", short_uuid()));
                    content.push(json!({
                        "type": "tool_use",
                        "id": id,
                        "name": as_str(get(call, "name")).unwrap_or(""),
                        "input": get(call, "args"),
                    }));
                } else if let Some(resp) = part.get("functionResponse") {
                    let id = as_str(get(resp, "id"))
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("toolu_{}", as_str(get(resp, "name")).unwrap_or("")));
                    pending_tool_results.push(json!({
                        "type": "tool_result",
                        "tool_use_id": id,
                        "content": stringify(get(resp, "response")),
                    }));
                } else if part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                    if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                        content.push(json!({"type": "thinking", "thinking": text}));
                    }
                } else if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                    content.push(json!({"type": "text", "text": text}));
                }
                if let Some((media_type, data)) = image_source(part) {
                    content.push(json!({
                        "type": "image",
                        "source": {"type": "base64", "media_type": media_type, "data": data}
                    }));
                }
            }
            if !content.is_empty() {
                messages.push(json!({"role": role, "content": content}));
            }
        }
    }
    flush(&mut messages, &mut pending_tool_results);

    let cfg = get(gemini, "generationConfig");
    let max_tokens = cfg
        .get("maxOutputTokens")
        .and_then(|v| v.as_i64())
        .unwrap_or(model.max_output_tokens);
    let declarations = tool_declarations(gemini);
    let mut payload = json!({
        "model": model.model_id,
        "max_tokens": max_tokens,
        "messages": messages,
        "stream": true,
    });
    if !system.is_empty() {
        payload["system"] = json!(system);
    }
    if let Some(t) = cfg.get("temperature") {
        payload["temperature"] = t.clone();
    }
    if let Some(t) = cfg.get("topP") {
        payload["top_p"] = t.clone();
    }
    if let Some(s) = cfg.get("stopSequences") {
        payload["stop_sequences"] = s.clone();
    }
    if !declarations.is_empty() {
        payload["tools"] = Value::Array(
            declarations
                .iter()
                .map(|f| json!({
                    "name": f["name"],
                    "description": f["description"],
                    "input_schema": f["parameters"],
                }))
                .collect(),
        );
    }
    match gemini.pointer("/toolConfig/functionCallingConfig/mode").and_then(|v| v.as_str()) {
        Some("ANY") if !declarations.is_empty() => {
            payload["tool_choice"] = json!({"type": "any"});
        }
        Some("NONE") => {
            if let Some(obj) = payload.as_object_mut() {
                obj.remove("tools");
            }
        }
        _ => {}
    }
    payload
}

fn merge_extra(payload: &mut Value, extra: &Value) {
    let Some(obj) = payload.as_object_mut() else { return };
    let Some(extra_obj) = extra.as_object() else { return };
    for (k, v) in extra_obj {
        // The gateway owns these fields; never let extra params replace them.
        if reserved_extra_key(k) {
            continue;
        }
        obj.insert(k.clone(), v.clone());
    }
}

fn apply_extra(payload: &mut Value, model: &ModelConfig) {
    if model.extra_body_enabled {
        merge_extra(payload, &model.extra_body);
    }
}

/// Headers for upstream requests: protocol auth, required protocol headers and,
/// when enabled, user supplied custom headers. Custom headers never replace
/// gateway-owned auth/content headers or hop-by-hop headers.
pub fn auth_headers(model: &ModelConfig, format: &str) -> Vec<(String, String)> {
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    if !model.api_key.is_empty() {
        let (name, value) = match format {
            "generateContent" => ("x-goog-api-key", model.api_key.clone()),
            "messages" => ("x-api-key", model.api_key.clone()),
            _ => ("Authorization", format!("Bearer {}", model.api_key)),
        };
        headers.push((name.to_string(), value));
    }
    if format == "messages" {
        headers.push(("anthropic-version".to_string(), "2023-06-01".to_string()));
    }
    if model.custom_headers_enabled {
        if let Some(custom) = model.custom_headers.as_object() {
            for (key, value) in custom {
                let name = key.trim();
                if name.is_empty() {
                    continue;
                }
                let lower = name.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "host" | "content-length" | "connection" | "transfer-encoding"
                ) {
                    continue;
                }
                if headers
                    .iter()
                    .any(|(existing, _)| existing.eq_ignore_ascii_case(name))
                {
                    continue;
                }
                headers.push((name.to_string(), stringify(value)));
            }
        }
    }
    headers
}

/// Resolve upstream URL, headers and body for the configured protocol.
pub fn build_upstream_request(
    model: &ModelConfig,
    gemini: &Value,
    stream: bool,
    include_usage: bool,
) -> UpstreamRequest {
    let format = if model.api_format.is_empty() { "chat" } else { &model.api_format };
    let url = request_url(model, stream).unwrap_or_else(|_| model.base_url.trim_end_matches('/').to_string());
    let payload = match format {
        "generateContent" => {
            let mut p = gemini.clone();
            if let Some(obj) = p.as_object_mut() {
                if let Some(sys) = obj.remove("systemInstruction") {
                    obj.insert("system".to_string(), json!({"parts": get(&sys, "parts")}));
                }
            }
            if let Some(obj) = p.as_object_mut() {
                if !obj.contains_key("generationConfig") {
                    obj.insert("generationConfig".to_string(), json!({}));
                }
                if let Some(cfg) = obj.get_mut("generationConfig").and_then(|v| v.as_object_mut()) {
                    if !model.reasoning_effort.is_empty() {
                        let budget = match model.reasoning_effort.as_str() {
                            "low" => 1024,
                            "medium" => 4096,
                            "high" => 8192,
                            "xhigh" => 16384,
                            "max" => 32768,
                            _ => 4096,
                        };
                        let entry = cfg
                            .entry("thinkingConfig")
                            .or_insert_with(|| json!({}));
                        if let Some(tc) = entry.as_object_mut() {
                            tc.insert("thinkingBudget".to_string(), json!(budget));
                            tc.insert("includeThoughts".to_string(), json!(true));
                        } else {
                            *entry = json!({"thinkingBudget": budget, "includeThoughts": true});
                        }
                    } else if model.supports_thinking {
                        let entry = cfg
                            .entry("thinkingConfig")
                            .or_insert_with(|| json!({}));
                        if let Some(tc) = entry.as_object_mut() {
                            tc.entry("includeThoughts").or_insert(json!(true));
                        } else {
                            *entry = json!({"includeThoughts": true});
                        }
                    }
                }
            }
            apply_extra(&mut p, model);
            p
        }
        "messages" => {
            let mut p = gemini_to_anthropic(gemini, model);
            p["stream"] = json!(stream);
            let max_tokens = p
                .get("max_tokens")
                .and_then(|v| v.as_i64())
                .unwrap_or(model.max_output_tokens);
            if model.thinking_budget_tokens > 0 {
                if max_tokens <= model.thinking_budget_tokens {
                    p["max_tokens"] = json!(model.thinking_budget_tokens.saturating_add(1024));
                }
                p["thinking"] = json!({
                    "type": "enabled",
                    "budget_tokens": model.thinking_budget_tokens,
                });
            } else if model.supports_thinking {
                p["thinking"] = json!({"type": "adaptive", "display": "summarized"});
            }
            if !model.thinking_effort.is_empty() {
                p["output_config"] = json!({"effort": model.thinking_effort});
            }
            apply_extra(&mut p, model);
            p
        }
        "responses" => {
            let mut p = gemini_to_responses(gemini, model);
            p["stream"] = json!(stream);
            apply_extra(&mut p, model);
            p
        }
        _ => {
            let mut p = gemini_to_openai(gemini, model);
            p["stream"] = json!(stream);
            if include_usage && stream && format == "chat" {
                p["stream_options"] = json!({"include_usage": true});
            }
            apply_extra(&mut p, model);
            p
        }
    };
    UpstreamRequest {
        url,
        headers: auth_headers(model, format),
        payload,
        format: format.to_string(),
    }
}

#[derive(Clone)]
struct ToolCallState {
    id: String,
    name: String,
    arguments: String,
}

pub struct Translator<'a> {
    format: String,
    emit: Box<dyn FnMut(Value) + Send + 'a>,
    reasoning: String,
    reasoning_emitted: bool,
    text: String,
    emitted_bytes: usize,
    tool_calls: BTreeMap<i64, ToolCallState>,
    usage: Usage,
    tools_emitted: bool,
    terminated: bool,
}

impl<'a> Translator<'a> {
    pub fn new<F>(format: String, emit: F) -> Self
    where
        F: FnMut(Value) + Send + 'a,
    {
        Self {
            format,
            emit: Box::new(emit),
            reasoning: String::new(),
            reasoning_emitted: false,
            text: String::new(),
            emitted_bytes: 0,
            tool_calls: BTreeMap::new(),
            usage: Usage {
                prompt_tokens: 0,
                completion_tokens: 0,
                total_tokens: 0,
            },
            tools_emitted: false,
            terminated: false,
        }
    }

    pub fn usage(&self) -> Usage {
        let total = self
            .usage
            .total_tokens
            .max(self.usage.prompt_tokens + self.usage.completion_tokens);
        Usage {
            prompt_tokens: self.usage.prompt_tokens,
            completion_tokens: self.usage.completion_tokens,
            total_tokens: total,
        }
    }

    fn send(&mut self, parts: Vec<Value>, finish_reason: &str) {
        if finish_reason != "OTHER" {
            self.terminated = true;
        }
        let envelope = json!({
            "response": {
                "candidates": [{
                    "content": {"parts": parts, "role": "model"},
                    "finishReason": finish_reason,
                    "index": 0,
                }],
                "usageMetadata": {
                    "promptTokenCount": self.usage.prompt_tokens,
                    "candidatesTokenCount": self.usage.completion_tokens,
                    "totalTokenCount": self.usage.total_tokens,
                }
            },
            "traceId": "",
            "metadata": {},
        });
        (self.emit)(envelope);
    }

    fn send_text(&mut self, finish_reason: &str) {
        let slice = self.text[self.emitted_bytes..].to_string();
        self.emitted_bytes = self.text.len();
        if !slice.is_empty() {
            self.send(vec![json!({"text": slice})], finish_reason);
        }
    }

    fn flush_tools(&mut self, finish_reason: &str) {
        if self.tools_emitted || self.tool_calls.is_empty() {
            return;
        }
        self.tools_emitted = true;
        let mut parts = Vec::new();
        if !self.reasoning.is_empty() && !self.reasoning_emitted {
            self.reasoning_emitted = true;
            parts.push(json!({"text": self.reasoning, "thought": true}));
        }
        self.send_text("OTHER");
        for call in self.tool_calls.values() {
            parts.push(json!({
                "functionCall": {
                    "name": call.name,
                    "args": parse_args(&Value::String(call.arguments.clone())),
                    "id": call.id,
                }
            }));
        }
        self.send(parts, finish_reason);
    }

    pub fn finish(&mut self, reason: &str) {
        if self.terminated {
            return;
        }
        if self.format == "messages" {
            self.send_text("OTHER");
            let mut parts = Vec::new();
            if self.emitted_bytes == 0 && !self.reasoning.is_empty() && !self.reasoning_emitted {
                self.reasoning_emitted = true;
                parts.push(json!({"text": self.reasoning, "thought": true}));
            }
            self.send(parts, reason);
            return;
        }
        if !self.tool_calls.is_empty() {
            self.flush_tools("STOP");
            return;
        }
        self.send_text("OTHER");
        self.send(Vec::new(), reason);
    }

    fn handle_openai_chunk(&mut self, chunk: &Value) {
        if !chunk.is_object() {
            return;
        }
        if let Some(u) = chunk.get("usage") {
            if let Some(v) = u.get("prompt_tokens").and_then(|v| v.as_i64()) {
                self.usage.prompt_tokens = v;
            }
            if let Some(v) = u.get("completion_tokens").and_then(|v| v.as_i64()) {
                self.usage.completion_tokens = v;
            }
            if let Some(v) = u.get("total_tokens").and_then(|v| v.as_i64()) {
                self.usage.total_tokens = v;
            }
        }
        let Some(choice) = chunk.get("choices").and_then(|v| v.as_array()).and_then(|a| a.first()) else {
            return;
        };
        let delta = get(choice, "delta");
        let reasoning = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !reasoning.is_empty() {
            self.reasoning.push_str(reasoning);
            self.reasoning_emitted = true;
            self.send(vec![json!({"text": reasoning, "thought": true})], "OTHER");
        }
        if let Some(content) = delta.get("content").and_then(|v| v.as_str()) {
            self.text.push_str(content);
            self.send_text("OTHER");
        }
        if let Some(tcs) = delta.get("tool_calls").and_then(|v| v.as_array()) {
            for tc in tcs {
                let idx = tc.get("index").and_then(|v| v.as_i64()).unwrap_or(0);
                let current = self.tool_calls.entry(idx).or_insert_with(|| ToolCallState {
                    id: String::new(),
                    name: String::new(),
                    arguments: String::new(),
                });
                if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
                    current.id = id.to_string();
                }
                if let Some(name) = tc.pointer("/function/name").and_then(|v| v.as_str()) {
                    current.name.push_str(name);
                }
                if let Some(args) = tc.pointer("/function/arguments").and_then(|v| v.as_str()) {
                    current.arguments.push_str(args);
                }
            }
        }
        if let Some(finish) = choice.get("finish_reason").and_then(|v| v.as_str()) {
            let reason = match finish {
                "length" => "MAX_TOKENS",
                "content_filter" => "SAFETY",
                _ => "STOP",
            };
            if !self.tool_calls.is_empty() {
                self.flush_tools("STOP");
            } else {
                self.send_text("OTHER");
                self.send(Vec::new(), reason);
            }
        }
    }

    fn handle_anthropic_event(&mut self, event: &Value) -> Result<(), String> {
        match as_str(get(event, "type")).unwrap_or("") {
            "message_start" => {
                if let Some(u) = event.pointer("/message/usage") {
                    self.usage.prompt_tokens = u.get("input_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
                    self.usage.completion_tokens = u.get("output_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
                    self.usage.total_tokens = self.usage.prompt_tokens + self.usage.completion_tokens;
                }
            }
            "content_block_start" => {
                let block = get(event, "content_block");
                if as_str(get(block, "type")) == Some("tool_use") {
                    let idx = event.get("index").and_then(|v| v.as_i64()).unwrap_or(self.tool_calls.len() as i64);
                    self.tool_calls.insert(idx, ToolCallState {
                        id: as_str(get(block, "id")).unwrap_or("").to_string(),
                        name: as_str(get(block, "name")).unwrap_or("").to_string(),
                        arguments: String::new(),
                    });
                }
            }
            "content_block_delta" => {
                let d = get(event, "delta");
                match as_str(get(d, "type")).unwrap_or("") {
                    "text_delta" => {
                        self.text.push_str(d.get("text").and_then(|v| v.as_str()).unwrap_or(""));
                        self.send_text("OTHER");
                    }
                    "thinking_delta" => {
                        let thinking = d.get("thinking").and_then(|v| v.as_str()).unwrap_or("");
                        self.reasoning.push_str(thinking);
                        self.reasoning_emitted = true;
                        self.send(vec![json!({"text": thinking, "thought": true})], "OTHER");
                    }
                    "input_json_delta" => {
                        let idx = event.get("index").and_then(|v| v.as_i64()).unwrap_or(0);
                        if let Some(call) = self.tool_calls.get_mut(&idx) {
                            call.arguments.push_str(d.get("partial_json").and_then(|v| v.as_str()).unwrap_or(""));
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let idx = event.get("index").and_then(|v| v.as_i64()).unwrap_or(-1);
                if !self.tools_emitted {
                    if let Some(call) = self.tool_calls.get(&idx).cloned() {
                        self.tools_emitted = true;
                        self.send_text("OTHER");
                        self.send(vec![json!({
                            "functionCall": {
                                "name": call.name,
                                "args": parse_args(&Value::String(call.arguments)),
                                "id": call.id,
                            }
                        })], "STOP");
                    }
                }
            }
            "message_delta" => {
                if let Some(out) = event.pointer("/usage/output_tokens").and_then(|v| v.as_i64()) {
                    self.usage.completion_tokens = out;
                    self.usage.total_tokens = self.usage.prompt_tokens + self.usage.completion_tokens;
                }
                if event.pointer("/delta/stop_reason").and_then(|v| v.as_str()) == Some("max_tokens") {
                    self.finish("MAX_TOKENS");
                }
            }
            "message_stop" => self.finish("STOP"),
            "error" => {
                return Err(event
                    .pointer("/error/message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Anthropic stream error")
                    .to_string());
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_gemini_chunk(&mut self, chunk: &Value) {
        if let Some(u) = chunk.get("usageMetadata") {
            self.usage.prompt_tokens = u.get("promptTokenCount").and_then(|v| v.as_i64()).unwrap_or(0);
            self.usage.completion_tokens = u.get("candidatesTokenCount").and_then(|v| v.as_i64()).unwrap_or(0);
            self.usage.total_tokens = u.get("totalTokenCount").and_then(|v| v.as_i64()).unwrap_or(0);
        }
        if let Some(cands) = chunk.get("candidates").and_then(|v| v.as_array()) {
            if !cands.is_empty() {
                (self.emit)(json!({"response": chunk, "traceId": "", "metadata": {}}));
            }
        }
    }

    fn set_response_usage(&mut self, usage: &Value) {
        if let Some(v) = usage.get("input_tokens").and_then(|v| v.as_i64()) {
            self.usage.prompt_tokens = v;
        }
        if let Some(v) = usage.get("output_tokens").and_then(|v| v.as_i64()) {
            self.usage.completion_tokens = v;
        }
        self.usage.total_tokens = usage
            .get("total_tokens")
            .and_then(|v| v.as_i64())
            .unwrap_or(self.usage.prompt_tokens + self.usage.completion_tokens);
    }

    fn reconcile_response_text(&mut self, final_text: &str) {
        if final_text.len() > self.text.len() && final_text.starts_with(self.text.as_str()) {
            let suffix = final_text[self.text.len()..].to_string();
            self.text.push_str(&suffix);
            self.send_text("OTHER");
        }
    }

    fn upsert_response_call(&mut self, index: i64, item: &Value, snapshot: bool) {
        let call = self.tool_calls.entry(index).or_insert_with(|| ToolCallState {
            id: String::new(),
            name: String::new(),
            arguments: String::new(),
        });
        if call.id.is_empty() {
            if let Some(id) = item
                .get("call_id")
                .or_else(|| item.get("id"))
                .and_then(|v| v.as_str())
            {
                call.id = id.to_string();
            }
        }
        if call.name.is_empty() {
            if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
                call.name = name.to_string();
            }
        }
        if let Some(args) = item.get("arguments").and_then(|v| v.as_str()) {
            if snapshot {
                if args.len() >= call.arguments.len() && args.starts_with(call.arguments.as_str()) {
                    call.arguments = args.to_string();
                }
            } else {
                call.arguments.push_str(args);
            }
        }
    }

    fn handle_responses_event(&mut self, event: &Value) -> Result<(), String> {
        let kind = as_str(get(event, "type")).unwrap_or("");
        match kind {
            "response.output_text.delta" => {
                if let Some(delta) = event.get("delta").and_then(|v| v.as_str()) {
                    if !delta.is_empty() {
                        self.text.push_str(delta);
                        self.send_text("OTHER");
                    }
                }
            }
            "response.output_text.done" => {
                if let Some(text) = event.get("text").and_then(|v| v.as_str()) {
                    self.reconcile_response_text(text);
                }
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                if let Some(delta) = event.get("delta").and_then(|v| v.as_str()) {
                    if !delta.is_empty() {
                        self.reasoning.push_str(delta);
                        self.reasoning_emitted = true;
                        self.send(vec![json!({"text": delta, "thought": true})], "OTHER");
                    }
                }
            }
            "response.reasoning_summary_text.done" | "response.reasoning_text.done" => {}
            "response.output_item.added" => {
                let item = get(event, "item");
                if item.get("type").and_then(|v| v.as_str()) == Some("function_call") {
                    let idx = event
                        .get("output_index")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(self.tool_calls.len() as i64);
                    self.upsert_response_call(idx, item, true);
                }
            }
            "response.function_call_arguments.delta" => {
                let idx = event.get("output_index").and_then(|v| v.as_i64()).unwrap_or(0);
                if let Some(delta) = event.get("delta").and_then(|v| v.as_str()) {
                    self.upsert_response_call(idx, &json!({"arguments": delta}), false);
                }
            }
            "response.function_call_arguments.done" => {
                let idx = event.get("output_index").and_then(|v| v.as_i64()).unwrap_or(0);
                if let Some(args) = event.get("arguments").and_then(|v| v.as_str()) {
                    self.upsert_response_call(idx, &json!({"arguments": args}), true);
                }
            }
            "response.output_item.done" => {
                let item = get(event, "item");
                let idx = event.get("output_index").and_then(|v| v.as_i64()).unwrap_or(0);
                match item.get("type").and_then(|v| v.as_str()) {
                    Some("function_call") => self.upsert_response_call(idx, item, true),
                    Some("message") => {
                        if let Some(text) = response_item_text(item) {
                            self.reconcile_response_text(&text);
                        }
                    }
                    _ => {}
                }
            }
            "response.completed" | "response.incomplete" => {
                let response = get(event, "response");
                if let Some(usage) = response.get("usage") {
                    self.set_response_usage(usage);
                }
                if response.is_object() {
                    if let Some(output) = response.get("output").and_then(|v| v.as_array()) {
                        for (i, item) in output.iter().enumerate() {
                            match item.get("type").and_then(|v| v.as_str()) {
                                Some("function_call") => self.upsert_response_call(i as i64, item, true),
                                Some("message") => {
                                    if let Some(text) = response_item_text(item) {
                                        self.reconcile_response_text(&text);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                let reason = if kind == "response.incomplete" { "MAX_TOKENS" } else { "STOP" };
                if !self.tool_calls.is_empty() {
                    self.flush_tools(reason);
                } else {
                    self.send_text("OTHER");
                    self.send(Vec::new(), reason);
                }
            }
            "response.failed" | "error" => {
                let message = event
                    .pointer("/response/error/message")
                    .and_then(|v| v.as_str())
                    .or_else(|| event.pointer("/error/message").and_then(|v| v.as_str()))
                    .or_else(|| event.get("message").and_then(|v| v.as_str()))
                    .unwrap_or("OpenAI Responses 请求失败");
                return Err(message.to_string());
            }
            _ => {}
        }
        Ok(())
    }

    fn parse_responses_json(&mut self, response: &Value) {
        if let Some(usage) = response.get("usage") {
            self.set_response_usage(usage);
        }
        let Some(output) = response.get("output").and_then(|v| v.as_array()) else {
            return;
        };
        for (i, item) in output.iter().enumerate() {
            match item.get("type").and_then(|v| v.as_str()) {
                Some("message") => {
                    if let Some(text) = response_item_text(item) {
                        if self.text.is_empty() || text.starts_with(self.text.as_str()) {
                            self.text = text;
                        } else {
                            self.text.push_str(&text);
                        }
                    }
                }
                Some("reasoning") => {
                    let mut text = String::new();
                    if let Some(summary) = item.get("summary").and_then(|v| v.as_array()) {
                        for part in summary {
                            if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                                text.push_str(t);
                            }
                        }
                    }
                    if text.is_empty() {
                        if let Some(content) = item.get("content").and_then(|v| v.as_array()) {
                            for part in content {
                                if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                                    text.push_str(t);
                                }
                            }
                        }
                    }
                    self.reasoning.push_str(&text);
                }
                Some("function_call") => {
                    self.tool_calls.insert(
                        i as i64,
                        ToolCallState {
                            id: item
                                .get("call_id")
                                .or_else(|| item.get("id"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            name: item
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            arguments: item
                                .get("arguments")
                                .and_then(|v| v.as_str())
                                .unwrap_or("{}")
                                .to_string(),
                        },
                    );
                }
                _ => {}
            }
        }
    }

    pub fn handle_stream_event(&mut self, data: &str) -> Result<(), String> {
        let Ok(parsed) = serde_json::from_str::<Value>(data) else {
            return Ok(());
        };
        match self.format.as_str() {
            "messages" => self.handle_anthropic_event(&parsed),
            "generateContent" => {
                self.handle_gemini_chunk(&parsed);
                Ok(())
            }
            "responses" => self.handle_responses_event(&parsed),
            _ => {
                self.handle_openai_chunk(&parsed);
                Ok(())
            }
        }
    }

    pub fn handle_json(&mut self, response: &Value) -> Result<(), String> {
        if !response.is_object() {
            return Ok(());
        }
        if let Some(err) = response.get("error") {
            return Err(err
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Upstream returned an error")
                .to_string());
        }
        match self.format.as_str() {
            "generateContent" => {
                self.handle_gemini_chunk(response);
                return Ok(());
            }
            "messages" => {
                if let Some(content) = response.get("content").and_then(|v| v.as_array()) {
                    for block in content {
                        match as_str(get(block, "type")).unwrap_or("") {
                            "text" => self.text.push_str(as_str(get(block, "text")).unwrap_or("")),
                            "tool_use" => {
                                let idx = self.tool_calls.len() as i64;
                                self.tool_calls.insert(idx, ToolCallState {
                                    id: as_str(get(block, "id")).unwrap_or("").to_string(),
                                    name: as_str(get(block, "name")).unwrap_or("").to_string(),
                                    arguments: serde_json::to_string(get(block, "input")).unwrap_or_else(|_| "{}".to_string()),
                                });
                            }
                            _ => {}
                        }
                    }
                }
                if let Some(u) = response.get("usage") {
                    self.usage.prompt_tokens = u.get("input_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
                    self.usage.completion_tokens = u.get("output_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
                    self.usage.total_tokens = self.usage.prompt_tokens + self.usage.completion_tokens;
                }
                if !self.tool_calls.is_empty() {
                    self.flush_tools("STOP");
                } else {
                    let reason = if response.get("stop_reason").and_then(|v| v.as_str()) == Some("max_tokens") {
                        "MAX_TOKENS"
                    } else {
                        "STOP"
                    };
                    self.finish(reason);
                }
                return Ok(());
            }
            "responses" => {
                self.parse_responses_json(response);
                if !self.reasoning.is_empty() && !self.reasoning_emitted {
                    let reasoning = std::mem::take(&mut self.reasoning);
                    self.reasoning_emitted = true;
                    self.send(vec![json!({"text": reasoning, "thought": true})], "OTHER");
                }
                if !self.tool_calls.is_empty() {
                    self.flush_tools("STOP");
                } else {
                    let reason = if response.get("status").and_then(|v| v.as_str()) == Some("incomplete") {
                        "MAX_TOKENS"
                    } else {
                        "STOP"
                    };
                    self.finish(reason);
                }
                return Ok(());
            }
            _ => {}
        }
        let choice = response
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .cloned()
            .unwrap_or_else(|| json!({}));
        let msg = choice.get("message").unwrap_or(&Value::Null);
        self.reasoning = msg
            .get("reasoning_content")
            .or_else(|| msg.get("reasoning"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        self.text = msg.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !self.reasoning.is_empty() && !self.reasoning_emitted {
            let reasoning = std::mem::take(&mut self.reasoning);
            self.reasoning_emitted = true;
            self.send(vec![json!({"text": reasoning, "thought": true})], "OTHER");
        }
        if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
            for (idx, tc) in tcs.iter().enumerate() {
                self.tool_calls.insert(idx as i64, ToolCallState {
                    id: tc.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    name: tc.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    arguments: tc
                        .pointer("/function/arguments")
                        .and_then(|v| v.as_str())
                        .unwrap_or("{}")
                        .to_string(),
                });
            }
        }
        let mut synthetic = response.clone();
        synthetic["choices"] = json!([{
            "delta": {},
            "finish_reason": choice.get("finish_reason").and_then(|v| v.as_str()).unwrap_or("stop")
        }]);
        self.handle_openai_chunk(&synthetic);
        Ok(())
    }
}
