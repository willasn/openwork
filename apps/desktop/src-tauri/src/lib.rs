mod agent;
mod browser;
mod commands;
mod db;
mod error;
mod llm;
mod mcp;
mod mcp_manager;
mod models;
mod skills;
mod state;
mod terminal;
mod webfetch;
mod websearch;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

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

fn create_main_window(app: &tauri::App) -> tauri::Result<()> {
    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("OpenWork")
        .inner_size(1320.0, 840.0)
        .min_inner_size(1040.0, 680.0)
        .center()
        .background_color(tauri::window::Color(244, 242, 237, 255));

    #[cfg(target_os = "macos")]
    {
        builder = builder
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
    }

    builder.build()?;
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
    let skill_catalogs = skills::load_catalogs(&skills_root, &roots);
    let workspace_state = Arc::new(RwLock::new(roots));
    let mcp_peer = tauri::async_runtime::block_on(mcp::start_builtin_mcp(
        workspace_state.clone(),
        skill_catalogs,
    ))?;
    let mcp_servers = McpManager::new();
    let connect_db = db.clone();
    let connect_manager = mcp_servers.clone();
    tauri::async_runtime::spawn(async move {
        connect_manager.connect_all(connect_db);
    });

    Ok(AppState {
        db,
        workspace: workspace_state,
        mcp: mcp_peer,
        mcp_servers,
        skills_root,
        approvals: Arc::new(Mutex::new(HashMap::new())),
        cancels: Arc::new(Mutex::new(HashMap::new())),
        terminals: TerminalManager::default(),
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let headless = is_headless();
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let state = init_state(app.handle())?;
            app.manage(state);
            if headless {
                #[cfg(target_os = "macos")]
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                eprintln!("[openwork] headless mode: window disabled, backend only");
            } else {
                create_main_window(app)?;
            }
            Ok(())
        });
    if !headless {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }));
    }
    builder
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::list_automations,
            commands::save_automation,
            commands::delete_automation,
            commands::list_sessions,
            commands::create_session,
            commands::open_session,
            commands::rename_session,
            commands::set_session_pinned,
            commands::delete_session,
            commands::compress_session,
            commands::send_message,
            commands::cancel_task,
            commands::respond_approval,
            commands::save_settings,
            commands::list_mcp_servers,
            commands::save_mcp_server,
            commands::delete_mcp_server,
            commands::reconnect_mcp_server,
            commands::test_mcp_server,
            commands::list_skills,
            commands::set_skill_enabled,
            commands::open_skills_dir,
            commands::import_skills,
            commands::list_model_providers,
            commands::save_model_provider,
            commands::delete_model_provider,
            commands::set_active_model,
            commands::fetch_provider_models,
            commands::verify_model_provider,
            commands::set_approval_mode,
            commands::create_workspace,
            commands::update_workspace,
            commands::set_workspace_pinned,
            commands::delete_workspace,
            commands::set_active_workspace,
            commands::git_repo_info,
            commands::git_checkout_branch,
            commands::search_messages,
            commands::open_external,
            commands::open_artifact,
            commands::reveal_artifact,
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
            terminal::terminal_create,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::terminal_kill,
            browser::browser_open,
            browser::browser_set_bounds,
            browser::browser_history,
            browser::browser_close,
        ])
        .run(tauri::generate_context!())
        .expect("error while running OpenWork");
}
