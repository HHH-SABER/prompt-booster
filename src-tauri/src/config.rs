use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

fn default_base_url() -> String {
    "http://127.0.0.1:11434/v1".to_string()
}

fn default_api_key() -> String {
    "ollama".to_string()
}

fn default_model() -> String {
    "qwen3.5-9b:8k".to_string()
}

fn default_keep_alive() -> String {
    "30m".to_string()
}

fn default_hotkey() -> String {
    "Alt+Shift+Space".to_string()
}

fn default_active_profile_id() -> String {
    "ollama-local".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelProfile {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub keep_alive: String,
    #[serde(default = "default_true")]
    pub disable_thinking: bool,
}

impl Default for ModelProfile {
    fn default() -> Self {
        Self {
            id: default_active_profile_id(),
            name: "本地 Ollama".to_string(),
            base_url: default_base_url(),
            api_key: default_api_key(),
            model: default_model(),
            keep_alive: default_keep_alive(),
            disable_thinking: true,
        }
    }
}

pub fn default_profiles() -> Vec<ModelProfile> {
    vec![
        ModelProfile {
            id: "ollama-local".to_string(),
            name: "本地 Ollama".to_string(),
            base_url: "http://127.0.0.1:11434/v1".to_string(),
            api_key: "ollama".to_string(),
            model: "qwen3.5-9b:8k".to_string(),
            keep_alive: "30m".to_string(),
            disable_thinking: true,
        },
        ModelProfile {
            id: "strata-qwen4".to_string(),
            name: "本地 Strata (Qwen4)".to_string(),
            base_url: "http://127.0.0.1:8081/v1".to_string(),
            api_key: String::new(),
            model: "qwen4-35b-a3b-compact".to_string(),
            keep_alive: String::new(),
            disable_thinking: true,
        },
        ModelProfile {
            id: "deepseek".to_string(),
            name: "DeepSeek".to_string(),
            base_url: "https://api.deepseek.com/v1".to_string(),
            api_key: String::new(),
            model: "deepseek-chat".to_string(),
            keep_alive: String::new(),
            disable_thinking: false,
        },
        ModelProfile {
            id: "dashscope".to_string(),
            name: "通义千问".to_string(),
            base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".to_string(),
            api_key: String::new(),
            model: "qwen-turbo".to_string(),
            keep_alive: String::new(),
            disable_thinking: false,
        },
        ModelProfile {
            id: "zhipu".to_string(),
            name: "智谱 BigModel".to_string(),
            base_url: "https://open.bigmodel.cn/api/paas/v4".to_string(),
            api_key: String::new(),
            model: "glm-4-flash".to_string(),
            keep_alive: String::new(),
            disable_thinking: false,
        },
        ModelProfile {
            id: "siliconflow".to_string(),
            name: "硅基流动".to_string(),
            base_url: "https://api.siliconflow.cn/v1".to_string(),
            api_key: String::new(),
            model: "Qwen/Qwen2.5-7B-Instruct".to_string(),
            keep_alive: String::new(),
            disable_thinking: false,
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelConfig {
    #[serde(default = "default_base_url")]
    pub base_url: String,
    #[serde(default = "default_api_key")]
    pub api_key: String,
    #[serde(default = "default_model")]
    pub model: String,
    #[serde(default = "default_keep_alive")]
    pub keep_alive: String,
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    #[serde(default = "default_true")]
    pub auto_read_clipboard: bool,
    #[serde(default = "default_true")]
    pub disable_thinking: bool,
    #[serde(default = "default_active_profile_id")]
    pub active_profile_id: String,
    #[serde(default = "default_profiles")]
    pub profiles: Vec<ModelProfile>,
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            base_url: default_base_url(),
            api_key: default_api_key(),
            model: default_model(),
            keep_alive: default_keep_alive(),
            hotkey: default_hotkey(),
            auto_read_clipboard: true,
            disable_thinking: true,
            active_profile_id: default_active_profile_id(),
            profiles: default_profiles(),
        }
    }
}

fn normalize_loaded(mut cfg: ModelConfig) -> ModelConfig {
    if cfg.profiles.is_empty() {
        cfg.profiles = default_profiles();
    }
    if cfg.active_profile_id.trim().is_empty() {
        cfg.active_profile_id = cfg
            .profiles
            .first()
            .map(|p| p.id.clone())
            .unwrap_or_else(default_active_profile_id);
    }
    cfg
}

fn config_path() -> PathBuf {
    let mut dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    dir.push("prompt-booster");
    let _ = fs::create_dir_all(&dir);
    dir.push("config.json");
    dir
}

pub fn load() -> ModelConfig {
    let path = config_path();
    let loaded = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<ModelConfig>(&s).ok())
        .unwrap_or_default();
    normalize_loaded(loaded)
}

pub fn save(cfg: &ModelConfig) -> Result<(), String> {
    let path = config_path();
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_default_profiles_complete_and_unique() {
        let profiles = default_profiles();
        assert_eq!(profiles.len(), 6);
        let ids: HashSet<&str> = profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids.len(), 6);
        assert!(ids.contains("ollama-local"));
        assert!(ids.contains("strata-qwen4"));
        assert!(ids.contains("deepseek"));
    }

    #[test]
    fn test_legacy_config_compat() {
        let legacy_json = r#"{"base_url":"http://127.0.0.1:11434/v1","model":"qwen3.5-9b:8k","profiles":[]}"#;
        let parsed: ModelConfig = serde_json::from_str(legacy_json).unwrap();
        let norm = normalize_loaded(parsed);
        assert_eq!(norm.profiles.len(), 6);
        assert_eq!(norm.active_profile_id, "ollama-local");
    }
}
