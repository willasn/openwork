use std::collections::BTreeMap;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};

use crate::db::Db;
use crate::models::{
    KEY_WEB_SEARCH_API_KEY, KEY_WEB_SEARCH_ENABLED, KEY_WEB_SEARCH_PROVIDER, api_key_hint,
    truncate_chars,
};

const RESULT_COUNT: u32 = 8;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
const RESULT_CONTENT_CHARS: usize = 1_500;
const NO_RESULTS: &str = "没有搜索到相关结果，请换一个关键词再试。";
const USER_AGENT: &str = concat!("OpenWork/", env!("CARGO_PKG_VERSION"));

pub const TOOL_NAME: &str = "web_search";
pub const DEFAULT_PROVIDER: &str = "exa";

#[derive(Debug, Clone, Copy)]
pub struct ProviderSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub env_key: &'static str,
    pub requires_key: bool,
}

pub const PROVIDERS: &[ProviderSpec] = &[
    ProviderSpec {
        id: "exa",
        name: "Exa",
        env_key: "EXA_API_KEY",
        requires_key: false,
    },
    ProviderSpec {
        id: "tavily",
        name: "Tavily",
        env_key: "TAVILY_API_KEY",
        requires_key: false,
    },
    ProviderSpec {
        id: "parallel",
        name: "Parallel",
        env_key: "PARALLEL_API_KEY",
        requires_key: false,
    },
    ProviderSpec {
        id: "firecrawl",
        name: "Firecrawl",
        env_key: "FIRECRAWL_API_KEY",
        requires_key: false,
    },
    ProviderSpec {
        id: "perplexity",
        name: "Perplexity",
        env_key: "PERPLEXITY_API_KEY",
        requires_key: true,
    },
    ProviderSpec {
        id: "tinyfish",
        name: "TinyFish",
        env_key: "TINYFISH_API_KEY",
        requires_key: false,
    },
];

pub fn provider(id: &str) -> Option<&'static ProviderSpec> {
    PROVIDERS.iter().find(|spec| spec.id == id.trim())
}

pub fn selected_provider(db: &Db) -> &'static ProviderSpec {
    db.get_setting(KEY_WEB_SEARCH_PROVIDER)
        .ok()
        .flatten()
        .and_then(|id| provider(&id))
        .unwrap_or(&PROVIDERS[0])
}

pub fn key_setting(provider_id: &str) -> String {
    if provider_id == "exa" {
        KEY_WEB_SEARCH_API_KEY.to_string()
    } else {
        format!("{KEY_WEB_SEARCH_API_KEY}_{provider_id}")
    }
}

pub fn api_key_for(db: &Db, spec: &ProviderSpec) -> String {
    db.get_setting(&key_setting(spec.id))
        .ok()
        .flatten()
        .map(|value| crate::secrets::open_or_original(&value))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            std::env::var(spec.env_key)
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_default()
}

pub fn api_key_hints(db: &Db) -> BTreeMap<String, String> {
    PROVIDERS
        .iter()
        .filter_map(|spec| {
            let key = api_key_for(db, spec);
            if key.is_empty() {
                return None;
            }
            api_key_hint(&key).map(|hint| (spec.id.to_string(), hint))
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    pub url: String,
    pub title: Option<String>,
    pub published: Option<String>,
    pub content: Option<String>,
}

struct McpResult {
    result: Value,
    text: String,
}

pub fn enabled(db: &Db) -> bool {
    db.get_setting(KEY_WEB_SEARCH_ENABLED)
        .ok()
        .flatten()
        .is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
}

pub async fn search(client: &reqwest::Client, db: &Db, query: &str) -> Result<String, String> {
    if !enabled(db) {
        return Err("联网搜索未开启，请先在设置中开启".to_string());
    }
    let query = query.trim();
    if query.is_empty() {
        return Err("搜索关键词不能为空".to_string());
    }
    let spec = selected_provider(db);
    let key = api_key_for(db, spec);
    if spec.requires_key && key.is_empty() {
        return Err(format!("{} 搜索需要 API Key，请在设置中填写", spec.name));
    }
    let task = async {
        let results = match spec.id {
            "exa" => search_exa(client, &key, query).await?,
            "tavily" => search_tavily(client, spec, &key, query).await?,
            "parallel" => search_parallel(client, spec, &key, query).await?,
            "firecrawl" => search_firecrawl(client, spec, &key, query).await?,
            "perplexity" => search_perplexity(client, spec, &key, query).await?,
            "tinyfish" => search_tinyfish(client, spec, &key, query).await?,
            _ => return Err("未知的搜索提供商".to_string()),
        };
        Ok(format_results(&results))
    };
    match tokio::time::timeout(REQUEST_TIMEOUT, task).await {
        Ok(result) => result,
        Err(_) => Err("网页搜索超时，请稍后重试".to_string()),
    }
}

fn auth_headers(key: &str) -> Vec<(&'static str, String)> {
    if key.is_empty() {
        Vec::new()
    } else {
        vec![("Authorization", format!("Bearer {key}"))]
    }
}

fn rpc_body(tool: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": tool, "arguments": arguments }
    })
}

async fn mcp_call(
    client: &reqwest::Client,
    spec: &ProviderSpec,
    endpoint: &str,
    body: &Value,
    headers: &[(&str, String)],
) -> Result<McpResult, String> {
    let mut request = client
        .post(endpoint)
        .header(reqwest::header::ACCEPT, "application/json, text/event-stream")
        .json(body);
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let response = send(spec, request).await?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|error| format!("读取 {} 搜索结果失败：{}", spec.name, error.without_url()))?;
    if !status.is_success() {
        return Err(http_error(spec.name, status.as_u16(), &body));
    }
    let result = extract_rpc_result(spec, &body)?;
    let text = extract_tool_text(spec, &result)?;
    Ok(McpResult { result, text })
}

async fn send(
    spec: &ProviderSpec,
    request: reqwest::RequestBuilder,
) -> Result<reqwest::Response, String> {
    request
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .map_err(|error| format!("无法连接 {} 搜索服务：{}", spec.name, error.without_url()))
}

async fn read_json(spec: &ProviderSpec, response: reqwest::Response) -> Result<Value, String> {
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|error| format!("读取 {} 搜索结果失败：{}", spec.name, error.without_url()))?;
    if !status.is_success() {
        return Err(http_error(spec.name, status.as_u16(), &body));
    }
    serde_json::from_str(&body)
        .map_err(|_| format!("{} 搜索返回了无法解析的响应", spec.name))
}

fn http_error(provider: &str, status: u16, body: &str) -> String {
    match status {
        401 | 403 => format!("{provider} 搜索鉴权失败（HTTP {status}），请检查 {provider} API Key"),
        402 => format!("{provider} 搜索额度不足（HTTP 402），请检查 {provider} 账户额度"),
        429 => "网页搜索请求过于频繁（HTTP 429），请稍后重试".to_string(),
        _ => {
            let detail = error_detail(body);
            if detail.is_empty() {
                format!("{provider} 搜索失败（HTTP {status}）")
            } else {
                format!("{provider} 搜索失败（HTTP {status}）：{detail}")
            }
        }
    }
}

fn error_detail(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body)
        && let Some(message) = value
            .pointer("/error/message")
            .or_else(|| value.get("detail"))
            .or_else(|| value.get("message"))
            .and_then(Value::as_str)
    {
        return truncate_chars(message.trim(), 200);
    }
    truncate_chars(body.trim(), 200)
}

fn parse_rpc_message(payload: &str) -> Option<Result<Value, String>> {
    let trimmed = payload.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let value: Value = serde_json::from_str(trimmed).ok()?;
    if value.get("method").is_some() && value.get("result").is_none() && value.get("error").is_none() {
        return None;
    }
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("请求失败");
        return Some(Err(message.to_string()));
    }
    let result = value.get("result")?;
    Some(Ok(result.clone()))
}

fn extract_rpc_result(spec: &ProviderSpec, body: &str) -> Result<Value, String> {
    if let Some(found) = parse_rpc_message(body) {
        return found.map_err(|message| format!("{} 搜索请求失败：{message}", spec.name));
    }
    for line in body.lines() {
        if let Some(data) = line.strip_prefix("data:")
            && let Some(found) = parse_rpc_message(data)
        {
            return found.map_err(|message| format!("{} 搜索请求失败：{message}", spec.name));
        }
    }
    Err(format!("{} 搜索返回了无法解析的响应", spec.name))
}

fn extract_tool_text(spec: &ProviderSpec, result: &Value) -> Result<String, String> {
    let text = result
        .get("content")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    if result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        let detail = text.trim();
        return Err(if detail.is_empty() {
            format!("{} 搜索服务返回错误", spec.name)
        } else {
            format!("{} 搜索失败：{}", spec.name, truncate_chars(detail, 300))
        });
    }
    if text.trim().is_empty() {
        return Err(format!("{} 搜索返回了空结果", spec.name));
    }
    Ok(text)
}

fn text_field(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).and_then(non_na)
}

fn non_na(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("N/A") {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn strip_field<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    line.strip_prefix(name)?.strip_prefix(':')
}

fn parse_result_block(block: &str) -> Option<SearchResult> {
    let mut url = None;
    let mut title = None;
    let mut published = None;
    let mut content = None;
    let lines: Vec<&str> = block.lines().collect();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if let Some(value) = strip_field(line, "URL") {
            url = non_na(value);
        } else if let Some(value) = strip_field(line, "Title") {
            title = non_na(value);
        } else if let Some(value) = strip_field(line, "Published") {
            published = non_na(value);
        } else if line.starts_with("Highlights:") || line.starts_with("Text:") {
            let first = line
                .split_once(':')
                .map(|(_, rest)| rest.trim_start_matches(' '))
                .unwrap_or("");
            let mut parts: Vec<&str> = Vec::new();
            if !first.trim().is_empty() {
                parts.push(first);
            }
            parts.extend(lines[index + 1..].iter().copied());
            let joined = parts.join("\n");
            let trimmed = joined.trim();
            if !trimmed.is_empty() {
                content = Some(trimmed.to_string());
            }
            break;
        }
        index += 1;
    }
    let url = url?;
    Some(SearchResult {
        url,
        title,
        published,
        content,
    })
}

pub fn parse_results(text: &str) -> Vec<SearchResult> {
    text.split("\n\n---\n\n")
        .filter_map(parse_result_block)
        .collect()
}

fn parse_json_results(text: &str) -> Option<Value> {
    serde_json::from_str::<Value>(text.trim()).ok()
}

async fn search_exa(
    client: &reqwest::Client,
    api_key: &str,
    query: &str,
) -> Result<Vec<SearchResult>, String> {
    search_exa_at(client, "https://mcp.exa.ai/mcp", api_key, query).await
}

async fn search_exa_at(
    client: &reqwest::Client,
    endpoint: &str,
    api_key: &str,
    query: &str,
) -> Result<Vec<SearchResult>, String> {
    let spec = provider("exa").expect("exa provider");
    let mut url = reqwest::Url::parse(endpoint).map_err(|error| format!("网页搜索地址无效：{error}"))?;
    if !api_key.is_empty() {
        url.query_pairs_mut().append_pair("exaApiKey", api_key);
    }
    let body = rpc_body(
        "web_search_exa",
        json!({ "query": query, "numResults": RESULT_COUNT }),
    );
    let result = mcp_call(client, spec, url.as_str(), &body, &[]).await?;
    Ok(parse_results(&result.text))
}

async fn search_tavily(
    client: &reqwest::Client,
    spec: &ProviderSpec,
    api_key: &str,
    query: &str,
) -> Result<Vec<SearchResult>, String> {
    let mut request = client
        .post("https://api.tavily.com/search")
        .header(reqwest::header::ACCEPT, "application/json")
        .header("X-Client-Name", "openwork")
        .json(&json!({
            "query": query,
            "search_depth": "basic",
            "chunks_per_source": 3,
            "max_results": RESULT_COUNT
        }));
    request = if api_key.is_empty() {
        request.header("X-Tavily-Access-Mode", "keyless")
    } else {
        request.bearer_auth(api_key)
    };
    let value = read_json(spec, send(spec, request).await?).await?;
    Ok(parse_tavily(&value))
}

fn parse_tavily(value: &Value) -> Vec<SearchResult> {
    value
        .get("results")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(SearchResult {
                        url: text_field(item, "url")?,
                        title: text_field(item, "title"),
                        published: text_field(item, "published_date"),
                        content: text_field(item, "content"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn search_parallel(
    client: &reqwest::Client,
    spec: &ProviderSpec,
    api_key: &str,
    query: &str,
) -> Result<Vec<SearchResult>, String> {
    let body = rpc_body(
        "web_search",
        json!({ "objective": query, "search_queries": [query] }),
    );
    let headers = auth_headers(api_key);
    let result = mcp_call(
        client,
        spec,
        "https://search.parallel.ai/mcp",
        &body,
        &headers,
    )
    .await?;
    Ok(parse_parallel(&result))
}

fn parse_parallel(result: &McpResult) -> Vec<SearchResult> {
    let fallback = parse_json_results(&result.text);
    let items = result
        .result
        .pointer("/structuredContent/results")
        .and_then(Value::as_array)
        .or_else(|| {
            fallback
                .as_ref()
                .and_then(|value| value.get("results"))
                .and_then(Value::as_array)
        })
        .cloned()
        .unwrap_or_default();
    items
        .iter()
        .filter_map(|item| {
            let content = item
                .get("excerpts")
                .and_then(Value::as_array)
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n\n")
                })
                .filter(|joined| !joined.is_empty())
                .or_else(|| text_field(item, "content"))
                .or_else(|| text_field(item, "snippet"));
            Some(SearchResult {
                url: text_field(item, "url")?,
                title: text_field(item, "title"),
                published: text_field(item, "publish_date"),
                content,
            })
        })
        .collect()
}

async fn search_firecrawl(
    client: &reqwest::Client,
    spec: &ProviderSpec,
    api_key: &str,
    query: &str,
) -> Result<Vec<SearchResult>, String> {
    let body = rpc_body(
        "firecrawl_search",
        json!({ "query": query, "limit": RESULT_COUNT }),
    );
    let headers = auth_headers(api_key);
    let result = mcp_call(
        client,
        spec,
        "https://mcp.firecrawl.dev/v2/mcp",
        &body,
        &headers,
    )
    .await?;
    Ok(parse_firecrawl(&result.text))
}

fn parse_firecrawl(text: &str) -> Vec<SearchResult> {
    let Some(value) = parse_json_results(text) else {
        return Vec::new();
    };
    let items = value
        .pointer("/data/web")
        .and_then(Value::as_array)
        .or_else(|| value.get("data").and_then(Value::as_array));
    items
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(SearchResult {
                        url: text_field(item, "url")?,
                        title: text_field(item, "title"),
                        published: text_field(item, "publishedTime")
                            .or_else(|| text_field(item, "published_time")),
                        content: text_field(item, "description")
                            .or_else(|| text_field(item, "content")),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn search_perplexity(
    client: &reqwest::Client,
    spec: &ProviderSpec,
    api_key: &str,
    query: &str,
) -> Result<Vec<SearchResult>, String> {
    let request = client
        .post("https://api.perplexity.ai/search")
        .header(reqwest::header::ACCEPT, "application/json")
        .header(
            "X-Pplx-Integration",
            concat!("openwork/", env!("CARGO_PKG_VERSION")),
        )
        .bearer_auth(api_key)
        .json(&json!({ "query": query, "max_results": RESULT_COUNT }));
    let value = read_json(spec, send(spec, request).await?).await?;
    Ok(parse_perplexity(&value))
}

fn parse_perplexity(value: &Value) -> Vec<SearchResult> {
    value
        .get("results")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(SearchResult {
                        url: text_field(item, "url")?,
                        title: text_field(item, "title"),
                        published: text_field(item, "date"),
                        content: text_field(item, "snippet"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn search_tinyfish(
    client: &reqwest::Client,
    spec: &ProviderSpec,
    api_key: &str,
    query: &str,
) -> Result<Vec<SearchResult>, String> {
    const ENDPOINT: &str = "https://agent.tinyfish.ai/mcp";
    let mut headers: Vec<(&str, String)> = Vec::new();
    if api_key.is_empty() {
        headers.push(("X-TinyFish-Access-Mode", "keyless".to_string()));
    } else {
        let session = tinyfish_initialize(client, spec, api_key).await?;
        headers = vec![
            ("Authorization", format!("Bearer {api_key}")),
            ("Mcp-Session-Id", session),
        ];
    }
    let body = rpc_body("search", json!({ "query": query }));
    let result = mcp_call(client, spec, ENDPOINT, &body, &headers).await?;
    Ok(parse_tinyfish(&result.text))
}

async fn tinyfish_initialize(
    client: &reqwest::Client,
    spec: &ProviderSpec,
    api_key: &str,
) -> Result<String, String> {
    const ENDPOINT: &str = "https://agent.tinyfish.ai/mcp";
    let initialize = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "openwork", "version": env!("CARGO_PKG_VERSION") }
        }
    });
    let response = send(
        spec,
        client
            .post(ENDPOINT)
            .header(reqwest::header::ACCEPT, "application/json, text/event-stream")
            .bearer_auth(api_key)
            .json(&initialize),
    )
    .await?;
    let status = response.status();
    let session = response
        .headers()
        .get("mcp-session-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = response
        .text()
        .await
        .map_err(|error| format!("读取 TinyFish 搜索结果失败：{}", error.without_url()))?;
    if !status.is_success() {
        return Err(http_error(spec.name, status.as_u16(), &body));
    }
    let session = session.ok_or_else(|| "TinyFish 搜索初始化失败：未返回会话 ID".to_string())?;
    let notify = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let response = send(
        spec,
        client
            .post(ENDPOINT)
            .header(reqwest::header::ACCEPT, "application/json, text/event-stream")
            .bearer_auth(api_key)
            .header("Mcp-Session-Id", &session)
            .json(&notify),
    )
    .await?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(http_error(spec.name, status.as_u16(), &body));
    }
    Ok(session)
}

fn parse_tinyfish(text: &str) -> Vec<SearchResult> {
    let Some(value) = parse_json_results(text) else {
        return Vec::new();
    };
    value
        .get("results")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(SearchResult {
                        url: text_field(item, "url")?,
                        title: text_field(item, "title"),
                        published: None,
                        content: text_field(item, "snippet"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn normalize_published(raw: &str) -> String {
    DateTime::parse_from_rfc3339(raw)
        .map(|parsed| {
            parsed
                .with_timezone(&Utc)
                .to_rfc3339_opts(SecondsFormat::Millis, true)
        })
        .unwrap_or_else(|_| raw.to_string())
}

pub fn format_results(results: &[SearchResult]) -> String {
    if results.is_empty() {
        return NO_RESULTS.to_string();
    }
    results
        .iter()
        .map(|result| {
            let title = result.title.as_deref().unwrap_or(result.url.as_str());
            let mut block = format!("## [{title}]({})", result.url);
            if let Some(published) = &result.published {
                block.push_str(&format!("\nPublished: {}", normalize_published(published)));
            }
            if let Some(content) = &result.content {
                block.push_str("\n\n");
                block.push_str(&truncate_chars(content.trim(), RESULT_CONTENT_CHARS));
            }
            block
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const SSE_BODY: &str = "event: message\ndata: {\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"Title: Rust Blog\\nURL: https://blog.rust-lang.org/\\nPublished: N/A\\nHighlights:\\nLatest release notes\\n\\n---\\n\\nTitle: 2026 Preview\\nURL: https://example.com/preview\\nPublished: 2026-11-12T00:00:00.000Z\\nHighlights:\\n\\nFirst line\\nSecond line\"}]}}\n\n";

    fn exa() -> &'static ProviderSpec {
        provider("exa").unwrap()
    }

    #[test]
    fn parses_sse_results_and_formats_markdown() {
        let result = extract_rpc_result(exa(), SSE_BODY).unwrap();
        let text = extract_tool_text(exa(), &result).unwrap();
        let results = parse_results(&text);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].title.as_deref(), Some("Rust Blog"));
        assert_eq!(results[0].published, None);
        assert_eq!(results[0].content.as_deref(), Some("Latest release notes"));
        assert_eq!(results[1].url, "https://example.com/preview");
        assert_eq!(results[1].published.as_deref(), Some("2026-11-12T00:00:00.000Z"));
        assert_eq!(results[1].content.as_deref(), Some("First line\nSecond line"));

        let formatted = format_results(&results);
        assert!(formatted.contains("## [Rust Blog](https://blog.rust-lang.org/)"));
        assert!(formatted.contains("Published: 2026-11-12T00:00:00.000Z"));
        assert!(formatted.contains("First line\nSecond line"));
    }

    #[test]
    fn handles_empty_and_error_payloads() {
        let empty = extract_rpc_result(
            exa(),
            "data: {\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"\"}]}}",
        )
        .unwrap();
        assert!(extract_tool_text(exa(), &empty).is_err());
        assert_eq!(parse_results("Nothing here").len(), 0);
        assert_eq!(format_results(&[]), NO_RESULTS);

        let tool_error = json!({"isError":true,"content":[{"text":"quota exhausted"}]});
        assert!(
            extract_tool_text(exa(), &tool_error)
                .unwrap_err()
                .contains("quota exhausted")
        );
        let rpc_error = parse_rpc_message(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"message\":\"bad request\"}}",
        )
        .unwrap()
        .unwrap_err();
        assert_eq!(rpc_error, "bad request");
        assert!(
            parse_rpc_message("{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}")
                .is_none()
        );
    }

    #[test]
    fn maps_http_errors_to_actionable_messages() {
        assert!(http_error("Exa", 401, "").contains("Exa API Key"));
        assert!(http_error("Tavily", 402, "").contains("额度"));
        assert!(http_error("Parallel", 429, "").contains("频繁"));
        assert!(http_error("Exa", 500, "{\"error\":{\"message\":\"boom\"}}").contains("HTTP 500"));
    }

    #[test]
    fn parses_search_provider_payloads() {
        let tavily = json!({"results": [{"title": "T", "url": "https://tavily.example", "content": "snippet"}]});
        let results = parse_tavily(&tavily);
        assert_eq!(results[0].url, "https://tavily.example");
        assert_eq!(results[0].content.as_deref(), Some("snippet"));

        let parallel = McpResult {
            result: json!({"structuredContent": {"results": [{"url": "https://parallel.example", "title": "P", "publish_date": "2026-11-12", "excerpts": ["one", "two"]}]}}),
            text: "{}".to_string(),
        };
        let results = parse_parallel(&parallel);
        assert_eq!(results[0].content.as_deref(), Some("one\n\ntwo"));
        assert_eq!(results[0].published.as_deref(), Some("2026-11-12"));

        let firecrawl = r#"{"data":{"web":[{"url":"https://firecrawl.example","title":"F","description":"desc"}]}}"#;
        let results = parse_firecrawl(firecrawl);
        assert_eq!(results[0].title.as_deref(), Some("F"));

        let perplexity = json!({"results": [{"title": "Px", "url": "https://pplx.example", "snippet": "sum", "date": "2026-12-01"}]});
        let results = parse_perplexity(&perplexity);
        assert_eq!(results[0].published.as_deref(), Some("2026-12-01"));

        let tinyfish = r#"{"results":[{"url":"https://tinyfish.example","title":"TF","snippet":"tiny"}]}"#;
        let results = parse_tinyfish(tinyfish);
        assert_eq!(results[0].content.as_deref(), Some("tiny"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn calls_exa_mcp_with_key_and_parses_response() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<String>();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf: Vec<u8> = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut content_length = 0usize;
            let mut header_end = None;
            loop {
                let n = socket.read(&mut tmp).await.unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    let headers = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
                    for line in headers.lines() {
                        if let Some(value) = line.strip_prefix("content-length:") {
                            content_length = value.trim().parse().unwrap_or(0);
                        }
                    }
                }
                if let Some(end) = header_end
                    && buf.len() >= end + content_length
                {
                    break;
                }
            }
            let _ = tx.send(String::from_utf8_lossy(&buf).to_string());
            let body = SSE_BODY;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.shutdown().await;
        });

        let client = reqwest::Client::new();
        let results = search_exa_at(&client, &format!("http://{addr}/mcp"), "sk-test", "rust news")
            .await
            .unwrap();
        let request = rx.await.unwrap();
        assert!(request.starts_with("POST /mcp?exaApiKey=sk-test HTTP/1.1"));
        assert!(request.contains("web_search_exa"));
        assert!(request.contains("\"numResults\":8"));
        assert!(request.contains("rust news"));
        assert_eq!(results.len(), 2);
        server.await.unwrap();
    }
}
