use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};
use crate::models::{API_TYPE_ANTHROPIC, API_TYPE_RESPONSES};

#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub api_type: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub model_display_name: String,
    pub session_id: String,
    pub thinking_effort: Option<String>,
    pub vision: bool,
}

const CLIENT_USER_AGENT: &str = concat!("OpenWork/", env!("CARGO_PKG_VERSION"));

pub fn is_opencode_go(base_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base_url) else {
        return false;
    };
    let host_ok = matches!(url.host_str(), Some("opencode.ai") | Some("www.opencode.ai"));
    host_ok && url.path().starts_with("/inference/go")
}

pub fn is_deepseek(base_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base_url) else {
        return false;
    };
    url.host_str() == Some("api.deepseek.com")
}

/// Adds the client identity headers expected by OpenCode Go. `session_id`
/// should stay stable for a conversation so requests route and cache together.
pub fn with_provider_headers(
    request: reqwest::RequestBuilder,
    base_url: &str,
    session_id: Option<&str>,
) -> reqwest::RequestBuilder {
    let request = request.header(reqwest::header::USER_AGENT, CLIENT_USER_AGENT);
    if !is_opencode_go(base_url) {
        return request;
    }
    match session_id.map(str::trim).filter(|value| !value.is_empty()) {
        Some(session) => request.header("x-opencode-session", session),
        None => request,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Default)]
pub struct StreamOutcome {
    pub content: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: Option<String>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cached_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub first_token_ms: Option<i64>,
    /// Set when streaming failed after partial output was already delivered.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamDelta {
    Content(String),
    Reasoning(String),
}

fn reasoning_effort(value: &str) -> Option<&'static str> {
    match value {
        "minimal" => Some("minimal"),
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" | "xhigh" | "max" => Some("high"),
        _ => None,
    }
}

impl StreamOutcome {
    pub fn output_token_count(&self) -> u64 {
        if let Some(tokens) = self.output_tokens {
            return tokens;
        }
        let mut tokens = estimate_text_tokens(&self.content);
        for call in &self.tool_calls {
            tokens += estimate_text_tokens(&call.name);
            tokens += estimate_text_tokens(&call.arguments);
        }
        tokens
    }
}

pub(crate) fn estimate_text_tokens(text: &str) -> u64 {
    if text.is_empty() {
        return 0;
    }
    let ascii = text.chars().filter(char::is_ascii).count() as f64;
    let other = text.chars().filter(|ch| !ch.is_ascii()).count() as f64;
    ((ascii / 4.0) + other).ceil() as u64
}

fn mark_first_token(first_token_ms: &mut Option<i64>, started: std::time::Instant) {
    if first_token_ms.is_none() {
        *first_token_ms = Some(started.elapsed().as_millis().max(1) as i64);
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct UsageNumbers {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cached_tokens: Option<u64>,
    reasoning_tokens: Option<u64>,
}

impl UsageNumbers {
    fn from_openai(usage: &Value) -> Self {
        Self {
            input_tokens: usage
                .get("prompt_tokens")
                .or_else(|| usage.get("input_tokens"))
                .and_then(Value::as_u64),
            output_tokens: usage
                .get("completion_tokens")
                .or_else(|| usage.get("output_tokens"))
                .and_then(Value::as_u64),
            cached_tokens: usage
                .pointer("/prompt_tokens_details/cached_tokens")
                .or_else(|| usage.pointer("/input_tokens_details/cached_tokens"))
                .or_else(|| usage.get("prompt_cache_hit_tokens"))
                .and_then(Value::as_u64),
            reasoning_tokens: usage
                .pointer("/completion_tokens_details/reasoning_tokens")
                .or_else(|| usage.pointer("/output_tokens_details/reasoning_tokens"))
                .and_then(Value::as_u64),
        }
    }

    fn from_anthropic(usage: &Value) -> Self {
        let mut input_tokens: Option<u64> = None;
        for key in [
            "input_tokens",
            "cache_read_input_tokens",
            "cache_creation_input_tokens",
        ] {
            if let Some(value) = usage.get(key).and_then(Value::as_u64) {
                input_tokens = Some(input_tokens.unwrap_or(0) + value);
            }
        }
        Self {
            input_tokens,
            output_tokens: usage.get("output_tokens").and_then(Value::as_u64),
            cached_tokens: usage.get("cache_read_input_tokens").and_then(Value::as_u64),
            reasoning_tokens: None,
        }
    }

    fn merge(&mut self, other: Self) {
        if other.input_tokens.is_some() {
            self.input_tokens = other.input_tokens;
        }
        if other.output_tokens.is_some() {
            self.output_tokens = other.output_tokens;
        }
        if other.cached_tokens.is_some() {
            self.cached_tokens = other.cached_tokens;
        }
        if other.reasoning_tokens.is_some() {
            self.reasoning_tokens = other.reasoning_tokens;
        }
    }

    fn apply_to(self, outcome: &mut StreamOutcome) {
        outcome.input_tokens = self.input_tokens;
        outcome.output_tokens = self.output_tokens;
        outcome.cached_tokens = self.cached_tokens;
        outcome.reasoning_tokens = self.reasoning_tokens;
    }
}

#[derive(Debug, Default)]
struct PendingCall {
    id: String,
    name: String,
    arguments: String,
}

/// Incrementally folds OpenAI-compatible streaming chunks into a final outcome.
#[derive(Debug, Default)]
pub struct StreamState {
    content: String,
    reasoning: String,
    finish_reason: Option<String>,
    calls: BTreeMap<u64, PendingCall>,
    usage: UsageNumbers,
}

fn reasoning_delta_text<'a>(delta: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| delta.get(*key).and_then(Value::as_str))
        .filter(|text| !text.is_empty())
}

impl StreamState {
    /// Applies one parsed chunk and returns the deltas that should be streamed to the UI.
    pub fn apply_chunk(&mut self, chunk: &Value) -> AppResult<Vec<StreamDelta>> {
        if let Some(error) = chunk.get("error") {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("模型服务返回错误");
            return Err(AppError::msg(format!("模型服务错误：{message}")));
        }
        if let Some(usage) = chunk.get("usage") {
            self.usage.merge(UsageNumbers::from_openai(usage));
        }
        let Some(choice) = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
        else {
            return Ok(Vec::new());
        };
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finish_reason = Some(reason.to_string());
        }
        let Some(delta) = choice.get("delta") else {
            return Ok(Vec::new());
        };

        let mut deltas = Vec::new();
        if let Some(reasoning) = reasoning_delta_text(delta, &["reasoning_content", "reasoning", "thinking"]) {
            self.reasoning.push_str(reasoning);
            deltas.push(StreamDelta::Reasoning(reasoning.to_string()));
        }
        if let Some(text) = delta.get("content").and_then(Value::as_str)
            && !text.is_empty()
        {
            self.content.push_str(text);
            deltas.push(StreamDelta::Content(text.to_string()));
        }

        if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for (position, call) in tool_calls.iter().enumerate() {
                let index = call
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or(position as u64);
                let entry = self.calls.entry(index).or_default();
                if let Some(id) = call.get("id").and_then(Value::as_str)
                    && !id.is_empty()
                    && entry.id.is_empty()
                {
                    entry.id = id.to_string();
                }
                if let Some(function) = call.get("function") {
                    if let Some(name) = function.get("name").and_then(Value::as_str) {
                        entry.name.push_str(name);
                    }
                    if let Some(arguments) = function.get("arguments").and_then(Value::as_str) {
                        entry.arguments.push_str(arguments);
                    }
                }
            }
        }
        Ok(deltas)
    }

    pub fn finish(self) -> StreamOutcome {
        let tool_calls = self
            .calls
            .into_iter()
            .map(|(index, pending)| {
                let name = pending.name.trim().to_string();
                let id = if pending.id.is_empty() {
                    format!("call_{}_{}", index, uuid::Uuid::new_v4().simple())
                } else {
                    pending.id
                };
                ToolCall {
                    id,
                    name,
                    arguments: if pending.arguments.trim().is_empty() {
                        "{}".to_string()
                    } else {
                        pending.arguments
                    },
                }
            })
            .filter(|call| !call.name.is_empty())
            .collect();
        StreamOutcome {
            content: self.content,
            reasoning: self.reasoning,
            tool_calls,
            finish_reason: self.finish_reason,
            input_tokens: self.usage.input_tokens,
            output_tokens: self.usage.output_tokens,
            cached_tokens: self.usage.cached_tokens,
            reasoning_tokens: self.usage.reasoning_tokens,
            first_token_ms: None,
            error: None,
        }
    }
}

fn extract_error_message(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body)
        && let Some(message) = value
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
    {
        return message.to_string();
    }
    crate::models::truncate_chars(body.trim(), 500)
}

fn full_response_into(outcome: &mut StreamOutcome, value: &Value) -> AppResult<Vec<StreamDelta>> {
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("模型服务返回错误");
        return Err(AppError::msg(format!("模型服务错误：{message}")));
    }
    if let Some(usage) = value.get("usage") {
        UsageNumbers::from_openai(usage).apply_to(outcome);
    }
    let Some(choice) = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
    else {
        return Err(AppError::msg("模型响应缺少 choices"));
    };
    outcome.finish_reason = choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .map(str::to_string);
    let Some(message) = choice.get("message") else {
        return Ok(Vec::new());
    };
    let mut deltas = Vec::new();
    if let Some(reasoning) = reasoning_delta_text(message, &["reasoning_content", "reasoning", "thinking"]) {
        outcome.reasoning = reasoning.to_string();
        deltas.push(StreamDelta::Reasoning(reasoning.to_string()));
    }
    if let Some(content) = message.get("content").and_then(Value::as_str)
        && !content.is_empty()
    {
        outcome.content = content.to_string();
        deltas.push(StreamDelta::Content(content.to_string()));
    }
    if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
        for (index, call) in calls.iter().enumerate() {
            let id = call
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("call_{}_{}", index, uuid::Uuid::new_v4().simple()));
            let function = call.get("function");
            let name = function
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let arguments = function
                .and_then(|f| f.get("arguments"))
                .map(|args| match args {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .filter(|args| !args.trim().is_empty())
                .unwrap_or_else(|| "{}".to_string());
            if !name.is_empty() {
                outcome.tool_calls.push(ToolCall {
                    id,
                    name,
                    arguments,
                });
            }
        }
    }
    Ok(deltas)
}

fn handle_sse_line(state: &mut StreamState, raw_line: &[u8]) -> AppResult<(Vec<StreamDelta>, bool)> {
    let line = std::str::from_utf8(raw_line)
        .map_err(|_| AppError::msg("模型流返回了无效的 UTF-8 数据"))?;
    let line = line.trim_end_matches(['\r', '\n']);
    let Some(data) = line.strip_prefix("data:") else {
        return Ok((Vec::new(), false));
    };
    let data = data.trim();
    if data.is_empty() {
        return Ok((Vec::new(), false));
    }
    if data == "[DONE]" {
        return Ok((Vec::new(), true));
    }
    let chunk: Value = serde_json::from_str(data)
        .map_err(|error| AppError::msg(format!("无法解析模型流数据：{error}")))?;
    let deltas = state.apply_chunk(&chunk)?;
    Ok((deltas, false))
}

const STREAM_MAX_RETRIES: u32 = 3;
const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

async fn next_stream_chunk<S, T, E>(
    stream: &mut S,
    idle: Duration,
) -> AppResult<Option<T>>
where
    S: futures_util::Stream<Item = Result<T, E>> + Unpin,
    E: std::fmt::Display,
{
    match tokio::time::timeout(idle, stream.next()).await {
        Ok(Some(Ok(chunk))) => Ok(Some(chunk)),
        Ok(Some(Err(error))) => Err(AppError::msg(format!("读取模型流失败：{error}"))),
        Ok(None) => Ok(None),
        Err(_) => Err(AppError::msg(format!(
            "读取模型流失败：{} 秒内未收到模型数据",
            idle.as_secs()
        ))),
    }
}

fn connect_error_message(url: &str, error: &reqwest::Error) -> AppError {
    let mut detail = error.to_string();
    let mut cause = std::error::Error::source(error);
    while let Some(source) = cause {
        let text = source.to_string();
        if !text.is_empty() && !detail.contains(&text) {
            detail.push_str("：");
            detail.push_str(&text);
        }
        cause = source.source();
    }
    AppError::msg(format!("无法连接模型服务（{url}）：{detail}"))
}

fn is_permanent_connect_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("dns error")
        || lower.contains("failed to lookup address")
        || lower.contains("no such host")
        || lower.contains("builder error")
        || lower.contains("invalid url")
        || lower.contains("relative url without a base")
}

fn http_status_from_message(message: &str) -> Option<u16> {
    let index = message.find("HTTP ")?;
    let rest = &message[index + 5..];
    let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn retry_after_from_message(message: &str) -> Option<Duration> {
    let index = message.find("Retry-After:")?;
    let rest = &message[index + "Retry-After:".len()..];
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    digits
        .parse::<u64>()
        .ok()
        .map(|seconds| Duration::from_secs(seconds.min(60)))
}

fn retry_delay(message: &str, attempt: u32) -> Option<Duration> {
    if attempt >= STREAM_MAX_RETRIES || is_permanent_connect_error(message) {
        return None;
    }
    let retryable = if let Some(status) = http_status_from_message(message) {
        status == 429 || (500..600).contains(&status)
    } else {
        message.contains("无法连接模型服务")
            || message.contains("读取模型流失败")
            || message.contains("timed out")
            || message.contains("超时")
            || message.contains("连接被重置")
            || message.contains("connection")
    };
    if !retryable {
        return None;
    }
    let base = Duration::from_secs(1u64 << attempt);
    Some(match retry_after_from_message(message) {
        Some(wait) if wait > base => wait,
        _ => base,
    })
}

fn supports_chat_reasoning_effort(base_url: &str, model: &str) -> bool {
    let url = base_url.to_ascii_lowercase();
    let model = model.to_ascii_lowercase();
    is_opencode_go(base_url)
        || url.contains("openrouter.ai")
        || url.contains("api.openai.com")
        || model.starts_with("o1")
        || model.starts_with("o3")
        || model.starts_with("o4")
        || model.starts_with("gpt-5")
}

fn deepseek_reasoning_effort(value: &str) -> &'static str {
    match value {
        "minimal" | "low" => "low",
        "max" => "max",
        _ => "high",
    }
}

fn apply_chat_thinking_params(
    body: &mut Value,
    base_url: &str,
    model: &str,
    thinking_effort: Option<&str>,
) {
    if is_deepseek(base_url) {
        match thinking_effort {
            Some(effort) => {
                body["thinking"] = json!({"type": "enabled"});
                body["reasoning_effort"] = json!(deepseek_reasoning_effort(effort));
            }
            None => {
                body["thinking"] = json!({"type": "disabled"});
            }
        }
        return;
    }
    if let Some(effort) = thinking_effort.and_then(reasoning_effort)
        && supports_chat_reasoning_effort(base_url, model)
    {
        body["reasoning_effort"] = json!(effort);
    }
}

/// Streams a chat completion with retry/backoff on transient failures.
/// Errors after partial output are returned as a success outcome with `error` set so
/// the already streamed content is preserved and never duplicated in the UI.
pub async fn stream_chat<F>(
    client: &reqwest::Client,
    config: &ProviderConfig,
    messages: &[Value],
    tools: &[Value],
    mut on_delta: F,
) -> AppResult<StreamOutcome>
where
    F: FnMut(StreamDelta) + Send,
{
    let mut attempt: u32 = 0;
    let mut empty_retries: u32 = 0;
    loop {
        let emitted = Arc::new(AtomicBool::new(false));
        let content = Arc::new(Mutex::new(String::new()));
        let reasoning = Arc::new(Mutex::new(String::new()));
        let result = {
            let emitted = emitted.clone();
            let content = content.clone();
            let reasoning = reasoning.clone();
            let mut forward = |delta: StreamDelta| {
                emitted.store(true, Ordering::SeqCst);
                match &delta {
                    StreamDelta::Content(text) => content
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_str(text),
                    StreamDelta::Reasoning(text) => reasoning
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_str(text),
                }
                on_delta(delta);
            };
            match config.api_type.as_str() {
                API_TYPE_RESPONSES => {
                    stream_responses(client, config, messages, tools, &mut forward).await
                }
                API_TYPE_ANTHROPIC => {
                    stream_anthropic(client, config, messages, tools, &mut forward).await
                }
                _ => stream_chat_completions(client, config, messages, tools, &mut forward).await,
            }
        };
        match result {
            Ok(outcome) => return Ok(outcome),
            Err(error) => {
                let message = error.to_string();
                if emitted.load(Ordering::SeqCst) {
                    let partial_content = content
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                    let partial_reasoning = reasoning
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                    if partial_content.trim().is_empty() && partial_reasoning.trim().is_empty() {
                        return Err(error);
                    }
                    return Ok(StreamOutcome {
                        content: partial_content,
                        reasoning: partial_reasoning,
                        error: Some(format!("响应中断：{message}（已保留已接收的内容）")),
                        ..StreamOutcome::default()
                    });
                }
                if message.contains("模型返回了空响应") && empty_retries < 1 {
                    empty_retries += 1;
                    continue;
                }
                let Some(delay) = retry_delay(&message, attempt) else {
                    return Err(error);
                };
                attempt += 1;
                tokio::time::sleep(delay).await;
            }
        }
    }
}

/// Streams a chat completion from an OpenAI-compatible `/chat/completions` endpoint.
/// `messages` and `tools` are already in OpenAI wire format.
async fn stream_chat_completions<F>(
    client: &reqwest::Client,
    config: &ProviderConfig,
    messages: &[Value],
    tools: &[Value],
    on_delta: &mut F,
) -> AppResult<StreamOutcome>
where
    F: FnMut(StreamDelta) + Send,
{
    let started = std::time::Instant::now();
    let mut first_token_ms: Option<i64> = None;
    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));
    let mut body = json!({
        "model": config.model,
        "messages": messages,
        "stream": true,
    });
    if !tools.is_empty() {
        body["tools"] = Value::Array(tools.to_vec());
        body["tool_choice"] = json!("auto");
    }
    apply_chat_thinking_params(
        &mut body,
        &config.base_url,
        &config.model,
        config.thinking_effort.as_deref(),
    );

    let mut request = client
        .post(&url)
        .header("Accept", "text/event-stream")
        .json(&body);
    if !config.api_key.is_empty() {
        request = request.bearer_auth(&config.api_key);
    }
    request = with_provider_headers(request, &config.base_url, Some(&config.session_id));
    let response = request
        .send()
        .await
        .map_err(|error| connect_error_message(&url, &error))?;
    let status = response.status();
    if !status.is_success() {
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok());
        let text = response.text().await.unwrap_or_default();
        let detail = extract_error_message(&text);
        let hint = if status.as_u16() == 401 || status.as_u16() == 403 {
            "，请检查 API Key"
        } else if status.as_u16() == 404 {
            "，请检查 Base URL 与模型名称"
        } else {
            ""
        };
        let wait_hint = retry_after
            .map(|seconds| format!("（Retry-After: {seconds}）"))
            .unwrap_or_default();
        return Err(AppError::msg(format!(
            "模型服务返回 HTTP {}：{}{}{}",
            status.as_u16(),
            detail,
            hint,
            wait_hint
        )));
    }

    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if content_type.contains("application/json") {
        let text = response.text().await?;
        mark_first_token(&mut first_token_ms, started);
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| AppError::msg(format!("无法解析模型响应：{error}")))?;
        let mut outcome = StreamOutcome::default();
        let deltas = full_response_into(&mut outcome, &value)?;
        for delta in deltas {
            on_delta(delta);
        }
        outcome.first_token_ms = first_token_ms;
        return Ok(outcome);
    }

    let mut state = StreamState::default();
    let mut buffer: Vec<u8> = Vec::new();
    let mut stream = response.bytes_stream();
    let mut saw_done = false;

    'outer: while let Some(bytes) =
        next_stream_chunk(&mut stream, STREAM_IDLE_TIMEOUT).await?
    {
        if !bytes.is_empty() {
            mark_first_token(&mut first_token_ms, started);
        }
        buffer.extend_from_slice(&bytes);
        loop {
            let Some(position) = buffer.iter().position(|&b| b == b'\n') else {
                break;
            };
            let line: Vec<u8> = buffer.drain(..=position).collect();
            let (deltas, done) = handle_sse_line(&mut state, &line)?;
            for delta in deltas {
                on_delta(delta);
            }
            if done {
                saw_done = true;
                break 'outer;
            }
        }
    }

    if !saw_done && !buffer.is_empty() {
        let (deltas, _) = handle_sse_line(&mut state, &buffer)?;
        for delta in deltas {
            on_delta(delta);
        }
    }

    let mut outcome = state.finish();
    outcome.first_token_ms = first_token_ms;
    if outcome.content.trim().is_empty()
        && outcome.tool_calls.is_empty()
        && outcome.finish_reason.is_none()
    {
        return Err(AppError::msg("模型返回了空响应，请检查模型名称与接口地址"));
    }
    Ok(outcome)
}

async fn ensure_success(response: reqwest::Response, url: &str) -> AppResult<reqwest::Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    let text = response.text().await.unwrap_or_default();
    let detail = extract_error_message(&text);
    let hint = if status.as_u16() == 401 || status.as_u16() == 403 {
        "，请检查 API Key"
    } else if status.as_u16() == 404 {
        "，请检查 Base URL 与模型名称"
    } else {
        ""
    };
    let wait_hint = retry_after
        .map(|seconds| format!("（Retry-After: {seconds}）"))
        .unwrap_or_default();
    Err(AppError::msg(format!(
        "模型服务返回 HTTP {}（{}）：{}{}{}",
        status.as_u16(),
        url,
        detail,
        hint,
        wait_hint
    )))
}

async fn read_sse_data<F>(response: reqwest::Response, mut on_data: F) -> AppResult<()>
where
    F: FnMut(&str) -> AppResult<bool>,
{
    let mut buffer: Vec<u8> = Vec::new();
    let mut stream = response.bytes_stream();
    'outer: while let Some(bytes) =
        next_stream_chunk(&mut stream, STREAM_IDLE_TIMEOUT).await?
    {
        buffer.extend_from_slice(&bytes);
        loop {
            let Some(position) = buffer.iter().position(|&b| b == b'\n') else {
                break;
            };
            let line: Vec<u8> = buffer.drain(..=position).collect();
            let line = std::str::from_utf8(&line)
                .map_err(|_| AppError::msg("模型流返回了无效的 UTF-8 数据"))?;
            let line = line.trim_end_matches(['\r', '\n']);
            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim();
                if !data.is_empty() && on_data(data)? {
                    break 'outer;
                }
            }
        }
    }
    if !buffer.is_empty() {
        let line = std::str::from_utf8(&buffer)
            .map_err(|_| AppError::msg("模型流返回了无效的 UTF-8 数据"))?;
        let line = line.trim_end_matches(['\r', '\n']);
        if let Some(data) = line.strip_prefix("data:") {
            let data = data.trim();
            if !data.is_empty() {
                let _ = on_data(data)?;
            }
        }
    }
    Ok(())
}

fn content_type_is_json(response: &reqwest::Response) -> bool {
    response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase()
        .contains("application/json")
}

// ---------- OpenAI Responses API ----------

#[derive(Debug, Default)]
struct ResponsesState {
    content: String,
    reasoning: String,
    finish_reason: Option<String>,
    calls: BTreeMap<u64, PendingCall>,
    usage: UsageNumbers,
    done: bool,
}

fn reasoning_item_texts(item: &Value) -> Vec<String> {
    let mut texts = Vec::new();
    if let Some(parts) = item.get("summary").and_then(Value::as_array) {
        for part in parts {
            if let Some(text) = part.get("text").and_then(Value::as_str)
                && !text.is_empty()
            {
                texts.push(text.to_string());
            }
        }
    }
    if texts.is_empty()
        && let Some(parts) = item.get("content").and_then(Value::as_array)
    {
        for part in parts {
            if let Some(text) = part.get("text").and_then(Value::as_str)
                && !text.is_empty()
            {
                texts.push(text.to_string());
            }
        }
    }
    texts
}

impl ResponsesState {
    fn apply_event(&mut self, event: &Value) -> AppResult<Vec<StreamDelta>> {
        let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
        let mut deltas = Vec::new();
        match kind {
            "response.output_text.delta" => {
                if let Some(delta) = event.get("delta").and_then(Value::as_str)
                    && !delta.is_empty()
                {
                    self.content.push_str(delta);
                    deltas.push(StreamDelta::Content(delta.to_string()));
                }
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                if let Some(delta) = event.get("delta").and_then(Value::as_str)
                    && !delta.is_empty()
                {
                    self.reasoning.push_str(delta);
                    deltas.push(StreamDelta::Reasoning(delta.to_string()));
                }
            }
            "response.output_item.added" => {
                let index = event.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                if let Some(item) = event.get("item")
                    && item.get("type").and_then(Value::as_str) == Some("function_call")
                {
                    let entry = self.calls.entry(index).or_default();
                    if let Some(id) = item
                        .get("call_id")
                        .or_else(|| item.get("id"))
                        .and_then(Value::as_str)
                    {
                        entry.id = id.to_string();
                    }
                    if let Some(name) = item.get("name").and_then(Value::as_str) {
                        entry.name = name.to_string();
                    }
                    if let Some(args) = item.get("arguments").and_then(Value::as_str) {
                        entry.arguments = args.to_string();
                    }
                }
            }
            "response.function_call_arguments.delta" => {
                let index = event.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                if let Some(delta) = event.get("delta").and_then(Value::as_str) {
                    let entry = self.calls.entry(index).or_default();
                    entry.arguments.push_str(delta);
                }
            }
            "response.function_call_arguments.done" => {
                let index = event.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                if let Some(args) = event.get("arguments").and_then(Value::as_str) {
                    let entry = self.calls.entry(index).or_default();
                    if entry.arguments.is_empty() {
                        entry.arguments = args.to_string();
                    }
                }
            }
            "response.output_item.done" => {
                let index = event.get("output_index").and_then(Value::as_u64).unwrap_or(0);
                if let Some(item) = event.get("item")
                    && item.get("type").and_then(Value::as_str) == Some("function_call")
                {
                    let entry = self.calls.entry(index).or_default();
                    if entry.id.is_empty()
                        && let Some(id) = item
                            .get("call_id")
                            .or_else(|| item.get("id"))
                            .and_then(Value::as_str)
                    {
                        entry.id = id.to_string();
                    }
                    if entry.name.is_empty()
                        && let Some(name) = item.get("name").and_then(Value::as_str)
                    {
                        entry.name = name.to_string();
                    }
                    if entry.arguments.is_empty()
                        && let Some(args) = item.get("arguments").and_then(Value::as_str)
                    {
                        entry.arguments = args.to_string();
                    }
                }
            }
            "response.completed" => {
                if let Some(usage) = event.pointer("/response/usage") {
                    self.usage.merge(UsageNumbers::from_openai(usage));
                }
                self.finish_reason = Some(
                    if self.calls.is_empty() {
                        "stop"
                    } else {
                        "tool_calls"
                    }
                    .to_string(),
                );
                self.done = true;
                for delta in self.absorb_final_output(event) {
                    deltas.push(delta);
                }
            }
            "response.failed" => {
                let message = event
                    .pointer("/response/error/message")
                    .and_then(Value::as_str)
                    .or_else(|| event.get("message").and_then(Value::as_str))
                    .unwrap_or("模型服务返回错误");
                return Err(AppError::msg(format!("模型服务错误：{message}")));
            }
            "error" => {
                let message = event
                    .pointer("/error/message")
                    .or_else(|| event.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("模型服务返回错误");
                return Err(AppError::msg(format!("模型服务错误：{message}")));
            }
            _ => {}
        }
        Ok(deltas)
    }

    fn absorb_final_output(&mut self, event: &Value) -> Vec<StreamDelta> {
        let mut deltas = Vec::new();
        let Some(output) = event
            .pointer("/response/output")
            .and_then(Value::as_array)
        else {
            return deltas;
        };
        for item in output {
            match item.get("type").and_then(Value::as_str) {
                Some("message") => {
                    if let Some(parts) = item.get("content").and_then(Value::as_array) {
                        for part in parts {
                            if let Some(text) = part.get("text").and_then(Value::as_str)
                                && !text.is_empty()
                                && !self.content.ends_with(text)
                            {
                                if self.content.is_empty() {
                                    self.content = text.to_string();
                                    deltas.push(StreamDelta::Content(text.to_string()));
                                }
                            }
                        }
                    }
                }
                Some("reasoning") => {
                    if self.reasoning.is_empty() {
                        let text = reasoning_item_texts(item).join("\n\n");
                        if !text.is_empty() {
                            self.reasoning = text.clone();
                            deltas.push(StreamDelta::Reasoning(text));
                        }
                    }
                }
                Some("function_call") => {
                    let id = item
                        .get("call_id")
                        .or_else(|| item.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let name = item
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let arguments = item
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("{}")
                        .to_string();
                    let already = self
                        .calls
                        .values()
                        .any(|call| !id.is_empty() && call.id == id);
                    if !already && !name.is_empty() {
                        let index = self.calls.keys().next_back().map(|k| k + 1).unwrap_or(0);
                        self.calls.insert(
                            index,
                            PendingCall {
                                id,
                                name,
                                arguments,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
        deltas
    }

    fn into_outcome(self) -> StreamOutcome {
        let tool_calls = self
            .calls
            .into_iter()
            .map(|(index, pending)| {
                let name = pending.name.trim().to_string();
                let id = if pending.id.is_empty() {
                    format!("call_{}_{}", index, uuid::Uuid::new_v4().simple())
                } else {
                    pending.id
                };
                ToolCall {
                    id,
                    name,
                    arguments: if pending.arguments.trim().is_empty() {
                        "{}".to_string()
                    } else {
                        pending.arguments
                    },
                }
            })
            .filter(|call| !call.name.is_empty())
            .collect();
        StreamOutcome {
            content: self.content,
            reasoning: self.reasoning,
            tool_calls,
            finish_reason: self.finish_reason,
            input_tokens: self.usage.input_tokens,
            output_tokens: self.usage.output_tokens,
            cached_tokens: self.usage.cached_tokens,
            reasoning_tokens: self.usage.reasoning_tokens,
            first_token_ms: None,
            error: None,
        }
    }
}

fn to_responses_input(messages: &[Value]) -> (Option<String>, Vec<Value>) {
    let mut instructions: Vec<String> = Vec::new();
    let mut input: Vec<Value> = Vec::new();
    for message in messages {
        let role = message.get("role").and_then(Value::as_str).unwrap_or("");
        let content = message
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("");
        match role {
            "system" | "developer" => {
                if !content.is_empty() {
                    instructions.push(content.to_string());
                }
            }
            "user" => input.push(json!({"role": "user", "content": content})),
            "assistant" => {
                if !content.is_empty() {
                    input.push(json!({"role": "assistant", "content": content}));
                }
                if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
                    for call in calls {
                        let call_id = call.get("id").and_then(Value::as_str).unwrap_or_default();
                        let name = call
                            .pointer("/function/name")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let arguments = call
                            .pointer("/function/arguments")
                            .and_then(Value::as_str)
                            .unwrap_or("{}");
                        input.push(json!({
                            "type": "function_call",
                            "call_id": call_id,
                            "name": name,
                            "arguments": arguments,
                        }));
                    }
                }
            }
            "tool" => {
                let call_id = message
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let output = match message.get("content") {
                    Some(Value::Array(parts)) => {
                        let items: Vec<Value> = parts
                            .iter()
                            .filter_map(|part| match part.get("type").and_then(Value::as_str) {
                                Some("text") => part.get("text").and_then(Value::as_str).map(|text| {
                                    json!({"type": "input_text", "text": text})
                                }),
                                Some("image_url") => part
                                    .pointer("/image_url/url")
                                    .and_then(Value::as_str)
                                    .map(|url| json!({"type": "input_image", "image_url": url})),
                                _ => None,
                            })
                            .collect();
                        if items.is_empty() {
                            Value::String(content.to_string())
                        } else {
                            Value::Array(items)
                        }
                    }
                    _ => Value::String(content.to_string()),
                };
                input.push(json!({
                    "type": "function_call_output",
                    "call_id": call_id,
                    "output": output,
                }));
            }
            _ => {}
        }
    }
    let instructions = if instructions.is_empty() {
        None
    } else {
        Some(instructions.join("\n\n"))
    };
    (instructions, input)
}

fn to_responses_tools(tools: &[Value]) -> Vec<Value> {
    tools
        .iter()
        .filter_map(|tool| {
            let function = tool.get("function")?;
            Some(json!({
                "type": "function",
                "name": function.get("name").cloned().unwrap_or(Value::Null),
                "description": function.get("description").cloned().unwrap_or_else(|| json!("")),
                "parameters": function
                    .get("parameters")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
            }))
        })
        .collect()
}

fn responses_json_into(outcome: &mut StreamOutcome, value: &Value) -> AppResult<Vec<StreamDelta>> {
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("模型服务返回错误");
        return Err(AppError::msg(format!("模型服务错误：{message}")));
    }
    if let Some(usage) = value.get("usage") {
        UsageNumbers::from_openai(usage).apply_to(outcome);
    }
    if let Some(output) = value.get("output").and_then(Value::as_array) {
        for item in output {
            match item.get("type").and_then(Value::as_str) {
                Some("message") => {
                    if let Some(parts) = item.get("content").and_then(Value::as_array) {
                        for part in parts {
                            if let Some(text) = part.get("text").and_then(Value::as_str) {
                                outcome.content.push_str(text);
                            }
                        }
                    }
                }
                Some("reasoning") => {
                    let texts = reasoning_item_texts(item);
                    if !texts.is_empty() {
                        if !outcome.reasoning.is_empty() {
                            outcome.reasoning.push_str("\n\n");
                        }
                        outcome.reasoning.push_str(&texts.join("\n\n"));
                    }
                }
                Some("function_call") => {
                    let id = item
                        .get("call_id")
                        .or_else(|| item.get("id"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple()));
                    let name = item
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let arguments = match item.get("arguments") {
                        Some(Value::String(text)) => text.clone(),
                        Some(other) => other.to_string(),
                        None => "{}".to_string(),
                    };
                    if !name.is_empty() {
                        outcome.tool_calls.push(ToolCall {
                            id,
                            name,
                            arguments,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    outcome.finish_reason = Some(
        if outcome.tool_calls.is_empty() {
            "stop"
        } else {
            "tool_calls"
        }
        .to_string(),
    );
    let mut deltas = Vec::new();
    if !outcome.reasoning.is_empty() {
        deltas.push(StreamDelta::Reasoning(outcome.reasoning.clone()));
    }
    if !outcome.content.is_empty() {
        deltas.push(StreamDelta::Content(outcome.content.clone()));
    }
    Ok(deltas)
}

async fn stream_responses<F>(
    client: &reqwest::Client,
    config: &ProviderConfig,
    messages: &[Value],
    tools: &[Value],
    mut on_delta: &mut F,
) -> AppResult<StreamOutcome>
where
    F: FnMut(StreamDelta) + Send,
{
    let started = std::time::Instant::now();
    let mut first_token_ms: Option<i64> = None;
    let url = format!("{}/responses", config.base_url.trim_end_matches('/'));
    let (instructions, input) = to_responses_input(messages);
    let mut body = json!({
        "model": config.model,
        "input": input,
        "stream": true,
    });
    if let Some(effort) = config.thinking_effort.as_deref().and_then(reasoning_effort) {
        body["reasoning"] = json!({ "effort": effort, "summary": "auto" });
    }
    if let Some(instructions) = instructions {
        body["instructions"] = json!(instructions);
    }
    let response_tools = to_responses_tools(tools);
    if !response_tools.is_empty() {
        body["tools"] = Value::Array(response_tools);
        body["tool_choice"] = json!("auto");
    }
    let mut request = client
        .post(&url)
        .header("Accept", "text/event-stream")
        .json(&body);
    if !config.api_key.is_empty() {
        request = request.bearer_auth(&config.api_key);
    }
    let request = with_provider_headers(request, &config.base_url, Some(&config.session_id));
    let response = request
        .send()
        .await
        .map_err(|error| connect_error_message(&url, &error))?;
    let response = ensure_success(response, &url).await?;
    if content_type_is_json(&response) {
        let text = response.text().await?;
        mark_first_token(&mut first_token_ms, started);
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| AppError::msg(format!("无法解析模型响应：{error}")))?;
        let mut outcome = StreamOutcome::default();
        let deltas = responses_json_into(&mut outcome, &value)?;
        for delta in deltas {
            on_delta(delta);
        }
        outcome.first_token_ms = first_token_ms;
        if outcome.content.trim().is_empty()
            && outcome.reasoning.trim().is_empty()
            && outcome.tool_calls.is_empty()
        {
            return Err(AppError::msg("模型返回了空响应，请检查模型名称与接口地址"));
        }
        return Ok(outcome);
    }

    let mut state = ResponsesState::default();
    read_sse_data(response, |data| {
        mark_first_token(&mut first_token_ms, started);
        if data == "[DONE]" {
            state.done = true;
            return Ok(true);
        }
        let event: Value = serde_json::from_str(data)
            .map_err(|error| AppError::msg(format!("无法解析模型流数据：{error}")))?;
        for delta in state.apply_event(&event)? {
            on_delta(delta);
        }
        Ok(state.done)
    })
    .await?;

    let mut outcome = state.into_outcome();
    outcome.first_token_ms = first_token_ms;
    if outcome.content.trim().is_empty()
        && outcome.tool_calls.is_empty()
        && outcome.finish_reason.is_none()
    {
        return Err(AppError::msg("模型返回了空响应，请检查模型名称与接口地址"));
    }
    Ok(outcome)
}

// ---------- Anthropic Messages API ----------

#[derive(Debug, Default)]
struct AnthropicState {
    content: String,
    reasoning: String,
    finish_reason: Option<String>,
    calls: BTreeMap<u64, PendingCall>,
    usage: UsageNumbers,
    done: bool,
}

impl AnthropicState {
    fn apply_event(&mut self, event: &Value) -> AppResult<Vec<StreamDelta>> {
        let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
        let mut deltas = Vec::new();
        match kind {
            "message_start" => {
                if let Some(usage) = event.pointer("/message/usage") {
                    self.usage.merge(UsageNumbers::from_anthropic(usage));
                }
            }
            "content_block_start" => {
                let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
                if let Some(block) = event.get("content_block") {
                    match block.get("type").and_then(Value::as_str) {
                        Some("tool_use") => {
                            let entry = self.calls.entry(index).or_default();
                            if let Some(id) = block.get("id").and_then(Value::as_str) {
                                entry.id = id.to_string();
                            }
                            if let Some(name) = block.get("name").and_then(Value::as_str) {
                                entry.name = name.to_string();
                            }
                        }
                        Some("text") => {
                            if let Some(text) = block.get("text").and_then(Value::as_str)
                                && !text.is_empty()
                            {
                                self.content.push_str(text);
                                deltas.push(StreamDelta::Content(text.to_string()));
                            }
                        }
                        Some("thinking") => {
                            if let Some(text) = block.get("thinking").and_then(Value::as_str)
                                && !text.is_empty()
                            {
                                self.reasoning.push_str(text);
                                deltas.push(StreamDelta::Reasoning(text.to_string()));
                            }
                        }
                        _ => {}
                    }
                }
            }
            "content_block_delta" => {
                let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
                if let Some(delta) = event.get("delta") {
                    match delta.get("type").and_then(Value::as_str) {
                        Some("text_delta") => {
                            if let Some(text) = delta.get("text").and_then(Value::as_str)
                                && !text.is_empty()
                            {
                                self.content.push_str(text);
                                deltas.push(StreamDelta::Content(text.to_string()));
                            }
                        }
                        Some("thinking_delta") => {
                            if let Some(text) = delta.get("thinking").and_then(Value::as_str)
                                && !text.is_empty()
                            {
                                self.reasoning.push_str(text);
                                deltas.push(StreamDelta::Reasoning(text.to_string()));
                            }
                        }
                        Some("input_json_delta") => {
                            if let Some(partial) = delta.get("partial_json").and_then(Value::as_str) {
                                let entry = self.calls.entry(index).or_default();
                                entry.arguments.push_str(partial);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "message_delta" => {
                if let Some(usage) = event.get("usage") {
                    self.usage.merge(UsageNumbers::from_anthropic(usage));
                }
                if let Some(reason) = event
                    .pointer("/delta/stop_reason")
                    .and_then(Value::as_str)
                {
                    self.finish_reason = Some(
                        match reason {
                            "tool_use" => "tool_calls",
                            "end_turn" => "stop",
                            "max_tokens" => "length",
                            other => other,
                        }
                        .to_string(),
                    );
                }
            }
            "message_stop" => self.done = true,
            "error" => {
                let message = event
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .or_else(|| event.get("message").and_then(Value::as_str))
                    .unwrap_or("模型服务返回错误");
                return Err(AppError::msg(format!("模型服务错误：{message}")));
            }
            _ => {}
        }
        Ok(deltas)
    }

    fn into_outcome(self) -> StreamOutcome {
        let tool_calls = self
            .calls
            .into_iter()
            .map(|(index, pending)| {
                let name = pending.name.trim().to_string();
                let id = if pending.id.is_empty() {
                    format!("call_{}_{}", index, uuid::Uuid::new_v4().simple())
                } else {
                    pending.id
                };
                ToolCall {
                    id,
                    name,
                    arguments: if pending.arguments.trim().is_empty() {
                        "{}".to_string()
                    } else {
                        pending.arguments
                    },
                }
            })
            .filter(|call| !call.name.is_empty())
            .collect();
        StreamOutcome {
            content: self.content,
            reasoning: self.reasoning,
            tool_calls,
            finish_reason: self.finish_reason,
            input_tokens: self.usage.input_tokens,
            output_tokens: self.usage.output_tokens,
            cached_tokens: self.usage.cached_tokens,
            reasoning_tokens: self.usage.reasoning_tokens,
            first_token_ms: None,
            error: None,
        }
    }
}

pub fn anthropic_endpoint(base_url: &str, path: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/v1") {
        format!("{base}/{path}")
    } else {
        format!("{base}/v1/{path}")
    }
}

fn parse_arguments_object(arguments: &str) -> Value {
    serde_json::from_str::<Value>(arguments)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn push_anthropic_message(messages: &mut Vec<Value>, role: &str, blocks: Vec<Value>) {
    if blocks.is_empty() {
        return;
    }
    if let Some(last) = messages.last_mut()
        && last.get("role").and_then(Value::as_str) == Some(role)
        && let Some(content) = last.get_mut("content").and_then(Value::as_array_mut)
    {
        content.extend(blocks);
        return;
    }
    messages.push(json!({ "role": role, "content": blocks }));
}

fn parse_data_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    if !meta.contains(";base64") {
        return None;
    }
    let mime = meta.split(';').next().unwrap_or("").trim();
    if mime.is_empty() {
        return None;
    }
    Some((mime.to_string(), data.to_string()))
}

/// Converts OpenAI-style tool content (string or text/image_url parts) into Anthropic content blocks.
fn to_anthropic_tool_content(content: &Value) -> Value {
    let Some(parts) = content.as_array() else {
        return json!(content.as_str().unwrap_or(""));
    };
    let mut blocks = Vec::new();
    for part in parts {
        match part.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    blocks.push(json!({"type": "text", "text": text}));
                }
            }
            Some("image_url") => {
                let url = part
                    .pointer("/image_url/url")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if let Some((mime, data)) = parse_data_url(url) {
                    blocks.push(json!({
                        "type": "image",
                        "source": {"type": "base64", "media_type": mime, "data": data}
                    }));
                }
            }
            _ => {}
        }
    }
    if blocks.is_empty() {
        json!("")
    } else {
        Value::Array(blocks)
    }
}

fn to_anthropic_messages(messages: &[Value]) -> (Option<String>, Vec<Value>) {
    let mut system_parts: Vec<String> = Vec::new();
    let mut out: Vec<Value> = Vec::new();
    for message in messages {
        let role = message.get("role").and_then(Value::as_str).unwrap_or("");
        let content = message
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("");
        match role {
            "system" | "developer" => {
                if !content.is_empty() {
                    system_parts.push(content.to_string());
                }
            }
            "user" => {
                if !content.is_empty() {
                    push_anthropic_message(
                        &mut out,
                        "user",
                        vec![json!({"type": "text", "text": content})],
                    );
                }
            }
            "assistant" => {
                let mut blocks: Vec<Value> = Vec::new();
                if !content.is_empty() {
                    blocks.push(json!({"type": "text", "text": content}));
                }
                if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
                    for call in calls {
                        let id = call.get("id").and_then(Value::as_str).unwrap_or_default();
                        let name = call
                            .pointer("/function/name")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let arguments = call
                            .pointer("/function/arguments")
                            .and_then(Value::as_str)
                            .unwrap_or("{}");
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": id,
                            "name": name,
                            "input": parse_arguments_object(arguments),
                        }));
                    }
                }
                push_anthropic_message(&mut out, "assistant", blocks);
            }
            "tool" => {
                let tool_use_id = message
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let content_value =
                    to_anthropic_tool_content(message.get("content").unwrap_or(&Value::Null));
                push_anthropic_message(
                    &mut out,
                    "user",
                    vec![json!({
                        "type": "tool_result",
                        "tool_use_id": tool_use_id,
                        "content": content_value,
                    })],
                );
            }
            _ => {}
        }
    }
    if out
        .first()
        .and_then(|message| message.get("role"))
        .and_then(Value::as_str)
        == Some("assistant")
    {
        out.insert(
            0,
            json!({"role": "user", "content": [{"type": "text", "text": "请继续。"}]}),
        );
    }
    let system = if system_parts.is_empty() {
        None
    } else {
        Some(system_parts.join("\n\n"))
    };
    (system, out)
}

fn to_anthropic_tools(tools: &[Value]) -> Vec<Value> {
    tools
        .iter()
        .filter_map(|tool| {
            let function = tool.get("function")?;
            Some(json!({
                "name": function.get("name").cloned().unwrap_or(Value::Null),
                "description": function.get("description").cloned().unwrap_or_else(|| json!("")),
                "input_schema": function
                    .get("parameters")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
            }))
        })
        .collect()
}

fn anthropic_json_into(outcome: &mut StreamOutcome, value: &Value) -> AppResult<Vec<StreamDelta>> {
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("模型服务返回错误");
        return Err(AppError::msg(format!("模型服务错误：{message}")));
    }
    if let Some(usage) = value.get("usage") {
        UsageNumbers::from_anthropic(usage).apply_to(outcome);
    }
    if let Some(blocks) = value.get("content").and_then(Value::as_array) {
        for block in blocks {
            match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    if let Some(text) = block.get("text").and_then(Value::as_str) {
                        outcome.content.push_str(text);
                    }
                }
                Some("thinking") => {
                    if let Some(text) = block.get("thinking").and_then(Value::as_str) {
                        outcome.reasoning.push_str(text);
                    }
                }
                Some("tool_use") => {
                    let id = block
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple()));
                    let name = block
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let arguments = block
                        .get("input")
                        .map(Value::to_string)
                        .unwrap_or_else(|| "{}".to_string());
                    if !name.is_empty() {
                        outcome.tool_calls.push(ToolCall {
                            id,
                            name,
                            arguments,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    outcome.finish_reason = Some(
        match value.get("stop_reason").and_then(Value::as_str) {
            Some("tool_use") => "tool_calls",
            Some("end_turn") | None => {
                if outcome.tool_calls.is_empty() {
                    "stop"
                } else {
                    "tool_calls"
                }
            }
            Some("max_tokens") => "length",
            Some(other) => other,
        }
        .to_string(),
    );
    let mut deltas = Vec::new();
    if !outcome.reasoning.is_empty() {
        deltas.push(StreamDelta::Reasoning(outcome.reasoning.clone()));
    }
    if !outcome.content.is_empty() {
        deltas.push(StreamDelta::Content(outcome.content.clone()));
    }
    Ok(deltas)
}

async fn stream_anthropic<F>(
    client: &reqwest::Client,
    config: &ProviderConfig,
    messages: &[Value],
    tools: &[Value],
    mut on_delta: &mut F,
) -> AppResult<StreamOutcome>
where
    F: FnMut(StreamDelta) + Send,
{
    let started = std::time::Instant::now();
    let mut first_token_ms: Option<i64> = None;
    let url = anthropic_endpoint(&config.base_url, "messages");
    let (system, anthropic_messages) = to_anthropic_messages(messages);
    let mut body = json!({
        "model": config.model,
        "max_tokens": 4096,
        "messages": anthropic_messages,
        "stream": true,
    });
    if let Some(system) = system {
        body["system"] = json!(system);
    }
    let anthropic_tools = to_anthropic_tools(tools);
    if !anthropic_tools.is_empty() {
        body["tools"] = Value::Array(anthropic_tools);
        body["tool_choice"] = json!({"type": "auto"});
    }
    let mut request = client
        .post(&url)
        .header("Accept", "text/event-stream")
        .header("anthropic-version", "2023-06-01")
        .json(&body);
    if !config.api_key.is_empty() {
        request = request.header("x-api-key", &config.api_key);
    }
    let request = with_provider_headers(request, &config.base_url, Some(&config.session_id));
    let response = request
        .send()
        .await
        .map_err(|error| connect_error_message(&url, &error))?;
    let response = ensure_success(response, &url).await?;
    if content_type_is_json(&response) {
        let text = response.text().await?;
        mark_first_token(&mut first_token_ms, started);
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| AppError::msg(format!("无法解析模型响应：{error}")))?;
        let mut outcome = StreamOutcome::default();
        let deltas = anthropic_json_into(&mut outcome, &value)?;
        for delta in deltas {
            on_delta(delta);
        }
        outcome.first_token_ms = first_token_ms;
        if outcome.content.trim().is_empty()
            && outcome.reasoning.trim().is_empty()
            && outcome.tool_calls.is_empty()
        {
            return Err(AppError::msg("模型返回了空响应，请检查模型名称与接口地址"));
        }
        return Ok(outcome);
    }

    let mut state = AnthropicState::default();
    read_sse_data(response, |data| {
        mark_first_token(&mut first_token_ms, started);
        if data == "[DONE]" {
            state.done = true;
            return Ok(true);
        }
        let event: Value = serde_json::from_str(data)
            .map_err(|error| AppError::msg(format!("无法解析模型流数据：{error}")))?;
        for delta in state.apply_event(&event)? {
            on_delta(delta);
        }
        Ok(state.done)
    })
    .await?;

    let mut outcome = state.into_outcome();
    outcome.first_token_ms = first_token_ms;
    if outcome.content.trim().is_empty()
        && outcome.tool_calls.is_empty()
        && outcome.finish_reason.is_none()
    {
        return Err(AppError::msg("模型返回了空响应，请检查模型名称与接口地址"));
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn opencode_go_requests_include_session_and_identity_headers() {
        assert!(is_opencode_go(
            "https://opencode.ai/inference/go/openai/v1"
        ));
        assert!(is_opencode_go(
            "https://opencode.ai/inference/go/anthropic/v1"
        ));
        assert!(!is_opencode_go("https://api.example.com/v1"));
        assert!(!is_opencode_go("https://opencode.ai/zen/v1"));

        let client = reqwest::Client::new();
        let request = with_provider_headers(
            client.get("https://opencode.ai/inference/go/openai/v1/models"),
            "https://opencode.ai/inference/go/openai/v1",
            Some("session-123"),
        )
        .build()
        .unwrap();
        assert_eq!(
            request
                .headers()
                .get("x-opencode-session")
                .and_then(|value| value.to_str().ok()),
            Some("session-123")
        );
        assert!(request
            .headers()
            .get(reqwest::header::USER_AGENT)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("OpenWork/")));

        let other = with_provider_headers(
            client.get("https://api.example.com/v1/chat/completions"),
            "https://api.example.com/v1",
            Some("session-123"),
        )
        .build()
        .unwrap();
        assert!(other.headers().get("x-opencode-session").is_none());
    }

    #[test]
    fn deepseek_chat_requests_control_thinking_mode() {
        assert!(is_deepseek("https://api.deepseek.com"));
        assert!(is_deepseek("https://api.deepseek.com/v1"));
        assert!(!is_deepseek("https://api.example.com/v1"));

        let mut body = json!({"model": "deepseek-flash"});
        apply_chat_thinking_params(
            &mut body,
            "https://api.deepseek.com",
            "deepseek-flash",
            Some("medium"),
        );
        assert_eq!(body["thinking"], json!({"type": "enabled"}));
        assert_eq!(body["reasoning_effort"], "high");

        let mut body = json!({"model": "deepseek-v4-pro"});
        apply_chat_thinking_params(
            &mut body,
            "https://api.deepseek.com/v1",
            "deepseek-v4-pro",
            Some("max"),
        );
        assert_eq!(body["thinking"], json!({"type": "enabled"}));
        assert_eq!(body["reasoning_effort"], "max");

        let mut body = json!({"model": "deepseek-flash"});
        apply_chat_thinking_params(
            &mut body,
            "https://api.deepseek.com",
            "deepseek-flash",
            None,
        );
        assert_eq!(body["thinking"], json!({"type": "disabled"}));
        assert!(body.get("reasoning_effort").is_none());

        let mut body = json!({"model": "gpt-5"});
        apply_chat_thinking_params(
            &mut body,
            "https://api.openai.com/v1",
            "gpt-5",
            Some("high"),
        );
        assert_eq!(body["reasoning_effort"], "high");
        assert!(body.get("thinking").is_none());
    }

    #[test]
    fn usage_reads_deepseek_cache_hit_tokens() {
        let usage = json!({
            "prompt_tokens": 100,
            "completion_tokens": 20,
            "prompt_cache_hit_tokens": 64,
            "prompt_cache_miss_tokens": 36
        });
        let numbers = UsageNumbers::from_openai(&usage);
        assert_eq!(numbers.input_tokens, Some(100));
        assert_eq!(numbers.output_tokens, Some(20));
        assert_eq!(numbers.cached_tokens, Some(64));
    }

    #[test]
    fn stream_state_accumulates_text_and_tool_calls() {
        let mut state = StreamState::default();
        let chunks = [
            json!({"choices":[{"delta":{"reasoning_content":"先想一下"}}]}),
            json!({"choices":[{"delta":{"content":"你好，"}}]}),
            json!({"choices":[{"delta":{"content":"世界"},"finish_reason":null}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"file_write","arguments":"{\"path\":"}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.md\"}"}}]},"finish_reason":"tool_calls"}]}),
            json!({"choices":[],"usage":{"prompt_tokens":20,"completion_tokens":7,"total_tokens":27,"prompt_tokens_details":{"cached_tokens":5},"completion_tokens_details":{"reasoning_tokens":2}}}),
        ];
        let mut streamed = String::new();
        let mut streamed_reasoning = String::new();
        for chunk in &chunks {
            for delta in state.apply_chunk(chunk).unwrap() {
                match delta {
                    StreamDelta::Content(text) => streamed.push_str(&text),
                    StreamDelta::Reasoning(text) => streamed_reasoning.push_str(&text),
                }
            }
        }
        assert_eq!(streamed, "你好，世界");
        assert_eq!(streamed_reasoning, "先想一下");
        let outcome = state.finish();
        assert_eq!(outcome.content, "你好，世界");
        assert_eq!(outcome.reasoning, "先想一下");
        assert_eq!(outcome.tool_calls.len(), 1);
        assert_eq!(outcome.tool_calls[0].id, "call_1");
        assert_eq!(outcome.tool_calls[0].name, "file_write");
        assert_eq!(outcome.tool_calls[0].arguments, "{\"path\":\"a.md\"}");
        assert_eq!(outcome.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(outcome.input_tokens, Some(20));
        assert_eq!(outcome.output_tokens, Some(7));
        assert_eq!(outcome.cached_tokens, Some(5));
        assert_eq!(outcome.reasoning_tokens, Some(2));
        assert_eq!(outcome.output_token_count(), 7);
    }

    #[test]
    fn output_token_count_falls_back_to_estimation() {
        let outcome = StreamOutcome {
            content: "你好，世界".to_string(),
            tool_calls: vec![ToolCall {
                id: "call_1".to_string(),
                name: "file_read".to_string(),
                arguments: "{\"path\":\"a.md\"}".to_string(),
            }],
            ..Default::default()
        };
        let tokens = outcome.output_token_count();
        assert!(tokens > 0);
    }

    #[tokio::test]
    async fn stream_chat_reads_sse_from_mock_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let _ = socket.read(&mut buf).await;
            let body = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"周报\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"已生成\"}}]}\n\n",
                "data: [DONE]\n\n"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });

        let client = reqwest::Client::new();
        let config = ProviderConfig {
            api_type: "chat_completions".to_string(),
            base_url: format!("http://{addr}/v1"),
            api_key: "test-key".to_string(),
            model: "mock-model".to_string(),
            model_display_name: "mock-model".to_string(),
            thinking_effort: None,
            vision: false,
            session_id: "session-a".to_string(),
        };
        let received = Arc::new(Mutex::new(String::new()));
        let sink = received.clone();
        let outcome = stream_chat(
            &client,
            &config,
            &[json!({"role":"user","content":"写周报"})],
            &[],
            move |delta| {
                if let StreamDelta::Content(text) = delta {
                    sink.lock().unwrap().push_str(&text);
                }
            },
        )
        .await
        .unwrap();
        server.await.unwrap();
        assert_eq!(outcome.content, "周报已生成");
        assert!(outcome.tool_calls.is_empty());
        assert_eq!(*received.lock().unwrap(), "周报已生成");
    }

    #[tokio::test]
    async fn stream_chat_surfaces_http_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let _ = socket.read(&mut buf).await;
            let body = r#"{"error":{"message":"invalid api key"}}"#;
            let response = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let client = reqwest::Client::new();
        let config = ProviderConfig {
            api_type: "chat_completions".to_string(),
            base_url: format!("http://{addr}/v1"),
            api_key: String::new(),
            model: "m".to_string(),
            model_display_name: "m".to_string(),
            thinking_effort: None,
            vision: false,
            session_id: String::new(),
        };
        let error = stream_chat(&client, &config, &[], &[], |_| {})
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("HTTP 401"));
        assert!(error.contains("invalid api key"));
    }

    #[tokio::test]
    async fn stream_responses_reads_text_and_function_calls() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(String::new()));
        let captured_req = captured.clone();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let size = socket.read(&mut buf).await.unwrap_or(0);
            *captured_req.lock().unwrap() = String::from_utf8_lossy(&buf[..size]).to_string();
            let body = concat!(
                "data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"先想\"}\n\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"好的\"}\n\n",
                "data: {\"type\":\"response.output_item.added\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"call_id\":\"call_r1\",\"name\":\"file_list\",\"arguments\":\"\"}}\n\n",
                "data: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":1,\"delta\":\"{\\\"path\\\":\\\"\\\"}\"}\n\n",
                "data: {\"type\":\"response.completed\",\"response\":{\"output\":[],\"usage\":{\"input_tokens\":18,\"output_tokens\":12,\"input_tokens_details\":{\"cached_tokens\":4},\"output_tokens_details\":{\"reasoning_tokens\":3}}}}\n\n"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let client = reqwest::Client::new();
        let config = ProviderConfig {
            api_type: API_TYPE_RESPONSES.to_string(),
            base_url: format!("http://{addr}/v1"),
            api_key: "sk-responses".to_string(),
            model: "gpt-5".to_string(),
            model_display_name: "gpt-5".to_string(),
            thinking_effort: None,
            vision: false,
            session_id: "session-r".to_string(),
        };
        let mut streamed = String::new();
        let mut streamed_reasoning = String::new();
        let outcome = stream_chat(
            &client,
            &config,
            &[
                json!({"role": "system", "content": "sys"}),
                json!({"role": "user", "content": "hi"}),
            ],
            &[json!({"type": "function", "function": {"name": "file_list", "description": "d", "parameters": {"type": "object"}}})],
            |delta| match delta {
                StreamDelta::Content(text) => streamed.push_str(&text),
                StreamDelta::Reasoning(text) => streamed_reasoning.push_str(&text),
            },
        )
        .await
        .unwrap();
        server.await.unwrap();
        assert_eq!(streamed, "好的");
        assert_eq!(streamed_reasoning, "先想");
        assert_eq!(outcome.content, "好的");
        assert_eq!(outcome.reasoning, "先想");
        assert_eq!(outcome.tool_calls.len(), 1);
        assert_eq!(outcome.tool_calls[0].id, "call_r1");
        assert_eq!(outcome.tool_calls[0].name, "file_list");
        assert_eq!(outcome.tool_calls[0].arguments, "{\"path\":\"\"}");
        assert_eq!(outcome.input_tokens, Some(18));
        assert_eq!(outcome.output_tokens, Some(12));
        assert_eq!(outcome.cached_tokens, Some(4));
        assert_eq!(outcome.reasoning_tokens, Some(3));
        let request = captured.lock().unwrap().clone();
        let request_lower = request.to_lowercase();
        assert!(request.contains("POST /v1/responses"));
        assert!(request_lower.contains("authorization: bearer sk-responses"));
        assert!(request.contains("\"instructions\":\"sys\""));
        assert!(request.contains("\"stream\":true"));
    }

    #[tokio::test]
    async fn stream_anthropic_reads_text_and_tool_use() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(String::new()));
        let captured_req = captured.clone();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let size = socket.read(&mut buf).await.unwrap_or(0);
            *captured_req.lock().unwrap() = String::from_utf8_lossy(&buf[..size]).to_string();
            let body = concat!(
                "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"cache_read_input_tokens\":5,\"output_tokens\":1}}}\n\n",
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"先想\"}}\n\n",
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"写好了\"}}\n\n",
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"file_write\"}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"a.md\\\"}\"}}\n\n",
                "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":15}}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let client = reqwest::Client::new();
        let config = ProviderConfig {
            api_type: API_TYPE_ANTHROPIC.to_string(),
            base_url: format!("http://{addr}"),
            api_key: "sk-ant".to_string(),
            model: "claude-sonnet-4-5".to_string(),
            model_display_name: "claude-sonnet-4-5".to_string(),
            thinking_effort: None,
            vision: false,
            session_id: "session-c".to_string(),
        };
        let mut streamed = String::new();
        let mut streamed_reasoning = String::new();
        let outcome = stream_chat(
            &client,
            &config,
            &[
                json!({"role": "system", "content": "sys"}),
                json!({"role": "user", "content": "hi"}),
                json!({"role": "assistant", "content": null, "tool_calls": [{"id": "toolu_0", "type": "function", "function": {"name": "file_list", "arguments": "{}"}}]}),
                json!({"role": "tool", "tool_call_id": "toolu_0", "content": "3 files"}),
            ],
            &[json!({"type": "function", "function": {"name": "file_write", "description": "d", "parameters": {"type": "object"}}})],
            |delta| match delta {
                StreamDelta::Content(text) => streamed.push_str(&text),
                StreamDelta::Reasoning(text) => streamed_reasoning.push_str(&text),
            },
        )
        .await
        .unwrap();
        server.await.unwrap();
        assert_eq!(streamed, "写好了");
        assert_eq!(streamed_reasoning, "先想");
        assert_eq!(outcome.content, "写好了");
        assert_eq!(outcome.reasoning, "先想");
        assert_eq!(outcome.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(outcome.tool_calls.len(), 1);
        assert_eq!(outcome.tool_calls[0].id, "toolu_1");
        assert_eq!(outcome.tool_calls[0].name, "file_write");
        assert_eq!(outcome.tool_calls[0].arguments, "{\"path\":\"a.md\"}");
        assert_eq!(outcome.input_tokens, Some(15));
        assert_eq!(outcome.cached_tokens, Some(5));
        assert_eq!(outcome.output_tokens, Some(15));
        let request = captured.lock().unwrap().clone();
        assert!(request.contains("POST /v1/messages"));
        assert!(request.contains("x-api-key: sk-ant"));
        assert!(request.contains("anthropic-version: 2023-06-01"));
        assert!(request.contains("\"tool_result\""));
        assert!(request.contains("\"input_schema\""));
    }

    #[test]
    fn anthropic_messages_merge_consecutive_tool_results() {
        let messages = vec![
            json!({"role": "system", "content": "sys"}),
            json!({"role": "user", "content": "go"}),
            json!({"role": "assistant", "content": null, "tool_calls": [
                {"id": "t1", "type": "function", "function": {"name": "a", "arguments": "{\"x\":1}"}},
                {"id": "t2", "type": "function", "function": {"name": "b", "arguments": "{}"}}
            ]}),
            json!({"role": "tool", "tool_call_id": "t1", "content": "r1"}),
            json!({"role": "tool", "tool_call_id": "t2", "content": "r2"}),
        ];
        let (system, converted) = to_anthropic_messages(&messages);
        assert_eq!(system.as_deref(), Some("sys"));
        assert_eq!(converted.len(), 3);
        assert_eq!(converted[1]["role"], "assistant");
        assert_eq!(converted[1]["content"][0]["type"], "tool_use");
        assert_eq!(converted[1]["content"][0]["input"]["x"], 1);
        assert_eq!(converted[2]["role"], "user");
        assert_eq!(converted[2]["content"].as_array().unwrap().len(), 2);
        assert_eq!(converted[2]["content"][0]["tool_use_id"], "t1");
    }

    #[test]
    fn multimodal_tool_content_converts_for_anthropic_and_responses() {
        let messages = vec![
            json!({"role": "user", "content": "看下图片"}),
            json!({"role": "assistant", "content": null, "tool_calls": [
                {"id": "t1", "type": "function", "function": {"name": "file_read", "arguments": "{}"}}
            ]}),
            json!({"role": "tool", "tool_call_id": "t1", "content": [
                {"type": "text", "text": "图片文件 a.png"},
                {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAAA"}}
            ]}),
        ];

        let (_system, converted) = to_anthropic_messages(&messages);
        let tool_message = converted.last().unwrap();
        let tool_result = &tool_message["content"][0];
        assert_eq!(tool_result["type"], "tool_result");
        let blocks = tool_result["content"].as_array().unwrap();
        assert_eq!(blocks[0]["type"], "text");
        assert_eq!(blocks[0]["text"], "图片文件 a.png");
        assert_eq!(blocks[1]["type"], "image");
        assert_eq!(blocks[1]["source"]["type"], "base64");
        assert_eq!(blocks[1]["source"]["media_type"], "image/png");
        assert_eq!(blocks[1]["source"]["data"], "AAAA");

        let (_instructions, input) = to_responses_input(&messages);
        let output = input
            .iter()
            .find(|item| item["type"] == "function_call_output")
            .expect("function call output should exist");
        let parts = output["output"].as_array().unwrap();
        assert_eq!(parts[0]["type"], "input_text");
        assert_eq!(parts[0]["text"], "图片文件 a.png");
        assert_eq!(parts[1]["type"], "input_image");
        assert_eq!(parts[1]["image_url"], "data:image/png;base64,AAAA");
    }

    #[test]
    fn retry_delay_handles_transient_and_permanent_errors() {
        let server = "模型服务返回 HTTP 503：overloaded";
        assert_eq!(retry_delay(server, 0), Some(Duration::from_secs(1)));
        assert_eq!(retry_delay(server, 2), Some(Duration::from_secs(4)));
        assert_eq!(retry_delay(server, 3), None);

        let limited = "模型服务返回 HTTP 429：slow down（Retry-After: 12）";
        assert_eq!(retry_delay(limited, 0), Some(Duration::from_secs(12)));
        let capped = "模型服务返回 HTTP 429：slow down（Retry-After: 600）";
        assert_eq!(retry_delay(capped, 0), Some(Duration::from_secs(60)));

        let bad_request = "模型服务返回 HTTP 400：bad request";
        assert_eq!(retry_delay(bad_request, 0), None);

        let dns = "无法连接模型服务（https://x）：error sending request for url (https://x)：client error (Connect)：dns error：failed to lookup address information";
        assert_eq!(retry_delay(dns, 0), None);

        let invalid_url = "无法连接模型服务（x）：builder error for url (x)";
        assert_eq!(retry_delay(invalid_url, 0), None);

        let idle = "读取模型流失败：90 秒内未收到模型数据";
        assert_eq!(retry_delay(idle, 0), Some(Duration::from_secs(1)));
    }

    #[tokio::test]
    async fn stream_chunk_times_out_when_idle() {
        let mut stalled = futures_util::stream::pending::<Result<Vec<u8>, String>>();
        let error = next_stream_chunk(&mut stalled, Duration::from_millis(10))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("读取模型流失败"));

        let mut broken = futures_util::stream::iter(vec![Err::<Vec<u8>, String>("reset".into())]);
        let error = next_stream_chunk(&mut broken, Duration::from_secs(1))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("reset"));

        let mut chunks = futures_util::stream::iter(vec![Ok::<Vec<u8>, String>(vec![1u8])]);
        assert_eq!(
            next_stream_chunk(&mut chunks, Duration::from_secs(1))
                .await
                .unwrap(),
            Some(vec![1u8])
        );
        assert_eq!(
            next_stream_chunk(&mut chunks, Duration::from_secs(1))
                .await
                .unwrap(),
            None
        );
    }
}
