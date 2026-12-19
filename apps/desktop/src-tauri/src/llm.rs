use std::collections::BTreeMap;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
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
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: Option<String>,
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
    finish_reason: Option<String>,
    calls: BTreeMap<u64, PendingCall>,
}

impl StreamState {
    /// Applies one parsed chunk and returns the text deltas that should be streamed to the UI.
    pub fn apply_chunk(&mut self, chunk: &Value) -> AppResult<Vec<String>> {
        if let Some(error) = chunk.get("error") {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("模型服务返回错误");
            return Err(AppError::msg(format!("模型服务错误：{message}")));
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
        if let Some(text) = delta.get("content").and_then(Value::as_str)
            && !text.is_empty()
        {
            self.content.push_str(text);
            deltas.push(text.to_string());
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
            tool_calls,
            finish_reason: self.finish_reason,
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

fn full_response_into(outcome: &mut StreamOutcome, value: &Value) -> AppResult<Vec<String>> {
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("模型服务返回错误");
        return Err(AppError::msg(format!("模型服务错误：{message}")));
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
    if let Some(content) = message.get("content").and_then(Value::as_str)
        && !content.is_empty()
    {
        outcome.content = content.to_string();
        deltas.push(content.to_string());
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

fn handle_sse_line(state: &mut StreamState, raw_line: &[u8]) -> AppResult<(Vec<String>, bool)> {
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

/// Streams a chat completion from any OpenAI-compatible endpoint.
/// `messages` and `tools` are already in OpenAI wire format.
pub async fn stream_chat<F>(
    client: &reqwest::Client,
    config: &ProviderConfig,
    messages: &[Value],
    tools: &[Value],
    mut on_content: F,
) -> AppResult<StreamOutcome>
where
    F: FnMut(&str) + Send,
{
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

    let mut request = client
        .post(&url)
        .header("Accept", "text/event-stream")
        .json(&body);
    if !config.api_key.is_empty() {
        request = request.bearer_auth(&config.api_key);
    }

    let response = request
        .send()
        .await
        .map_err(|error| AppError::msg(format!("无法连接模型服务（{url}）：{error}")))?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        let detail = extract_error_message(&text);
        let hint = if status.as_u16() == 401 || status.as_u16() == 403 {
            "，请检查 API Key"
        } else if status.as_u16() == 404 {
            "，请检查 Base URL 与模型名称"
        } else {
            ""
        };
        return Err(AppError::msg(format!(
            "模型服务返回 HTTP {}：{}{}",
            status.as_u16(),
            detail,
            hint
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
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| AppError::msg(format!("无法解析模型响应：{error}")))?;
        let mut outcome = StreamOutcome::default();
        let deltas = full_response_into(&mut outcome, &value)?;
        for delta in &deltas {
            on_content(delta);
        }
        return Ok(outcome);
    }

    let mut state = StreamState::default();
    let mut buffer: Vec<u8> = Vec::new();
    let mut stream = response.bytes_stream();
    let mut saw_done = false;

    'outer: while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|error| AppError::msg(format!("读取模型流失败：{error}")))?;
        buffer.extend_from_slice(&bytes);
        loop {
            let Some(position) = buffer.iter().position(|&b| b == b'\n') else {
                break;
            };
            let line: Vec<u8> = buffer.drain(..=position).collect();
            let (deltas, done) = handle_sse_line(&mut state, &line)?;
            for delta in &deltas {
                on_content(delta);
            }
            if done {
                saw_done = true;
                break 'outer;
            }
        }
    }

    if !saw_done && !buffer.is_empty() {
        let (deltas, _) = handle_sse_line(&mut state, &buffer)?;
        for delta in &deltas {
            on_content(delta);
        }
    }

    let outcome = state.finish();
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
    fn stream_state_accumulates_text_and_tool_calls() {
        let mut state = StreamState::default();
        let chunks = [
            json!({"choices":[{"delta":{"content":"你好，"}}]}),
            json!({"choices":[{"delta":{"content":"世界"},"finish_reason":null}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"file_write","arguments":"{\"path\":"}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.md\"}"}}]},"finish_reason":"tool_calls"}]}),
            json!({"choices":[],"usage":{"total_tokens":10}}),
        ];
        let mut streamed = String::new();
        for chunk in &chunks {
            for delta in state.apply_chunk(chunk).unwrap() {
                streamed.push_str(&delta);
            }
        }
        assert_eq!(streamed, "你好，世界");
        let outcome = state.finish();
        assert_eq!(outcome.content, "你好，世界");
        assert_eq!(outcome.tool_calls.len(), 1);
        assert_eq!(outcome.tool_calls[0].id, "call_1");
        assert_eq!(outcome.tool_calls[0].name, "file_write");
        assert_eq!(outcome.tool_calls[0].arguments, "{\"path\":\"a.md\"}");
        assert_eq!(outcome.finish_reason.as_deref(), Some("tool_calls"));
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
            base_url: format!("http://{addr}/v1"),
            api_key: "test-key".to_string(),
            model: "mock-model".to_string(),
        };
        let received = Arc::new(Mutex::new(String::new()));
        let sink = received.clone();
        let outcome = stream_chat(
            &client,
            &config,
            &[json!({"role":"user","content":"写周报"})],
            &[],
            move |delta| sink.lock().unwrap().push_str(delta),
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
            base_url: format!("http://{addr}/v1"),
            api_key: String::new(),
            model: "m".to_string(),
        };
        let error = stream_chat(&client, &config, &[], &[], |_| {})
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("HTTP 401"));
        assert!(error.contains("invalid api key"));
    }
}
