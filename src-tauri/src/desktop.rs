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
