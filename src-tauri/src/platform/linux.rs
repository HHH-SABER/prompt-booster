use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub fn is_wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|v| v.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || std::env::var("WAYLAND_DISPLAY").is_ok()
}

pub fn register_shortcut(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    if is_wayland() {
        // Wayland 下禁止应用私自监听全局热键，改由系统快捷键绑定 `prompt-booster --toggle`
        eprintln!("[Prompt Booster] Wayland detected: bind system shortcut to `prompt-booster --toggle`.");
        return Ok(());
    }
    let handle = app.clone();
    app.global_shortcut()
        .on_shortcut(hotkey, move |_app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                crate::toggle_main_window(&handle);
            }
        })
        .map_err(|e| e.to_string())
}
