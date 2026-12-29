use crate::gateway::store::{get_setting, set_setting};
use serde::{Deserialize, Serialize};

const DESKTOP_KEY: &str = "desktop";

/// 点击窗口关闭按钮时的行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseAction {
    /// 每次关闭都弹出「最小化到系统托盘 / 直接关闭」选择框。
    #[default]
    Ask,
    /// 直接隐藏到系统托盘，网关继续运行。
    Tray,
    /// 直接退出应用，停止本地网关。
    Exit,
}

/// 控制台主题：跟随系统、浅色或深色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DesktopSettings {
    /// 启动后不显示主窗口，直接驻留系统托盘。
    pub silent_start: bool,
    pub close_action: CloseAction,
    /// 详细模式：记录每次调用的输入与输出数据，供调用详情查看。
    pub detail_mode: bool,
    /// 控制台主题，默认跟随系统。
    pub theme: Theme,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            silent_start: false,
            close_action: CloseAction::Ask,
            detail_mode: false,
            theme: Theme::System,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSettingsPatch {
    pub silent_start: Option<bool>,
    pub close_action: Option<CloseAction>,
    pub detail_mode: Option<bool>,
    pub theme: Option<Theme>,
}

/// 读取桌面端设置；数据库读取失败或内容损坏时回退到默认值，避免影响启动。
pub fn load_desktop_settings() -> DesktopSettings {
    get_setting(DESKTOP_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_desktop_settings(settings: &DesktopSettings) -> Result<(), String> {
    let raw = serde_json::to_string(settings).map_err(|e| e.to_string())?;
    set_setting(DESKTOP_KEY, &raw)
}

pub fn update_desktop_settings(patch: DesktopSettingsPatch) -> Result<DesktopSettings, String> {
    let mut settings = load_desktop_settings();
    if let Some(silent_start) = patch.silent_start {
        settings.silent_start = silent_start;
    }
    if let Some(close_action) = patch.close_action {
        settings.close_action = close_action;
    }
    if let Some(detail_mode) = patch.detail_mode {
        settings.detail_mode = detail_mode;
    }
    if let Some(theme) = patch.theme {
        settings.theme = theme;
    }
    save_desktop_settings(&settings)?;
    Ok(settings)
}

pub fn detail_mode_enabled() -> bool {
    load_desktop_settings().detail_mode
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_action_serializes_lowercase() {
        assert_eq!(serde_json::to_string(&CloseAction::Ask).unwrap(), "\"ask\"");
        assert_eq!(serde_json::to_string(&CloseAction::Tray).unwrap(), "\"tray\"");
        assert_eq!(serde_json::to_string(&CloseAction::Exit).unwrap(), "\"exit\"");
        assert_eq!(
            serde_json::from_str::<CloseAction>("\"tray\"").unwrap(),
            CloseAction::Tray
        );
    }

    #[test]
    fn desktop_settings_use_camel_case_with_defaults() {
        let parsed: DesktopSettings = serde_json::from_str(
            r#"{"silentStart":true,"detailMode":true,"theme":"dark"}"#,
        )
        .unwrap();
        assert!(parsed.silent_start);
        assert!(parsed.detail_mode);
        assert_eq!(parsed.theme, Theme::Dark);
        assert_eq!(parsed.close_action, CloseAction::Ask);
        let serialized = serde_json::to_value(DesktopSettings::default()).unwrap();
        assert_eq!(serialized["silentStart"], false);
        assert_eq!(serialized["closeAction"], "ask");
        assert_eq!(serialized["detailMode"], false);
        assert_eq!(serialized["theme"], "system");
        for (raw, expected) in [
            ("\"system\"", Theme::System),
            ("\"light\"", Theme::Light),
            ("\"dark\"", Theme::Dark),
        ] {
            assert_eq!(serde_json::from_str::<Theme>(raw).unwrap(), expected);
            assert_eq!(serde_json::to_string(&expected).unwrap(), raw);
        }
    }
}
