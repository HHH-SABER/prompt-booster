#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "linux")]
pub mod linux;

use crate::config;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, AppHandle,
};
use tauri_plugin_global_shortcut::GlobalShortcutExt;

/// 开机自启状态：supported 表示当前平台/安装形态是否支持该功能
#[derive(Debug, Clone, serde::Serialize)]
pub struct AutostartStatus {
    pub supported: bool,
    pub enabled: bool,
}

/// 获取开机自启状态
pub fn get_autostart_status() -> AutostartStatus {
    #[cfg(target_os = "windows")]
    return windows::get_autostart_status();

    #[cfg(not(target_os = "windows"))]
    AutostartStatus {
        supported: false,
        enabled: false,
    }
}

/// 设置开机自启
pub fn set_autostart(enabled: bool) -> Result<AutostartStatus, String> {
    #[cfg(target_os = "windows")]
    return windows::set_autostart(enabled);

    #[cfg(not(target_os = "windows"))]
    {
        let _ = enabled;
        Err("当前系统暂不支持此开机自启设置".to_string())
    }
}

pub fn register_platform_shortcut(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let trimmed = hotkey.trim();
    if trimmed.is_empty() {
        return Err("全局快捷键不能为空".to_string());
    }

    #[cfg(target_os = "windows")]
    return windows::register_shortcut(app, trimmed);
    #[cfg(target_os = "macos")]
    return macos::register_shortcut(app, trimmed);
    #[cfg(target_os = "linux")]
    return linux::register_shortcut(app, trimmed);
}

pub fn rebind_shortcut(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let trimmed = hotkey.trim();
    if trimmed.is_empty() {
        return Err("全局快捷键不能为空".to_string());
    }

    #[cfg(target_os = "linux")]
    if linux::is_wayland() {
        return Ok(());
    }

    app.global_shortcut()
        .unregister_all()
        .map_err(|e| format!("注销旧快捷键失败: {}", e))?;

    register_platform_shortcut(app, trimmed)
}

pub fn setup_tray_and_shortcut(app: &mut App) -> Result<Option<String>, Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    macos::init_macos_accessory(app);

    let show_i = MenuItem::with_id(app, "toggle", "显示/隐藏悬浮窗", true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", "退出 Prompt Booster", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

    let mut tray_builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Prompt Booster")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "toggle" => crate::toggle_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::toggle_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        tray_builder = tray_builder.icon(icon);
    }

    let _tray = tray_builder.build(app)?;

    let cfg = config::load();
    let shortcut_warning = match register_platform_shortcut(app.handle(), &cfg.hotkey) {
        Ok(()) => None,
        Err(err) => {
            let msg = format!(
                "全局快捷键 {} 注册失败（可能已被其他程序占用），可在设置中更换: {}",
                cfg.hotkey, err
            );
            eprintln!("[Prompt Booster] {}", msg);
            Some(msg)
        }
    };

    Ok(shortcut_warning)
}
