use antigravity_byok_lib::gateway::backup;
use antigravity_byok_lib::gateway::catalog::{build_catalog, resolve_model_from_request};
use antigravity_byok_lib::gateway::model_config::{discovery_urls, presets, request_url_for};
use antigravity_byok_lib::gateway::settings::load_desktop_settings;
use antigravity_byok_lib::gateway::store::{
    clear_calls, count_calls, delete_model, duplicate_model, get_call_detail, get_integration,
    has_integration, list_calls, list_models, record_call, remove_integration, save_model,
    set_integration, ModelConfig, ModelInput, NewCall,
};
use antigravity_byok_lib::gateway::translator::{build_upstream_request, Translator};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

fn test_model(format: &str, base_url: &str) -> ModelConfig {
    ModelConfig {
        id: "m1".into(),
        name: "custom-test-model".into(),
        enum_id: 1000,
        display_name: "Test Model".into(),
        provider: match format {
            "messages" => "anthropic".into(),
            "generateContent" => "gemini".into(),
            _ => "openai".into(),
        },
        api_format: format.into(),
        base_url: base_url.into(),
        api_key: "sk-test".into(),
        model_id: "test-model".into(),
        context_window: 131072,
        max_output_tokens: 4096,
        supports_images: false,
        supports_tools: true,
        supports_thinking: false,
        reasoning_effort: String::new(),
        custom_headers: json!({"X-Custom": "yes"}),
        extra_body: json!({"temperature": 0.3}),
        enabled: true,
        sort_order: 0,
        created_at: String::new(),
        updated_at: String::new(),
        use_full_url: false,
        tooltip: String::new(),
        group_name: String::new(),
        custom_headers_enabled: true,
        extra_body_enabled: true,
        thinking_effort: String::new(),
        thinking_budget_tokens: 0,
    }
}

fn gemini_request() -> Value {
    json!({
        "systemInstruction": {"parts": [{"text": "You are a helpful assistant."}]},
        "contents": [
            {"role": "user", "parts": [{"text": "你好"}]}
        ],
        "generationConfig": {"maxOutputTokens": 128, "temperature": 0.2},
        "tools": [{
            "functionDeclarations": [{
                "name": "get_weather",
                "description": "Get weather",
                "parameters": {"type": "OBJECT", "properties": {"city": {"type": "STRING"}}}
            }]
        }],
        "toolConfig": {"functionCallingConfig": {"mode": "ANY"}}
    })
}

#[test]
fn openai_request_and_stream_translation() {
    let model = test_model("chat", "http://127.0.0.1:9/v1");
    let gemini = gemini_request();
    let req = build_upstream_request(&model, &gemini, true, false);
    assert_eq!(req.url, "http://127.0.0.1:9/v1/chat/completions");
    assert_eq!(req.payload["model"], "test-model");
    assert_eq!(req.payload["stream"], true);
    assert_eq!(req.payload["messages"][0]["role"], "system");
    assert_eq!(req.payload["messages"][1]["content"], "你好");
    assert_eq!(req.payload["tools"][0]["function"]["name"], "get_weather");
    assert_eq!(
        req.payload["tools"][0]["function"]["parameters"]["properties"]["city"]["type"],
        "string"
    );
    assert_eq!(req.payload["tool_choice"], "required");
    assert_eq!(req.payload["temperature"], 0.3);
    let header = |name: &str| {
        req.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    assert_eq!(header("Authorization").as_deref(), Some("Bearer sk-test"));
    assert_eq!(header("X-Custom").as_deref(), Some("yes"));

    let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    {
        let mut tr = Translator::new("chat".into(), move |envelope| sink.lock().unwrap().push(envelope));
        let base = json!({"id": "c1", "object": "chat.completion.chunk", "model": "test-model"});
        let mut c1 = base.clone();
        c1["choices"] = json!([{"index": 0, "delta": {"role": "assistant", "content": "你好"}, "finish_reason": null}]);
        tr.handle_stream_event(&c1.to_string()).unwrap();
        let mut c2 = base.clone();
        c2["choices"] = json!([{"index": 0, "delta": {"content": "，世界"}, "finish_reason": null}]);
        tr.handle_stream_event(&c2.to_string()).unwrap();
        let mut c3 = base.clone();
        c3["choices"] = json!([{"index": 0, "delta": {}, "finish_reason": "stop"}]);
        c3["usage"] = json!({"prompt_tokens": 7, "completion_tokens": 3, "total_tokens": 10});
        tr.handle_stream_event(&c3.to_string()).unwrap();
        tr.finish("STOP");
        let usage = tr.usage();
        assert_eq!(usage.prompt_tokens, 7);
        assert_eq!(usage.completion_tokens, 3);
        assert_eq!(usage.total_tokens, 10);
    }
    let out = events.lock().unwrap();
    let text: String = out
        .iter()
        .flat_map(|e| {
            e["response"]["candidates"][0]["content"]["parts"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|p| p["text"].as_str().map(|s| s.to_string()))
        .collect();
    assert_eq!(text, "你好，世界");
    assert!(out
        .iter()
        .any(|e| e["response"]["candidates"][0]["finishReason"] == "STOP"));
    assert!(out.iter().any(|e| e["response"]["usageMetadata"]["promptTokenCount"] == 7));
}

#[test]
fn openai_non_stream_json_translation() {
    let model = test_model("chat", "http://127.0.0.1:9/v1");
    let req = build_upstream_request(&model, &gemini_request(), false, false);
    assert_eq!(req.payload["stream"], false);

    let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    {
        let mut tr = Translator::new("chat".into(), move |envelope| sink.lock().unwrap().push(envelope));
        tr.handle_json(&json!({
            "id": "c2",
            "choices": [{"message": {"role": "assistant", "content": "OK"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 5, "completion_tokens": 2, "total_tokens": 7}
        }))
        .unwrap();
        assert_eq!(tr.usage().total_tokens, 7);
    }
    let out = events.lock().unwrap();
    let text: String = out
        .iter()
        .flat_map(|e| {
            e["response"]["candidates"][0]["content"]["parts"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|p| p["text"].as_str().map(|s| s.to_string()))
        .collect();
    assert_eq!(text, "OK");
    assert!(out
        .iter()
        .any(|e| e["response"]["candidates"][0]["finishReason"] == "STOP"));
}

#[test]
fn openai_stream_tool_calls_translate_to_function_call() {
    let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    {
        let mut tr = Translator::new("chat".into(), move |envelope| sink.lock().unwrap().push(envelope));
        let c1 = json!({
            "choices": [{"index": 0, "delta": {"tool_calls": [{
                "index": 0, "id": "call_1", "type": "function",
                "function": {"name": "get_weather", "arguments": "{\"city\":"}
            }]}, "finish_reason": null}]
        });
        tr.handle_stream_event(&c1.to_string()).unwrap();
        let c2 = json!({
            "choices": [{"index": 0, "delta": {"tool_calls": [{
                "index": 0, "function": {"arguments": "\"Tokyo\"}"}
            }]}, "finish_reason": "tool_calls"}]
        });
        tr.handle_stream_event(&c2.to_string()).unwrap();
        tr.finish("STOP");
    }
    let out = events.lock().unwrap();
    let call = out
        .iter()
        .find_map(|e| e["response"]["candidates"][0]["content"]["parts"][0].get("functionCall").cloned());
    let call = call.expect("functionCall part");
    assert_eq!(call["name"], "get_weather");
    assert_eq!(call["args"]["city"], "Tokyo");
    assert_eq!(call["id"], "call_1");
}

#[test]
fn anthropic_request_and_stream_tool_translation() {
    let model = test_model("messages", "https://api.anthropic.com/v1");
    let req = build_upstream_request(&model, &gemini_request(), true, false);
    assert_eq!(req.url, "https://api.anthropic.com/v1/messages");
    assert_eq!(req.payload["model"], "test-model");
    assert_eq!(req.payload["stream"], true);
    assert_eq!(req.payload["system"], "You are a helpful assistant.");
    assert_eq!(req.payload["messages"][0]["role"], "user");
    assert_eq!(req.payload["messages"][0]["content"][0]["text"], "你好");
    assert_eq!(req.payload["tools"][0]["name"], "get_weather");
    assert_eq!(req.payload["tool_choice"]["type"], "any");
    // anthropic does not support temperature override from extra_body? extra_body applies uniformly.
    assert_eq!(req.payload["temperature"], 0.3);
    let header = |name: &str| req.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
    assert_eq!(header("x-api-key").as_deref(), Some("sk-test"));
    assert_eq!(header("anthropic-version").as_deref(), Some("2023-06-01"));
    assert!(header("Authorization").is_none());

    let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    {
        let mut tr = Translator::new("messages".into(), move |envelope| sink.lock().unwrap().push(envelope));
        tr.handle_stream_event(&json!({"type": "message_start", "message": {"usage": {"input_tokens": 11, "output_tokens": 0}}}).to_string()).unwrap();
        tr.handle_stream_event(&json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "get_weather", "input": {}}}).to_string()).unwrap();
        tr.handle_stream_event(&json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"city\":\"Paris\"}"}}).to_string()).unwrap();
        tr.handle_stream_event(&json!({"type": "content_block_stop", "index": 0}).to_string()).unwrap();
        tr.handle_stream_event(&json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 9}}).to_string()).unwrap();
        tr.handle_stream_event(&json!({"type": "message_stop"}).to_string()).unwrap();
        let usage = tr.usage();
        assert_eq!(usage.prompt_tokens, 11);
        assert_eq!(usage.completion_tokens, 9);
        assert_eq!(usage.total_tokens, 20);
    }
    let out = events.lock().unwrap();
    let call = out
        .iter()
        .find_map(|e| e["response"]["candidates"][0]["content"]["parts"][0].get("functionCall").cloned())
        .expect("functionCall part");
    assert_eq!(call["name"], "get_weather");
    assert_eq!(call["args"]["city"], "Paris");
    assert_eq!(call["id"], "toolu_1");
}

#[test]
fn gemini_native_request_and_chunk_passthrough() {
    let model = test_model("generateContent", "https://generativelanguage.googleapis.com");
    let req = build_upstream_request(&model, &gemini_request(), true, false);
    assert_eq!(
        req.url,
        "https://generativelanguage.googleapis.com/v1beta/models/test-model:streamGenerateContent?alt=sse"
    );
    assert_eq!(req.payload["system"]["parts"][0]["text"], "You are a helpful assistant.");
    assert!(req.payload.get("systemInstruction").is_none());
    let header = |name: &str| req.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
    assert_eq!(header("x-goog-api-key").as_deref(), Some("sk-test"));

    let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    {
        let mut tr = Translator::new("generateContent".into(), move |envelope| sink.lock().unwrap().push(envelope));
        tr.handle_stream_event(&json!({"candidates": [{"content": {"parts": [{"text": "hi"}], "role": "model"}, "finishReason": "STOP"}], "usageMetadata": {"promptTokenCount": 4, "candidatesTokenCount": 1, "totalTokenCount": 5}}).to_string()).unwrap();
        let usage = tr.usage();
        assert_eq!(usage.total_tokens, 5);
    }
    let out = events.lock().unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0]["response"]["candidates"][0]["content"]["parts"][0]["text"], "hi");
}

#[test]
fn model_config_urls_discovery_and_presets() {
    assert_eq!(
        request_url_for("chat", "https://api.deepseek.com", false, "m", true).unwrap(),
        "https://api.deepseek.com/v1/chat/completions"
    );
    assert_eq!(
        request_url_for("chat", "https://api.deepseek.com/v1", false, "m", true).unwrap(),
        "https://api.deepseek.com/v1/chat/completions"
    );
    assert_eq!(
        request_url_for("responses", "https://api.openai.com", false, "m", false).unwrap(),
        "https://api.openai.com/v1/responses"
    );
    assert_eq!(
        request_url_for("messages", "https://api.anthropic.com", false, "m", true).unwrap(),
        "https://api.anthropic.com/v1/messages"
    );
    assert_eq!(
        request_url_for("messages", "https://api.deepseek.com/anthropic", false, "m", true).unwrap(),
        "https://api.deepseek.com/anthropic/v1/messages"
    );
    // Full endpoint URL without the toggle still resolves to the selected protocol.
    assert_eq!(
        request_url_for("responses", "https://example.com/v1/chat/completions", false, "m", true).unwrap(),
        "https://example.com/v1/responses"
    );
    assert_eq!(
        request_url_for(
            "generateContent",
            "https://generativelanguage.googleapis.com",
            false,
            "gemini-2.5-pro",
            true
        )
        .unwrap(),
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse"
    );
    assert_eq!(
        request_url_for(
            "generateContent",
            "https://generativelanguage.googleapis.com/v1beta",
            false,
            "gemini-2.5-pro",
            false
        )
        .unwrap(),
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent"
    );
    assert_eq!(
        request_url_for(
            "generateContent",
            "https://generativelanguage.googleapis.com?key=abc",
            false,
            "gemini-2.5-pro",
            true
        )
        .unwrap(),
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:streamGenerateContent?key=abc&alt=sse"
    );
    assert_eq!(
        request_url_for(
            "generateContent",
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse",
            false,
            "gemini-2.5-pro",
            false
        )
        .unwrap(),
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent"
    );
    assert_eq!(
        request_url_for(
            "chat",
            "https://ark.cn-beijing.volces.com/api/coding/v3/chat/completions",
            true,
            "m",
            false
        )
        .unwrap(),
        "https://ark.cn-beijing.volces.com/api/coding/v3/chat/completions"
    );
    assert!(request_url_for("chat", "ftp://example.com", false, "m", true).is_err());
    assert!(request_url_for("chat", "https://example.com/#frag", false, "m", true).is_err());
    assert!(request_url_for("chat", "", false, "m", true).is_err());

    let urls = discovery_urls("chat", "https://api.deepseek.com").unwrap();
    assert_eq!(urls[0], "https://api.deepseek.com/v1/models");
    assert_eq!(urls[1], "https://api.deepseek.com/models");
    assert_eq!(
        discovery_urls("messages", "https://api.deepseek.com/anthropic").unwrap()[0],
        "https://api.deepseek.com/anthropic/v1/models"
    );
    assert_eq!(
        discovery_urls("generateContent", "https://generativelanguage.googleapis.com").unwrap()[0],
        "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000"
    );
    assert_eq!(
        discovery_urls(
            "generateContent",
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent"
        )
        .unwrap()[0],
        "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000"
    );

    let all = presets();
    let list = all.as_array().expect("presets array");
    assert!(list.len() >= 9);
    let deepseek = list.iter().find(|p| p["id"] == "deepseek").unwrap();
    assert_eq!(deepseek["endpoints"]["chat"]["baseUrl"], "https://api.deepseek.com");
    assert!(deepseek["endpoints"]["messages"]["customHeaders"].is_object());
    let deepseek_models = deepseek["models"].as_array().unwrap();
    assert_eq!(deepseek_models[0]["modelId"], "deepseek-flash");
    assert_eq!(deepseek_models[0]["maxOutputTokens"], 393216);
    for preset in list {
        assert!(!preset["label"].as_str().unwrap_or("").is_empty());
        assert!(preset["endpoints"].as_object().map(|e| !e.is_empty()).unwrap_or(false));
        let models = preset["models"].as_array().expect("preset models");
        assert!(!models.is_empty());
        for model in models {
            assert!(!model["modelId"].as_str().unwrap_or("").is_empty());
            assert!(!model["displayName"].as_str().unwrap_or("").is_empty());
            assert!(model["contextWindow"].as_i64().unwrap_or(0) > 0);
            assert!(model["maxOutputTokens"].as_i64().unwrap_or(0) > 0);
        }
    }
}

#[test]
fn request_option_switches_and_anthropic_thinking() {
    let mut model = test_model("chat", "https://api.openai.com");
    model.extra_body = json!({"top_p": 0.5, "model": "hack", "stream": false, "messages": []});
    model.custom_headers = json!({"X-Trace": "1", "Authorization": "Bearer hack"});
    model.reasoning_effort = "xhigh".into();
    let header = |req: &antigravity_byok_lib::gateway::translator::UpstreamRequest, name: &str| {
        req.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    let req = build_upstream_request(&model, &gemini_request(), true, false);
    assert_eq!(req.url, "https://api.openai.com/v1/chat/completions");
    assert_eq!(req.payload["top_p"], 0.5);
    assert_eq!(req.payload["model"], "test-model");
    assert_eq!(req.payload["stream"], true);
    assert!(req.payload["messages"].is_array());
    assert_eq!(req.payload["reasoning_effort"], "xhigh");
    assert_eq!(header(&req, "X-Trace").as_deref(), Some("1"));
    assert_eq!(header(&req, "Authorization").as_deref(), Some("Bearer sk-test"));

    model.extra_body_enabled = false;
    model.custom_headers_enabled = false;
    let req = build_upstream_request(&model, &gemini_request(), true, false);
    assert!(req.payload.get("top_p").is_none());
    assert!(header(&req, "X-Trace").is_none());
    assert_eq!(header(&req, "Authorization").as_deref(), Some("Bearer sk-test"));

    // Anthropic messages: adaptive thinking + effort, and explicit budget.
    let mut messages = test_model("messages", "https://api.anthropic.com");
    messages.supports_thinking = true;
    messages.thinking_effort = "xhigh".into();
    let req = build_upstream_request(&messages, &gemini_request(), true, false);
    assert_eq!(req.payload["thinking"]["type"], "adaptive");
    assert_eq!(req.payload["output_config"]["effort"], "xhigh");
    messages.thinking_budget_tokens = 2048;
    let req = build_upstream_request(&messages, &gemini_request(), true, false);
    assert_eq!(req.payload["thinking"], json!({"type": "enabled", "budget_tokens": 2048}));
    assert_eq!(req.payload["max_tokens"], 3072);
    // Non-stream messages must not keep stream=true.
    let req = build_upstream_request(&messages, &gemini_request(), false, false);
    assert_eq!(req.payload["stream"], false);

    // Gemini native: reasoning effort maps to thinkingConfig, extra params obey switch.
    let mut gemini_model = test_model("generateContent", "https://generativelanguage.googleapis.com");
    gemini_model.reasoning_effort = "low".into();
    gemini_model.extra_body = json!({"safetySettings": [], "contents": []});
    let req = build_upstream_request(&gemini_model, &gemini_request(), true, false);
    assert_eq!(req.payload["generationConfig"]["thinkingConfig"]["thinkingBudget"], 1024);
    assert_eq!(req.payload["generationConfig"]["thinkingConfig"]["includeThoughts"], true);
    assert_eq!(req.payload["safetySettings"], json!([]));
    assert!(!req.payload["contents"].as_array().unwrap().is_empty());
    gemini_model.extra_body_enabled = false;
    let req = build_upstream_request(&gemini_model, &gemini_request(), true, false);
    assert!(req.payload.get("safetySettings").is_none());

    // Validation helpers reject non-string headers / invalid effort.
    let mut bad = model_input("bad-header", "https://example.com", "chat", "openai");
    bad.display_name = Some("Bad Header".into());
    bad.custom_headers = Some(json!({"X-Num": 3}));
    assert!(bad.into_temp_model(true).unwrap_err().contains("自定义 Headers"));
    let mut bad_effort = model_input("bad-effort", "https://example.com", "chat", "openai");
    bad_effort.reasoning_effort = Some("ultra".into());
    assert!(bad_effort.into_temp_model(true).unwrap_err().contains("推理强度"));
    let mut reserved = model_input("bad-extra", "https://example.com", "chat", "openai");
    reserved.extra_body = Some(json!({"model": "hack"}));
    assert!(reserved.into_temp_model(true).unwrap_err().contains("额外请求参数"));
}

#[test]
fn responses_request_and_stream_translation() {
    let mut model = test_model("responses", "https://api.openai.com");
    model.reasoning_effort = "high".into();
    model.extra_body = json!({"parallel_tool_calls": false});
    let gemini = json!({
        "systemInstruction": {"parts": [{"text": "Be concise."}]},
        "contents": [
            {"role": "user", "parts": [{"text": "天气？"}]},
            {"role": "model", "parts": [{"functionCall": {"name": "get_weather", "args": {"city": "Tokyo"}, "id": "call_1"}}]},
            {"role": "user", "parts": [{"functionResponse": {"name": "get_weather", "response": {"temp": 20}, "id": "call_1"}}]}
        ],
        "generationConfig": {"maxOutputTokens": 256, "temperature": 0.4},
        "tools": [{
            "functionDeclarations": [{
                "name": "get_weather",
                "description": "Get weather",
                "parameters": {"type": "OBJECT", "properties": {"city": {"type": "STRING"}}}
            }]
        }],
        "toolConfig": {"functionCallingConfig": {"mode": "ANY"}}
    });
    let req = build_upstream_request(&model, &gemini, true, false);
    assert_eq!(req.url, "https://api.openai.com/v1/responses");
    assert_eq!(req.payload["model"], "test-model");
    assert_eq!(req.payload["stream"], true);
    assert_eq!(req.payload["instructions"], "Be concise.");
    assert_eq!(req.payload["max_output_tokens"], 256);
    assert_eq!(req.payload["temperature"], 0.4);
    assert_eq!(req.payload["tools"][0]["type"], "function");
    assert_eq!(req.payload["tools"][0]["name"], "get_weather");
    assert_eq!(req.payload["tools"][0]["parameters"]["properties"]["city"]["type"], "string");
    assert_eq!(req.payload["tool_choice"], "required");
    assert_eq!(req.payload["reasoning"]["effort"], "high");
    assert_eq!(req.payload["parallel_tool_calls"], false);
    let input = req.payload["input"].as_array().unwrap();
    assert_eq!(input[0], json!({"role": "user", "content": "天气？"}));
    assert_eq!(input[1]["type"], "function_call");
    assert_eq!(input[1]["call_id"], "call_1");
    assert_eq!(input[1]["name"], "get_weather");
    assert_eq!(input[2]["type"], "function_call_output");
    assert_eq!(input[2]["call_id"], "call_1");
    assert_eq!(input[2]["output"], "{\"temp\":20}");

    let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    {
        let mut tr = Translator::new("responses".into(), move |envelope| sink.lock().unwrap().push(envelope));
        tr.handle_stream_event(
            &json!({"type": "response.reasoning_summary_text.delta", "delta": "想一想"}).to_string(),
        )
        .unwrap();
        tr.handle_stream_event(
            &json!({"type": "response.output_text.delta", "delta": "Hello"}).to_string(),
        )
        .unwrap();
        tr.handle_stream_event(
            &json!({"type": "response.output_text.delta", "delta": " world"}).to_string(),
        )
        .unwrap();
        tr.handle_stream_event(
            &json!({"type": "response.output_item.added", "output_index": 2, "item": {
                "type": "function_call", "call_id": "call_9", "name": "get_weather", "arguments": ""
            }})
            .to_string(),
        )
        .unwrap();
        tr.handle_stream_event(
            &json!({"type": "response.function_call_arguments.delta", "output_index": 2, "delta": "{\"city\":"})
                .to_string(),
        )
        .unwrap();
        tr.handle_stream_event(
            &json!({"type": "response.function_call_arguments.delta", "output_index": 2, "delta": "\"Tokyo\"}"})
                .to_string(),
        )
        .unwrap();
        tr.handle_stream_event(
            &json!({"type": "response.completed", "response": {
                "usage": {"input_tokens": 8, "output_tokens": 4, "total_tokens": 12}
            }})
            .to_string(),
        )
        .unwrap();
        tr.finish("STOP");
        let usage = tr.usage();
        assert_eq!(usage.prompt_tokens, 8);
        assert_eq!(usage.completion_tokens, 4);
        assert_eq!(usage.total_tokens, 12);
    }
    let out = events.lock().unwrap();
    let mut text = String::new();
    let mut thought = String::new();
    let mut call = None;
    let mut finish = None;
    for envelope in out.iter() {
        let cand = &envelope["response"]["candidates"][0];
        if let Some(reason) = cand["finishReason"].as_str() {
            if reason != "OTHER" {
                finish = Some(reason.to_string());
            }
        }
        for part in cand["content"]["parts"].as_array().into_iter().flatten() {
            if let Some(t) = part["text"].as_str() {
                if part["thought"] == true {
                    thought.push_str(t);
                } else {
                    text.push_str(t);
                }
            }
            if let Some(fc) = part.get("functionCall") {
                call = Some(fc.clone());
            }
        }
    }
    assert_eq!(text, "Hello world");
    assert_eq!(thought, "想一想");
    let call = call.expect("functionCall part");
    assert_eq!(call["name"], "get_weather");
    assert_eq!(call["args"]["city"], "Tokyo");
    assert_eq!(call["id"], "call_9");
    assert_eq!(finish.as_deref(), Some("STOP"));

    // Non-stream Responses JSON body.
    let events2: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink2 = events2.clone();
    {
        let mut tr = Translator::new("responses".into(), move |envelope| sink2.lock().unwrap().push(envelope));
        tr.handle_json(&json!({
            "id": "resp_1",
            "status": "completed",
            "output": [
                {"type": "reasoning", "summary": [{"type": "summary_text", "text": "plan"}]},
                {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "OK"}]}
            ],
            "usage": {"input_tokens": 5, "output_tokens": 2, "total_tokens": 7}
        }))
        .unwrap();
        assert_eq!(tr.usage().total_tokens, 7);
    }
    let out2 = events2.lock().unwrap();
    let parts: Vec<Value> = out2
        .iter()
        .flat_map(|e| {
            e["response"]["candidates"][0]["content"]["parts"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    assert!(parts.iter().any(|p| p["text"] == "plan" && p["thought"] == true));
    assert!(parts.iter().any(|p| p["text"] == "OK" && p.get("thought").is_none()));
    assert!(out2.iter().any(|e| e["response"]["candidates"][0]["finishReason"] == "STOP"));
}

fn model_input(model_id: &str, base_url: &str, format: &str, provider: &str) -> ModelInput {
    ModelInput {
        id: None,
        display_name: Some("Store Test".into()),
        model_id: Some(model_id.into()),
        api_format: Some(format.into()),
        base_url: Some(base_url.into()),
        api_key: Some("sk-store".into()),
        provider: Some(provider.into()),
        name: None,
        context_window: Some(65536),
        max_output_tokens: Some(2048),
        supports_images: Some(true),
        supports_tools: Some(true),
        supports_thinking: Some(true),
        reasoning_effort: Some("high".into()),
        custom_headers: Some(json!({"X-A": "1"})),
        extra_body: Some(json!({"top_p": 0.9})),
        enabled: Some(true),
        sort_order: Some(0),
        use_full_url: Some(false),
        tooltip: Some("store tooltip".into()),
        group_name: Some("主力".into()),
        custom_headers_enabled: Some(true),
        extra_body_enabled: Some(true),
        thinking_effort: Some(String::new()),
        thinking_budget_tokens: Some(0),
    }
}

#[test]
fn store_catalog_and_integration_roundtrip() {
    let dir = std::env::temp_dir().join(format!("byok-it-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("BYOK_DATA_DIR", &dir);

    // Create
    let created = save_model(model_input("unit-model", "http://127.0.0.1:9/v1/", "chat", "openai"), None).unwrap();
    assert_eq!(created.display_name, "Store Test");
    assert_eq!(created.base_url, "http://127.0.0.1:9/v1");
    assert_eq!(created.enum_id, 1000);
    assert!(created.name.starts_with("custom-unit-model-"));
    assert_eq!(created.context_window, 65536);
    assert_eq!(created.custom_headers, json!({"X-A": "1"}));
    assert_eq!(created.extra_body, json!({"top_p": 0.9}));

    // A probe for an existing model with a blank key reuses the stored secret.
    let probe = ModelInput {
        id: Some(created.id.clone()),
        model_id: Some("unit-model".into()),
        api_format: Some("chat".into()),
        base_url: Some(created.base_url.clone()),
        api_key: Some(String::new()),
        ..Default::default()
    }
    .into_temp_model(true)
    .unwrap();
    assert_eq!(probe.api_key, "sk-store");
    assert_eq!(probe.extra_body_enabled, true);
    assert_eq!(probe.custom_headers_enabled, true);

    // Default format by provider
    let anth = save_model(model_input("claude-test", "https://api.anthropic.com/v1", "messages", "anthropic"), None).unwrap();
    assert_eq!(anth.api_format, "messages");
    assert_eq!(anth.enum_id, 1001);
    let gem = save_model(model_input("gemini-test", "https://generativelanguage.googleapis.com", "generateContent", "gemini"), None).unwrap();
    assert_eq!(gem.enum_id, 1002);

    // List
    let all = list_models().unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].id, created.id);

    // Catalog contains enabled models, Cloud Code names and enum placeholders resolve.
    let catalog = build_catalog().unwrap();
    assert_eq!(catalog["defaultAgentModelId"], created.name);
    // Antigravity's picker only reads the "Recommended" sort's first group.
    assert_eq!(catalog["agentModelSorts"][0]["displayName"], "Recommended");
    assert_eq!(catalog["agentModelSorts"][0]["groups"][0]["displayName"], "Recommended");
    let sort_ids = catalog["agentModelSorts"][0]["groups"][0]["modelIds"]
        .as_array()
        .unwrap();
    assert_eq!(sort_ids.len(), 3);
    assert_eq!(
        sort_ids,
        &vec![json!(created.name), json!(anth.name), json!(gem.name)]
    );
    // Duplicate display names (all three fixtures use "Store Test") must be
    // disambiguated because Antigravity indexes model options by label.
    let label_created = catalog["models"][&created.name]["displayName"].as_str().unwrap();
    let label_anth = catalog["models"][&anth.name]["displayName"].as_str().unwrap();
    let label_gem = catalog["models"][&gem.name]["displayName"].as_str().unwrap();
    assert_eq!(label_created, "Store Test");
    assert_eq!(label_anth, "Store Test (2)");
    assert_eq!(label_gem, "Store Test (3)");
    let unique_labels: std::collections::HashSet<&str> =
        [label_created, label_anth, label_gem].into_iter().collect();
    assert_eq!(unique_labels.len(), 3);
    assert_eq!(catalog["models"][&created.name]["model"], "MODEL_PLACEHOLDER_M1000");
    assert_eq!(catalog["models"][&anth.name]["supportsThinking"], true);

    let by_name = resolve_model_from_request(&json!({"model": created.name})).unwrap().unwrap();
    assert_eq!(by_name.id, created.id);
    let by_placeholder = resolve_model_from_request(&json!({"model": "MODEL_PLACEHOLDER_M1001"})).unwrap().unwrap();
    assert_eq!(by_placeholder.id, anth.id);
    let by_model_id = resolve_model_from_request(&json!({"model": "gemini-test"})).unwrap().unwrap();
    assert_eq!(by_model_id.id, gem.id);

    // Update: disable model -> disappears from catalog and model-id fallback
    let mut off = model_input("gemini-test", "https://generativelanguage.googleapis.com", "generateContent", "gemini");
    off.enabled = Some(false);
    let updated = save_model(off, Some(&gem.id)).unwrap();
    assert!(!updated.enabled);
    assert_eq!(updated.created_at, gem.created_at);
    let catalog = build_catalog().unwrap();
    assert!(catalog["models"].get(&gem.name).is_none());
    assert!(resolve_model_from_request(&json!({"model": "gemini-test"})).unwrap().is_none());

    // Calls
    record_call(&NewCall {
        model_id: Some(created.id.clone()),
        model_name: Some("Store Test".into()),
        status: 200,
        stream: true,
        ttft_ms: Some(120),
        duration_ms: Some(450),
        prompt_tokens: 10,
        completion_tokens: 20,
        error: None,
        request_data: Some("{\"input\":\"hello\"}".into()),
        response_data: Some("{\"output\":\"world\"}".into()),
    })
    .unwrap();
    record_call(&NewCall {
        model_id: Some(created.id.clone()),
        model_name: Some("Store Test".into()),
        status: 502,
        stream: false,
        ttft_ms: None,
        duration_ms: Some(80),
        prompt_tokens: 0,
        completion_tokens: 0,
        error: Some("upstream down".into()),
        request_data: None,
        response_data: None,
    })
    .unwrap();
    let calls = list_calls(10).unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(count_calls().unwrap(), 2);
    assert_eq!(calls[0].status, 502);
    assert_eq!(calls[0].error.as_deref(), Some("upstream down"));
    assert_eq!(calls[1].stream, true);
    assert_eq!(calls[1].ttft_ms, Some(120));
    assert!(!calls[0].has_detail);
    assert!(calls[1].has_detail);
    let detail = get_call_detail(calls[1].id).unwrap().unwrap();
    assert_eq!(detail.request_data, Some(json!({"input": "hello"})));
    assert_eq!(detail.response_data, Some(json!({"output": "world"})));
    let no_detail = get_call_detail(calls[0].id).unwrap().unwrap();
    assert!(no_detail.request_data.is_none());
    assert!(no_detail.response_data.is_none());
    assert!(get_call_detail(999_999).unwrap().is_none());

    // Clearing cache removes every call record without touching models/settings.
    assert_eq!(clear_calls().unwrap(), 2);
    assert_eq!(count_calls().unwrap(), 0);
    assert!(list_calls(10).unwrap().is_empty());
    assert_eq!(list_models().unwrap().len(), 3);
    assert_eq!(clear_calls().unwrap(), 0);

    // Integration flags
    assert!(get_integration("originalCloudCodeEnv").unwrap().is_none());
    set_integration("originalCloudCodeEnv", Some("http://old")).unwrap();
    assert_eq!(get_integration("originalCloudCodeEnv").unwrap().as_deref(), Some("http://old"));
    set_integration("originalCloudCodeEnv", None).unwrap();
    assert!(get_integration("originalCloudCodeEnv").unwrap().is_none());
    remove_integration("originalCloudCodeEnv").unwrap();
    assert!(!has_integration("originalCloudCodeEnv").unwrap());

    // Strict API key rule: remote endpoints require a key, local ones do not.
    let mut no_key = model_input("no-key", "https://example.com", "chat", "openai");
    no_key.api_key = Some(String::new());
    assert!(save_model(no_key, None).unwrap_err().contains("API Key"));

    // Creating a local model without a key is allowed.
    let mut local = model_input("local-ollama", "http://127.0.0.1:11434", "chat", "openai");
    local.api_key = Some(String::new());
    local.display_name = Some("Local Ollama".into());
    let local_model = save_model(local, None).unwrap();
    assert_eq!(local_model.api_key, "");
    assert_eq!(list_models().unwrap().len(), 4);

    // Updating with a blank API key keeps the stored secret.
    let mut rename = ModelInput::default();
    rename.display_name = Some("Store Test Renamed".into());
    rename.api_key = Some(String::new());
    rename.use_full_url = Some(true);
    let renamed = save_model(rename, Some(&created.id)).unwrap();
    assert_eq!(renamed.display_name, "Store Test Renamed");
    assert_eq!(renamed.api_key, "sk-store");
    assert_eq!(renamed.use_full_url, true);
    assert_eq!(renamed.group_name, "主力");

    // Duplicate copies the stored key server-side and gets a unique name.
    let copy = duplicate_model(&created.id).unwrap();
    assert_eq!(copy.display_name, "Store Test Renamed 副本");
    assert_eq!(copy.api_key, "sk-store");
    assert_ne!(copy.id, created.id);
    assert_eq!(copy.model_id, "unit-model");
    assert_eq!(list_models().unwrap().len(), 5);
    assert!(delete_model(&copy.id).unwrap());
    assert!(delete_model(&local_model.id).unwrap());
    assert_eq!(list_models().unwrap().len(), 3);

    // Delete
    assert!(delete_model(&created.id).unwrap());
    assert!(delete_model(&created.id).unwrap() == false);
    assert_eq!(list_models().unwrap().len(), 2);

    // Configuration export contains raw keys for backup; import validates and
    // atomically replaces or merges models and applies system settings.
    let exported = backup::export_config().unwrap();
    assert_eq!(exported["format"], "antigravity-byok-config");
    assert_eq!(exported["version"], 1);
    let exported_models = exported["models"].as_array().unwrap();
    assert_eq!(exported_models.len(), 2);
    assert!(exported_models[0].get("apiKey").and_then(|v| v.as_str()).is_some());
    assert!(exported_models[0].get("id").is_none());
    let bad = json!({"format": "bad", "version": 1, "models": []});
    assert!(backup::import_config(&bad, "merge").is_err());
    assert_eq!(list_models().unwrap().len(), 2);

    let mut replace_config = exported.clone();
    let mut imported_model = exported_models[0].clone();
    imported_model["displayName"] = json!("Imported Model");
    imported_model["modelId"] = json!("imported-model");
    imported_model["apiKey"] = json!("sk-imported");
    replace_config["models"] = json!([imported_model]);
    replace_config["settings"]["detailMode"] = json!(true);
    let result = backup::import_config(&replace_config, "replace").unwrap();
    assert_eq!(result["mode"], "replace");
    assert_eq!(result["imported"], 1);
    let after_import = list_models().unwrap();
    assert_eq!(after_import.len(), 1);
    assert_eq!(after_import[0].display_name, "Imported Model");
    assert_eq!(after_import[0].model_id, "imported-model");
    assert_eq!(after_import[0].api_key, "sk-imported");
    assert!(load_desktop_settings().detail_mode);

    // Merge keeps unrelated models and updates matching ones.
    let merge_config = exported.clone();
    let mut updated = exported_models[0].clone();
    updated["displayName"] = json!("Imported Model Updated");
    updated["modelId"] = json!("imported-model");
    updated["apiKey"] = json!("");
    let mut extra = exported_models[1].clone();
    extra["displayName"] = json!("Extra Model");
    extra["modelId"] = json!("extra-model");
    let mut merge_body = merge_config;
    merge_body["models"] = json!([updated, extra]);
    merge_body["settings"]["detailMode"] = json!(false);
    let result = backup::import_config(&merge_body, "merge").unwrap();
    assert_eq!(result["imported"], 2);
    let merged = list_models().unwrap();
    assert_eq!(merged.len(), 2);
    assert!(merged.iter().any(|m| m.display_name == "Imported Model Updated" && m.api_key == "sk-imported"));
    assert!(merged.iter().any(|m| m.display_name == "Extra Model" && m.api_key == "sk-store"));
    assert!(!load_desktop_settings().detail_mode);

    // The persisted database is encrypted and never stores models in plaintext.
    let raw_db = std::fs::read(dir.join("byok.db")).unwrap();
    assert!(raw_db.starts_with(b"BYOKDB1\0"));
    assert!(!raw_db.windows(8).any(|window| window == b"sk-store"));
    assert!(!raw_db.windows(13).any(|window| window == b"Imported Mode"));
    let key_text = std::fs::read_to_string(dir.join("byok.key")).unwrap();
    assert_eq!(key_text.trim().len(), 44);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for name in ["byok.db", "byok.key"] {
            let mode = std::fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{name} permissions");
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}
