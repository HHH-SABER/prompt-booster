use tauri::{App, AppHandle};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub fn init_macos_accessory(app: &mut App) {
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

pub fn register_shortcut(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let handle = app.clone();
    app.global_shortcut()
        .on_shortcut(hotkey, move |_app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                crate::toggle_main_window(&handle);
            }
        })
        .map_err(|e| e.to_string())
}
