use crate::gateway::config::{ide_settings_path, ide_state_db_path, is_macos, is_windows, local_url};
use crate::gateway::proto::{
    encode_oauth_topic, signed_in_context, topic_contains_token, FAKE_ACCESS_TOKEN, FAKE_REFRESH_TOKEN,
};
use crate::gateway::store::{get_integration, has_integration, remove_integration, set_integration};
use chrono::Utc;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use tokio::process::Command;

const OAUTH_KEY: &str = "antigravityUnifiedStateSync.oauthToken";
const CLOUD_CODE_KEY: &str = "jetski.cloudCodeUrl";

fn skip_process_check() -> bool {
    std::env::var("BYOK_SKIP_PROCESS_CHECK").as_deref() == Ok("1")
}

pub async fn is_ide_running() -> bool {
    if skip_process_check() {
        return false;
    }
    if is_macos() {
        let Ok(out) = Command::new("pgrep")
            .args(["-fl", "Antigravity IDE.app/Contents/MacOS/Electron"])
            .output()
            .await
        else {
            return false;
        };
        return String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.contains("pgrep"))
            .next()
            .is_some();
    }
    if is_windows() {
        return crate::gateway::platform::process_running("Antigravity IDE.exe");
    }
    let Ok(out) = Command::new("pgrep").args(["-fl", "antigravity-ide"]).output().await else {
        return false;
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.contains("pgrep"))
        .next()
        .is_some()
}

/// Strip JSONC comments and trailing commas from VS Code settings.json.
fn strip_jsonc(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            continue;
        }
        if c == '/' {
            match chars.peek() {
                Some('/') => {
                    chars.next();
                    for n in chars.by_ref() {
                        if n == '\n' {
                            out.push('\n');
                            break;
                        }
                    }
                    continue;
                }
                Some('*') => {
                    chars.next();
                    let mut prev = ' ';
                    for n in chars.by_ref() {
                        if prev == '*' && n == '/' {
                            break;
                        }
                        if n == '\n' {
                            out.push('\n');
                        }
                        prev = n;
                    }
                    continue;
                }
                _ => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
    // Remove trailing commas before } or ]
    let mut cleaned = String::with_capacity(out.len());
    let mut chars = out.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if in_string {
            cleaned.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '"' {
            in_string = true;
            cleaned.push(c);
            continue;
        }
        if c == ',' {
            let mut lookahead = chars.clone();
            let mut found_closer = false;
            while let Some(n) = lookahead.next() {
                if n.is_whitespace() {
                    continue;
                }
                found_closer = n == '}' || n == ']';
                break;
            }
            if found_closer {
                continue;
            }
        }
        cleaned.push(c);
    }
    cleaned
}

fn read_settings() -> Value {
    let file = ide_settings_path();
    let Ok(raw) = std::fs::read_to_string(file) else {
        return json!({});
    };
    if raw.trim().is_empty() {
        return json!({});
    }
    let cleaned = strip_jsonc(&raw);
    serde_json::from_str(&cleaned).unwrap_or_else(|_| json!({}))
}

fn write_settings(settings: &Value) -> Result<(), String> {
    let file = ide_settings_path();
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let temp = file.with_extension("json.byok.tmp");
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(&temp, format!("{}\n", text)).map_err(|e| e.to_string())?;
    std::fs::rename(&temp, &file).map_err(|e| e.to_string())?;
    Ok(())
}

fn read_oauth_blob() -> Option<String> {
    let file = ide_state_db_path();
    if !file.exists() {
        return None;
    }
    let db = Connection::open(&file).ok()?;
    db.query_row(
        "SELECT value FROM ItemTable WHERE key = ?1",
        [OAUTH_KEY],
        |r| r.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
}

fn write_oauth_blob(blob: &str) -> Result<(), String> {
    let file = ide_state_db_path();
    if !file.exists() {
        return Err(format!("找不到 Antigravity 状态数据库：{}", file.display()));
    }
    let db = Connection::open(&file).map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO ItemTable (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![OAUTH_KEY, blob],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn integration_status(port: u16) -> Result<Value, String> {
    let target = local_url(port);
    let settings = read_settings();
    let current_url = settings
        .get(CLOUD_CODE_KEY)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let oauth = read_oauth_blob();
    let has_fake_token = oauth
        .as_deref()
        .map(|blob| topic_contains_token(blob, FAKE_ACCESS_TOKEN))
        .unwrap_or(false);
    let gateway_linked = current_url.as_deref() == Some(target.as_str());
    Ok(json!({
        "ideRunning": is_ide_running().await,
        "settingsPath": ide_settings_path(),
        "stateDbPath": ide_state_db_path(),
        "cloudCodeUrl": current_url,
        "gatewayUrl": target,
        "gatewayLinked": gateway_linked,
        "fakeTokenInjected": has_fake_token,
        "ready": gateway_linked && has_fake_token,
    }))
}

pub async fn apply_integration(port: u16) -> Result<Value, String> {
    if is_ide_running().await {
        return Err("请先完全退出 Antigravity IDE，再点击「一键接入」；否则客户端可能用内存中的旧配置覆盖接入结果。".to_string());
    }
    let target = local_url(port);
    let original_url = read_settings()
        .get(CLOUD_CODE_KEY)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let original_blob = read_oauth_blob();
    if !has_integration("originalCloudCodeUrl")? {
        set_integration("originalCloudCodeUrl", original_url.as_deref())?;
    }
    if !has_integration("originalOauthBlob")? {
        set_integration("originalOauthBlob", original_blob.as_deref())?;
    }
    let mut settings = read_settings();
    settings[CLOUD_CODE_KEY] = json!(target);
    write_settings(&settings)?;

    let expiry = Utc::now().timestamp() + 20 * 365 * 24 * 3600;
    let blob = encode_oauth_topic(
        FAKE_ACCESS_TOKEN,
        FAKE_REFRESH_TOKEN,
        expiry,
        &json!({"state": "signedIn", "context": signed_in_context()}),
    );
    write_oauth_blob(&blob)?;
    set_integration("appliedAt", Some(&Utc::now().to_rfc3339()))?;
    integration_status(port).await
}

pub async fn restore_integration(port: u16) -> Result<Value, String> {
    if is_ide_running().await {
        return Err("请先完全退出 Antigravity IDE，再还原官方配置。".to_string());
    }
    let original_url = get_integration("originalCloudCodeUrl")?;
    let mut settings = read_settings();
    match original_url {
        None => {
            settings.as_object_mut().map(|m| m.remove(CLOUD_CODE_KEY));
        }
        Some(url) => {
            settings[CLOUD_CODE_KEY] = json!(url);
        }
    }
    write_settings(&settings)?;

    match get_integration("originalOauthBlob")? {
        Some(blob) => write_oauth_blob(&blob)?,
        None => {
            let blob = encode_oauth_topic(
                "",
                "",
                0,
                &json!({"state": "signedOut", "context": signed_in_context()}),
            );
            write_oauth_blob(&blob)?;
        }
    }
    remove_integration("originalCloudCodeUrl")?;
    remove_integration("originalOauthBlob")?;
    remove_integration("appliedAt")?;
    integration_status(port).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonc_stripping_works() {
        let raw = r#"{
          // comment
          "a": 1, /* block */
          "b": [1, 2,],
          "c": "http://example.com",
        }"#;
        let v: Value = serde_json::from_str(&strip_jsonc(raw)).unwrap();
        assert_eq!(v["a"], 1);
        assert_eq!(v["b"], json!([1, 2]));
        assert_eq!(v["c"], "http://example.com");
    }
}
