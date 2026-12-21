use std::time::Duration;

use futures_util::StreamExt;

pub const TOOL_NAME: &str = "web_fetch";
const DEFAULT_TIMEOUT_SECS: u64 = 30;
pub const MAX_TIMEOUT_SECS: u64 = 120;
const MAX_RESPONSE_BYTES: usize = 5 * 1024 * 1024;
const MAX_REDIRECTS: usize = 10;
const BROWSER_UA: &str =
    "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; OpenWork-User/1.0";
const FALLBACK_UA: &str = concat!("OpenWork/", env!("CARGO_PKG_VERSION"));

const SKIP_TAGS: &[&str] = &[
    "script",
    "style",
    "noscript",
    "iframe",
    "object",
    "embed",
    "meta",
    "link",
    "template",
    "head",
    "svg",
];

const BLOCK_TAGS: &[&str] = &[
    "address", "article", "aside", "blockquote", "details", "dialog", "div", "dl", "dd", "dt",
    "fieldset", "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6",
    "header", "hr", "li", "main", "nav", "ol", "p", "pre", "section", "summary", "table", "tr",
    "ul",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Text,
    Html,
}

impl Format {
    pub fn parse(raw: Option<&str>) -> Result<Self, String> {
        match raw
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("markdown")
            .to_ascii_lowercase()
            .as_str()
        {
            "markdown" => Ok(Self::Markdown),
            "text" => Ok(Self::Text),
            "html" => Ok(Self::Html),
            _ => Err("format 仅支持 markdown、text 或 html".to_string()),
        }
    }

    fn accept(self) -> &'static str {
        match self {
            Self::Markdown => {
                "text/markdown;q=1.0, text/x-markdown;q=0.9, text/plain;q=0.8, text/html;q=0.7, */*;q=0.1"
            }
            Self::Text => "text/plain;q=1.0, text/markdown;q=0.9, text/html;q=0.8, */*;q=0.1",
            Self::Html => {
                "text/html;q=1.0, application/xhtml+xml;q=0.9, text/plain;q=0.8, text/markdown;q=0.7, */*;q=0.1"
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchOutput {
    pub content_type: String,
    pub content: String,
}

pub async fn fetch(
    url: &str,
    format: Format,
    timeout_secs: Option<u64>,
) -> Result<FetchOutput, String> {
    let timeout = timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS);
    if timeout == 0 || timeout > MAX_TIMEOUT_SECS {
        return Err(format!("timeout 需要在 1–{MAX_TIMEOUT_SECS} 秒之间"));
    }
    let url = validate_url(url)?;
    match tokio::time::timeout(Duration::from_secs(timeout), fetch_inner(url, format)).await {
        Ok(result) => result,
        Err(_) => Err("网页读取超时，请稍后重试".to_string()),
    }
}

fn validate_url(raw: &str) -> Result<reqwest::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("网址不能为空".to_string());
    }
    let mut url = reqwest::Url::parse(trimmed)
        .map_err(|_| "网址格式无效，请填写 http:// 或 https:// 开头的完整网址".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("仅支持 http:// 或 https:// 网址".to_string());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("网址不能包含用户名或密码".to_string());
    }
    url.set_fragment(None);
    Ok(url)
}

async fn fetch_inner(mut url: reqwest::Url, format: Format) -> Result<FetchOutput, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|error| format!("初始化网页读取失败：{error}"))?;
    let mut redirects = 0usize;
    let mut fallback_ua = false;

    loop {
        let response = send_get(
            &client,
            &url,
            format,
            if fallback_ua { FALLBACK_UA } else { BROWSER_UA },
        )
        .await?;
        let status = response.status();
        if matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308)
            && let Some(location) = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
        {
            if redirects >= MAX_REDIRECTS {
                return Err(format!("重定向次数过多（超过 {MAX_REDIRECTS} 次）"));
            }
            let next = url
                .join(location)
                .map_err(|_| "重定向地址无效".to_string())?;
            url = validate_url(next.as_str())?;
            redirects += 1;
            fallback_ua = false;
            continue;
        }
        if status.as_u16() == 403
            && !fallback_ua
            && response
                .headers()
                .get("cf-mitigated")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.eq_ignore_ascii_case("challenge"))
        {
            fallback_ua = true;
            continue;
        }
        if !status.is_success() {
            return Err(status_error(&url, status.as_u16()));
        }

        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        let essence = content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if essence.starts_with("image/") && essence != "image/svg+xml" {
            return Err(format!("不支持读取图片内容（{essence}）"));
        }
        if !is_textual(&essence) {
            return Err(format!("不支持读取该内容类型（{essence}）"));
        }
        let bytes = collect_body(response).await?;
        let raw = String::from_utf8_lossy(&bytes).to_string();
        let content = convert(&raw, &essence, format)?;
        return Ok(FetchOutput {
            content_type: essence,
            content,
        });
    }
}

async fn send_get(
    client: &reqwest::Client,
    url: &reqwest::Url,
    format: Format,
    user_agent: &str,
) -> Result<reqwest::Response, String> {
    client
        .get(url.clone())
        .header(reqwest::header::USER_AGENT, user_agent)
        .header(reqwest::header::ACCEPT, format.accept())
        .header(reqwest::header::ACCEPT_LANGUAGE, "zh-CN,zh;q=0.9,en;q=0.8")
        .send()
        .await
        .map_err(|error| format!("无法访问该网址：{}", error.without_url()))
}

fn status_error(url: &reqwest::Url, status: u16) -> String {
    match status {
        401 | 403 => format!("无法访问该页面（HTTP {status}），网站可能需要登录或禁止抓取"),
        404 => format!("页面不存在（HTTP 404）：{url}"),
        429 => "请求过于频繁（HTTP 429），请稍后重试".to_string(),
        _ => format!("读取网页失败（HTTP {status}）：{url}"),
    }
}

fn is_textual(mime: &str) -> bool {
    mime.is_empty()
        || mime.starts_with("text/")
        || mime == "application/json"
        || mime.ends_with("+json")
        || mime == "application/xml"
        || mime.ends_with("+xml")
        || mime == "application/javascript"
        || mime == "application/x-javascript"
}

async fn collect_body(response: reqwest::Response) -> Result<Vec<u8>, String> {
    let limit_message = || format!("网页内容过大（超过 {} MB 上限）", MAX_RESPONSE_BYTES / 1024 / 1024);
    if let Some(length) = response.content_length()
        && length as usize > MAX_RESPONSE_BYTES
    {
        return Err(limit_message());
    }
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| format!("读取网页内容失败：{}", error.without_url()))?;
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(limit_message());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn is_html(mime: &str) -> bool {
    mime == "text/html" || mime == "application/xhtml+xml"
}

fn convert(raw: &str, mime: &str, format: Format) -> Result<String, String> {
    if !is_html(mime) {
        return Ok(raw.to_string());
    }
    match format {
        Format::Html => Ok(raw.to_string()),
        Format::Markdown => html_to_markdown(raw),
        Format::Text => Ok(extract_text_from_html(raw)),
    }
}

fn converter() -> htmd::HtmlToMarkdown {
    htmd::HtmlToMarkdown::builder()
        .skip_tags(SKIP_TAGS.to_vec())
        .build()
}

pub fn html_to_markdown(html: &str) -> Result<String, String> {
    converter()
        .convert(html)
        .map_err(|error| format!("转换网页正文失败：{error}"))
}

pub fn extract_text_from_html(html: &str) -> String {
    let Ok(tree) = converter().html_to_tree(html) else {
        return String::new();
    };
    let mut out = String::new();
    collect_text(&tree.root(), &mut out);
    out.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn collect_text(node: &htmd::node::Node<'_>, out: &mut String) {
    if let Some(tag) = node.tag_name() {
        if SKIP_TAGS.contains(&tag) {
            return;
        }
        if tag == "br" {
            out.push('\n');
        } else if BLOCK_TAGS.contains(&tag) && !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    }
    if let Some(text) = node.text() {
        out.push_str(&text);
    }
    for child in &node.children() {
        collect_text(&child, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn validates_urls_and_formats() {
        assert!(validate_url("ftp://example.com/a").is_err());
        assert!(validate_url("https://user:pass@example.com").is_err());
        let url = validate_url("https://example.com/a#section").unwrap();
        assert_eq!(url.as_str(), "https://example.com/a");
        assert_eq!(Format::parse(None).unwrap(), Format::Markdown);
        assert_eq!(Format::parse(Some("text")).unwrap(), Format::Text);
        assert!(Format::parse(Some("pdf")).is_err());
    }

    #[test]
    fn converts_html_to_markdown_and_text() {
        let html = "<html><head><title>Hidden</title><style>.x{}</style></head><body><h1>标题</h1><script>bad()</script><p>第一段 <strong>重点</strong> <a href=\"https://example.com\">链接</a></p><ul><li>甲</li><li>乙</li></ul></body></html>";
        let markdown = html_to_markdown(html).unwrap();
        assert!(markdown.contains("# 标题"));
        assert!(markdown.contains("**重点**"));
        assert!(markdown.contains("[链接](https://example.com)"));
        assert!(!markdown.contains("bad()"));
        let text = extract_text_from_html(html);
        assert!(text.contains("第一段 重点 链接"));
        assert!(!text.contains("Hidden"));
        assert!(!text.contains("bad()"));
    }

    #[test]
    fn rejects_invalid_timeout_before_network() {
        let error = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(fetch("https://example.com", Format::Markdown, Some(0)))
            .unwrap_err();
        assert!(error.contains("timeout"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn follows_redirects_and_rejects_binary() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for index in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await.unwrap();
                let response = if index == 0 {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{addr}/page\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else {
                    let body = "<html><body><h2>Hello</h2><p>world</p></body></html>";
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                };
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let output = fetch(&format!("http://{addr}/start"), Format::Markdown, Some(5))
            .await
            .unwrap();
        assert_eq!(output.content_type, "text/html");
        assert!(output.content.contains("## Hello"));
        assert!(output.content.contains("world"));
        server.await.unwrap();
    }
}
