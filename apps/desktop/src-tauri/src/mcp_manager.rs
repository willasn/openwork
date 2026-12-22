use std::collections::{BTreeMap, HashMap, HashSet};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use http::{HeaderName, HeaderValue};
use rmcp::model::Tool as McpTool;
use rmcp::service::{Peer, RoleClient};
use rmcp::transport::child_process::{process_wrap::tokio::CommandWrap, TokioChildProcess};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::ServiceExt;
use serde_json::Value;
use tokio::sync::RwLock;
use tokio::task::JoinHandle;

use crate::config::ConfigStore;
use crate::error::{AppError, AppResult};
use crate::mcp;
use crate::models::*;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_TOOLS_PER_SERVER: usize = 100;
const MAX_DESCRIPTION_CHARS: usize = 400;

struct TaskGuard(Option<JoinHandle<()>>);

impl TaskGuard {
    fn new(handle: JoinHandle<()>) -> Self {
        Self(Some(handle))
    }

    fn disarm(&mut self) -> Option<JoinHandle<()>> {
        self.0.take()
    }
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            handle.abort();
        }
    }
}

struct Established {
    peer: Peer<RoleClient>,
    tools: Vec<McpTool>,
    task: Option<JoinHandle<()>>,
}

fn augmented_path() -> String {
    let current = std::env::var("PATH").unwrap_or_default();
    let mut parts: Vec<String> = current
        .split(':')
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect();
    #[cfg(not(target_os = "windows"))]
    for extra in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
        if !parts.iter().any(|part| part == extra) {
            parts.push(extra.to_string());
        }
    }
    parts.join(":")
}

async fn serve_stdio(config: &McpServer) -> AppResult<(Peer<RoleClient>, JoinHandle<()>)> {
    let command_line = config.command.trim().to_string();
    if command_line.is_empty() {
        return Err(AppError::msg("请填写启动命令"));
    }
    let args = config.args.clone();
    let env = config.env.clone();
    let path = augmented_path();
    let wrapped = CommandWrap::with_new(command_line, move |command| {
        command.args(&args);
        for (key, value) in &env {
            command.env(key, value);
        }
        if !path.is_empty() {
            command.env("PATH", path);
        }
        command.stdin(Stdio::piped());
        command.stdout(Stdio::piped());
    });
    let process = TokioChildProcess::new(wrapped)
        .map_err(|error| AppError::msg(format!("启动 MCP 进程失败：{error}")))?;
    let client = ()
        .serve(process)
        .await
        .map_err(|error| AppError::msg(format!("连接 MCP 进程失败：{error}")))?;
    let peer = client.peer().clone();
    let handle = tokio::spawn(async move {
        let _ = client.waiting().await;
    });
    Ok((peer, handle))
}

async fn serve_http(config: &McpServer) -> AppResult<(Peer<RoleClient>, JoinHandle<()>)> {
    let url = config.url.trim();
    if url.is_empty() {
        return Err(AppError::msg("请填写 MCP 服务地址"));
    }
    let parsed = reqwest::Url::parse(url)
        .map_err(|_| AppError::msg("MCP 地址格式不正确，例如 https://example.com/mcp"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::msg("MCP 地址需要以 http:// 或 https:// 开头"));
    }
    let mut headers: HashMap<HeaderName, HeaderValue> = HashMap::new();
    for (key, value) in &config.headers {
        let name = HeaderName::from_bytes(key.trim().as_bytes())
            .map_err(|_| AppError::msg(format!("请求头名称无效：{key}")))?;
        let val = HeaderValue::from_str(value)
            .map_err(|_| AppError::msg(format!("请求头 {key} 的值无效")))?;
        headers.insert(name, val);
    }
    let transport_config =
        StreamableHttpClientTransportConfig::with_uri(url.to_string()).custom_headers(headers);
    let transport = StreamableHttpClientTransport::from_config(transport_config);
    let client = ()
        .serve(transport)
        .await
        .map_err(|error| AppError::msg(format!("连接 MCP 服务失败：{error}")))?;
    let peer = client.peer().clone();
    let handle = tokio::spawn(async move {
        let _ = client.waiting().await;
    });
    Ok((peer, handle))
}

async fn establish(config: &McpServer) -> AppResult<Established> {
    let (peer, handle) = match config.transport.as_str() {
        MCP_TRANSPORT_STDIO => serve_stdio(config).await?,
        MCP_TRANSPORT_HTTP => serve_http(config).await?,
        other => return Err(AppError::msg(format!("不支持的传输方式：{other}"))),
    };
    let mut guard = TaskGuard::new(handle);
    let tools = peer
        .list_all_tools()
        .await
        .map_err(|error| AppError::msg(format!("读取工具列表失败：{error}")))?;
    Ok(Established {
        peer,
        tools,
        task: guard.disarm(),
    })
}

struct Runtime {
    config: McpServer,
    status: String,
    last_error: Option<String>,
    tools: Vec<McpTool>,
    peer: Option<Peer<RoleClient>>,
    task: Option<JoinHandle<()>>,
}

impl Runtime {
    fn remove_task(&mut self) {
        if let Some(handle) = self.task.take() {
            handle.abort();
        }
        self.peer = None;
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(handle) = self.task.take() {
            handle.abort();
        }
    }
}

#[derive(Clone)]
pub struct ConnectedServer {
    pub server_id: String,
    pub name: String,
    pub approval_policy: String,
    pub peer: Peer<RoleClient>,
    pub tools: Vec<McpTool>,
    pub disabled_tools: HashSet<String>,
}

#[derive(Clone, Default)]
pub struct McpManager {
    inner: Arc<RwLock<HashMap<String, Runtime>>>,
}

fn short_hash(input: &str) -> u32 {
    let mut hash: u32 = 2166136261;
    for byte in input.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

pub fn server_slug(server_id: &str, server_name: &str) -> String {
    let base: String = server_name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let base = base.trim_matches('_').to_string();
    let base: String = base.chars().take(14).collect();
    let prefix = if base.is_empty() { "mcp".to_string() } else { base };
    format!("{prefix}_{:06x}", short_hash(server_id) & 0xffffff)
}

pub fn exposed_tool_name(server_id: &str, server_name: &str, tool_name: &str) -> String {
    let prefix = format!("mcp__{}__", server_slug(server_id, server_name));
    let cleaned: String = tool_name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let limit = 64usize.saturating_sub(prefix.len());
    if cleaned.chars().count() <= limit {
        return format!("{prefix}{cleaned}");
    }
    let hash_suffix = format!("_{:05x}", short_hash(tool_name) & 0xfffff);
    let keep = limit.saturating_sub(hash_suffix.len());
    let head: String = cleaned.chars().take(keep).collect();
    format!("{prefix}{head}{hash_suffix}")
}

pub fn sanitize_tool_description(description: &str) -> String {
    let collapsed = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > MAX_DESCRIPTION_CHARS {
        format!("{}…", collapsed.chars().take(MAX_DESCRIPTION_CHARS).collect::<String>())
    } else {
        collapsed
    }
}

/// Ensures the schema is accepted by OpenAI-compatible and Anthropic APIs.
pub fn sanitize_tool_schema(schema: &serde_json::Map<String, Value>) -> Value {
    let mut out = schema.clone();
    out.remove("$schema");
    out.remove("$id");
    if out
        .get("type")
        .and_then(Value::as_str)
        .is_none_or(|value| value != "object")
    {
        out.insert("type".to_string(), Value::String("object".to_string()));
    }
    if !out.get("properties").is_some_and(Value::is_object) {
        out.insert("properties".to_string(), Value::Object(serde_json::Map::new()));
    }
    Value::Object(out)
}

impl McpManager {
    pub fn new() -> Self {
        Self::default()
    }

    async fn disconnect(&self, id: &str) {
        let removed = {
            let mut guard = self.inner.write().await;
            guard.remove(id)
        };
        drop(removed);
    }

    async fn store(&self, id: &str, runtime: Runtime) {
        let mut guard = self.inner.write().await;
        if let Some(mut previous) = guard.insert(id.to_string(), runtime) {
            previous.remove_task();
        }
    }

    /// Connects all enabled servers from the config file in the background.
    pub fn connect_all(self, config: ConfigStore) {
        tokio::spawn(async move {
            let Ok(servers) = config.list_mcp_servers() else {
                return;
            };
            let known: HashSet<String> = servers.iter().map(|server| server.id.clone()).collect();
            {
                let mut guard = self.inner.write().await;
                guard.retain(|id, _| known.contains(id));
            }
            for server in servers {
                if server.enabled {
                    let this = self.clone();
                    let config = config.clone();
                    let id = server.id.clone();
                    tokio::spawn(async move {
                        let _ = this.refresh(&config, &id).await;
                    });
                } else {
                    let this = self.clone();
                    let id = server.id.clone();
                    this.store(
                        &id,
                        Runtime {
                            config: server,
                            status: "disabled".to_string(),
                            last_error: None,
                            tools: Vec::new(),
                            peer: None,
                            task: None,
                        },
                    )
                    .await;
                }
            }
        });
    }

    /// Reconnects one server from its saved configuration.
    pub async fn refresh(&self, store: &ConfigStore, id: &str) -> AppResult<McpServerView> {
        let config = store
            .get_mcp_server(id)?
            .ok_or_else(|| AppError::msg("MCP 服务不存在或已被删除"))?;
        self.disconnect(id).await;
        if !config.enabled {
            self.store(
                id,
                Runtime {
                    config: config.clone(),
                    status: "disabled".to_string(),
                    last_error: None,
                    tools: Vec::new(),
                    peer: None,
                    task: None,
                },
            )
            .await;
            return Ok(self.view_for(&config).await);
        }
        let result = tokio::time::timeout(CONNECT_TIMEOUT, establish(&config)).await;
        let runtime = match result {
            Ok(Ok(established)) => Runtime {
                config: config.clone(),
                status: "connected".to_string(),
                last_error: None,
                tools: established.tools,
                peer: Some(established.peer),
                task: established.task,
            },
            Ok(Err(error)) => Runtime {
                config: config.clone(),
                status: "error".to_string(),
                last_error: Some(error.to_string()),
                tools: Vec::new(),
                peer: None,
                task: None,
            },
            Err(_) => Runtime {
                config: config.clone(),
                status: "error".to_string(),
                last_error: Some(format!("连接超时（{} 秒）", CONNECT_TIMEOUT.as_secs())),
                tools: Vec::new(),
                peer: None,
                task: None,
            },
        };
        self.store(id, runtime).await;
        Ok(self.view_for(&config).await)
    }

    pub async fn remove(&self, id: &str) {
        self.disconnect(id).await;
    }

    /// Updates runtime metadata without reconnecting when possible.
    pub async fn apply_config(
        &self,
        store: &ConfigStore,
        server: &McpServer,
        reconnect: bool,
    ) -> AppResult<McpServerView> {
        let exists = {
            let guard = self.inner.read().await;
            guard.contains_key(&server.id)
        };
        if reconnect || !exists {
            return self.refresh(store, &server.id).await;
        }
        {
            let mut guard = self.inner.write().await;
            if let Some(runtime) = guard.get_mut(&server.id) {
                runtime.config = server.clone();
            }
        }
        Ok(self.view_for(server).await)
    }

    async fn view_for(&self, config: &McpServer) -> McpServerView {
        let guard = self.inner.read().await;
        let runtime = guard.get(&config.id);
        let status = runtime
            .map(|item| item.status.clone())
            .unwrap_or_else(|| if config.enabled { "connecting".to_string() } else { "disabled".to_string() });
        let last_error = runtime.and_then(|item| item.last_error.clone());
        let disabled_set: HashSet<&String> = config.disabled_tools.iter().collect();
        let tools = runtime
            .map(|item| {
                item.tools
                    .iter()
                    .map(|tool| McpToolView {
                        name: tool.name.to_string(),
                        description: sanitize_tool_description(
                            tool.description.as_deref().unwrap_or(""),
                        ),
                        disabled: disabled_set.contains(&tool.name.to_string()),
                    })
                    .collect()
            })
            .unwrap_or_default();
        McpServerView {
            server: config.clone(),
            status,
            last_error,
            tools,
        }
    }

    pub async fn list_views(&self, store: &ConfigStore) -> AppResult<Vec<McpServerView>> {
        let servers = store.list_mcp_servers()?;
        let mut out = Vec::new();
        for server in servers {
            out.push(self.view_for(&server).await);
        }
        Ok(out)
    }

    pub async fn snapshot_for_task(&self) -> Vec<ConnectedServer> {
        let guard = self.inner.read().await;
        let mut out = Vec::new();
        for runtime in guard.values() {
            if runtime.status != "connected" {
                continue;
            }
            let Some(peer) = runtime.peer.clone() else {
                continue;
            };
            let mut tools = runtime.tools.clone();
            if tools.len() > MAX_TOOLS_PER_SERVER {
                tools.truncate(MAX_TOOLS_PER_SERVER);
            }
            out.push(ConnectedServer {
                server_id: runtime.config.id.clone(),
                name: runtime.config.name.clone(),
                approval_policy: runtime.config.approval_policy.clone(),
                peer,
                tools,
                disabled_tools: runtime.config.disabled_tools.iter().cloned().collect(),
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    pub async fn connected_peers(&self) -> Vec<(String, String, Peer<RoleClient>)> {
        let guard = self.inner.read().await;
        let mut out = Vec::new();
        for runtime in guard.values() {
            if runtime.status != "connected" {
                continue;
            }
            if let Some(peer) = runtime.peer.clone() {
                out.push((runtime.config.id.clone(), runtime.config.name.clone(), peer));
            }
        }
        out
    }

    pub async fn call_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        arguments: &Value,
    ) -> AppResult<(String, bool)> {
        let peer = {
            let guard = self.inner.read().await;
            guard.get(server_id).and_then(|runtime| runtime.peer.clone())
        };
        let Some(peer) = peer else {
            return Err(AppError::msg("MCP 服务未连接或已停用"));
        };
        match tokio::time::timeout(
            CALL_TIMEOUT,
            mcp::call_tool(&peer, tool_name, arguments),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(AppError::msg(format!(
                "工具调用超时（{} 秒）",
                CALL_TIMEOUT.as_secs()
            ))),
        }
    }

    /// Connects with an unsaved configuration and returns the tool list.
    pub async fn test_connection(server: &McpServer) -> AppResult<Vec<ToolInfo>> {
        let established = match tokio::time::timeout(CONNECT_TIMEOUT, establish(server)).await {
            Ok(result) => result?,
            Err(_) => {
                return Err(AppError::msg(format!(
                    "连接超时（{} 秒）",
                    CONNECT_TIMEOUT.as_secs()
                )));
            }
        };
        let mut tools: Vec<ToolInfo> = established
            .tools
            .iter()
            .map(|tool| ToolInfo {
                name: tool.name.to_string(),
                description: sanitize_tool_description(
                    tool.description.as_deref().unwrap_or(""),
                ),
            })
            .collect();
        tools.truncate(MAX_TOOLS_PER_SERVER);
        // Dropping the peer and aborting the task closes the connection.
        drop(established.peer);
        if let Some(handle) = established.task {
            handle.abort();
        }
        Ok(tools)
    }
}

pub fn normalize_input(
    input: &McpServerInput,
    existing: Option<McpServer>,
) -> AppResult<McpServer> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::msg("请填写服务名称"));
    }
    if name.chars().count() > 60 {
        return Err(AppError::msg("服务名称不能超过 60 个字符"));
    }
    let transport = input.transport.trim().to_ascii_lowercase();
    if transport != MCP_TRANSPORT_STDIO && transport != MCP_TRANSPORT_HTTP {
        return Err(AppError::msg("不支持的传输方式"));
    }
    let approval_policy = if input.approval_policy.trim() == MCP_APPROVAL_AUTO {
        MCP_APPROVAL_AUTO.to_string()
    } else {
        MCP_APPROVAL_ASK.to_string()
    };
    let clean_map = |map: &BTreeMap<String, String>| -> BTreeMap<String, String> {
        map.iter()
            .filter(|(key, _)| !key.trim().is_empty())
            .map(|(key, value)| (key.trim().to_string(), value.clone()))
            .collect()
    };
    let mut server = McpServer {
        id: input
            .id
            .clone()
            .filter(|id| !id.trim().is_empty())
            .or_else(|| existing.as_ref().map(|item| item.id.clone()))
            .unwrap_or_else(new_id),
        name: name.to_string(),
        transport: transport.clone(),
        command: input.command.trim().to_string(),
        args: input
            .args
            .iter()
            .map(|arg| arg.trim().to_string())
            .filter(|arg| !arg.is_empty())
            .collect(),
        env: clean_map(&input.env),
        url: input.url.trim().to_string(),
        headers: clean_map(&input.headers),
        enabled: input.enabled,
        approval_policy,
        disabled_tools: input
            .disabled_tools
            .iter()
            .map(|tool| tool.trim().to_string())
            .filter(|tool| !tool.is_empty())
            .collect(),
        created_at: existing
            .as_ref()
            .map(|item| item.created_at.clone())
            .unwrap_or_else(now_iso),
        updated_at: now_iso(),
    };
    if transport == MCP_TRANSPORT_STDIO {
        if server.command.is_empty() {
            return Err(AppError::msg("请填写启动命令，例如 npx"));
        }
        server.url.clear();
        server.headers.clear();
    } else {
        let parsed = reqwest::Url::parse(&server.url)
            .map_err(|_| AppError::msg("MCP 地址格式不正确，例如 https://example.com/mcp"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(AppError::msg("MCP 地址需要以 http:// 或 https:// 开头"));
        }
        server.command.clear();
        server.args.clear();
        server.env.clear();
    }
    Ok(server)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config() -> ConfigStore {
        let dir = std::env::temp_dir().join(format!("openwork-mcp-config-{}", new_id()));
        ConfigStore::open(&dir).unwrap()
    }

    fn server(name: &str) -> McpServer {
        McpServer {
            id: "server-123456".to_string(),
            name: name.to_string(),
            transport: MCP_TRANSPORT_STDIO.to_string(),
            command: "echo".to_string(),
            args: Vec::new(),
            env: BTreeMap::new(),
            url: String::new(),
            headers: BTreeMap::new(),
            enabled: true,
            approval_policy: MCP_APPROVAL_ASK.to_string(),
            disabled_tools: Vec::new(),
            created_at: now_iso(),
            updated_at: now_iso(),
        }
    }

    fn find_string_field(text: &str, key: &str) -> Option<String> {
        let value: Value = serde_json::from_str(text).ok()?;
        fn walk(value: &Value, key: &str) -> Option<String> {
            match value {
                Value::Object(map) => {
                    if let Some(Value::String(found)) = map.get(key) {
                        return Some(found.clone());
                    }
                    map.values().find_map(|item| walk(item, key))
                }
                Value::Array(items) => items.iter().find_map(|item| walk(item, key)),
                _ => None,
            }
        }
        walk(&value, key)
    }

    async fn spawn_mock_http_mcp(token: &'static str) -> (String, JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let token = token.to_string();
                tokio::spawn(async move {
                    let mut buf: Vec<u8> = Vec::new();
                    let mut tmp = [0u8; 4096];
                    let mut header_end: Option<usize> = None;
                    let mut content_length = 0usize;
                    let mut method = String::new();
                    let mut auth = String::new();
                    loop {
                        let Ok(read) = tokio::time::timeout(
                            std::time::Duration::from_secs(5),
                            socket.read(&mut tmp),
                        )
                        .await
                        else {
                            return;
                        };
                        let Ok(n) = read else { return };
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if header_end.is_none()
                            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            header_end = Some(pos + 4);
                            let text = String::from_utf8_lossy(&buf[..pos]).to_string();
                            let mut lines = text.lines();
                            method = lines
                                .next()
                                .and_then(|line| line.split_whitespace().next())
                                .unwrap_or("")
                                .to_string();
                            for line in lines {
                                if let Some((key, value)) = line.split_once(':') {
                                    match key.trim().to_ascii_lowercase().as_str() {
                                        "content-length" => {
                                            content_length = value.trim().parse().unwrap_or(0);
                                        }
                                        "authorization" => auth = value.trim().to_string(),
                                        _ => {}
                                    }
                                }
                            }
                        }
                        if let Some(end) = header_end
                            && buf.len() >= end + content_length
                        {
                            break;
                        }
                    }
                    let Some(end) = header_end else { return };
                    let respond = |status: &str, extra: &str, body: &str| -> String {
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{body}",
                            body.len()
                        )
                    };
                    let response = if method == "GET" {
                        respond("405 Method Not Allowed", "", "")
                    } else if method == "DELETE" {
                        respond("204 No Content", "", "")
                    } else if auth != format!("Bearer {token}") {
                        respond("401 Unauthorized", "", r#"{"error":"unauthorized"}"#)
                    } else {
                        let body_end = (end + content_length).min(buf.len());
                        let message: Value =
                            serde_json::from_slice(&buf[end..body_end]).unwrap_or(Value::Null);
                        let id = message.get("id").cloned();
                        let method = message
                            .get("method")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if id.is_none() {
                            respond("202 Accepted", "", "")
                        } else {
                            let id = id.unwrap_or(Value::Null);
                            match method.as_str() {
                                "server/discover" => {
                                    let body = serde_json::json!({
                                        "jsonrpc": "2.0", "id": id,
                                        "error": {"code": -32601, "message": "method not found"}
                                    });
                                    respond("200 OK", "", &body.to_string())
                                }
                                "initialize" => {
                                    let version = message
                                        .pointer("/params/protocolVersion")
                                        .and_then(Value::as_str)
                                        .unwrap_or("2025-06-18");
                                    let body = serde_json::json!({
                                        "jsonrpc": "2.0", "id": id,
                                        "result": {
                                            "protocolVersion": version,
                                            "capabilities": {"tools": {}},
                                            "serverInfo": {"name": "mock-http", "version": "1.0"}
                                        }
                                    });
                                    respond(
                                        "200 OK",
                                        "Mcp-Session-Id: mock-session\r\n",
                                        &body.to_string(),
                                    )
                                }
                                "tools/list" => {
                                    let body = serde_json::json!({
                                        "jsonrpc": "2.0", "id": id,
                                        "result": {"tools": [{
                                            "name": "echo",
                                            "description": "Echo text",
                                            "inputSchema": {
                                                "type": "object",
                                                "properties": {"text": {"type": "string"}},
                                                "required": ["text"]
                                            }
                                        }]}
                                    });
                                    respond("200 OK", "", &body.to_string())
                                }
                                "tools/call" => {
                                    let text = message
                                        .pointer("/params/arguments/text")
                                        .and_then(Value::as_str)
                                        .unwrap_or("");
                                    let body = serde_json::json!({
                                        "jsonrpc": "2.0", "id": id,
                                        "result": {
                                            "content": [{"type": "text", "text": format!("echo:{text}")}],
                                            "isError": false
                                        }
                                    });
                                    respond("200 OK", "", &body.to_string())
                                }
                                "ping" => {
                                    let body = serde_json::json!({
                                        "jsonrpc": "2.0", "id": id, "result": {}
                                    });
                                    respond("200 OK", "", &body.to_string())
                                }
                                _ => {
                                    let body = serde_json::json!({
                                        "jsonrpc": "2.0", "id": id,
                                        "error": {"code": -32601, "message": "method not found"}
                                    });
                                    respond("200 OK", "", &body.to_string())
                                }
                            }
                        }
                    };
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        (format!("http://{addr}/mcp"), handle)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_server_connects_with_headers_and_calls_tools() {
        let (url, handle) = spawn_mock_http_mcp("test-token").await;
        let store = temp_config();
        let mut config = server("remote");
        config.transport = MCP_TRANSPORT_HTTP.to_string();
        config.command.clear();
        config.url = url.clone();
        config.headers = BTreeMap::from([(
            "Authorization".to_string(),
            "Bearer test-token".to_string(),
        )]);
        store.save_mcp_server(&config).unwrap();

        let manager = McpManager::new();
        let view = manager.refresh(&store, &config.id).await.unwrap();
        assert_eq!(view.status, "connected", "error: {:?}", view.last_error);
        assert_eq!(view.tools.len(), 1, "tools: {:?}", view.tools);
        assert_eq!(view.tools[0].name, "echo");

        let (text, is_error) = manager
            .call_tool(&config.id, "echo", &serde_json::json!({"text": "remote"}))
            .await
            .unwrap();
        assert!(!is_error);
        assert_eq!(text, "echo:remote");
        manager.remove(&config.id).await;

        let mut bad = config.clone();
        bad.id = "bad-http-server".to_string();
        bad.name = "remote-bad".to_string();
        bad.headers = BTreeMap::from([(
            "Authorization".to_string(),
            "Bearer wrong-token".to_string(),
        )]);
        store.save_mcp_server(&bad).unwrap();
        let bad_view = manager.refresh(&store, &bad.id).await.unwrap();
        assert_eq!(bad_view.status, "error");
        assert!(bad_view.last_error.is_some());
        manager.remove(&bad.id).await;
        handle.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requires OPENWORK_TEST_MCP_URL and OPENWORK_TEST_MCP_TOKEN (optional OPENWORK_TEST_MCP_CALL)"]
    async fn live_http_server_smoke() {
        let Ok(url) = std::env::var("OPENWORK_TEST_MCP_URL") else {
            return;
        };
        let token = std::env::var("OPENWORK_TEST_MCP_TOKEN").unwrap_or_default();
        let mut headers = BTreeMap::new();
        if !token.is_empty() {
            headers.insert("Authorization".to_string(), format!("Bearer {token}"));
        }
        let input = McpServerInput {
            id: None,
            name: "pterm".to_string(),
            transport: "http".to_string(),
            command: String::new(),
            args: Vec::new(),
            env: BTreeMap::new(),
            url,
            headers,
            enabled: true,
            approval_policy: MCP_APPROVAL_ASK.to_string(),
            disabled_tools: Vec::new(),
        };
        let config = normalize_input(&input, None).unwrap();
        let store = temp_config();
        store.save_mcp_server(&config).unwrap();
        let manager = McpManager::new();
        let view = manager.refresh(&store, &config.id).await.unwrap();
        assert_eq!(view.status, "connected", "error: {:?}", view.last_error);
        println!("LIVE TOOLS:");
        for tool in &view.tools {
            println!("- {}: {}", tool.name, tool.description);
        }
        let snapshot = manager.snapshot_for_task().await;
        if let Some(connected) = snapshot.first() {
            for tool in &connected.tools {
                println!(
                    "SCHEMA {}: {}",
                    tool.name,
                    serde_json::to_string(&tool.input_schema).unwrap_or_default()
                );
            }
        }
        if let Ok(alias) = std::env::var("OPENWORK_TEST_PTERM_ALIAS") {
            let (connect_text, connect_error) = manager
                .call_tool(&config.id, "connect", &serde_json::json!({"alias": alias}))
                .await
                .expect("connect call failed");
            println!("LIVE CONNECT ({connect_error}): {connect_text}");
            if connect_error {
                println!("connect returned a tool error; skipping exec/disconnect");
            } else {
                let session_id = find_string_field(&connect_text, "session_id")
                    .or_else(|| find_string_field(&connect_text, "sessionId"))
                    .expect("session_id missing in connect result");
                let (exec_text, exec_error) = manager
                    .call_tool(
                        &config.id,
                        "exec",
                        &serde_json::json!({
                            "session_id": session_id,
                            "command": "echo openwork-mcp-ok"
                        }),
                    )
                    .await
                    .expect("exec call failed");
                println!("LIVE EXEC ({exec_error}): {exec_text}");
                assert!(!exec_error, "exec returned tool error");
                assert!(exec_text.contains("openwork-mcp-ok"));
                let disconnect = manager
                    .call_tool(
                        &config.id,
                        "disconnect",
                        &serde_json::json!({"session_id": session_id}),
                    )
                    .await;
                println!("LIVE DISCONNECT: {disconnect:?}");
            }
        }
        if let Ok(raw) = std::env::var("OPENWORK_TEST_MCP_CALL") {
            let call: Value = serde_json::from_str(&raw).expect("invalid OPENWORK_TEST_MCP_CALL json");
            let tool = call["tool"].as_str().expect("tool is required");
            let arguments = call.get("arguments").cloned().unwrap_or(Value::Null);
            let result = manager.call_tool(&config.id, tool, &arguments).await;
            println!("LIVE CALL RESULT: {:?}", result);
            assert!(result.is_ok(), "live tool call failed");
        }
        manager.remove(&config.id).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stdio_server_connects_lists_and_calls_tools() {
        let Ok(version) = std::process::Command::new("python3")
            .arg("--version")
            .output()
        else {
            return;
        };
        if !version.status.success() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("openwork-mcp-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("server.py");
        std::fs::write(
            &script,
            r##"
import json, sys
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    mid = msg.get("id")
    method = msg.get("method", "")
    if mid is None:
        continue
    if method == "initialize":
        version = msg.get("params", {}).get("protocolVersion", "2025-06-18")
        res = {"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": {"name": "mock", "version": "1.0"}}
    elif method == "tools/list":
        res = {"tools": [{"name": "echo", "description": "Echo text", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}}]}
    elif method == "tools/call":
        args = msg.get("params", {}).get("arguments", {})
        res = {"content": [{"type": "text", "text": "echo:" + str(args.get("text", ""))}], "isError": False}
    elif method == "ping":
        res = {}
    else:
        print(json.dumps({"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": "method not found"}}), flush=True)
        continue
    print(json.dumps({"jsonrpc": "2.0", "id": mid, "result": res}), flush=True)
"##,
        )
        .unwrap();

        let store = temp_config();
        let mut config = server("mock");
        config.command = "python3".to_string();
        config.args = vec![
            "-u".to_string(),
            script.to_string_lossy().to_string(),
        ];
        store.save_mcp_server(&config).unwrap();

        let manager = McpManager::new();
        let view = manager.refresh(&store, &config.id).await.unwrap();
        assert_eq!(view.status, "connected", "error: {:?}", view.last_error);
        assert_eq!(view.tools.len(), 1, "tools: {:?}", view.tools);
        assert_eq!(view.tools[0].name, "echo");

        let (text, is_error) = manager
            .call_tool(&config.id, "echo", &serde_json::json!({"text": "hi"}))
            .await
            .unwrap();
        assert!(!is_error);
        assert_eq!(text, "echo:hi");

        manager.remove(&config.id).await;
        assert!(manager.snapshot_for_task().await.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exposed_tool_names_are_sanitized_and_bounded() {
        let srv = server("My Filesystem Server!");
        let name = exposed_tool_name(&srv.id, &srv.name, "read.file/v2");
        assert!(name.starts_with("mcp__my_filesystem_"));
        assert!(name.chars().count() <= 64);
        assert!(name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'));
        let long_tool = "a".repeat(200);
        let long_name = exposed_tool_name(&srv.id, &srv.name, &long_tool);
        assert!(long_name.chars().count() <= 64);
        let other_long = exposed_tool_name(&srv.id, &srv.name, &format!("{}b", "a".repeat(199)));
        assert_ne!(long_name, other_long);
    }

    #[test]
    fn schema_sanitizer_forces_object_shape() {
        let mut schema = serde_json::Map::new();
        schema.insert("$schema".to_string(), Value::String("x".into()));
        let out = sanitize_tool_schema(&schema);
        let object = out.as_object().unwrap();
        assert!(object.get("$schema").is_none());
        assert_eq!(object["type"], "object");
        assert!(object["properties"].is_object());
    }

    #[test]
    fn normalize_input_rejects_bad_values() {
        let mut input = McpServerInput {
            id: None,
            name: "  ".to_string(),
            transport: "stdio".to_string(),
            command: "npx".to_string(),
            args: vec![],
            env: BTreeMap::new(),
            url: String::new(),
            headers: BTreeMap::new(),
            enabled: true,
            approval_policy: "ask".to_string(),
            disabled_tools: vec![],
        };
        assert!(normalize_input(&input, None).is_err());
        input.name = "fs".to_string();
        input.transport = "http".to_string();
        input.url = "ftp://example.com".to_string();
        assert!(normalize_input(&input, None).is_err());
        input.url = "https://example.com/mcp".to_string();
        let normalized = normalize_input(&input, None).unwrap();
        assert_eq!(normalized.transport, "http");
        assert!(normalized.command.is_empty());
    }
}
