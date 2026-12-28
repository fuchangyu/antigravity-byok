//! Small platform layer: Windows user environment / process / install lookup
//! (all through Win32 APIs so the gateway never flashes console windows), and
//! desktop install lookup on macOS/Linux.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopKind {
    App,
    Ide,
}

/// Read a persisted user environment variable (HKCU\Environment) on Windows.
#[cfg(windows)]
pub fn user_env(name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};

    let sub = wide("Environment");
    let val = wide(name);
    let mut size = 0u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if status != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize / 2) + 1];
    let mut bytes = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let text = String::from_utf16_lossy(&buf[..len]).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(not(windows))]
pub fn user_env(_name: &str) -> Option<String> {
    None
}

/// Persist (or remove) a user environment variable on Windows and notify
/// Explorer/top-level windows so newly launched processes inherit it.
#[cfg(windows)]
pub fn set_user_env(name: &str, value: Option<&str>) -> Result<(), String> {
    use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };

    let sub = wide("Environment");
    let val = wide(name);
    let status = match value {
        Some(v) => {
            let data = wide(v);
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    sub.as_ptr(),
                    val.as_ptr(),
                    REG_SZ,
                    data.as_ptr() as *const _,
                    (data.len() * 2) as u32,
                )
            }
        }
        None => unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, sub.as_ptr(), val.as_ptr()) },
    };
    if status != 0 && !(value.is_none() && status == ERROR_FILE_NOT_FOUND) {
        return Err(format!("写入用户环境变量 {} 失败（错误 {}）", name, status));
    }
    let label = wide("Environment");
    let mut result: usize = 0;
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            label.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            2000,
            &mut result,
        );
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_user_env(_name: &str, _value: Option<&str>) -> Result<(), String> {
    Err("当前平台不支持写入用户环境变量".to_string())
}

/// Check whether a process with the exact executable name is running.
#[cfg(windows)]
pub fn process_running(exe_name: &str) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return false;
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let target = exe_name.to_lowercase();
    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) };
    let mut found = false;
    while ok != 0 {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
        if name.to_lowercase() == target {
            found = true;
            break;
        }
        ok = unsafe { Process32NextW(snapshot, &mut entry) };
    }
    unsafe {
        CloseHandle(snapshot);
    }
    found
}

#[cfg(not(windows))]
pub fn process_running(_exe_name: &str) -> bool {
    false
}

/// Ask the OS to terminate running processes matching the target.
/// Unix uses a `pkill -f` pattern; Windows uses `taskkill /IM` on the image name.
pub async fn request_terminate(unix_pattern: &str, windows_image: &str, force: bool) -> bool {
    #[cfg(windows)]
    {
        let _ = unix_pattern;
        let mut cmd = tokio::process::Command::new("taskkill");
        cmd.creation_flags(0x0800_0000);
        if force {
            cmd.arg("/F");
        }
        cmd.args(["/IM", windows_image, "/T"]);
        cmd.status().await.map(|s| s.success()).unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        let _ = windows_image;
        let mut cmd = tokio::process::Command::new("pkill");
        if force {
            cmd.arg("-9");
        }
        cmd.args(["-f", unix_pattern]);
        cmd.status().await.map(|s| s.success()).unwrap_or(false)
    }
}

/// Locate an installed Antigravity desktop executable (or .app bundle on macOS).
pub fn find_desktop(kind: DesktopKind) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        find_desktop_windows(kind)
    }
    #[cfg(target_os = "macos")]
    {
        let bundle = match kind {
            DesktopKind::App => "Antigravity.app",
            DesktopKind::Ide => "Antigravity IDE.app",
        };
        let mut dirs = vec![PathBuf::from("/Applications")];
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(PathBuf::from(home).join("Applications"));
        }
        dirs.into_iter()
            .map(|dir| dir.join(bundle))
            .find(|path| path.is_dir())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let name = match kind {
            DesktopKind::App => "antigravity",
            DesktopKind::Ide => "antigravity-ide",
        };
        find_in_path(name)
    }
}

pub fn mac_bundle_executable(bundle: &std::path::Path) -> Option<PathBuf> {
    let macos = bundle.join("Contents").join("MacOS");
    ["Antigravity", "Antigravity IDE", "Electron"]
        .iter()
        .map(|name| macos.join(name))
        .find(|path| path.is_file())
}

/// Find a command on PATH without spawning a shell.
#[cfg(unix)]
pub fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(windows)]
fn desktop_candidates(kind: DesktopKind) -> Vec<PathBuf> {
    let local = env_path("LOCALAPPDATA").unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
            .join("AppData")
            .join("Local")
    });
    let program_files = env_path("ProgramFiles");
    let program_files_x86 = env_path("ProgramFiles(x86)");
    let mut out = Vec::new();
    match kind {
        DesktopKind::App => {
            for base in [local.join("Programs"), local.clone()] {
                out.push(base.join("antigravity").join("Antigravity.exe"));
                out.push(base.join("Antigravity").join("Antigravity.exe"));
            }
            for pf in [program_files.clone(), program_files_x86.clone()].into_iter().flatten() {
                out.push(pf.join("Antigravity").join("Antigravity.exe"));
            }
        }
        DesktopKind::Ide => {
            for dir in ["Antigravity IDE", "antigravity-ide", "Antigravity-IDE"] {
                for base in [local.join("Programs"), local.clone()] {
                    out.push(base.join(dir).join("Antigravity IDE.exe"));
                    out.push(base.join(dir).join("Antigravity.exe"));
                    out.push(base.join(dir).join("Antigravity-IDE.exe"));
                }
                for pf in [program_files.clone(), program_files_x86.clone()].into_iter().flatten() {
                    out.push(pf.join(dir).join("Antigravity IDE.exe"));
                    out.push(pf.join(dir).join("Antigravity.exe"));
                }
            }
            for base in [local.join("Programs"), local.clone()] {
                out.push(base.join("Antigravity").join("Antigravity IDE.exe"));
            }
        }
    }
    out
}

#[cfg(windows)]
fn find_desktop_windows(kind: DesktopKind) -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    for path in desktop_candidates(kind) {
        if path.is_file() {
            return Some(path);
        }
    }
    if let Some(found) = scan_uninstall(kind) {
        return Some(found);
    }
    // App Paths (default value = executable path)
    let app_paths = match kind {
        DesktopKind::App => "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Antigravity.exe",
        DesktopKind::Ide => {
            "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Antigravity IDE.exe"
        }
    };
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some(raw) = reg_get_string(root, Some(app_paths), "") {
            let candidate = PathBuf::from(raw.trim().trim_matches('"'));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(windows)]
fn scan_uninstall(kind: DesktopKind) -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ,
    };

    let bases: [(HKEY, &str); 4] = [
        (
            HKEY_CURRENT_USER,
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ];
    for (root, base) in bases {
        let base_w = wide(base);
        let mut key: HKEY = std::ptr::null_mut();
        let status = unsafe { RegOpenKeyExW(root, base_w.as_ptr(), 0, KEY_READ, &mut key) };
        if status != 0 {
            continue;
        }
        let mut index = 0u32;
        let mut found = None;
        loop {
            let mut name_buf = [0u16; 512];
            let mut name_len = name_buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    key,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if status != 0 {
                break;
            }
            index += 1;
            let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let child = format!("{}\\{}", base, sub_name);
            let Some(display_name) = reg_get_string(root, Some(&child), "DisplayName") else {
                continue;
            };
            let lower = display_name.to_lowercase();
            if !lower.contains("antigravity") {
                continue;
            }
            if lower.contains("ide") != (kind == DesktopKind::Ide) {
                continue;
            }
            if let Some(icon) = reg_get_string(root, Some(&child), "DisplayIcon") {
                if let Some(path) = parse_icon_path(&icon) {
                    if path.is_file() {
                        found = Some(path);
                        break;
                    }
                }
            }
            if let Some(loc) = reg_get_string(root, Some(&child), "InstallLocation") {
                let loc = loc.trim().trim_matches('"');
                if !loc.is_empty() {
                    if let Some(path) = exe_in_dir(&PathBuf::from(loc), kind) {
                        found = Some(path);
                        break;
                    }
                }
            }
        }
        unsafe {
            RegCloseKey(key);
        }
        if found.is_some() {
            return found;
        }
    }
    None
}

#[cfg(windows)]
fn exe_in_dir(dir: &std::path::Path, kind: DesktopKind) -> Option<PathBuf> {
    let names: &[&str] = match kind {
        DesktopKind::App => &["Antigravity.exe"],
        DesktopKind::Ide => &["Antigravity IDE.exe", "Antigravity.exe"],
    };
    names
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
}

#[cfg(windows)]
fn parse_icon_path(icon: &str) -> Option<PathBuf> {
    let trimmed = icon.trim();
    let without_index = match trimmed.rsplit_once(',') {
        Some((head, tail))
            if !tail.trim().is_empty()
                && tail
                    .trim()
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '-') =>
        {
            head.trim()
        }
        _ => trimmed,
    };
    let path = without_index.trim().trim_matches('"');
    if path.to_lowercase().ends_with(".exe") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(windows)]
fn reg_get_string(
    root: windows_sys::Win32::System::Registry::HKEY,
    subkey: Option<&str>,
    value: &str,
) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};

    let sub_w = subkey.map(wide);
    let val_w = wide(value);
    let sub_ptr = sub_w.as_ref().map(|v| v.as_ptr()).unwrap_or(std::ptr::null());
    let mut size = 0u32;
    let status = unsafe {
        RegGetValueW(
            root,
            sub_ptr,
            val_w.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if status != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize / 2) + 1];
    let mut bytes = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            sub_ptr,
            val_w.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let text = String::from_utf16_lossy(&buf[..len]).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}
