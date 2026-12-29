//! Portable configuration export / import (models + system settings).

use crate::gateway::settings::{load_desktop_settings, update_desktop_settings, DesktopSettingsPatch};
use crate::gateway::store::{import_models, list_models, now_iso, ModelInput};
use serde_json::{json, Value};

pub const CONFIG_FORMAT: &str = "antigravity-byok-config";
pub const CONFIG_VERSION: u32 = 1;

pub fn export_config() -> Result<Value, String> {
    let models = list_models()?;
    let exported_models: Vec<Value> = models
        .into_iter()
        .enumerate()
        .map(|(index, model)| {
            let mut value = serde_json::to_value(&model).unwrap_or_else(|_| json!({}));
            if let Some(object) = value.as_object_mut() {
                object.remove("id");
                object.remove("name");
                object.remove("enumId");
                object.remove("createdAt");
                object.remove("updatedAt");
                object.insert("sortOrder".to_string(), json!(index));
            }
            value
        })
        .collect();
    let settings = serde_json::to_value(load_desktop_settings()).map_err(|e| e.to_string())?;
    Ok(json!({
        "format": CONFIG_FORMAT,
        "version": CONFIG_VERSION,
        "exportedAt": now_iso(),
        "models": exported_models,
        "settings": settings,
    }))
}

pub fn import_config(config: &Value, mode: &str) -> Result<Value, String> {
    let format = config
        .get("format")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if format != CONFIG_FORMAT {
        return Err(format!(
            "配置文件格式无效，需要 {CONFIG_FORMAT} 格式的 JSON 文件"
        ));
    }
    let version = config.get("version").and_then(|v| v.as_u64()).unwrap_or(0);
    if version == 0 || version > CONFIG_VERSION as u64 {
        return Err(format!(
            "不支持的配置文件版本：{version}（当前支持 {CONFIG_VERSION}）"
        ));
    }
    let replace = match mode {
        "replace" => true,
        "merge" | "" => false,
        other => return Err(format!("未知的导入方式：{other}")),
    };
    let models_value = config
        .get("models")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "配置文件缺少 models 数组".to_string())?;
    let mut inputs: Vec<ModelInput> = Vec::with_capacity(models_value.len());
    for (index, item) in models_value.iter().enumerate() {
        let input: ModelInput = serde_json::from_value(item.clone())
            .map_err(|e| format!("第 {} 个模型配置无效：{e}", index + 1))?;
        inputs.push(input);
    }
    let settings_patch: Option<DesktopSettingsPatch> = match config.get("settings") {
        Some(Value::Null) | None => None,
        Some(value) => Some(
            serde_json::from_value(value.clone())
                .map_err(|e| format!("配置文件中的系统设置无效：{e}"))?,
        ),
    };

    let imported = import_models(inputs, replace)?;
    if let Some(patch) = settings_patch {
        update_desktop_settings(patch)?;
    }
    Ok(json!({
        "mode": if replace { "replace" } else { "merge" },
        "imported": imported.len(),
        "ids": imported.iter().map(|m| m.id.clone()).collect::<Vec<_>>(),
    }))
}
