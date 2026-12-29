pub mod desktop;
pub mod gateway;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::async_runtime::block_on(async {
        let (port, _gateway) = gateway::start_gateway(None)
            .await
            .expect("启动 antigravity-byok 网关失败");
        let url = format!("http://127.0.0.1:{}/", port);
        println!("antigravity-byok 已启动：{}", url);
        let silent = desktop::silent_start_requested();

        let app = tauri::Builder::default()
            .invoke_handler(tauri::generate_handler![
                desktop::desktop_close_action,
                desktop::desktop_save_export,
                desktop::desktop_set_theme
            ])
            .setup(move |app| {
                let tray_ready = match desktop::create_tray(app.handle()) {
                    Ok(()) => true,
                    Err(err) => {
                        eprintln!("[tray] 创建系统托盘失败：{err}");
                        false
                    }
                };
                if let Some(window) = app.get_webview_window("main") {
                    desktop::apply_initial_window_theme(&window);
                    window.navigate(url.parse()?)?;
                    if silent && tray_ready {
                        let _ = window.hide();
                    } else {
                        window.show()?;
                    }
                }
                Ok(())
            })
            .on_window_event(desktop::on_window_event)
            .build(tauri::generate_context!())
            .expect("运行 antigravity-byok 失败");

        app.run(|_app_handle, event| {
            // 托盘常驻期间即使窗口被销毁也不退出；显式“退出”会带 code 放行。
            #[cfg(target_os = "windows")]
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
                if !desktop::is_exiting() {
                    api.prevent_exit();
                }
            }
            #[cfg(not(target_os = "windows"))]
            let _ = event;
        });
    });
}
