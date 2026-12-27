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

fn default_output_lang() -> String {
    "auto".to_string()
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
    /// 默认输出语言："auto" | "en" | "zh"
    #[serde(default = "default_output_lang")]
    pub output_lang: String,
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
            output_lang: default_output_lang(),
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
            output_lang: default_output_lang(),
        },
        ModelProfile {
            id: "strata-qwen4".to_string(),
            name: "本地 Strata (Qwen4)".to_string(),
            base_url: "http://127.0.0.1:8081/v1".to_string(),
            api_key: String::new(),
            model: "qwen4-35b-a3b-compact".to_string(),
            keep_alive: String::new(),
            disable_thinking: true,
            output_lang: default_output_lang(),
        },
        ModelProfile {
            id: "deepseek".to_string(),
            name: "DeepSeek".to_string(),
            base_url: "https://api.deepseek.com/v1".to_string(),
            api_key: String::new(),
            model: "deepseek-chat".to_string(),
            keep_alive: String::new(),
            disable_thinking: false,
            output_lang: default_output_lang(),
        },
        ModelProfile {
            id: "dashscope".to_string(),
            name: "通义千问".to_string(),
            base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".to_string(),
            api_key: String::new(),
            model: "qwen-turbo".to_string(),
            keep_alive: String::new(),
            disable_thinking: false,
            output_lang: default_output_lang(),
        },
        ModelProfile {
            id: "zhipu".to_string(),
            name: "智谱 BigModel".to_string(),
            base_url: "https://open.bigmodel.cn/api/paas/v4".to_string(),
            api_key: String::new(),
            model: "glm-4-flash".to_string(),
            keep_alive: String::new(),
            disable_thinking: false,
            output_lang: default_output_lang(),
        },
        ModelProfile {
            id: "siliconflow".to_string(),
            name: "硅基流动".to_string(),
            base_url: "https://api.siliconflow.cn/v1".to_string(),
            api_key: String::new(),
            model: "Qwen/Qwen2.5-7B-Instruct".to_string(),
            keep_alive: String::new(),
            disable_thinking: false,
            output_lang: default_output_lang(),
        },
    ]
}

fn default_stt_engine() -> String {
    "auto".to_string()
}

fn default_stt_base_url() -> String {
    "http://127.0.0.1:8000/v1".to_string()
}

fn default_stt_model() -> String {
    "whisper-1".to_string()
}

fn default_stt_language() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SttConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 引擎标识："auto" | "sensevoice-local" | "whisper-local" | "openai-compat" | "local-discovered"
    #[serde(default = "default_stt_engine")]
    pub engine: String,
    #[serde(default = "default_stt_base_url")]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_stt_model")]
    pub model: String,
    #[serde(default = "default_stt_language")]
    pub language: String,
    #[serde(default)]
    pub auto_enhance: bool,
    #[serde(default = "default_true")]
    pub use_cn_mirror: bool,
    #[serde(default)]
    pub local_dir: String,
    /// 本机已部署引擎类型："funasr-gguf" | "qwen3-asr" | "sherpa-onnx" | "whisper-cpp"
    #[serde(default)]
    pub local_kind: String,
    #[serde(default)]
    pub scan_dirs: Vec<String>,
}

impl Default for SttConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            engine: default_stt_engine(),
            base_url: default_stt_base_url(),
            api_key: String::new(),
            model: default_stt_model(),
            language: default_stt_language(),
            auto_enhance: false,
            use_cn_mirror: true,
            local_dir: String::new(),
            local_kind: String::new(),
            scan_dirs: Vec::new(),
        }
    }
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
    /// 当前激活方案的默认输出语言："auto" | "en" | "zh"
    #[serde(default = "default_output_lang")]
    pub output_lang: String,
    #[serde(default = "default_active_profile_id")]
    pub active_profile_id: String,
    #[serde(default = "default_profiles")]
    pub profiles: Vec<ModelProfile>,
    #[serde(default)]
    pub stt: SttConfig,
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
            output_lang: default_output_lang(),
            active_profile_id: default_active_profile_id(),
            profiles: default_profiles(),
            stt: SttConfig::default(),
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
        assert_eq!(norm.stt, SttConfig::default());
    }

    #[test]
    fn test_stt_default_values() {
        let stt = SttConfig::default();
        assert!(stt.enabled);
        assert_eq!(stt.engine, "auto");
        assert_eq!(stt.base_url, "http://127.0.0.1:8000/v1");
        assert_eq!(stt.api_key, "");
        assert_eq!(stt.model, "whisper-1");
        assert_eq!(stt.language, "auto");
        assert!(!stt.auto_enhance);
        assert!(stt.use_cn_mirror);
        assert_eq!(stt.local_dir, "");
        assert_eq!(stt.local_kind, "");
        assert!(stt.scan_dirs.is_empty());
    }

    #[test]
    fn test_legacy_stt_json_without_local_fields_compat() {
        let json = r#"{
            "stt": {
                "enabled": true,
                "engine": "auto",
                "base_url": "http://127.0.0.1:8000/v1",
                "language": "zh",
                "use_cn_mirror": false
            }
        }"#;
        let parsed: ModelConfig = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.stt.engine, "auto");
        assert_eq!(parsed.stt.language, "zh");
        assert!(!parsed.stt.use_cn_mirror);
        assert_eq!(parsed.stt.local_dir, "");
        assert_eq!(parsed.stt.local_kind, "");
        assert!(parsed.stt.scan_dirs.is_empty());
    }

    #[test]
    fn test_legacy_json_without_stt_populates_defaults() {
        let legacy_json = r#"{
            "base_url": "http://127.0.0.1:1234/v1",
            "api_key": "lm-studio",
            "model": "qwen2.5",
            "profiles": []
        }"#;
        let parsed: ModelConfig = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.stt, SttConfig::default());
        assert_eq!(parsed.base_url, "http://127.0.0.1:1234/v1");
    }

    #[test]
    fn test_stt_partial_fields_fill_defaults() {
        let json = r#"{"stt": {"engine": "sensevoice-local", "language": "zh"}}"#;
        let parsed: ModelConfig = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.stt.engine, "sensevoice-local");
        assert_eq!(parsed.stt.language, "zh");
        assert!(parsed.stt.enabled);
        assert_eq!(parsed.stt.base_url, "http://127.0.0.1:8000/v1");
        assert!(parsed.stt.use_cn_mirror);
    }

    #[test]
    fn test_legacy_config_without_output_lang_defaults_auto() {
        let json = r#"{
            "base_url": "http://127.0.0.1:8081/v1",
            "model": "muse-1.5",
            "profiles": [
                {
                    "id": "muse",
                    "name": "Muse 1.5",
                    "base_url": "http://127.0.0.1:8081/v1",
                    "model": "muse-1.5"
                }
            ]
        }"#;
        let parsed: ModelConfig = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.output_lang, "auto");
        assert_eq!(parsed.profiles.len(), 1);
        assert_eq!(parsed.profiles[0].output_lang, "auto");
    }
}
