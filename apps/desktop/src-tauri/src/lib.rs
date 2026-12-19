mod agent;
mod commands;
mod db;
mod error;
mod llm;
mod mcp;
mod models;
mod state;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use tauri::Manager;

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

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

    let saved_workspace = db
        .get_setting("workspace_path")?
        .map(PathBuf::from)
        .filter(|path| path.is_dir());
    let workspace = match saved_workspace {
        Some(path) => path,
        None => app_dir.join("workspace"),
    };
    std::fs::create_dir_all(&workspace)?;
    let workspace = workspace.canonicalize()?;
    db.set_setting("workspace_path", &workspace.to_string_lossy())?;

    let workspace_state = Arc::new(RwLock::new(workspace));
    let mcp_peer = tauri::async_runtime::block_on(mcp::start_builtin_mcp(workspace_state.clone()))?;

    Ok(AppState {
        db,
        workspace: workspace_state,
        mcp: mcp_peer,
        approvals: Arc::new(Mutex::new(HashMap::new())),
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let state = init_state(app.handle())?;
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::list_sessions,
            commands::create_session,
            commands::open_session,
            commands::rename_session,
            commands::delete_session,
            commands::send_message,
            commands::respond_approval,
            commands::save_settings,
            commands::set_workspace,
            commands::search_messages,
            commands::open_external,
            commands::open_artifact,
            commands::reveal_artifact,
        ])
        .run(tauri::generate_context!())
        .expect("error while running OpenWork");
}
