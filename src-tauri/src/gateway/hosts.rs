use crate::gateway::config::{
    data_dir, env_config_path, home_dir, is_macos, is_windows, local_url,
};
use crate::gateway::ide::{apply_integration, integration_status, is_ide_running, restore_integration};
use crate::gateway::keychain::{
    apply_keychain_token, has_fake_keychain_token, read_keychain_token, restore_keychain_token,
};
use crate::gateway::mitm::ensure_certs;
use crate::gateway::platform::{self, DesktopKind};
use crate::gateway::store::{get_integration, has_integration, remove_integration, set_integration};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;

const ENV_KEY: &str = "CLOUD_CODE_URL";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn skip_process_check() -> bool {
    std::env::var("BYOK_SKIP_PROCESS_CHECK").as_deref() == Ok("1")
}

/// Create a child process command that never opens a console window on Windows.
fn quiet_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[cfg(windows)]
    {
        let mut cmd = Command::new(program);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(windows))]
    {
        Command::new(program)
    }
}

fn configure_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

async fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = quiet_command(cmd).args(args).output().await.ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub async fn read_cloud_code_env() -> Option<String> {
    if std::env::var("BYOK_TEST_KEYCHAIN").as_deref() == Ok("1") {
        return get_integration("testCloudCodeEnv").ok().flatten();
    }
    if is_macos() {
        return run("launchctl", &["getenv", ENV_KEY])
            .await
            .filter(|s| !s.is_empty());
    }
    if is_windows() {
        return platform::user_env(ENV_KEY);
    }
    let path = env_config_path();
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix(&format!("{}=", ENV_KEY)))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub async fn write_cloud_code_env(value: Option<&str>) -> Result<(), String> {
    if !has_integration("originalCloudCodeEnv")? {
        set_integration("originalCloudCodeEnv", read_cloud_code_env().await.as_deref())?;
    }
    if std::env::var("BYOK_TEST_KEYCHAIN").as_deref() == Ok("1") {
        set_integration("testCloudCodeEnv", value)?;
        return Ok(());
    }
    if is_macos() {
        if let Some(v) = value {
            let _ = run("launchctl", &["setenv", ENV_KEY, v]).await;
        } else {
            let _ = run("launchctl", &["unsetenv", ENV_KEY]).await;
        }
        Ok(())
    } else if is_windows() {
        platform::set_user_env(ENV_KEY, value)
    } else {
        let path = env_config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let prefix = format!("{}=", ENV_KEY);
        let mut lines: Vec<String> = text
            .lines()
            .filter(|l| !l.starts_with(&prefix))
            .map(|s| s.to_string())
            .collect();
        if let Some(v) = value {
            lines.push(format!("{}={}", ENV_KEY, v));
        }
        std::fs::write(&path, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
        Ok(())
    }
}

pub async fn is_app_running() -> bool {
    if skip_process_check() {
        return false;
    }
    if is_windows() {
        return platform::process_running("Antigravity.exe");
    }
    if is_macos() {
        return run("pgrep", &["-f", "Antigravity.app/Contents/MacOS/Antigravity"])
            .await
            .is_some_and(|s| !s.is_empty());
    }
    run("pgrep", &["-f", "antigravity --standalone"])
        .await
        .is_some_and(|s| !s.is_empty())
}

fn desktop_label(host: &str) -> &'static str {
    match host {
        "ide" => "Antigravity IDE",
        "app" => "Antigravity App",
        _ => "Antigravity",
    }
}

async fn is_host_running(host: &str) -> bool {
    match host {
        "ide" => is_ide_running().await,
        "app" => is_app_running().await,
        _ => false,
    }
}

fn process_target(host: &str) -> (&'static str, &'static str) {
    let (mac, linux, windows) = match host {
        "ide" => (
            "Antigravity IDE.app/Contents/MacOS/Electron",
            "antigravity-ide",
            "Antigravity IDE.exe",
        ),
        _ => (
            "Antigravity.app/Contents/MacOS/Antigravity",
            "antigravity --standalone",
            "Antigravity.exe",
        ),
    };
    (if is_macos() { mac } else { linux }, windows)
}

async fn terminate_desktop(host: &str) -> Result<bool, String> {
    if !is_host_running(host).await {
        return Ok(false);
    }
    let (unix_pattern, windows_image) = process_target(host);
    platform::request_terminate(unix_pattern, windows_image, false).await;
    for _ in 0..15 {
        if !is_host_running(host).await {
            return Ok(true);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    platform::request_terminate(unix_pattern, windows_image, true).await;
    for _ in 0..15 {
        if !is_host_running(host).await {
            return Ok(true);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    if is_host_running(host).await {
        Err(format!(
            "终止 {} 失败，请手动退出应用。",
            desktop_label(host)
        ))
    } else {
        Ok(true)
    }
}

fn cli_launcher_path() -> PathBuf {
    data_dir().join("bin").join(if is_windows() {
        "antigravity-byok-cli.cmd"
    } else {
        "antigravity-byok-cli"
    })
}

fn cli_agent_candidates() -> Vec<PathBuf> {
    let base = home_dir()
        .join(".gemini")
        .join("antigravity")
        .join("bin")
        .join("agentapi");
    if is_windows() {
        vec![
            base.with_extension("exe"),
            base.with_extension("cmd"),
            base.with_extension("bat"),
        ]
    } else {
        vec![base.clone(), base.with_extension("exe")]
    }
}

fn detect_cli() -> Option<PathBuf> {
    cli_agent_candidates()
        .into_iter()
        .find(|path| path.is_file())
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn install_fields(install: &Option<PathBuf>) -> (bool, Option<String>) {
    (
        install.is_some(),
        install.as_ref().map(|p| path_text(p)),
    )
}

pub async fn host_status(port: u16) -> Result<Value, String> {
    let ide = integration_status(port).await?;
    let env_url = read_cloud_code_env().await;
    let target = local_url(port);
    let fake_token = has_fake_keychain_token(read_keychain_token().await.as_deref());
    let gateway_linked = env_url.as_deref() == Some(target.as_str());
    let shared = json!({
        "cloudCodeUrl": env_url,
        "gatewayLinked": gateway_linked,
        "fakeTokenInjected": fake_token,
        "ready": gateway_linked && fake_token,
    });

    let ide_install = platform::find_desktop(DesktopKind::Ide);
    let app_install = platform::find_desktop(DesktopKind::App);
    let cli_install = detect_cli();
    let (ide_installed, ide_path) = install_fields(&ide_install);
    let (app_installed, app_path) = install_fields(&app_install);
    let (cli_installed, cli_path_agent) = install_fields(&cli_install);

    let mut app = shared.clone();
    app["running"] = json!(is_app_running().await);
    let mut cli = shared;
    cli["running"] = json!(false);
    cli["cliPath"] = json!(cli_launcher_path());
    Ok(json!({
        "ide": {
            "label": "Antigravity IDE",
            "installed": ide_installed,
            "installPath": ide_path,
            "ideRunning": ide["ideRunning"],
            "settingsPath": ide["settingsPath"],
            "stateDbPath": ide["stateDbPath"],
            "cloudCodeUrl": ide["cloudCodeUrl"],
            "gatewayUrl": ide["gatewayUrl"],
            "gatewayLinked": ide["gatewayLinked"],
            "fakeTokenInjected": ide["fakeTokenInjected"],
            "ready": ide["ready"],
        },
        "app": {
            "label": "Antigravity App",
            "installed": app_installed,
            "installPath": app_path,
            "running": app["running"],
            "cloudCodeUrl": app["cloudCodeUrl"],
            "gatewayLinked": app["gatewayLinked"],
            "fakeTokenInjected": app["fakeTokenInjected"],
            "ready": app["ready"],
        },
        "cli": {
            "label": "Antigravity CLI",
            "installed": cli_installed,
            "installPath": cli_path_agent,
            "running": false,
            "cliPath": cli["cliPath"],
            "cloudCodeUrl": cli["cloudCodeUrl"],
            "gatewayLinked": cli["gatewayLinked"],
            "fakeTokenInjected": cli["fakeTokenInjected"],
            "ready": cli["ready"],
        },
    }))
}

fn ensure_installed(host: &str) -> Result<(), String> {
    match host {
        "ide" if platform::find_desktop(DesktopKind::Ide).is_none() => Err(
            "未检测到已安装的 Antigravity IDE。请先安装官方客户端后再接入。".to_string(),
        ),
        "app" if platform::find_desktop(DesktopKind::App).is_none() => Err(
            "未检测到已安装的 Antigravity App。请先安装官方客户端后再接入。".to_string(),
        ),
        "cli" if detect_cli().is_none() => Err(
            "未检测到 Antigravity CLI（agentapi）。请先安装 CLI 后再接入。".to_string(),
        ),
        _ => Ok(()),
    }
}

pub async fn apply_host(host: &str, port: u16) -> Result<Value, String> {
    match host {
        "ide" => {
            ensure_installed("ide")?;
            Ok(json!({"ide": apply_integration(port).await?}))
        }
        "app" | "cli" => {
            ensure_installed(host)?;
            if is_app_running().await {
                return Err("请先完全退出 Antigravity App / CLI 进程，再写入本地接入配置。".to_string());
            }
            write_cloud_code_env(Some(&local_url(port))).await?;
            apply_keychain_token().await?;
            host_status(port).await
        }
        _ => Err(format!("未知主机：{}", host)),
    }
}

pub async fn restore_host(host: &str, port: u16) -> Result<Value, String> {
    match host {
        "ide" => Ok(json!({"ide": restore_integration(port).await?})),
        "app" | "cli" => {
            if is_app_running().await {
                return Err("请先完全退出 Antigravity App / CLI 进程，再还原官方配置。".to_string());
            }
            if has_integration("originalCloudCodeEnv")? {
                let original = get_integration("originalCloudCodeEnv")?;
                write_cloud_code_env(original.as_deref()).await?;
                // 还原完成后丢弃旧备份，下次接入时重新快照当时的官方配置。
                remove_integration("originalCloudCodeEnv")?;
            }
            restore_keychain_token().await?;
            host_status(port).await
        }
        _ => Err(format!("未知主机：{}", host)),
    }
}

pub fn launch_env(port: u16) -> Result<Vec<(String, String)>, String> {
    let (ca_cert, _, _) = ensure_certs()?;
    let target = local_url(port);
    let overridden = [
        ENV_KEY,
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "NODE_EXTRA_CA_CERTS",
        "SSL_CERT_FILE",
        "GODEBUG",
    ];
    let mut env: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| !overridden.iter().any(|name| k.eq_ignore_ascii_case(name)))
        .collect();
    env.push((ENV_KEY.to_string(), target.clone()));
    env.push(("HTTPS_PROXY".to_string(), target.clone()));
    env.push(("HTTP_PROXY".to_string(), target));
    env.push((
        "NODE_EXTRA_CA_CERTS".to_string(),
        ca_cert.to_string_lossy().to_string(),
    ));
    env.push((
        "SSL_CERT_FILE".to_string(),
        ca_cert.to_string_lossy().to_string(),
    ));
    env.push(("GODEBUG".to_string(), "x509usefallbackroots=1".to_string()));
    Ok(env)
}

async fn spawn_detached(mut cmd: Command, env: &[(String, String)], label: &str) -> Result<(), String> {
    for (k, v) in env {
        cmd.env(k, v);
    }
    configure_no_window(&mut cmd);
    cmd.kill_on_drop(false)
        .spawn()
        .map_err(|e| format!("启动 {} 失败：{}", label, e))?;
    Ok(())
}

async fn launch_installed(install: &Path, env: &[(String, String)], label: &str) -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    let executable = {
        // `.app` bundle: launch the bundle executable directly so the proxy/CA
        // environment is inherited deterministically.
        if install.is_dir() {
            platform::mac_bundle_executable(install).ok_or_else(|| {
                format!("在 {} 中找不到可执行文件", install.display())
            })?
        } else {
            install.to_path_buf()
        }
    };
    #[cfg(not(target_os = "macos"))]
    let executable = install.to_path_buf();

    let cmd = quiet_command(&executable);
    spawn_detached(cmd, env, label).await?;
    Ok(executable)
}

fn launch_not_ready_error(host: &str) -> String {
    let label = desktop_label(host);
    format!(
        "请先点击「一键接入」写入本地网关地址与接入凭据，再启动 {}。",
        label
    )
}

pub async fn terminate_host(host: &str) -> Result<Value, String> {
    match host {
        "app" | "ide" => {
            let terminated = terminate_desktop(host).await?;
            Ok(json!({
                "terminated": terminated,
                "label": desktop_label(host),
            }))
        }
        "cli" => Err("Antigravity CLI 使用测试脚本运行，无需终止或重启。".to_string()),
        _ => Err(format!("未知主机：{}", host)),
    }
}

pub async fn restart_host(host: &str, port: u16) -> Result<Value, String> {
    if !matches!(host, "app" | "ide") {
        return Err(match host {
            "cli" => "Antigravity CLI 使用测试脚本运行，无需终止或重启。".to_string(),
            _ => format!("未知主机：{}", host),
        });
    }
    ensure_installed(host)?;
    let status = host_status(port).await?;
    if !status[host]["ready"].as_bool().unwrap_or(false) {
        return Err(launch_not_ready_error(host));
    }
    terminate_desktop(host).await?;
    launch_host(host, port).await
}

pub async fn launch_host(host: &str, port: u16) -> Result<Value, String> {
    ensure_installed(host)?;
    let env = launch_env(port)?;
    match host {
        "cli" => {
            let status = host_status(port).await?;
            if !status["cli"]["ready"].as_bool().unwrap_or(false) {
                return Err(
                    "请先点击「一键接入」写入本地网关地址与接入凭据，再生成 CLI 启动脚本。"
                        .to_string(),
                );
            }
            let cli_path = write_cli_launcher(port)?;
            Ok(json!({
                "launched": false,
                "cliPath": cli_path,
                "caCert": ca_cert_path(),
            }))
        }
        "app" => {
            let status = host_status(port).await?;
            if !status["app"]["ready"].as_bool().unwrap_or(false) {
                return Err(launch_not_ready_error("app"));
            }
            let install = platform::find_desktop(DesktopKind::App)
                .ok_or_else(|| "未检测到已安装的 Antigravity App。".to_string())?;
            let launched_path = launch_installed(&install, &env, "Antigravity App").await?;
            Ok(json!({
                "launched": true,
                "caCert": ca_cert_path(),
                "proxy": local_url(port),
                "path": path_text(&launched_path),
            }))
        }
        "ide" => {
            let status = host_status(port).await?;
            if !status["ide"]["ready"].as_bool().unwrap_or(false) {
                return Err(launch_not_ready_error("ide"));
            }
            let install = platform::find_desktop(DesktopKind::Ide)
                .ok_or_else(|| "未检测到已安装的 Antigravity IDE。".to_string())?;
            let launched_path = launch_installed(&install, &env, "Antigravity IDE").await?;
            Ok(json!({
                "launched": true,
                "caCert": ca_cert_path(),
                "proxy": local_url(port),
                "path": path_text(&launched_path),
            }))
        }
        _ => Err(format!("未知主机：{}", host)),
    }
}

fn ca_cert_path() -> String {
    let (ca, _, _) = crate::gateway::mitm::cert_paths();
    ca.to_string_lossy().to_string()
}

fn write_cli_launcher(port: u16) -> Result<String, String> {
    let agent = detect_cli().ok_or_else(|| {
        "未检测到 Antigravity CLI（agentapi）。请先安装 CLI 后再生成启动脚本。".to_string()
    })?;
    let target = cli_launcher_path();
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let ca = ca_cert_path();
    let url = local_url(port);
    if is_windows() {
        let content = [
            "@echo off",
            &format!("set {}={}", ENV_KEY, url),
            &format!("set HTTPS_PROXY={}", url),
            &format!("set HTTP_PROXY={}", url),
            &format!("set SSL_CERT_FILE={}", ca),
            &format!("set NODE_EXTRA_CA_CERTS={}", ca),
            "set GODEBUG=x509usefallbackroots=1",
            &format!("\"{}\" %*", agent.display()),
        ]
        .join("\r\n")
            + "\r\n";
        std::fs::write(&target, content).map_err(|e| e.to_string())?;
    } else {
        let content = [
            "#!/bin/sh",
            &format!("# Antigravity CLI launcher (login-free BYOK gateway at {})", url),
            &format!("export {}=\"{}\"", ENV_KEY, url),
            &format!("export HTTPS_PROXY=\"{}\"", url),
            &format!("export HTTP_PROXY=\"{}\"", url),
            &format!("export NODE_EXTRA_CA_CERTS=\"{}\"", ca),
            &format!("export SSL_CERT_FILE=\"{}\"", ca),
            "export GODEBUG=\"x509usefallbackroots=1\"",
            "unset NO_PROXY no_proxy",
            "if [ -z \"$ANTIGRAVITY_LS_ADDRESS\" ]; then",
            "  DISCOVERY=$(ls -t \"$HOME\"/.gemini/antigravity/daemon/hub_*.json 2>/dev/null | head -1)",
            "  if [ -n \"$DISCOVERY\" ]; then",
            "    PORT=$(sed -n 's/.*\"httpPort\": *\\([0-9]*\\).*/\\1/p' \"$DISCOVERY\")",
            "    CSRF=$(sed -n 's/.*\"csrfToken\": *\"\\([^\"]*\\)\".*/\\1/p' \"$DISCOVERY\")",
            "    export ANTIGRAVITY_LS_ADDRESS=\"127.0.0.1:$PORT\"",
            "    export ANTIGRAVITY_CSRF_TOKEN=\"$CSRF\"",
            "  fi",
            "fi",
            &format!("exec \"{}\" \"$@\"", agent.display()),
        ]
        .join("\n")
            + "\n";
        std::fs::write(&target, content).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(target.to_string_lossy().to_string())
}
