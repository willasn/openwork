use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(test)]
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};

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
use crate::preview;
use crate::rules;
use crate::skills::{self, SkillRegistry};
use crate::snapshots;
use crate::state::AppState;
use crate::websearch;
use crate::worktree;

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

fn create_session_worktree(
    app: Option<&AppHandle>,
    state: &AppState,
    session: &Session,
    workspace: &Workspace,
) -> AppResult<Session> {
    let created = worktree::create(workspace, &session.id, &state.worktrees_root)?;
    match state.db.set_session_worktree(
        &session.id,
        &created.path,
        &created.branch,
        created.base.as_deref(),
        &created.source,
    ) {
        Ok(updated) => {
            if let Some(app) = app {
                emit_event(
                    app,
                    AgentEvent::SessionUpdated {
                        session: updated.clone(),
                    },
                );
            }
            Ok(updated)
        }
        Err(error) => {
            let _ = worktree::remove(
                &state.worktrees_root,
                &created.source,
                &created.path,
                &created.branch,
                created.base.as_deref(),
            );
            Err(error)
        }
    }
}

fn cleanup_session_worktree(state: &AppState, session: &Session) -> AppResult<Option<String>> {
    let Some(path) = session.worktree_path.as_deref() else {
        return Ok(None);
    };
    let branch = session.worktree_branch.as_deref().unwrap_or("");
    let source = session.worktree_source.as_deref().unwrap_or("");
    let removed = worktree::remove(
        &state.worktrees_root,
        source,
        path,
        branch,
        session.worktree_base.as_deref(),
    )?;
    Ok(removed.kept_branch)
}

/// Rewrites attachment paths that were saved into the main workspace before a
/// draft session created its worktree.
fn rebase_attachments_for_worktree(
    session: &Session,
    attachments: &[MessageAttachment],
) -> Vec<MessageAttachment> {
    let Some(worktree_path) = session.worktree_path.as_deref() else {
        return attachments.to_vec();
    };
    let Some(source) = session.worktree_source.as_deref() else {
        return attachments.to_vec();
    };
    let source_dir = Path::new(source).join(".openwork").join("attachments");
    let target_dir = Path::new(worktree_path).join(".openwork").join("attachments");
    attachments
        .iter()
        .map(|attachment| {
            let path = Path::new(&attachment.path);
            if let Ok(relative) = path.strip_prefix(&source_dir) {
                let target = target_dir.join(relative);
                if target.is_file() {
                    return MessageAttachment {
                        mime: attachment.mime.clone(),
                        path: target.to_string_lossy().to_string(),
                    };
                }
            }
            attachment.clone()
        })
        .collect()
}

fn workspace_dirs_for(
    state: &AppState,
    session_id: Option<&str>,
) -> AppResult<WorkspaceDirs> {
    if let Some(id) = session_id.map(str::trim).filter(|id| !id.is_empty()) {
        if let Some(session) = state.db.get_session(id)? {
            let roots = agent::session_workspace_roots(&state.db, &session)?;
            return Ok(std::sync::Arc::new(std::sync::RwLock::new(roots)));
        }
    }
    Ok(state.workspace.clone())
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

fn workspace_session_limit(db: &Db) -> u32 {
    db.get_setting(KEY_WORKSPACE_SESSION_LIMIT)
        .ok()
        .flatten()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|limit| (1..=MAX_WORKSPACE_SESSION_LIMIT).contains(limit))
        .unwrap_or(DEFAULT_WORKSPACE_SESSION_LIMIT)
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
        .map(|(provider, model_id)| provider.display_name_for(model_id))
        .unwrap_or_default();
    let api_key = active
        .as_ref()
        .map(|config| config.api_key.clone())
        .unwrap_or_default();
    let has_api_key = !api_key.trim().is_empty();
    let api_key_hint = api_key_hint(&api_key);
    let configured = active.is_some();
    let image_pair = config.active_media_model(MODEL_KIND_IMAGE).ok().flatten();
    let video_pair = config.active_media_model(MODEL_KIND_VIDEO).ok().flatten();
    let title_pair = config.title_model_provider()?;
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
        workspace_session_limit: workspace_session_limit(db),
        configured,
        active_image_provider_id: image_pair.as_ref().map(|(provider, _)| provider.id.clone()),
        active_image_model_id: image_pair.map(|(_, model_id)| model_id),
        active_video_provider_id: video_pair.as_ref().map(|(provider, _)| provider.id.clone()),
        active_video_model_id: video_pair.map(|(_, model_id)| model_id),
        title_provider_id: title_pair.as_ref().map(|(provider, _)| provider.id.clone()),
        title_model_id: title_pair.map(|(_, model_id)| model_id),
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

async fn load_skill_registry_for_roots(state: &AppState, roots: &[WorkspaceRoot]) -> SkillRegistry {
    let catalogs = skills::load_catalogs(&state.skills_root, roots);
    let mut registry = SkillRegistry::new(catalogs, &state.config);
    for (server_id, name, peer) in state.mcp_servers.connected_peers().await {
        registry.add_external_peer(&server_id, &name, peer).await;
    }
    registry
}

async fn load_skill_registry(state: &AppState) -> SkillRegistry {
    let roots = state
        .workspace
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    load_skill_registry_for_roots(state, &roots).await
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
    providers: &[String],
    include_agents: bool,
) -> rules::RuleRegistry {
    rules::RuleRegistry::load(
        roots,
        &state.rules_root,
        providers,
        include_agents,
        &state.config,
    )
}

fn manual_rules_for(state: &AppState, workspace_id: Option<&str>) -> Vec<RuleBrief> {
    let Ok(workspace) = resolve_rules_workspace(state, workspace_id) else {
        return Vec::new();
    };
    let Some(workspace) = workspace else {
        return Vec::new();
    };
    let roots = build_workspace_roots(&workspace.folders);
    rules_registry_for(
        state,
        &roots,
        &workspace.rule_providers,
        workspace.include_agents,
    )
    .manual_briefs()
}

fn rules_state_for(state: &AppState, workspace_id: Option<&str>) -> AppResult<rules::RulesState> {
    let workspace = resolve_rules_workspace(state, workspace_id)?;
    let roots = workspace
        .as_ref()
        .map(|workspace| build_workspace_roots(&workspace.folders))
        .unwrap_or_default();
    let providers = workspace
        .as_ref()
        .map(|workspace| workspace.rule_providers.clone())
        .unwrap_or_else(|| vec!["openwork".to_string()]);
    let include_agents = workspace
        .as_ref()
        .map(|workspace| workspace.include_agents)
        .unwrap_or(true);
    let provider = providers
        .first()
        .cloned()
        .unwrap_or_else(|| "openwork".to_string());
    let specs = rules::provider_infos(&state.config);
    let registry = rules_registry_for(state, &roots, &providers, include_agents);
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
        providers: specs.clone(),
        detected: rules::detect_providers(&roots, &specs),
        rules: registry.views(),
        memory,
        manual_rules: registry.manual_briefs(),
    })
}

#[tauri::command]
pub fn list_rule_providers(state: State<'_, AppState>) -> Vec<rules::ProviderInfo> {
    rules::provider_infos(&state.config)
}

#[tauri::command]
pub fn save_rule_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    input: rules::SaveRuleProviderInput,
) -> AppResult<Vec<rules::ProviderInfo>> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::msg("请输入规则类型名称"));
    }
    if name.chars().count() > 40 {
        return Err(AppError::msg("规则类型名称过长"));
    }
    if name.chars().any(|ch| ch.is_control()) {
        return Err(AppError::msg("规则类型名称包含非法字符"));
    }
    let path = rules::normalize_custom_provider_path(&input.path)?;
    let existing_id = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    match existing_id {
        Some(id) => {
            state.config.update_custom_rule_provider(id, name, &path)?;
        }
        None => {
            state.config.save_custom_rule_provider(name, &path)?;
        }
    }
    schedule_git_auto_sync(&app, state.inner());
    Ok(rules::provider_infos(&state.config))
}

#[tauri::command]
pub fn delete_rule_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<Vec<rules::ProviderInfo>> {
    state.config.delete_custom_rule_provider(id.trim())?;
    schedule_git_auto_sync(&app, state.inner());
    Ok(rules::provider_infos(&state.config))
}

#[tauri::command]
pub fn get_rules_state(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
) -> AppResult<rules::RulesState> {
    rules_state_for(&state, workspace_id.as_deref())
}

#[tauri::command]
pub fn set_rule_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    rule_id: String,
    enabled: bool,
) -> AppResult<rules::RulesState> {
    state.config.set_rule_enabled(rule_id.trim(), enabled)?;
    schedule_git_auto_sync(&app, state.inner());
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
    let provider = workspace
        .rule_providers
        .first()
        .map(String::as_str)
        .unwrap_or("openwork");
    let existing_id = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    match existing_id {
        Some(rule_id) => {
            let registry = rules_registry_for(
                &state,
                &roots,
                &workspace.rule_providers,
                workspace.include_agents,
            );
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
            let specs = rules::provider_infos(&state.config);
            rules::create_rule_file(&roots, &specs, provider, name, &content)?;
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
    let registry = rules_registry_for(
        &state,
        &roots,
        &workspace.rule_providers,
        workspace.include_agents,
    );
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
    app: AppHandle,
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
    schedule_git_auto_sync(&app, state.inner());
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
    let provider = workspace
        .rule_providers
        .first()
        .map(String::as_str)
        .unwrap_or("openwork");
    let specs = rules::provider_infos(&state.config);
    let dir = rules::workspace_rule_dir(&roots, &specs, provider)?;
    open_with_system(&dir, false)
}

#[tauri::command]
pub fn has_agents_rule(folders: Vec<String>) -> bool {
    let roots = build_workspace_roots(&folders);
    rules::has_agents(&roots)
}

fn global_rules_registry(state: &AppState) -> rules::RuleRegistry {
    rules::RuleRegistry::load(
        &[],
        &state.rules_root,
        &["openwork".to_string()],
        false,
        &state.config,
    )
}

#[tauri::command]
pub fn list_global_rules(state: State<'_, AppState>) -> Vec<rules::RuleView> {
    global_rules_registry(&state).views()
}

#[tauri::command]
pub fn set_global_rule_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    rule_id: String,
    enabled: bool,
) -> AppResult<Vec<rules::RuleView>> {
    state.config.set_rule_enabled(rule_id.trim(), enabled)?;
    schedule_git_auto_sync(&app, state.inner());
    Ok(global_rules_registry(&state).views())
}

#[tauri::command]
pub fn save_global_rule(
    app: AppHandle,
    state: State<'_, AppState>,
    input: rules::SaveRuleInput,
) -> AppResult<Vec<rules::RuleView>> {
    let existing_id = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    match existing_id {
        Some(rule_id) => {
            let registry = global_rules_registry(&state);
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
                rules::default_rule_content("openwork", "always")
            } else {
                input.content
            };
            if content.trim().is_empty() {
                return Err(AppError::msg("规则内容不能为空"));
            }
            rules::create_global_rule_file(&state.rules_root, name, &content)?;
        }
    }
    schedule_git_auto_sync(&app, state.inner());
    Ok(global_rules_registry(&state).views())
}

#[tauri::command]
pub fn delete_global_rule(
    app: AppHandle,
    state: State<'_, AppState>,
    rule_id: String,
) -> AppResult<Vec<rules::RuleView>> {
    let registry = global_rules_registry(&state);
    let doc = registry
        .rules
        .iter()
        .find(|rule| rule.id == rule_id.trim())
        .ok_or_else(|| AppError::msg("规则不存在或已被删除"))?;
    std::fs::remove_file(&doc.path)?;
    let _ = state.config.set_rule_enabled(&doc.id, true);
    schedule_git_auto_sync(&app, state.inner());
    Ok(global_rules_registry(&state).views())
}

#[tauri::command]
pub fn open_global_rules_dir(state: State<'_, AppState>) -> AppResult<()> {
    std::fs::create_dir_all(&state.rules_root)?;
    open_with_system(&state.rules_root, false)
}

#[tauri::command]
pub async fn list_mcp_servers(state: State<'_, AppState>) -> AppResult<Vec<McpServerView>> {
    state.mcp_servers.list_views(&state.config).await
}

#[tauri::command]
pub async fn save_mcp_server(
    app: AppHandle,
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
    let view = state
        .mcp_servers
        .apply_config(&state.config, &server, reconnect)
        .await?;
    schedule_git_auto_sync(&app, state.inner());
    Ok(view)
}

#[tauri::command]
pub async fn delete_mcp_server(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    state.config.delete_mcp_server(&id)?;
    state.mcp_servers.remove(&id).await;
    schedule_git_auto_sync(&app, state.inner());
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
pub async fn list_skills(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
) -> AppResult<Vec<SkillInfo>> {
    if let Some(id) = workspace_id.as_deref().map(str::trim).filter(|id| !id.is_empty()) {
        let workspace = state
            .db
            .get_workspace(id)?
            .ok_or_else(|| AppError::msg("工作区不存在"))?;
        let roots = build_workspace_roots(&workspace.folders);
        return Ok(load_skill_registry_for_roots(&state, &roots).await.infos());
    }
    Ok(load_skill_registry(&state).await.infos())
}

#[tauri::command]
pub async fn set_skill_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> AppResult<Vec<SkillInfo>> {
    skills::set_skill_enabled(&state.config, id.trim(), enabled)?;
    let skills = load_skill_registry(&state).await.infos();
    schedule_git_auto_sync(&app, state.inner());
    Ok(skills)
}

#[tauri::command]
pub fn open_skills_dir(state: State<'_, AppState>) -> AppResult<()> {
    std::fs::create_dir_all(&state.skills_root)?;
    open_with_system(&state.skills_root, false)
}

#[tauri::command]
pub fn import_skills(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> AppResult<SkillImportResult> {
    let result = skills::import_skill_folders(&state.skills_root, &paths)?;
    if !result.imported.is_empty() {
        schedule_git_auto_sync(&app, state.inner());
    }
    Ok(result)
}

#[tauri::command]
pub fn list_bots(state: State<'_, AppState>) -> AppResult<Vec<BotView>> {
    crate::bots::list_bot_views(&state)
}

#[tauri::command]
pub fn get_bot_detail(state: State<'_, AppState>, bot_id: String) -> AppResult<BotDetail> {
    crate::bots::build_bot_detail(&state, &bot_id)
}

fn normalize_workspace_id(workspace_id: Option<String>) -> Option<String> {
    workspace_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[tauri::command]
pub fn save_bot(app: AppHandle, state: State<'_, AppState>, input: BotInput) -> AppResult<BotView> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::msg("请填写机器人名称"));
    }
    let workspace_id = normalize_workspace_id(input.workspace_id);
    if let Some(id) = workspace_id.as_deref()
        && state.db.get_workspace(id)?.is_none()
    {
        return Err(AppError::msg("所选工作区不存在"));
    }
    let existing = match input.id.as_deref() {
        Some(id) => Some(
            state
                .db
                .get_bot(id)?
                .ok_or_else(|| AppError::msg("机器人不存在"))?,
        ),
        None => None,
    };
    let existing_routine_ids: std::collections::HashSet<String> = match &existing {
        Some(bot) => state
            .db
            .list_bot_routines(&bot.id)?
            .into_iter()
            .map(|routine| routine.id)
            .collect(),
        None => Default::default(),
    };
    let mut routine_inputs: Vec<BotRoutineInput> = Vec::new();
    let mut next_runs: Vec<String> = Vec::new();
    for routine in input.routines {
        let routine_name = routine.name.trim().to_string();
        let prompt = routine.prompt.trim().to_string();
        if routine_name.is_empty() || prompt.is_empty() {
            return Err(AppError::msg("请填写每条日程的名称和任务说明"));
        }
        if let Some(id) = routine.id.as_deref()
            && !id.is_empty()
            && !existing_routine_ids.contains(id)
        {
            return Err(AppError::msg("日程不存在或不属于当前机器人"));
        }
        let next = crate::bots::compute_next_run(
            &routine.schedule_kind,
            &routine.schedule_value,
            &routine.timezone,
            routine.enabled,
        )?;
        next_runs.push(next);
        routine_inputs.push(BotRoutineInput {
            id: routine.id,
            name: routine_name,
            prompt,
            schedule_kind: routine.schedule_kind,
            schedule_value: routine.schedule_value,
            timezone: routine.timezone,
            expires_at: routine.expires_at,
            enabled: routine.enabled,
        });
    }
    let kept_ids: std::collections::HashSet<&str> = routine_inputs
        .iter()
        .filter_map(|routine| routine.id.as_deref())
        .collect();
    for old_id in &existing_routine_ids {
        if !kept_ids.contains(old_id.as_str()) && state.is_routine_running(old_id) {
            return Err(AppError::msg("有日程正在运行，请等待完成后再保存"));
        }
    }
    let providers = state.config.list_model_providers()?;
    let mut models: Vec<ModelRef> = Vec::new();
    for item in input.models {
        let provider_id = item.provider_id.trim().to_string();
        let model_id = item.model_id.trim().to_string();
        if provider_id.is_empty() || model_id.is_empty() {
            continue;
        }
        let provider = providers
            .iter()
            .find(|provider| provider.id == provider_id)
            .ok_or_else(|| AppError::msg("绑定的模型服务商不存在或已被删除"))?;
        if !provider.model_ids.iter().any(|id| id == &model_id) {
            return Err(AppError::msg("绑定的模型不在该服务商的配置中"));
        }
        if provider
            .model_configs
            .get(&model_id)
            .is_some_and(|config| config.kind_or_chat() != MODEL_KIND_CHAT)
        {
            return Err(AppError::msg("机器人只能绑定对话模型"));
        }
        if !models
            .iter()
            .any(|model| model.provider_id == provider_id && model.model_id == model_id)
        {
            models.push(ModelRef {
                provider_id,
                model_id,
            });
        }
    }
    let default_model = match input.default_model {
        Some(model)
            if !model.provider_id.trim().is_empty() && !model.model_id.trim().is_empty() =>
        {
            Some(ModelRef {
                provider_id: model.provider_id.trim().to_string(),
                model_id: model.model_id.trim().to_string(),
            })
        }
        _ => None,
    };
    let default_model = default_model.ok_or_else(|| AppError::msg("请选择默认模型"))?;
    if models.is_empty() {
        return Err(AppError::msg("请为机器人至少绑定一个模型"));
    }
    if !models.iter().any(|model| {
        model.provider_id == default_model.provider_id && model.model_id == default_model.model_id
    }) {
        return Err(AppError::msg("默认模型必须在已绑定的模型中"));
    }
    let media_providers = state.config.list_media_providers()?;
    let normalize_media_model = |model: Option<ModelRef>, kind: &str, label: &str| -> AppResult<Option<ModelRef>> {
        let Some(model) = model else { return Ok(None) };
        let provider_id = model.provider_id.trim().to_string();
        let model_id = model.model_id.trim().to_string();
        if provider_id.is_empty() || model_id.is_empty() {
            return Ok(None);
        }
        let provider = media_providers
            .iter()
            .find(|provider| provider.id == provider_id && provider.kind.trim() == kind)
            .ok_or_else(|| AppError::msg(format!("绑定的{label}模型服务不存在或类型不匹配")))?;
        if !provider.model_ids.iter().any(|id| id == &model_id) {
            return Err(AppError::msg(format!("绑定的{label}模型不在该服务中")));
        }
        Ok(Some(ModelRef { provider_id, model_id }))
    };
    let image_model = normalize_media_model(input.image_model, MODEL_KIND_IMAGE, "生图")?;
    let video_model = normalize_media_model(input.video_model, MODEL_KIND_VIDEO, "生视频")?;
    let cleaned = BotInput {
        id: input.id,
        name,
        title: input.title.trim().to_string(),
        icon: input.icon,
        color: input.color,
        persona: input.persona.trim().to_string(),
        workspace_id,
        abilities: input.abilities,
        models,
        default_model: Some(default_model),
        image_model,
        video_model,
        enabled: input.enabled,
        routines: routine_inputs,
    };
    let saved = state.db.save_bot(&cleaned, &next_runs)?;
    crate::bots::emit_updated(&app);
    schedule_git_auto_sync(&app, state.inner());
    crate::bots::bot_view(&state, saved)
}

#[tauri::command]
pub fn set_bot_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    bot_id: String,
    enabled: bool,
) -> AppResult<BotView> {
    let bot = state
        .db
        .get_bot(&bot_id)?
        .ok_or_else(|| AppError::msg("机器人不存在"))?;
    if enabled && !bot.enabled {
        let now = chrono::Utc::now();
        let mut updates: Vec<(String, bool, Option<String>)> = Vec::new();
        for routine in state.db.list_bot_routines(&bot_id)? {
            if !routine.enabled {
                continue;
            }
            let next = crate::bots::next_run_after(
                &routine.schedule_kind,
                &routine.schedule_value,
                &routine.timezone,
                now,
            )?;
            if routine.schedule_kind == "once" && next <= now {
                updates.push((routine.id, false, None));
            } else {
                updates.push((routine.id, true, Some(crate::bots::to_iso(next))));
            }
        }
        state.db.apply_bot_routine_updates(&updates)?;
    }
    let updated = state.db.set_bot_enabled(&bot_id, enabled)?;
    crate::bots::emit_updated(&app);
    schedule_git_auto_sync(&app, state.inner());
    crate::bots::bot_view(&state, updated)
}

#[tauri::command]
pub fn set_bot_routine_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    routine_id: String,
    enabled: bool,
) -> AppResult<BotRoutine> {
    let current = state
        .db
        .get_bot_routine(&routine_id)?
        .ok_or_else(|| AppError::msg("日程不存在"))?;
    let next = if enabled {
        let now = chrono::Utc::now();
        let next_time = crate::bots::next_run_after(
            &current.schedule_kind,
            &current.schedule_value,
            &current.timezone,
            now,
        )?;
        if current.schedule_kind == "once" && next_time <= now {
            return Err(AppError::msg("一次性日程的时间已过，请编辑后重新设置"));
        }
        Some(crate::bots::to_iso(next_time))
    } else {
        None
    };
    let updated = state
        .db
        .set_bot_routine_enabled(&routine_id, enabled, next.as_deref())?;
    crate::bots::emit_updated(&app);
    schedule_git_auto_sync(&app, state.inner());
    Ok(updated)
}

#[tauri::command]
pub fn run_bot_now(
    app: AppHandle,
    state: State<'_, AppState>,
    bot_id: String,
    routine_id: Option<String>,
) -> AppResult<()> {
    let bot = state
        .db
        .get_bot(&bot_id)?
        .ok_or_else(|| AppError::msg("机器人不存在"))?;
    let routines = state.db.list_bot_routines(&bot_id)?;
    let routine = match routine_id.filter(|id| !id.trim().is_empty()) {
        Some(id) => routines
            .into_iter()
            .find(|routine| routine.id == id)
            .ok_or_else(|| AppError::msg("日程不存在"))?,
        None => {
            let found = routines
                .iter()
                .find(|routine| routine.enabled)
                .or_else(|| routines.first())
                .cloned();
            found.ok_or_else(|| AppError::msg("请先为机器人添加日程"))?
        }
    };
    agent::bot_provider_config(&state.config, &state.db, &bot)?;
    if !state.try_begin_routine_run(&routine.id) {
        return Err(AppError::msg("该日程正在运行"));
    }
    let _ = state.db.set_bot_routine_status(&routine.id, "运行中");
    crate::bots::emit_updated(&app);
    let run_app = app.clone();
    let run_state = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        crate::bots::run_claimed(&run_app, &run_state, bot, routine).await;
    });
    Ok(())
}

#[tauri::command]
pub fn delete_bot(app: AppHandle, state: State<'_, AppState>, bot_id: String) -> AppResult<()> {
    state
        .db
        .get_bot(&bot_id)?
        .ok_or_else(|| AppError::msg("机器人不存在"))?;
    let routine_running = state
        .db
        .list_bot_routines(&bot_id)?
        .iter()
        .any(|routine| state.is_routine_running(&routine.id));
    if routine_running || state.db.has_running_bot_task(&bot_id)? {
        return Err(AppError::msg("机器人有任务正在运行，请等待完成后再删除"));
    }
    let sessions = state.db.list_bot_sessions(&bot_id, 10_000)?;
    for session in &sessions {
        if session.worktree_path.is_some() {
            cleanup_session_worktree(state.inner(), session)?;
        }
    }
    for session in &sessions {
        let task_ids = state.db.task_ids_for_session(&session.id)?;
        state.db.delete_session(&session.id)?;
        snapshots::remove_task_snapshots(&state.snapshots_root, &task_ids);
    }
    state.db.delete_bot(&bot_id)?;
    let memory_path = rules::bot_memory_path(&state.memory_root, &bot_id);
    if memory_path.exists() {
        let _ = std::fs::remove_file(&memory_path);
    }
    crate::bots::emit_updated(&app);
    schedule_git_auto_sync(&app, state.inner());
    Ok(())
}

#[tauri::command]
pub fn open_bot_chat(state: State<'_, AppState>, bot_id: String) -> AppResult<Session> {
    let bot = state
        .db
        .get_bot(&bot_id)?
        .ok_or_else(|| AppError::msg("机器人不存在"))?;
    if let Some(session) = state.db.latest_bot_chat_session(&bot_id)? {
        return Ok(session);
    }
    let title = format!("{} · 对话", crate::models::truncate_chars(bot.name.trim(), 30));
    state
        .db
        .create_bot_session(&title, bot.workspace_id.as_deref(), &bot_id, None)
}

#[tauri::command]
pub fn set_session_model(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    provider_id: String,
    model_id: String,
) -> AppResult<Session> {
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let bot_id = session
        .bot_id
        .as_deref()
        .ok_or_else(|| AppError::msg("仅机器人会话支持切换模型"))?;
    let bot = state
        .db
        .get_bot(bot_id)?
        .ok_or_else(|| AppError::msg("机器人不存在"))?;
    let provider_id = provider_id.trim();
    let model_id = model_id.trim();
    if !bot
        .models
        .iter()
        .any(|model| model.provider_id == provider_id && model.model_id == model_id)
    {
        return Err(AppError::msg("该模型未绑定到此机器人"));
    }
    agent::model_provider_config(&state.config, provider_id, model_id)?;
    let is_default = bot.default_model.as_ref().is_some_and(|model| {
        model.provider_id == provider_id && model.model_id == model_id
    });
    let updated = if is_default {
        state.db.set_session_model(&session_id, None, None)?
    } else {
        state
            .db
            .set_session_model(&session_id, Some(provider_id), Some(model_id))?
    };
    emit_event(
        &app,
        AgentEvent::SessionUpdated {
            session: updated.clone(),
        },
    );
    Ok(updated)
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
    worktree: Option<bool>,
) -> AppResult<Session> {
    let title = title
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "新对话".to_string());
    let workspace_id = workspace_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let workspace = match &workspace_id {
        Some(id) => Some(
            state
                .db
                .get_workspace(id)?
                .ok_or_else(|| AppError::msg("工作区不存在"))?,
        ),
        None => None,
    };
    if worktree.unwrap_or(false) && workspace.is_none() {
        return Err(AppError::msg("请先选择工作区再使用独立工作树"));
    }
    let session = state
        .db
        .create_session(&truncate_chars(&title, 60), workspace_id.as_deref())?;
    if worktree.unwrap_or(false)
        && let Some(workspace) = workspace.as_ref()
    {
        return match create_session_worktree(None, state.inner(), &session, workspace) {
            Ok(updated) => Ok(updated),
            Err(error) => {
                let _ = state.db.delete_session(&session.id);
                Err(error)
            }
        };
    }
    Ok(session)
}

#[tauri::command]
pub fn enable_session_worktree(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<Session> {
    if state.db.running_task_id(&session_id)?.is_some() {
        return Err(AppError::msg("当前会话还有任务正在运行，请等待完成后再切换工作树"));
    }
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    if session.worktree_path.is_some() {
        return Ok(session);
    }
    let workspace_id = session
        .workspace_id
        .as_deref()
        .ok_or_else(|| AppError::msg("会话没有关联工作区"))?;
    let workspace = state
        .db
        .get_workspace(workspace_id)?
        .ok_or_else(|| AppError::msg("会话关联的工作区不存在"))?;
    if !state.db.list_tasks(&session_id)?.is_empty() {
        return Err(AppError::msg("会话已开始运行，请新建会话后再使用工作树"));
    }
    create_session_worktree(Some(&app), state.inner(), &session, &workspace)
}

#[tauri::command]
pub fn remove_session_worktree(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<WorktreeRemoval> {
    if state.db.running_task_id(&session_id)?.is_some() {
        return Err(AppError::msg("当前会话还有任务正在运行，请等待完成后再移除工作树"));
    }
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    if session.worktree_path.is_none() {
        return Ok(WorktreeRemoval {
            session,
            kept_branch: None,
        });
    }
    let kept_branch = cleanup_session_worktree(state.inner(), &session)?;
    let task_ids = state.db.task_ids_for_session(&session_id)?;
    let updated = state.db.clear_session_worktree(&session_id)?;
    state.db.delete_session_file_changes(&session_id)?;
    snapshots::remove_task_snapshots(&state.snapshots_root, &task_ids);
    emit_event(
        &app,
        AgentEvent::SessionUpdated {
            session: updated.clone(),
        },
    );
    if let Some(latest_id) = state.db.latest_task_id(&session_id)? {
        emit_event(
            &app,
            AgentEvent::FileChangesUpdated {
                session_id: session_id.clone(),
                task_id: latest_id,
                files: Vec::new(),
            },
        );
    }
    Ok(WorktreeRemoval {
        session: updated,
        kept_branch,
    })
}

#[tauri::command]
pub fn open_session_worktree(
    state: State<'_, AppState>,
    session_id: String,
    target: String,
) -> AppResult<()> {
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let path = session
        .worktree_path
        .as_deref()
        .ok_or_else(|| AppError::msg("会话未启用独立工作树"))?;
    let dir = PathBuf::from(path);
    if !dir.is_dir() {
        return Err(AppError::msg("工作树目录不存在"));
    }
    match target.trim() {
        "finder" => open_with_system(&dir, false),
        "terminal" => open_in_terminal(&dir),
        other => Err(AppError::msg(format!("不支持的打开方式：{other}"))),
    }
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
    let sessions = state.db.list_sessions()?;
    let worktree_sessions: Vec<&Session> = sessions
        .iter()
        .filter(|session| session.worktree_path.is_some())
        .collect();
    for session in &worktree_sessions {
        if let Some(path) = session.worktree_path.as_deref()
            && Path::new(path).exists()
            && worktree::is_dirty(path).map_err(AppError::msg)?
        {
            return Err(AppError::msg(
                "有会话的工作树还有未提交的修改，请先提交或清理后再清理历史",
            ));
        }
    }
    for session in &worktree_sessions {
        cleanup_session_worktree(state.inner(), session)?;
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
    if let Some(session) = state.db.get_session(&session_id)?
        && session.worktree_path.is_some()
    {
        cleanup_session_worktree(state.inner(), &session)?;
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

fn find_file_change_record(
    state: &AppState,
    task_id: &str,
    path: &str,
) -> AppResult<FileChangeRecord> {
    state
        .db
        .file_change_records(task_id)?
        .into_iter()
        .find(|record| record.path == path)
        .ok_or_else(|| AppError::msg("文件没有变更记录"))
}

fn emit_latest_file_changes(app: &AppHandle, state: &AppState, session_id: &str) -> AppResult<()> {
    if let Some(latest_id) = state.db.latest_task_id(session_id)? {
        emit_event(
            app,
            AgentEvent::FileChangesUpdated {
                session_id: session_id.to_string(),
                task_id: latest_id,
                files: state.db.latest_file_changes(session_id)?,
            },
        );
    }
    Ok(())
}

#[tauri::command]
pub fn get_file_change_diff(
    state: State<'_, AppState>,
    task_id: String,
    path: String,
) -> AppResult<FileChangeDiff> {
    let task = state
        .db
        .get_task(&task_id)?
        .ok_or_else(|| AppError::msg("任务不存在"))?;
    let session = state
        .db
        .get_session(&task.session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let record = find_file_change_record(&state, &task_id, &path)?;
    if !record.reversible() {
        return Ok(FileChangeDiff {
            path: record.path,
            added: record.added,
            removed: record.removed,
            deleted: record.deleted,
            reversible: false,
            hunks: Vec::new(),
        });
    }
    let roots = agent::session_workspace_roots(&state.db, &session)?;
    let hunks = snapshots::diff_for(&record, &roots).map_err(AppError::msg)?;
    Ok(FileChangeDiff {
        path: record.path,
        added: record.added,
        removed: record.removed,
        deleted: record.deleted,
        reversible: true,
        hunks,
    })
}

#[tauri::command]
pub fn revert_file_change_hunk(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    path: String,
    hunk_id: String,
) -> AppResult<Vec<FileChange>> {
    let task = state
        .db
        .get_task(&task_id)?
        .ok_or_else(|| AppError::msg("任务不存在"))?;
    let session = state
        .db
        .get_session(&task.session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let record = find_file_change_record(&state, &task_id, &path)?;
    let roots = agent::session_workspace_roots(&state.db, &session)?;
    match snapshots::revert_hunk_on_disk(&record, &roots, &hunk_id).map_err(AppError::msg)? {
        None => {
            state.db.delete_file_change(&task_id, &path)?;
        }
        Some((added, removed)) => {
            state.db.upsert_file_change(
                &task_id,
                &session.id,
                &record.path,
                added,
                removed,
                false,
                record.baseline_exists,
                record.snapshot_path.as_deref(),
            )?;
        }
    }
    emit_latest_file_changes(&app, &state, &session.id)?;
    state.db.touch_session(&session.id)?;
    Ok(state
        .db
        .file_change_records(&task_id)?
        .iter()
        .map(FileChangeRecord::to_change)
        .collect())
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
    let bot = match session.bot_id.as_deref() {
        Some(bot_id) => state.db.get_bot(bot_id)?,
        None => None,
    };
    let mut provider =
        agent::session_provider_config(&state.config, &state.db, &session, bot.as_ref())?;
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

fn spawn_title_generation(
    app: &AppHandle,
    state: &AppState,
    session_id: &str,
    title_source: &str,
    placeholder_title: &str,
) {
    let app = app.clone();
    let state = state.clone();
    let session_id = session_id.to_string();
    let title_source = title_source.to_string();
    let placeholder_title = placeholder_title.to_string();
    tauri::async_runtime::spawn(async move {
        let Ok(Some(session)) = state.db.get_session(&session_id) else {
            return;
        };
        let bot = match session.bot_id.as_deref() {
            Some(bot_id) => state.db.get_bot(bot_id).ok().flatten(),
            None => None,
        };
        let mut provider = match agent::title_provider_config(
            &state.config,
            &state.db,
            &session,
            bot.as_ref(),
        ) {
            Ok(provider) => provider,
            Err(error) => {
                eprintln!("[openwork] title model unavailable for session {session_id}: {error}");
                return;
            }
        };
        provider.session_id = session_id.clone();
        let client = match reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .build()
        {
            Ok(client) => client,
            Err(error) => {
                eprintln!("[openwork] title client error for session {session_id}: {error}");
                return;
            }
        };
        let title = match agent::generate_session_title(&client, &provider, &title_source).await {
            Ok(title) => title,
            Err(error) => {
                eprintln!("[openwork] title generation failed for session {session_id}: {error}");
                return;
            }
        };
        let Ok(Some(current)) = state.db.get_session(&session_id) else {
            return;
        };
        if current.title != placeholder_title {
            return;
        }
        if let Ok(updated) = state.db.rename_session(&session_id, &title) {
            emit_event(
                &app,
                AgentEvent::SessionUpdated {
                    session: updated,
                },
            );
        }
    });
}

/// Persists the user message and creates a task for the session, emitting UI events.
/// Callers are responsible for spawning `agent::run_task`.
pub(crate) fn prepare_session_run(
    app: &AppHandle,
    state: &AppState,
    session_id: &str,
    content: &str,
    attachments: &[MessageAttachment],
) -> AppResult<SendMessageResult> {
    let content = content.trim();
    if state.db.running_task_id(session_id)?.is_some() {
        return Err(AppError::msg(
            "当前会话还有任务正在运行，请等待完成或处理审批",
        ));
    }
    let existing = state
        .db
        .get_session(session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let bot = match existing.bot_id.as_deref() {
        Some(bot_id) => state.db.get_bot(bot_id)?,
        None => None,
    };
    agent::session_provider_config(&state.config, &state.db, &existing, bot.as_ref())?;
    let attachments = rebase_attachments_for_worktree(&existing, attachments);
    crate::attachments::validate_for_message(&attachments)?;
    agent::session_workspace_roots(&state.db, &existing)?;
    let user_message = state.db.insert_message(NewMessage {
        session_id,
        task_id: None,
        role: "user",
        content,
        reasoning: None,
        tool_calls: None,
        tool_call_id: None,
        name: None,
        attachments: if attachments.is_empty() {
            None
        } else {
            Some(attachments.as_slice())
        },
    })?;
    let title_source = if content.is_empty() {
        attachment_display_name(attachments.first())
            .unwrap_or_else(|| "附件".to_string())
    } else {
        content.to_string()
    };
    let task = state.db.create_task_for_message(
        session_id,
        &title_from_content(&title_source, 48),
        user_message.seq,
    )?;
    let untitled = existing.title.trim().is_empty() || existing.title == "新对话";
    let session = if untitled {
        let title = title_from_content(&title_source, 40);
        state.db.rename_session(session_id, &title)?
    } else {
        state.db.touch_session(session_id)?;
        state
            .db
            .get_session(session_id)?
            .ok_or_else(|| AppError::msg("会话不存在"))?
    };

    emit_event(
        app,
        AgentEvent::MessageCreated {
            message: user_message.clone(),
        },
    );
    emit_event(
        app,
        AgentEvent::SessionUpdated {
            session: session.clone(),
        },
    );
    emit_event(app, AgentEvent::TaskUpdated { task: task.clone() });
    if untitled {
        spawn_title_generation(app, state, session_id, &title_source, &session.title);
    }

    Ok(SendMessageResult {
        session,
        message: user_message,
        task,
    })
}

fn attachment_display_name(attachment: Option<&MessageAttachment>) -> Option<String> {
    let path = Path::new(attachment?.path.trim());
    path.file_name()
        .and_then(|value| value.to_str())
        .map(str::to_string)
        .filter(|value| !value.trim().is_empty())
}

#[tauri::command]
pub fn import_chat_attachments(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    session_id: Option<String>,
    paths: Vec<String>,
) -> AppResult<Vec<MessageAttachment>> {
    crate::attachments::import_paths(
        &state.db,
        &state.attachments_root,
        workspace_id.as_deref(),
        session_id.as_deref(),
        &paths,
    )
}

#[tauri::command]
pub fn save_chat_attachment(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    session_id: Option<String>,
    filename: String,
    data_base64: String,
    mime: Option<String>,
) -> AppResult<MessageAttachment> {
    crate::attachments::save_base64(
        &state.db,
        &state.attachments_root,
        workspace_id.as_deref(),
        session_id.as_deref(),
        &filename,
        &data_base64,
        mime.as_deref(),
    )
}

#[tauri::command]
pub fn preview_attachment(path: String) -> AppResult<Option<String>> {
    crate::attachments::preview_data_url(&path)
}

fn resolve_attachment_path(state: &AppState, raw: &str) -> Option<PathBuf> {
    let canonical = PathBuf::from(raw.trim()).canonicalize().ok()?;
    if !canonical.is_file() {
        return None;
    }
    if let Ok(root) = state.attachments_root.canonicalize()
        && canonical.starts_with(&root)
    {
        return Some(canonical);
    }
    let components: Vec<&std::ffi::OsStr> = canonical
        .components()
        .map(std::path::Component::as_os_str)
        .collect();
    let len = components.len();
    if len >= 3
        && components[len - 3] == std::ffi::OsStr::new(".openwork")
        && components[len - 2] == std::ffi::OsStr::new("attachments")
    {
        return Some(canonical);
    }
    None
}

#[tauri::command]
pub fn open_attachment(state: State<'_, AppState>, path: String) -> AppResult<()> {
    let target = resolve_attachment_path(&state, &path)
        .ok_or_else(|| AppError::msg("附件不存在或已被移动"))?;
    open_with_system(&target, false)
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    content: String,
    attachments: Option<Vec<MessageAttachment>>,
) -> AppResult<SendMessageResult> {
    let content = content.trim().to_string();
    let attachments = attachments.unwrap_or_default();
    if content.is_empty() && attachments.is_empty() {
        return Err(AppError::msg("消息内容不能为空"));
    }
    if content.chars().count() > 30_000 {
        return Err(AppError::msg("消息过长（上限 30000 字符）"));
    }
    let result = prepare_session_run(&app, state.inner(), &session_id, &content, &attachments)?;
    let run_state = state.inner().clone();
    let run_sink = agent::tauri_sink(app.clone());
    let run_session = session_id.clone();
    let run_task_id = result.task.id.clone();
    tauri::async_runtime::spawn(agent::run_task(
        run_sink,
        run_state,
        run_session,
        run_task_id,
    ));
    Ok(result)
}

fn spawn_agent_task(app: &AppHandle, state: &AppState, session_id: &str, task_id: &str) {
    let run_state = state.clone();
    let run_sink = agent::tauri_sink(app.clone());
    let run_session = session_id.to_string();
    let run_task_id = task_id.to_string();
    tauri::async_runtime::spawn(agent::run_task(
        run_sink,
        run_state,
        run_session,
        run_task_id,
    ));
}

fn touch_and_emit_session(app: &AppHandle, state: &AppState, session_id: &str) -> AppResult<Session> {
    state.db.touch_session(session_id)?;
    let session = state
        .db
        .get_session(session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    emit_event(
        app,
        AgentEvent::SessionUpdated {
            session: session.clone(),
        },
    );
    Ok(session)
}

fn message_title_source(message: &Message) -> String {
    let trimmed = message.content.trim();
    if !trimmed.is_empty() {
        return trimmed.to_string();
    }
    message
        .attachments
        .as_deref()
        .and_then(|items| items.first())
        .and_then(|attachment| attachment_display_name(Some(attachment)))
        .unwrap_or_else(|| "附件".to_string())
}

fn cleanup_removed_turn_tasks(
    state: &AppState,
    session_id: &str,
    cutoff_seq: i64,
    cutoff_created_at: &str,
    removed_messages: &[Message],
    keep_messages: &[Message],
) -> AppResult<()> {
    let mut remove: Vec<String> = Vec::new();
    let add = |id: String, remove: &mut Vec<String>| {
        if !remove.contains(&id) {
            remove.push(id);
        }
    };
    for id in state.db.task_ids_for_user_seq_at_or_after(session_id, cutoff_seq)? {
        add(id, &mut remove);
    }
    for message in removed_messages {
        if let Some(id) = &message.task_id {
            add(id.clone(), &mut remove);
        }
    }
    let keep_ids: std::collections::HashSet<String> = keep_messages
        .iter()
        .filter_map(|message| message.task_id.clone())
        .collect();
    for task in state.db.list_tasks(session_id)? {
        if remove.contains(&task.id) || keep_ids.contains(&task.id) {
            continue;
        }
        // Legacy tasks without user_seq: anything created at or after the cutoff turn belongs to the removed tail.
        if task.created_at.as_str() >= cutoff_created_at {
            add(task.id, &mut remove);
        }
    }
    if !remove.is_empty() {
        state.db.delete_tasks(session_id, &remove)?;
        snapshots::remove_task_snapshots(&state.snapshots_root, &remove);
    }
    Ok(())
}

#[tauri::command]
pub async fn regenerate_message(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<Task> {
    if state.db.running_task_id(&session_id)?.is_some() {
        return Err(AppError::msg("当前会话还有任务正在运行，请等待完成或停止后再试"));
    }
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let bot = match session.bot_id.as_deref() {
        Some(bot_id) => state.db.get_bot(bot_id)?,
        None => None,
    };
    agent::session_provider_config(&state.config, &state.db, &session, bot.as_ref())?;
    agent::session_workspace_roots(&state.db, &session)?;
    let messages = state.db.list_messages(&session_id)?;
    let user_message = messages
        .iter()
        .rev()
        .find(|message| message.role == "user")
        .cloned()
        .ok_or_else(|| AppError::msg("没有可重新生成的消息"))?;
    let removed: Vec<Message> = messages
        .iter()
        .filter(|message| message.seq > user_message.seq)
        .cloned()
        .collect();
    state.db.delete_messages_after(&session_id, user_message.seq)?;
    let keep = state.db.list_messages(&session_id)?;
    cleanup_removed_turn_tasks(
        state.inner(),
        &session_id,
        user_message.seq,
        &user_message.created_at,
        &removed,
        &keep,
    )?;
    if session.context_cutoff_seq >= user_message.seq {
        state.db.reset_session_context(&session_id)?;
    }
    let title_source = message_title_source(&user_message);
    let task = state.db.create_task_for_message(
        &session_id,
        &title_from_content(&title_source, 48),
        user_message.seq,
    )?;
    touch_and_emit_session(&app, state.inner(), &session_id)?;
    emit_event(&app, AgentEvent::TaskUpdated { task: task.clone() });
    spawn_agent_task(&app, state.inner(), &session_id, &task.id);
    Ok(task)
}

#[tauri::command]
pub async fn edit_message(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    message_id: String,
    content: String,
    attachments: Option<Vec<MessageAttachment>>,
) -> AppResult<Task> {
    let content = content.trim().to_string();
    let message = state
        .db
        .get_message(&message_id)?
        .filter(|message| message.session_id == session_id)
        .ok_or_else(|| AppError::msg("消息不存在或已被删除"))?;
    if message.role != "user" {
        return Err(AppError::msg("只能编辑用户消息"));
    }
    let attachments =
        attachments.unwrap_or_else(|| message.attachments.clone().unwrap_or_default());
    if content.is_empty() && attachments.is_empty() {
        return Err(AppError::msg("消息内容不能为空"));
    }
    if content.chars().count() > 30_000 {
        return Err(AppError::msg("消息过长（上限 30000 字符）"));
    }
    crate::attachments::validate_for_message(&attachments)?;
    if state.db.running_task_id(&session_id)?.is_some() {
        return Err(AppError::msg("当前会话还有任务正在运行，请等待完成或停止后再编辑"));
    }
    let session = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let bot = match session.bot_id.as_deref() {
        Some(bot_id) => state.db.get_bot(bot_id)?,
        None => None,
    };
    agent::session_provider_config(&state.config, &state.db, &session, bot.as_ref())?;
    agent::session_workspace_roots(&state.db, &session)?;
    let messages = state.db.list_messages(&session_id)?;
    let removed: Vec<Message> = messages
        .iter()
        .filter(|item| item.seq > message.seq)
        .cloned()
        .collect();
    state.db.delete_messages_after(&session_id, message.seq)?;
    state
        .db
        .update_user_message(&message.id, &content, &attachments)?;
    let keep = state.db.list_messages(&session_id)?;
    cleanup_removed_turn_tasks(
        state.inner(),
        &session_id,
        message.seq,
        &message.created_at,
        &removed,
        &keep,
    )?;
    if session.context_cutoff_seq >= message.seq {
        state.db.reset_session_context(&session_id)?;
    }
    let title_source = if content.is_empty() {
        attachment_display_name(attachments.first()).unwrap_or_else(|| "附件".to_string())
    } else {
        content.clone()
    };
    let task = state.db.create_task_for_message(
        &session_id,
        &title_from_content(&title_source, 48),
        message.seq,
    )?;
    touch_and_emit_session(&app, state.inner(), &session_id)?;
    emit_event(&app, AgentEvent::TaskUpdated { task: task.clone() });
    spawn_agent_task(&app, state.inner(), &session_id, &task.id);
    Ok(task)
}

#[tauri::command]
pub fn branch_session(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    message_id: String,
) -> AppResult<Session> {
    let source = state
        .db
        .get_session(&session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let message = state
        .db
        .get_message(&message_id)?
        .filter(|message| message.session_id == session_id)
        .ok_or_else(|| AppError::msg("消息不存在或已被删除"))?;
    if state.db.running_task_id(&session_id)?.is_some() {
        return Err(AppError::msg("当前会话还有任务正在运行，请先停止或等待完成后再分支"));
    }
    let base_title = if source.title.trim().is_empty() {
        "新对话".to_string()
    } else {
        source.title.trim().to_string()
    };
    let title = format!("{} · 分支", truncate_chars(&base_title, 48));
    let created = state
        .db
        .create_session(&title, source.workspace_id.as_deref())?;
    if let Err(error) = state
        .db
        .branch_session_copy(&session_id, &created.id, message.seq)
    {
        let _ = state.db.delete_session(&created.id);
        return Err(error);
    }
    emit_event(
        &app,
        AgentEvent::SessionUpdated {
            session: created.clone(),
        },
    );
    Ok(created)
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
    let session = state
        .db
        .get_session(&task.session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let bot = match session.bot_id.as_deref() {
        Some(bot_id) => state.db.get_bot(bot_id)?,
        None => None,
    };
    agent::session_provider_config(&state.config, &state.db, &session, bot.as_ref())?;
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

fn normalize_media_protocol(kind: &str, raw: &str) -> AppResult<String> {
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
    let trimmed = raw.trim();
    if allowed.contains(&trimmed) {
        return Ok(trimmed.to_string());
    }
    Err(AppError::msg(format!("不支持的生成协议：{trimmed}")))
}

fn normalize_media_kind(raw: &str) -> AppResult<&'static str> {
    match raw.trim() {
        MODEL_KIND_IMAGE => Ok(MODEL_KIND_IMAGE),
        MODEL_KIND_VIDEO => Ok(MODEL_KIND_VIDEO),
        _ => Err(AppError::msg("不支持的生成模型类型")),
    }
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
                kind: MODEL_KIND_CHAT.to_string(),
                protocol: String::new(),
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
        } else if is_google_generative(&base_url) {
            request.header("x-goog-api-key", &api_key)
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
pub fn get_model_catalog() -> Vec<crate::catalog::CatalogProvider> {
    crate::catalog::providers().to_vec()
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
pub async fn get_provider_balances(
    state: State<'_, AppState>,
) -> AppResult<Vec<crate::balance::ProviderBalance>> {
    let providers = state.config.list_model_providers()?;
    Ok(crate::balance::fetch_all(providers).await)
}

#[tauri::command]
pub fn save_model_provider(
    app: AppHandle,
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
            if let Some(chat_model_id) = model_ids.iter().find(|model_id| {
                model_configs
                    .get(*model_id)
                    .map(|config| config.kind_or_chat() == MODEL_KIND_CHAT)
                    .unwrap_or(true)
            }) {
                state.config.set_active_model(&provider.id, chat_model_id)?;
            }
        }
    }
    state.config.reconcile_active_model()?;
    schedule_git_auto_sync(&app, state.inner());
    public_settings(&state.db, &state.config)
}

#[tauri::command]
pub fn delete_model_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: String,
) -> AppResult<PublicSettings> {
    state.config.delete_model_provider(&provider_id)?;
    state.config.reconcile_active_model()?;
    schedule_git_auto_sync(&app, state.inner());
    public_settings(&state.db, &state.config)
}

#[tauri::command]
pub fn set_active_model(
    app: AppHandle,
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
    if provider
        .model_configs
        .get(&model_id)
        .map(|config| config.kind_or_chat() != MODEL_KIND_CHAT)
        .unwrap_or(false)
    {
        return Err(AppError::msg("生图/生视频模型不能作为对话模型"));
    }
    state.config.set_active_model(&provider_id, &model_id)?;
    schedule_git_auto_sync(&app, state.inner());
    public_settings(&state.db, &state.config)
}

#[tauri::command]
pub fn set_title_model(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: Option<String>,
    model_id: Option<String>,
) -> AppResult<PublicSettings> {
    let provider_id = provider_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let model_id = model_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    match (provider_id.as_deref(), model_id.as_deref()) {
        (Some(provider_id), Some(model_id)) => {
            state
                .config
                .set_title_model(Some(provider_id), Some(model_id))?
        }
        (None, None) => state.config.set_title_model(None, None)?,
        _ => return Err(AppError::msg("标题模型配置不完整")),
    }
    state.config.reconcile_active_model()?;
    schedule_git_auto_sync(&app, state.inner());
    public_settings(&state.db, &state.config)
}

#[tauri::command]
pub fn set_active_media_model(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    provider_id: String,
    model_id: String,
) -> AppResult<PublicSettings> {
    state
        .config
        .set_active_media_model(&kind, &provider_id, &model_id)?;
    schedule_git_auto_sync(&app, state.inner());
    public_settings(&state.db, &state.config)
}

#[tauri::command]
pub fn list_media_providers(state: State<'_, AppState>) -> AppResult<Vec<PublicMediaProvider>> {
    Ok(state
        .config
        .list_media_providers()?
        .into_iter()
        .map(MediaProvider::into_public)
        .collect())
}

#[tauri::command]
pub fn save_media_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    input: MediaProviderInput,
) -> AppResult<PublicSettings> {
    let kind = normalize_media_kind(&input.kind)?;
    let protocol = normalize_media_protocol(kind, &input.protocol)?;
    let base_url = normalize_base_url(&input.base_url)?;
    let model_ids = normalize_model_ids(&input.model_ids);
    if model_ids.is_empty() {
        return Err(AppError::msg("请至少添加一个 Model ID"));
    }
    let model_names = normalize_model_names(&model_ids, &input.model_names);
    let name = {
        let trimmed = input.name.trim();
        if trimmed.is_empty() {
            "自定义模型".to_string()
        } else {
            truncate_chars(trimmed, 40)
        }
    };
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
            if state.config.get_media_provider(id)?.is_none() {
                return Err(AppError::msg("生成模型配置不存在或已被删除"));
            }
            let key_update = if input.clear_api_key {
                Some("")
            } else {
                api_key_input
            };
            state.config.update_media_provider(
                id,
                &name,
                kind,
                &protocol,
                &base_url,
                key_update,
                &model_ids,
                &model_names,
            )?;
        }
        None => {
            state.config.insert_media_provider(
                &name,
                kind,
                &protocol,
                &base_url,
                api_key_input.unwrap_or(""),
                &model_ids,
                &model_names,
            )?;
        }
    }
    schedule_git_auto_sync(&app, state.inner());
    public_settings(&state.db, &state.config)
}

#[tauri::command]
pub fn delete_media_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: String,
) -> AppResult<PublicSettings> {
    state.config.delete_media_provider(&provider_id)?;
    schedule_git_auto_sync(&app, state.inner());
    public_settings(&state.db, &state.config)
}

#[tauri::command]
pub async fn verify_media_provider(
    state: State<'_, AppState>,
    input: VerifyMediaProviderInput,
) -> AppResult<()> {
    let kind = normalize_media_kind(&input.kind)?;
    let protocol = normalize_media_protocol(kind, &input.protocol)?;
    let base_url = normalize_base_url(&input.base_url)?;
    let stored = match input
        .provider_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(id) => state.config.get_media_provider(id)?,
        None => None,
    };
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
    let url = format!("{base_url}/models");
    let mut request = client.get(&url).header("Accept", "application/json");
    if !api_key.is_empty() {
        request = if protocol == PROTOCOL_GOOGLE_IMAGES {
            request.header("x-goog-api-key", &api_key)
        } else {
            request.bearer_auth(&api_key)
        };
    }
    let response = request
        .send()
        .await
        .map_err(|error| AppError::msg(format!("无法连接模型服务（{url}）：{error}")))?;
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    if matches!(status.as_u16(), 401 | 403) {
        let text = response.text().await.unwrap_or_default();
        let detail = extract_error_detail(&text);
        return Err(AppError::msg(format!(
            "连通性验证失败（HTTP {}）：{}{}",
            status.as_u16(),
            detail,
            "，请检查 API Key"
        )));
    }
    // 生成接口按次计费，不做生成探测；服务可达且鉴权未报错即视为通过。
    Ok(())
}

fn is_google_generative(base_url: &str) -> bool {
    reqwest::Url::parse(base_url)
        .ok()
        .and_then(|url| url.host_str().map(|host| host.ends_with("googleapis.com")))
        .unwrap_or(false)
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
    let media_only = !input.model_configs.is_empty()
        && model_ids.iter().all(|id| {
            input
                .model_configs
                .get(id)
                .map(|config| config.kind_or_chat() != MODEL_KIND_CHAT)
                .unwrap_or(false)
        });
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
    let request = client.get(&models_url).header("Accept", "application/json");
    let request = if !api_key.is_empty() && is_google_generative(&base_url) {
        request.header("x-goog-api-key", &api_key)
    } else {
        attach_provider_auth(request, &api_type, &api_key)
    };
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
    if media_only {
        // 媒体生成接口不做对话探测（避免产生额外费用），服务可达且鉴权未报错即视为通过。
        return Ok(());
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
    if let Some(limit) = input.workspace_session_limit {
        if !(1..=MAX_WORKSPACE_SESSION_LIMIT).contains(&limit) {
            return Err(AppError::msg(format!(
                "会话显示条数需在 1 到 {MAX_WORKSPACE_SESSION_LIMIT} 之间"
            )));
        }
        state
            .db
            .set_setting(KEY_WORKSPACE_SESSION_LIMIT, &limit.to_string())?;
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
            .set_setting(&websearch::key_setting(provider.id), &crate::secrets::seal(key)?)?;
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
pub fn set_git_auto_sync(
    state: State<'_, AppState>,
    enabled: bool,
) -> AppResult<GitSyncConfigView> {
    let mut config = state.config.git_sync_config()?;
    if enabled && git_sync::validate_saved_config(&config).is_err() {
        return Err(AppError::msg("请先完成仓库配置并测试通过后再开启自动同步"));
    }
    config.auto_sync = enabled;
    state.config.save_git_sync_config(&config)?;
    if !enabled {
        git_sync::next_sync_generation();
    }
    Ok(config.view())
}

const AUTO_SYNC_DEBOUNCE_MS: u64 = 800;

/// 配置发生新增、修改或删除时，若已开启自动同步则在后台完成一次同步。
pub fn schedule_git_auto_sync(app: &AppHandle, state: &AppState) {
    let Ok(saved) = state.config.git_sync_config() else {
        return;
    };
    if !saved.auto_sync || git_sync::validate_saved_config(&saved).is_err() {
        return;
    }
    let generation = git_sync::next_sync_generation();
    let app = app.clone();
    let state = state.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(AUTO_SYNC_DEBOUNCE_MS)).await;
        if generation != git_sync::current_sync_generation() {
            return;
        }
        let _guard = git_sync::sync_lock().lock().await;
        if generation != git_sync::current_sync_generation() {
            return;
        }
        let Ok(latest) = state.config.git_sync_config() else {
            return;
        };
        if !latest.auto_sync {
            return;
        }
        let Ok(config) = git_sync::validate_saved_config(&latest) else {
            return;
        };
        match reconcile_git_sync(Some(&app), &state, &config).await {
            Ok(outcome) => emit_sync_outcome(&app, &config, &outcome),
            Err(error) => emit_sync_error(&app, &error),
        }
    });
}

fn collect_sync_files(state: &AppState, sync_key: &str) -> AppResult<Vec<(String, Vec<u8>)>> {
    let mut files = state.config.export_sync_files(sync_key)?;
    files.extend(git_sync::collect_skill_files(&state.skills_root)?);
    files.extend(git_sync::collect_rule_files(&state.rules_root)?);
    let bots = crate::bots::collect_bots_sync(&state.db)?;
    let bots_json = serde_json::to_value(&bots)
        .map_err(|error| AppError::msg(format!("bots.json 序列化失败：{error}")))?;
    files.push((
        crate::config::BOTS_SYNC_FILE.to_string(),
        crate::config::pretty_json_text(&bots_json)?.into_bytes(),
    ));
    Ok(files)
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
pub async fn sync_git_config(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<GitSyncResult> {
    let saved = state.config.git_sync_config()?;
    let config = git_sync::validate_saved_config(&saved)?;
    git_sync::next_sync_generation();
    let _guard = git_sync::sync_lock().lock().await;
    let outcome = reconcile_git_sync(Some(&app), &state, &config).await?;
    if outcome.pushed && outcome.applied {
        state.config.reconcile_active_model()?;
    }
    Ok(GitSyncResult {
        full_name: git_sync::repo_display(&config.repo),
        branch: config.branch.clone(),
        files: outcome.files,
        commit: outcome.commit,
    })
}

const REMOTE_CHECK_INTERVAL: Duration = Duration::from_secs(30 * 60);
const SYNC_RETRY_DELAY: Duration = Duration::from_millis(300);
const CONFIG_BACKUP_KEEP: usize = 5;

fn local_config_is_empty(files: &[(String, Vec<u8>)]) -> bool {
    files.iter().all(|(path, bytes)| match path.as_str() {
        "models.json" => serde_json::from_slice::<crate::config::ModelsFile>(bytes)
            .map(|file| file.providers.is_empty() && file.media_providers.is_empty())
            .unwrap_or(false),
        "mcp.json" => serde_json::from_slice::<crate::config::McpFile>(bytes)
            .map(|file| file.servers.is_empty())
            .unwrap_or(false),
        "skills.json" => serde_json::from_slice::<crate::config::SkillsFile>(bytes)
            .map(|file| file.disabled_skills.is_empty())
            .unwrap_or(false),
        "rules.json" => serde_json::from_slice::<crate::config::RulesFile>(bytes)
            .map(|file| {
                file.disabled_rules.is_empty()
                    && file.custom_providers.is_empty()
                    && file.memory_user_enabled
                    && file.memory_project_enabled
            })
            .unwrap_or(false),
        "memo.json" => serde_json::from_slice::<crate::config::MemoFile>(bytes)
            .map(|file| file.items.is_empty())
            .unwrap_or(false),
        "bots.json" => serde_json::from_slice::<crate::config::BotsFile>(bytes)
            .map(|file| file.bots.is_empty())
            .unwrap_or(false),
        path if path.starts_with("skills/") || path.starts_with("rules/") => false,
        _ => true,
    })
}

fn copy_dir_entries(src: &Path, dest: &Path) -> AppResult<()> {
    std::fs::create_dir_all(dest)?;
    if !src.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_entries(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn backup_config_before_pull(state: &AppState) -> AppResult<()> {
    let root = state.config.dir().join("backups");
    std::fs::create_dir_all(&root)?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S-%3f").to_string();
    let dir = root.join(stamp);
    std::fs::create_dir_all(&dir)?;
    for name in [
        "models.json",
        "mcp.json",
        "skills.json",
        "rules.json",
        "memo.json",
    ] {
        let src = state.config.dir().join(name);
        if src.is_file() {
            std::fs::copy(&src, dir.join(name))?;
        }
    }
    let bots = crate::bots::collect_bots_sync(&state.db)?;
    std::fs::write(
        dir.join(crate::config::BOTS_SYNC_FILE),
        crate::config::pretty_json_text(&bots)?,
    )?;
    copy_dir_entries(&state.skills_root, &dir.join("skills"))?;
    copy_dir_entries(&state.rules_root, &dir.join("rules"))?;
    let mut backups: Vec<PathBuf> = std::fs::read_dir(&root)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    backups.sort();
    while backups.len() > CONFIG_BACKUP_KEEP {
        if let Some(oldest) = backups.first() {
            let _ = std::fs::remove_dir_all(oldest);
        }
        backups.remove(0);
    }
    Ok(())
}

#[derive(Debug, Default)]
struct SyncOutcome {
    pushed: bool,
    applied: bool,
    commit: String,
    files: usize,
    conflicts: usize,
}

fn emit_sync_outcome(app: &AppHandle, config: &GitSyncConfig, outcome: &SyncOutcome) {
    if !outcome.pushed && !outcome.applied {
        return;
    }
    let _ = app.emit(
        "git-auto-sync",
        GitAutoSyncEvent {
            ok: true,
            message: "已完成".to_string(),
            full_name: Some(git_sync::repo_display(&config.repo)),
            branch: Some(config.branch.clone()),
            files: Some(outcome.files),
            commit: Some(outcome.commit.clone()),
        },
    );
}

fn emit_sync_error(app: &AppHandle, error: &AppError) {
    let _ = app.emit(
        "git-auto-sync",
        GitAutoSyncEvent {
            ok: false,
            message: format!("自动同步失败：{error}"),
            full_name: None,
            branch: None,
            files: None,
            commit: None,
        },
    );
}

async fn reconcile_git_sync(
    app: Option<&AppHandle>,
    state: &AppState,
    config: &GitSyncConfig,
) -> AppResult<SyncOutcome> {
    let mut last_error = None;
    for attempt in 0..3 {
        match reconcile_git_sync_once(app, state, config).await {
            Ok(outcome) => return Ok(outcome),
            Err(error) => {
                let retryable = error.to_string().contains("远端有更新");
                last_error = Some(error);
                if !retryable || attempt == 2 {
                    break;
                }
                tokio::time::sleep(SYNC_RETRY_DELAY).await;
            }
        }
    }
    Err(last_error.unwrap_or_else(|| AppError::msg("同步失败")))
}

async fn reconcile_git_sync_once(
    app: Option<&AppHandle>,
    state: &AppState,
    config: &GitSyncConfig,
) -> AppResult<SyncOutcome> {
    let saved = state.config.git_sync_config()?;
    let local_files = collect_sync_files(state, &saved.sync_key)?;
    let local_digest = git_sync::sync_digest(&local_files);
    let Some(remote_head) = git_sync::remote_branch_head(config).await? else {
        let result = git_sync::sync_to_repo(config, &local_files, None).await?;
        let _ = git_sync::save_sync_baseline(
            state.config.dir(),
            config,
            &result.commit,
            &local_files,
        );
        state
            .config
            .update_git_sync_state(&result.commit, &local_digest)?;
        return Ok(SyncOutcome {
            pushed: true,
            applied: false,
            commit: result.commit,
            files: result.files,
            conflicts: 0,
        });
    };
    let no_baseline = saved.last_sync_commit.is_empty();
    let remote_moved = !no_baseline && saved.last_sync_commit != remote_head;
    let local_unchanged =
        !saved.last_sync_digest.is_empty() && local_digest == saved.last_sync_digest;
    if !no_baseline && !remote_moved && local_unchanged {
        if git_sync::load_sync_baseline(state.config.dir(), config, &saved.last_sync_commit)
            .is_none()
        {
            let _ = git_sync::save_sync_baseline(
                state.config.dir(),
                config,
                &saved.last_sync_commit,
                &local_files,
            );
        }
        return Ok(SyncOutcome {
            commit: remote_head,
            files: local_files.len(),
            ..Default::default()
        });
    }
    let snapshot = git_sync::fetch_remote_snapshot(config).await?;
    let remote_digest = git_sync::sync_digest(&snapshot.files);
    if local_digest == remote_digest {
        let _ = git_sync::save_sync_baseline(
            state.config.dir(),
            config,
            &snapshot.commit,
            &snapshot.files,
        );
        state
            .config
            .update_git_sync_state(&snapshot.commit, &remote_digest)?;
        return Ok(SyncOutcome {
            commit: snapshot.commit,
            files: snapshot.files.len(),
            ..Default::default()
        });
    }
    let has_remote_config = snapshot.files.iter().any(|(path, _)| {
        git_sync::SYNC_CONFIG_FILES.contains(&path.as_str())
            || path.starts_with("skills/")
            || path.starts_with("rules/")
    });
    let local_empty = local_config_is_empty(&local_files);
    if !has_remote_config && local_empty {
        let _ = git_sync::save_sync_baseline(
            state.config.dir(),
            config,
            &snapshot.commit,
            &local_files,
        );
        state
            .config
            .update_git_sync_state(&snapshot.commit, &local_digest)?;
        return Ok(SyncOutcome {
            commit: snapshot.commit,
            files: local_files.len(),
            ..Default::default()
        });
    }
    let mut conflicts = 0;
    let merged_files = if !has_remote_config {
        local_files.clone()
    } else if let Some(base) =
        git_sync::load_sync_baseline(state.config.dir(), config, &saved.last_sync_commit)
    {
        let (files, stats) =
            crate::sync_merge::merge_sync_files(&base, &local_files, &snapshot.files)?;
        conflicts = stats.conflicts;
        files
    } else if local_unchanged {
        snapshot.files.clone()
    } else if no_baseline && local_empty {
        snapshot.files.clone()
    } else if !no_baseline && !remote_moved {
        local_files.clone()
    } else {
        // 缺少共同基线时按空基线合并，保留两侧各自新增的内容，避免任一侧整包覆盖
        let (files, stats) =
            crate::sync_merge::merge_sync_files(&[], &local_files, &snapshot.files)?;
        conflicts = stats.conflicts;
        files
    };
    let merged_digest = git_sync::sync_digest(&merged_files);
    let needs_push = merged_digest != remote_digest;
    let needs_apply = merged_digest != local_digest;
    let mut final_commit = snapshot.commit.clone();
    if needs_push {
        let result = git_sync::sync_to_repo(config, &merged_files, Some(&remote_head)).await?;
        final_commit = result.commit;
    }
    if needs_apply {
        backup_config_before_pull(state)?;
        state
            .config
            .apply_sync_config_files(&merged_files, &saved.sync_key)?;
        git_sync::apply_skill_files(&state.skills_root, &merged_files)?;
        git_sync::apply_rule_files(&state.rules_root, &merged_files)?;
        if let Some((_, bytes)) = merged_files
            .iter()
            .find(|(path, _)| path == crate::config::BOTS_SYNC_FILE)
        {
            let bots: crate::config::BotsFile = serde_json::from_slice(bytes)
                .map_err(|error| AppError::msg(format!("bots.json 解析失败：{error}")))?;
            crate::bots::apply_bots_sync(&state.db, &bots)?;
        }
        let _ = state.config.reconcile_active_model();
        state
            .mcp_servers
            .clone()
            .connect_all(state.config.clone());
        if let Some(app) = app {
            crate::bots::emit_updated(app);
            let _ = app.emit("git-config-updated", ());
        }
    }
    let _ = git_sync::save_sync_baseline(state.config.dir(), config, &final_commit, &merged_files);
    state
        .config
        .update_git_sync_state(&final_commit, &merged_digest)?;
    Ok(SyncOutcome {
        pushed: needs_push,
        applied: needs_apply,
        commit: final_commit,
        files: merged_files.len(),
        conflicts,
    })
}

async fn check_remote_sync(app: &AppHandle, state: &AppState) {
    let Ok(saved) = state.config.git_sync_config() else {
        return;
    };
    if !saved.auto_sync {
        return;
    }
    let _guard = git_sync::sync_lock().lock().await;
    let Ok(saved) = state.config.git_sync_config() else {
        return;
    };
    if !saved.auto_sync {
        return;
    }
    let Ok(config) = git_sync::validate_saved_config(&saved) else {
        return;
    };
    if let Ok(outcome) = reconcile_git_sync(Some(app), state, &config).await {
        emit_sync_outcome(app, &config, &outcome);
    }
}

pub fn spawn_remote_check_loop(app: AppHandle, state: AppState) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        // 开发模式启动时跳过首次同步，后续定时检查与配置改动触发的自动同步照常运行
        if !git_sync::is_dev_build() {
            check_remote_sync(&app, &state).await;
        }
        loop {
            tokio::time::sleep(REMOTE_CHECK_INTERVAL).await;
            check_remote_sync(&app, &state).await;
        }
    });
}

#[tauri::command]
pub fn get_memo_board(state: State<'_, AppState>) -> AppResult<Vec<MemoItem>> {
    state.config.memo_board()
}

#[tauri::command]
pub fn save_memo_board(
    app: AppHandle,
    state: State<'_, AppState>,
    items: Vec<MemoItem>,
) -> AppResult<Vec<MemoItem>> {
    let saved = state.config.save_memo_board(&items)?;
    schedule_git_auto_sync(&app, state.inner());
    Ok(saved)
}

#[tauri::command]
pub fn get_config_files(state: State<'_, AppState>) -> AppResult<ConfigFilesView> {
    state.config.raw_config_files()
}

#[tauri::command]
pub fn open_config_dir(state: State<'_, AppState>) -> AppResult<()> {
    open_with_system(state.config.dir(), false)
}

#[tauri::command]
pub async fn save_config_file(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    content: String,
) -> AppResult<PublicSettings> {
    let name = name.trim();
    state.config.write_raw_config_file(name, &content)?;
    match name {
        "models" => {
            state.config.reconcile_active_model()?;
        }
        "mcp" => {
            state.mcp_servers.clone().connect_all(state.config.clone());
        }
        _ => {}
    }
    schedule_git_auto_sync(&app, state.inner());
    public_settings(&state.db, &state.config)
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
    let specs = rules::provider_infos(&state.config);
    let rule_providers = input
        .rule_providers
        .as_deref()
        .map(|providers| rules::normalize_providers(providers, &specs))
        .unwrap_or_else(|| vec!["openwork".to_string()]);
    let include_agents = input.include_agents.unwrap_or(true);
    let workspace = state.db.create_workspace(
        &truncate_chars(name, 60),
        &folders,
        icon,
        color,
        &rule_providers,
        include_agents,
    )?;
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
    let mut existing_folders = existing.folders.clone();
    let mut next_folders = folders.clone();
    existing_folders.sort();
    next_folders.sort();
    if existing_folders != next_folders
        && state.db.workspace_worktree_session_count(&existing.id)? > 0
    {
        return Err(AppError::msg(
            "该工作区有会话正在使用独立工作树，请先移除工作树后再修改文件夹",
        ));
    }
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
    let specs = rules::provider_infos(&state.config);
    let rule_providers = match input.rule_providers.as_deref() {
        Some(providers) => rules::normalize_providers(providers, &specs),
        None => existing.rule_providers.clone(),
    };
    let include_agents = input.include_agents.unwrap_or(existing.include_agents);
    let workspace = state.db.update_workspace(
        &existing.id,
        &truncate_chars(name, 60),
        &folders,
        icon,
        color,
        &rule_providers,
        include_agents,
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
    if state.db.workspace_worktree_session_count(&workspace.id)? > 0 {
        return Err(AppError::msg(
            "该工作区有会话正在使用独立工作树，请先移除工作树后再删除工作区",
        ));
    }
    let active_id = state.db.get_setting(KEY_ACTIVE_WORKSPACE)?;
    let was_active = active_id.as_deref() == Some(workspace.id.as_str());
    state.db.delete_workspace(&workspace.id)?;
    state.db.detach_bots_workspace(&workspace.id)?;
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

fn git_branch_info(folders: &[String], worktree_supported: bool) -> AppResult<GitBranchInfo> {
    let Some(root) = find_git_root(folders) else {
        return Ok(GitBranchInfo {
            is_repo: false,
            current: None,
            branches: Vec::new(),
            worktree_supported: false,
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
        worktree_supported,
    })
}

#[tauri::command]
pub fn git_repo_info(state: State<'_, AppState>, workspace_id: String) -> AppResult<GitBranchInfo> {
    let workspace = state
        .db
        .get_workspace(&workspace_id)?
        .ok_or_else(|| AppError::msg("工作区不存在"))?;
    let supported = worktree::supports_workspace(&workspace);
    git_branch_info(&workspace.folders, supported)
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
    let supported = worktree::supports_workspace(&workspace);
    git_branch_info(&workspace.folders, supported)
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
pub async fn open_workspace_window(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: String,
) -> AppResult<()> {
    let workspace = state
        .db
        .get_workspace(&workspace_id)?
        .ok_or_else(|| AppError::msg("工作区不存在"))?;
    crate::open_workspace_window(&app, &workspace)
}

#[tauri::command]
pub fn set_window_theme(app: AppHandle, theme: String) -> AppResult<()> {
    let dark = theme == "dark";
    for window in app.webview_windows().values() {
        crate::apply_window_theme(window, dark);
    }
    Ok(())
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

#[tauri::command]
pub fn preview_artifact(
    state: State<'_, AppState>,
    artifact_id: String,
) -> AppResult<ArtifactPreview> {
    let artifact = state
        .db
        .get_artifact(&artifact_id)?
        .ok_or_else(|| AppError::msg("产物记录不存在"))?;
    let path = PathBuf::from(&artifact.path);
    let can_revert = match artifact.task_id.as_deref() {
        Some(task_id) => state
            .db
            .file_change_records(task_id)?
            .iter()
            .any(|record| record.reversible() && record.path == artifact.relative_path),
        None => false,
    };
    let kind = preview::kind_for(&artifact.name);
    if !path.is_file() {
        return Ok(ArtifactPreview {
            artifact,
            exists: false,
            kind,
            text: None,
            data_url: None,
            sheets: None,
            truncated: false,
            size: 0,
            modified_at: None,
            can_revert,
        });
    }
    let metadata = std::fs::metadata(&path)?;
    let modified_at = metadata.modified().ok().map(|time| {
        let time: chrono::DateTime<chrono::Utc> = time.into();
        time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    });
    let content = preview::build(&path, &artifact.name).map_err(AppError::msg)?;
    Ok(ArtifactPreview {
        artifact,
        exists: true,
        kind: content.kind,
        text: content.text,
        data_url: content.data_url,
        sheets: content.sheets,
        truncated: content.truncated,
        size: metadata.len() as i64,
        modified_at,
        can_revert,
    })
}

#[tauri::command]
pub fn write_export_file(path: String, content: String) -> AppResult<String> {
    let target = PathBuf::from(path.trim());
    if target.as_os_str().is_empty() {
        return Err(AppError::msg("导出路径不能为空"));
    }
    if content.len() > 20 * 1024 * 1024 {
        return Err(AppError::msg("导出内容过大"));
    }
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
        && !parent.is_dir()
    {
        return Err(AppError::msg("目标目录不存在"));
    }
    snapshots::atomic_write(&target, content.as_bytes())?;
    Ok(target.to_string_lossy().to_string())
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
    session_id: Option<String>,
) -> AppResult<WorkspaceListing> {
    let workspace = workspace_dirs_for(&state, session_id.as_deref())?;
    list_dir_impl(&workspace, &path.unwrap_or_default())
}

#[tauri::command]
pub fn read_workspace_file(
    state: State<'_, AppState>,
    path: String,
    session_id: Option<String>,
) -> AppResult<WorkspaceFile> {
    let workspace = workspace_dirs_for(&state, session_id.as_deref())?;
    read_file_impl(&workspace, &path)
}

#[tauri::command]
pub fn write_workspace_file(
    state: State<'_, AppState>,
    path: String,
    content: String,
    session_id: Option<String>,
) -> AppResult<WorkspaceWriteResult> {
    let workspace = workspace_dirs_for(&state, session_id.as_deref())?;
    write_file_impl(&workspace, &path, &content)
}

#[tauri::command]
pub fn create_workspace_file(
    state: State<'_, AppState>,
    path: String,
    session_id: Option<String>,
) -> AppResult<WorkspaceWriteResult> {
    let workspace = workspace_dirs_for(&state, session_id.as_deref())?;
    create_file_impl(&workspace, &path)
}

#[tauri::command]
pub fn create_workspace_dir(
    state: State<'_, AppState>,
    path: String,
    session_id: Option<String>,
) -> AppResult<WorkspaceWriteResult> {
    let normalized = path.trim().trim_end_matches('/');
    if normalized.is_empty() {
        return Err(AppError::msg("请填写文件夹名称"));
    }
    let workspace = workspace_dirs_for(&state, session_id.as_deref())?;
    let (target, relative) =
        mcp::resolve_for_write(&workspace, normalized).map_err(AppError::msg)?;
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
    session_id: Option<String>,
) -> AppResult<WorkspaceWriteResult> {
    let name = new_name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
        return Err(AppError::msg("请输入有效的名称"));
    }
    let workspace = workspace_dirs_for(&state, session_id.as_deref())?;
    let (target, _) = mcp::resolve_existing(&workspace, &path).map_err(AppError::msg)?;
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
pub fn delete_workspace_file(
    state: State<'_, AppState>,
    path: String,
    session_id: Option<String>,
) -> AppResult<()> {
    let workspace = workspace_dirs_for(&state, session_id.as_deref())?;
    let (target, _) = mcp::resolve_existing(&workspace, &path).map_err(AppError::msg)?;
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
    session_id: Option<String>,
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
        None => {
            let workspace = workspace_dirs_for(&state, session_id.as_deref())?;
            mcp::load_roots(&workspace).map_err(AppError::msg)?
        }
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
pub fn workspace_file_abs_path(
    state: State<'_, AppState>,
    path: String,
    session_id: Option<String>,
) -> AppResult<String> {
    let workspace = workspace_dirs_for(&state, session_id.as_deref())?;
    let (target, _) = mcp::resolve_existing(&workspace, &path).map_err(AppError::msg)?;
    Ok(target.to_string_lossy().to_string())
}

#[tauri::command]
pub fn open_workspace_file(
    state: State<'_, AppState>,
    path: String,
    reveal: Option<bool>,
    session_id: Option<String>,
) -> AppResult<()> {
    let workspace = workspace_dirs_for(&state, session_id.as_deref())?;
    let (target, _) = mcp::resolve_existing(&workspace, &path).map_err(AppError::msg)?;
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

fn media_response_error(status: http::StatusCode, message: &str) -> http::Response<Vec<u8>> {
    http::Response::builder()
        .status(status)
        .header(http::header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(message.as_bytes().to_vec())
        .unwrap_or_else(|_| http::Response::new(Vec::new()))
}

fn parse_http_range(header: &str, total: u64) -> Option<(u64, u64)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let spec = spec.split(',').next()?.trim();
    let (start, end) = spec.split_once('-')?;
    if total == 0 {
        return None;
    }
    if start.trim().is_empty() {
        let suffix = end.trim().parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start = start.trim().parse::<u64>().ok()?;
    if start >= total {
        return None;
    }
    let end = end
        .trim()
        .parse::<u64>()
        .ok()
        .map(|value| value.min(total - 1))
        .unwrap_or(total - 1);
    (end >= start).then_some((start, end))
}

/// Serves an artifact's local file to the webview for `<video>` playback with Range support.
pub fn media_protocol_response(
    app: &AppHandle,
    request: http::Request<Vec<u8>>,
) -> http::Response<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};

    let state = app.state::<AppState>();
    let raw_path = request.uri().path().trim_start_matches('/');
    let artifact_id = raw_path.split('/').next().unwrap_or("");
    if artifact_id.is_empty() {
        return media_response_error(http::StatusCode::NOT_FOUND, "缺少产物 ID");
    }
    let artifact = match state.db.get_artifact(artifact_id) {
        Ok(Some(artifact)) => artifact,
        Ok(None) => return media_response_error(http::StatusCode::NOT_FOUND, "产物记录不存在"),
        Err(error) => return media_response_error(http::StatusCode::BAD_REQUEST, &error.to_string()),
    };
    let path = PathBuf::from(&artifact.path);
    let mut file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(_) => return media_response_error(http::StatusCode::NOT_FOUND, "产物文件不存在"),
    };
    let total = match file.metadata() {
        Ok(meta) => meta.len(),
        Err(_) => return media_response_error(http::StatusCode::BAD_REQUEST, "无法读取产物信息"),
    };
    let mime = if artifact.mime.starts_with("video/")
        || artifact.mime.starts_with("image/")
        || artifact.mime.starts_with("audio/")
        || artifact.mime == "application/pdf"
    {
        artifact.mime.clone()
    } else {
        let guessed = crate::attachments::mime_for_name(&artifact.name);
        if guessed == "application/octet-stream" {
            "application/octet-stream".to_string()
        } else {
            guessed.to_string()
        }
    };
    let range = request
        .headers()
        .get(http::header::RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| parse_http_range(value, total));
    let (status, start, end) = match range {
        Some((start, end)) => (http::StatusCode::PARTIAL_CONTENT, start, end),
        None => {
            if total == 0 {
                (http::StatusCode::OK, 0, 0)
            } else {
                (http::StatusCode::OK, 0, total - 1)
            }
        }
    };
    let length = if total == 0 { 0 } else { end - start + 1 };
    let mut bytes = vec![0u8; length as usize];
    if length > 0 {
        if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut bytes).is_err() {
            return media_response_error(http::StatusCode::INTERNAL_SERVER_ERROR, "读取产物失败");
        }
    }
    let mut builder = http::Response::builder()
        .status(status)
        .header(http::header::CONTENT_TYPE, mime)
        .header(http::header::ACCEPT_RANGES, "bytes")
        .header(http::header::CONTENT_LENGTH, length.to_string())
        .header(http::header::CACHE_CONTROL, "no-store");
    if status == http::StatusCode::PARTIAL_CONTENT {
        builder = builder.header(
            http::header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{total}"),
        );
    }
    builder
        .body(bytes)
        .unwrap_or_else(|_| media_response_error(http::StatusCode::INTERNAL_SERVER_ERROR, "响应构造失败"))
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
