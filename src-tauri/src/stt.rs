#![allow(dead_code)]

use crate::config::{ModelConfig, SttConfig};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::ipc::Channel;
use tokio::io::AsyncWriteExt;

const SENSEVOICE_ID: &str = "sensevoice-local";
const WHISPER_ID: &str = "whisper-local";

const SENSEVOICE_RUNTIME_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-no-tts.tar.bz2";
const SENSEVOICE_MODEL_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2025-09-09.tar.bz2";
const WHISPER_RUNTIME_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip";
const WHISPER_MODEL_HF: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin";
const WHISPER_MODEL_MIRROR: &str =
    "https://hf-mirror.com/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin";

const CANCEL_MSG: &str = "语音模型下载已取消";
const AUTO_UNAVAILABLE_MSG: &str =
    "未检测到可用本地语音模型，请前往「设置 → 语音转文字」扫描或一键下载启用";
const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
const MIN_DOWNLOAD_BYTES: u64 = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedSttEngine {
    pub id: String,
    pub name: String,
    pub description: String,
    pub size_label: String,
    pub recommended: bool,
    pub installed: bool,
    pub ready: bool,
    pub install_dir: String,
    pub platform_supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredSttService {
    pub label: String,
    pub base_url: String,
    pub model: String,
    pub api_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredLocalStt {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub dir: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SttScanResult {
    pub managed_engines: Vec<ManagedSttEngine>,
    pub detected_services: Vec<DiscoveredSttService>,
    pub discovered_local_engines: Vec<DiscoveredLocalStt>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", content = "data")]
pub enum SttDownloadEvent {
    Stage(String),
    Progress {
        downloaded: u64,
        total: Option<u64>,
        percent: f32,
        message: String,
    },
    Done,
    Error(String),
}

fn stt_root_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("prompt-booster")
        .join("stt")
}

fn engine_dir(engine_id: &str) -> PathBuf {
    stt_root_dir().join(engine_id)
}

const SCAN_SKIP_DIRS: &[&str] = &[
    "venv",
    "node_modules",
    ".git",
    "__pycache__",
    "logs",
    "tmp",
    "target",
];

fn is_scan_skipped_dir(name: &str) -> bool {
    let lower = name.to_lowercase();
    SCAN_SKIP_DIRS.iter().any(|s| *s == lower)
}

fn normalize_path_key(path: &Path) -> String {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = canonical.to_string_lossy().replace('/', "\\");
    let trimmed = raw.strip_prefix("\\\\?\\").unwrap_or(&raw);
    trimmed.trim_end_matches('\\').to_lowercase()
}

fn is_under_dir(path: &Path, root: &Path) -> bool {
    let p = normalize_path_key(path);
    let r = normalize_path_key(root);
    p == r || p.starts_with(&format!("{}\\", r))
}

fn immediate_subdirs(dir: &Path) -> Vec<PathBuf> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    let mut subdirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            !is_scan_skipped_dir(&name)
                && e.file_type().map(|ft| ft.is_dir() && !ft.is_symlink()).unwrap_or(false)
        })
        .map(|e| e.path())
        .collect();
    subdirs.sort();
    subdirs
}

fn find_file_in(dir: &Path, predicate: impl Fn(&str) -> bool) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_type().map(|ft| ft.is_file()).unwrap_or(false)
                && predicate(&e.file_name().to_string_lossy().to_lowercase())
        })
        .map(|e| e.path())
        .collect();
    files.sort();
    files.into_iter().next()
}

fn funasr_exe_name() -> &'static str {
    if cfg!(windows) {
        "llama-funasr-sensevoice.exe"
    } else {
        "llama-funasr-sensevoice"
    }
}

fn find_funasr_exe(dir: &Path) -> Option<PathBuf> {
    let name = funasr_exe_name();
    for candidate in [dir.join(name), dir.join("runtime").join(name)] {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_funasr_model_in(dir: &Path) -> Option<PathBuf> {
    find_file_in(dir, |name| name.contains("sensevoice") && name.ends_with(".gguf"))
}

fn find_funasr_model(dir: &Path) -> Option<PathBuf> {
    find_funasr_model_in(dir).or_else(|| find_funasr_model_in(&dir.join("models")))
}

fn find_funasr_vad(dir: &Path) -> Option<PathBuf> {
    let pred = |name: &str| name.contains("vad") && name.ends_with(".gguf");
    find_file_in(dir, pred).or_else(|| find_file_in(&dir.join("models"), pred))
}

fn find_qwen_python(dir: &Path) -> Option<PathBuf> {
    let candidates = [
        dir.join("venv/Scripts/pythonw.exe"),
        dir.join("venv/Scripts/python.exe"),
        dir.join("venv/bin/python"),
        dir.join("venv/bin/python3"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn format_size_human(bytes: u64) -> String {
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * 1024 * 1024;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else {
        format!("{} MB", (bytes + MB / 2) / MB)
    }
}

fn dir_display_name(dir: &Path) -> String {
    dir.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| dir.to_string_lossy().to_string())
}

fn detect_funasr_gguf(dir: &Path) -> Option<DiscoveredLocalStt> {
    find_funasr_exe(dir)?;
    let model = find_funasr_model(dir)?;
    let vad = find_funasr_vad(dir);
    let dir_name = dir_display_name(dir);
    let name = if dir_name.to_lowercase().contains("sensevoice") {
        "SenseVoice-Small (FunASR GGUF)".to_string()
    } else {
        format!("{} (FunASR GGUF)", dir_name)
    };
    let size = fs::metadata(&model).map(|m| m.len()).unwrap_or(0);
    let model_label = model
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "model.gguf".to_string());
    let vad_part = if vad.is_some() { " · 含 VAD" } else { "" };
    let detail = format!(
        "{} ({}){} · 纯 CPU 离线",
        model_label,
        format_size_human(size),
        vad_part
    );
    let dir_str = dir.to_string_lossy().to_string();
    Some(DiscoveredLocalStt {
        id: format!("funasr-gguf:{}", normalize_path_key(dir)),
        kind: "funasr-gguf".to_string(),
        name,
        dir: dir_str,
        detail,
    })
}

fn detect_qwen3_asr(dir: &Path) -> Option<DiscoveredLocalStt> {
    if !dir.join("asr_server.py").is_file() {
        return None;
    }
    find_qwen_python(dir)?;
    if !dir.join("model").is_dir() && !dir.join("hermes_qwen3_client.py").is_file() {
        return None;
    }
    let dir_name = dir_display_name(dir);
    let name = if dir_name.to_lowercase().contains("qwen3-asr") {
        "Qwen3-ASR-0.6B (本机部署)".to_string()
    } else {
        format!("{} (Qwen3-ASR)", dir_name)
    };
    Some(DiscoveredLocalStt {
        id: format!("qwen3-asr:{}", normalize_path_key(dir)),
        kind: "qwen3-asr".to_string(),
        name,
        dir: dir.to_string_lossy().to_string(),
        detail: "本地按需唤醒服务 (127.0.0.1:18091) · 纯 CPU 带标点".to_string(),
    })
}

fn sherpa_exe_name() -> &'static str {
    if cfg!(windows) {
        "sherpa-onnx-offline.exe"
    } else {
        "sherpa-onnx-offline"
    }
}

fn find_sherpa_files_in_dir(root: &Path) -> Option<SenseVoiceFiles> {
    let exe_name = sherpa_exe_name();
    let mut candidates = vec![root.to_path_buf()];
    candidates.extend(immediate_subdirs(root));
    for d in candidates {
        let exe = d.join(exe_name);
        if !exe.is_file() {
            continue;
        }
        let model = if d.join("model.int8.onnx").is_file() {
            Some(d.join("model.int8.onnx"))
        } else {
            find_file_in(&d, |name| name.ends_with(".onnx"))
        };
        let tokens = d.join("tokens.txt");
        if let Some(model) = model {
            if tokens.is_file() {
                return Some(SenseVoiceFiles { exe, model, tokens });
            }
        }
    }
    None
}

fn detect_sherpa_onnx(dir: &Path) -> Option<DiscoveredLocalStt> {
    find_sherpa_files_in_dir(dir)?;
    let dir_name = dir_display_name(dir);
    Some(DiscoveredLocalStt {
        id: format!("sherpa-onnx:{}", normalize_path_key(dir)),
        kind: "sherpa-onnx".to_string(),
        name: format!("{} (sherpa-onnx)", dir_name),
        dir: dir.to_string_lossy().to_string(),
        detail: "离线 ONNX 语音引擎 · 纯 CPU".to_string(),
    })
}

fn whisper_exe_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["whisper-cli.exe", "main.exe"]
    } else {
        &["whisper-cli", "main"]
    }
}

fn find_whisper_files_in_dir(root: &Path) -> Option<WhisperFiles> {
    let mut candidates = vec![root.to_path_buf()];
    candidates.extend(immediate_subdirs(root));
    for d in candidates {
        let mut exe = None;
        for name in whisper_exe_names() {
            if d.join(name).is_file() {
                exe = Some(d.join(name));
                break;
            }
        }
        let exe = match exe {
            Some(e) => e,
            None => continue,
        };
        if let Some(model) = find_file_in(&d, |name| {
            name.starts_with("ggml-") && name.ends_with(".bin")
        }) {
            return Some(WhisperFiles { exe, model });
        }
    }
    None
}

fn detect_whisper_cpp(dir: &Path) -> Option<DiscoveredLocalStt> {
    let files = find_whisper_files_in_dir(dir)?;
    let dir_name = dir_display_name(dir);
    let model_label = files
        .model
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    Some(DiscoveredLocalStt {
        id: format!("whisper-cpp:{}", normalize_path_key(dir)),
        kind: "whisper-cpp".to_string(),
        name: format!("{} (whisper.cpp)", dir_name),
        dir: dir.to_string_lossy().to_string(),
        detail: format!("{} · 离线 GGML 语音引擎 · 纯 CPU", model_label),
    })
}

fn detect_local_kind(dir: &Path) -> Option<DiscoveredLocalStt> {
    detect_funasr_gguf(dir)
        .or_else(|| detect_qwen3_asr(dir))
        .or_else(|| detect_sherpa_onnx(dir))
        .or_else(|| detect_whisper_cpp(dir))
}

pub fn scan_local_disk_stt(extra_dirs: &[String]) -> Vec<DiscoveredLocalStt> {
    let mut raw_roots: Vec<PathBuf> = Vec::new();

    #[cfg(target_os = "windows")]
    for drive in 'C'..='Z' {
        let base = PathBuf::from(format!("{}:\\", drive));
        for sub in [
            "AI-Models",
            "AI_Models",
            "Models",
            "models",
            "LLM",
            "ASR",
            "STT",
            "Whisper",
        ] {
            raw_roots.push(base.join(sub));
        }
    }

    if let Some(home) = dirs::home_dir() {
        for sub in ["AI-Models", "Models", "models"] {
            raw_roots.push(home.join(sub));
        }
    }

    for extra in extra_dirs {
        let trimmed = extra.trim();
        if !trimmed.is_empty() {
            raw_roots.push(PathBuf::from(trimmed));
        }
    }

    let managed_root = stt_root_dir();
    let mut seen_roots: HashSet<String> = HashSet::new();
    let mut roots: Vec<PathBuf> = Vec::new();
    for root in raw_roots {
        if !root.is_dir() || is_under_dir(&root, &managed_root) {
            continue;
        }
        let key = normalize_path_key(&root);
        if seen_roots.insert(key) {
            roots.push(root);
        }
    }

    fn walk(dir: &Path, depth: usize, managed_root: &Path, out: &mut Vec<DiscoveredLocalStt>) {
        if is_under_dir(dir, managed_root) {
            return;
        }
        if let Some(found) = detect_local_kind(dir) {
            out.push(found);
            return;
        }
        if depth >= 2 {
            return;
        }
        for sub in immediate_subdirs(dir) {
            walk(&sub, depth + 1, managed_root, out);
        }
    }

    let mut out = Vec::new();
    for root in &roots {
        walk(root, 0, &managed_root, &mut out);
    }

    let mut seen: HashSet<(String, String)> = HashSet::new();
    out.retain(|item| seen.insert((item.kind.clone(), normalize_path_key(Path::new(&item.dir)))));
    out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    out
}

fn platform_supported() -> bool {
    cfg!(all(target_os = "windows", target_arch = "x86_64"))
}

pub fn validate_engine_id(engine_id: &str) -> Result<(), String> {
    match engine_id {
        SENSEVOICE_ID | WHISPER_ID => Ok(()),
        _ => Err(format!("不支持的语音引擎: {}", engine_id)),
    }
}

pub fn github_candidate_urls(raw_url: &str, use_cn_mirror: bool) -> Vec<String> {
    let proxied = |prefix: &str| format!("{}{}", prefix, raw_url);
    if use_cn_mirror {
        vec![
            proxied("https://gh-proxy.com/"),
            proxied("https://ghfast.top/"),
            raw_url.to_string(),
        ]
    } else {
        vec![
            raw_url.to_string(),
            proxied("https://gh-proxy.com/"),
        ]
    }
}

fn find_file_by_names(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    for name in names {
        if let Some(found) = find_single_name(dir, name, 0) {
            return Some(found);
        }
    }
    None
}

fn find_single_name(dir: &Path, target: &str, depth: usize) -> Option<PathBuf> {
    if depth > 8 {
        return None;
    }
    let read_dir = fs::read_dir(dir).ok()?;
    let mut entries: Vec<fs::DirEntry> = read_dir.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());

    let mut subdirs = Vec::new();
    for entry in entries {
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_file() && entry.file_name().to_string_lossy().eq_ignore_ascii_case(target) {
            return Some(entry.path());
        }
        if ft.is_dir() {
            subdirs.push(entry.path());
        }
    }
    for sub in subdirs {
        if let Some(found) = find_single_name(&sub, target, depth + 1) {
            return Some(found);
        }
    }
    None
}

struct SenseVoiceFiles {
    exe: PathBuf,
    model: PathBuf,
    tokens: PathBuf,
}

struct WhisperFiles {
    exe: PathBuf,
    model: PathBuf,
}

fn find_sensevoice_files() -> Option<SenseVoiceFiles> {
    let dir = engine_dir(SENSEVOICE_ID);
    let exe_name = if cfg!(windows) {
        "sherpa-onnx-offline.exe"
    } else {
        "sherpa-onnx-offline"
    };
    Some(SenseVoiceFiles {
        exe: find_file_by_names(&dir, &[exe_name])?,
        model: find_file_by_names(&dir, &["model.int8.onnx"])?,
        tokens: find_file_by_names(&dir, &["tokens.txt"])?,
    })
}

fn find_whisper_files() -> Option<WhisperFiles> {
    let dir = engine_dir(WHISPER_ID);
    let exe_names: &[&str] = if cfg!(windows) {
        &["whisper-cli.exe", "main.exe"]
    } else {
        &["whisper-cli", "main"]
    };
    Some(WhisperFiles {
        exe: find_file_by_names(&dir, exe_names)?,
        model: find_file_by_names(&dir, &["ggml-small-q5_1.bin"])?,
    })
}

fn has_sensevoice_exe() -> bool {
    let dir = engine_dir(SENSEVOICE_ID);
    let exe_name = if cfg!(windows) {
        "sherpa-onnx-offline.exe"
    } else {
        "sherpa-onnx-offline"
    };
    find_file_by_names(&dir, &[exe_name]).is_some()
}

fn has_whisper_exe() -> bool {
    let dir = engine_dir(WHISPER_ID);
    let exe_names: &[&str] = if cfg!(windows) {
        &["whisper-cli.exe", "main.exe"]
    } else {
        &["whisper-cli", "main"]
    };
    find_file_by_names(&dir, exe_names).is_some()
}

pub fn remove_engine(engine_id: &str) -> Result<(), String> {
    validate_engine_id(engine_id)?;
    let dir = engine_dir(engine_id);
    if !dir.exists() {
        return Ok(());
    }
    fs::remove_dir_all(&dir).map_err(|e| format!("删除引擎目录失败: {}", e))
}

struct DownloadProgressCtx<'a> {
    on_event: &'a Channel<SttDownloadEvent>,
    message: String,
    base_bytes: u64,
    total_known_so_far: Option<u64>,
    base_fraction: f64,
    span_fraction: f64,
}

fn part_path_for(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

async fn download_file_from_mirrors(
    client: &reqwest::Client,
    urls: &[String],
    dest: &Path,
    cancel_flag: &Arc<AtomicBool>,
    progress: &DownloadProgressCtx<'_>,
) -> Result<(u64, Option<u64>), String> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("创建下载目录失败: {}", e))?;
    }
    let part_path = part_path_for(dest);
    let mut last_err = String::from("没有可用的下载源");

    for url in urls {
        if cancel_flag.load(Ordering::SeqCst) {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(CANCEL_MSG.to_string());
        }

        let resp = match client.get(url).send().await {
            Ok(resp) => resp,
            Err(e) => {
                last_err = format!("连接下载源失败: {}", e);
                continue;
            }
        };

        if !resp.status().is_success() {
            last_err = format!("下载源返回 HTTP {}", resp.status());
            continue;
        }

        let content_len = resp.content_length();
        if content_len.map(|len| len < MIN_DOWNLOAD_BYTES).unwrap_or(false) {
            last_err = "下载内容体积异常（可能为错误页），切换镜像".to_string();
            continue;
        }

        let mut file = match tokio::fs::File::create(&part_path).await {
            Ok(f) => f,
            Err(e) => {
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(format!("创建临时文件失败: {}", e));
            }
        };

        let mut resp = resp;
        let mut file_bytes = 0u64;
        let mut last_sent_bytes = 0u64;
        let mut last_sent_at = Instant::now() - Duration::from_millis(200);
        let mut cancelled = false;
        let mut stream_err: Option<String> = None;

        loop {
            if cancel_flag.load(Ordering::SeqCst) {
                cancelled = true;
                break;
            }

            let chunk_result =
                tokio::time::timeout(Duration::from_secs(30), resp.chunk()).await;
            let chunk = match chunk_result {
                Err(_) => {
                    stream_err = Some("下载超时（30 秒无数据）".to_string());
                    break;
                }
                Ok(Err(e)) => {
                    stream_err = Some(format!("读取下载流失败: {}", e));
                    break;
                }
                Ok(Ok(None)) => break,
                Ok(Ok(Some(bytes))) => bytes,
            };

            if let Err(e) = file.write_all(&chunk).await {
                stream_err = Some(format!("写入临时文件失败: {}", e));
                break;
            }
            file_bytes += chunk.len() as u64;

            let due_by_size = file_bytes.saturating_sub(last_sent_bytes) >= 128 * 1024;
            let due_by_time = last_sent_at.elapsed() >= Duration::from_millis(100);
            if due_by_size || due_by_time {
                let file_frac = match content_len {
                    Some(total) if total > 0 => (file_bytes as f64 / total as f64).min(1.0),
                    _ => 0.0,
                };
                let fraction =
                    (progress.base_fraction + file_frac * progress.span_fraction).min(0.999);
                let cumulative = progress.base_bytes + file_bytes;
                let total = progress
                    .total_known_so_far
                    .and_then(|base_total| content_len.map(|len| base_total + len));
                let _ = progress.on_event.send(SttDownloadEvent::Progress {
                    downloaded: cumulative,
                    total,
                    percent: (fraction * 100.0) as f32,
                    message: progress.message.clone(),
                });
                last_sent_bytes = file_bytes;
                last_sent_at = Instant::now();
            }
        }

        drop(file);

        if cancelled {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(CANCEL_MSG.to_string());
        }

        let length_mismatch = content_len.map(|l| l != file_bytes).unwrap_or(false);
        if stream_err.is_none()
            && !length_mismatch
            && file_bytes >= MIN_DOWNLOAD_BYTES
        {
            if dest.exists() {
                let _ = tokio::fs::remove_file(dest).await;
            }
            if let Err(e) = tokio::fs::rename(&part_path, dest).await {
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(format!("保存下载文件失败: {}", e));
            }
            let fraction = (progress.base_fraction + progress.span_fraction).min(0.999);
            let cumulative = progress.base_bytes + file_bytes;
            let total = progress
                .total_known_so_far
                .and_then(|base_total| content_len.map(|len| base_total + len));
            let _ = progress.on_event.send(SttDownloadEvent::Progress {
                downloaded: cumulative,
                total,
                percent: (fraction * 100.0) as f32,
                message: progress.message.clone(),
            });
            return Ok((file_bytes, content_len));
        }

        let _ = tokio::fs::remove_file(&part_path).await;
        last_err = stream_err.unwrap_or_else(|| {
            if length_mismatch {
                "下载文件大小与 Content-Length 不一致".to_string()
            } else {
                "下载内容体积异常（可能为 HTML 错误页）".to_string()
            }
        });
    }

    Err(format!("所有下载源均失败: {}", last_err))
}

fn safe_extract_path(dest: &Path, rel: &Path) -> Result<PathBuf, String> {
    let raw = rel.to_string_lossy().replace('\\', "/");
    if raw.starts_with('/')
        || raw.starts_with("//")
        || raw.as_bytes().get(1).map(|b| *b == b':').unwrap_or(false)
    {
        return Err(format!("拒绝绝对路径或非法盘符路径: {}", raw));
    }
    for seg in raw.split('/') {
        if seg == ".." {
            return Err(format!("检测到路径穿越，已终止解压: {}", raw));
        }
    }
    for comp in Path::new(&raw).components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            _ => return Err(format!("非法解压路径: {}", raw)),
        }
    }
    Ok(dest.join(Path::new(&raw)))
}

fn extract_zip(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = fs::File::open(archive_path).map_err(|e| format!("打开压缩包失败: {}", e))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("读取 zip 压缩包失败: {}", e))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取 zip 条目失败: {}", e))?;
        if (entry.unix_mode().unwrap_or(0) & 0o170000) == 0o120000 {
            return Err("zip 压缩包包含不安全的符号链接，已终止解压".to_string());
        }
        let target = safe_extract_path(dest_dir, Path::new(entry.name()))?;
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| format!("创建目录失败: {}", e))?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;
            }
            let mut out = fs::File::create(&target)
                .map_err(|e| format!("写入解压文件失败: {}", e))?;
            io::copy(&mut entry, &mut out).map_err(|e| format!("解压文件失败: {}", e))?;
        }
    }
    Ok(())
}

fn extract_tar_bz2(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = fs::File::open(archive_path).map_err(|e| format!("打开压缩包失败: {}", e))?;
    let decoder = bzip2_rs::DecoderReader::new(file);
    let mut archive = tar::Archive::new(decoder);

    let entries = archive
        .entries()
        .map_err(|e| format!("读取 tar 条目失败: {}", e))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("读取 tar 条目失败: {}", e))?;
        let entry_type = entry.header().entry_type();
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            return Err("压缩包包含不安全的链接条目，已终止解压".to_string());
        }
        let rel = entry
            .path()
            .map_err(|e| format!("读取压缩包路径失败: {}", e))?
            .into_owned();
        let target = safe_extract_path(dest_dir, &rel)?;
        if entry_type.is_dir() {
            fs::create_dir_all(&target).map_err(|e| format!("创建目录失败: {}", e))?;
        } else if entry_type.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;
            }
            entry
                .unpack(&target)
                .map_err(|e| format!("解压文件失败: {}", e))?;
        }
    }
    Ok(())
}

async fn extract_and_remove(archive_path: PathBuf, dest_dir: PathBuf) -> Result<(), String> {
    let path_for_err = archive_path.clone();
    tokio::task::spawn_blocking(move || {
        let name = path_for_err.to_string_lossy().to_lowercase();
        if name.ends_with(".zip") {
            extract_zip(&path_for_err, &dest_dir)
        } else if name.ends_with(".tar.bz2") || name.ends_with(".tbz2") {
            extract_tar_bz2(&path_for_err, &dest_dir)
        } else {
            Err("不支持的压缩包格式".to_string())
        }
    })
    .await
    .map_err(|e| format!("解压任务异常终止: {}", e))??;

    let _ = tokio::fs::remove_file(&archive_path).await;
    Ok(())
}

pub async fn install_engine(
    engine_id: &str,
    use_cn_mirror: bool,
    cancel_flag: Arc<AtomicBool>,
    on_event: Channel<SttDownloadEvent>,
) -> Result<SttScanResult, String> {
    validate_engine_id(engine_id)?;
    if !platform_supported() {
        return Err("当前平台暂不支持一键安装该离线语音引擎（仅支持 Windows x64）".to_string());
    }

    cancel_flag.store(false, Ordering::SeqCst);
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("初始化下载客户端失败: {}", e))?;

    let install_dir = engine_dir(engine_id);
    tokio::fs::create_dir_all(&install_dir)
        .await
        .map_err(|e| format!("创建安装目录失败: {}", e))?;

    if engine_id == SENSEVOICE_ID {
        let runtime_archive = install_dir.join("sherpa-runtime.tar.bz2");
        let model_archive = install_dir.join("sensevoice-model.tar.bz2");

        let _ = on_event.send(SttDownloadEvent::Stage("下载 SenseVoice 运行时".to_string()));
        let runtime_urls = github_candidate_urls(SENSEVOICE_RUNTIME_URL, use_cn_mirror);
        let (runtime_bytes, runtime_len) = download_file_from_mirrors(
            &client,
            &runtime_urls,
            &runtime_archive,
            &cancel_flag,
            &DownloadProgressCtx {
                on_event: &on_event,
                message: "正在下载 SenseVoice 运行时...".to_string(),
                base_bytes: 0,
                total_known_so_far: None,
                base_fraction: 0.0,
                span_fraction: 0.12,
            },
        )
        .await?;

        if cancel_flag.load(Ordering::SeqCst) {
            let _ = tokio::fs::remove_file(&runtime_archive).await;
            return Err(CANCEL_MSG.to_string());
        }

        let _ = on_event.send(SttDownloadEvent::Stage("下载 SenseVoice INT8 模型".to_string()));
        let model_urls = github_candidate_urls(SENSEVOICE_MODEL_URL, use_cn_mirror);
        download_file_from_mirrors(
            &client,
            &model_urls,
            &model_archive,
            &cancel_flag,
            &DownloadProgressCtx {
                on_event: &on_event,
                message: "正在下载 SenseVoice 模型...".to_string(),
                base_bytes: runtime_bytes,
                total_known_so_far: runtime_len,
                base_fraction: 0.12,
                span_fraction: 0.86,
            },
        )
        .await?;

        if cancel_flag.load(Ordering::SeqCst) {
            let _ = tokio::fs::remove_file(&runtime_archive).await;
            let _ = tokio::fs::remove_file(&model_archive).await;
            return Err(CANCEL_MSG.to_string());
        }

        let _ = on_event.send(SttDownloadEvent::Stage("解压 SenseVoice 引擎与模型".to_string()));
        extract_and_remove(runtime_archive, install_dir.clone()).await?;
        extract_and_remove(model_archive, install_dir.clone()).await?;

        if find_sensevoice_files().is_none() {
            return Err("安装完成但缺少必要文件（exe / model.int8.onnx / tokens.txt）".to_string());
        }
    } else {
        let runtime_archive = install_dir.join("whisper-runtime.zip");

        let _ = on_event.send(SttDownloadEvent::Stage("下载 whisper.cpp 运行时".to_string()));
        let runtime_urls = github_candidate_urls(WHISPER_RUNTIME_URL, use_cn_mirror);
        let (runtime_bytes, runtime_len) = download_file_from_mirrors(
            &client,
            &runtime_urls,
            &runtime_archive,
            &cancel_flag,
            &DownloadProgressCtx {
                on_event: &on_event,
                message: "正在下载 whisper.cpp 运行时...".to_string(),
                base_bytes: 0,
                total_known_so_far: None,
                base_fraction: 0.0,
                span_fraction: 0.06,
            },
        )
        .await?;

        if cancel_flag.load(Ordering::SeqCst) {
            let _ = tokio::fs::remove_file(&runtime_archive).await;
            return Err(CANCEL_MSG.to_string());
        }

        let model_dest = install_dir.join("models").join("ggml-small-q5_1.bin");
        let model_urls = if use_cn_mirror {
            vec![WHISPER_MODEL_MIRROR.to_string(), WHISPER_MODEL_HF.to_string()]
        } else {
            vec![WHISPER_MODEL_HF.to_string(), WHISPER_MODEL_MIRROR.to_string()]
        };
        let _ = on_event.send(SttDownloadEvent::Stage("下载 Whisper small-q5_1 模型".to_string()));
        download_file_from_mirrors(
            &client,
            &model_urls,
            &model_dest,
            &cancel_flag,
            &DownloadProgressCtx {
                on_event: &on_event,
                message: "正在下载 Whisper 模型...".to_string(),
                base_bytes: runtime_bytes,
                total_known_so_far: runtime_len,
                base_fraction: 0.06,
                span_fraction: 0.92,
            },
        )
        .await?;

        if cancel_flag.load(Ordering::SeqCst) {
            let _ = tokio::fs::remove_file(&runtime_archive).await;
            return Err(CANCEL_MSG.to_string());
        }

        let _ = on_event.send(SttDownloadEvent::Stage("解压 whisper.cpp 运行时".to_string()));
        extract_and_remove(runtime_archive, install_dir.clone()).await?;

        if find_whisper_files().is_none() {
            return Err("安装完成但缺少必要文件（whisper-cli.exe / ggml-small-q5_1.bin）".to_string());
        }
    }

    let _ = on_event.send(SttDownloadEvent::Done);
    Ok(scan_local_stt(&SttConfig::default()).await)
}

fn origin_string(url_str: &str) -> Option<String> {
    let u = reqwest::Url::parse(url_str.trim()).ok()?;
    Some(u.origin().ascii_serialization())
}

fn endpoint_key(url_str: &str) -> Option<String> {
    let u = reqwest::Url::parse(url_str.trim()).ok()?;
    let host = u.host_str()?.to_lowercase();
    let host = match host.as_str() {
        "localhost" | "::1" | "[::1]" => "127.0.0.1".to_string(),
        other => other.to_string(),
    };
    let port = u.port_or_known_default()?;
    Some(format!("{}:{}", host, port))
}

fn port_of(url_str: &str) -> Option<u16> {
    reqwest::Url::parse(url_str)
        .ok()
        .and_then(|u| u.port_or_known_default())
}

fn is_loopback_url(base_url: &str) -> bool {
    reqwest::Url::parse(base_url.trim())
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        .map(|h| matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]"))
        .unwrap_or(false)
}

fn is_stt_model_id(id: &str) -> bool {
    let lower = id.to_lowercase();
    const KEYWORDS: &[&str] = &[
        "whisper",
        "faster-whisper",
        "sensevoice",
        "paraformer",
        "funasr",
        "stt",
        "asr",
    ];
    KEYWORDS.iter().any(|kw| lower.contains(kw))
}

async fn probe_openai_stt_bases(
    client: &reqwest::Client,
    bases: &[String],
    label: &str,
) -> Option<DiscoveredSttService> {
    for base in bases {
        let clean = base.trim_end_matches('/');
        if clean.is_empty() {
            continue;
        }
        let url = format!("{}/models", clean);
        let resp = match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        let json: serde_json::Value = match resp.json().await {
            Ok(j) => j,
            Err(_) => continue,
        };
        if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
            for item in arr {
                if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                    if is_stt_model_id(id) {
                        return Some(DiscoveredSttService {
                            label: label.to_string(),
                            base_url: clean.to_string(),
                            model: id.to_string(),
                            api_type: "openai-compat".to_string(),
                        });
                    }
                }
            }
        }
    }
    None
}

async fn probe_whisper_native(
    client: &reqwest::Client,
    origin: &str,
) -> Option<DiscoveredSttService> {
    for path in ["/health", "/"] {
        let url = format!("{}{}", origin.trim_end_matches('/'), path);
        let resp = match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        let body = match resp.text().await {
            Ok(t) => t.to_lowercase(),
            Err(_) => continue,
        };
        if body.contains("whisper") {
            let origin_clean = origin.trim_end_matches('/');
            let label = match port_of(origin_clean) {
                Some(port) => format!("whisper.cpp Server ({})", port),
                None => "whisper.cpp Server".to_string(),
            };
            return Some(DiscoveredSttService {
                label,
                base_url: format!("{}/inference", origin_clean),
                model: "whisper".to_string(),
                api_type: "whisper-server".to_string(),
            });
        }
    }
    None
}

pub async fn scan_local_stt(stt_cfg: &SttConfig) -> SttScanResult {
    let root = stt_root_dir();
    let sensevoice_ready = find_sensevoice_files().is_some();
    let whisper_ready = find_whisper_files().is_some();
    let discovered_local_engines = scan_local_disk_stt(&stt_cfg.scan_dirs);

    let managed_engines = vec![
        ManagedSttEngine {
            id: SENSEVOICE_ID.to_string(),
            name: "SenseVoiceSmall (INT8)".to_string(),
            description: "默认推荐 · 中英混合/粤日韩 · 普通纯 CPU 秒出字".to_string(),
            size_label: "约 189 MB".to_string(),
            recommended: true,
            installed: sensevoice_ready || has_sensevoice_exe(),
            ready: sensevoice_ready,
            install_dir: root.join(SENSEVOICE_ID).to_string_lossy().to_string(),
            platform_supported: platform_supported(),
        },
        ManagedSttEngine {
            id: WHISPER_ID.to_string(),
            name: "whisper.cpp (small-q5_1)".to_string(),
            description: "多语种备选 · 支持 99 种语言 · 普通 CPU 可运行".to_string(),
            size_label: "约 199 MB".to_string(),
            recommended: false,
            installed: whisper_ready || has_whisper_exe(),
            ready: whisper_ready,
            install_dir: root.join(WHISPER_ID).to_string_lossy().to_string(),
            platform_supported: platform_supported(),
        },
    ];

    let client = match reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_millis(700))
        .timeout(Duration::from_millis(1200))
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return SttScanResult {
                managed_engines,
                detected_services: Vec::new(),
                discovered_local_engines,
            }
        }
    };

    // (origin, extra openai bases)
    let mut targets: Vec<(String, Vec<String>)> = Vec::new();
    let mut seen_origins: HashSet<String> = HashSet::new();

    for port in [8000u16, 8080, 8178, 9000, 8088] {
        let origin = format!("http://127.0.0.1:{}", port);
        if let Some(key) = endpoint_key(&origin) {
            if seen_origins.insert(key) {
                targets.push((origin.clone(), vec![format!("{}/v1", origin)]));
            }
        }
    }

    let custom_base = stt_cfg.base_url.trim().trim_end_matches('/');
    if !custom_base.is_empty() {
        if let (Some(origin), Some(key)) = (origin_string(custom_base), endpoint_key(custom_base)) {
            if let Some(existing) = targets
                .iter_mut()
                .find(|(existing_origin, _)| endpoint_key(existing_origin).as_deref() == Some(key.as_str()))
            {
                existing.1.insert(0, custom_base.to_string());
            } else {
                seen_origins.insert(key);
                targets.push((origin, vec![custom_base.to_string()]));
            }
        }
    }

    let probes = targets.into_iter().map(|(origin, mut bases)| {
        let client = client.clone();
        async move {
            if !bases.iter().any(|b| b.trim_end_matches('/') == origin.trim_end_matches('/')) {
                bases.push(origin.clone());
            }
            let mut dedup = HashSet::new();
            bases.retain(|b| dedup.insert(b.trim_end_matches('/').to_lowercase()));

            let label = match port_of(&origin) {
                Some(port) => format!("本地语音服务 ({})", port),
                None => "本地语音服务".to_string(),
            };
            let (openai_svc, whisper_svc) = tokio::join!(
                probe_openai_stt_bases(&client, &bases, &label),
                probe_whisper_native(&client, &origin)
            );
            (openai_svc, whisper_svc)
        }
    });

    let results = futures_util::future::join_all(probes).await;
    let mut detected_services = Vec::new();
    let mut seen_bases: HashSet<String> = HashSet::new();
    for (openai_svc, whisper_svc) in results {
        for svc in [openai_svc, whisper_svc].into_iter().flatten() {
            if seen_bases.insert(format!("{}:{}", svc.api_type, svc.base_url)) {
                detected_services.push(svc);
            }
        }
    }

    let qwen_health = client.get("http://127.0.0.1:18091/health").send().await;
    if let Ok(resp) = qwen_health {
        if resp.status().as_u16() == 200 {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if json.get("status").is_some() {
                    let svc = DiscoveredSttService {
                        label: "Qwen3-ASR 本地服务 (18091)".to_string(),
                        base_url: "http://127.0.0.1:18091/transcribe".to_string(),
                        model: "qwen3-asr".to_string(),
                        api_type: "qwen3-asr-http".to_string(),
                    };
                    if seen_bases.insert(format!("{}:{}", svc.api_type, svc.base_url)) {
                        detected_services.push(svc);
                    }
                }
            }
        }
    }

    SttScanResult {
        managed_engines,
        detected_services,
        discovered_local_engines,
    }
}

fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<|") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        match after_open.find("|>") {
            Some(end) => {
                rest = &after_open[end + 2..];
            }
            None => {
                out.push_str(&rest[start..]);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

fn parse_sensevoice_output(output: &str) -> String {
    for line in output.lines().rev() {
        let trimmed = line.trim();
        if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
            if end > start {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&trimmed[start..=end]) {
                    if let Some(text) = val.get("text").and_then(|t| t.as_str()) {
                        return strip_tags(text).trim().to_string();
                    }
                }
            }
        }
    }
    output
        .lines()
        .rev()
        .map(|line| strip_tags(line).trim().to_string())
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

fn default_threads() -> usize {
    (std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        / 2)
    .clamp(1, 4)
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_temp_base() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "prompt-booster-stt-{}-{}-{}",
        std::process::id(),
        nanos,
        seq
    ))
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_owned();
    os.push(suffix);
    PathBuf::from(os)
}

fn prefixed_arg(prefix: &str, path: &Path) -> OsString {
    let mut os = OsString::from(prefix);
    os.push(path.as_os_str());
    os
}

fn tail_snippet(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    let start = chars.len().saturating_sub(max_chars);
    chars[start..].iter().collect()
}

async fn transcribe_sensevoice(wav_bytes: &[u8], stt: &SttConfig) -> Result<String, String> {
    let files = find_sensevoice_files().ok_or_else(|| {
        "SenseVoice 本地引擎未就绪，请先前往「设置 → 语音转文字」下载".to_string()
    })?;
    transcribe_sensevoice_with_files(wav_bytes, stt, files).await
}

async fn transcribe_sensevoice_with_files(
    wav_bytes: &[u8],
    stt: &SttConfig,
    files: SenseVoiceFiles,
) -> Result<String, String> {
    let lang = stt.language.trim().to_string();
    let threads = default_threads();
    let wav_bytes = wav_bytes.to_vec();

    tokio::task::spawn_blocking(move || {
        let base = unique_temp_base();
        let wav_path = append_suffix(&base, ".wav");
        let result = (|| {
            fs::write(&wav_path, &wav_bytes)
                .map_err(|e| format!("写入临时音频失败: {}", e))?;
            let exe_dir = files.exe.parent().unwrap_or(Path::new("."));
            let mut cmd = Command::new(&files.exe);
            cmd.current_dir(exe_dir)
                .arg(prefixed_arg("--tokens=", &files.tokens))
                .arg(prefixed_arg("--sense-voice-model=", &files.model))
                .arg("--sense-voice-use-itn=1")
                .arg(format!("--num-threads={}", threads))
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if lang != "auto" && (lang == "zh" || lang == "en") {
                cmd.arg(format!("--sense-voice-language={}", lang));
            }
            cmd.arg(&wav_path);

            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }

            let output = cmd
                .output()
                .map_err(|e| format!("启动 SenseVoice 失败: {}", e))?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let combined = format!("{}\n{}", stdout, stderr);
            let text = parse_sensevoice_output(&combined);
            if text.is_empty() && !output.status.success() {
                return Err(format!(
                    "SenseVoice 转写失败: {}",
                    tail_snippet(stderr.trim(), 300)
                ));
            }
            if text.is_empty() {
                return Err("SenseVoice 未识别到有效语音文本".to_string());
            }
            Ok(text)
        })();
        let _ = fs::remove_file(&wav_path);
        result
    })
    .await
    .map_err(|e| format!("SenseVoice 任务异常终止: {}", e))?
}

async fn transcribe_whisper(wav_bytes: &[u8], stt: &SttConfig) -> Result<String, String> {
    let files = find_whisper_files().ok_or_else(|| {
        "whisper.cpp 本地引擎未就绪，请先前往「设置 → 语音转文字」下载".to_string()
    })?;
    transcribe_whisper_with_files(wav_bytes, stt, files).await
}

async fn transcribe_whisper_with_files(
    wav_bytes: &[u8],
    stt: &SttConfig,
    files: WhisperFiles,
) -> Result<String, String> {
    let lang = match stt.language.trim() {
        "zh" => "zh".to_string(),
        "en" => "en".to_string(),
        _ => "auto".to_string(),
    };
    let threads = default_threads();
    let wav_bytes = wav_bytes.to_vec();

    tokio::task::spawn_blocking(move || {
        let base = unique_temp_base();
        let wav_path = append_suffix(&base, ".wav");
        let txt_path = append_suffix(&base, ".txt");
        let result = (|| {
            fs::write(&wav_path, &wav_bytes)
                .map_err(|e| format!("写入临时音频失败: {}", e))?;
            let exe_dir = files.exe.parent().unwrap_or(Path::new("."));
            let mut cmd = Command::new(&files.exe);
            cmd.current_dir(exe_dir)
                .arg("-m")
                .arg(&files.model)
                .arg("-f")
                .arg(&wav_path)
                .arg("-l")
                .arg(&lang)
                .arg("-nt")
                .arg("-np")
                .arg("-t")
                .arg(threads.to_string())
                .arg("-otxt")
                .arg("-of")
                .arg(&base)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }

            let output = cmd
                .output()
                .map_err(|e| format!("启动 whisper-cli 失败: {}", e))?;
            let text = fs::read_to_string(&txt_path).ok();
            match text {
                Some(t) if !t.trim().is_empty() => Ok(t.trim().to_string()),
                _ => {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    Err(format!(
                        "whisper.cpp 转写失败: {}",
                        tail_snippet(stderr.trim(), 300)
                    ))
                }
            }
        })();
        let _ = fs::remove_file(&wav_path);
        let _ = fs::remove_file(&txt_path);
        result
    })
    .await
    .map_err(|e| format!("whisper.cpp 任务异常终止: {}", e))?
}

async fn transcribe_funasr_gguf(wav_bytes: &[u8], dir: &Path) -> Result<String, String> {
    let dir = dir.to_path_buf();
    let wav_bytes = wav_bytes.to_vec();
    tokio::task::spawn_blocking(move || {
        let exe = find_funasr_exe(&dir).ok_or_else(|| {
            format!(
                "在 {} 未找到 llama-funasr-sensevoice 可执行文件（目录或 runtime/ 下）",
                dir.display()
            )
        })?;
        let model = find_funasr_model(&dir).ok_or_else(|| {
            format!(
                "在 {} 未找到 sensevoice *.gguf 模型文件（目录或 models/ 下）",
                dir.display()
            )
        })?;
        let vad = find_funasr_vad(&dir);

        let wav_path = append_suffix(&unique_temp_base(), ".wav");
        fs::write(&wav_path, &wav_bytes)
            .map_err(|e| format!("写入临时音频失败: {}", e))?;

        let result = (|| {
            let exe_dir = exe.parent().unwrap_or(Path::new("."));
            let mut cmd = Command::new(&exe);
            cmd.current_dir(exe_dir)
                .arg("-m")
                .arg(&model)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if let Some(vad_path) = &vad {
                cmd.arg("--vad").arg(vad_path);
            }
            cmd.arg("-a").arg(&wav_path);

            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }

            let output = cmd
                .output()
                .map_err(|e| format!("启动 FunASR GGUF 失败: {}", e))?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let text = strip_tags(&stdout).trim().to_string();
            if text.is_empty() {
                let err_trim = stderr.trim();
                if !err_trim.is_empty() {
                    return Err(format!("FunASR GGUF 转写失败: {}", tail_snippet(err_trim, 300)));
                }
                return Err("FunASR GGUF 未识别到有效语音文本".to_string());
            }
            Ok(text)
        })();
        let _ = fs::remove_file(&wav_path);
        result
    })
    .await
    .map_err(|e| format!("FunASR GGUF 任务异常终止: {}", e))?
}

enum QwenHealth {
    Ready,
    Starting,
    Down,
}

async fn probe_qwen_health(client: &reqwest::Client) -> QwenHealth {
    match client
        .get("http://127.0.0.1:18091/health")
        .timeout(Duration::from_millis(1500))
        .send()
        .await
    {
        Ok(resp) => {
            let ok = resp.status().is_success();
            let status = resp
                .json::<serde_json::Value>()
                .await
                .ok()
                .and_then(|v| v.get("status").and_then(|s| s.as_str()).map(|s| s.to_string()));
            if ok && status.as_deref() == Some("ready") {
                QwenHealth::Ready
            } else {
                QwenHealth::Starting
            }
        }
        Err(_) => QwenHealth::Down,
    }
}

async fn transcribe_qwen3_asr(
    wav_bytes: &[u8],
    dir: &Path,
    language: &str,
) -> Result<String, String> {
    let dir = dir.to_path_buf();
    if !dir.join("asr_server.py").is_file() {
        return Err(format!(
            "Qwen3-ASR 目录无效：{} 下未找到 asr_server.py",
            dir.display()
        ));
    }

    let client = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_millis(1500))
        .build()
        .map_err(|e| format!("初始化 Qwen3-ASR 客户端失败: {}", e))?;

    let need_spawn = matches!(probe_qwen_health(&client).await, QwenHealth::Down);
    if need_spawn {
        let python = find_qwen_python(&dir).ok_or_else(|| {
            "未找到 Qwen3-ASR 虚拟环境 Python（venv/Scripts/pythonw.exe）".to_string()
        })?;
        let mut cmd = Command::new(&python);
        cmd.arg(dir.join("asr_server.py"))
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000 | 0x00000200);
        }
        cmd.spawn()
            .map_err(|e| format!("启动 Qwen3-ASR 本地服务失败: {}", e))?;
    }

    let deadline = Instant::now() + Duration::from_secs(65);
    loop {
        if matches!(probe_qwen_health(&client).await, QwenHealth::Ready) {
            break;
        }
        if Instant::now() >= deadline {
            return Err("Qwen3-ASR 本地服务等待就绪超时（65 秒）".to_string());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    let lang = language.trim();
    let url = if lang == "zh" || lang == "en" {
        format!("http://127.0.0.1:18091/transcribe?language={}", lang)
    } else {
        "http://127.0.0.1:18091/transcribe".to_string()
    };

    let resp = client
        .post(&url)
        .header("Content-Type", "application/octet-stream")
        .header("X-Filename", "audio.wav")
        .body(wav_bytes.to_vec())
        .timeout(Duration::from_secs(120))
        .send()
        .await
        .map_err(|e| format!("请求 Qwen3-ASR 转写失败: {}", e))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| format!("读取 Qwen3-ASR 响应失败: {}", e))?;
    if !status.is_success() {
        return Err(format!(
            "Qwen3-ASR 服务返回 HTTP {}: {}",
            status,
            tail_snippet(body.trim(), 300)
        ));
    }
    let json: serde_json::Value = serde_json::from_str(&body)
        .map_err(|e| format!("解析 Qwen3-ASR 响应失败: {}", e))?;
    let text = json
        .get("text")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return Err("Qwen3-ASR 未识别到有效语音文本".to_string());
    }
    Ok(text)
}

async fn transcribe_discovered_local(
    wav_bytes: &[u8],
    stt: &SttConfig,
    dir_str: &str,
    kind_str: &str,
) -> Result<String, String> {
    let trimmed_dir = dir_str.trim();
    if trimmed_dir.is_empty() {
        return Err(
            "未配置本地语音模型目录，请前往「设置 → 语音转文字」扫描并选择本机模型".to_string(),
        );
    }
    let dir = PathBuf::from(trimmed_dir);
    if !dir.is_dir() {
        return Err(format!("本地语音模型目录不存在: {}", trimmed_dir));
    }

    let kind = if kind_str.trim().is_empty() {
        detect_local_kind(&dir)
            .map(|d| d.kind)
            .ok_or_else(|| {
                format!("未能自动识别该目录的语音引擎类型: {}", trimmed_dir)
            })?
    } else {
        kind_str.trim().to_string()
    };

    match kind.as_str() {
        "funasr-gguf" => transcribe_funasr_gguf(wav_bytes, &dir).await,
        "qwen3-asr" => transcribe_qwen3_asr(wav_bytes, &dir, &stt.language).await,
        "sherpa-onnx" => {
            let files = find_sherpa_files_in_dir(&dir).ok_or_else(|| {
                format!(
                    "在 {} 未找到完整的 sherpa-onnx 文件（exe / *.onnx / tokens.txt）",
                    trimmed_dir
                )
            })?;
            transcribe_sensevoice_with_files(wav_bytes, stt, files).await
        }
        "whisper-cpp" => {
            let files = find_whisper_files_in_dir(&dir).ok_or_else(|| {
                format!(
                    "在 {} 未找到完整的 whisper.cpp 文件（whisper-cli / ggml-*.bin）",
                    trimmed_dir
                )
            })?;
            transcribe_whisper_with_files(wav_bytes, stt, files).await
        }
        other => Err(format!("不支持的本地语音引擎类型: {}", other)),
    }
}

async fn transcribe_openai_compat(
    wav_bytes: &[u8],
    stt: &SttConfig,
    override_base_url: Option<&str>,
    override_model: Option<&str>,
) -> Result<String, String> {
    let base = override_base_url.unwrap_or(&stt.base_url).trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("语音服务地址为空，请先在「设置 → 语音转文字」中配置".to_string());
    }

    if base.ends_with("/transcribe") {
        let mut builder = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(120));
        if is_loopback_url(base) {
            builder = builder.no_proxy();
        }
        let client = builder.build().map_err(|e| format!("初始化请求客户端失败: {}", e))?;
        let resp = client
            .post(base)
            .header("Content-Type", "application/octet-stream")
            .header("X-Filename", "audio.wav")
            .body(wav_bytes.to_vec())
            .send()
            .await
            .map_err(|e| format!("请求语音服务失败: {}", e))?;
        let status = resp.status();
        let body = resp
            .text()
            .await
            .map_err(|e| format!("读取语音服务响应失败: {}", e))?;
        if !status.is_success() {
            return Err(format!(
                "语音服务返回 HTTP {}: {}",
                status,
                tail_snippet(body.trim(), 300)
            ));
        }
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) {
            if let Some(text) = json.get("text").and_then(|t| t.as_str()) {
                return Ok(text.trim().to_string());
            }
        }
        return Ok(body.trim().to_string());
    }

    let url = if base.ends_with("/inference") {
        base.to_string()
    } else {
        format!("{}/audio/transcriptions", base)
    };

    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60));
    if is_loopback_url(base) {
        builder = builder.no_proxy();
    }
    let client = builder.build().map_err(|e| format!("初始化请求客户端失败: {}", e))?;

    let file_part = reqwest::multipart::Part::bytes(wav_bytes.to_vec())
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .map_err(|e| format!("构造音频表单失败: {}", e))?;
    let model = override_model
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            if stt.model.trim().is_empty() {
                None
            } else {
                Some(stt.model.trim().to_string())
            }
        })
        .unwrap_or_else(|| "whisper-1".to_string());

    let mut form = reqwest::multipart::Form::new()
        .part("file", file_part)
        .text("model", model);
    if stt.language != "auto" && !stt.language.trim().is_empty() {
        form = form.text("language", stt.language.trim().to_string());
    }

    let mut req = client.post(&url).multipart(form);
    if !stt.api_key.trim().is_empty() {
        req = req.bearer_auth(stt.api_key.trim());
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("请求语音服务失败: {}", e))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| format!("读取语音服务响应失败: {}", e))?;
    if !status.is_success() {
        return Err(format!("语音服务返回 HTTP {}: {}", status, tail_snippet(body.trim(), 300)));
    }

    if let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) {
        if let Some(text) = json.get("text").and_then(|t| t.as_str()) {
            return Ok(strip_tags(text).trim().to_string());
        }
    }
    Ok(body.trim().to_string())
}

async fn detect_service_for_base(base_url: &str) -> Option<DiscoveredSttService> {
    let clean = base_url.trim().trim_end_matches('/');
    if clean.is_empty() {
        return None;
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_millis(700))
        .timeout(Duration::from_millis(1200))
        .build()
        .ok()?;

    let mut bases = vec![clean.to_string()];
    if !clean.ends_with("/v1") {
        bases.push(format!("{}/v1", clean));
    }
    if let Some(svc) = probe_openai_stt_bases(&client, &bases, "本地语音服务").await {
        return Some(svc);
    }
    if let Some(origin) = origin_string(clean) {
        if let Some(mut svc) = probe_whisper_native(&client, &origin).await {
            svc.label = "本地 whisper.cpp 服务".to_string();
            return Some(svc);
        }
    }
    None
}

pub async fn transcribe_audio(
    wav_base64: &str,
    config: &ModelConfig,
) -> Result<String, String> {
    let trimmed = wav_base64.trim();
    let payload = if let Some(rest) = trimmed.strip_prefix("data:") {
        rest.split_once(',').map(|(_, b)| b).unwrap_or(rest)
    } else {
        trimmed
    };
    let clean_b64: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    let wav_bytes = base64::engine::general_purpose::STANDARD
        .decode(clean_b64.as_bytes())
        .map_err(|e| format!("音频 Base64 解码失败: {}", e))?;

    if wav_bytes.is_empty() {
        return Err("音频数据为空".to_string());
    }
    if wav_bytes.len() > MAX_AUDIO_BYTES {
        return Err("音频过大，最大支持 25 MB".to_string());
    }

    match config.stt.engine.as_str() {
        "sensevoice-local" => transcribe_sensevoice(&wav_bytes, &config.stt).await,
        "whisper-local" => transcribe_whisper(&wav_bytes, &config.stt).await,
        "local-discovered" => {
            transcribe_discovered_local(
                &wav_bytes,
                &config.stt,
                &config.stt.local_dir,
                &config.stt.local_kind,
            )
            .await
        }
        "openai-compat" | "qwen3-asr-http" => {
            transcribe_openai_compat(&wav_bytes, &config.stt, None, None).await
        }
        "auto" => {
            let local_dir = config.stt.local_dir.trim();
            if !local_dir.is_empty() && Path::new(local_dir).is_dir() {
                return transcribe_discovered_local(
                    &wav_bytes,
                    &config.stt,
                    local_dir,
                    &config.stt.local_kind,
                )
                .await;
            }
            if find_sensevoice_files().is_some() {
                return transcribe_sensevoice(&wav_bytes, &config.stt).await;
            }
            if find_whisper_files().is_some() {
                return transcribe_whisper(&wav_bytes, &config.stt).await;
            }

            let scan_dirs = config.stt.scan_dirs.clone();
            let found = tokio::task::spawn_blocking(move || scan_local_disk_stt(&scan_dirs))
                .await
                .unwrap_or_default();
            for kind in ["qwen3-asr", "funasr-gguf", "sherpa-onnx", "whisper-cpp"] {
                if let Some(item) = found.iter().find(|d| d.kind == kind) {
                    return transcribe_discovered_local(
                        &wav_bytes,
                        &config.stt,
                        &item.dir,
                        &item.kind,
                    )
                    .await;
                }
            }

            if let Some(svc) = detect_service_for_base(&config.stt.base_url).await {
                return transcribe_openai_compat(
                    &wav_bytes,
                    &config.stt,
                    Some(&svc.base_url),
                    Some(&svc.model),
                )
                .await;
            }
            if config
                .stt
                .base_url
                .trim()
                .trim_end_matches('/')
                .ends_with("/transcribe")
            {
                if let Ok(text) =
                    transcribe_openai_compat(&wav_bytes, &config.stt, None, None).await
                {
                    return Ok(text);
                }
            }
            Err(AUTO_UNAVAILABLE_MSG.to_string())
        }
        other => Err(format!("不支持的语音识别引擎: {}", other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_sensevoice_output_json_and_tags() {
        let output = "some log line\n{\"text\":\"<|zh|><|NEUTRAL|><|Speech|><|withitn|>你好世界\", \"lang\":\"zh\"}\n";
        assert_eq!(parse_sensevoice_output(output), "你好世界");

        let english = "{\"text\":\"<|en|><|NEUTRAL|><|Speech|><|withitn|>Hello world\"}";
        assert_eq!(parse_sensevoice_output(english), "Hello world");
    }

    #[test]
    fn test_parse_sensevoice_output_non_json_fallback() {
        assert_eq!(
            parse_sensevoice_output("<|zh|><|Speech|>纯文本识别结果\n"),
            "纯文本识别结果"
        );
        assert_eq!(parse_sensevoice_output("plain fallback text"), "plain fallback text");
        assert_eq!(parse_sensevoice_output(""), "");
    }

    #[test]
    fn test_github_candidate_urls() {
        let raw = "https://github.com/k2-fsa/example.tar.bz2";
        assert_eq!(
            github_candidate_urls(raw, true),
            vec![
                "https://gh-proxy.com/https://github.com/k2-fsa/example.tar.bz2",
                "https://ghfast.top/https://github.com/k2-fsa/example.tar.bz2",
                "https://github.com/k2-fsa/example.tar.bz2",
            ]
        );
        assert_eq!(
            github_candidate_urls(raw, false),
            vec![
                "https://github.com/k2-fsa/example.tar.bz2",
                "https://gh-proxy.com/https://github.com/k2-fsa/example.tar.bz2",
            ]
        );
    }

    #[test]
    fn test_strip_tags() {
        assert_eq!(
            strip_tags("<|zh|><|NEUTRAL|><|Speech|><|withitn|>你好"),
            "你好"
        );
        assert_eq!(strip_tags("前<|a|>中<|b|>后"), "前中后");
        assert_eq!(strip_tags("没有标签"), "没有标签");
    }

    #[test]
    fn test_is_stt_model_id() {
        assert!(is_stt_model_id("whisper-1"));
        assert!(is_stt_model_id("faster-whisper-large-v3"));
        assert!(is_stt_model_id("SenseVoiceSmall"));
        assert!(is_stt_model_id("paraformer-zh"));
        assert!(is_stt_model_id("FunASR-2pass"));
        assert!(is_stt_model_id("local-stt-model"));
        assert!(is_stt_model_id("my-ASR-server"));

        assert!(!is_stt_model_id("qwen3.5-9b:8k"));
        assert!(!is_stt_model_id("deepseek-chat"));
        assert!(!is_stt_model_id("gpt-4o-mini"));
    }

    #[test]
    fn test_validate_engine_id() {
        assert!(validate_engine_id("sensevoice-local").is_ok());
        assert!(validate_engine_id("whisper-local").is_ok());
        assert!(validate_engine_id("../evil").is_err());
        assert!(validate_engine_id("sensevoice-local/sub").is_err());
        assert!(validate_engine_id("").is_err());
        assert!(validate_engine_id("other").is_err());
    }

    #[test]
    fn test_scan_local_disk_stt_discovers_funasr_and_qwen3() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_root = std::env::temp_dir().join(format!(
            "pb-stt-disk-scan-test-{}-{}",
            std::process::id(),
            nanos
        ));
        let _ = fs::remove_dir_all(&temp_root);

        let funasr_dir = temp_root.join("sensevoice-small");
        fs::create_dir_all(funasr_dir.join("runtime")).unwrap();
        fs::create_dir_all(funasr_dir.join("models")).unwrap();
        fs::write(funasr_dir.join("runtime").join(funasr_exe_name()), b"fake exe").unwrap();
        fs::write(
            funasr_dir.join("models/sensevoice-small-f16.gguf"),
            b"fake gguf model",
        )
        .unwrap();
        fs::write(funasr_dir.join("models/fsmn-vad.gguf"), b"fake vad").unwrap();

        let qwen_dir = temp_root.join("group").join("qwen3-asr-local");
        fs::create_dir_all(qwen_dir.join("venv/Scripts")).unwrap();
        fs::create_dir_all(qwen_dir.join("model")).unwrap();
        fs::write(qwen_dir.join("asr_server.py"), b"# fake server").unwrap();
        fs::write(qwen_dir.join("venv/Scripts/pythonw.exe"), b"fake python").unwrap();

        let extra = vec![temp_root.to_string_lossy().to_string()];
        let found = scan_local_disk_stt(&extra);

        let temp_key_prefix = format!("{}\\", normalize_path_key(&temp_root));
        let in_temp: Vec<&DiscoveredLocalStt> = found
            .iter()
            .filter(|d| {
                let key = normalize_path_key(Path::new(&d.dir));
                key.starts_with(&temp_key_prefix)
            })
            .collect();

        let cleanup = fs::remove_dir_all(&temp_root);
        assert!(cleanup.is_ok(), "清理临时目录失败: {:?}", cleanup);

        assert_eq!(in_temp.len(), 2, "应恰好发现 2 个本机引擎: {:?}", in_temp);
        let ids: HashSet<&str> = in_temp.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids.len(), 2, "发现的 id 不应重复");

        let funasr = in_temp
            .iter()
            .find(|d| d.kind == "funasr-gguf")
            .expect("应发现 funasr-gguf");
        assert_eq!(funasr.name, "SenseVoice-Small (FunASR GGUF)");
        assert!(funasr.detail.contains("含 VAD"));
        assert!(funasr.detail.contains("sensevoice-small-f16.gguf"));

        let qwen = in_temp
            .iter()
            .find(|d| d.kind == "qwen3-asr")
            .expect("应发现 qwen3-asr");
        assert_eq!(qwen.name, "Qwen3-ASR-0.6B (本机部署)");
        assert_eq!(
            qwen.detail,
            "本地按需唤醒服务 (127.0.0.1:18091) · 纯 CPU 带标点"
        );
    }
}
