use crate::config::ModelConfig;
use futures_util::StreamExt;
use serde::Serialize;
use std::time::Duration;
use tauri::ipc::Channel;
use tokio::sync::watch;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "event", content = "data")]
pub enum StreamEvent {
    Delta(String),
    Done,
    Error(String),
}

pub fn is_ollama_endpoint(base_url: &str) -> bool {
    let lower = base_url.to_ascii_lowercase();
    lower.contains("11434") || lower.contains("ollama")
}

pub fn is_loopback_endpoint(base_url: &str) -> bool {
    let trimmed = base_url.trim();
    let without_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    let authority = without_scheme.split('/').next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = if host_port.starts_with('[') {
        host_port
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1" | "0.0.0.0"
    )
}

fn build_http_client(base_url: &str, total_timeout_secs: Option<u64>) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder().connect_timeout(Duration::from_secs(3));
    if let Some(secs) = total_timeout_secs {
        builder = builder.timeout(Duration::from_secs(secs));
    }
    if is_loopback_endpoint(base_url) {
        builder = builder.no_proxy();
    }
    builder.build().map_err(|e| e.to_string())
}

/// 轻量级流式 `<think>...</think>` 过滤器，支持跨 chunk 边界标签检测。
#[derive(Debug, Default)]
pub struct ThinkTagFilter {
    pending: String,
    in_think: bool,
    emitted_any: bool,
    enabled: bool,
}

impl ThinkTagFilter {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Default::default()
        }
    }

    pub fn push(&mut self, chunk: &str) -> Option<String> {
        if !self.enabled {
            return if chunk.is_empty() {
                None
            } else {
                Some(chunk.to_string())
            };
        }

        self.pending.push_str(chunk);
        let mut out = String::new();

        loop {
            if self.in_think {
                if let Some(end_idx) = self.pending.find("</think>") {
                    self.pending.drain(..end_idx + "</think>".len());
                    self.in_think = false;
                } else {
                    // 保留最多 7 个字节用于匹配跨 chunk 的 `</think>` 尾部
                    let keep = self.pending.len().min(7);
                    let mut cut = self.pending.len() - keep;
                    while cut > 0 && !self.pending.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    self.pending.drain(..cut);
                    break;
                }
            } else if let Some(start_idx) = self.pending.find("<think>") {
                Self::append_output(&mut self.emitted_any, &mut out, &self.pending[..start_idx]);
                self.pending.drain(..start_idx + "<think>".len());
                self.in_think = true;
            } else {
                // 检查末尾是否存在 `<think>` 的前缀
                let suffix_keep = trailing_tag_prefix_len(&self.pending, "<think>");
                let flush_len = self.pending.len() - suffix_keep;
                if flush_len > 0 {
                    Self::append_output(&mut self.emitted_any, &mut out, &self.pending[..flush_len]);
                    self.pending.drain(..flush_len);
                }
                break;
            }
        }

        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    pub fn finish(&mut self) -> Option<String> {
        if !self.enabled {
            return None;
        }
        if self.in_think || self.pending.is_empty() {
            self.pending.clear();
            return None;
        }
        let mut out = String::new();
        let rest = std::mem::take(&mut self.pending);
        Self::append_output(&mut self.emitted_any, &mut out, &rest);
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    fn append_output(emitted_any: &mut bool, out: &mut String, segment: &str) {
        if *emitted_any {
            out.push_str(segment);
        } else {
            let trimmed = segment.trim_start_matches(['\n', '\r', ' ']);
            if !trimmed.is_empty() {
                *emitted_any = true;
                out.push_str(trimmed);
            }
        }
    }
}

fn trailing_tag_prefix_len(text: &str, tag: &str) -> usize {
    let max_check = text.len().min(tag.len().saturating_sub(1));
    for len in (1..=max_check).rev() {
        let start = text.len() - len;
        if text.is_char_boundary(start) && tag.starts_with(&text[start..]) {
            return len;
        }
    }
    0
}

#[derive(Debug, PartialEq, Eq)]
pub enum SseAction {
    Delta(String),
    Done,
    Ignore,
}

/// 解析单行 SSE 文本，兼容 `data:` 与 `data: ` 格式。
pub fn parse_sse_line(raw_line: &str) -> SseAction {
    let line = raw_line.trim();
    let Some(rest) = line.strip_prefix("data:") else {
        return SseAction::Ignore;
    };
    let data = rest.trim();
    if data == "[DONE]" {
        return SseAction::Done;
    }
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(data) {
        if let Some(delta) = json["choices"][0]["delta"]["content"].as_str() {
            if !delta.is_empty() {
                return SseAction::Delta(delta.to_string());
            }
        }
    }
    SseAction::Ignore
}

pub async fn stream_enhance(
    cfg: &ModelConfig,
    system_prompt: &str,
    user_input: &str,
    request_id: u64,
    cancel_rx: watch::Receiver<u64>,
    on_event: Channel<StreamEvent>,
) -> Result<(), String> {
    stream_enhance_with_sink(cfg, system_prompt, user_input, request_id, cancel_rx, |ev| {
        let _ = on_event.send(ev);
    })
    .await
}

async fn stream_enhance_with_sink<F>(
    cfg: &ModelConfig,
    system_prompt: &str,
    user_input: &str,
    request_id: u64,
    mut cancel_rx: watch::Receiver<u64>,
    mut emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamEvent),
{
    if *cancel_rx.borrow() != request_id {
        return Ok(());
    }

    let client = build_http_client(&cfg.base_url, None)?;

    let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let mut body = serde_json::json!({
        "model": cfg.model,
        "stream": true,
        "temperature": 0.2,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_input }
        ]
    });

    if is_ollama_endpoint(&cfg.base_url) && !cfg.keep_alive.trim().is_empty() {
        body["keep_alive"] = serde_json::json!(cfg.keep_alive.trim());
    }
    if cfg.disable_thinking && is_loopback_endpoint(&cfg.base_url) {
        body["reasoning_effort"] = serde_json::json!("none");
    }

    let mut req = client.post(&url).json(&body);
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }

    let resp = tokio::select! {
        res = req.send() => {
            res.map_err(|e| format!("无法连接本地模型服务 ({}): {}", url, e))?
        }
        _ = wait_until_cancelled(&mut cancel_rx, request_id) => {
            return Ok(());
        }
    };

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP {}: {}", status, text));
    }

    let mut stream = resp.bytes_stream();
    let mut byte_buf: Vec<u8> = Vec::new();
    let mut think_filter = ThinkTagFilter::new(cfg.disable_thinking);

    loop {
        let next_chunk = tokio::select! {
            chunk = stream.next() => chunk,
            _ = wait_until_cancelled(&mut cancel_rx, request_id) => {
                return Ok(());
            }
        };

        let Some(chunk_res) = next_chunk else {
            break;
        };

        let bytes = chunk_res.map_err(|e| e.to_string())?;
        byte_buf.extend_from_slice(&bytes);

        while let Some(pos) = byte_buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = byte_buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            match parse_sse_line(&line) {
                SseAction::Done => {
                    if let Some(tail) = think_filter.finish() {
                        emit(StreamEvent::Delta(tail));
                    }
                    emit(StreamEvent::Done);
                    return Ok(());
                }
                SseAction::Delta(delta) => {
                    if let Some(filtered) = think_filter.push(&delta) {
                        emit(StreamEvent::Delta(filtered));
                    }
                }
                SseAction::Ignore => {}
            }
        }
    }

    // 处理流结束时未以换行结尾的残留行
    if !byte_buf.is_empty() {
        let line = String::from_utf8_lossy(&byte_buf);
        if let SseAction::Delta(delta) = parse_sse_line(&line) {
            if let Some(filtered) = think_filter.push(&delta) {
                emit(StreamEvent::Delta(filtered));
            }
        }
    }

    if let Some(tail) = think_filter.finish() {
        emit(StreamEvent::Delta(tail));
    }
    emit(StreamEvent::Done);
    Ok(())
}

async fn wait_until_cancelled(cancel_rx: &mut watch::Receiver<u64>, request_id: u64) {
    while *cancel_rx.borrow() == request_id {
        if cancel_rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

pub async fn list_models(cfg: &ModelConfig) -> Result<Vec<String>, String> {
    let client = build_http_client(&cfg.base_url, Some(5))?;

    let url = format!("{}/models", cfg.base_url.trim_end_matches('/'));
    let mut req = client.get(&url);
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("无法连接模型服务 ({}): {}", url, e))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP {}: {}", status, text));
    }

    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析模型列表失败: {}", e))?;

    let mut models: Vec<String> = json["data"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item["id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    models.sort();
    models.dedup();
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sse_line_parsing_variants() {
        assert_eq!(
            parse_sse_line("data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\r\n"),
            SseAction::Delta("你好".to_string())
        );
        assert_eq!(
            parse_sse_line("data:{\"choices\":[{\"delta\":{\"content\":\"世界\"}}]}"),
            SseAction::Delta("世界".to_string())
        );
        assert_eq!(parse_sse_line("data: [DONE]"), SseAction::Done);
        assert_eq!(parse_sse_line("data:[DONE]"), SseAction::Done);
        assert_eq!(parse_sse_line(": keepalive"), SseAction::Ignore);
    }

    #[test]
    fn test_utf8_byte_buffer_split_across_chunks() {
        // 模拟一条包含多字节 UTF-8 中文字符的 SSE 行被拆分成两个 TCP 分片
        let full_line = b"data: {\"choices\":[{\"delta\":{\"content\":\"\xE4\xBD\xA0\xE5\xA5\xBD\"}}]}\n";
        let split_at = 42; // 刻意切断在 "你" (\xE4\xBD\xA0) 的中间字节
        let mut buf = Vec::new();
        buf.extend_from_slice(&full_line[..split_at]);
        assert!(buf.iter().position(|&b| b == b'\n').is_none());

        buf.extend_from_slice(&full_line[split_at..]);
        let pos = buf.iter().position(|&b| b == b'\n').unwrap();
        let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
        let line = String::from_utf8_lossy(&line_bytes);
        assert_eq!(parse_sse_line(&line), SseAction::Delta("你好".to_string()));
    }

    #[test]
    fn test_think_tag_filter_across_chunks() {
        let mut filter = ThinkTagFilter::new(true);
        let mut out = String::new();
        for piece in ["<thi", "nk>先分析一下", "需求</th", "ink>\n\n## 目标\n完成任务"] {
            if let Some(s) = filter.push(piece) {
                out.push_str(&s);
            }
        }
        if let Some(tail) = filter.finish() {
            out.push_str(&tail);
        }
        assert_eq!(out, "## 目标\n完成任务");
    }

    #[test]
    fn test_think_tag_filter_disabled() {
        let mut filter = ThinkTagFilter::new(false);
        assert_eq!(
            filter.push("<think>keep</think>body").as_deref(),
            Some("<think>keep</think>body")
        );
    }

    #[test]
    fn test_is_ollama_endpoint() {
        assert!(is_ollama_endpoint("http://127.0.0.1:11434/v1"));
        assert!(is_ollama_endpoint("http://ollama.local/v1"));
        assert!(!is_ollama_endpoint("https://api.openai.com/v1"));
    }

    #[test]
    fn test_is_loopback_endpoint() {
        assert!(is_loopback_endpoint("http://127.0.0.1:11434/v1"));
        assert!(is_loopback_endpoint("http://localhost:11434/v1"));
        assert!(is_loopback_endpoint("http://[::1]:11434/v1"));
        assert!(!is_loopback_endpoint("https://api.openai.com/v1"));
    }

    #[tokio::test]
    async fn test_stream_enhance_with_watch_send_replace() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut req_buf = [0u8; 2048];
            let _ = socket.read(&mut req_buf).await;

            let body = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"世界\"}}]}\n\n",
                "data: [DONE]\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        });

        // 模拟初始 receiver 被丢弃的场景，验证 send_replace 仍能正常驱动流式请求
        let (cancel_tx, _) = watch::channel(0u64);
        cancel_tx.send_replace(1);
        let cancel_rx = cancel_tx.subscribe();

        let cfg = ModelConfig {
            base_url: format!("http://{}/v1", addr),
            ..ModelConfig::default()
        };

        let mut events = Vec::new();
        stream_enhance_with_sink(&cfg, "sys", "user", 1, cancel_rx, |ev| events.push(ev))
            .await
            .unwrap();

        server.await.unwrap();
        assert_eq!(
            events,
            vec![
                StreamEvent::Delta("你好".to_string()),
                StreamEvent::Delta("世界".to_string()),
                StreamEvent::Done,
            ]
        );
    }
}
