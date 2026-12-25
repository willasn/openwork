use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use serde_json::{Map, Value, json};

use crate::error::{AppError, AppResult};
use crate::models::*;

const MAX_IMAGE_DOWNLOAD_BYTES: u64 = 50 * 1024 * 1024;
const MAX_VIDEO_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
const MAX_INPUT_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const VIDEO_POLL_INTERVAL: Duration = Duration::from_secs(5);
const VIDEO_POLL_MAX_ATTEMPTS: u32 = 90;

#[derive(Debug, Clone)]
pub struct MediaConfig {
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

#[derive(Debug, Clone, Default)]
pub struct GenerateRequest {
    pub prompt: String,
    pub reference_images: Vec<PathBuf>,
    pub size: Option<String>,
    pub aspect_ratio: Option<String>,
    pub count: u32,
    pub duration: Option<u32>,
    pub resolution: Option<String>,
    pub seed: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct GeneratedMedia {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub extension: String,
}

pub fn default_protocol(base_url: &str, kind: &str) -> &'static str {
    let lower = base_url.to_ascii_lowercase();
    if kind == MODEL_KIND_IMAGE {
        if lower.contains("googleapis.com") {
            PROTOCOL_GOOGLE_IMAGES
        } else if lower.contains("volces.com") || lower.contains("volcengine") || lower.contains("ark.") {
            PROTOCOL_ARK_IMAGES
        } else if lower.contains("dashscope") || lower.contains("aliyuncs.com") || lower.contains("maas.") {
            PROTOCOL_DASHSCOPE_IMAGES
        } else {
            PROTOCOL_OPENAI_IMAGES
        }
    } else if lower.contains("volces.com") || lower.contains("volcengine") || lower.contains("ark.") {
        PROTOCOL_ARK_VIDEOS
    } else if lower.contains("dashscope") || lower.contains("aliyuncs.com") || lower.contains("maas.") {
        PROTOCOL_DASHSCOPE_VIDEOS
    } else {
        PROTOCOL_ARK_VIDEOS
    }
}

pub fn media_config(provider: &MediaProvider, model_id: &str) -> AppResult<MediaConfig> {
    let kind = provider.kind.trim();
    if kind != MODEL_KIND_IMAGE && kind != MODEL_KIND_VIDEO {
        return Err(AppError::msg("生成模型类型无效"));
    }
    if !provider.model_ids.iter().any(|id| id == model_id) {
        return Err(AppError::msg("所选模型不在此服务中"));
    }
    let protocol = if provider.protocol.trim().is_empty() {
        default_protocol(&provider.base_url, kind).to_string()
    } else {
        provider.protocol.trim().to_string()
    };
    let allowed: &[&str] = if kind == MODEL_KIND_IMAGE {
        &[
            PROTOCOL_OPENAI_IMAGES,
            PROTOCOL_GOOGLE_IMAGES,
            PROTOCOL_ARK_IMAGES,
            PROTOCOL_DASHSCOPE_IMAGES,
        ]
    } else {
        &[PROTOCOL_ARK_VIDEOS, PROTOCOL_DASHSCOPE_VIDEOS]
    };
    if !allowed.contains(&protocol.as_str()) {
        return Err(AppError::msg(format!("不支持的生成协议：{protocol}")));
    }
    let base_url = provider.base_url.trim().trim_end_matches('/').to_string();
    if base_url.is_empty() {
        return Err(AppError::msg("生成模型缺少接口地址（Base URL）"));
    }
    Ok(MediaConfig {
        protocol,
        base_url,
        api_key: provider.api_key.trim().to_string(),
        model: model_id.to_string(),
    })
}

fn error_detail(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        let message = value
            .pointer("/error/message")
            .or_else(|| value.pointer("/error/code"))
            .or_else(|| value.get("message"))
            .or_else(|| value.get("msg"))
            .or_else(|| value.pointer("/output/message"))
            .and_then(Value::as_str);
        if let Some(message) = message {
            return truncate_chars(message, 400);
        }
    }
    truncate_chars(body.trim(), 400)
}

fn response_error(label: &str, status: reqwest::StatusCode, body: &str) -> AppError {
    let hint = match status.as_u16() {
        401 | 403 => "，请检查 API Key",
        404 => "，请检查接口地址与 Model ID",
        _ => "",
    };
    AppError::msg(format!(
        "{label}失败（HTTP {}）：{}{hint}",
        status.as_u16(),
        error_detail(body)
    ))
}

fn auth_request(request: reqwest::RequestBuilder, api_key: &str) -> reqwest::RequestBuilder {
    if api_key.is_empty() {
        request
    } else {
        request.bearer_auth(api_key)
    }
}

fn dashes_root(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    let mut root = trimmed.to_string();
    for suffix in ["/compatible-mode/v1", "/api/v1"] {
        if let Some(stripped) = root.strip_suffix(suffix) {
            root = stripped.to_string();
        }
    }
    root
}

fn parse_dims(value: &str) -> Option<(u32, u32)> {
    let lower = value.trim().to_ascii_lowercase();
    for sep in ['x', '*', '×'] {
        if let Some((width, height)) = lower.split_once(sep)
            && let (Ok(w), Ok(h)) = (width.trim().parse::<u32>(), height.trim().parse::<u32>())
            && w > 0
            && h > 0
        {
            return Some((w, h));
        }
    }
    None
}

fn aspect_ratio_parts(value: &str) -> Option<(u32, u32)> {
    let (left, right) = value.trim().split_once(':')?;
    let w = left.trim().parse::<u32>().ok()?;
    let h = right.trim().parse::<u32>().ok()?;
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

fn mapped_size(aspect: &str, long_side: u32) -> Option<(u32, u32)> {
    let (aw, ah) = aspect_ratio_parts(aspect)?;
    let (w, h) = if aw >= ah {
        (long_side, ((long_side as f64) * (ah as f64) / (aw as f64)).round() as u32)
    } else {
        (((long_side as f64) * (aw as f64) / (ah as f64)).round() as u32, long_side)
    };
    Some((w.max(16), h.max(16)))
}

fn image_size_x(size: Option<&str>, aspect: Option<&str>, long_side: u32) -> Option<String> {
    if let Some(size) = size.map(str::trim).filter(|value| !value.is_empty()) {
        if let Some((w, h)) = parse_dims(size) {
            return Some(format!("{w}x{h}"));
        }
        let lower = size.to_ascii_lowercase();
        if lower == "auto" {
            return Some("auto".to_string());
        }
        if let Some(dims) = aspect
            .and_then(|value| mapped_size(value, long_side))
            .map(|(w, h)| format!("{w}x{h}"))
        {
            return Some(dims);
        }
        if let Some(k) = lower.strip_suffix('k').and_then(|v| v.parse::<u32>().ok()) {
            let side = k * 1024;
            return Some(format!("{side}x{side}"));
        }
    }
    aspect
        .and_then(|value| mapped_size(value, long_side))
        .map(|(w, h)| format!("{w}x{h}"))
}

fn openai_image_size(size: Option<&str>, aspect: Option<&str>) -> Option<String> {
    if let Some(size) = size.map(str::trim).filter(|value| !value.is_empty()) {
        if let Some((w, h)) = parse_dims(size) {
            return Some(format!("{w}x{h}"));
        }
        let lower = size.to_ascii_lowercase();
        if lower == "auto" {
            return Some("auto".to_string());
        }
        if matches!(lower.as_str(), "1k" | "2k" | "4k") {
            return None;
        }
    }
    let aspect = aspect?.trim();
    let (aw, ah) = aspect_ratio_parts(aspect)?;
    let landscape = aw >= ah;
    if aw == ah {
        Some("1024x1024".to_string())
    } else if landscape {
        Some("1536x1024".to_string())
    } else {
        Some("1024x1536".to_string())
    }
}

fn data_url_for_path(path: &Path) -> AppResult<String> {
    let meta = std::fs::metadata(path)
        .map_err(|error| AppError::msg(format!("无法读取参考图 {}：{error}", path.display())))?;
    if meta.len() > MAX_INPUT_IMAGE_BYTES {
        return Err(AppError::msg(format!(
            "参考图过大（上限 {} MB）：{}",
            MAX_INPUT_IMAGE_BYTES / (1024 * 1024),
            path.display()
        )));
    }
    let bytes = std::fs::read(path)?;
    let name = path.file_name().and_then(|value| value.to_str()).unwrap_or("");
    let mut mime = crate::attachments::mime_for_name(name).to_string();
    if !mime.starts_with("image/") {
        mime = sniff_image(&bytes).0.to_string();
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{mime};base64,{encoded}"))
}

fn sniff_image(bytes: &[u8]) -> (&'static str, &'static str) {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("image/png", "png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        ("image/jpeg", "jpg")
    } else if bytes.starts_with(b"GIF8") {
        ("image/gif", "gif")
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        ("image/webp", "webp")
    } else {
        ("image/png", "png")
    }
}

fn decode_base64_image(raw: &str) -> AppResult<GeneratedMedia> {
    let trimmed = raw.trim();
    let (mime_hint, payload) = match trimmed.strip_prefix("data:") {
        Some(rest) => match rest.split_once(',') {
            Some((header, body)) => (
                header.split(';').next().map(str::trim).filter(|value| value.starts_with("image/")),
                body,
            ),
            None => (None, trimmed),
        },
        None => (None, trimmed),
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .map_err(|_| AppError::msg("模型返回的图片 Base64 无法解码"))?;
    if bytes.is_empty() {
        return Err(AppError::msg("模型返回了空图片"));
    }
    let (sniffed_mime, ext) = sniff_image(&bytes);
    Ok(GeneratedMedia {
        bytes,
        mime: mime_hint.unwrap_or(sniffed_mime).to_string(),
        extension: ext.to_string(),
    })
}

const MEDIA_DOWNLOAD_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

async fn read_response_snippet(response: reqwest::Response, limit: usize) -> String {
    use futures_util::StreamExt;
    let mut stream = response.bytes_stream();
    let mut bytes = Vec::new();
    while let Some(Ok(chunk)) = stream.next().await {
        bytes.extend_from_slice(&chunk);
        if bytes.len() >= limit {
            break;
        }
    }
    String::from_utf8_lossy(&bytes).to_string()
}

async fn download_media(client: &reqwest::Client, url: &str, max_bytes: u64) -> AppResult<Vec<u8>> {
    let parsed = reqwest::Url::parse(url).map_err(|_| AppError::msg("模型返回的文件地址无效"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::msg("模型返回的文件地址不是 http/https"));
    }
    let host = parsed.host_str().unwrap_or_default().to_string();
    let response = client
        .get(parsed)
        .header(reqwest::header::ACCEPT, "image/avif,image/webp,image/apng,image/*,*/*;q=0.8")
        .header(reqwest::header::USER_AGENT, MEDIA_DOWNLOAD_USER_AGENT)
        .timeout(Duration::from_secs(300))
        .send()
        .await
        .map_err(|error| AppError::msg(format!("下载生成结果失败（{host}）：{error}")))?;
    let status = response.status();
    if !status.is_success() {
        let body = read_response_snippet(response, 2048).await;
        let detail = truncate_chars(body.trim(), 160);
        let suffix = if detail.is_empty() {
            String::new()
        } else {
            format!("：{detail}")
        };
        return Err(AppError::msg(format!(
            "下载生成结果失败（HTTP {}，{host}）{suffix}",
            status.as_u16()
        )));
    }
    let mut stream = response.bytes_stream();
    use futures_util::StreamExt;
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| AppError::msg(format!("下载生成结果中断：{error}")))?;
        if (bytes.len() as u64) + (chunk.len() as u64) > max_bytes {
            return Err(AppError::msg(format!(
                "生成结果超过 {} MB 上限",
                max_bytes / (1024 * 1024)
            )));
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return Err(AppError::msg("下载到的生成结果为空"));
    }
    Ok(bytes)
}

async fn download_image(
    client: &reqwest::Client,
    url: &str,
) -> AppResult<GeneratedMedia> {
    let bytes = download_media(client, url, MAX_IMAGE_DOWNLOAD_BYTES).await?;
    let (mime, ext) = sniff_image(&bytes);
    Ok(GeneratedMedia {
        bytes,
        mime: mime.to_string(),
        extension: ext.to_string(),
    })
}

async fn parse_openai_image_response(
    client: &reqwest::Client,
    value: &Value,
) -> AppResult<Vec<GeneratedMedia>> {
    let items = value
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in items {
        if let Some(b64) = item.get("b64_json").and_then(Value::as_str) {
            out.push(decode_base64_image(b64)?);
        } else if let Some(url) = item.get("url").and_then(Value::as_str) {
            out.push(download_image(client, url).await?);
        }
    }
    if out.is_empty() {
        return Err(AppError::msg(format!(
            "模型未返回图片：{}",
            truncate_chars(&value.to_string(), 300)
        )));
    }
    Ok(out)
}

pub async fn generate_image(
    client: &reqwest::Client,
    config: &MediaConfig,
    request: &GenerateRequest,
) -> AppResult<Vec<GeneratedMedia>> {
    if request.prompt.trim().is_empty() {
        return Err(AppError::msg("生图提示词不能为空"));
    }
    match config.protocol.as_str() {
        PROTOCOL_OPENAI_IMAGES => openai_images(client, config, request).await,
        PROTOCOL_GOOGLE_IMAGES => google_images(client, config, request).await,
        PROTOCOL_ARK_IMAGES => ark_images(client, config, request).await,
        PROTOCOL_DASHSCOPE_IMAGES => dashscope_images(client, config, request).await,
        other => Err(AppError::msg(format!("不支持的图片生成协议：{other}"))),
    }
}

async fn send_openai_image_request(
    client: &reqwest::Client,
    config: &MediaConfig,
    request: &GenerateRequest,
    size: Option<&str>,
    count: u32,
    wants_b64: bool,
) -> AppResult<reqwest::Response> {
    let base = config.base_url.trim_end_matches('/');
    let send = |builder: reqwest::RequestBuilder| async move {
        builder
            .send()
            .await
            .map_err(|error| AppError::msg(format!("无法连接模型服务：{error}")))
    };
    if request.reference_images.is_empty() {
        let mut body = json!({
            "model": config.model,
            "prompt": request.prompt,
            "n": count,
        });
        if let Some(size) = size {
            body["size"] = json!(size);
        }
        if wants_b64 {
            body["response_format"] = json!("b64_json");
        }
        return send(auth_request(
            client.post(format!("{base}/images/generations")),
            &config.api_key,
        )
        .json(&body))
        .await;
    }
    let mut form = reqwest::multipart::Form::new()
        .text("model", config.model.clone())
        .text("prompt", request.prompt.clone());
    if count > 1 {
        form = form.text("n", count.to_string());
    }
    if let Some(size) = size {
        form = form.text("size", size.to_string());
    }
    if wants_b64 {
        form = form.text("response_format", "b64_json");
    }
    let field = if request.reference_images.len() == 1 {
        "image"
    } else {
        "image[]"
    };
    for path in &request.reference_images {
        let bytes = std::fs::read(path)
            .map_err(|error| AppError::msg(format!("读取参考图失败：{error}")))?;
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("image.png")
            .to_string();
        let mime = sniff_image(&bytes).0;
        let part = reqwest::multipart::Part::bytes(bytes)
            .file_name(name)
            .mime_str(mime)
            .map_err(|error| AppError::msg(format!("构造参考图失败：{error}")))?;
        form = form.part(field, part);
    }
    send(
        auth_request(client.post(format!("{base}/images/edits")), &config.api_key)
            .multipart(form),
    )
    .await
}

async fn openai_images(
    client: &reqwest::Client,
    config: &MediaConfig,
    request: &GenerateRequest,
) -> AppResult<Vec<GeneratedMedia>> {
    let count = request.count.clamp(1, 4);
    let size = openai_image_size(request.size.as_deref(), request.aspect_ratio.as_deref());
    let mut wants_b64 = true;
    loop {
        let response = send_openai_image_request(
            client,
            config,
            request,
            size.as_deref(),
            count,
            wants_b64,
        )
        .await?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            if wants_b64
                && matches!(status.as_u16(), 400 | 422)
                && text.to_ascii_lowercase().contains("response_format")
            {
                wants_b64 = false;
                continue;
            }
            return Err(response_error("调用 OpenAI 生图", status, &text));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| AppError::msg(format!("无法解析模型响应：{error}")))?;
        return parse_openai_image_response(client, &value).await;
    }
}

fn google_aspect_ratio(aspect: Option<&str>, size: Option<&str>) -> Option<String> {
    if let Some(aspect) = aspect.map(str::trim).filter(|value| !value.is_empty()) {
        if aspect_ratio_parts(aspect).is_some() {
            return Some(aspect.to_string());
        }
    }
    let size = size?.trim();
    if let Some((w, h)) = parse_dims(size) {
        let ratio = w as f64 / h as f64;
        let supported: [(&str, f64); 10] = [
            ("1:1", 1.0),
            ("2:3", 0.6667),
            ("3:2", 1.5),
            ("3:4", 0.75),
            ("4:3", 1.3333),
            ("4:5", 0.8),
            ("5:4", 1.25),
            ("9:16", 0.5625),
            ("16:9", 1.7778),
            ("21:9", 2.3333),
        ];
        let best = supported
            .iter()
            .min_by(|a, b| {
                (a.1 - ratio)
                    .abs()
                    .partial_cmp(&(b.1 - ratio).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|item| item.0);
        return best.map(str::to_string);
    }
    None
}

fn google_image_size(size: Option<&str>) -> Option<String> {
    let lower = size?.trim().to_ascii_lowercase();
    matches!(lower.as_str(), "1k" | "2k" | "4k").then(|| lower.to_ascii_uppercase())
}

async fn google_images(
    client: &reqwest::Client,
    config: &MediaConfig,
    request: &GenerateRequest,
) -> AppResult<Vec<GeneratedMedia>> {
    let count = request.count.clamp(1, 4);
    let mut parts = Vec::new();
    for path in &request.reference_images {
        let bytes = std::fs::read(path)
            .map_err(|error| AppError::msg(format!("读取参考图失败：{error}")))?;
        let mime = sniff_image(&bytes).0;
        let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
        parts.push(json!({"inline_data": {"mime_type": mime, "data": data}}));
    }
    parts.push(json!({"text": request.prompt}));
    let mut generation_config = json!({"responseModalities": ["TEXT", "IMAGE"]});
    let mut image_config = Map::new();
    if let Some(aspect) = google_aspect_ratio(request.aspect_ratio.as_deref(), request.size.as_deref()) {
        image_config.insert("aspectRatio".to_string(), json!(aspect));
    }
    if let Some(size) = google_image_size(request.size.as_deref()) {
        image_config.insert("imageSize".to_string(), json!(size));
    }
    if !image_config.is_empty() {
        generation_config["imageConfig"] = Value::Object(image_config);
    }
    let body = json!({
        "contents": [{"role": "user", "parts": parts}],
        "generationConfig": generation_config,
    });
    let model = config.model.trim().trim_start_matches("models/");
    if model.to_ascii_lowercase().starts_with("imagen") {
        return google_imagen(client, config, request).await;
    }
    let url = format!(
        "{}/models/{model}:generateContent",
        config.base_url.trim_end_matches('/')
    );
    let mut out = Vec::new();
    for _ in 0..count {
        let mut builder = client.post(&url).header("Content-Type", "application/json");
        if !config.api_key.is_empty() {
            builder = builder.header("x-goog-api-key", &config.api_key);
        }
        let response = builder
            .json(&body)
            .send()
            .await
            .map_err(|error| AppError::msg(format!("无法连接 Google 模型服务：{error}")))?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(response_error("调用 Google 生图", status, &text));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| AppError::msg(format!("无法解析模型响应：{error}")))?;
        let mut found = false;
        let mut text_parts = Vec::new();
        if let Some(candidates) = value.get("candidates").and_then(Value::as_array) {
            for candidate in candidates {
                if let Some(parts) = candidate.pointer("/content/parts").and_then(Value::as_array) {
                    for part in parts {
                        let inline = part.get("inlineData").or_else(|| part.get("inline_data"));
                        if let Some(inline) = inline
                            && let Some(data) = inline
                                .get("data")
                                .or_else(|| inline.get("data_base64"))
                                .and_then(Value::as_str)
                        {
                            let mime = inline
                                .get("mimeType")
                                .or_else(|| inline.get("mime_type"))
                                .and_then(Value::as_str);
                            let bytes = base64::engine::general_purpose::STANDARD
                                .decode(data)
                                .map_err(|_| AppError::msg("Google 返回的图片无法解码"))?;
                            let (sniffed_mime, ext) = sniff_image(&bytes);
                            out.push(GeneratedMedia {
                                bytes,
                                mime: mime.unwrap_or(sniffed_mime).to_string(),
                                extension: ext.to_string(),
                            });
                            found = true;
                        }
                        if let Some(text) = part.get("text").and_then(Value::as_str) {
                            text_parts.push(text.to_string());
                        }
                    }
                }
            }
        }
        if !found {
            let reason = value
                .pointer("/promptFeedback/blockReason")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| {
                    let joined = text_parts.join(" ");
                    (!joined.trim().is_empty()).then_some(joined)
                })
                .unwrap_or_else(|| truncate_chars(&value.to_string(), 300));
            return Err(AppError::msg(format!("Google 未返回图片：{reason}")));
        }
    }
    Ok(out)
}

async fn google_imagen(
    client: &reqwest::Client,
    config: &MediaConfig,
    request: &GenerateRequest,
) -> AppResult<Vec<GeneratedMedia>> {
    if !request.reference_images.is_empty() {
        return Err(AppError::msg("Google Imagen 接口不支持参考图，请改用 Gemini 图像模型或移除图片参数"));
    }
    let count = request.count.clamp(1, 4);
    let model = config.model.trim().trim_start_matches("models/");
    let url = format!(
        "{}/models/{model}:predict",
        config.base_url.trim_end_matches('/')
    );
    let mut parameters = json!({"sampleCount": count});
    if let Some(aspect) = google_aspect_ratio(request.aspect_ratio.as_deref(), request.size.as_deref()) {
        parameters["aspectRatio"] = json!(aspect);
    }
    let body = json!({
        "instances": [{"prompt": request.prompt}],
        "parameters": parameters,
    });
    let mut builder = client.post(&url).header("Content-Type", "application/json");
    if !config.api_key.is_empty() {
        builder = builder.header("x-goog-api-key", &config.api_key);
    }
    let response = builder
        .json(&body)
        .send()
        .await
        .map_err(|error| AppError::msg(format!("无法连接 Google 模型服务：{error}")))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(response_error("调用 Google Imagen 生图", status, &text));
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| AppError::msg(format!("无法解析模型响应：{error}")))?;
    let mut out = Vec::new();
    if let Some(predictions) = value.get("predictions").and_then(Value::as_array) {
        for item in predictions {
            let data = item
                .get("bytesBase64Encoded")
                .or_else(|| item.get("bytes_base64_encoded"))
                .and_then(Value::as_str);
            if let Some(data) = data {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .map_err(|_| AppError::msg("Google 返回的图片无法解码"))?;
                let (sniffed_mime, ext) = sniff_image(&bytes);
                let mime = item
                    .get("mimeType")
                    .or_else(|| item.get("mime_type"))
                    .and_then(Value::as_str)
                    .unwrap_or(sniffed_mime);
                out.push(GeneratedMedia {
                    bytes,
                    mime: mime.to_string(),
                    extension: ext.to_string(),
                });
            }
        }
    }
    if out.is_empty() {
        return Err(AppError::msg(format!(
            "Google 未返回图片：{}",
            truncate_chars(&value.to_string(), 300)
        )));
    }
    Ok(out)
}

fn ark_image_size(size: Option<&str>, aspect: Option<&str>) -> Option<String> {
    if let Some(size) = size.map(str::trim).filter(|value| !value.is_empty()) {
        if let Some((w, h)) = parse_dims(size) {
            return Some(format!("{w}x{h}"));
        }
        let lower = size.to_ascii_lowercase();
        if matches!(lower.as_str(), "1k" | "2k" | "4k") {
            return Some(lower.to_ascii_uppercase());
        }
    }
    aspect
        .and_then(|value| mapped_size(value, 2048))
        .map(|(w, h)| format!("{w}x{h}"))
}

async fn ark_images(
    client: &reqwest::Client,
    config: &MediaConfig,
    request: &GenerateRequest,
) -> AppResult<Vec<GeneratedMedia>> {
    let base = config.base_url.trim_end_matches('/');
    let count = request.count.clamp(1, 4);
    let size = ark_image_size(request.size.as_deref(), request.aspect_ratio.as_deref());
    let mut refs = Vec::new();
    for path in &request.reference_images {
        refs.push(data_url_for_path(path)?);
    }
    let mut out = Vec::new();
    for _ in 0..count {
        let mut body = json!({
            "model": config.model,
            "prompt": request.prompt,
            "response_format": "b64_json",
        });
        if let Some(size) = &size {
            body["size"] = json!(size);
        }
        if let Some(seed) = request.seed {
            body["seed"] = json!(seed);
        }
        if !refs.is_empty() {
            body["image"] = if refs.len() == 1 {
                json!(refs[0])
            } else {
                json!(refs)
            };
        }
        let response = auth_request(client.post(format!("{base}/images/generations")), &config.api_key)
            .json(&body)
            .send()
            .await
            .map_err(|error| AppError::msg(format!("无法连接火山方舟服务：{error}")))?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(response_error("调用火山方舟生图", status, &text));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| AppError::msg(format!("无法解析模型响应：{error}")))?;
        out.extend(parse_openai_image_response(client, &value).await?);
    }
    Ok(out)
}

fn dashscope_image_size(size: Option<&str>, aspect: Option<&str>) -> Option<String> {
    image_size_x(size, aspect, 1024)
}

async fn dashscope_images(
    client: &reqwest::Client,
    config: &MediaConfig,
    request: &GenerateRequest,
) -> AppResult<Vec<GeneratedMedia>> {
    let root = dashes_root(&config.base_url);
    let url = format!("{root}/compatible-mode/v1/images/generations");
    let count = request.count.clamp(1, 6);
    let mut body = json!({
        "model": config.model,
        "prompt": request.prompt,
        "n": count,
        "response_format": "b64_json",
    });
    if let Some(size) = dashscope_image_size(request.size.as_deref(), request.aspect_ratio.as_deref()) {
        body["size"] = json!(size);
    }
    if let Some(seed) = request.seed {
        body["seed"] = json!(seed);
    }
    if !request.reference_images.is_empty() {
        let mut refs = Vec::new();
        for path in &request.reference_images {
            refs.push(data_url_for_path(path)?);
        }
        body["image"] = if refs.len() == 1 {
            json!(refs[0])
        } else {
            json!(refs)
        };
    }
    let response = auth_request(client.post(&url), &config.api_key)
        .json(&body)
        .send()
        .await
        .map_err(|error| AppError::msg(format!("无法连接阿里云百炼服务：{error}")))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(response_error("调用阿里云百炼生图", status, &text));
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| AppError::msg(format!("无法解析模型响应：{error}")))?;
    parse_openai_image_response(client, &value).await
}

pub async fn generate_video(
    client: &reqwest::Client,
    config: &MediaConfig,
    request: &GenerateRequest,
    is_cancelled: &(dyn Fn() -> bool + Send + Sync),
) -> AppResult<GeneratedMedia> {
    if request.prompt.trim().is_empty() && request.reference_images.is_empty() {
        return Err(AppError::msg("生视频提示词不能为空"));
    }
    match config.protocol.as_str() {
        PROTOCOL_ARK_VIDEOS => ark_video(client, config, request, is_cancelled).await,
        PROTOCOL_DASHSCOPE_VIDEOS => dashscope_video(client, config, request, is_cancelled).await,
        other => Err(AppError::msg(format!("不支持的视频生成协议：{other}"))),
    }
}

async fn sleep_cancellable(
    duration: Duration,
    is_cancelled: &(dyn Fn() -> bool + Send + Sync),
) -> bool {
    let steps = (duration.as_millis() / 250).max(1) as u32;
    for _ in 0..steps {
        if is_cancelled() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    is_cancelled()
}

fn park_video(seconds: &str) -> String {
    let normalized = seconds.trim().to_ascii_uppercase();
    if normalized.ends_with('P') {
        normalized
    } else {
        format!("{normalized}P")
    }
}

fn dashscope_video_size(resolution: Option<&str>, aspect: Option<&str>) -> Option<String> {
    if resolution.is_none() && aspect.is_none() {
        return None;
    }
    let level = park_video(
        resolution
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("720P"),
    );
    let aspect = aspect
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("16:9");
    let (w, h) = if level == "480P" {
        match aspect {
            "9:16" => (480, 832),
            "1:1" => (624, 624),
            _ => (832, 480),
        }
    } else if level == "1080P" {
        match aspect {
            "9:16" => (1080, 1920),
            "1:1" => (1440, 1440),
            "4:3" => (1632, 1248),
            "3:4" => (1248, 1632),
            _ => (1920, 1080),
        }
    } else {
        match aspect {
            "9:16" => (720, 1280),
            "1:1" => (960, 960),
            "4:3" => (1088, 832),
            "3:4" => (832, 1088),
            _ => (1280, 720),
        }
    };
    Some(format!("{w}*{h}"))
}

fn ark_video_url(value: &Value) -> Option<String> {
    let raw = value.pointer("/content/video_url")?;
    raw.as_str()
        .map(str::to_string)
        .or_else(|| raw.get("url").and_then(Value::as_str).map(str::to_string))
}

async fn ark_video(
    client: &reqwest::Client,
    config: &MediaConfig,
    request: &GenerateRequest,
    is_cancelled: &(dyn Fn() -> bool + Send + Sync),
) -> AppResult<GeneratedMedia> {
    let base = config.base_url.trim_end_matches('/');
    let create_url = format!("{base}/contents/generations/tasks");
    let mut content = Vec::new();
    if !request.prompt.trim().is_empty() {
        content.push(json!({"type": "text", "text": request.prompt}));
    }
    if let Some(path) = request.reference_images.first() {
        content.push(json!({
            "type": "image_url",
            "image_url": {"url": data_url_for_path(path)?},
            "role": "first_frame"
        }));
    }
    let mut body = json!({
        "model": config.model,
        "content": content,
        "watermark": false,
    });
    if let Some(ratio) = request.aspect_ratio.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        body["ratio"] = json!(ratio);
    }
    if let Some(duration) = request.duration {
        body["duration"] = json!(duration);
    }
    if let Some(resolution) = request.resolution.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        body["resolution"] = json!(resolution.to_ascii_lowercase());
    }
    if let Some(seed) = request.seed {
        body["seed"] = json!(seed);
    }
    let response = auth_request(client.post(&create_url), &config.api_key)
        .json(&body)
        .send()
        .await
        .map_err(|error| AppError::msg(format!("无法连接火山方舟服务：{error}")))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(response_error("提交火山方舟视频任务", status, &text));
    }
    let created: Value = serde_json::from_str(&text)
        .map_err(|error| AppError::msg(format!("无法解析任务响应：{error}")))?;
    let task_id = created
        .get("id")
        .or_else(|| created.get("task_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::msg(format!("火山方舟未返回任务 ID：{}", truncate_chars(&text, 200))))?
        .to_string();
    let poll_url = format!("{base}/contents/generations/tasks/{task_id}");
    for _ in 0..VIDEO_POLL_MAX_ATTEMPTS {
        if sleep_cancellable(VIDEO_POLL_INTERVAL, is_cancelled).await {
            return Err(AppError::msg("已取消视频生成（远端任务可能仍在运行）"));
        }
        let response = auth_request(client.get(&poll_url), &config.api_key)
            .send()
            .await
            .map_err(|error| AppError::msg(format!("查询视频任务失败：{error}")))?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(response_error("查询火山方舟视频任务", status, &text));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| AppError::msg(format!("无法解析任务状态：{error}")))?;
        let state = value
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        match state.as_str() {
            "succeeded" => {
                let url = ark_video_url(&value)
                    .ok_or_else(|| AppError::msg("火山方舟任务已完成但未返回视频地址"))?;
                let bytes = download_media(client, &url, MAX_VIDEO_DOWNLOAD_BYTES).await?;
                return Ok(GeneratedMedia {
                    bytes,
                    mime: "video/mp4".to_string(),
                    extension: "mp4".to_string(),
                });
            }
            "failed" | "expired" | "cancelled" | "canceled" => {
                let message = value
                    .pointer("/error/message")
                    .or_else(|| value.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("任务失败");
                return Err(AppError::msg(format!("火山方舟视频生成失败：{message}")));
            }
            _ => {}
        }
    }
    Err(AppError::msg("火山方舟视频生成超时（约 7.5 分钟未完成）"))
}

async fn dashscope_video(
    client: &reqwest::Client,
    config: &MediaConfig,
    request: &GenerateRequest,
    is_cancelled: &(dyn Fn() -> bool + Send + Sync),
) -> AppResult<GeneratedMedia> {
    let root = dashes_root(&config.base_url);
    let create_url = format!("{root}/api/v1/services/aigc/video-generation/video-synthesis");
    let new_protocol = config.model.contains("2.7");
    let mut input = json!({});
    if !request.prompt.trim().is_empty() {
        input["prompt"] = json!(request.prompt);
    }
    let first_frame = match request.reference_images.first() {
        Some(path) => Some(data_url_for_path(path)?),
        None => None,
    };
    if config.model.contains("i2v") && first_frame.is_none() {
        return Err(AppError::msg(
            "当前视频模型需要提供首帧图片（image 参数为工作区内的图片路径）",
        ));
    }
    let mut parameters = json!({
        "prompt_extend": true,
        "watermark": false,
    });
    if new_protocol {
        if let Some(frame) = &first_frame {
            input["media"] = json!([{"type": "first_frame", "url": frame}]);
        }
        if let Some(resolution) = request
            .resolution
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            parameters["resolution"] = json!(park_video(resolution));
        }
    } else {
        if let Some(frame) = &first_frame {
            input["img_url"] = json!(frame);
        }
        if config.model.contains("t2v") {
            if let Some(size) =
                dashscope_video_size(request.resolution.as_deref(), request.aspect_ratio.as_deref())
            {
                parameters["size"] = json!(size);
            }
        } else if let Some(resolution) = request
            .resolution
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            parameters["resolution"] = json!(park_video(resolution));
        }
    }
    if let Some(duration) = request.duration {
        parameters["duration"] = json!(duration);
    }
    if let Some(seed) = request.seed {
        parameters["seed"] = json!(seed);
    }
    let body = json!({
        "model": config.model,
        "input": input,
        "parameters": parameters,
    });
    if body["input"].as_object().map(|map| map.is_empty()).unwrap_or(false) {
        return Err(AppError::msg("生视频需要提供提示词或首帧图片"));
    }
    let response = auth_request(client.post(&create_url), &config.api_key)
        .header("X-DashScope-Async", "enable")
        .json(&body)
        .send()
        .await
        .map_err(|error| AppError::msg(format!("无法连接阿里云百炼服务：{error}")))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(response_error("提交阿里云百炼视频任务", status, &text));
    }
    let created: Value = serde_json::from_str(&text)
        .map_err(|error| AppError::msg(format!("无法解析任务响应：{error}")))?;
    let task_id = created
        .pointer("/output/task_id")
        .or_else(|| created.get("task_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::msg(format!("阿里云百炼未返回任务 ID：{}", truncate_chars(&text, 200))))?
        .to_string();
    let poll_url = format!("{root}/api/v1/tasks/{task_id}");
    for _ in 0..VIDEO_POLL_MAX_ATTEMPTS {
        if sleep_cancellable(VIDEO_POLL_INTERVAL, is_cancelled).await {
            return Err(AppError::msg("已取消视频生成（远端任务可能仍在运行）"));
        }
        let response = auth_request(client.get(&poll_url), &config.api_key)
            .send()
            .await
            .map_err(|error| AppError::msg(format!("查询视频任务失败：{error}")))?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(response_error("查询阿里云百炼视频任务", status, &text));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| AppError::msg(format!("无法解析任务状态：{error}")))?;
        let state = value
            .pointer("/output/task_status")
            .or_else(|| value.get("task_status"))
            .or_else(|| value.get("status"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_uppercase();
        match state.as_str() {
            "SUCCEEDED" => {
                let url = value
                    .pointer("/output/video_url")
                    .or_else(|| value.get("video_url"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| AppError::msg("阿里云百炼任务已完成但未返回视频地址"))?;
                let bytes = download_media(client, url, MAX_VIDEO_DOWNLOAD_BYTES).await?;
                return Ok(GeneratedMedia {
                    bytes,
                    mime: "video/mp4".to_string(),
                    extension: "mp4".to_string(),
                });
            }
            "FAILED" | "CANCELED" | "CANCELLED" | "UNKNOWN" => {
                let message = value
                    .pointer("/output/message")
                    .or_else(|| value.get("message"))
                    .or_else(|| value.pointer("/output/code"))
                    .and_then(Value::as_str)
                    .unwrap_or("任务失败");
                return Err(AppError::msg(format!("阿里云百炼视频生成失败：{message}")));
            }
            _ => {}
        }
    }
    Err(AppError::msg("阿里云百炼视频生成超时（约 7.5 分钟未完成）"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_mapping_and_detection() {
        assert_eq!(image_size_x(Some("1024*1024"), None, 1536).as_deref(), Some("1024x1024"));
        assert_eq!(image_size_x(None, Some("16:9"), 1536).as_deref(), Some("1536x864"));
        assert_eq!(image_size_x(Some("2K"), None, 1536).as_deref(), Some("2048x2048"));
        assert_eq!(google_aspect_ratio(Some("9:16"), None).as_deref(), Some("9:16"));
        assert_eq!(google_aspect_ratio(None, Some("1024x1536")).as_deref(), Some("2:3"));
        assert_eq!(google_image_size(Some("2k")).as_deref(), Some("2K"));
        assert_eq!(dashscope_video_size(Some("720P"), Some("9:16")).as_deref(), Some("720*1280"));
        assert_eq!(dashscope_video_size(None, None), None);
        let (mime, ext) = sniff_image(b"\x89PNG\r\n\x1a\nrest");
        assert_eq!((mime, ext), ("image/png", "png"));
    }

    async fn spawn_json_server(body: String) -> (String, std::sync::Arc<std::sync::Mutex<String>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let captured_clone = captured.clone();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0u8; 8192];
                let n = tokio::io::AsyncReadExt::read(&mut socket, &mut buf)
                    .await
                    .unwrap_or(0);
                *captured_clone.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).to_string();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = tokio::io::AsyncWriteExt::write_all(&mut socket, response.as_bytes()).await;
            }
        });
        (format!("http://{addr}"), captured)
    }

    fn png_base64() -> String {
        base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nhello")
    }

    #[tokio::test]
    async fn openai_image_parses_b64_response() {
        let body = json!({"data": [{"b64_json": png_base64()}]}).to_string();
        let (base, captured) = spawn_json_server(body).await;
        let config = MediaConfig {
            protocol: PROTOCOL_OPENAI_IMAGES.to_string(),
            base_url: base,
            api_key: "sk-test".to_string(),
            model: "gpt-image-1".to_string(),
        };
        let request = GenerateRequest {
            prompt: "a cat".to_string(),
            count: 1,
            ..GenerateRequest::default()
        };
        let client = reqwest::Client::new();
        let items = generate_image(&client, &config, &request).await.unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].extension, "png");
        assert!(items[0].mime.starts_with("image/png"));
        let request_text = captured.lock().unwrap().clone();
        assert!(request_text.starts_with("POST /images/generations"));
        assert!(request_text.contains("gpt-image-1"));
        assert!(request_text.contains("\"response_format\":\"b64_json\""));
    }

    #[tokio::test]
    async fn openai_image_retries_without_b64_when_rejected() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured_clone = captured.clone();
        tokio::spawn(async move {
            for index in 0..2 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 8192];
                let n = tokio::io::AsyncReadExt::read(&mut socket, &mut buf)
                    .await
                    .unwrap_or(0);
                captured_clone
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..n]).to_string());
                let (status, body) = if index == 0 {
                    (
                        "400 Bad Request",
                        json!({"error": {"message": "Unknown parameter: response_format"}})
                            .to_string(),
                    )
                } else {
                    (
                        "200 OK",
                        json!({"data": [{"b64_json": png_base64()}]}).to_string(),
                    )
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ =
                    tokio::io::AsyncWriteExt::write_all(&mut socket, response.as_bytes()).await;
            }
        });
        let config = MediaConfig {
            protocol: PROTOCOL_OPENAI_IMAGES.to_string(),
            base_url: format!("http://{addr}"),
            api_key: "sk-test".to_string(),
            model: "gpt-image-1".to_string(),
        };
        let request = GenerateRequest {
            prompt: "a cat".to_string(),
            count: 1,
            ..GenerateRequest::default()
        };
        let client = reqwest::Client::new();
        let items = generate_image(&client, &config, &request).await.unwrap();
        assert_eq!(items.len(), 1);
        let requests = captured.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].contains("response_format"));
        assert!(!requests[1].contains("response_format"));
    }

    #[tokio::test]
    async fn google_image_parses_inline_data() {
        let body = json!({
            "candidates": [{
                "content": {"parts": [
                    {"text": "ok"},
                    {"inlineData": {"mimeType": "image/png", "data": png_base64()}}
                ]}
            }]
        })
        .to_string();
        let (base, captured) = spawn_json_server(body).await;
        let config = MediaConfig {
            protocol: PROTOCOL_GOOGLE_IMAGES.to_string(),
            base_url: base,
            api_key: "key-test".to_string(),
            model: "gemini-2.5-flash-image".to_string(),
        };
        let request = GenerateRequest {
            prompt: "a cat".to_string(),
            aspect_ratio: Some("16:9".to_string()),
            count: 1,
            ..GenerateRequest::default()
        };
        let client = reqwest::Client::new();
        let items = generate_image(&client, &config, &request).await.unwrap();
        assert_eq!(items.len(), 1);
        let request_text = captured.lock().unwrap().clone();
        assert!(request_text.contains("/models/gemini-2.5-flash-image:generateContent"));
        assert!(request_text.to_ascii_lowercase().contains("x-goog-api-key"));
        assert!(request_text.contains("16:9"));
    }

    #[tokio::test]
    async fn dashscope_image_uses_compatible_mode_path() {
        let body = json!({"data": [{"b64_json": png_base64()}]}).to_string();
        let (base, captured) = spawn_json_server(body).await;
        let config = MediaConfig {
            protocol: PROTOCOL_DASHSCOPE_IMAGES.to_string(),
            base_url: format!("{base}/compatible-mode/v1"),
            api_key: "sk-test".to_string(),
            model: "qwen-image-3.0".to_string(),
        };
        let request = GenerateRequest {
            prompt: "a cat".to_string(),
            size: Some("1024*1024".to_string()),
            count: 1,
            ..GenerateRequest::default()
        };
        let client = reqwest::Client::new();
        let items = generate_image(&client, &config, &request).await.unwrap();
        assert_eq!(items.len(), 1);
        let request_text = captured.lock().unwrap().clone();
        assert!(request_text.starts_with("POST /compatible-mode/v1/images/generations"));
        assert!(request_text.contains("1024x1024"));
    }

    #[test]
    fn media_config_uses_protocol_and_defaults() {
        let provider = MediaProvider {
            id: "p1".to_string(),
            name: "阿里云百炼".to_string(),
            kind: MODEL_KIND_IMAGE.to_string(),
            protocol: String::new(),
            base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".to_string(),
            api_key: "sk-test".to_string(),
            model_ids: vec!["qwen-image-3.0".to_string()],
            model_names: Default::default(),
            created_at: String::new(),
            updated_at: String::new(),
        };
        let media = media_config(&provider, "qwen-image-3.0").unwrap();
        assert_eq!(media.protocol, PROTOCOL_DASHSCOPE_IMAGES);
        assert_eq!(dashes_root(&media.base_url), "https://dashscope.aliyuncs.com");
        assert!(media_config(&provider, "other-model").is_err());
        let mismatched = MediaProvider {
            kind: MODEL_KIND_VIDEO.to_string(),
            protocol: PROTOCOL_DASHSCOPE_IMAGES.to_string(),
            ..provider
        };
        assert!(media_config(&mismatched, "qwen-image-3.0").is_err());
    }

    #[tokio::test]
    async fn download_failure_reports_host_and_snippet() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0u8; 4096];
                let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buf).await;
                let body = "blocked by regional policy";
                let response = format!(
                    "HTTP/1.1 451 Unavailable For Legal Reasons\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ =
                    tokio::io::AsyncWriteExt::write_all(&mut socket, response.as_bytes()).await;
            }
        });
        let client = reqwest::Client::new();
        let error = download_media(&client, &format!("http://{addr}/image.png"), 1024 * 1024)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("HTTP 451"), "{error}");
        assert!(error.contains("127.0.0.1"), "{error}");
        assert!(error.contains("blocked by regional policy"), "{error}");
    }
}
