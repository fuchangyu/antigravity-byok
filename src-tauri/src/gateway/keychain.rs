use crate::gateway::config::data_dir;
use crate::gateway::proto::FAKE_ACCESS_TOKEN;
use crate::gateway::store::{get_integration, has_integration, remove_integration, set_integration};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::path::PathBuf;

#[cfg(target_os = "macos")]
use tokio::process::Command;

#[cfg(target_os = "macos")]
const SERVICE: &str = "gemini";
#[cfg(target_os = "macos")]
const ACCOUNT: &str = "antigravity-unified";
const PREFIX: &str = "go-keyring-base64:";
#[cfg(windows)]
const WINDOWS_ORIGINAL_KEY: &str = "originalWindowsCredentials";

fn test_store() -> PathBuf {
    data_dir().join("test-keychain.txt")
}

fn test_mode() -> bool {
    std::env::var("BYOK_TEST_KEYCHAIN").as_deref() == Ok("1")
}

fn read_test_token() -> Option<String> {
    std::fs::read_to_string(test_store())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn write_test_token(value: &str) -> Result<(), String> {
    std::fs::create_dir_all(data_dir()).map_err(|e| e.to_string())?;
    std::fs::write(test_store(), format!("{}\n", value)).map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
async fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd)
        .args(args)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

#[cfg(windows)]
mod wincred {
    use std::ffi::c_void;
    use std::ptr;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_MAX_CREDENTIAL_BLOB_SIZE,
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn read(target: &str) -> Result<Option<Vec<u8>>, String> {
        let target_w = wide(target);
        let mut cred: *mut CREDENTIALW = ptr::null_mut();
        let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) };
        if ok == 0 {
            let code = unsafe { GetLastError() };
            if code == ERROR_NOT_FOUND {
                return Ok(None);
            }
            return Err(format!("读取 Windows 凭据 {} 失败（错误 {}）", target, code));
        }
        let bytes = unsafe {
            let entry = &*cred;
            let bytes =
                if entry.CredentialBlobSize == 0 || entry.CredentialBlob.is_null() {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(
                        entry.CredentialBlob,
                        entry.CredentialBlobSize as usize,
                    )
                    .to_vec()
                };
            CredFree(cred as *const c_void);
            bytes
        };
        Ok(Some(bytes))
    }

    pub fn write(target: &str, user: &str, value: &[u8]) -> Result<(), String> {
        if value.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err("凭据内容超过 Windows 凭据管理器大小限制".to_string());
        }
        let target_w = wide(target);
        let user_w = wide(user);
        let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
        cred.Type = CRED_TYPE_GENERIC;
        cred.TargetName = target_w.as_ptr() as *mut u16;
        cred.UserName = user_w.as_ptr() as *mut u16;
        cred.CredentialBlobSize = value.len() as u32;
        cred.CredentialBlob = value.as_ptr() as *mut u8;
        cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
        let ok = unsafe { CredWriteW(&cred, 0) };
        if ok == 0 {
            let code = unsafe { GetLastError() };
            return Err(format!("写入 Windows 凭据 {} 失败（错误 {}）", target, code));
        }
        Ok(())
    }

    pub fn delete(target: &str) -> Result<(), String> {
        let target_w = wide(target);
        let ok = unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let code = unsafe { GetLastError() };
            if code == ERROR_NOT_FOUND {
                return Ok(());
            }
            return Err(format!("删除 Windows 凭据 {} 失败（错误 {}）", target, code));
        }
        Ok(())
    }
}

#[cfg(windows)]
const WIN_UNIFIED: usize = 0;
#[cfg(windows)]
const WIN_PERSONAL: usize = 1;
/// Antigravity App 2.40+ 有两个凭据槽位，Windows 凭据管理器中的 target 为 `gemini:<账号名>`。
#[cfg(windows)]
const WIN_TARGETS: [(&str, &str); 2] = [
    ("gemini:antigravity-unified", "antigravity-unified"),
    ("gemini:antigravity", "antigravity"),
];

#[cfg(windows)]
fn windows_unified_marker() -> PathBuf {
    let base = std::env::var("ANTIGRAVITY_DATA_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("GEMINI_DATA_DIR")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::gateway::config::home_dir().join(".gemini"));
    base.join("antigravity-unified-session")
}

#[cfg(windows)]
fn windows_active_slot() -> usize {
    if std::fs::metadata(windows_unified_marker())
        .map(|m| m.is_file())
        .unwrap_or(false)
    {
        WIN_UNIFIED
    } else {
        WIN_PERSONAL
    }
}

#[cfg(windows)]
fn read_windows_bytes(idx: usize) -> Option<Vec<u8>> {
    wincred::read(WIN_TARGETS[idx].0)
        .ok()
        .flatten()
        .filter(|bytes| !bytes.is_empty())
}

#[cfg(windows)]
fn read_windows_slot(idx: usize) -> Option<String> {
    read_windows_bytes(idx).map(|bytes| String::from_utf8_lossy(&bytes).to_string())
}

#[cfg(windows)]
fn read_token_windows() -> Option<String> {
    let active = windows_active_slot();
    let other = if active == WIN_UNIFIED {
        WIN_PERSONAL
    } else {
        WIN_UNIFIED
    };
    read_windows_slot(active).or_else(|| read_windows_slot(other))
}

#[cfg(windows)]
fn write_windows_slot(idx: usize, value: &[u8]) -> Result<(), String> {
    let (target, user) = WIN_TARGETS[idx];
    wincred::write(target, user, value)
}

#[cfg(windows)]
fn delete_windows_slot(idx: usize) -> Result<(), String> {
    wincred::delete(WIN_TARGETS[idx].0)
}

#[cfg(windows)]
fn windows_fake_injected() -> bool {
    [WIN_UNIFIED, WIN_PERSONAL]
        .iter()
        .any(|&idx| has_fake_keychain_token(read_windows_slot(idx).as_deref()))
}

#[cfg(windows)]
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct WindowsCredentials {
    unified: Option<String>,
    personal: Option<String>,
}

#[cfg(windows)]
fn apply_windows_keychain() -> Result<bool, String> {
    if !has_integration(WINDOWS_ORIGINAL_KEY)? {
        let snapshot = WindowsCredentials {
            unified: read_windows_bytes(WIN_UNIFIED).map(|b| STANDARD.encode(b)),
            personal: read_windows_bytes(WIN_PERSONAL).map(|b| STANDARD.encode(b)),
        };
        let encoded = serde_json::to_string(&snapshot).map_err(|e| e.to_string())?;
        set_integration(WINDOWS_ORIGINAL_KEY, Some(&encoded))?;
    }
    // Windows 上 Antigravity 直接读取明文 JSON（macOS 才带 go-keyring-base64: 前缀）。
    write_windows_slot(WIN_UNIFIED, fake_token_json(true).as_bytes())?;
    write_windows_slot(WIN_PERSONAL, fake_token_json(false).as_bytes())?;
    Ok(windows_fake_injected())
}

#[cfg(windows)]
fn restore_windows_slot(idx: usize, original: Option<&str>) -> Result<(), String> {
    match original {
        Some(encoded) => {
            let bytes = STANDARD.decode(encoded).map_err(|e| e.to_string())?;
            write_windows_slot(idx, &bytes)
        }
        None => delete_windows_slot(idx),
    }
}

#[cfg(windows)]
fn restore_windows_keychain() -> Result<bool, String> {
    if has_integration(WINDOWS_ORIGINAL_KEY)? {
        if let Some(raw) = get_integration(WINDOWS_ORIGINAL_KEY)? {
            let snapshot: WindowsCredentials = serde_json::from_str(&raw)
                .map_err(|e| format!("解析 Windows 凭据备份失败：{}", e))?;
            restore_windows_slot(WIN_UNIFIED, snapshot.unified.as_deref())?;
            restore_windows_slot(WIN_PERSONAL, snapshot.personal.as_deref())?;
        }
        remove_integration(WINDOWS_ORIGINAL_KEY)?;
    } else {
        // 没有备份记录时只清理自己写入的伪凭据，绝不删除用户真实凭据。
        for idx in [WIN_UNIFIED, WIN_PERSONAL] {
            if has_fake_keychain_token(read_windows_slot(idx).as_deref()) {
                delete_windows_slot(idx)?;
            }
        }
    }
    Ok(windows_fake_injected())
}

pub async fn read_keychain_token() -> Option<String> {
    if test_mode() {
        return read_test_token();
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("security")
            .args(["find-generic-password", "-s", SERVICE, "-a", ACCOUNT, "-g"])
            .output()
            .await
            .ok()?;
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .replace('\r', "");
        // security prints `password: "..."\n` at the end of stderr.
        let marker = "password: \"";
        let rest = combined.rsplit_once(marker)?.1;
        let token = rest.split_once('"')?.0.to_string();
        Some(token)
    }
    #[cfg(windows)]
    {
        return read_token_windows();
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        None
    }
}

#[cfg(target_os = "macos")]
async fn write_macos_token(value: &str) -> Result<(), String> {
    let out = Command::new("security")
        .args([
            "add-generic-password",
            "-U",
            "-s",
            SERVICE,
            "-a",
            ACCOUNT,
            "-w",
            value,
        ])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "写入钥匙串失败：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn fake_token_json(unified: bool) -> String {
    let expiry = (Utc::now() + Duration::days(3650)).to_rfc3339();
    let mut payload = serde_json::Map::new();
    if unified {
        payload.insert("unified".to_string(), json!(true));
    }
    payload.insert("auth_method".to_string(), json!("consumer"));
    payload.insert(
        "token".to_string(),
        json!({
            "access_token": FAKE_ACCESS_TOKEN,
            "token_type": "Bearer",
            "refresh_token": "byok-local-offline-refresh",
            "expiry": expiry,
        }),
    );
    payload.insert("id_token_email".to_string(), json!("byok@local"));
    payload.insert("writer_id".to_string(), json!("byok-local-writer"));
    Value::Object(payload).to_string()
}

pub fn make_fake_keychain_token() -> String {
    format!("{}{}", PREFIX, STANDARD.encode(fake_token_json(true)))
}

fn decode_token_json(value: &str) -> Option<Value> {
    let trimmed = value.trim();
    let json_text = match trimmed.strip_prefix(PREFIX) {
        Some(encoded) => {
            let bytes = STANDARD.decode(encoded.trim()).ok()?;
            String::from_utf8(bytes).ok()?
        }
        None => trimmed.to_string(),
    };
    serde_json::from_str(&json_text).ok()
}

pub fn has_fake_keychain_token(value: Option<&str>) -> bool {
    let Some(value) = value else { return false };
    let Some(payload) = decode_token_json(value) else {
        return false;
    };
    payload
        .pointer("/token/access_token")
        .and_then(|v| v.as_str())
        == Some(FAKE_ACCESS_TOKEN)
}

#[cfg(target_os = "macos")]
async fn apply_macos_keychain() -> Result<bool, String> {
    let original = read_keychain_token().await;
    if !has_integration("originalKeychainToken")? {
        set_integration("originalKeychainToken", original.as_deref())?;
    }
    write_macos_token(&make_fake_keychain_token()).await?;
    Ok(has_fake_keychain_token(
        read_keychain_token().await.as_deref(),
    ))
}

#[cfg(target_os = "macos")]
async fn restore_macos_keychain() -> Result<bool, String> {
    if has_integration("originalKeychainToken")? {
        if let Some(value) = get_integration("originalKeychainToken")? {
            write_macos_token(&value).await?;
        } else {
            let _ = run("security", &["delete-generic-password", "-s", SERVICE, "-a", ACCOUNT]).await;
        }
        remove_integration("originalKeychainToken")?;
    } else if has_fake_keychain_token(read_keychain_token().await.as_deref()) {
        let _ = run("security", &["delete-generic-password", "-s", SERVICE, "-a", ACCOUNT]).await;
    }
    Ok(has_fake_keychain_token(
        read_keychain_token().await.as_deref(),
    ))
}

pub async fn apply_keychain_token() -> Result<bool, String> {
    if test_mode() {
        let original = read_test_token();
        if !has_integration("originalKeychainToken")? {
            set_integration("originalKeychainToken", original.as_deref())?;
        }
        write_test_token(&make_fake_keychain_token())?;
        return Ok(has_fake_keychain_token(read_test_token().as_deref()));
    }
    #[cfg(target_os = "macos")]
    {
        return apply_macos_keychain().await;
    }
    #[cfg(windows)]
    {
        return apply_windows_keychain();
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Err("当前平台暂不支持自动注入系统凭据".to_string())
    }
}

pub async fn restore_keychain_token() -> Result<bool, String> {
    if test_mode() {
        if has_integration("originalKeychainToken")? {
            if let Some(value) = get_integration("originalKeychainToken")? {
                write_test_token(&value)?;
            } else {
                let _ = std::fs::remove_file(test_store());
            }
            remove_integration("originalKeychainToken")?;
        }
        return Ok(has_fake_keychain_token(read_test_token().as_deref()));
    }
    #[cfg(target_os = "macos")]
    {
        return restore_macos_keychain().await;
    }
    #[cfg(windows)]
    {
        return restore_windows_keychain();
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_token_detection_accepts_macos_and_windows_payloads() {
        let mac = make_fake_keychain_token();
        assert!(mac.starts_with(PREFIX));
        assert!(has_fake_keychain_token(Some(&mac)));

        let windows = fake_token_json(true);
        assert!(!windows.starts_with(PREFIX));
        assert!(has_fake_keychain_token(Some(&windows)));

        let personal = fake_token_json(false);
        assert!(has_fake_keychain_token(Some(&personal)));
        assert!(serde_json::from_str::<Value>(&personal)
            .unwrap()
            .get("unified")
            .is_none());

        assert!(!has_fake_keychain_token(None));
        assert!(!has_fake_keychain_token(Some("not-json")));
        assert!(!has_fake_keychain_token(Some(
            r#"{"token":{"access_token":"real-token"}}"#
        )));
    }
}
