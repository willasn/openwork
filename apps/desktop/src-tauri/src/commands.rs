use std::path::{Path, PathBuf};
use std::process::Command;

use tauri::{AppHandle, Emitter, State};

use crate::agent;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::mcp;
use crate::models::*;
use crate::state::AppState;

const KEY_BASE_URL: &str = "provider_base_url";
const KEY_API_KEY: &str = "provider_api_key";
const KEY_MODEL: &str = "provider_model";
const KEY_MAX_ITERATIONS: &str = "max_iterations";
const KEY_WORKSPACE: &str = "workspace_path";

fn public_settings(db: &Db) -> AppResult<PublicSettings> {
    let base_url = db
        .get_setting(KEY_BASE_URL)?
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
    let model = db.get_setting(KEY_MODEL)?.unwrap_or_default();
    let api_key = db.get_setting(KEY_API_KEY)?.unwrap_or_default();
    let max_iterations = agent::max_iterations(db);
    let has_api_key = !api_key.is_empty();
    let api_key_hint = if has_api_key {
        let tail: String = {
            let chars: Vec<char> = api_key.chars().collect();
            let start = chars.len().saturating_sub(4);
            chars[start..].iter().collect()
        };
        Some(format!("••••{tail}"))
    } else {
        None
    };
    let configured = !base_url.trim().is_empty() && !model.trim().is_empty();
    Ok(PublicSettings {
        base_url,
        model,
        has_api_key,
        api_key_hint,
        max_iterations,
        configured,
    })
}

fn title_from_content(content: &str, max_chars: usize) -> String {
    let collapsed = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        "新对话".to_string()
    } else {
        truncate_chars(&collapsed, max_chars)
    }
}

#[tauri::command]
pub async fn get_bootstrap(app: AppHandle, state: State<'_, AppState>) -> AppResult<Bootstrap> {
    let workspace = state
        .workspace
        .read()
        .map_err(|_| AppError::msg("工作区状态不可用"))?
        .to_string_lossy()
        .to_string();
    let tools = mcp::list_tools(&state.mcp).await?;
    Ok(Bootstrap {
        app_version: app.package_info().version.to_string(),
        workspace,
        db_path: state.db.path().to_string_lossy().to_string(),
        settings: public_settings(&state.db)?,
        tools,
    })
}

#[tauri::command]
pub fn list_sessions(state: State<'_, AppState>) -> AppResult<Vec<Session>> {
    state.db.list_sessions()
}

#[tauri::command]
pub fn create_session(state: State<'_, AppState>, title: Option<String>) -> AppResult<Session> {
    let title = title
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "新对话".to_string());
    state.db.create_session(&truncate_chars(&title, 60))
}

#[tauri::command]
pub fn open_session(state: State<'_, AppState>, session_id: String) -> AppResult<SessionDetail> {
    let db = &state.db;
    let session = db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let messages = db.list_messages(&session_id)?;
    let tasks = db.list_tasks(&session_id)?;
    let artifacts = db.list_artifacts(&session_id)?;
    let audit = db.list_audit(&session_id, 100)?;
    Ok(SessionDetail {
        session,
        messages,
        tasks,
        artifacts,
        audit,
    })
}

#[tauri::command]
pub fn rename_session(
    state: State<'_, AppState>,
    session_id: String,
    title: String,
) -> AppResult<Session> {
    let title = title.trim();
    if title.is_empty() {
        return Err(AppError::msg("标题不能为空"));
    }
    state
        .db
        .rename_session(&session_id, &truncate_chars(title, 80))
}

#[tauri::command]
pub fn delete_session(state: State<'_, AppState>, session_id: String) -> AppResult<()> {
    if let Some(task_id) = state.db.running_task_id(&session_id)? {
        state.cancel_approvals_for_task(&task_id);
        return Err(AppError::msg(
            "当前会话还有任务正在运行，请等待完成后再删除",
        ));
    }
    state.db.delete_session(&session_id)?;
    Ok(())
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    content: String,
) -> AppResult<SendMessageResult> {
    let content = content.trim().to_string();
    if content.is_empty() {
        return Err(AppError::msg("消息内容不能为空"));
    }
    if content.chars().count() > 30_000 {
        return Err(AppError::msg("消息过长（上限 30000 字符）"));
    }
    // Fail fast before persisting anything when the model is not configured.
    agent::provider_config(&state.db)?;
    {
        let workspace = state
            .workspace
            .read()
            .map_err(|_| AppError::msg("工作区状态不可用"))?
            .clone();
        if !workspace.is_dir() {
            return Err(AppError::msg(format!(
                "工作区目录不可用：{}，请在设置中重新选择",
                workspace.display()
            )));
        }
    }
    if state.db.running_task_id(&session_id)?.is_some() {
        return Err(AppError::msg(
            "当前会话还有任务正在运行，请等待完成或处理审批",
        ));
    }
    let existing = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;

    let user_message = state.db.insert_message(NewMessage {
        session_id: &session_id,
        task_id: None,
        role: "user",
        content: &content,
        tool_calls: None,
        tool_call_id: None,
        name: None,
    })?;
    let task = state
        .db
        .create_task(&session_id, &title_from_content(&content, 48))?;
    let session = if existing.title.trim().is_empty() || existing.title == "新对话" {
        let title = title_from_content(&content, 40);
        state.db.rename_session(&session_id, &title)?
    } else {
        state.db.touch_session(&session_id)?;
        state
            .db
            .get_session(&session_id)?
            .ok_or_else(|| AppError::msg("会话不存在"))?
    };

    emit_event(
        &app,
        AgentEvent::MessageCreated {
            message: user_message.clone(),
        },
    );
    emit_event(
        &app,
        AgentEvent::SessionUpdated {
            session: session.clone(),
        },
    );
    emit_event(&app, AgentEvent::TaskUpdated { task: task.clone() });

    let run_state = state.inner().clone();
    let run_sink = agent::tauri_sink(app.clone());
    let run_session = session_id.clone();
    let run_task_id = task.id.clone();
    let result = SendMessageResult {
        session,
        message: user_message,
        task,
    };
    tauri::async_runtime::spawn(agent::run_task(
        run_sink,
        run_state,
        run_session,
        run_task_id,
    ));
    Ok(result)
}

#[tauri::command]
pub fn respond_approval(
    state: State<'_, AppState>,
    approval_id: String,
    allow: bool,
) -> AppResult<()> {
    state
        .respond_approval(&approval_id, allow)
        .map_err(AppError::msg)
}

#[tauri::command]
pub fn save_settings(
    state: State<'_, AppState>,
    input: SettingsInput,
) -> AppResult<PublicSettings> {
    let base_url = input.base_url.trim().trim_end_matches('/').to_string();
    let parsed = reqwest::Url::parse(&base_url)
        .map_err(|_| AppError::msg("Base URL 格式不正确，例如 https://api.openai.com/v1"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::msg("Base URL 需要以 http:// 或 https:// 开头"));
    }
    let model = input.model.trim();
    if model.is_empty() {
        return Err(AppError::msg("模型名称不能为空"));
    }
    state.db.set_setting(KEY_BASE_URL, &base_url)?;
    state.db.set_setting(KEY_MODEL, model)?;
    if input.clear_api_key {
        state.db.delete_setting(KEY_API_KEY)?;
    }
    if let Some(api_key) = input.api_key {
        let api_key = api_key.trim();
        if !api_key.is_empty() {
            state.db.set_setting(KEY_API_KEY, api_key)?;
        }
    }
    if let Some(max_iterations) = input.max_iterations {
        let value = max_iterations.clamp(1, 30);
        state
            .db
            .set_setting(KEY_MAX_ITERATIONS, &value.to_string())?;
    }
    public_settings(&state.db)
}

#[tauri::command]
pub fn set_workspace(state: State<'_, AppState>, path: String) -> AppResult<String> {
    let raw = path.trim();
    if raw.is_empty() {
        return Err(AppError::msg("工作区路径不能为空"));
    }
    let mut target = PathBuf::from(raw);
    if raw == "~" || raw.starts_with("~/") {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .map_err(|_| AppError::msg("无法定位用户主目录"))?;
        target = if raw == "~" {
            PathBuf::from(home)
        } else {
            Path::new(&home).join(&raw[2..])
        };
    }
    if !target.exists() {
        std::fs::create_dir_all(&target)
            .map_err(|error| AppError::msg(format!("无法创建工作区目录：{error}")))?;
    }
    if !target.is_dir() {
        return Err(AppError::msg("所选路径不是文件夹"));
    }
    let canonical = target
        .canonicalize()
        .map_err(|error| AppError::msg(format!("无法访问该目录：{error}")))?;
    let display = canonical.to_string_lossy().to_string();
    state.db.set_setting(KEY_WORKSPACE, &display)?;
    {
        let mut guard = state
            .workspace
            .write()
            .map_err(|_| AppError::msg("工作区状态不可用"))?;
        *guard = canonical;
    }
    Ok(display)
}

#[tauri::command]
pub fn search_messages(
    state: State<'_, AppState>,
    query: String,
    limit: Option<u32>,
) -> AppResult<Vec<SearchHit>> {
    state.db.search_messages(&query, limit.unwrap_or(20))
}

fn spawn_detached(mut command: Command) -> AppResult<()> {
    let mut child = command
        .spawn()
        .map_err(|error| AppError::msg(format!("无法启动系统程序：{error}")))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn open_with_system(path: &Path, reveal: bool) -> AppResult<()> {
    let command = if cfg!(target_os = "macos") {
        let mut cmd = Command::new("open");
        if reveal {
            cmd.arg("-R");
        }
        cmd.arg(path);
        cmd
    } else if cfg!(target_os = "windows") {
        let mut cmd = Command::new("explorer");
        if reveal {
            cmd.arg(format!("/select,{}", path.display()));
        } else {
            cmd.arg(path);
        }
        cmd
    } else {
        let target = if reveal {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        let mut cmd = Command::new("xdg-open");
        cmd.arg(target);
        cmd
    };
    spawn_detached(command)
}

#[tauri::command]
pub fn open_external(url: String) -> AppResult<()> {
    let parsed = reqwest::Url::parse(url.trim()).map_err(|_| AppError::msg("链接格式不正确"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::msg("只允许打开 http/https 链接"));
    }
    let url = parsed.to_string();
    let command = if cfg!(target_os = "macos") {
        let mut cmd = Command::new("open");
        cmd.arg(&url);
        cmd
    } else if cfg!(target_os = "windows") {
        let mut cmd = Command::new("rundll32");
        cmd.arg("url.dll,FileProtocolHandler").arg(&url);
        cmd
    } else {
        let mut cmd = Command::new("xdg-open");
        cmd.arg(&url);
        cmd
    };
    spawn_detached(command)
}

#[tauri::command]
pub fn open_artifact(state: State<'_, AppState>, artifact_id: String) -> AppResult<()> {
    let artifact = state
        .db
        .get_artifact(&artifact_id)?
        .ok_or_else(|| AppError::msg("产物记录不存在"))?;
    let path = PathBuf::from(&artifact.path);
    if !path.exists() {
        return Err(AppError::msg("文件已不存在，可能已被移动或删除"));
    }
    open_with_system(&path, false)
}

#[tauri::command]
pub fn reveal_artifact(state: State<'_, AppState>, artifact_id: String) -> AppResult<()> {
    let artifact = state
        .db
        .get_artifact(&artifact_id)?
        .ok_or_else(|| AppError::msg("产物记录不存在"))?;
    let path = PathBuf::from(&artifact.path);
    if !path.exists() {
        return Err(AppError::msg("文件已不存在，可能已被移动或删除"));
    }
    open_with_system(&path, true)
}

fn emit_event(app: &AppHandle, event: AgentEvent) {
    if let Err(error) = app.emit(event.name(), event) {
        eprintln!("[openwork] failed to emit event: {error}");
    }
}
