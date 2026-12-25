mod agent;
mod attachments;
mod bots;
mod balance;
mod browser;
mod catalog;
mod commands;
mod computer;
mod config;
mod db;
mod error;
mod generation;
mod git_sync;
mod llm;
mod mcp;
mod mcp_manager;
mod models;
mod notify;
mod permissions;
mod preview;
mod process;
mod rules;
mod runtime;
mod secrets;
mod skills;
mod snapshots;
mod state;
mod sync_merge;
mod terminal;
mod webfetch;
mod websearch;
mod worktree;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
#[cfg(not(target_os = "macos"))]
use tauri::menu::{Menu, MenuItem};
#[cfg(not(target_os = "macos"))]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

use crate::config::ConfigStore;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::mcp_manager::McpManager;
use crate::models::build_workspace_roots;
use crate::state::AppState;
use crate::terminal::TerminalManager;

fn is_headless() -> bool {
    if std::env::args().any(|arg| arg == "--headless") {
        return true;
    }
    std::env::var("OPENWORK_HEADLESS")
        .map(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn set_caption_colors(window: &tauri::WebviewWindow, dark: bool) {
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            attribute: u32,
            value: *const std::ffi::c_void,
            size: u32,
        ) -> i32;
    }

    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;
    // COLORREF 为 0x00BBGGRR，与前端画布 / 正文色保持一致
    let (caption, text): (u32, u32) = if dark {
        (0x0013_0F0D, 0x00F2_ECE9)
    } else {
        (0x00F8_F5F4, 0x001B_1614)
    };
    if let Ok(hwnd) = window.hwnd() {
        let hwnd = hwnd.0 as isize;
        unsafe {
            DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &caption as *const u32 as _, 4);
            DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, &text as *const u32 as _, 4);
        }
    }
}

pub(crate) fn apply_window_theme(window: &tauri::WebviewWindow, dark: bool) {
    #[cfg(target_os = "windows")]
    {
        let _ = window.set_theme(Some(if dark {
            tauri::Theme::Dark
        } else {
            tauri::Theme::Light
        }));
        set_caption_colors(window, dark);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (window, dark);
}

fn saved_window_theme(app: &AppHandle) -> Option<tauri::Theme> {
    let saved_theme = app
        .state::<AppState>()
        .db
        .get_setting(crate::models::KEY_THEME)
        .ok()
        .flatten();
    match saved_theme.as_deref() {
        Some("dark") => Some(tauri::Theme::Dark),
        Some("light") => Some(tauri::Theme::Light),
        _ => None,
    }
}

fn finish_window_theme(window: &tauri::WebviewWindow, preferred: Option<tauri::Theme>) {
    let dark = match preferred {
        Some(tauri::Theme::Dark) => true,
        Some(tauri::Theme::Light) => false,
        _ => matches!(window.theme(), Ok(tauri::Theme::Dark)),
    };
    let _ = window.set_background_color(Some(if dark {
        tauri::window::Color(13, 15, 19, 255)
    } else {
        tauri::window::Color(244, 245, 248, 255)
    }));
    apply_window_theme(window, dark);
}

fn create_main_window(app: &tauri::App) -> tauri::Result<()> {
    let preferred = saved_window_theme(app.handle());

    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("OpenWork")
        .inner_size(1320.0, 840.0)
        .min_inner_size(1040.0, 680.0)
        .center();

    // 调试构建常被 tauri dev 反复重启，避免每次创建窗口都把焦点从编辑器抢走
    if cfg!(debug_assertions) {
        builder = builder.focused(false);
    }

    #[cfg(target_os = "windows")]
    {
        builder = builder
            .theme(preferred)
            .decorations(false)
            .shadow(true);
    }

    #[cfg(target_os = "macos")]
    {
        builder = builder
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
    }

    let window = builder.build()?;
    finish_window_theme(&window, preferred);
    Ok(())
}

pub(crate) const WORKSPACE_WINDOW_PREFIX: &str = "workspace-";

pub(crate) fn open_workspace_window(
    app: &AppHandle,
    workspace: &crate::models::Workspace,
) -> AppResult<()> {
    let label = format!("{WORKSPACE_WINDOW_PREFIX}{}", workspace.id);
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(());
    }

    let preferred = saved_window_theme(app);
    let mut builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html".into()))
        .title(format!("{} - OpenWork", workspace.name))
        .inner_size(1120.0, 760.0)
        .min_inner_size(760.0, 560.0)
        .center();

    #[cfg(target_os = "windows")]
    {
        builder = builder
            .theme(preferred)
            .decorations(false)
            .shadow(true);
    }

    #[cfg(target_os = "macos")]
    {
        builder = builder
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
    }

    let window = builder
        .build()
        .map_err(|error| AppError::msg(format!("无法创建独立窗口：{error}")))?;
    finish_window_theme(&window, preferred);
    Ok(())
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(not(target_os = "macos"))]
fn create_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "tray-show", "显示主窗口", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "tray-quit", "退出 OpenWork", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut builder = TrayIconBuilder::with_id("openwork-tray")
        .tooltip("OpenWork")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray-show" => show_main_window(app),
            "tray-quit" => {
                let state = app.state::<AppState>();
                state.quitting.store(true, Ordering::SeqCst);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn init_state(app: &tauri::AppHandle) -> AppResult<AppState> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| AppError::msg(format!("无法定位应用数据目录：{error}")))?;
    std::fs::create_dir_all(&app_dir)?;

    let db = Db::open(&app_dir.join("openwork.sqlite3"))?;
    let recovered = db.recover_interrupted_tasks()?;
    if recovered > 0 {
        eprintln!("[openwork] marked {recovered} interrupted task(s) as failed");
    }
    let snapshots_root = app_dir.join("snapshots");
    std::fs::create_dir_all(&snapshots_root)?;
    snapshots::cleanup(&snapshots_root, &db);
    let screenshots_root = app_dir.join("screenshots");
    std::fs::create_dir_all(&screenshots_root)?;
    let attachments_root = app_dir.join("attachments");
    std::fs::create_dir_all(&attachments_root)?;
    let worktrees_root = app_dir.join("worktrees");
    std::fs::create_dir_all(&worktrees_root)?;
    let config = ConfigStore::open(&app_dir)?;
    config.migrate_from_db(&db)?;
    if let Err(error) = config.migrate_media_providers() {
        eprintln!("[openwork] failed to migrate media providers: {error}");
    }
    let permissions = crate::permissions::PermissionStore::open(&app_dir)?;
    permissions.set_mode(crate::agent::approval_mode(&db).as_str())?;

    let workspaces = db.list_workspaces()?;
    let active_id = db
        .get_setting("active_workspace_id")?
        .filter(|id| workspaces.iter().any(|workspace| &workspace.id == id))
        .or_else(|| workspaces.first().map(|workspace| workspace.id.clone()));
    let roots = active_id
        .as_ref()
        .and_then(|id| workspaces.iter().find(|workspace| &workspace.id == id))
        .map(|workspace| build_workspace_roots(&workspace.folders))
        .unwrap_or_default();

    let skills_root = skills::ensure_global_skills_dir(&app_dir);
    let rules_root = app_dir.join("rules");
    std::fs::create_dir_all(&rules_root)?;
    let memory_root = app_dir.join("memory");
    std::fs::create_dir_all(&memory_root)?;
    let skill_catalogs = skills::load_catalogs(&skills_root, &roots);
    let workspace_state = Arc::new(RwLock::new(roots));
    let mcp_peer = tauri::async_runtime::block_on(mcp::start_builtin_mcp(
        workspace_state.clone(),
        skill_catalogs,
    ))?;
    let processes = crate::process::ProcessManager::default();
    {
        let handle = app.clone();
        processes.set_on_change(std::sync::Arc::new(move |info| {
            use tauri::Emitter;
            let event = crate::models::AgentEvent::ProcessUpdated {
                session_id: info.session_id.clone(),
                task_id: info.task_id.clone(),
                process: crate::models::ProcessSnapshot::from_info(&info),
                delta: None,
                cursor: 0,
            };
            let _ = handle.emit(event.name(), event);
        }));
    }
    let mcp_servers = McpManager::new();
    let connect_config = config.clone();
    let connect_manager = mcp_servers.clone();
    tauri::async_runtime::spawn(async move {
        connect_manager.connect_all(connect_config);
    });

    Ok(AppState {
        db,
        config,
        workspace: workspace_state,
        mcp: mcp_peer,
        mcp_servers,
        skills_root,
        rules_root,
        memory_root,
        snapshots_root,
        screenshots_root,
        attachments_root,
        worktrees_root,
        approvals: Arc::new(Mutex::new(HashMap::new())),
        cancels: Arc::new(Mutex::new(HashMap::new())),
        steers: Arc::new(Mutex::new(HashMap::new())),
        unattended: Arc::new(Mutex::new(std::collections::HashSet::new())),
        aborts: Arc::new(Mutex::new(HashMap::new())),
        routine_runs: Arc::new(Mutex::new(std::collections::HashSet::new())),
        terminals: TerminalManager::default(),
        processes,
        permissions,
        quitting: Arc::new(AtomicBool::new(false)),
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let headless = is_headless();
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .register_uri_scheme_protocol("openwork-media", |ctx, request| {
            crate::commands::media_protocol_response(ctx.app_handle(), request)
        })
        .setup(move |app| {
            let state = init_state(app.handle())?;
            let scheduler_state = state.clone();
            app.manage(state);
            crate::notify::install(app.handle());
            commands::spawn_remote_check_loop(app.handle().clone(), scheduler_state.clone());
            bots::spawn_scheduler(app.handle().clone(), scheduler_state);
            if headless {
                #[cfg(target_os = "macos")]
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                eprintln!("[openwork] headless mode: window disabled, backend only");
            } else {
                create_main_window(app)?;
                #[cfg(not(target_os = "macos"))]
                create_tray(app)?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main"
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
            {
                let state = window.app_handle().state::<AppState>();
                if !state.quitting.load(Ordering::SeqCst) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        });
    if !headless {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }));
    }
    builder
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::list_bots,
            commands::get_bot_detail,
            commands::save_bot,
            commands::set_bot_enabled,
            commands::set_bot_routine_enabled,
            commands::run_bot_now,
            commands::delete_bot,
            commands::open_bot_chat,
            commands::set_session_model,
            commands::list_sessions,
            commands::create_session,
            commands::open_session,
            commands::rename_session,
            commands::set_session_pinned,
            commands::delete_session,
            commands::get_history_stats,
            commands::clear_history,
            commands::compress_session,
            commands::revert_task_files,
            commands::revert_file_change,
            commands::get_file_change_diff,
            commands::revert_file_change_hunk,
            commands::send_message,
            commands::regenerate_message,
            commands::edit_message,
            commands::branch_session,
            commands::import_chat_attachments,
            commands::save_chat_attachment,
            commands::preview_attachment,
            commands::open_attachment,
            commands::steer_message,
            commands::cancel_task,
            commands::resume_task,
            commands::respond_approval,
            commands::get_permissions,
            commands::save_permissions,
            commands::save_settings,
            commands::set_window_theme,
            runtime::get_runtime_environment,
            runtime::install_office_libraries,
            commands::list_mcp_servers,
            commands::save_mcp_server,
            commands::delete_mcp_server,
            commands::reconnect_mcp_server,
            commands::test_mcp_server,
            commands::list_skills,
            commands::set_skill_enabled,
            commands::open_skills_dir,
            commands::import_skills,
            commands::list_rule_providers,
            commands::save_rule_provider,
            commands::delete_rule_provider,
            commands::get_rules_state,
            commands::has_agents_rule,
            commands::list_global_rules,
            commands::set_global_rule_enabled,
            commands::save_global_rule,
            commands::delete_global_rule,
            commands::open_global_rules_dir,
            commands::set_rule_enabled,
            commands::save_rule,
            commands::delete_rule,
            commands::save_memory,
            commands::open_rules_dir,
            commands::get_model_catalog,
            commands::list_model_providers,
            commands::get_provider_balances,
            commands::save_model_provider,
            commands::delete_model_provider,
            commands::set_active_model,
            commands::set_title_model,
            commands::set_active_media_model,
            commands::list_media_providers,
            commands::save_media_provider,
            commands::delete_media_provider,
            commands::verify_media_provider,
            commands::fetch_provider_models,
            commands::verify_model_provider,
            commands::set_approval_mode,
            commands::get_git_sync_config,
            commands::set_git_auto_sync,
            commands::test_git_sync,
            commands::sync_git_config,
            commands::get_memo_board,
            commands::save_memo_board,
            commands::get_config_files,
            commands::save_config_file,
            commands::open_config_dir,
            commands::create_workspace,
            commands::update_workspace,
            commands::set_workspace_pinned,
            commands::delete_workspace,
            commands::set_active_workspace,
            commands::open_workspace_window,
            commands::git_repo_info,
            commands::git_checkout_branch,
            commands::enable_session_worktree,
            commands::remove_session_worktree,
            commands::open_session_worktree,
            commands::search_messages,
            commands::open_external,
            commands::open_artifact,
            commands::reveal_artifact,
            commands::preview_artifact,
            commands::write_export_file,
            commands::list_workspace_dir,
            commands::read_workspace_file,
            commands::write_workspace_file,
            commands::create_workspace_file,
            commands::create_workspace_dir,
            commands::rename_workspace_file,
            commands::delete_workspace_file,
            commands::workspace_file_abs_path,
            commands::search_workspace_files,
            commands::open_workspace_file,
            commands::open_workspace_in,
            process::list_agent_processes,
            process::stop_agent_process,
            terminal::terminal_create,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::terminal_kill,
            terminal::clipboard_read,
            terminal::clipboard_write,
            browser::browser_open,
            browser::browser_state,
            browser::browser_set_bounds,
            browser::browser_history,
            browser::browser_close,
        ])
        .build(tauri::generate_context!())
        .expect("error while running OpenWork")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                show_main_window(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}
