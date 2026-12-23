use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, Ordering};

use tauri::{AppHandle, Emitter, Manager, UserAttentionType};
use tauri_plugin_notification::NotificationExt;

use crate::models::{TASK_COMPLETED, TASK_FAILED};

static APP: OnceLock<AppHandle> = OnceLock::new();
static NAV_TARGETS: OnceLock<std::sync::Mutex<HashMap<i32, String>>> = OnceLock::new();
static NEXT_NOTIFICATION_ID: AtomicI32 = AtomicI32::new(1);

const MAX_NAV_TARGETS: usize = 50;

fn nav_targets() -> &'static std::sync::Mutex<HashMap<i32, String>> {
    NAV_TARGETS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn register_nav_target(session_id: &str) -> i32 {
    let id = NEXT_NOTIFICATION_ID.fetch_add(1, Ordering::Relaxed);
    let mut targets = nav_targets()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if targets.len() >= MAX_NAV_TARGETS {
        targets.clear();
    }
    targets.insert(id, session_id.to_string());
    id
}

fn take_nav_target(id: i32) -> Option<String> {
    nav_targets()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&id)
}

pub fn install(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let handle = app.clone();
    if let Err(error) = app.notification().on_action(move |action| {
        let target = action
            .notification()
            .and_then(|notification| take_nav_target(notification.id()));
        focus_main_window(&handle);
        if let Some(session_id) = target {
            let _ = handle.emit("notification-open-session", session_id);
        }
    }) {
        eprintln!("[openwork] failed to register notification action handler: {error}");
    }
}

pub fn app_handle() -> Option<AppHandle> {
    APP.get().cloned()
}

fn focus_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn main_window_focused() -> bool {
    APP.get()
        .and_then(|app| app.get_webview_window("main"))
        .and_then(|window| window.is_focused().ok())
        .unwrap_or(false)
}

fn truncate_chars(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() > limit {
        let mut result: String = trimmed.chars().take(limit.saturating_sub(1)).collect();
        result.push('…');
        result
    } else {
        trimmed.to_string()
    }
}

/// Sends a system notification when the main window is not focused.
pub fn notify_approval(summary: &str) {
    if main_window_focused() {
        return;
    }
    let Some(app) = APP.get() else {
        return;
    };
    let body = truncate_chars(summary, 80);
    if let Err(error) = app
        .notification()
        .builder()
        .title("OpenWork 需要确认操作")
        .body(body)
        .show()
    {
        eprintln!("[openwork] failed to show notification: {error}");
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.request_user_attention(Some(UserAttentionType::Informational));
    }
}

/// Sends a system notification when a background task finishes or fails.
/// Clicking the notification focuses the window and opens the target session.
pub fn notify_task_finished(
    session_id: &str,
    status: &str,
    session_title: &str,
    error: Option<&str>,
) {
    if !matches!(status, TASK_COMPLETED | TASK_FAILED) || main_window_focused() {
        return;
    }
    let Some(app) = APP.get() else {
        return;
    };
    let title = session_title.trim();
    let subject = if title.is_empty() {
        "当前会话".to_string()
    } else {
        format!("「{}」", truncate_chars(title, 32))
    };
    let (heading, body) = match status {
        TASK_COMPLETED => ("任务已完成", subject),
        TASK_FAILED => {
            let reason = error
                .map(|text| truncate_chars(text, 80))
                .unwrap_or_default();
            let detail = if reason.is_empty() {
                subject
            } else {
                format!("{subject}：{reason}")
            };
            ("任务执行失败", detail)
        }
        _ => return,
    };
    let notification_id = register_nav_target(session_id);
    if let Err(error) = app
        .notification()
        .builder()
        .id(notification_id)
        .title(heading)
        .body(body)
        .show()
    {
        let _ = take_nav_target(notification_id);
        eprintln!("[openwork] failed to show notification: {error}");
    }
}

/// Updates the dock/taskbar badge with the number of pending approvals.
pub fn sync_badge(count: usize) {
    let Some(app) = APP.get() else {
        return;
    };
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_badge_count(if count > 0 { Some(count as i64) } else { None });
        if count > 0 {
            let _ = window.request_user_attention(Some(UserAttentionType::Informational));
        }
    }
}
