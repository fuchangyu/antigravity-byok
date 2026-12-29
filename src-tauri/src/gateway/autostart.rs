//! Cross-platform "launch at login" integration.
//!
//! - macOS: LaunchAgent plist in `~/Library/LaunchAgents`
//! - Windows: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
//! - Linux: XDG autostart `.desktop` entry in `~/.config/autostart`

#[cfg(any(target_os = "macos", target_os = "linux"))]
use crate::gateway::config::home_dir;
use serde::Serialize;
use std::path::{Path, PathBuf};

pub const LABEL: &str = "com.antigravity.byok";
const APP_NAME: &str = "antigravity-byok";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoStartStatus {
    pub supported: bool,
    pub enabled: bool,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn override_dir() -> Option<PathBuf> {
    std::env::var("BYOK_AUTOSTART_DIR")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Resolve the desktop application executable. When the console is opened from
/// the standalone `gateway` debug binary, prefer a sibling desktop executable.
pub fn target_executable() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法定位当前程序：{e}"))?;
    let stem = exe
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if stem == "gateway" {
        let sibling = exe.with_file_name(if cfg!(windows) {
            format!("{APP_NAME}.exe")
        } else {
            APP_NAME.to_string()
        });
        if sibling.exists() {
            return Ok(sibling);
        }
    }
    Ok(exe)
}

#[derive(Debug, Clone, Default)]
pub struct AutoStartEntry {
    pub path: String,
    pub content: String,
}

#[cfg(any(target_os = "macos", test))]
fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(any(target_os = "macos", test))]
fn launch_agent_content(exe: &Path) -> String {
    let program = xml_escape(&exe.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{program}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <false/>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
    )
}

#[allow(dead_code)]
fn desktop_entry_quote(exe: &Path) -> String {
    let raw = exe.to_string_lossy();
    let mut out = String::from("\"");
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '`' => out.push_str("\\`"),
            '$' => out.push_str("\\$"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

#[allow(dead_code)]
fn linux_autostart_content(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={APP_NAME}\nComment=Antigravity local BYOK gateway\nExec={}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        desktop_entry_quote(exe)
    )
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::fs;
    use std::process::Command;

    pub fn entry_path() -> PathBuf {
        if let Some(dir) = override_dir() {
            return dir.join(format!("{LABEL}.plist"));
        }
        home_dir()
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{LABEL}.plist"))
    }

    fn run_launchctl(args: &[&str]) {
        let _ = Command::new("launchctl").args(args).output();
    }

    fn uid() -> Option<String> {
        let out = Command::new("id").arg("-u").output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }

    pub fn build_entry() -> Result<AutoStartEntry, String> {
        let exe = target_executable()?;
        Ok(AutoStartEntry {
            path: entry_path().to_string_lossy().to_string(),
            content: launch_agent_content(&exe),
        })
    }

    pub fn is_enabled() -> bool {
        entry_path().is_file()
    }

    pub fn enable() -> Result<(), String> {
        let entry = build_entry()?;
        let path = PathBuf::from(&entry.path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建 LaunchAgents 目录失败：{e}"))?;
        }
        fs::write(&path, entry.content).map_err(|e| format!("写入开机自启配置失败：{e}"))?;
        if override_dir().is_none() {
            if let Some(uid) = uid() {
                let target = format!("gui/{uid}");
                let path_str = path.to_string_lossy().to_string();
                // Refresh an existing registration so the executable path stays current.
                run_launchctl(&["bootout", &format!("{target}/{LABEL}")]);
                run_launchctl(&["bootstrap", &target, &path_str]);
            }
        }
        Ok(())
    }

    pub fn disable() -> Result<(), String> {
        let path = entry_path();
        if override_dir().is_none() {
            if let Some(uid) = uid() {
                run_launchctl(&["bootout", &format!("gui/{uid}/{LABEL}")]);
            }
        }
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("移除开机自启配置失败：{e}"))?;
        }
        Ok(())
    }

    pub fn display_path() -> String {
        entry_path().to_string_lossy().to_string()
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use crate::gateway::config::xdg_config_dir;
    use std::fs;

    pub fn entry_path() -> PathBuf {
        if let Some(dir) = override_dir() {
            return dir.join(format!("{APP_NAME}.desktop"));
        }
        xdg_config_dir()
            .join("autostart")
            .join(format!("{APP_NAME}.desktop"))
    }

    pub fn build_entry() -> Result<AutoStartEntry, String> {
        let exe = target_executable()?;
        Ok(AutoStartEntry {
            path: entry_path().to_string_lossy().to_string(),
            content: linux_autostart_content(&exe),
        })
    }

    pub fn is_enabled() -> bool {
        entry_path().is_file()
    }

    pub fn enable() -> Result<(), String> {
        let entry = build_entry()?;
        let path = PathBuf::from(&entry.path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建 autostart 目录失败：{e}"))?;
        }
        fs::write(&path, entry.content).map_err(|e| format!("写入开机自启配置失败：{e}"))?;
        Ok(())
    }

    pub fn disable() -> Result<(), String> {
        let path = entry_path();
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("移除开机自启配置失败：{e}"))?;
        }
        Ok(())
    }

    pub fn display_path() -> String {
        entry_path().to_string_lossy().to_string()
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
    };

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_run_key(access: u32) -> Result<HKEY, String> {
        let subkey = wide(RUN_KEY);
        let mut key: HKEY = std::ptr::null_mut();
        let code = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, access, &mut key) };
        if code != 0 {
            return Err(format!("打开 Windows 启动项失败（错误 {code}）"));
        }
        Ok(key)
    }

    pub fn build_entry() -> Result<AutoStartEntry, String> {
        let exe = target_executable()?;
        Ok(AutoStartEntry {
            path: format!("HKCU\\{RUN_KEY}\\{APP_NAME}"),
            content: format!("\"{}\" --silent", exe.to_string_lossy()),
        })
    }

    pub fn is_enabled() -> bool {
        let Ok(key) = open_run_key(KEY_QUERY_VALUE) else {
            return false;
        };
        let name = wide(APP_NAME);
        let mut size: u32 = 0;
        let code = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        };
        unsafe { RegCloseKey(key) };
        code == 0 && size > 0
    }

    pub fn enable() -> Result<(), String> {
        let entry = build_entry()?;
        let key = open_run_key(KEY_SET_VALUE)?;
        let name = wide(APP_NAME);
        let data = wide(&entry.content);
        let bytes = data.len() * std::mem::size_of::<u16>();
        let code = unsafe {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr() as *const u8,
                bytes as u32,
            )
        };
        unsafe { RegCloseKey(key) };
        if code != 0 {
            return Err(format!("写入 Windows 启动项失败（错误 {code}）"));
        }
        Ok(())
    }

    pub fn disable() -> Result<(), String> {
        let key = open_run_key(KEY_SET_VALUE)?;
        let name = wide(APP_NAME);
        let code = unsafe { RegDeleteValueW(key, name.as_ptr()) };
        unsafe { RegCloseKey(key) };
        if code != 0 && code != ERROR_FILE_NOT_FOUND {
            return Err(format!("移除 Windows 启动项失败（错误 {code}）"));
        }
        Ok(())
    }

    pub fn display_path() -> String {
        format!("HKCU\\{RUN_KEY}\\{APP_NAME}")
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod platform {
    use super::*;

    pub fn build_entry() -> Result<AutoStartEntry, String> {
        Err("当前平台暂不支持开机自启".to_string())
    }
    pub fn is_enabled() -> bool {
        false
    }
    pub fn enable() -> Result<(), String> {
        Err("当前平台暂不支持开机自启".to_string())
    }
    pub fn disable() -> Result<(), String> {
        Err("当前平台暂不支持开机自启".to_string())
    }
    pub fn display_path() -> String {
        String::new()
    }
}

pub fn status() -> AutoStartStatus {
    let supported = cfg!(any(target_os = "macos", target_os = "linux", windows));
    AutoStartStatus {
        supported,
        enabled: supported && platform::is_enabled(),
        path: platform::display_path(),
        detail: None,
    }
}

pub fn set_enabled(enabled: bool) -> Result<AutoStartStatus, String> {
    if !cfg!(any(target_os = "macos", target_os = "linux", windows)) {
        return Err("当前平台暂不支持开机自启".to_string());
    }
    if enabled {
        platform::enable()?;
    } else {
        platform::disable()?;
    }
    Ok(status())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_agent_plist_contains_escaped_executable() {
        let exe = Path::new("/Applications/My & App/antigravity-byok.app/Contents/MacOS/antigravity-byok");
        let content = launch_agent_content(exe);
        assert!(content.contains("<string>/Applications/My &amp; App/"));
        assert!(content.contains("<key>RunAtLoad</key>"));
        assert!(content.contains(LABEL));
    }

    #[test]
    fn linux_desktop_entry_quotes_executable() {
        let exe = Path::new("/home/user/My Apps/antigravity-byok");
        let content = linux_autostart_content(exe);
        assert!(content.contains("Exec=\"/home/user/My Apps/antigravity-byok\""));
        assert!(content.contains("X-GNOME-Autostart-enabled=true"));
    }
}
