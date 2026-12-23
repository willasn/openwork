use std::sync::OnceLock;

use tauri::{AppHandle, Manager, UserAttentionType};
use tauri_plugin_notification::NotificationExt;

static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn install(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let handle = app.clone();
    if let Err(error) = app.notification().on_action(move |_action| {
        focus_main_window(&handle);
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

/// Sends a system notification when the main window is not focused.
pub fn notify_approval(summary: &str) {
    let Some(app) = APP.get() else {
        return;
    };
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if window.is_focused().unwrap_or(false) {
        return;
    }
    let body: String = if summary.chars().count() > 80 {
        let mut text: String = summary.chars().take(79).collect();
        text.push('…');
        text
    } else {
        summary.to_string()
    };
    if let Err(error) = app
        .notification()
        .builder()
        .title("OpenWork 需要确认操作")
        .body(body)
        .show()
    {
        eprintln!("[openwork] failed to show notification: {error}");
    }
    let _ = window.request_user_attention(Some(UserAttentionType::Informational));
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
