use crate::config::ModelProfile;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredModel {
    pub id: String,
    pub size_label: Option<String>,
    pub is_chat_model: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredService {
    pub id: String,
    pub provider: String,
    pub label: String,
    pub base_url: String,
    pub api_key: String,
    pub keep_alive: String,
    pub models: Vec<DiscoveredModel>,
}

pub fn is_likely_chat_model(id: &str) -> bool {
    let lower = id.to_lowercase();
    const NON_CHAT_KEYWORDS: &[&str] = &[
        "embed",
        "rerank",
        "bge-",
        "nomic-embed",
        "mxbai-embed",
        "whisper",
        "sensevoice",
        "cosyvoice",
        "tts",
        "kokoro",
    ];
    !NON_CHAT_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

pub fn format_size_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    let fmt = |val: f64, unit: &str| {
        let s = format!("{:.1}", val);
        let trimmed = s.strip_suffix(".0").unwrap_or(&s);
        format!("{} {}", trimmed, unit)
    };
    if b >= GB {
        fmt(b / GB, "GB")
    } else if b >= MB {
        fmt(b / MB, "MB")
    } else if b >= KB {
        fmt(b / KB, "KB")
    } else {
        format!("{} B", bytes)
    }
}

/// Normalizes a base URL to a canonical `host:port` key so that
/// `localhost`, `127.0.0.1` and `[::1]` on the same port deduplicate.
fn endpoint_key(base_url: &str) -> Option<String> {
    let url = reqwest::Url::parse(base_url.trim()).ok()?;
    let host = url.host_str()?.to_lowercase();
    let host = match host.as_str() {
        "localhost" | "::1" | "[::1]" => "127.0.0.1".to_string(),
        other => other.to_string(),
    };
    let port = url.port_or_known_default()?;
    Some(format!("{}:{}", host, port))
}

fn is_loopback_base_url(base_url: &str) -> bool {
    reqwest::Url::parse(base_url.trim())
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        .map(|h| matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]"))
        .unwrap_or(false)
}

fn sort_models(models: &mut [DiscoveredModel]) {
    models.sort_by(|a, b| {
        b.is_chat_model
            .cmp(&a.is_chat_model)
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn parse_ollama_tags(json: &serde_json::Value) -> Vec<DiscoveredModel> {
    let mut models: Vec<DiscoveredModel> = json
        .get("models")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let id = item.get("name")?.as_str()?.trim().to_string();
                    if id.is_empty() {
                        return None;
                    }
                    let size_label = item
                        .get("size")
                        .and_then(|s| s.as_u64())
                        .map(format_size_bytes);
                    Some(DiscoveredModel {
                        is_chat_model: is_likely_chat_model(&id),
                        id,
                        size_label,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    sort_models(&mut models);
    models
}

fn parse_openai_models(json: &serde_json::Value) -> Vec<DiscoveredModel> {
    let mut models: Vec<DiscoveredModel> = json
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let id = item.get("id")?.as_str()?.trim().to_string();
                    if id.is_empty() {
                        return None;
                    }
                    Some(DiscoveredModel {
                        is_chat_model: is_likely_chat_model(&id),
                        id,
                        size_label: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    sort_models(&mut models);
    models
}

async fn probe_ollama(
    client: &reqwest::Client,
    origin: &str,
) -> Option<DiscoveredService> {
    let tags_url = format!("{}/api/tags", origin.trim_end_matches('/'));
    if let Ok(resp) = client.get(&tags_url).send().await {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                let models = parse_ollama_tags(&json);
                if !models.is_empty() {
                    return Some(DiscoveredService {
                        id: format!("ollama-{}", endpoint_key(origin).unwrap_or_default()),
                        provider: "ollama".to_string(),
                        label: "本地 Ollama".to_string(),
                        base_url: "http://127.0.0.1:11434/v1".to_string(),
                        api_key: "ollama".to_string(),
                        keep_alive: "30m".to_string(),
                        models,
                    });
                }
            }
        }
    }

    // Fallback: OpenAI-compatible /v1/models
    let openai_base = format!("{}/v1", origin.trim_end_matches('/'));
    probe_openai_endpoint(
        client,
        "ollama",
        "本地 Ollama",
        &openai_base,
        "ollama",
        "30m",
    )
    .await
}

async fn probe_openai_endpoint(
    client: &reqwest::Client,
    provider: &str,
    label: &str,
    base_url: &str,
    api_key: &str,
    keep_alive: &str,
) -> Option<DiscoveredService> {
    let clean_base = base_url.trim_end_matches('/');
    let models_url = format!("{}/models", clean_base);
    let mut req = client.get(&models_url);
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key);
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json = resp.json::<serde_json::Value>().await.ok()?;
    let models = parse_openai_models(&json);
    if models.is_empty() {
        return None;
    }
    Some(DiscoveredService {
        id: format!("{}-{}", provider, endpoint_key(clean_base).unwrap_or_default()),
        provider: provider.to_string(),
        label: label.to_string(),
        base_url: clean_base.to_string(),
        api_key: api_key.to_string(),
        keep_alive: keep_alive.to_string(),
        models,
    })
}

enum ProbeKind {
    Ollama { origin: String },
    OpenAi {
        provider: String,
        label: String,
        base_url: String,
        api_key: String,
        keep_alive: String,
    },
}

pub async fn scan_local_models(existing_profiles: &[ModelProfile]) -> Vec<DiscoveredService> {
    let client = match reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_millis(800))
        .timeout(Duration::from_millis(1500))
        .build()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let mut seen_keys = HashSet::new();
    let mut probes: Vec<(usize, ProbeKind)> = Vec::new();

    // Priority 0: Ollama
    let ollama_origin = "http://127.0.0.1:11434";
    if let Some(key) = endpoint_key(ollama_origin) {
        seen_keys.insert(key);
    }
    probes.push((
        0,
        ProbeKind::Ollama {
            origin: ollama_origin.to_string(),
        },
    ));

    // Priorities 1..4: well-known fixed ports
    let fixed_targets = [
        (
            1,
            "lmstudio",
            "本地 LM Studio",
            "http://127.0.0.1:1234/v1",
        ),
        (2, "strata", "本地 Strata", "http://127.0.0.1:8081/v1"),
        (3, "llamacpp", "本地 llama.cpp", "http://127.0.0.1:8080/v1"),
    ];
    for (prio, provider, label, base_url) in fixed_targets {
        if let Some(key) = endpoint_key(base_url) {
            if seen_keys.insert(key.clone()) {
                probes.push((
                    prio,
                    ProbeKind::OpenAi {
                        provider: provider.to_string(),
                        label: label.to_string(),
                        base_url: base_url.to_string(),
                        api_key: String::new(),
                        keep_alive: String::new(),
                    },
                ));
            }
        }
    }

    // Priority 5: other common local ports (vLLM / LocalAI / etc.)
    let extra_ports = [8000u16, 11435, 3000, 5000];
    for port in extra_ports {
        let base_url = format!("http://127.0.0.1:{}/v1", port);
        if let Some(key) = endpoint_key(&base_url) {
            if seen_keys.insert(key.clone()) {
                probes.push((
                    5,
                    ProbeKind::OpenAi {
                        provider: "local-openai".to_string(),
                        label: format!("本地服务 ({})", port),
                        base_url,
                        api_key: String::new(),
                        keep_alive: String::new(),
                    },
                ));
            }
        }
    }

    // Priority 6: custom loopback base_urls from existing profiles
    for profile in existing_profiles {
        let clean = profile.base_url.trim().trim_end_matches('/');
        if clean.is_empty() || !is_loopback_base_url(clean) {
            continue;
        }
        if let Some(key) = endpoint_key(clean) {
            if seen_keys.insert(key.clone()) {
                let label = if profile.name.trim().is_empty() {
                    format!("本地服务 ({})", key)
                } else {
                    profile.name.clone()
                };
                probes.push((
                    6,
                    ProbeKind::OpenAi {
                        provider: "custom-local".to_string(),
                        label,
                        base_url: clean.to_string(),
                        api_key: profile.api_key.clone(),
                        keep_alive: profile.keep_alive.clone(),
                    },
                ));
            }
        }
    }

    let futures = probes.into_iter().map(|(prio, kind)| {
        let client = client.clone();
        async move {
            let result = match kind {
                ProbeKind::Ollama { origin } => probe_ollama(&client, &origin).await,
                ProbeKind::OpenAi {
                    provider,
                    label,
                    base_url,
                    api_key,
                    keep_alive,
                } => {
                    probe_openai_endpoint(
                        &client,
                        &provider,
                        &label,
                        &base_url,
                        &api_key,
                        &keep_alive,
                    )
                    .await
                }
            };
            (prio, result)
        }
    });

    let mut results: Vec<(usize, DiscoveredService)> =
        futures_util::future::join_all(futures)
            .await
            .into_iter()
            .filter_map(|(prio, res)| res.map(|svc| (prio, svc)))
            .collect();

    results.sort_by_key(|(prio, _)| *prio);
    results.into_iter().map(|(_, svc)| svc).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_likely_chat_model() {
        assert!(is_likely_chat_model("qwen3.5-9b:8k"));
        assert!(is_likely_chat_model("llama-3.1-8b-instruct"));
        assert!(is_likely_chat_model("deepseek-chat"));

        assert!(!is_likely_chat_model("nomic-embed-text"));
        assert!(!is_likely_chat_model("BGE-M3"));
        assert!(!is_likely_chat_model("bge-large-en"));
        assert!(!is_likely_chat_model("my-reranker-v2"));
        assert!(!is_likely_chat_model("mxbai-embed-large"));
        assert!(!is_likely_chat_model("whisper-large-v3"));
        assert!(!is_likely_chat_model("SenseVoiceSmall"));
        assert!(!is_likely_chat_model("CosyVoice2"));
        assert!(!is_likely_chat_model("kokoro-v1"));
        assert!(!is_likely_chat_model("index-tts2"));
    }

    #[test]
    fn test_format_size_bytes() {
        assert_eq!(format_size_bytes(5_586_000_000), "5.2 GB");
        assert_eq!(format_size_bytes(3 * 1024 * 1024 * 1024), "3 GB");
        assert_eq!(format_size_bytes(503_316_480), "480 MB");
        assert_eq!(format_size_bytes(2048), "2 KB");
        assert_eq!(format_size_bytes(512), "512 B");
    }

    #[test]
    fn test_endpoint_key_dedup() {
        assert_eq!(
            endpoint_key("http://localhost:11434/v1"),
            endpoint_key("http://127.0.0.1:11434/api")
        );
        assert_eq!(
            endpoint_key("http://[::1]:1234/v1"),
            endpoint_key("http://localhost:1234")
        );
        assert_ne!(
            endpoint_key("http://127.0.0.1:11434/v1"),
            endpoint_key("http://127.0.0.1:1234/v1")
        );
        assert_eq!(
            endpoint_key("http://127.0.0.1:8080/v1/"),
            Some("127.0.0.1:8080".to_string())
        );
    }

    #[test]
    fn test_loopback_detection() {
        assert!(is_loopback_base_url("http://127.0.0.1:8000/v1"));
        assert!(is_loopback_base_url("http://localhost:9000"));
        assert!(is_loopback_base_url("http://[::1]:8080/v1"));
        assert!(!is_loopback_base_url("https://api.deepseek.com/v1"));
        assert!(!is_loopback_base_url("http://192.168.1.10:11434/v1"));
    }

    #[test]
    fn test_parse_ollama_tags() {
        let json = serde_json::json!({
            "models": [
                { "name": "nomic-embed-text:latest", "size": 274_000_000u64 },
                { "name": "qwen2.5:7b", "size": 4_700_000_000u64 },
                { "name": "llama3.1:8b", "size": 4_900_000_000u64 },
                { "size": 12345u64 }
            ]
        });
        let models = parse_ollama_tags(&json);
        assert_eq!(models.len(), 3);
        assert_eq!(models[0].id, "llama3.1:8b");
        assert!(models[0].is_chat_model);
        assert_eq!(models[1].id, "qwen2.5:7b");
        assert_eq!(models[2].id, "nomic-embed-text:latest");
        assert!(!models[2].is_chat_model);
        assert!(models[2].size_label.is_some());
    }
}
