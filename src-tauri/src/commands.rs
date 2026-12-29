use crate::config::{self, ModelConfig, ModelProfile};
use crate::llm::{openai_compat, prompts};
use crate::platform;
use crate::{discovery, stt, ShortcutWarningState, SttCancelState, StreamCancelState};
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
    output_lang: Option<String>,
    on_event: Channel<openai_compat::StreamEvent>,
) -> Result<(), String> {
    let req_id = cancel_state.next_id.fetch_add(1, Ordering::SeqCst) + 1;
    cancel_state.tx.send_replace(req_id);
    let cancel_rx = cancel_state.tx.subscribe();

    let effective_lang = output_lang
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| config.output_lang.trim());
    let sys_prompt = prompts::get_system_prompt(&mode, effective_lang);
    let wrapped_input = prompts::format_user_message(&input, effective_lang);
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
pub async fn translate_text(
    cancel_state: State<'_, StreamCancelState>,
    text: String,
    target_lang: String,
    config: ModelConfig,
    on_event: Channel<openai_compat::StreamEvent>,
) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("待翻译内容为空".to_string());
    }
    let normalized_target = match target_lang.trim().to_ascii_lowercase().as_str() {
        "en" | "english" => "en",
        "zh" | "zh-cn" | "cn" | "chinese" => "zh",
        _ => return Err("不支持的目标翻译语言（仅支持 en / zh）".to_string()),
    };

    let req_id = cancel_state.next_id.fetch_add(1, Ordering::SeqCst) + 1;
    cancel_state.tx.send_replace(req_id);
    let cancel_rx = cancel_state.tx.subscribe();

    let sys_prompt = prompts::get_translate_system_prompt(normalized_target);
    let wrapped_input = prompts::format_translate_message(&text, normalized_target);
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

#[tauri::command]
pub async fn scan_local_models(
    profiles: Vec<ModelProfile>,
) -> Result<Vec<discovery::DiscoveredService>, String> {
    Ok(discovery::scan_local_models(&profiles).await)
}

#[tauri::command]
pub async fn scan_local_stt(config: ModelConfig) -> Result<stt::SttScanResult, String> {
    Ok(stt::scan_local_stt(&config.stt).await)
}

#[tauri::command]
pub async fn install_stt_engine(
    cancel_state: State<'_, SttCancelState>,
    engine_id: String,
    use_cn_mirror: bool,
    on_event: Channel<stt::SttDownloadEvent>,
) -> Result<stt::SttScanResult, String> {
    match stt::install_engine(
        &engine_id,
        use_cn_mirror,
        cancel_state.0.clone(),
        on_event.clone(),
    )
    .await
    {
        Ok(result) => Ok(result),
        Err(err) => {
            let _ = on_event.send(stt::SttDownloadEvent::Error(err.clone()));
            Err(err)
        }
    }
}

#[tauri::command]
pub fn cancel_stt_install(cancel_state: State<'_, SttCancelState>) {
    cancel_state.0.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub fn remove_stt_engine(engine_id: String) -> Result<(), String> {
    stt::remove_engine(&engine_id)
}

#[tauri::command]
pub async fn transcribe_audio(
    wav_base64: String,
    config: ModelConfig,
) -> Result<String, String> {
    stt::transcribe_audio(&wav_base64, &config).await
}

#[tauri::command]
pub fn get_autostart_status() -> platform::AutostartStatus {
    platform::get_autostart_status()
}

#[tauri::command]
pub fn set_autostart(enabled: bool) -> Result<platform::AutostartStatus, String> {
    platform::set_autostart(enabled)
}
