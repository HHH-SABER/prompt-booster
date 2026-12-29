pub mod commands;
pub mod config;
mod discovery;
mod stt;
pub mod llm;
pub mod platform;

use std::sync::atomic::AtomicU64;
use std::sync::Mutex;
use tauri::{Emitter, Manager, WindowEvent};
use tokio::sync::watch;

pub struct StreamCancelState {
    pub tx: watch::Sender<u64>,
    pub _rx: watch::Receiver<u64>,
    pub next_id: AtomicU64,
}

pub struct ShortcutWarningState(pub Mutex<Option<String>>);

#[derive(Default)]
pub struct SttCancelState(pub std::sync::Arc<std::sync::atomic::AtomicBool>);

pub fn toggle_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
            let _ = app.emit("window-shown", ());
        }
    }
}

pub fn run() {
    let (cancel_tx, cancel_rx) = watch::channel(0u64);

    tauri::Builder::default()
        .manage(StreamCancelState {
            tx: cancel_tx,
            _rx: cancel_rx,
            next_id: AtomicU64::new(0),
        })
        .manage(ShortcutWarningState(Mutex::new(None)))
        .manage(SttCancelState::default())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // 无论带 --toggle 参数还是用户二次双击启动，均唤起主悬浮窗
            toggle_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let warning = platform::setup_tray_and_shortcut(app)?;
            if let Some(state) = app.try_state::<ShortcutWarningState>() {
                if let Ok(mut guard) = state.0.lock() {
                    *guard = warning;
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::load_config,
            commands::save_config,
            commands::hide_window,
            commands::enhance_prompt,
            commands::translate_text,
            commands::cancel_enhance,
            commands::list_models,
            commands::get_shortcut_warning,
            commands::scan_local_models,
            commands::scan_local_stt,
            commands::install_stt_engine,
            commands::cancel_stt_install,
            commands::remove_stt_engine,
            commands::transcribe_audio,
            commands::get_autostart_status,
            commands::set_autostart
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
