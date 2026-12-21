use serde::Deserialize;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Runtime, Url, Webview, WebviewUrl,
    webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder},
};

use crate::error::{AppError, AppResult};

const BROWSER_LABEL: &str = "browser";
const MAIN_LABEL: &str = "main";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserBounds {
    pub x: f64,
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

fn create_browser(app: &AppHandle, url: Url, bounds: &BrowserBounds) -> AppResult<()> {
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
    Ok(())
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
    create_browser(&app, url, &bounds)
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
