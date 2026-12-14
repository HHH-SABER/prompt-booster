use crate::config::{self, ModelConfig};
use crate::llm::{openai_compat, prompts};
use crate::platform;
use crate::{ShortcutWarningState, StreamCancelState};
use std::sync::atomic::Ordering;
use tauri::{ipc::Channel, AppHandle, Manager, State};

#[tauri::command]
pub fn load_config() -> ModelConfig {
    config::load()
}

#[tauri::command]
pub fn save_config(
    app: AppHandle,
    shortcut_state: State<'_, ShortcutWarningState>,
    config: ModelConfig,
) -> Result<(), String> {
    let old_cfg = config::load();
    if old_cfg.hotkey.trim() != config.hotkey.trim() || shortcut_state.0.lock().ok().and_then(|g| g.clone()).is_some() {
        platform::rebind_shortcut(&app, &config.hotkey)?;
        if let Ok(mut guard) = shortcut_state.0.lock() {
            *guard = None;
        }
    }
    config::save(&config)
}

#[tauri::command]
pub fn hide_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
}

#[tauri::command]
pub async fn enhance_prompt(
    cancel_state: State<'_, StreamCancelState>,
    input: String,
    mode: String,
    config: ModelConfig,
    on_event: Channel<openai_compat::StreamEvent>,
) -> Result<(), String> {
    let req_id = cancel_state.next_id.fetch_add(1, Ordering::SeqCst) + 1;
    cancel_state.tx.send_replace(req_id);
    let cancel_rx = cancel_state.tx.subscribe();

    let sys_prompt = prompts::get_system_prompt(&mode);
    let wrapped_input = prompts::format_user_message(&input);
    if let Err(err) = openai_compat::stream_enhance(
        &config,
        sys_prompt,
        &wrapped_input,
        req_id,
        cancel_rx,
        on_event.clone(),
    )
    .await
    {
        let _ = on_event.send(openai_compat::StreamEvent::Error(err.clone()));
        return Err(err);
    }
    Ok(())
}

#[tauri::command]
pub fn cancel_enhance(cancel_state: State<'_, StreamCancelState>) {
    let next_id = cancel_state.next_id.fetch_add(1, Ordering::SeqCst) + 1;
    cancel_state.tx.send_replace(next_id);
}

#[tauri::command]
pub async fn list_models(config: ModelConfig) -> Result<Vec<String>, String> {
    openai_compat::list_models(&config).await
}

#[tauri::command]
pub fn get_shortcut_warning(shortcut_state: State<'_, ShortcutWarningState>) -> Option<String> {
    shortcut_state
        .0
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
}
