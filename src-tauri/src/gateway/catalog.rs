use crate::gateway::store::{get_model_by_enum_id, get_model_by_name, list_models, ModelConfig};
use serde_json::{json, Value};
use std::collections::HashSet;

/// Antigravity keys model options by `label` (the proto conversion of
/// `displayName`) and looks them up through `agentModelSorts[].groups[].modelLabels`.
/// Duplicate labels silently overwrite each other in that map, so every enabled
/// model must expose a distinct display name.
fn unique_label(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base} ({n})");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

/// Build Antigravity's `FetchAvailableModelsResponse` entirely from configured models.
pub fn build_catalog() -> Result<Value, String> {
    let models: Vec<ModelConfig> = list_models()?
        .into_iter()
        .filter(|m| m.enabled)
        .collect();
    let mut map = serde_json::Map::new();
    let mut ids = Vec::new();
    let mut labels = HashSet::new();
    for model in &models {
        ids.push(json!(model.name));
        let raw_label = model.display_name.trim();
        let base_label = if raw_label.is_empty() {
            if model.model_id.trim().is_empty() {
                model.name.as_str()
            } else {
                model.model_id.trim()
            }
        } else {
            raw_label
        };
        let label = unique_label(base_label, &mut labels);
        let images = model.supports_images;
        let thinking_budget = if model.supports_thinking {
            (model.max_output_tokens / 2).min(8192)
        } else {
            0
        };
        let mut mime = json!({"text/plain": true});
        if images {
            mime["image/png"] = json!(true);
            mime["image/jpeg"] = json!(true);
            mime["image/webp"] = json!(true);
        }
        map.insert(
            model.name.clone(),
            json!({
                "displayName": label,
                "description": format!("BYOK · {} · {}", model.provider, model.model_id),
                "model": format!("MODEL_PLACEHOLDER_M{}", model.enum_id),
                "maxTokens": model.context_window,
                "maxOutputTokens": model.max_output_tokens,
                "supportsImages": images,
                "supportsThinking": model.supports_thinking,
                "thinkingBudget": thinking_budget,
                "supportedMimeTypes": mime,
                "modelExperiments": {
                    "experiments": {
                        "CASCADE_USE_EXPERIMENT_CHECKPOINTER": {
                            "stringValue": json!({"maxOutputTokens": model.max_output_tokens}).to_string()
                        }
                    }
                }
            }),
        );
    }
    let sorts = if ids.is_empty() {
        json!([])
    } else {
        // Antigravity's model picker only renders the first group of the sort
        // whose name is "Recommended" (case-insensitive). Other sort names are
        // ignored and leave the picker empty.
        json!([{
            "displayName": "Recommended",
            "groups": [{"displayName": "Recommended", "modelIds": ids}]
        }])
    };
    Ok(json!({
        "models": map,
        "defaultAgentModelId": models.first().map(|m| m.name.clone()).unwrap_or_default(),
        "agentModelSorts": sorts,
    }))
}

/// Cloud Code requests identify a model by slug, enum string or numeric enum.
pub fn resolve_model_from_request(body: &Value) -> Result<Option<ModelConfig>, String> {
    let selector = body
        .get("model")
        .or_else(|| body.get("modelId"))
        .or_else(|| body.get("model_id"));
    let Some(selector) = selector else {
        return Ok(None);
    };
    if let Some(num) = selector.as_u64() {
        return get_model_by_enum_id(num as i64);
    }
    let Some(text) = selector.as_str() else {
        return Ok(None);
    };
    let clean = text.trim_start_matches("models/");
    if clean.starts_with("MODEL_PLACEHOLDER_M") || clean.starts_with("MODEL_PLACEHOLDER_") {
        let suffix = clean.trim_start_matches("MODEL_PLACEHOLDER_").trim_start_matches('M');
        if suffix.len() >= 3 {
            if let Ok(enum_id) = suffix.parse::<i64>() {
                return get_model_by_enum_id(enum_id);
            }
        }
    }
    if let Some(model) = get_model_by_name(clean)? {
        return Ok(Some(model));
    }
    // Convenience fallback: allow selecting a model by its provider model id.
    let fallback = list_models()?
        .into_iter()
        .find(|m| m.enabled && m.model_id == clean);
    Ok(fallback)
}
