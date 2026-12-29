use std::path::{Path, PathBuf};

pub const HOST: &str = "127.0.0.1";

pub fn default_port() -> u16 {
    std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8321)
}

pub fn data_dir() -> PathBuf {
    std::env::var("BYOK_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join(".antigravity-byok"))
}

pub fn db_path() -> PathBuf {
    data_dir().join("byok.db")
}

pub fn key_path() -> PathBuf {
    data_dir().join("byok.key")
}

pub fn cert_dir() -> PathBuf {
    data_dir().join("cert")
}

pub fn home_dir() -> PathBuf {
    if let Ok(h) = std::env::var("HOME") {
        return PathBuf::from(h);
    }
    if let Ok(h) = std::env::var("USERPROFILE") {
        return PathBuf::from(h);
    }
    PathBuf::from(".")
}

pub fn local_url(port: u16) -> String {
    format!("http://{}:{}", HOST, port)
}

pub fn frontend_dir() -> PathBuf {
    // When running from src-tauri/target/... or via cargo run, resolve the repo frontend dir.
    let candidates = [
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("src"),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("src")))
            .unwrap_or_default(),
    ];
    candidates
        .iter()
        .find(|p| p.join("index.html").exists())
        .cloned()
        .unwrap_or_else(|| candidates[0].clone())
}

pub fn is_windows() -> bool {
    cfg!(windows)
}

pub fn is_macos() -> bool {
    cfg!(target_os = "macos")
}

pub fn app_data_dir() -> PathBuf {
    std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join("AppData").join("Roaming"))
}

pub fn xdg_config_dir() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join(".config"))
}

pub fn ide_candidates() -> Vec<PathBuf> {
    if is_macos() {
        vec![
            home_dir().join("Library/Application Support/Antigravity IDE/User"),
            home_dir().join("Library/Application Support/Antigravity/User"),
            xdg_config_dir().join("Antigravity/User"),
        ]
    } else if is_windows() {
        vec![
            app_data_dir().join("Antigravity IDE/User"),
            app_data_dir().join("Antigravity/User"),
        ]
    } else {
        vec![
            xdg_config_dir().join("Antigravity/User"),
            xdg_config_dir().join("Antigravity IDE/User"),
        ]
    }
}

pub fn find_ide_user_dir() -> PathBuf {
    ide_candidates()
        .into_iter()
        .find(|dir| dir.join("settings.json").exists())
        .unwrap_or_else(|| ide_candidates()[0].clone())
}

pub fn ide_settings_path() -> PathBuf {
    find_ide_user_dir().join("settings.json")
}

pub fn ide_state_db_path() -> PathBuf {
    find_ide_user_dir().join("globalStorage").join("state.vscdb")
}

pub fn env_config_path() -> PathBuf {
    xdg_config_dir()
        .join("environment.d")
        .join("antigravity-byok.conf")
}
