use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(test)]
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Emitter, State};

use crate::agent;
use crate::computer;
use crate::config::ConfigStore;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::git_sync;
use crate::llm;
use crate::mcp::{self, WorkspaceDirs};
use crate::mcp_manager::{self, McpManager};
use crate::models::*;
use crate::rules;
use crate::skills::{self, SkillRegistry};
use crate::snapshots;
use crate::state::AppState;
use crate::websearch;

const KEY_APPROVAL_MODE: &str = "approval_mode";
const KEY_ACTIVE_WORKSPACE: &str = "active_workspace_id";
const CONTEXT_WINDOW_OPTIONS: [&str; 5] = ["200K", "400K", "600K", "800K", "1M"];
const MODEL_CAPABILITIES: [&str; 2] = ["vision", "thinking"];
const THINKING_EFFORT_OPTIONS: [&str; 6] = ["minimal", "low", "medium", "high", "xhigh", "max"];
const DEFAULT_THINKING_EFFORT: &str = "medium";

fn expand_path(raw: &str) -> AppResult<PathBuf> {
    if raw == "~" || raw.starts_with("~/") {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .map_err(|_| AppError::msg("无法定位用户主目录"))?;
        return Ok(if raw == "~" {
            PathBuf::from(home)
        } else {
            Path::new(&home).join(&raw[2..])
        });
    }
    Ok(PathBuf::from(raw))
}

fn sync_workspace_roots(state: &AppState, workspace: &Workspace) -> AppResult<Vec<WorkspaceRoot>> {
    let roots = build_workspace_roots(&workspace.folders);
    let mut guard = state
        .workspace
        .write()
        .map_err(|_| AppError::msg("工作区状态不可用"))?;
    *guard = roots.clone();
    Ok(roots)
}

fn normalize_workspace_folders(raw_folders: &[String]) -> AppResult<Vec<String>> {
    let mut folders: Vec<String> = Vec::new();
    for raw in raw_folders {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let target = expand_path(trimmed)?;
        if !target.exists() {
            return Err(AppError::msg(format!("文件夹不存在：{trimmed}")));
        }
        if !target.is_dir() {
            return Err(AppError::msg(format!("所选路径不是文件夹：{trimmed}")));
        }
        let canonical = target
            .canonicalize()
            .map_err(|error| AppError::msg(format!("无法访问该目录：{error}")))?;
        let display = canonical.to_string_lossy().to_string();
        if !folders.contains(&display) {
            folders.push(display);
        }
    }
    if folders.is_empty() {
        return Err(AppError::msg("请至少添加一个文件夹"));
    }
    Ok(folders)
}

fn public_settings(db: &Db, config: &ConfigStore) -> AppResult<PublicSettings> {
    let active_pair = config.active_model_provider()?;
    let active = agent::provider_config(config, db).ok();
    let base_url = active
        .as_ref()
        .map(|config| config.base_url.clone())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
    let model = active
        .as_ref()
        .map(|config| config.model.clone())
        .unwrap_or_default();
    let model_display_name = active_pair
        .as_ref()
        .map(|(provider, model_id)| {
            provider
                .model_names
                .get(model_id)
                .cloned()
                .unwrap_or_else(|| model_id.clone())
        })
        .unwrap_or_default();
    let api_key = active
        .as_ref()
        .map(|config| config.api_key.clone())
        .unwrap_or_default();
    let has_api_key = !api_key.trim().is_empty();
    let api_key_hint = api_key_hint(&api_key);
    let configured = active.is_some();
    Ok(PublicSettings {
        base_url,
        model,
        model_display_name,
        active_provider_id: active_pair.map(|(provider, _)| provider.id),
        has_api_key,
        api_key_hint,
        approval_mode: agent::approval_mode(db).as_str().to_string(),
        theme: db
            .get_setting(KEY_THEME)
            .ok()
            .flatten()
            .filter(|value| matches!(value.as_str(), "light" | "dark" | "system"))
            .unwrap_or_else(|| "light".to_string()),
        web_search_enabled: websearch::enabled(db),
        web_search_provider: websearch::selected_provider(db).id.to_string(),
        web_search_api_key_hints: websearch::api_key_hints(db),
        computer_control_enabled: computer::enabled(db),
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

async fn load_skill_registry(state: &AppState) -> SkillRegistry {
    let roots = state
        .workspace
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    let catalogs = skills::load_catalogs(&state.skills_root, &roots);
    let mut registry = SkillRegistry::new(catalogs, &state.config);
    for (server_id, name, peer) in state.mcp_servers.connected_peers().await {
        registry.add_external_peer(&server_id, &name, peer).await;
    }
    registry
}

#[tauri::command]
pub async fn get_bootstrap(app: AppHandle, state: State<'_, AppState>) -> AppResult<Bootstrap> {
    let workspaces = state.db.list_workspaces()?;
    let active_workspace_id = state
        .db
        .get_setting(KEY_ACTIVE_WORKSPACE)?
        .filter(|id| workspaces.iter().any(|workspace| &workspace.id == id))
        .or_else(|| workspaces.first().map(|workspace| workspace.id.clone()));
    let tools = mcp::list_tools(&state.mcp).await?;
    let skills = load_skill_registry(&state).await.infos();
    let manual_rules = manual_rules_for(&state, active_workspace_id.as_deref());
    Ok(Bootstrap {
        app_version: app.package_info().version.to_string(),
        workspaces,
        active_workspace_id,
        db_path: state.db.path().to_string_lossy().to_string(),
        settings: public_settings(&state.db, &state.config)?,
        tools,
        skills,
        manual_rules,
    })
}

fn resolve_rules_workspace(
    state: &AppState,
    workspace_id: Option<&str>,
) -> AppResult<Option<Workspace>> {
    if let Some(id) = workspace_id.map(str::trim).filter(|id| !id.is_empty()) {
        return Ok(Some(
            state
                .db
                .get_workspace(id)?
                .ok_or_else(|| AppError::msg("工作区不存在"))?,
        ));
    }
    let workspaces = state.db.list_workspaces()?;
    let active_id = state.db.get_setting(KEY_ACTIVE_WORKSPACE)?;
    Ok(active_id
        .and_then(|id| workspaces.iter().find(|workspace| workspace.id == id).cloned())
        .or_else(|| workspaces.into_iter().next()))
}

fn rules_registry_for(
    state: &AppState,
    roots: &[WorkspaceRoot],
    provider: &str,
) -> rules::RuleRegistry {
    let provider = rules::normalize_provider(provider).unwrap_or("openwork");
    rules::RuleRegistry::load(roots, &state.rules_root, provider, &state.config)
}

fn manual_rules_for(state: &AppState, workspace_id: Option<&str>) -> Vec<RuleBrief> {
    let Ok(workspace) = resolve_rules_workspace(state, workspace_id) else {
        return Vec::new();
    };
    let Some(workspace) = workspace else {
        return Vec::new();
    };
    let roots = build_workspace_roots(&workspace.folders);
    rules_registry_for(state, &roots, &workspace.rule_provider).manual_briefs()
}

fn rules_state_for(state: &AppState, workspace_id: Option<&str>) -> AppResult<rules::RulesState> {
    let workspace = resolve_rules_workspace(state, workspace_id)?;
    let roots = workspace
        .as_ref()
        .map(|workspace| build_workspace_roots(&workspace.folders))
        .unwrap_or_default();
    let provider = workspace
        .as_ref()
        .map(|workspace| rules::normalize_provider(&workspace.rule_provider).unwrap_or("openwork").to_string())
        .unwrap_or_else(|| "openwork".to_string());
    let registry = rules_registry_for(state, &roots, &provider);
    let (user_enabled, project_enabled) = state.config.memory_enabled().unwrap_or((true, true));
    let mut memory = Vec::new();
    let user_path = rules::user_memory_path(&state.memory_root);
    memory.push(rules::MemoryView {
        scope: "user".to_string(),
        root_label: None,
        path: user_path.to_string_lossy().to_string(),
        content: std::fs::read_to_string(&user_path).unwrap_or_default(),
        enabled: user_enabled,
    });
    for root in roots.iter() {
        let path = rules::project_memory_path(&root.path);
        memory.push(rules::MemoryView {
            scope: "project".to_string(),
            root_label: Some(root.label.clone()),
            path: path.to_string_lossy().to_string(),
            content: std::fs::read_to_string(&path).unwrap_or_default(),
            enabled: project_enabled,
        });
    }
    Ok(rules::RulesState {
        provider,
        providers: rules::provider_infos(),
        detected: rules::detect_providers(&roots),
        rules: registry.views(),
        memory,
        manual_rules: registry.manual_briefs(),
    })
}

#[tauri::command]
pub fn get_rules_state(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
) -> AppResult<rules::RulesState> {
    rules_state_for(&state, workspace_id.as_deref())
}

#[tauri::command]
pub fn set_rule_provider(
    state: State<'_, AppState>,
    workspace_id: String,
    provider: String,
) -> AppResult<rules::RulesState> {
    if state.db.has_active_tasks()? {
        return Err(AppError::msg("有任务正在运行，暂时无法切换规则类型"));
    }
    let normalized = rules::normalize_provider(&provider)
        .ok_or_else(|| AppError::msg("不支持的规则类型"))?;
    state
        .db
        .set_workspace_rule_provider(workspace_id.trim(), normalized)?;
    rules_state_for(&state, Some(workspace_id.trim()))
}

#[tauri::command]
pub fn set_rule_enabled(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    rule_id: String,
    enabled: bool,
) -> AppResult<rules::RulesState> {
    state.config.set_rule_enabled(rule_id.trim(), enabled)?;
    rules_state_for(&state, workspace_id.as_deref())
}

#[tauri::command]
pub fn save_rule(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    input: rules::SaveRuleInput,
) -> AppResult<rules::RulesState> {
    let workspace = resolve_rules_workspace(&state, workspace_id.as_deref())?
        .ok_or_else(|| AppError::msg("当前没有可用工作区"))?;
    let roots = build_workspace_roots(&workspace.folders);
    let provider = rules::normalize_provider(&workspace.rule_provider).unwrap_or("openwork");
    let existing_id = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    match existing_id {
        Some(rule_id) => {
            let registry = rules_registry_for(&state, &roots, provider);
            let doc = registry
                .rules
                .iter()
                .find(|rule| rule.id == rule_id)
                .ok_or_else(|| AppError::msg("规则不存在或已被删除"))?;
            if input.content.trim().is_empty() {
                return Err(AppError::msg("规则内容不能为空"));
            }
            if input.content.len() as u64 > 1024 * 1024 {
                return Err(AppError::msg("规则内容过长"));
            }
            std::fs::write(&doc.path, &input.content)?;
        }
        None => {
            let name = input.name.as_deref().unwrap_or("");
            let content = if input.content.trim().is_empty() {
                rules::default_rule_content(provider, "always")
            } else {
                input.content
            };
            if content.trim().is_empty() {
                return Err(AppError::msg("规则内容不能为空"));
            }
            rules::create_rule_file(&roots, provider, name, &content)?;
        }
    }
    rules_state_for(&state, Some(&workspace.id))
}

#[tauri::command]
pub fn delete_rule(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    rule_id: String,
) -> AppResult<rules::RulesState> {
    let workspace = resolve_rules_workspace(&state, workspace_id.as_deref())?
        .ok_or_else(|| AppError::msg("当前没有可用工作区"))?;
    let roots = build_workspace_roots(&workspace.folders);
    let provider = rules::normalize_provider(&workspace.rule_provider).unwrap_or("openwork");
    let registry = rules_registry_for(&state, &roots, provider);
    let doc = registry
        .rules
        .iter()
        .find(|rule| rule.id == rule_id.trim())
        .ok_or_else(|| AppError::msg("规则不存在或已被删除"))?;
    std::fs::remove_file(&doc.path)?;
    let _ = state.config.set_rule_enabled(&doc.id, true);
    rules_state_for(&state, Some(&workspace.id))
}

#[tauri::command]
pub fn save_memory(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    input: rules::SaveMemoryInput,
) -> AppResult<rules::RulesState> {
    match input.scope.trim() {
        "user" => {
            if let Some(content) = input.content.as_deref() {
                rules::write_memory_file(&rules::user_memory_path(&state.memory_root), content)?;
            }
            if let Some(enabled) = input.enabled {
                state.config.set_memory_enabled("user", enabled)?;
            }
        }
        "project" => {
            let workspace = resolve_rules_workspace(&state, workspace_id.as_deref())?
                .ok_or_else(|| AppError::msg("当前没有可用工作区"))?;
            let roots = build_workspace_roots(&workspace.folders);
            let root = match input.root_label.as_deref().map(str::trim).filter(|label| !label.is_empty()) {
                Some(label) => roots
                    .iter()
                    .find(|root| root.label == label)
                    .ok_or_else(|| AppError::msg("工作区文件夹不存在"))?,
                None => roots
                    .first()
                    .ok_or_else(|| AppError::msg("当前工作区没有可用文件夹"))?,
            };
            if let Some(content) = input.content.as_deref() {
                rules::write_memory_file(&rules::project_memory_path(&root.path), content)?;
            }
            if let Some(enabled) = input.enabled {
                state.config.set_memory_enabled("project", enabled)?;
            }
        }
        _ => return Err(AppError::msg("未知的记忆作用域")),
    }
    rules_state_for(&state, workspace_id.as_deref())
}

#[tauri::command]
pub fn open_rules_dir(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
) -> AppResult<()> {
    let workspace = resolve_rules_workspace(&state, workspace_id.as_deref())?
        .ok_or_else(|| AppError::msg("当前没有可用工作区"))?;
    let roots = build_workspace_roots(&workspace.folders);
    let provider = rules::normalize_provider(&workspace.rule_provider).unwrap_or("openwork");
    let dir = rules::workspace_rule_dir(&roots, provider)?;
    open_with_system(&dir, false)
}

#[tauri::command]
pub async fn list_mcp_servers(state: State<'_, AppState>) -> AppResult<Vec<McpServerView>> {
    state.mcp_servers.list_views(&state.config).await
}

#[tauri::command]
pub async fn save_mcp_server(
    state: State<'_, AppState>,
    input: McpServerInput,
) -> AppResult<McpServerView> {
    let existing = match input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(id) => Some(
            state
                .config
                .get_mcp_server(id)?
                .ok_or_else(|| AppError::msg("MCP 服务不存在或已被删除"))?,
        ),
        None => None,
    };
    let previous = existing.clone();
    let server = mcp_manager::normalize_input(&input, existing)?;
    let reconnect = previous.as_ref().is_none_or(|old| {
        old.enabled != server.enabled
            || old.name != server.name
            || old.transport != server.transport
            || old.command != server.command
            || old.args != server.args
            || old.env != server.env
            || old.url != server.url
            || old.headers != server.headers
    });
    state.config.save_mcp_server(&server)?;
    state
        .mcp_servers
        .apply_config(&state.config, &server, reconnect)
        .await
}

#[tauri::command]
pub async fn delete_mcp_server(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.config.delete_mcp_server(&id)?;
    state.mcp_servers.remove(&id).await;
    Ok(())
}

#[tauri::command]
pub async fn reconnect_mcp_server(state: State<'_, AppState>, id: String) -> AppResult<McpServerView> {
    state.mcp_servers.refresh(&state.config, &id).await
}

#[tauri::command]
pub async fn test_mcp_server(input: McpServerInput) -> AppResult<Vec<ToolInfo>> {
    let server = mcp_manager::normalize_input(&input, None)?;
    McpManager::test_connection(&server).await
}

#[tauri::command]
pub async fn list_skills(state: State<'_, AppState>) -> AppResult<Vec<SkillInfo>> {
    Ok(load_skill_registry(&state).await.infos())
}

#[tauri::command]
pub async fn set_skill_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> AppResult<Vec<SkillInfo>> {
    skills::set_skill_enabled(&state.config, id.trim(), enabled)?;
    Ok(load_skill_registry(&state).await.infos())
}

#[tauri::command]
pub fn open_skills_dir(state: State<'_, AppState>) -> AppResult<()> {
    std::fs::create_dir_all(&state.skills_root)?;
    open_with_system(&state.skills_root, false)
}

#[tauri::command]
pub fn import_skills(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> AppResult<SkillImportResult> {
    skills::import_skill_folders(&state.skills_root, &paths)
}

fn automation_next_run(kind: &str, value: &str) -> AppResult<String> {
    let now = chrono::Utc::now();
    let next = match kind {
        "once" => chrono::DateTime::parse_from_rfc3339(value)
            .map_err(|_| AppError::msg("一次性计划时间格式无效"))?
            .with_timezone(&chrono::Utc),
        "interval" => {
            let seconds = value.parse::<i64>().map_err(|_| AppError::msg("间隔秒数无效"))?;
            if seconds < 60 { return Err(AppError::msg("执行间隔至少为 60 秒")); }
            now + chrono::Duration::seconds(seconds)
        }
        "daily" | "weekly" => {
            let time = chrono::NaiveTime::parse_from_str(value, "%H:%M").map_err(|_| AppError::msg("执行时间格式应为 HH:MM"))?;
            let today = now.date_naive().and_time(time).and_utc();
            let mut next = if today > now { today } else { today + chrono::Duration::days(1) };
            if kind == "weekly" { next += chrono::Duration::days(6); }
            next
        }
        _ => return Err(AppError::msg("不支持的执行周期")),
    };
    Ok(next.to_rfc3339())
}

#[tauri::command]
pub fn list_automations(state: State<'_, AppState>) -> AppResult<Vec<Automation>> {
    state.db.list_automations()
}

#[tauri::command]
pub fn save_automation(state: State<'_, AppState>, input: AutomationInput) -> AppResult<Automation> {
    if input.name.trim().is_empty() || input.prompt.trim().is_empty() {
        return Err(AppError::msg("请填写自动化名称和任务内容"));
    }
    if input.workspace_id.is_some() && state.db.get_workspace(input.workspace_id.as_deref().unwrap_or_default())?.is_none() {
        return Err(AppError::msg("所选工作区不存在"));
    }
    let active_id = state.db.get_setting(KEY_ACTIVE_WORKSPACE)?;
    if input.workspace_id.as_deref() != active_id.as_deref() {
        return Err(AppError::msg("自动化目前只能使用当前活动工作区；请先切换到目标工作区再保存"));
    }
    if input.timezone.trim().is_empty() { return Err(AppError::msg("请选择时区")); }
    let next = automation_next_run(&input.schedule_kind, &input.schedule_value)?;
    state.db.save_automation(&input, &next)
}

#[tauri::command]
pub fn delete_automation(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.db.delete_automation(&id)
}

#[tauri::command]
pub fn list_sessions(state: State<'_, AppState>) -> AppResult<Vec<Session>> {
    state.db.list_sessions()
}

#[tauri::command]
pub fn create_session(
    state: State<'_, AppState>,
    title: Option<String>,
    workspace_id: Option<String>,
) -> AppResult<Session> {
    let title = title
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "新对话".to_string());
    let workspace_id = workspace_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if let Some(id) = &workspace_id
        && state.db.get_workspace(id)?.is_none()
    {
        return Err(AppError::msg("工作区不存在"));
    }
    state
        .db
        .create_session(&truncate_chars(&title, 60), workspace_id.as_deref())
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
    let file_changes = db.latest_file_changes(&session_id)?;
    Ok(SessionDetail {
        session,
        messages,
        tasks,
        artifacts,
        audit,
        file_changes,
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
pub fn set_session_pinned(
    state: State<'_, AppState>,
    session_id: String,
    pinned: bool,
) -> AppResult<Session> {
    state.db.set_session_pinned(&session_id, pinned)
}

#[tauri::command]
pub fn get_history_stats(state: State<'_, AppState>) -> AppResult<HistoryStats> {
    state.db.history_stats()
}

#[tauri::command]
pub fn clear_history(state: State<'_, AppState>) -> AppResult<HistoryStats> {
    if state.db.has_running_task()? {
        return Err(AppError::msg("还有任务正在运行，请等待完成后再清理历史"));
    }
    state.db.clear_history()?;
    snapshots::cleanup(&state.snapshots_root, &state.db);
    state.db.history_stats()
}

#[tauri::command]
pub fn delete_session(state: State<'_, AppState>, session_id: String) -> AppResult<()> {
    if let Some(task_id) = state.db.running_task_id(&session_id)? {
        state.cancel_approvals_for_task(&task_id);
        return Err(AppError::msg(
            "当前会话还有任务正在运行，请等待完成后再删除",
        ));
    }
    let task_ids = state.db.task_ids_for_session(&session_id)?;
    state.db.delete_session(&session_id)?;
    snapshots::remove_task_snapshots(&state.snapshots_root, &task_ids);
    Ok(())
}

#[tauri::command]
pub fn revert_task_files(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    paths: Option<Vec<String>>,
) -> AppResult<Vec<FileChange>> {
    let task = state
        .db
        .get_task(&task_id)?
        .ok_or_else(|| AppError::msg("任务不存在"))?;
    let session = state
        .db
        .get_session(&task.session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let roots = agent::session_workspace_roots(&state.db, &session)?;
    let records = state.db.file_change_records(&task_id)?;
    let selected: Vec<_> = match paths.as_ref() {
        Some(paths) => records
            .into_iter()
            .filter(|record| paths.iter().any(|path| path == &record.path))
            .collect(),
        None => records,
    };
    if selected.is_empty() {
        return Err(AppError::msg("没有可还原的文件修改"));
    }
    let mut reverted = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for record in &selected {
        if let Err(error) = snapshots::revert(record, &roots) {
            failures.push(format!("{}：{}", record.path, error));
            continue;
        }
        state.db.delete_file_change(&task_id, &record.path)?;
        reverted += 1;
    }
    if paths.is_some() && reverted == 0 && !failures.is_empty() {
        return Err(AppError::msg(failures.join("；")));
    }
    let latest_task_id = state.db.latest_task_id(&session.id)?;
    let latest_changes = state.db.latest_file_changes(&session.id)?;
    if let Some(latest_id) = latest_task_id {
        emit_event(
            &app,
            AgentEvent::FileChangesUpdated {
                session_id: session.id.clone(),
                task_id: latest_id,
                files: latest_changes,
            },
        );
    }
    if reverted == 0 && !failures.is_empty() {
        return Err(AppError::msg(format!(
            "没有还原成功的文件：{}",
            failures.join("；")
        )));
    }
    state.db.touch_session(&session.id)?;
    state
        .db
        .file_change_records(&task_id)
        .map(|records| records.iter().map(FileChangeRecord::to_change).collect())
}

#[tauri::command]
pub fn revert_file_change(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    path: String,
) -> AppResult<Vec<FileChange>> {
    revert_task_files(app, state, task_id, Some(vec![path]))
}

#[tauri::command]
pub async fn compress_session(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<Session> {
    let state = state.inner().clone();
    if state.db.running_task_id(&session_id)?.is_some() {
        return Err(AppError::msg(
            "当前会话还有任务正在运行，请等待完成后再压缩",
        ));
    }
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let cutoff = session.context_cutoff_seq;
    let messages: Vec<Message> = state
        .db
        .list_messages(&session_id)?
        .into_iter()
        .filter(|message| message.seq > cutoff)
        .collect();
    if messages.is_empty() {
        return Err(AppError::msg(if cutoff > 0 {
            "当前上下文已是最新压缩状态"
        } else {
            "当前对话为空，无需压缩"
        }));
    }
    let transcript = agent::render_context_transcript(session.context_summary.as_deref(), &messages);
    if transcript.trim().is_empty() {
        return Err(AppError::msg("当前对话没有可压缩的内容"));
    }
    let mut provider = agent::provider_config(&state.config, &state.db)?;
    provider.session_id = session_id.clone();
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .build()?;
    let summary = agent::summarize_conversation(&client, &provider, &transcript).await?;
    let cutoff_seq = messages
        .iter()
        .map(|message| message.seq)
        .max()
        .unwrap_or(cutoff);
    let updated = state
        .db
        .set_session_context(&session_id, &summary, cutoff_seq)?;
    emit_event(
        &app,
        AgentEvent::SessionUpdated {
            session: updated.clone(),
        },
    );
    Ok(updated)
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
    agent::provider_config(&state.config, &state.db)?;
    if state.db.running_task_id(&session_id)?.is_some() {
        return Err(AppError::msg(
            "当前会话还有任务正在运行，请等待完成或处理审批",
        ));
    }
    let existing = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    agent::session_workspace_roots(&state.db, &existing)?;
    let user_message = state.db.insert_message(NewMessage {
        session_id: &session_id,
        task_id: None,
        role: "user",
        content: &content,
        reasoning: None,
        tool_calls: None,
        tool_call_id: None,
        name: None,
        attachments: None,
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
pub async fn steer_message(
    state: State<'_, AppState>,
    session_id: String,
    content: String,
) -> AppResult<bool> {
    let content = content.trim().to_string();
    if content.is_empty() {
        return Err(AppError::msg("消息内容不能为空"));
    }
    if content.chars().count() > 30_000 {
        return Err(AppError::msg("消息过长（上限 30000 字符）"));
    }
    let Some(task_id) = state.db.running_task_id(&session_id)? else {
        return Err(AppError::msg("当前没有运行中的任务"));
    };
    state.push_steer(&task_id, content);
    Ok(true)
}

#[tauri::command]
pub fn cancel_task(state: State<'_, AppState>, task_id: String) -> AppResult<bool> {
    Ok(state.cancel_task(&task_id))
}

#[tauri::command]
pub async fn resume_task(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
) -> AppResult<Task> {
    let task = state
        .db
        .get_task(&task_id)?
        .ok_or_else(|| AppError::msg("任务不存在"))?;
    if matches!(task.status.as_str(), TASK_RUNNING | TASK_WAITING_APPROVAL) {
        return Err(AppError::msg("任务仍在运行中"));
    }
    if state.db.get_session(&task.session_id)?.is_none() {
        return Err(AppError::msg("会话不存在或已被删除"));
    }
    agent::provider_config(&state.config, &state.db)?;
    if let Some(running) = state.db.running_task_id(&task.session_id)?
        && running != task_id
    {
        return Err(AppError::msg("当前会话还有任务正在运行，请等待完成后再继续"));
    }
    for step in task
        .steps
        .iter()
        .filter(|step| step.status == TASK_RUNNING || step.status == TASK_WAITING_APPROVAL)
    {
        let _ = state
            .db
            .set_step_status(&step.id, TASK_FAILED, Some("上次执行被中断"));
    }
    let updated = state.db.set_task_status(&task_id, TASK_RUNNING, None)?;
    emit_event(&app, AgentEvent::TaskUpdated { task: updated.clone() });
    let run_state = state.inner().clone();
    let run_sink = agent::tauri_sink(app.clone());
    let session_id = task.session_id.clone();
    tauri::async_runtime::spawn(agent::run_task(run_sink, run_state, session_id, task_id));
    Ok(updated)
}

#[tauri::command]
pub fn get_permissions(
    state: State<'_, AppState>,
) -> crate::permissions::PermissionConfig {
    state.permissions.load()
}

#[tauri::command]
pub fn save_permissions(
    state: State<'_, AppState>,
    config: crate::permissions::PermissionConfig,
) -> AppResult<crate::permissions::PermissionConfig> {
    let mut cleaned = config;
    cleaned.version = 1;
    let mut tools = BTreeMap::new();
    for (key, value) in cleaned.tools {
        let key = key.trim().to_string();
        if key.is_empty() {
            continue;
        }
        let decision = value.trim().to_ascii_lowercase();
        if !matches!(decision.as_str(), "allow" | "ask" | "deny") {
            return Err(AppError::msg(format!("无效的工具权限：{value}")));
        }
        tools.insert(key, decision);
    }
    cleaned.tools = tools;
    let mut rules = Vec::new();
    for rule in cleaned.command_rules {
        let pattern = rule.pattern.trim().to_string();
        if pattern.is_empty() {
            continue;
        }
        let decision = rule.decision.trim().to_ascii_lowercase();
        if !matches!(decision.as_str(), "allow" | "ask" | "deny") {
            return Err(AppError::msg(format!("无效的命令规则决策：{}", rule.decision)));
        }
        regex::Regex::new(&pattern)
            .map_err(|error| AppError::msg(format!("命令规则正则无效（{pattern}）：{error}")))?;
        rules.push(crate::permissions::CommandRule { pattern, decision });
    }
    cleaned.command_rules = rules;
    state.permissions.save(&cleaned)?;
    Ok(cleaned)
}

#[tauri::command]
pub fn respond_approval(
    state: State<'_, AppState>,
    approval_id: String,
    allow: bool,
    remember: Option<String>,
) -> AppResult<()> {
    state
        .respond_approval(&approval_id, allow, remember.as_deref())
        .map_err(AppError::msg)
}

fn validate_api_type(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    match trimmed {
        API_TYPE_CHAT | API_TYPE_RESPONSES | API_TYPE_ANTHROPIC => Ok(trimmed.to_string()),
        _ => Err(AppError::msg("不支持的 API 类型")),
    }
}

fn normalize_base_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|_| AppError::msg("Base URL 格式不正确，例如 https://api.example.com/v1"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::msg("Base URL 需要以 http:// 或 https:// 开头"));
    }
    Ok(trimmed.to_string())
}

fn normalize_model_ids(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        let id = item.trim();
        if id.is_empty() {
            continue;
        }
        if !out.iter().any(|existing| existing == id) {
            out.push(id.to_string());
        }
    }
    out
}

fn normalize_model_names(
    model_ids: &[String],
    raw: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for model_id in model_ids {
        if let Some(name) = raw.get(model_id) {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                out.insert(model_id.clone(), truncate_chars(trimmed, 40));
            }
        }
    }
    out
}

fn normalize_model_configs(
    model_ids: &[String],
    raw: &BTreeMap<String, ModelConfig>,
) -> BTreeMap<String, ModelConfig> {
    let mut out = BTreeMap::new();
    for model_id in model_ids {
        let Some(config) = raw.get(model_id) else {
            continue;
        };
        let mut windows: Vec<String> = CONTEXT_WINDOW_OPTIONS
            .iter()
            .filter(|option| config.context_windows.iter().any(|item| item == *option))
            .map(|option| option.to_string())
            .collect();
        if windows.is_empty() {
            windows = CONTEXT_WINDOW_OPTIONS
                .iter()
                .map(|option| option.to_string())
                .collect();
        }
        let default_window = if windows
            .iter()
            .any(|item| item == &config.default_context_window)
        {
            config.default_context_window.clone()
        } else {
            windows[0].clone()
        };
        let capabilities: Vec<String> = MODEL_CAPABILITIES
            .iter()
            .filter(|option| config.capabilities.iter().any(|item| item == *option))
            .map(|option| option.to_string())
            .collect();
        let thinking_enabled = capabilities.iter().any(|item| item == "thinking");
        let mut thinking_efforts: Vec<String> = Vec::new();
        let mut thinking_effort = String::new();
        if thinking_enabled {
            thinking_efforts = THINKING_EFFORT_OPTIONS
                .iter()
                .filter(|option| config.thinking_efforts.iter().any(|item| item == *option))
                .map(|option| option.to_string())
                .collect();
            if thinking_efforts.is_empty() {
                thinking_efforts = THINKING_EFFORT_OPTIONS
                    .iter()
                    .map(|option| option.to_string())
                    .collect();
            }
            thinking_effort = if thinking_efforts
                .iter()
                .any(|item| item == &config.thinking_effort)
            {
                config.thinking_effort.clone()
            } else if thinking_efforts
                .iter()
                .any(|item| item == DEFAULT_THINKING_EFFORT)
            {
                DEFAULT_THINKING_EFFORT.to_string()
            } else {
                thinking_efforts[0].clone()
            };
        }
        out.insert(
            model_id.clone(),
            ModelConfig {
                context_windows: windows,
                default_context_window: default_window,
                capabilities,
                thinking_efforts,
                thinking_effort,
            },
        );
    }
    out
}

fn extract_model_ids(value: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let arrays = [
        value.get("data").and_then(Value::as_array),
        value.get("models").and_then(Value::as_array),
    ];
    for array in arrays.into_iter().flatten() {
        for item in array {
            let raw = match item {
                Value::String(text) => text.trim().to_string(),
                other => other
                    .get("id")
                    .and_then(Value::as_str)
                    .or_else(|| other.get("name").and_then(Value::as_str))
                    .map(|text| text.trim().to_string())
                    .unwrap_or_default(),
            };
            let id = raw.strip_prefix("models/").unwrap_or(&raw).to_string();
            if !id.is_empty() && !out.iter().any(|existing| existing == &id) {
                out.push(id);
            }
        }
    }
    out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    out
}

fn extract_error_detail(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body)
        && let Some(message) = value
            .pointer("/error/message")
            .or_else(|| value.get("message"))
            .and_then(Value::as_str)
    {
        return message.to_string();
    }
    truncate_chars(body.trim(), 400)
}

async fn fetch_models_impl(
    input: FetchModelsInput,
    stored: Option<ModelProvider>,
) -> AppResult<Vec<String>> {
    let api_type = validate_api_type(&input.api_type)?;
    let base_url = normalize_base_url(&input.base_url)?;
    let api_key = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            stored
                .as_ref()
                .map(|provider| provider.api_key.trim().to_string())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_default();
    let url = if api_type == API_TYPE_ANTHROPIC {
        llm::anthropic_endpoint(&base_url, "models")
    } else {
        format!("{base_url}/models")
    };
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .build()?;
    let mut request = client.get(&url).header("Accept", "application/json");
    if !api_key.is_empty() {
        request = if api_type == API_TYPE_ANTHROPIC {
            request
                .header("x-api-key", &api_key)
                .header("anthropic-version", "2023-06-01")
        } else {
            request.bearer_auth(&api_key)
        };
    }
    let request = llm::with_provider_headers(request, &base_url, None);
    let response = request
        .send()
        .await
        .map_err(|error| AppError::msg(format!("无法连接模型服务（{url}）：{error}")))?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        let detail = extract_error_detail(&text);
        let hint = if status.as_u16() == 401 || status.as_u16() == 403 {
            "，请检查 API Key"
        } else if status.as_u16() == 404 {
            "，请检查 Base URL 或手动添加 Model ID"
        } else {
            ""
        };
        return Err(AppError::msg(format!(
            "获取模型列表失败（HTTP {}）：{}{}",
            status.as_u16(),
            detail,
            hint
        )));
    }
    let value: Value = response
        .json()
        .await
        .map_err(|error| AppError::msg(format!("无法解析模型列表：{error}")))?;
    Ok(extract_model_ids(&value))
}

#[tauri::command]
pub fn list_model_providers(state: State<'_, AppState>) -> AppResult<Vec<PublicModelProvider>> {
    Ok(state
        .config
        .list_model_providers()?
        .into_iter()
        .map(ModelProvider::into_public)
        .collect())
}

#[tauri::command]
pub fn save_model_provider(
    state: State<'_, AppState>,
    input: ModelProviderInput,
) -> AppResult<PublicSettings> {
    let name = {
        let trimmed = input.name.trim();
        if trimmed.is_empty() {
            "自定义模型".to_string()
        } else {
            truncate_chars(trimmed, 40)
        }
    };
    let api_type = validate_api_type(&input.api_type)?;
    let base_url = normalize_base_url(&input.base_url)?;
    let model_ids = normalize_model_ids(&input.model_ids);
    if model_ids.is_empty() {
        return Err(AppError::msg("请至少添加一个 Model ID"));
    }
    let model_names = normalize_model_names(&model_ids, &input.model_names);
    let model_configs = normalize_model_configs(&model_ids, &input.model_configs);
    let api_key_input = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let existing_id = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match existing_id {
        Some(id) => {
            if state.config.get_model_provider(id)?.is_none() {
                return Err(AppError::msg("模型配置不存在或已被删除"));
            }
            let key_update = if input.clear_api_key {
                Some("")
            } else {
                api_key_input
            };
            state.config.update_model_provider(
                id,
                &name,
                &api_type,
                &base_url,
                key_update,
                &model_ids,
                &model_names,
                &model_configs,
            )?;
        }
        None => {
            let provider = state.config.insert_model_provider(
                &name,
                &api_type,
                &base_url,
                api_key_input.unwrap_or(""),
                &model_ids,
                &model_names,
                &model_configs,
            )?;
            state.config.set_active_model(&provider.id, &model_ids[0])?;
        }
    }
    state.config.reconcile_active_model()?;
    public_settings(&state.db, &state.config)
}

#[tauri::command]
pub fn delete_model_provider(
    state: State<'_, AppState>,
    provider_id: String,
) -> AppResult<PublicSettings> {
    state.config.delete_model_provider(&provider_id)?;
    state.config.reconcile_active_model()?;
    public_settings(&state.db, &state.config)
}

#[tauri::command]
pub fn set_active_model(
    state: State<'_, AppState>,
    provider_id: String,
    model_id: String,
) -> AppResult<PublicSettings> {
    let provider = state
        .config
        .get_model_provider(&provider_id)?
        .ok_or_else(|| AppError::msg("模型配置不存在或已被删除"))?;
    if !provider.model_ids.iter().any(|id| id == &model_id) {
        return Err(AppError::msg("该 Model ID 不在当前配置中"));
    }
    state.config.set_active_model(&provider_id, &model_id)?;
    public_settings(&state.db, &state.config)
}

fn attach_provider_auth(
    request: reqwest::RequestBuilder,
    api_type: &str,
    api_key: &str,
) -> reqwest::RequestBuilder {
    if api_key.is_empty() {
        return request;
    }
    if api_type == API_TYPE_ANTHROPIC {
        request
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
    } else {
        request.bearer_auth(api_key)
    }
}

async fn probe_model_request(
    client: &reqwest::Client,
    api_type: &str,
    base_url: &str,
    api_key: &str,
    model_id: &str,
    session_id: &str,
) -> AppResult<()> {
    let (url, body) = match api_type {
        API_TYPE_RESPONSES => (
            format!("{}/responses", base_url.trim_end_matches('/')),
            serde_json::json!({
                "model": model_id,
                "input": "ping",
                "max_output_tokens": 16,
                "stream": false
            }),
        ),
        API_TYPE_ANTHROPIC => (
            llm::anthropic_endpoint(base_url, "messages"),
            serde_json::json!({
                "model": model_id,
                "max_tokens": 1,
                "messages": [{ "role": "user", "content": "ping" }]
            }),
        ),
        _ => {
            let mut body = serde_json::json!({
                "model": model_id,
                "messages": [{ "role": "user", "content": "ping" }],
                "max_tokens": 1,
                "stream": false
            });
            if llm::is_deepseek(base_url) {
                body["thinking"] = serde_json::json!({"type": "disabled"});
            }
            (
                format!("{}/chat/completions", base_url.trim_end_matches('/')),
                body,
            )
        }
    };
    let request = attach_provider_auth(
        client
            .post(&url)
            .header("Accept", "application/json")
            .json(&body),
        api_type,
        api_key,
    );
    let request = llm::with_provider_headers(request, base_url, Some(session_id));
    let response = request
        .send()
        .await
        .map_err(|error| AppError::msg(format!("无法连接模型服务（{url}）：{error}")))?;
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    let text = response.text().await.unwrap_or_default();
    let detail = extract_error_detail(&text);
    let hint = match status.as_u16() {
        401 | 403 => "，请检查 API Key",
        404 => "，请检查 Base URL 与 Model ID",
        _ => "",
    };
    Err(AppError::msg(format!(
        "连通性验证失败（HTTP {}）：{}{}",
        status.as_u16(),
        detail,
        hint
    )))
}

async fn verify_model_provider_impl(
    input: VerifyModelProviderInput,
    stored: Option<ModelProvider>,
) -> AppResult<()> {
    let api_type = validate_api_type(&input.api_type)?;
    let base_url = normalize_base_url(&input.base_url)?;
    let model_ids = normalize_model_ids(&input.model_ids);
    if model_ids.is_empty() {
        return Err(AppError::msg("请至少选择一个 Model ID"));
    }
    let api_key = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            stored
                .as_ref()
                .map(|provider| provider.api_key.trim().to_string())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_default();
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .build()?;
    let models_url = if api_type == API_TYPE_ANTHROPIC {
        llm::anthropic_endpoint(&base_url, "models")
    } else {
        format!("{base_url}/models")
    };
    let request = attach_provider_auth(
        client.get(&models_url).header("Accept", "application/json"),
        &api_type,
        &api_key,
    );
    let request = llm::with_provider_headers(request, &base_url, None);
    let response = request
        .send()
        .await
        .map_err(|error| AppError::msg(format!("无法连接模型服务（{models_url}）：{error}")))?;
    let status = response.status();
    if status.is_success() {
        let text = response.text().await.unwrap_or_default();
        if serde_json::from_str::<Value>(&text).is_ok() {
            return Ok(());
        }
    } else if matches!(status.as_u16(), 401 | 403) {
        let text = response.text().await.unwrap_or_default();
        let detail = extract_error_detail(&text);
        return Err(AppError::msg(format!(
            "连通性验证失败（HTTP {}）：{}{}",
            status.as_u16(),
            detail,
            "，请检查 API Key"
        )));
    }
    // Some compatible services do not expose /models; fall back to probing the model endpoint.
    let probe_session = format!("verify-{}", uuid::Uuid::new_v4().simple());
    probe_model_request(
        &client,
        &api_type,
        &base_url,
        &api_key,
        &model_ids[0],
        &probe_session,
    )
    .await
}

#[tauri::command]
pub async fn verify_model_provider(
    state: State<'_, AppState>,
    input: VerifyModelProviderInput,
) -> AppResult<()> {
    let stored = match input
        .provider_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(id) => state.config.get_model_provider(id)?,
        None => None,
    };
    verify_model_provider_impl(input, stored).await
}

#[tauri::command]
pub async fn fetch_provider_models(
    state: State<'_, AppState>,
    input: FetchModelsInput,
) -> AppResult<Vec<String>> {
    let stored = match input
        .provider_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(id) => state.config.get_model_provider(id)?,
        None => None,
    };
    fetch_models_impl(input, stored).await
}

#[tauri::command]
pub fn save_settings(
    state: State<'_, AppState>,
    input: SettingsInput,
) -> AppResult<PublicSettings> {
    if let Some(mode) = input.approval_mode.as_deref() {
        if !matches!(mode.trim(), APPROVAL_MODE_ASK | APPROVAL_MODE_AUTO | APPROVAL_MODE_FULL) {
            return Err(AppError::msg("未知的权限模式"));
        }
        state.db.set_setting(KEY_APPROVAL_MODE, mode.trim())?;
        let _ = state.permissions.set_mode(mode.trim());
    }
    if let Some(theme) = input.theme.as_deref() {
        let theme = theme.trim();
        if !matches!(theme, "light" | "dark" | "system") {
            return Err(AppError::msg("未知的主题"));
        }
        state.db.set_setting(KEY_THEME, theme)?;
    }
    if let Some(enabled) = input.web_search_enabled {
        state
            .db
            .set_setting(KEY_WEB_SEARCH_ENABLED, if enabled { "true" } else { "false" })?;
    }
    if let Some(enabled) = input.computer_control_enabled {
        state.db.set_setting(
            crate::models::KEY_COMPUTER_CONTROL_ENABLED,
            if enabled { "true" } else { "false" },
        )?;
    }
    if let Some(id) = input.web_search_provider.as_deref() {
        let spec = websearch::provider(id).ok_or_else(|| AppError::msg("未知的搜索提供商"))?;
        state.db.set_setting(KEY_WEB_SEARCH_PROVIDER, spec.id)?;
    }
    let provider = websearch::selected_provider(&state.db);
    if input.clear_web_search_api_key {
        state
            .db
            .delete_setting(&websearch::key_setting(provider.id))?;
    } else if let Some(key) = input
        .web_search_api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if key.chars().count() > 300 {
            return Err(AppError::msg("API Key 过长"));
        }
        state
            .db
            .set_setting(&websearch::key_setting(provider.id), key)?;
    }
    public_settings(&state.db, &state.config)
}

#[tauri::command]
pub fn set_approval_mode(state: State<'_, AppState>, mode: String) -> AppResult<String> {
    let normalized = mode.trim();
    if !matches!(normalized, APPROVAL_MODE_ASK | APPROVAL_MODE_AUTO | APPROVAL_MODE_FULL) {
        return Err(AppError::msg("未知的权限模式"));
    }
    state.db.set_setting(KEY_APPROVAL_MODE, normalized)?;
    let _ = state.permissions.set_mode(normalized);
    Ok(normalized.to_string())
}

#[tauri::command]
pub fn get_git_sync_config(state: State<'_, AppState>) -> AppResult<GitSyncConfigView> {
    Ok(state.config.git_sync_config()?.view())
}

#[tauri::command]
pub async fn test_git_sync(
    state: State<'_, AppState>,
    input: GitSyncInput,
) -> AppResult<GitSyncTestResult> {
    let existing = state.config.git_sync_config()?;
    let config = git_sync::resolve_input(&input, &existing)?;
    let repo = git_sync::verify_repo(&config).await?;
    state.config.save_git_sync_config(&config)?;
    Ok(GitSyncTestResult {
        config: config.view(),
        full_name: repo.full_name,
        branch: config.branch.clone(),
        default_branch: repo.default_branch,
    })
}

#[tauri::command]
pub async fn sync_git_config(state: State<'_, AppState>) -> AppResult<GitSyncResult> {
    let saved = state.config.git_sync_config()?;
    let config = git_sync::validate_saved_config(&saved)?;
    let mut files = state.config.export_sync_files()?;
    files.extend(git_sync::collect_skill_files(&state.skills_root)?);
    git_sync::sync_to_repo(&config, &files).await
}

#[tauri::command]
pub fn create_workspace(
    state: State<'_, AppState>,
    input: CreateWorkspaceInput,
) -> AppResult<Workspace> {
    if state.db.has_active_tasks()? {
        return Err(AppError::msg("有任务正在运行，暂时无法新建或切换工作区"));
    }
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::msg("工作区名称不能为空"));
    }
    let folders = normalize_workspace_folders(&input.folders)?;
    let icon = input
        .icon
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("folder");
    let color = input
        .color
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("#3b82f6");
    let workspace = state
        .db
        .create_workspace(&truncate_chars(name, 60), &folders, icon, color)?;
    let roots = sync_workspace_roots(&state, &workspace)?;
    if roots.is_empty() {
        return Err(AppError::msg("工作区文件夹不可用"));
    }
    state
        .db
        .set_setting(KEY_ACTIVE_WORKSPACE, &workspace.id)?;
    Ok(workspace)
}

#[tauri::command]
pub fn update_workspace(
    state: State<'_, AppState>,
    input: UpdateWorkspaceInput,
) -> AppResult<Workspace> {
    if state.db.has_active_tasks()? {
        return Err(AppError::msg("有任务正在运行，暂时无法编辑工作区"));
    }
    let existing = state
        .db
        .get_workspace(&input.id)?
        .ok_or_else(|| AppError::msg("工作区不存在"))?;
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::msg("工作区名称不能为空"));
    }
    let folders = normalize_workspace_folders(&input.folders)?;
    let icon = input
        .icon
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(existing.icon.as_str());
    let color = input
        .color
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(existing.color.as_str());
    let workspace = state.db.update_workspace(
        &existing.id,
        &truncate_chars(name, 60),
        &folders,
        icon,
        color,
    )?;
    let active_id = state.db.get_setting(KEY_ACTIVE_WORKSPACE)?;
    if active_id.as_deref() == Some(workspace.id.as_str()) {
        sync_workspace_roots(&state, &workspace)?;
    }
    Ok(workspace)
}

#[tauri::command]
pub fn set_workspace_pinned(
    state: State<'_, AppState>,
    workspace_id: String,
    pinned: bool,
) -> AppResult<Workspace> {
    state.db.set_workspace_pinned(&workspace_id, pinned)
}

#[tauri::command]
pub fn delete_workspace(state: State<'_, AppState>, workspace_id: String) -> AppResult<()> {
    if state.db.has_active_tasks()? {
        return Err(AppError::msg("有任务正在运行，暂时无法删除工作区"));
    }
    let workspace = state
        .db
        .get_workspace(&workspace_id)?
        .ok_or_else(|| AppError::msg("工作区不存在"))?;
    let active_id = state.db.get_setting(KEY_ACTIVE_WORKSPACE)?;
    let was_active = active_id.as_deref() == Some(workspace.id.as_str());
    state.db.delete_workspace(&workspace.id)?;
    if was_active {
        match state.db.list_workspaces()?.into_iter().next() {
            Some(next) => {
                state.db.set_setting(KEY_ACTIVE_WORKSPACE, &next.id)?;
                let _ = sync_workspace_roots(&state, &next);
            }
            None => {
                state.db.delete_setting(KEY_ACTIVE_WORKSPACE)?;
                if let Ok(mut guard) = state.workspace.write() {
                    guard.clear();
                }
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn set_active_workspace(
    state: State<'_, AppState>,
    workspace_id: String,
) -> AppResult<Workspace> {
    if state.db.has_active_tasks()? {
        return Err(AppError::msg("有任务正在运行，暂时无法切换工作区"));
    }
    let workspace = state
        .db
        .get_workspace(&workspace_id)?
        .ok_or_else(|| AppError::msg("工作区不存在"))?;
    let roots = sync_workspace_roots(&state, &workspace)?;
    if roots.is_empty() {
        return Err(AppError::msg("工作区文件夹不可用，请检查文件夹是否仍存在"));
    }
    state
        .db
        .set_setting(KEY_ACTIVE_WORKSPACE, &workspace.id)?;
    Ok(workspace)
}

fn find_git_root(folders: &[String]) -> Option<PathBuf> {
    for folder in folders {
        let output = match Command::new("git")
            .arg("-C")
            .arg(folder)
            .args(["rev-parse", "--show-toplevel"])
            .output()
        {
            Ok(output) => output,
            Err(_) => return None,
        };
        if !output.status.success() {
            continue;
        }
        let root = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !root.is_empty() {
            return Some(PathBuf::from(root));
        }
    }
    None
}

fn git_branch_info(folders: &[String]) -> AppResult<GitBranchInfo> {
    let Some(root) = find_git_root(folders) else {
        return Ok(GitBranchInfo {
            is_repo: false,
            current: None,
            branches: Vec::new(),
        });
    };
    let run_git = |args: &[&str]| -> AppResult<std::process::Output> {
        Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .map_err(|error| AppError::msg(format!("无法运行 git：{error}")))
    };
    let current_output = run_git(&["branch", "--show-current"])?;
    let current = if current_output.status.success() {
        let value = String::from_utf8_lossy(&current_output.stdout)
            .trim()
            .to_string();
        if value.is_empty() {
            None
        } else {
            Some(value)
        }
    } else {
        None
    };
    let branches_output = run_git(&["for-each-ref", "--format=%(refname:short)", "refs/heads"])?;
    if !branches_output.status.success() {
        return Err(AppError::msg(format!(
            "读取分支失败：{}",
            String::from_utf8_lossy(&branches_output.stderr).trim()
        )));
    }
    let branches = String::from_utf8_lossy(&branches_output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    Ok(GitBranchInfo {
        is_repo: true,
        current,
        branches,
    })
}

#[tauri::command]
pub fn git_repo_info(state: State<'_, AppState>, workspace_id: String) -> AppResult<GitBranchInfo> {
    let workspace = state
        .db
        .get_workspace(&workspace_id)?
        .ok_or_else(|| AppError::msg("工作区不存在"))?;
    git_branch_info(&workspace.folders)
}

#[tauri::command]
pub fn git_checkout_branch(
    state: State<'_, AppState>,
    workspace_id: String,
    branch: String,
) -> AppResult<GitBranchInfo> {
    let branch = branch.trim();
    if branch.is_empty() || branch.starts_with('-') {
        return Err(AppError::msg("分支名称无效"));
    }
    let workspace = state
        .db
        .get_workspace(&workspace_id)?
        .ok_or_else(|| AppError::msg("工作区不存在"))?;
    let root = find_git_root(&workspace.folders)
        .ok_or_else(|| AppError::msg("当前工作区不是 Git 仓库"))?;
    let output = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["checkout", branch])
        .output()
        .map_err(|error| AppError::msg(format!("无法运行 git：{error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = stderr.lines().next().unwrap_or("未知错误");
        return Err(AppError::msg(format!("切换分支失败：{detail}")));
    }
    git_branch_info(&workspace.folders)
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

fn open_in_terminal(dir: &Path) -> AppResult<()> {
    if cfg!(target_os = "macos") {
        let mut cmd = Command::new("open");
        cmd.arg("-a").arg("Terminal").arg(dir);
        return spawn_detached(cmd);
    }
    if cfg!(target_os = "windows") {
        let mut cmd = Command::new("cmd");
        cmd.arg("/C")
            .arg("start")
            .arg("")
            .arg("cmd")
            .arg("/K")
            .arg("cd /d")
            .arg(dir);
        return spawn_detached(cmd);
    }
    let target = dir.to_string_lossy().to_string();
    let candidates: [(&str, Vec<&str>); 6] = [
        ("x-terminal-emulator", vec!["--working-directory", target.as_str()]),
        ("gnome-terminal", vec!["--working-directory", target.as_str()]),
        ("konsole", vec!["--workdir", target.as_str()]),
        ("xfce4-terminal", vec!["--working-directory", target.as_str()]),
        ("kitty", vec!["--directory", target.as_str()]),
        ("alacritty", vec!["--working-directory", target.as_str()]),
    ];
    let mut last_error: Option<std::io::Error> = None;
    for (program, args) in candidates {
        let mut cmd = Command::new(program);
        cmd.args(&args);
        match cmd.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(());
            }
            Err(error) => last_error = Some(error),
        }
    }
    Err(AppError::msg(format!(
        "无法启动终端程序：{}",
        last_error.map(|error| error.to_string()).unwrap_or_default()
    )))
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

fn list_dir_impl(workspace: &WorkspaceDirs, raw: &str) -> AppResult<WorkspaceListing> {
    let input = raw.trim();
    let roots = mcp::load_roots(workspace).map_err(AppError::msg)?;
    if roots.len() > 1 && (input.is_empty() || input == ".") {
        let entries = roots
            .iter()
            .map(|root| WorkspaceEntry {
                name: root.label.clone(),
                path: root.label.clone(),
                kind: "dir".to_string(),
                size: None,
            })
            .collect();
        return Ok(WorkspaceListing {
            path: String::new(),
            entries,
        });
    }
    let lookup = if input.is_empty() { "." } else { input };
    let (dir, relative) = mcp::resolve_existing(workspace, lookup).map_err(AppError::msg)?;
    if !dir.is_dir() {
        return Err(AppError::msg(format!("不是目录：{lookup}")));
    }
    let base = if relative.is_empty() || relative == "." {
        String::new()
    } else {
        format!("{relative}/")
    };
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&dir)?.filter_map(|item| item.ok()) {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == ".git" || name == "node_modules" || name == ".DS_Store" {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if file_type.is_symlink() {
            continue;
        }
        let rel_path = format!("{base}{name}");
        if file_type.is_dir() {
            entries.push(WorkspaceEntry {
                name,
                path: rel_path,
                kind: "dir".to_string(),
                size: None,
            });
        } else if file_type.is_file() {
            entries.push(WorkspaceEntry {
                name,
                path: rel_path,
                kind: "file".to_string(),
                size: entry.metadata().ok().map(|meta| meta.len()),
            });
        }
    }
    entries.sort_by(|a, b| {
        let a_dir = a.kind == "dir";
        let b_dir = b.kind == "dir";
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(WorkspaceListing {
        path: relative,
        entries,
    })
}

fn read_file_impl(workspace: &WorkspaceDirs, path: &str) -> AppResult<WorkspaceFile> {
    let (target, relative) = mcp::resolve_existing(workspace, path).map_err(AppError::msg)?;
    let meta = std::fs::metadata(&target)?;
    if !meta.is_file() {
        return Err(AppError::msg(format!("不是文件：{path}")));
    }
    if meta.len() > mcp::MAX_READ_BYTES {
        return Err(AppError::msg(format!(
            "文件过大（{} 字节），编辑器打开上限为 {} MB",
            meta.len(),
            mcp::MAX_READ_BYTES / (1024 * 1024)
        )));
    }
    let bytes = std::fs::read(&target)?;
    if bytes.contains(&0) {
        return Err(AppError::msg(
            "这是二进制文件，无法在文本编辑器中打开，请用系统程序打开",
        ));
    }
    let content = String::from_utf8(bytes)
        .map_err(|_| AppError::msg("仅支持 UTF-8 文本文件，请用系统程序打开"))?;
    Ok(WorkspaceFile {
        path: relative,
        content,
        size: meta.len(),
    })
}

fn write_file_impl(
    workspace: &WorkspaceDirs,
    path: &str,
    content: &str,
) -> AppResult<WorkspaceWriteResult> {
    if content.len() > mcp::MAX_WRITE_BYTES {
        return Err(AppError::msg("写入内容超过 2MB 上限"));
    }
    let (target, relative) = mcp::resolve_for_write(workspace, path).map_err(AppError::msg)?;
    std::fs::write(&target, content.as_bytes())?;
    Ok(WorkspaceWriteResult {
        path: relative,
        size: content.len() as u64,
    })
}

fn create_file_impl(
    workspace: &WorkspaceDirs,
    path: &str,
) -> AppResult<WorkspaceWriteResult> {
    let (target, relative) = mcp::resolve_for_write(workspace, path).map_err(AppError::msg)?;
    if target.exists() {
        return Err(AppError::msg(format!("文件已存在：{relative}")));
    }
    std::fs::write(&target, b"")?;
    Ok(WorkspaceWriteResult {
        path: relative,
        size: 0,
    })
}

#[tauri::command]
pub fn list_workspace_dir(
    state: State<'_, AppState>,
    path: Option<String>,
) -> AppResult<WorkspaceListing> {
    list_dir_impl(&state.workspace, &path.unwrap_or_default())
}

#[tauri::command]
pub fn read_workspace_file(state: State<'_, AppState>, path: String) -> AppResult<WorkspaceFile> {
    read_file_impl(&state.workspace, &path)
}

#[tauri::command]
pub fn write_workspace_file(
    state: State<'_, AppState>,
    path: String,
    content: String,
) -> AppResult<WorkspaceWriteResult> {
    write_file_impl(&state.workspace, &path, &content)
}

#[tauri::command]
pub fn create_workspace_file(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<WorkspaceWriteResult> {
    create_file_impl(&state.workspace, &path)
}

#[tauri::command]
pub fn create_workspace_dir(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<WorkspaceWriteResult> {
    let normalized = path.trim().trim_end_matches('/');
    if normalized.is_empty() {
        return Err(AppError::msg("请填写文件夹名称"));
    }
    let (target, relative) =
        mcp::resolve_for_write(&state.workspace, normalized).map_err(AppError::msg)?;
    if target.exists() {
        return Err(AppError::msg(format!("文件夹已存在：{relative}")));
    }
    std::fs::create_dir(&target)?;
    Ok(WorkspaceWriteResult {
        path: relative,
        size: 0,
    })
}

#[tauri::command]
pub fn rename_workspace_file(
    state: State<'_, AppState>,
    path: String,
    new_name: String,
) -> AppResult<WorkspaceWriteResult> {
    let name = new_name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
        return Err(AppError::msg("请输入有效的名称"));
    }
    let (target, _) = mcp::resolve_existing(&state.workspace, &path).map_err(AppError::msg)?;
    let parent = target
        .parent()
        .ok_or_else(|| AppError::msg("无法定位所在目录"))?;
    let dest = parent.join(name);
    if dest.exists() {
        return Err(AppError::msg(format!("同名项目已存在：{name}")));
    }
    std::fs::rename(&target, &dest)?;
    let size = std::fs::metadata(&dest).map(|meta| meta.len()).unwrap_or(0);
    let next_path = match path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{name}"),
        None => name.to_string(),
    };
    Ok(WorkspaceWriteResult {
        path: next_path,
        size,
    })
}

#[tauri::command]
pub fn delete_workspace_file(state: State<'_, AppState>, path: String) -> AppResult<()> {
    let (target, _) = mcp::resolve_existing(&state.workspace, &path).map_err(AppError::msg)?;
    if target.is_dir() {
        std::fs::remove_dir_all(&target)?;
    } else {
        std::fs::remove_file(&target)?;
    }
    Ok(())
}

fn collect_search_entries(
    dir: &Path,
    root: &Path,
    label: Option<&str>,
    needle: &str,
    limit: usize,
    depth: u32,
    out: &mut Vec<WorkspaceEntry>,
) {
    if depth > 10 || out.len() >= limit {
        return;
    }
    let mut items: Vec<_> = match std::fs::read_dir(dir) {
        Ok(reader) => reader.filter_map(|item| item.ok()).collect(),
        Err(_) => return,
    };
    items.sort_by_key(|item| item.file_name().to_string_lossy().to_lowercase());
    for item in items {
        if out.len() >= limit {
            return;
        }
        let name = item.file_name().to_string_lossy().to_string();
        if name == ".git" || name == "node_modules" || name == ".DS_Store" {
            continue;
        }
        let file_type = match item.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = item.path();
        let rel = path
            .strip_prefix(root)
            .map(|value| value.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| name.clone());
        let display = match label {
            Some(label) => format!("{label}/{rel}"),
            None => rel.clone(),
        };
        if file_type.is_file() && name.to_lowercase().contains(needle) {
            out.push(WorkspaceEntry {
                name,
                path: display,
                kind: "file".to_string(),
                size: item.metadata().ok().map(|meta| meta.len()),
            });
        }
        if file_type.is_dir() {
            collect_search_entries(&path, root, label, needle, limit, depth + 1, out);
        }
    }
}

#[tauri::command]
pub fn search_workspace_files(
    state: State<'_, AppState>,
    query: String,
    workspace_id: Option<String>,
    limit: Option<usize>,
) -> AppResult<Vec<WorkspaceEntry>> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let roots = match workspace_id.filter(|id| !id.trim().is_empty()) {
        Some(id) => {
            let workspace = state
                .db
                .get_workspace(&id)?
                .ok_or_else(|| AppError::msg("工作区不存在"))?;
            build_workspace_roots(&workspace.folders)
        }
        None => mcp::load_roots(&state.workspace).map_err(AppError::msg)?,
    };
    if roots.is_empty() {
        return Ok(Vec::new());
    }
    let limit = limit.unwrap_or(80).clamp(1, 200);
    let multi = roots.len() > 1;
    let mut results = Vec::new();
    for root in &roots {
        let label = if multi { Some(root.label.as_str()) } else { None };
        collect_search_entries(&root.path, &root.path, label, &needle, limit, 0, &mut results);
        if results.len() >= limit {
            break;
        }
    }
    results.sort_by(|a, b| {
        let a_prefix = a.name.to_lowercase().starts_with(&needle);
        let b_prefix = b.name.to_lowercase().starts_with(&needle);
        b_prefix
            .cmp(&a_prefix)
            .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
    });
    results.truncate(limit);
    Ok(results)
}

#[tauri::command]
pub fn workspace_file_abs_path(state: State<'_, AppState>, path: String) -> AppResult<String> {
    let (target, _) = mcp::resolve_existing(&state.workspace, &path).map_err(AppError::msg)?;
    Ok(target.to_string_lossy().to_string())
}

#[tauri::command]
pub fn open_workspace_file(
    state: State<'_, AppState>,
    path: String,
    reveal: Option<bool>,
) -> AppResult<()> {
    let (target, _) = mcp::resolve_existing(&state.workspace, &path).map_err(AppError::msg)?;
    let reveal = reveal.unwrap_or(false);
    if !target.is_file() && !(reveal && target.is_dir()) {
        return Err(AppError::msg("目标不是文件"));
    }
    open_with_system(&target, reveal)
}

#[tauri::command]
pub fn open_workspace_in(
    state: State<'_, AppState>,
    workspace_id: String,
    target: String,
) -> AppResult<()> {
    let workspace = state
        .db
        .get_workspace(&workspace_id)?
        .ok_or_else(|| AppError::msg("工作区不存在"))?;
    let folder = workspace
        .folders
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| AppError::msg("工作区没有可用文件夹"))?;
    if !folder.is_dir() {
        return Err(AppError::msg("工作区文件夹不存在，可能已被移动或删除"));
    }
    match target.trim() {
        "finder" => open_with_system(&folder, false),
        "terminal" => open_in_terminal(&folder),
        other => Err(AppError::msg(format!("不支持的打开方式：{other}"))),
    }
}

fn emit_event(app: &AppHandle, event: AgentEvent) {
    if let Err(error) = app.emit(event.name(), event) {
        eprintln!("[openwork] failed to emit event: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openwork-files-test-{}", crate::models::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn extract_model_ids_handles_common_list_shapes() {
        let openai = serde_json::json!({
            "data": [{"id": "gpt-4o"}, {"id": "gpt-4o-mini"}, {"id": "gpt-4o"}]
        });
        assert_eq!(extract_model_ids(&openai), vec!["gpt-4o", "gpt-4o-mini"]);
        let anthropic = serde_json::json!({
            "data": [{"id": "claude-sonnet-4-5", "display_name": "Claude"}]
        });
        assert_eq!(extract_model_ids(&anthropic), vec!["claude-sonnet-4-5"]);
        let mixed = serde_json::json!({
            "models": ["models/gemini-2.5-pro", {"name": "qwen3.8-max"}]
        });
        assert_eq!(
            extract_model_ids(&mixed),
            vec!["gemini-2.5-pro", "qwen3.8-max"]
        );
    }

    #[test]
    fn workspace_files_listing_roundtrip_and_guards() {
        let ws = temp_workspace();
        let workspace = Arc::new(RwLock::new(vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: ws.clone(),
        }]));
        std::fs::create_dir_all(ws.join("notes")).unwrap();
        std::fs::create_dir_all(ws.join(".git")).unwrap();
        std::fs::create_dir_all(ws.join("node_modules")).unwrap();
        std::fs::write(ws.join(".git/config"), "x").unwrap();
        std::fs::write(ws.join("node_modules/pkg.js"), "x").unwrap();
        std::fs::write(ws.join(".DS_Store"), "x").unwrap();
        std::fs::write(ws.join("b.md"), "hello").unwrap();
        std::fs::write(ws.join("a.txt"), "world").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hosts", ws.join("link.txt")).unwrap();

        let listing = list_dir_impl(&workspace, "").unwrap();
        let names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["notes", "a.txt", "b.md"]);
        assert_eq!(listing.entries[0].kind, "dir");
        assert_eq!(listing.entries[2].path, "b.md");

        let nested = list_dir_impl(&workspace, "notes").unwrap();
        assert_eq!(nested.path, "notes");
        assert!(nested.entries.is_empty());

        create_file_impl(&workspace, "notes/todo.md").unwrap();
        assert!(ws.join("notes/todo.md").exists());
        let error = create_file_impl(&workspace, "notes/todo.md").unwrap_err();
        assert!(error.to_string().contains("已存在"));

        write_file_impl(&workspace, "notes/todo.md", "第一行\n第二行\n").unwrap();
        let file = read_file_impl(&workspace, "notes/todo.md").unwrap();
        assert_eq!(file.path, "notes/todo.md");
        assert_eq!(file.content, "第一行\n第二行\n");

        std::fs::write(ws.join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
        let error = read_file_impl(&workspace, "blob.bin").unwrap_err();
        assert!(error.to_string().contains("二进制"));

        let error = write_file_impl(&workspace, "../escape.txt", "nope").unwrap_err();
        assert!(error.to_string().contains(".."));
        let error = list_dir_impl(&workspace, "../").unwrap_err();
        assert!(error.to_string().contains("超出工作区"));

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn multi_root_workspace_listing_and_write() {
        let docs = temp_workspace();
        let assets = temp_workspace();
        std::fs::create_dir_all(docs.join("notes")).unwrap();
        std::fs::write(docs.join("notes/a.md"), "hello").unwrap();
        let workspace = Arc::new(RwLock::new(vec![
            WorkspaceRoot {
                label: "docs".to_string(),
                path: docs.clone(),
            },
            WorkspaceRoot {
                label: "assets".to_string(),
                path: assets.clone(),
            },
        ]));

        let root = list_dir_impl(&workspace, "").unwrap();
        let names: Vec<&str> = root.entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, vec!["docs", "assets"]);
        assert_eq!(root.entries[0].path, "docs");

        let nested = list_dir_impl(&workspace, "docs/notes").unwrap();
        assert_eq!(nested.path, "docs/notes");
        assert_eq!(nested.entries[0].path, "docs/notes/a.md");

        write_file_impl(&workspace, "assets/new/file.txt", "data").unwrap();
        assert!(assets.join("new/file.txt").exists());
        let error = write_file_impl(&workspace, "unknown/file.txt", "data").unwrap_err();
        assert!(error.to_string().contains("超出工作区"));

        let _ = std::fs::remove_dir_all(&docs);
        let _ = std::fs::remove_dir_all(&assets);
    }
}
