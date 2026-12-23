use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Runtime, Url, Webview, WebviewUrl,
    webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder},
};

use crate::error::{AppError, AppResult};

const BROWSER_LABEL: &str = "browser";
const MAIN_LABEL: &str = "main";

pub const AGENT_TOOLS: &[&str] = &[
    "browser_open",
    "browser_snapshot",
    "browser_click",
    "browser_type",
    "browser_press",
    "browser_extract",
];
pub const READ_TOOLS: &[&str] = &["browser_snapshot", "browser_extract"];

pub fn is_tool(name: &str) -> bool {
    AGENT_TOOLS.contains(&name)
}

pub fn is_read_tool(name: &str) -> bool {
    READ_TOOLS.contains(&name)
}

pub fn summarize(tool: &str, args: &Value) -> String {
    let field = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or("").trim();
    match tool {
        "browser_open" => format!("打开网页 {}", field("url")),
        "browser_click" => format!("点击页面元素 {}", field("ref")),
        "browser_type" => {
            let text = field("text");
            let clipped: String = text.chars().take(60).collect();
            let suffix = if args.get("submit").and_then(Value::as_bool).unwrap_or(false) {
                " 并提交"
            } else {
                ""
            };
            format!("在元素 {} 输入「{}」{suffix}", field("ref"), clipped)
        }
        "browser_press" => format!("按键 {}", field("key")),
        "browser_extract" => "提取当前网页正文".to_string(),
        _ => "读取当前网页快照".to_string(),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserState {
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserBounds {    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

fn webview_error(action: &str, error: tauri::Error) -> AppError {
    AppError::msg(format!("{action}失败：{error}"))
}

fn validate_url(raw: &str) -> AppResult<Url> {
    let parsed = Url::parse(raw.trim())
        .map_err(|_| AppError::msg("网址格式不正确，例如 https://example.com"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::msg("只允许打开 http/https 网页"));
    }
    Ok(parsed)
}

fn apply_bounds<R: Runtime>(webview: &Webview<R>, bounds: &BrowserBounds) -> AppResult<()> {
    webview
        .set_position(LogicalPosition::new(bounds.x, bounds.y))
        .map_err(|error| webview_error("调整浏览器位置", error))?;
    webview
        .set_size(LogicalSize::new(
            bounds.width.max(1.0),
            bounds.height.max(1.0),
        ))
        .map_err(|error| webview_error("调整浏览器尺寸", error))?;
    Ok(())
}

fn create_browser(app: &AppHandle, url: Url, bounds: &BrowserBounds) -> AppResult<Webview> {
    let window = app
        .get_webview_window(MAIN_LABEL)
        .map(|main| main.as_ref().window())
        .or_else(|| app.get_window(MAIN_LABEL))
        .ok_or_else(|| AppError::msg("主窗口不可用"))?;
    let new_window_app = app.clone();
    let builder = WebviewBuilder::new(BROWSER_LABEL, WebviewUrl::External(url))
        .on_page_load(move |webview, payload| {
            if matches!(payload.event(), PageLoadEvent::Started) {
                let _ = webview.emit("browser-navigated", payload.url().to_string());
            }
        })
        .on_new_window(move |url, _features| {
            let _ = new_window_app.emit("browser-new-window", url.to_string());
            NewWindowResponse::Deny
        });
    let webview = window
        .add_child(
            builder,
            LogicalPosition::new(bounds.x, bounds.y),
            LogicalSize::new(bounds.width.max(1.0), bounds.height.max(1.0)),
        )
        .map_err(|error| webview_error("打开内置浏览器", error))?;
    webview
        .show()
        .map_err(|error| webview_error("显示内置浏览器", error))?;
    Ok(webview)
}

#[tauri::command]
pub async fn browser_open(
    app: AppHandle,
    url: String,
    bounds: BrowserBounds,
) -> AppResult<()> {
    let url = validate_url(&url)?;
    if let Some(webview) = app.get_webview(BROWSER_LABEL) {
        apply_bounds(&webview, &bounds)?;
        webview
            .navigate(url)
            .map_err(|error| webview_error("打开网页", error))?;
        webview
            .show()
            .map_err(|error| webview_error("显示内置浏览器", error))?;
        return Ok(());
    }
    create_browser(&app, url, &bounds).map(|_| ())
}

#[tauri::command]
pub fn browser_set_bounds(
    app: AppHandle,
    bounds: BrowserBounds,
    visible: bool,
) -> AppResult<()> {
    let Some(webview) = app.get_webview(BROWSER_LABEL) else {
        return Ok(());
    };
    if bounds.width < 1.0 || bounds.height < 1.0 {
        webview
            .hide()
            .map_err(|error| webview_error("隐藏内置浏览器", error))?;
        return Ok(());
    }
    apply_bounds(&webview, &bounds)?;
    let result = if visible {
        webview.show()
    } else {
        webview.hide()
    };
    result.map_err(|error| webview_error("显示内置浏览器", error))?;
    Ok(())
}

#[tauri::command]
pub fn browser_history(app: AppHandle, action: String) -> AppResult<()> {
    let Some(webview) = app.get_webview(BROWSER_LABEL) else {
        return Ok(());
    };
    let script = match action.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        "reload" => "location.reload()",
        _ => return Err(AppError::msg("不支持的浏览器操作")),
    };
    webview
        .eval(script)
        .map_err(|error| webview_error("浏览器操作", error))?;
    Ok(())
}

#[tauri::command]
pub fn browser_close(app: AppHandle) -> AppResult<()> {
    if let Some(webview) = app.get_webview(BROWSER_LABEL) {
        webview
            .close()
            .map_err(|error| webview_error("关闭内置浏览器", error))?;
    }
    Ok(())
}

#[tauri::command]
pub fn browser_state(app: AppHandle) -> Option<BrowserState> {
    let webview = app.get_webview(BROWSER_LABEL)?;
    let url = webview
        .url()
        .map(|value| value.to_string())
        .unwrap_or_default();
    if url.is_empty() || url == "about:blank" {
        return None;
    }
    Some(BrowserState { url })
}

const STATUS_JS: &str = r##"(() => { try { return JSON.stringify({ ok: true, url: String(location.href), title: document.title || "", ready: String(document.readyState) }); } catch (e) { return JSON.stringify({ ok: false, error: String(e) }); } })()"##;

const SNAPSHOT_JS: &str = r##"(() => {
  try {
    document.querySelectorAll('[data-openwork-ref]').forEach((el) => el.removeAttribute('data-openwork-ref'));
    const norm = (value) => String(value || '').replace(/\s+/g, ' ').trim();
    const selector = 'a[href],button,input,textarea,select,summary,[role="button"],[role="link"],[role="textbox"],[role="checkbox"],[role="tab"],[contenteditable="true"]';
    const elements = [];
    let index = 0;
    for (const el of document.querySelectorAll(selector)) {
      if (index >= 120) break;
      if (el.disabled || el.getAttribute('aria-hidden') === 'true') continue;
      const rect = el.getBoundingClientRect();
      if (rect.width < 2 || rect.height < 2) continue;
      const style = getComputedStyle(el);
      if (style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) === 0) continue;
      index += 1;
      const ref = 'e' + index;
      el.setAttribute('data-openwork-ref', ref);
      const tag = el.tagName.toLowerCase();
      const label = norm(el.getAttribute('aria-label') || el.getAttribute('title') || el.getAttribute('placeholder') || (el.labels && el.labels[0] && el.labels[0].innerText) || el.innerText || el.value || '').slice(0, 80);
      const item = { ref, tag, label };
      const role = el.getAttribute('role');
      if (role) item.role = role;
      if (tag === 'a') item.href = String(el.getAttribute('href') || '').slice(0, 200);
      if (tag === 'input' || tag === 'textarea' || tag === 'select') {
        item.type = el.getAttribute('type') || tag;
        item.value = norm(el.value || '').slice(0, 80);
        if (el.placeholder) item.placeholder = norm(el.placeholder).slice(0, 60);
        if (el.type === 'checkbox' || el.type === 'radio') item.checked = !!el.checked;
      }
      if (el.isContentEditable) item.editable = true;
      elements.push(item);
    }
    const text = (document.body ? document.body.innerText : '').replace(/[ \t]+/g, ' ').replace(/\n\s*\n+/g, '\n').trim();
    return JSON.stringify({ ok: true, url: String(location.href), title: document.title || '', text: text.slice(0, 6000), textTruncated: text.length > 6000, elements });
  } catch (e) {
    return JSON.stringify({ ok: false, error: String(e) });
  }
})()"##;

const EXTRACT_JS: &str = r##"(() => {
  try {
    const text = (document.body ? document.body.innerText : '').replace(/[ \t]+/g, ' ').replace(/\n\s*\n+/g, '\n').trim();
    return JSON.stringify({ ok: true, url: String(location.href), title: document.title || '', text: text.slice(0, 12000), truncated: text.length > 12000 });
  } catch (e) {
    return JSON.stringify({ ok: false, error: String(e) });
  }
})()"##;

const CLICK_JS: &str = r##"(() => {
  try {
    const ref = __REF__;
    const el = document.querySelector('[data-openwork-ref="' + ref + '"]');
    if (!el) return JSON.stringify({ ok: false, error: '未找到该元素编号，请先调用 browser_snapshot 获取最新编号' });
    if (el.disabled) return JSON.stringify({ ok: false, error: '元素处于禁用状态' });
    el.scrollIntoView({ block: 'center', inline: 'center' });
    if (typeof el.focus === 'function') el.focus();
    el.click();
    return JSON.stringify({ ok: true, message: '已点击元素 ' + ref });
  } catch (e) {
    return JSON.stringify({ ok: false, error: String(e) });
  }
})()"##;

const TYPE_JS: &str = r##"(() => {
  try {
    const ref = __REF__;
    const text = __TEXT__;
    const submit = __SUBMIT__;
    const el = document.querySelector('[data-openwork-ref="' + ref + '"]');
    if (!el) return JSON.stringify({ ok: false, error: '未找到该元素编号，请先调用 browser_snapshot 获取最新编号' });
    if (el.disabled || el.readOnly) return JSON.stringify({ ok: false, error: '元素不可编辑' });
    el.scrollIntoView({ block: 'center', inline: 'center' });
    if (typeof el.focus === 'function') el.focus();
    if (el.isContentEditable) {
      el.textContent = text;
      el.dispatchEvent(new InputEvent('input', { bubbles: true, data: text, inputType: 'insertText' }));
    } else {
      const tag = el.tagName.toLowerCase();
      if (tag === 'input' && el.type === 'file') return JSON.stringify({ ok: false, error: '不支持向文件选择框输入文本' });
      if (tag === 'select') {
        const match = Array.from(el.options).find((option) => option.value === text || (option.textContent || '').trim() === text);
        if (!match) return JSON.stringify({ ok: false, error: '下拉框没有匹配的选项：' + text });
        el.value = match.value;
      } else {
        const proto = tag === 'textarea' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
        const setter = Object.getOwnPropertyDescriptor(proto, 'value');
        if (setter && setter.set) setter.set.call(el, text);
        else el.value = text;
      }
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
    }
    if (submit) {
      const enterDown = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true });
      const allowed = el.dispatchEvent(enterDown);
      el.dispatchEvent(new KeyboardEvent('keypress', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }));
      el.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
      const form = el.form || el.closest('form');
      if (allowed && form) {
        if (typeof form.requestSubmit === 'function') form.requestSubmit();
        else form.submit();
      }
    }
    return JSON.stringify({ ok: true, message: '已输入内容到 ' + ref + (submit ? ' 并提交' : '') });
  } catch (e) {
    return JSON.stringify({ ok: false, error: String(e) });
  }
})()"##;

const PRESS_JS: &str = r##"(() => {
  try {
    const key = __KEY__;
    const active = document.activeElement || document.body;
    if (key === 'Tab' || key === 'Shift+Tab') {
      const selector = 'a[href],button,input,textarea,select,summary,[contenteditable="true"],[tabindex]:not([tabindex="-1"])';
      const list = Array.from(document.querySelectorAll(selector)).filter((el) => !el.disabled && el.tabIndex >= 0 && el.getBoundingClientRect().width > 0 && el.getBoundingClientRect().height > 0);
      if (!list.length) return JSON.stringify({ ok: false, error: '页面没有可聚焦的元素' });
      const index = list.indexOf(active);
      const next = index < 0 ? 0 : (index + (key === 'Tab' ? 1 : -1) + list.length) % list.length;
      list[next].focus();
      return JSON.stringify({ ok: true, message: '焦点已移动到 ' + list[next].tagName.toLowerCase() });
    }
    const init = { key, code: key, bubbles: true, cancelable: true };
    if (key.length === 1) init.code = /[a-z]/i.test(key) ? 'Key' + key.toUpperCase() : key;
    const down = new KeyboardEvent('keydown', init);
    const allowed = active.dispatchEvent(down);
    active.dispatchEvent(new KeyboardEvent('keypress', init));
    active.dispatchEvent(new KeyboardEvent('keyup', init));
    if (key === 'Enter' && allowed && active && active.form) {
      if (typeof active.form.requestSubmit === 'function') active.form.requestSubmit();
      else active.form.submit();
    }
    return JSON.stringify({ ok: true, message: '已按键 ' + key });
  } catch (e) {
    return JSON.stringify({ ok: false, error: String(e) });
  }
})()"##;

fn parse_payload(raw: &str) -> Value {
    let unwrapped = match serde_json::from_str::<Value>(raw) {
        Ok(Value::String(inner)) => inner,
        _ => raw.to_string(),
    };
    serde_json::from_str::<Value>(&unwrapped).unwrap_or(Value::Null)
}

async fn eval_payload(webview: &Webview, script: &str, timeout: Duration) -> Result<Value, String> {
    let (sender, receiver) = tokio::sync::oneshot::channel::<String>();
    let slot = std::sync::Mutex::new(Some(sender));
    webview
        .eval_with_callback(script.to_string(), move |raw| {
            let taken = slot
                .lock()
                .ok()
                .and_then(|mut guard| guard.take());
            if let Some(sender) = taken {
                let _ = sender.send(raw);
            }
        })
        .map_err(|error| format!("执行页面脚本失败：{error}"))?;
    let raw = match tokio::time::timeout(timeout, receiver).await {
        Ok(Ok(raw)) => raw,
        Ok(Err(_)) => return Err("页面脚本回调已关闭".to_string()),
        Err(_) => return Err("页面脚本执行超时".to_string()),
    };
    if raw.trim().is_empty() {
        return Err("页面没有响应脚本（可能正在加载或受限）".to_string());
    }
    let value = parse_payload(&raw);
    if value.is_null() {
        return Err("无法解析页面脚本返回值".to_string());
    }
    Ok(value)
}

async fn page_status(webview: &Webview) -> Option<Value> {
    match eval_payload(webview, STATUS_JS, Duration::from_millis(1800)).await {
        Ok(value) if value.get("ok").and_then(Value::as_bool).unwrap_or(false) => Some(value),
        _ => None,
    }
}

async fn wait_page_ready(webview: &Webview, target_host: Option<&str>) -> Value {
    let mut last = Value::Null;
    for attempt in 0..25 {
        tokio::time::sleep(Duration::from_millis(220)).await;
        if let Some(status) = page_status(webview).await {
            let url = status.get("url").and_then(Value::as_str).unwrap_or("");
            let ready = status.get("ready").and_then(Value::as_str).unwrap_or("");
            let host_matches = match target_host {
                Some(host) => Url::parse(url)
                    .ok()
                    .and_then(|parsed| parsed.host_str().map(|value| value == host))
                    .unwrap_or(false),
                None => true,
            };
            let settled = ready == "complete" || (attempt >= 8 && ready == "interactive");
            last = status.clone();
            if settled && !url.starts_with("about:") && (host_matches || attempt >= 15) {
                return status;
            }
        }
    }
    last
}

fn status_text(status: &Value) -> String {
    let url = status.get("url").and_then(Value::as_str).unwrap_or("");
    let title = status.get("title").and_then(Value::as_str).unwrap_or("");
    if url.is_empty() {
        "页面尚未加载完成。".to_string()
    } else if title.is_empty() {
        format!("当前页面：{url}")
    } else {
        format!("当前页面：{title}（{url}）")
    }
}

async fn ensure_agent_webview(app: &AppHandle) -> Result<Webview, String> {
    if let Some(webview) = app.get_webview(BROWSER_LABEL) {
        return Ok(webview);
    }
    Err("内置浏览器尚未打开，请先调用 browser_open 打开网页".to_string())
}

async fn open_page(webview: &Webview, url: Url) -> Result<Value, String> {
    let host = url.host_str().map(str::to_string);
    webview
        .navigate(url)
        .map_err(|error| format!("打开网页失败：{error}"))?;
    Ok(wait_page_ready(webview, host.as_deref()).await)
}

pub async fn execute_agent_tool(tool: &str, args: &Value) -> Result<String, String> {
    let app = crate::notify::app_handle()
        .ok_or_else(|| "应用窗口尚未就绪，暂时无法使用内置浏览器".to_string())?;
    match tool {
        "browser_open" => {
            let raw = args.get("url").and_then(Value::as_str).unwrap_or("");
            let url = validate_url(raw).map_err(|error| error.to_string())?;
            if let Some(webview) = app.get_webview(BROWSER_LABEL) {
                let status = open_page(&webview, url).await?;
                return Ok(format!(
                    "已打开网页。{}。\n请调用 browser_snapshot 查看可交互元素编号与页面文本。",
                    status_text(&status)
                ));
            }
            let bounds = BrowserBounds {
                x: 64.0,
                y: 64.0,
                width: 1024.0,
                height: 680.0,
            };
            let host = url.host_str().map(str::to_string);
            let webview = create_browser(&app, url, &bounds).map_err(|error| error.to_string())?;
            let _ = webview.hide();
            let status = wait_page_ready(&webview, host.as_deref()).await;
            Ok(format!(
                "已在后台打开网页。{}。\n请调用 browser_snapshot 查看可交互元素编号与页面文本。",
                status_text(&status)
            ))
        }
        "browser_snapshot" => {
            let webview = ensure_agent_webview(&app).await?;
            let value = eval_payload(&webview, SNAPSHOT_JS, Duration::from_secs(12)).await?;
            if !value.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                let reason = value
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("未知错误");
                return Err(format!("读取页面快照失败：{reason}"));
            }
            Ok(format_snapshot(&value))
        }
        "browser_click" => {
            let reference = args
                .get("ref")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            validate_ref(reference)?;
            let webview = ensure_agent_webview(&app).await?;
            let script = CLICK_JS.replace("__REF__", &json!(reference).to_string());
            let value = eval_payload(&webview, &script, Duration::from_secs(10)).await?;
            require_ok(&value, "点击元素")?;
            tokio::time::sleep(Duration::from_millis(450)).await;
            let host = page_status(&webview)
                .await
                .and_then(|status| {
                    status
                        .get("url")
                        .and_then(Value::as_str)
                        .and_then(|url| Url::parse(url).ok())
                        .and_then(|url| url.host_str().map(str::to_string))
                });
            let host = host.as_deref();
            // Give navigations triggered by click a moment to start and settle.
            if let Some(status) = page_status(&webview).await
                && status.get("ready").and_then(Value::as_str) == Some("loading")
            {
                let _ = wait_page_ready(&webview, host).await;
            }
            Ok(format!(
                "已点击元素 {}。请调用 browser_snapshot 查看操作后的页面状态。",
                reference
            ))
        }
        "browser_type" => {
            let reference = args
                .get("ref")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            validate_ref(reference)?;
            let text = args.get("text").and_then(Value::as_str).unwrap_or("");
            if text.chars().count() > 4000 {
                return Err("输入文本过长（上限 4000 字符）".to_string());
            }
            let submit = args
                .get("submit")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let webview = ensure_agent_webview(&app).await?;
            let script = TYPE_JS
                .replace("__REF__", &json!(reference).to_string())
                .replace("__TEXT__", &json!(text).to_string())
                .replace("__SUBMIT__", if submit { "true" } else { "false" });
            let value = eval_payload(&webview, &script, Duration::from_secs(10)).await?;
            require_ok(&value, "输入文本")?;
            if submit {
                tokio::time::sleep(Duration::from_millis(600)).await;
                let host = page_status(&webview)
                    .await
                    .and_then(|status| {
                        status
                            .get("url")
                            .and_then(Value::as_str)
                            .and_then(|url| Url::parse(url).ok())
                            .and_then(|url| url.host_str().map(str::to_string))
                    });
                if let Some(status) = page_status(&webview).await
                    && status.get("ready").and_then(Value::as_str) == Some("loading")
                {
                    let _ = wait_page_ready(&webview, host.as_deref()).await;
                }
            }
            Ok(if submit {
                format!(
                    "已在 {} 输入内容并提交。请调用 browser_snapshot 查看提交后的结果。",
                    reference
                )
            } else {
                format!("已在 {} 输入内容。", reference)
            })
        }
        "browser_press" => {
            let key = args
                .get("key")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if key.is_empty() || key.chars().count() > 24 {
                return Err("browser_press 需要有效的 key，例如 Enter、Escape、Tab、ArrowDown".to_string());
            }
            let webview = ensure_agent_webview(&app).await?;
            let script = PRESS_JS.replace("__KEY__", &json!(key).to_string());
            let value = eval_payload(&webview, &script, Duration::from_secs(10)).await?;
            require_ok(&value, "按键操作")?;
            tokio::time::sleep(Duration::from_millis(300)).await;
            Ok(format!("已发送按键 {key}。"))
        }
        "browser_extract" => {
            let webview = ensure_agent_webview(&app).await?;
            let value = eval_payload(&webview, EXTRACT_JS, Duration::from_secs(12)).await?;
            if !value.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                let reason = value
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("未知错误");
                return Err(format!("提取页面正文失败：{reason}"));
            }
            let url = value.get("url").and_then(Value::as_str).unwrap_or("");
            let title = value.get("title").and_then(Value::as_str).unwrap_or("");
            let text = value.get("text").and_then(Value::as_str).unwrap_or("");
            let truncated = value
                .get("truncated")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut out = format!("标题：{title}\n网址：{url}\n\n{text}");
            if truncated {
                out.push_str("\n…（页面正文过长，已截断）");
            }
            Ok(out)
        }
        other => Err(format!("未知浏览器工具：{other}")),
    }
}

fn validate_ref(reference: &str) -> Result<(), String> {
    let valid = reference.len() >= 2
        && reference.len() <= 6
        && reference.starts_with('e')
        && reference[1..].chars().all(|ch| ch.is_ascii_digit());
    if valid {
        Ok(())
    } else {
        Err("元素编号格式不正确，应为 browser_snapshot 返回的 ref（例如 e3）".to_string())
    }
}

fn require_ok(value: &Value, action: &str) -> Result<(), String> {
    if value.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        return Ok(());
    }
    let reason = value
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("未知错误");
    Err(format!("{action}失败：{reason}"))
}

fn format_snapshot(value: &Value) -> String {
    let url = value.get("url").and_then(Value::as_str).unwrap_or("");
    let title = value.get("title").and_then(Value::as_str).unwrap_or("");
    let text = value.get("text").and_then(Value::as_str).unwrap_or("");
    let truncated = value
        .get("textTruncated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let elements = value
        .get("elements")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = format!("页面：{title}\n网址：{url}\n可交互元素（{} 个）：", elements.len());
    if elements.is_empty() {
        out.push_str("\n- （页面暂未发现可交互元素）");
    }
    for element in &elements {
        let reference = element.get("ref").and_then(Value::as_str).unwrap_or("");
        let tag = element.get("tag").and_then(Value::as_str).unwrap_or("");
        let role = element.get("role").and_then(Value::as_str).unwrap_or("");
        let label = element.get("label").and_then(Value::as_str).unwrap_or("");
        let mut detail = String::new();
        if let Some(input_type) = element.get("type").and_then(Value::as_str)
            && tag == "input"
        {
            detail.push_str(&format!(" type={input_type}"));
        }
        if let Some(href) = element.get("href").and_then(Value::as_str)
            && !href.is_empty()
        {
            detail.push_str(&format!(" href={href}"));
        }
        if let Some(placeholder) = element.get("placeholder").and_then(Value::as_str)
            && !placeholder.is_empty()
        {
            detail.push_str(&format!(" placeholder=\"{placeholder}\""));
        }
        if let Some(current) = element.get("value").and_then(Value::as_str)
            && !current.is_empty()
        {
            detail.push_str(&format!(" value=\"{current}\""));
        }
        if let Some(checked) = element.get("checked").and_then(Value::as_bool) {
            detail.push_str(&format!(" checked={checked}"));
        }
        if element
            .get("editable")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            detail.push_str(" [可编辑]");
        }
        let kind = if role.is_empty() { tag } else { role };
        let label = if label.is_empty() { "（无标签）" } else { label };
        out.push_str(&format!("\n- [{reference}] {kind}{detail}「{label}」"));
    }
    out.push_str("\n页面文本：\n");
    if text.trim().is_empty() {
        out.push_str("（无可见文本）");
    } else {
        out.push_str(text);
        if truncated {
            out.push_str("\n…（页面文本已截断，可用 browser_extract 查看更完整内容）");
        }
    }
    out
}
