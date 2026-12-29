//! 桌面端窗口生命周期：Windows 系统托盘、关闭按钮行为与静默启动。
//!
//! 托盘与关闭拦截只在 Windows 启用；macOS / Linux 仍保持原有的关闭即退出行为。

use crate::gateway::settings::{self, CloseAction};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Manager, WindowEvent};

static EXITING: AtomicBool = AtomicBool::new(false);

pub fn is_exiting() -> bool {
    EXITING.load(Ordering::SeqCst)
}

/// 是否以静默方式启动（不显示主窗口，直接驻留系统托盘）。
/// `--silent` 命令行参数可临时覆盖设置；仅 Windows 桌面版生效。
pub fn silent_start_requested() -> bool {
    if !cfg!(target_os = "windows") {
        return false;
    }
    if std::env::args().any(|arg| arg == "--silent") {
        return true;
    }
    settings::load_desktop_settings().silent_start
}

/// 创建 Windows 系统托盘图标与右键菜单（打开主界面 / 退出）。
/// 左键单击图标也会打开主界面；非 Windows 平台为空操作。
pub fn create_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
        use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

        let open = MenuItem::with_id(app, "tray-open", "打开主界面", true, None::<&str>)?;
        let separator = PredefinedMenuItem::separator(app)?;
        let quit = MenuItem::with_id(app, "tray-quit", "退出 antigravity-byok", true, None::<&str>)?;
        let menu = Menu::with_items(app, &[&open, &separator, &quit])?;

        TrayIconBuilder::with_id("main-tray")
            .icon(tauri::include_image!("icons/tray-32.png"))
            .tooltip("antigravity-byok")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id().as_ref() {
                "tray-open" => open_main_window(app),
                "tray-quit" => quit_app(app),
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    open_main_window(tray.app_handle());
                }
            })
            .build(app)?;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = app;
    Ok(())
}

pub fn open_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn quit_app(app: &tauri::AppHandle) {
    EXITING.store(true, Ordering::SeqCst);
    app.exit(0);
}

/// 拦截 Windows 下的窗口关闭请求，按用户设置决定：
/// - `Ask`：阻止关闭并通知前端弹出「最小化到系统托盘 / 直接关闭」选择框；
/// - `Tray`：隐藏窗口到系统托盘，网关继续运行；
/// - `Exit`：退出应用。
pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    #[cfg(target_os = "windows")]
    if let WindowEvent::CloseRequested { api, .. } = event {
        if is_exiting() {
            return;
        }
        api.prevent_close();
        match settings::load_desktop_settings().close_action {
            CloseAction::Tray => {
                let _ = window.hide();
            }
            CloseAction::Exit => {
                quit_app(window.app_handle());
            }
            CloseAction::Ask => {
                if let Some(webview) = window.app_handle().get_webview_window("main") {
                    use tauri::Emitter;
                    let _ = webview.emit("close-requested", ());
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (window, event);
}

#[cfg(target_os = "windows")]
fn apply_windows_theme(window: &tauri::WebviewWindow, dark: bool) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmFlush, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GetForegroundWindow, SetWindowPos, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WM_NCACTIVATE,
    };
    // 直接通过 DWM 同步原生标题栏，避免调用异步 set_theme 覆盖已设置的标题栏颜色。
    let bg = if dark {
        (0x13u8, 0x14u8, 0x17u8)
    } else {
        (0xF2u8, 0xF2u8, 0xF7u8)
    };
    let _ = window.set_background_color(Some(tauri::window::Color(bg.0, bg.1, bg.2, 255)));
    if let Ok(hwnd) = window.hwnd() {
        let raw = hwnd.0;
        // DWM caption/text/border colors use COLORREF (0x00BBGGRR).
        let immersive: i32 = if dark { 1 } else { 0 };
        let caption: u32 = if dark { 0x00171413 } else { 0x00F7F2F2 };
        let text: u32 = if dark { 0x00F2EEEC } else { 0x001E1C1C };
        let border: u32 = if dark { 0x002A2726 } else { 0x00E1DCDC };
        unsafe {
            let _ = DwmSetWindowAttribute(
                raw,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                &immersive as *const i32 as *const core::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                raw,
                DWMWA_CAPTION_COLOR as u32,
                &caption as *const u32 as *const core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                raw,
                DWMWA_TEXT_COLOR as u32,
                &text as *const u32 as *const core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                raw,
                DWMWA_BORDER_COLOR as u32,
                &border as *const u32 as *const core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
            // Force the non-client frame to repaint so an already visible
            // window updates its caption immediately after a theme switch.
            let active = GetForegroundWindow() == raw;
            let first = if active { 0usize } else { 1usize };
            let second = if active { 1usize } else { 0usize };
            DefWindowProcW(raw, WM_NCACTIVATE, first, 0);
            DefWindowProcW(raw, WM_NCACTIVATE, second, 0);
            SetWindowPos(
                raw,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let _ = DwmFlush();
        }
    }
}

/// 启动窗口显示前应用已保存的主题，减少 Windows 标题栏初次绘制时的闪烁。
pub fn apply_initial_window_theme(window: &tauri::WebviewWindow) {
    #[cfg(target_os = "windows")]
    {
        let settings = settings::load_desktop_settings();
        let dark = match settings.theme {
            settings::Theme::Dark => true,
            settings::Theme::Light => false,
            settings::Theme::System => matches!(window.theme(), Ok(tauri::Theme::Dark)),
        };
        apply_windows_theme(window, dark);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

/// 同步 Windows 原生标题栏颜色与当前界面主题，避免标题栏与内容背景色不一致。
#[tauri::command]
pub fn desktop_set_theme(app: tauri::AppHandle, theme: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let dark = theme == "dark";
        if let Some(window) = app.get_webview_window("main") {
            apply_windows_theme(&window, dark);
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, theme);
        Ok(())
    }
}

/// 将配置导出内容保存到用户「下载」目录（Tauri 桌面版没有浏览器下载条）。
#[tauri::command]
pub fn desktop_save_export(
    app: tauri::AppHandle,
    filename: String,
    content: String,
) -> Result<String, String> {
    let base = std::path::Path::new(&filename)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("antigravity-byok-config.json");
    let safe: String = base
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
        .collect();
    let safe = if safe.is_empty() {
        "antigravity-byok-config.json".to_string()
    } else {
        safe
    };
    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().document_dir())
        .map_err(|e| format!("无法定位下载目录：{e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建下载目录失败：{e}"))?;
    let mut target = dir.join(&safe);
    if target.exists() {
        let stem = std::path::Path::new(&safe)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("antigravity-byok-config");
        let ext = std::path::Path::new(&safe)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("json");
        for index in 1..1000 {
            let candidate = dir.join(format!("{stem}-{index}.{ext}"));
            if !candidate.exists() {
                target = candidate;
                break;
            }
        }
    }
    std::fs::write(&target, content).map_err(|e| format!("保存配置文件失败：{e}"))?;
    Ok(target.to_string_lossy().to_string())
}

/// 前端关闭选择框的回调：`action` 为 `tray` 或 `exit`；`remember` 为真时
/// 将本次选择保存为后续关闭按钮的默认行为。
#[tauri::command]
pub fn desktop_close_action(
    app: tauri::AppHandle,
    action: String,
    remember: Option<bool>,
) -> Result<(), String> {
    match action.as_str() {
        "tray" => {
            if remember == Some(true) {
                let mut current = settings::load_desktop_settings();
                current.close_action = CloseAction::Tray;
                settings::save_desktop_settings(&current)?;
            }
            if let Some(window) = app.get_webview_window("main") {
                if cfg!(target_os = "windows") {
                    window.hide().map_err(|e| e.to_string())?;
                } else {
                    window.minimize().map_err(|e| e.to_string())?;
                }
            }
            Ok(())
        }
        "exit" => {
            if remember == Some(true) {
                let mut current = settings::load_desktop_settings();
                current.close_action = CloseAction::Exit;
                settings::save_desktop_settings(&current)?;
            }
            quit_app(&app);
            Ok(())
        }
        _ => Err("未知的关闭操作".into()),
    }
}
