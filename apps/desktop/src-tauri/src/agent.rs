use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::process::Command;
use tokio::sync::watch;

use crate::error::{AppError, AppResult};
use crate::llm::{self, ProviderConfig, ToolCall};
use crate::mcp;
use crate::mcp_manager;
use crate::models::*;
use crate::skills::{self, SkillRegistry, SKILL_TOOL_LIST_FILES, SKILL_TOOL_READ};
use crate::state::{AppState, PendingApproval};
use crate::webfetch;
use crate::websearch;

const MAX_ITERATIONS_CAP: u32 = 30;
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(600);
const TERMINAL_TIMEOUT: Duration = Duration::from_secs(120);
const MODEL_TOOL_OUTPUT_CHARS: usize = 12_000;
const STEP_OUTPUT_CHARS: usize = 4_000;
const MAX_EXTERNAL_TOOLS: usize = 120;

pub type EventSink = Arc<dyn Fn(AgentEvent) + Send + Sync>;

pub fn tauri_sink(app: tauri::AppHandle) -> EventSink {
    use tauri::Emitter;
    Arc::new(move |event| {
        if let Err(error) = app.emit(event.name(), event) {
            eprintln!("[openwork] failed to emit event: {error}");
        }
    })
}

fn emit(sink: &EventSink, event: AgentEvent) {
    sink(event);
}

fn read_setting(db: &crate::db::Db, key: &str, default: &str) -> String {
    db.get_setting(key)
        .ok()
        .flatten()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

pub fn provider_config(db: &crate::db::Db) -> AppResult<ProviderConfig> {
    if let Some((provider, model)) = db.active_model_provider()? {
        let base_url = provider.base_url.trim().trim_end_matches('/').to_string();
        if !base_url.is_empty() && !model.trim().is_empty() {
            let model = model.trim().to_string();
            let model_display_name = provider
                .model_names
                .get(&model)
                .map(|name| name.trim())
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| model.clone());
            return Ok(ProviderConfig {
                api_type: provider.api_type,
                base_url,
                api_key: provider.api_key.trim().to_string(),
                model,
                model_display_name,
                session_id: String::new(),
            });
        }
    }
    // Legacy single-model settings kept as a fallback for older databases.
    let base_url = read_setting(db, "provider_base_url", DEFAULT_BASE_URL);
    let model = read_setting(db, "provider_model", "");
    if base_url.trim().is_empty() || model.trim().is_empty() {
        return Err(AppError::msg(
            "尚未配置模型：请在设置中添加并启用一个模型",
        ));
    }
    let api_key = db.get_setting("provider_api_key")?.unwrap_or_default();
    let model = model.trim().to_string();
    Ok(ProviderConfig {
        api_type: API_TYPE_CHAT.to_string(),
        base_url: base_url.trim().trim_end_matches('/').to_string(),
        api_key,
        model_display_name: model.clone(),
        model,
        session_id: String::new(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalMode {
    Ask,
    Auto,
    Full,
}

impl ApprovalMode {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            APPROVAL_MODE_FULL => Self::Full,
            APPROVAL_MODE_AUTO => Self::Auto,
            _ => Self::Ask,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => APPROVAL_MODE_ASK,
            Self::Auto => APPROVAL_MODE_AUTO,
            Self::Full => APPROVAL_MODE_FULL,
        }
    }
}

pub fn approval_mode(db: &crate::db::Db) -> ApprovalMode {
    ApprovalMode::parse(&read_setting(db, "approval_mode", APPROVAL_MODE_ASK))
}

const RISKY_BINARIES: &[&str] = &[
    "rm", "rmdir", "unlink", "shred", "sudo", "su", "doas", "chmod", "chown", "mkfs", "dd",
    "diskutil", "kill", "pkill", "killall", "launchctl", "curl", "wget", "nc", "ncat", "ssh",
    "scp", "rsync", "ftp", "telnet", "osascript", "crontab", "systemctl", "brew",
];

fn is_risky_command(command: &str) -> bool {
    let lower = command.to_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| {
            c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '`' | '$' | '<' | '>')
        })
        .filter(|token| !token.is_empty())
        .collect();
    if tokens
        .iter()
        .any(|token| RISKY_BINARIES.contains(token))
    {
        return true;
    }
    if lower.contains("~")
        || lower.contains("../")
        || lower.contains("..\\")
        || lower.contains("git push")
        || lower.contains("npm publish")
    {
        return true;
    }
    tokens.iter().any(|token| {
        let path = token.trim_matches(|c| c == '"' || c == '\'');
        path.starts_with('/') && path != "/dev/null"
    })
}

pub fn max_iterations(db: &crate::db::Db) -> u32 {
    db.get_setting("max_iterations")
        .ok()
        .flatten()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(DEFAULT_MAX_ITERATIONS)
        .clamp(1, MAX_ITERATIONS_CAP)
}

fn approval_prompt(mode: ApprovalMode) -> &'static str {
    match mode {
        ApprovalMode::Ask => "终端命令执行前必须由用户逐条审批；提交前先在 reason 里说明目的。若用户拒绝，不要重复同一命令，改为解释或换方案。",
        ApprovalMode::Auto => "仅当命令存在潜在风险（删除、越界路径、网络访问、提权等）时才会请求用户审批；提交前仍在 reason 里说明目的。若用户拒绝，不要重复同一命令。",
        ApprovalMode::Full => "用户已授予完全访问权限，终端命令会直接执行，无需等待审批；仍只执行任务真正需要的命令。",
    }
}

pub fn session_workspace_roots(
    db: &crate::db::Db,
    session: &Session,
) -> AppResult<Vec<WorkspaceRoot>> {
    let Some(workspace_id) = session.workspace_id.as_deref() else {
        return Ok(Vec::new());
    };
    let workspace = db
        .get_workspace(workspace_id)?
        .ok_or_else(|| AppError::msg("会话关联的工作区不存在"))?;
    let roots = build_workspace_roots(&workspace.folders);
    if roots.is_empty() {
        return Err(AppError::msg("工作区文件夹不可用，请检查文件夹是否仍存在"));
    }
    Ok(roots)
}

fn system_prompt(
    roots: &[WorkspaceRoot],
    mode: ApprovalMode,
    web_search_enabled: bool,
    skill_prompt: Option<&str>,
) -> String {
    let base = system_prompt_base(roots, mode, web_search_enabled);
    match skill_prompt {
        Some(section) if !section.trim().is_empty() => format!("{base}\n\n{section}"),
        _ => base,
    }
}

fn system_prompt_base(roots: &[WorkspaceRoot], mode: ApprovalMode, web_search_enabled: bool) -> String {
    let today = chrono::Local::now().format("%Y-%m-%d");
    if roots.is_empty() {
        if web_search_enabled {
            return format!(
                "你是 OpenWork，一个本地优先的 AI 办公 Agent 工作台。请帮助用户把工作真正做完，产出可直接使用的文件或结论。\n\n\
当前任务未指定工作区，本次没有文件或终端工具可用，但可以使用 web_search 搜索网页、web_fetch 读取网页正文。请根据对话内容和工具结果回答，不要声称读取、写入文件或执行了命令。\n\
当前日期：{today}\n\n\
工作方式：\n\
1. 默认使用用户的语言回复；默认中文。回复清晰、直接，最终结果用 Markdown 排版。\n\
2. 遇到需要实时信息、外部资料或你不确定的事实时，先用 web_search 搜索；需要核对来源原文或读取用户给出的链接时，用 web_fetch 抓取正文；回答中保留来源链接，不要编造链接或来源。\n\
3. 若任务需要访问本地文件或执行命令，请说明需要先在输入框选择工作区。"
            );
        }
        return "你是 OpenWork，一个本地优先的 AI 办公 Agent 工作台。请帮助用户把工作真正做完，产出可直接使用的文件或结论。\n\n\
当前任务未指定工作区，本次没有文件或终端工具可用。请直接根据对话内容回答或协助用户，不要声称读取、写入文件或执行了命令。\n\n\
工作方式：\n\
1. 默认使用用户的语言回复；默认中文。回复清晰、直接，最终结果用 Markdown 排版。\n\
2. 若任务需要访问本地文件或执行命令，请说明需要先在输入框选择工作区。"
            .to_string();
    }
    let workspace_desc = if roots.len() == 1 {
        format!("当前工作区目录：{}", roots[0].path.display())
    } else {
        let first = &roots[0];
        let mut lines = vec![format!(
            "当前工作区包含 {} 个文件夹（文件路径必须以文件夹标签开头，例如 {}/notes.md）：",
            roots.len(),
            first.label
        )];
        for root in roots {
            lines.push(format!("- {}/ -> {}", root.label, root.path.display()));
        }
        lines.push(format!(
            "终端命令默认在第一个文件夹（{}）下执行。",
            first.path.display()
        ));
        lines.join("\n")
    };
    let tools_desc = if web_search_enabled {
        "你拥有内置工具：file_list、file_read、file_write、terminal_run、web_search、web_fetch。需要了解资料时先读文件；需要交付文件时用 file_write 写入工作区（使用上面说明的相对路径）。"
    } else {
        "你拥有内置工具：file_list、file_read、file_write、terminal_run。需要了解资料时先读文件；需要交付文件时用 file_write 写入工作区（使用上面说明的相对路径）。"
    };
    let mut steps = vec![
        "1. 默认使用用户的语言回复；默认中文。回复清晰、直接，最终结果用 Markdown 排版。"
            .to_string(),
        format!("2. {tools_desc}"),
    ];
    if web_search_enabled {
        steps.push(
            "3. 需要实时信息、外部资料或你不确定的事实时，先用 web_search 搜索；需要核对来源原文或读取用户给出的链接时，用 web_fetch 抓取正文；回答中保留来源链接，不要编造链接或来源。"
                .to_string(),
        );
    }
    let approval = approval_prompt(mode);
    steps.push(format!(
        "{}. 需要运行脚本、转换/生成 Office 文档（如通过 python-docx、python-pptx、openpyxl）、处理数据或批量操作时，用 terminal_run。{approval}",
        steps.len() + 1
    ));
    steps.push(format!(
        "{}. 所有文件操作都应限制在当前工作区内；终端命令默认在当前工作区目录下运行。不要尝试访问工作区之外的敏感文件。",
        steps.len() + 1
    ));
    steps.push(format!(
        "{}. 不要凭空声称文件已生成或命令已执行——以工具实际返回为准。完成后用简短条目总结产物路径与关键结论。",
        steps.len() + 1
    ));
    steps.push(format!(
        "{}. 若任务信息不足，先做合理假设并把假设写清楚；只有确实无法推进时才向用户提问。",
        steps.len() + 1
    ));
    format!(
        "你是 OpenWork，一个本地优先的 AI 办公 Agent 工作台。请帮助用户把工作真正做完，产出可直接使用的文件或结论。\n\n\
{workspace_desc}\n\
当前日期：{today}\n\n\
工作方式：\n{}",
        steps.join("\n")
    )
}

/// Converts persisted chat history into sanitized OpenAI-compatible messages.
/// Any assistant tool_call without a matching tool result gets a synthetic result so
/// a previously interrupted run can never poison the next turn.
pub fn build_llm_history(history: &[Message], system: &str) -> Vec<Value> {
    let mut out = vec![json!({"role": "system", "content": system})];
    let mut index = 0;
    while index < history.len() {
        let message = &history[index];
        match message.role.as_str() {
            "user" => {
                out.push(json!({"role": "user", "content": message.content}));
                index += 1;
            }
            "assistant" => {
                let calls = message
                    .tool_calls
                    .as_ref()
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if calls.is_empty() {
                    out.push(json!({"role": "assistant", "content": message.content}));
                    index += 1;
                    continue;
                }
                let content = if message.content.trim().is_empty() {
                    Value::Null
                } else {
                    json!(message.content)
                };
                let mut assistant = json!({"role": "assistant", "content": content});
                assistant["tool_calls"] = Value::Array(calls.clone());
                out.push(assistant);

                let required: Vec<String> = calls
                    .iter()
                    .filter_map(|call| call.get("id").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect();
                let mut answered: HashSet<String> = HashSet::new();
                let mut cursor = index + 1;
                while cursor < history.len() && history[cursor].role == "tool" {
                    let tool_message = &history[cursor];
                    let call_id = tool_message.tool_call_id.clone().unwrap_or_default();
                    if required.contains(&call_id) && !answered.contains(&call_id) {
                        out.push(json!({
                            "role": "tool",
                            "tool_call_id": call_id,
                            "content": tool_message.content
                        }));
                        answered.insert(call_id);
                    }
                    cursor += 1;
                }
                for call_id in required {
                    if !answered.contains(&call_id) {
                        out.push(json!({
                            "role": "tool",
                            "tool_call_id": call_id,
                            "content": "（工具调用被中断，没有返回结果。请根据现有信息继续，必要时重试。）"
                        }));
                    }
                }
                index = cursor;
            }
            _ => {
                // Stray tool messages without a preceding assistant tool_call are ignored.
                index += 1;
            }
        }
    }
    out
}

fn openai_tools(tools: &[rmcp::model::Tool]) -> Vec<Value> {
    tools
        .iter()
        .map(|tool| {
            json!({
                "type": "function",
                "function": {
                    "name": tool.name,
                    "description": tool.description.as_deref().unwrap_or(""),
                    "parameters": Value::Object(tool.input_schema.as_ref().clone()),
                }
            })
        })
        .collect()
}

fn mime_for_path(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "md" | "markdown" => "text/markdown",
        "txt" | "log" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "pdf" => "application/pdf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

fn emit_task(sink: &EventSink, state: &AppState, task_id: &str) -> AppResult<Task> {
    let task = state
        .db
        .get_task(task_id)?
        .ok_or_else(|| AppError::msg("任务不存在"))?;
    emit(sink, AgentEvent::TaskUpdated { task: task.clone() });
    Ok(task)
}

fn record_session_activity(
    sink: &EventSink,
    state: &AppState,
    session_id: &str,
) -> AppResult<Session> {
    state.db.touch_session(session_id)?;
    let session = state
        .db
        .get_session(session_id)?
        .ok_or_else(|| AppError::msg("会话不存在"))?;
    emit(
        sink,
        AgentEvent::SessionUpdated {
            session: session.clone(),
        },
    );
    Ok(session)
}

fn register_artifact(
    sink: &EventSink,
    state: &AppState,
    workspace: &mcp::WorkspaceDirs,
    session_id: &str,
    task_id: &str,
    raw_path: &str,
) {
    let result: AppResult<()> = (|| {
        let (canonical, relative) =
            mcp::resolve_existing(workspace, raw_path).map_err(AppError::msg)?;
        if !canonical.is_file() {
            return Ok(());
        }
        let metadata = std::fs::metadata(&canonical)?;
        let name = canonical
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
            .unwrap_or_else(|| relative.clone());
        let artifact = state.db.upsert_artifact(NewArtifact {
            session_id,
            task_id: Some(task_id),
            name: &name,
            path: &canonical.to_string_lossy(),
            relative_path: &relative,
            size: metadata.len() as i64,
            mime: mime_for_path(&canonical),
        })?;
        emit(sink, AgentEvent::ArtifactCreated { artifact });
        Ok(())
    })();
    if let Err(error) = result {
        eprintln!("[openwork] failed to register artifact: {error}");
    }
}

struct ToolOutcome {
    model_text: String,
    step_status: String,
    step_output: String,
}

impl ToolOutcome {
    fn success(model_text: String, step_output: String) -> Self {
        Self {
            model_text,
            step_status: "completed".to_string(),
            step_output,
        }
    }

    fn failed(model_text: String, step_status: &str) -> Self {
        Self {
            step_output: model_text.clone(),
            model_text,
            step_status: step_status.to_string(),
        }
    }
}

fn truncate_text(text: &str, max_chars: usize) -> String {
    truncate_chars(text, max_chars)
}

async fn run_terminal(
    sink: &EventSink,
    state: &AppState,
    workspace: &mcp::WorkspaceDirs,
    session_id: &str,
    task_id: &str,
    step_id: &str,
    raw_args: &Value,
) -> ToolOutcome {
    let command = raw_args
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if command.is_empty() {
        return ToolOutcome::failed("terminal_run 缺少 command 参数".to_string(), "failed");
    }
    let reason = raw_args
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let cwd_path = match mcp::load_roots(workspace)
        .map(|roots| roots[0].path.clone())
        .map_err(AppError::msg)
    {
        Ok(path) => path,
        Err(error) => return ToolOutcome::failed(error.to_string(), "failed"),
    };
    let Ok(cwd) = cwd_path.canonicalize() else {
        return ToolOutcome::failed("工作区目录不可用".to_string(), "failed");
    };
    let cwd_display = cwd.to_string_lossy().to_string();

    let mode = approval_mode(&state.db);
    let requires_approval = match mode {
        ApprovalMode::Ask => true,
        ApprovalMode::Auto => is_risky_command(&command),
        ApprovalMode::Full => false,
    };
    let approved = if requires_approval {
        let approval_id = new_id();
        let (sender, receiver) = tokio::sync::oneshot::channel::<bool>();
        {
            let mut guard = state.approvals.lock().unwrap_or_else(|e| e.into_inner());
            guard.insert(
                approval_id.clone(),
                PendingApproval {
                    task_id: task_id.to_string(),
                    sender,
                },
            );
        }

        let _ = state
            .db
            .set_step_status(step_id, TASK_WAITING_APPROVAL, None);
        let _ = state
            .db
            .set_task_status(task_id, TASK_WAITING_APPROVAL, None);
        let _ = emit_task(sink, state, task_id);
        emit(
            sink,
            AgentEvent::ApprovalRequested {
                approval_id: approval_id.clone(),
                session_id: session_id.to_string(),
                task_id: task_id.to_string(),
                step_id: step_id.to_string(),
                kind: "terminal".to_string(),
                command: command.clone(),
                cwd: cwd_display.clone(),
                reason,
                mcp_server: None,
                mcp_tool: None,
                mcp_arguments: None,
            },
        );

        let approved = match tokio::time::timeout(APPROVAL_TIMEOUT, receiver).await {
            Ok(Ok(true)) => true,
            _ => false,
        };
        if !approved {
            let mut guard = state.approvals.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(&approval_id);
        }
        emit(
            sink,
            AgentEvent::ApprovalResolved {
                approval_id,
                session_id: session_id.to_string(),
                task_id: task_id.to_string(),
                approved,
            },
        );
        approved
    } else {
        true
    };

    let audit_id = state
        .db
        .insert_audit(NewAudit {
            session_id,
            task_id: Some(task_id),
            tool: "terminal_run",
            command: &command,
            cwd: &cwd_display,
            decision: if approved { "allowed" } else { "denied" },
        })
        .unwrap_or_default();

    if !approved {
        let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
        let _ = state
            .db
            .set_step_status(step_id, "denied", Some("用户拒绝执行"));
        let _ = emit_task(sink, state, task_id);
        return ToolOutcome {
            model_text:
                "用户拒绝了这条命令的执行。不要重复同一命令；请说明情况，或改用不需要该命令的方案。"
                    .to_string(),
            step_status: "denied".to_string(),
            step_output: "用户拒绝执行".to_string(),
        };
    }

    let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
    let _ = state.db.set_step_status(step_id, "running", None);
    let _ = emit_task(sink, state, task_id);

    let started = Instant::now();
    let mut command_builder = if cfg!(target_os = "windows") {
        let mut cmd = Command::new("cmd");
        cmd.arg("/C").arg(&command);
        cmd
    } else {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        let mut cmd = Command::new(shell);
        cmd.arg("-c").arg(&command);
        cmd
    };
    command_builder
        .current_dir(&cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);

    let spawn_result = command_builder.spawn();
    let child = match spawn_result {
        Ok(child) => child,
        Err(error) => {
            let duration_ms = started.elapsed().as_millis() as i64;
            let message = format!("无法启动终端命令：{error}");
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    None,
                    duration_ms,
                    &truncate_chars(&message, 400),
                );
            }
            let _ = emit_task(sink, state, task_id);
            return ToolOutcome::failed(message, "failed");
        }
    };

    match tokio::time::timeout(TERMINAL_TIMEOUT, child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let duration_ms = started.elapsed().as_millis() as i64;
            let exit_code = output.status.code().map(|code| code as i64);
            let stdout = String::from_utf8_lossy(&output.stdout)
                .trim_end()
                .to_string();
            let stderr = String::from_utf8_lossy(&output.stderr)
                .trim_end()
                .to_string();
            let mut combined = String::new();
            if !stdout.is_empty() {
                combined.push_str(&stdout);
            }
            if !stderr.is_empty() {
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str("[stderr]\n");
                combined.push_str(&stderr);
            }
            if combined.trim().is_empty() {
                combined = "（命令没有输出）".to_string();
            }
            let code_label = match exit_code {
                Some(code) => code.to_string(),
                None => {
                    if output.status.success() {
                        "0".to_string()
                    } else {
                        "未知（被信号终止）".to_string()
                    }
                }
            };
            let step_output = truncate_text(&combined, STEP_OUTPUT_CHARS);
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    exit_code,
                    duration_ms,
                    &truncate_chars(&combined, 400),
                );
            }
            let _ = emit_task(sink, state, task_id);
            let success = output.status.success();
            let model_text = truncate_text(
                &format!("退出码：{code_label}（耗时 {duration_ms}ms）\n{combined}"),
                MODEL_TOOL_OUTPUT_CHARS,
            );
            if success {
                ToolOutcome::success(model_text, step_output)
            } else {
                ToolOutcome {
                    model_text,
                    step_status: "failed".to_string(),
                    step_output,
                }
            }
        }
        Ok(Err(error)) => {
            let duration_ms = started.elapsed().as_millis() as i64;
            let message = format!("终端命令执行失败：{error}");
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    None,
                    duration_ms,
                    &truncate_chars(&message, 400),
                );
            }
            let _ = emit_task(sink, state, task_id);
            ToolOutcome::failed(message, "failed")
        }
        Err(_) => {
            let duration_ms = started.elapsed().as_millis() as i64;
            let message = format!(
                "命令执行超时（{} 秒），进程已终止。",
                TERMINAL_TIMEOUT.as_secs()
            );
            if !audit_id.is_empty() {
                let _ = state
                    .db
                    .update_audit_result(&audit_id, None, duration_ms, &message);
            }
            let _ = emit_task(sink, state, task_id);
            ToolOutcome::failed(message, "failed")
        }
    }
}

struct ExternalToolRoute {
    exposed_name: String,
    server_id: String,
    server_name: String,
    original_name: String,
    approval_policy: String,
}

struct TaskTools {
    workspace: mcp::WorkspaceDirs,
    peer: rmcp::service::Peer<rmcp::RoleClient>,
    client: reqwest::Client,
    external: Vec<ExternalToolRoute>,
    skills: SkillRegistry,
    skill_tools_enabled: bool,
}

async fn run_web_search(
    client: &reqwest::Client,
    state: &AppState,
    args: &Value,
) -> ToolOutcome {
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if query.is_empty() {
        return ToolOutcome::failed("web_search 缺少 query 参数".to_string(), "failed");
    }
    match websearch::search(client, &state.db, query).await {
        Ok(text) => ToolOutcome::success(
            truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
            truncate_text(&text, STEP_OUTPUT_CHARS),
        ),
        Err(error) => ToolOutcome::failed(error, "failed"),
    }
}

async fn run_web_fetch(args: &Value) -> ToolOutcome {
    let url = args
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if url.is_empty() {
        return ToolOutcome::failed("web_fetch 缺少 url 参数".to_string(), "failed");
    }
    let format = match webfetch::Format::parse(args.get("format").and_then(Value::as_str)) {
        Ok(format) => format,
        Err(error) => return ToolOutcome::failed(error, "failed"),
    };
    let timeout = args.get("timeout").and_then(Value::as_u64);
    match webfetch::fetch(url, format, timeout).await {
        Ok(output) => {
            let text = if output.content.trim().is_empty() {
                "（网页没有可读的文本内容）".to_string()
            } else {
                output.content
            };
            ToolOutcome::success(
                truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                truncate_text(&text, STEP_OUTPUT_CHARS),
            )
        }
        Err(error) => ToolOutcome::failed(error, "failed"),
    }
}

fn is_web_tool(name: &str) -> bool {
    name == websearch::TOOL_NAME || name == webfetch::TOOL_NAME
}

async fn run_skill_read(skills: &SkillRegistry, args: &Value) -> ToolOutcome {
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if name.is_empty() {
        return ToolOutcome::failed("skill_read 缺少 name 参数".to_string(), "failed");
    }
    let file = args.get("file").and_then(Value::as_str);
    match skills.read(name, file).await {
        Ok(text) => ToolOutcome::success(
            truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
            truncate_text(&text, STEP_OUTPUT_CHARS),
        ),
        Err(error) => ToolOutcome::failed(error, "failed"),
    }
}

fn run_skill_list_files(skills: &SkillRegistry, args: &Value) -> ToolOutcome {
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if name.is_empty() {
        return ToolOutcome::failed(
            "skill_list_files 缺少 name 参数".to_string(),
            "failed",
        );
    }
    match skills.list_files(name) {
        Ok(text) => ToolOutcome::success(
            truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
            truncate_text(&text, STEP_OUTPUT_CHARS),
        ),
        Err(error) => ToolOutcome::failed(error, "failed"),
    }
}

async fn run_external_tool(
    sink: &EventSink,
    state: &AppState,
    route: &ExternalToolRoute,
    session_id: &str,
    task_id: &str,
    step_id: &str,
    raw_args: &Value,
) -> ToolOutcome {
    let args_preview = truncate_chars(
        &serde_json::to_string(raw_args).unwrap_or_else(|_| "{}".to_string()),
        2000,
    );
    let requires_approval = route.approval_policy != MCP_APPROVAL_AUTO;
    let approved = if requires_approval {
        let approval_id = new_id();
        let (sender, receiver) = tokio::sync::oneshot::channel::<bool>();
        {
            let mut guard = state.approvals.lock().unwrap_or_else(|e| e.into_inner());
            guard.insert(
                approval_id.clone(),
                PendingApproval {
                    task_id: task_id.to_string(),
                    sender,
                },
            );
        }
        let _ = state
            .db
            .set_step_status(step_id, TASK_WAITING_APPROVAL, None);
        let _ = state
            .db
            .set_task_status(task_id, TASK_WAITING_APPROVAL, None);
        let _ = emit_task(sink, state, task_id);
        emit(
            sink,
            AgentEvent::ApprovalRequested {
                approval_id: approval_id.clone(),
                session_id: session_id.to_string(),
                task_id: task_id.to_string(),
                step_id: step_id.to_string(),
                kind: "mcp".to_string(),
                command: route.original_name.clone(),
                cwd: route.server_name.clone(),
                reason: None,
                mcp_server: Some(route.server_name.clone()),
                mcp_tool: Some(route.original_name.clone()),
                mcp_arguments: Some(args_preview.clone()),
            },
        );
        let approved = match tokio::time::timeout(APPROVAL_TIMEOUT, receiver).await {
            Ok(Ok(true)) => true,
            _ => false,
        };
        if !approved {
            let mut guard = state.approvals.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(&approval_id);
        }
        emit(
            sink,
            AgentEvent::ApprovalResolved {
                approval_id,
                session_id: session_id.to_string(),
                task_id: task_id.to_string(),
                approved,
            },
        );
        approved
    } else {
        true
    };

    let command_summary = format!(
        "{}/{} {}",
        route.server_name,
        route.original_name,
        truncate_chars(&args_preview, 400)
    );
    let audit_id = state
        .db
        .insert_audit(NewAudit {
            session_id,
            task_id: Some(task_id),
            tool: "mcp",
            command: &command_summary,
            cwd: &route.server_name,
            decision: if approved { "allowed" } else { "denied" },
        })
        .unwrap_or_default();

    if !approved {
        let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
        let _ = state
            .db
            .set_step_status(step_id, "denied", Some("用户拒绝执行"));
        let _ = emit_task(sink, state, task_id);
        return ToolOutcome {
            model_text:
                "用户拒绝了这次 MCP 工具调用。不要重复同一调用；请说明情况，或改用不需要该工具的方案。"
                    .to_string(),
            step_status: "denied".to_string(),
            step_output: "用户拒绝执行".to_string(),
        };
    }

    let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
    let _ = state.db.set_step_status(step_id, "running", None);
    let _ = emit_task(sink, state, task_id);

    let started = Instant::now();
    let result = state
        .mcp_servers
        .call_tool(&route.server_id, &route.original_name, raw_args)
        .await;
    let duration_ms = started.elapsed().as_millis() as i64;

    let outcome = match result {
        Ok((text, false)) => {
            let text = if text.trim().is_empty() {
                "（工具没有返回文本内容）".to_string()
            } else {
                text
            };
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    None,
                    duration_ms,
                    &truncate_chars(&text, 400),
                );
            }
            ToolOutcome::success(
                truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                truncate_text(&text, STEP_OUTPUT_CHARS),
            )
        }
        Ok((text, true)) => {
            let message = if text.trim().is_empty() {
                format!("{} 执行失败", route.original_name)
            } else {
                text
            };
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    None,
                    duration_ms,
                    &truncate_chars(&message, 400),
                );
            }
            ToolOutcome::failed(
                truncate_text(&format!("工具执行失败：{message}"), MODEL_TOOL_OUTPUT_CHARS),
                "failed",
            )
        }
        Err(error) => {
            let message = error.to_string();
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    None,
                    duration_ms,
                    &truncate_chars(&message, 400),
                );
            }
            ToolOutcome::failed(truncate_text(&message, MODEL_TOOL_OUTPUT_CHARS), "failed")
        }
    };
    let _ = emit_task(sink, state, task_id);
    outcome
}

async fn execute_tool(
    sink: &EventSink,
    state: &AppState,
    tools: &TaskTools,
    session_id: &str,
    task_id: &str,
    call: &ToolCall,
) -> ToolOutcome {
    let parsed_args = serde_json::from_str::<Value>(&call.arguments).unwrap_or_else(|_| json!({}));
    let detail = if parsed_args.is_object() {
        parsed_args.clone()
    } else {
        json!({ "raw": call.arguments })
    };
    let step = match state.db.add_step(NewStep {
        task_id,
        session_id,
        kind: "tool",
        name: &call.name,
        status: "running",
        detail: Some(&detail),
        output: None,
    }) {
        Ok(step) => step,
        Err(error) => {
            return ToolOutcome::failed(format!("无法记录工具步骤：{error}"), "failed");
        }
    };
    let _ = emit_task(sink, state, task_id);

    let outcome = match call.name.as_str() {
        "terminal_run" => {
            run_terminal(
                sink,
                state,
                &tools.workspace,
                session_id,
                task_id,
                &step.id,
                &parsed_args,
            )
            .await
        }
        "web_search" => run_web_search(&tools.client, state, &parsed_args).await,
        "web_fetch" => run_web_fetch(&parsed_args).await,
        SKILL_TOOL_READ => run_skill_read(&tools.skills, &parsed_args).await,
        SKILL_TOOL_LIST_FILES => run_skill_list_files(&tools.skills, &parsed_args),
        "file_list" | "file_read" | "file_write" => {
            match mcp::call_tool(&tools.peer, &call.name, &parsed_args).await {
                Ok((text, false)) => {
                    if call.name == "file_write"
                        && let Some(path) = parsed_args.get("path").and_then(Value::as_str)
                    {
                        register_artifact(sink, state, &tools.workspace, session_id, task_id, path);
                    }
                    let output = truncate_text(&text, STEP_OUTPUT_CHARS);
                    ToolOutcome::success(truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS), output)
                }
                Ok((text, true)) => {
                    let message = if text.trim().is_empty() {
                        format!("{} 执行失败", call.name)
                    } else {
                        text
                    };
                    ToolOutcome::failed(
                        truncate_text(&format!("工具执行失败：{message}"), MODEL_TOOL_OUTPUT_CHARS),
                        "failed",
                    )
                }
                Err(error) => ToolOutcome::failed(
                    truncate_text(&error.to_string(), MODEL_TOOL_OUTPUT_CHARS),
                    "failed",
                ),
            }
        }
        other => {
            if let Some(route) = tools
                .external
                .iter()
                .find(|route| route.exposed_name == other)
            {
                run_external_tool(
                    sink,
                    state,
                    route,
                    session_id,
                    task_id,
                    &step.id,
                    &parsed_args,
                )
                .await
            } else {
                ToolOutcome::failed(format!("未知工具：{other}"), "failed")
            }
        }
    };

    let _ = state
        .db
        .set_step_status(&step.id, &outcome.step_status, Some(&outcome.step_output));
    let _ = emit_task(sink, state, task_id);
    outcome
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunOutcome {
    Completed,
    Cancelled,
}

async fn wait_cancelled(receiver: &mut watch::Receiver<bool>) {
    while !*receiver.borrow() {
        if receiver.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

async fn run_task_inner(
    sink: &EventSink,
    state: &AppState,
    session_id: &str,
    task_id: &str,
    mut cancel_rx: watch::Receiver<bool>,
) -> AppResult<RunOutcome> {
    let mut provider = provider_config(&state.db)?;
    provider.session_id = session_id.to_string();
    let _ = state.db.set_task_model(task_id, &provider.model_display_name);
    let mut total_input_tokens: i64 = 0;
    let mut total_output_tokens: i64 = 0;
    let mut total_cached_tokens: i64 = 0;
    let mut total_reasoning_tokens: i64 = 0;
    let mut total_generation_ms: i64 = 0;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .build()?;
    let session = state
        .db
        .get_session(session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let roots = session_workspace_roots(&state.db, &session)?;
    let task_workspace: mcp::WorkspaceDirs = Arc::new(RwLock::new(roots.clone()));
    let skill_catalogs = skills::load_catalogs(&state.skills_root, &roots);
    let task_mcp = mcp::start_builtin_mcp(task_workspace.clone(), skill_catalogs.clone()).await?;

    let connected = state.mcp_servers.snapshot_for_task().await;
    let mut skill_registry = SkillRegistry::new(skill_catalogs, &state.db);
    let mut external_routes: Vec<ExternalToolRoute> = Vec::new();
    let mut external_payload: Vec<Value> = Vec::new();
    for server in &connected {
        skill_registry
            .add_external_peer(&server.server_id, &server.name, server.peer.clone())
            .await;
        for tool in &server.tools {
            if external_routes.len() >= MAX_EXTERNAL_TOOLS {
                break;
            }
            let original_name = tool.name.to_string();
            if server.disabled_tools.contains(&original_name) {
                continue;
            }
            let exposed_name =
                mcp_manager::exposed_tool_name(&server.server_id, &server.name, &original_name);
            if external_routes
                .iter()
                .any(|route| route.exposed_name == exposed_name)
            {
                continue;
            }
            external_payload.push(json!({
                "type": "function",
                "function": {
                    "name": exposed_name,
                    "description": mcp_manager::sanitize_tool_description(
                        tool.description.as_deref().unwrap_or("")
                    ),
                    "parameters": mcp_manager::sanitize_tool_schema(tool.input_schema.as_ref()),
                }
            }));
            external_routes.push(ExternalToolRoute {
                exposed_name,
                server_id: server.server_id.clone(),
                server_name: server.name.clone(),
                original_name,
                approval_policy: server.approval_policy.clone(),
            });
        }
    }
    let skill_prompt = skill_registry.system_prompt_section();
    let skill_tools_enabled = skill_prompt.is_some();

    let tools = TaskTools {
        workspace: task_workspace,
        peer: task_mcp,
        client: client.clone(),
        external: external_routes,
        skills: skill_registry,
        skill_tools_enabled,
    };
    let web_search_enabled = websearch::enabled(&state.db);
    let mut tools_payload: Vec<Value> = Vec::new();
    if !(roots.is_empty() && !web_search_enabled) {
        let all_tools = tools
            .peer
            .list_all_tools()
            .await
            .map_err(|error| AppError::msg(format!("读取内置工具失败：{error}")))?;
        let visible_tools: Vec<_> = all_tools
            .into_iter()
            .filter(|tool| {
                if is_web_tool(tool.name.as_ref()) {
                    web_search_enabled
                } else {
                    !roots.is_empty()
                }
            })
            .collect();
        if !visible_tools.is_empty() {
            tools_payload.extend(openai_tools(&visible_tools));
        }
    }
    tools_payload.extend(external_payload);
    if tools.skill_tools_enabled {
        tools_payload.extend(skills::skill_tool_definitions());
    }
    let base_prompt = system_prompt(
        &roots,
        approval_mode(&state.db),
        web_search_enabled,
        skill_prompt.as_deref(),
    );
    let prompt = match session
        .context_summary
        .as_deref()
        .map(str::trim)
        .filter(|summary| !summary.is_empty())
    {
        Some(summary) => format!("{base_prompt}\n\n## 此前对话摘要\n{summary}"),
        None => base_prompt,
    };
    let context_cutoff_seq = session.context_cutoff_seq;
    let max_rounds = max_iterations(&state.db);

    for _round in 0..max_rounds {
        if *cancel_rx.borrow() {
            return Ok(RunOutcome::Cancelled);
        }
        let mut history = state.db.list_messages(session_id)?;
        if context_cutoff_seq > 0 {
            history.retain(|message| message.seq > context_cutoff_seq);
        }
        let llm_messages = build_llm_history(&history, &prompt);
        let message_id = new_id();
        let streamed = Arc::new(Mutex::new(String::new()));
        let streamed_delta = streamed.clone();
        let delta_app = sink.clone();
        let delta_session = session_id.to_string();
        let delta_task = task_id.to_string();
        let delta_message = message_id.clone();
        let request_started = Instant::now();
        let outcome = tokio::select! {
            biased;
            _ = wait_cancelled(&mut cancel_rx) => {
                let partial = streamed
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if !partial.trim().is_empty()
                    && let Ok(message) = state.db.insert_message(NewMessage {
                        session_id,
                        task_id: Some(task_id),
                        role: "assistant",
                        content: &partial,
                        tool_calls: None,
                        tool_call_id: None,
                        name: None,
                    })
                {
                    emit(sink, AgentEvent::MessageCreated { message });
                }
                return Ok(RunOutcome::Cancelled);
            }
            result = llm::stream_chat(
                &client,
                &provider,
                &llm_messages,
                &tools_payload,
                move |delta| {
                    streamed_delta
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_str(delta);
                    emit(
                        &delta_app,
                        AgentEvent::AssistantDelta {
                            session_id: delta_session.clone(),
                            task_id: delta_task.clone(),
                            message_id: delta_message.clone(),
                            delta: delta.to_string(),
                        },
                    );
                },
            ) => result?,
        };
        total_input_tokens += outcome.input_tokens.unwrap_or(0) as i64;
        total_output_tokens += outcome.output_token_count() as i64;
        total_cached_tokens += outcome.cached_tokens.unwrap_or(0) as i64;
        total_reasoning_tokens += outcome.reasoning_tokens.unwrap_or(0) as i64;
        total_generation_ms += request_started.elapsed().as_millis().max(1) as i64;
        let _ = state.db.set_task_usage(
            task_id,
            total_input_tokens,
            total_output_tokens,
            total_cached_tokens,
            total_reasoning_tokens,
            total_generation_ms,
        );

        if outcome.content.trim().is_empty() && outcome.tool_calls.is_empty() {
            return Err(AppError::msg("模型返回了空响应，请检查模型配置或稍后重试"));
        }

        if outcome.tool_calls.is_empty() {
            let message = state.db.insert_message(NewMessage {
                session_id,
                task_id: Some(task_id),
                role: "assistant",
                content: &outcome.content,
                tool_calls: None,
                tool_call_id: None,
                name: None,
            })?;
            emit(sink, AgentEvent::MessageCreated { message });
            let _ = record_session_activity(sink, state, session_id);
            let task = state.db.set_task_status(task_id, TASK_COMPLETED, None)?;
            emit(sink, AgentEvent::TaskUpdated { task: task.clone() });
            emit(
                sink,
                AgentEvent::RunFinished {
                    session_id: session_id.to_string(),
                    task_id: task_id.to_string(),
                    status: TASK_COMPLETED.to_string(),
                    error: None,
                },
            );
            return Ok(RunOutcome::Completed);
        }

        let stored_calls: Vec<Value> = outcome
            .tool_calls
            .iter()
            .map(|call| {
                json!({
                    "id": call.id,
                    "type": "function",
                    "function": { "name": call.name, "arguments": call.arguments }
                })
            })
            .collect();
        let tool_calls_value = Value::Array(stored_calls);
        let assistant_message = state.db.insert_message(NewMessage {
            session_id,
            task_id: Some(task_id),
            role: "assistant",
            content: &outcome.content,
            tool_calls: Some(&tool_calls_value),
            tool_call_id: None,
            name: None,
        })?;
        emit(
            sink,
            AgentEvent::MessageCreated {
                message: assistant_message,
            },
        );

        for call in &outcome.tool_calls {
            if *cancel_rx.borrow() {
                return Ok(RunOutcome::Cancelled);
            }
            let tool_outcome = tokio::select! {
                biased;
                _ = wait_cancelled(&mut cancel_rx) => return Ok(RunOutcome::Cancelled),
                outcome = execute_tool(sink, state, &tools, session_id, task_id, call) => outcome,
            };
            let tool_message = state.db.insert_message(NewMessage {
                session_id,
                task_id: Some(task_id),
                role: "tool",
                content: &tool_outcome.model_text,
                tool_calls: None,
                tool_call_id: Some(&call.id),
                name: Some(&call.name),
            })?;
            emit(
                sink,
                AgentEvent::MessageCreated {
                    message: tool_message,
                },
            );
        }
    }

    Err(AppError::msg(format!(
        "已达到单次任务的最大工具轮次（{max_rounds}），任务已停止。可以发送“继续”让 Agent 接着做。"
    )))
}

pub async fn run_task(sink: EventSink, state: AppState, session_id: String, task_id: String) {
    let cancel_rx = state.register_cancel(&task_id);
    let result = run_task_inner(&sink, &state, &session_id, &task_id, cancel_rx).await;
    state.unregister_cancel(&task_id);
    match result {
        Ok(RunOutcome::Completed) => {}
        Ok(RunOutcome::Cancelled) => {
            let approval_ids = state.take_approvals_for_task(&task_id);
            for approval_id in approval_ids {
                emit(
                    &sink,
                    AgentEvent::ApprovalResolved {
                        approval_id,
                        session_id: session_id.clone(),
                        task_id: task_id.clone(),
                        approved: false,
                    },
                );
            }
            if let Ok(Some(task)) = state.db.get_task(&task_id) {
                for step in task
                    .steps
                    .iter()
                    .filter(|step| step.status == TASK_RUNNING || step.status == TASK_WAITING_APPROVAL)
                {
                    let _ = state
                        .db
                        .set_step_status(&step.id, TASK_CANCELLED, Some("已被用户中断"));
                }
            }
            if let Ok(task) = state.db.set_task_status(&task_id, TASK_CANCELLED, None) {
                emit(&sink, AgentEvent::TaskUpdated { task: task.clone() });
            }
            let _ = record_session_activity(&sink, &state, &session_id);
            emit(
                &sink,
                AgentEvent::RunFinished {
                    session_id,
                    task_id,
                    status: TASK_CANCELLED.to_string(),
                    error: None,
                },
            );
        }
        Err(error) => {
            let message = error.to_string();
            state.cancel_approvals_for_task(&task_id);
            let task = state
                .db
                .set_task_status(&task_id, TASK_FAILED, Some(&message));
            if let Ok(task) = task {
                emit(&sink, AgentEvent::TaskUpdated { task: task.clone() });
            }
            let _ = record_session_activity(&sink, &state, &session_id);
            emit(
                &sink,
                AgentEvent::RunFinished {
                    session_id,
                    task_id,
                    status: TASK_FAILED.to_string(),
                    error: Some(message),
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(role: &str, content: &str) -> Message {
        Message {
            seq: 0,
            id: new_id(),
            session_id: "s".to_string(),
            task_id: None,
            role: role.to_string(),
            content: content.to_string(),
            tool_calls: None,
            tool_call_id: None,
            name: None,
            created_at: now_iso(),
        }
    }

    #[test]
    fn history_synthesizes_missing_tool_results() {
        let mut assistant = message("assistant", "我先查一下");
        assistant.tool_calls = Some(json!([
            {"id":"call_1","type":"function","function":{"name":"file_write","arguments":"{}"}},
            {"id":"call_2","type":"function","function":{"name":"file_read","arguments":"{}"}}
        ]));
        let mut tool = message("tool", "已写入 a.md");
        tool.tool_call_id = Some("call_1".to_string());
        tool.name = Some("file_write".to_string());

        let history = vec![
            message("user", "生成文件"),
            assistant,
            tool,
            message("user", "继续"),
        ];
        let built = build_llm_history(&history, "sys");
        let roles: Vec<&str> = built
            .iter()
            .map(|item| item["role"].as_str().unwrap())
            .collect();
        assert_eq!(
            roles,
            vec!["system", "user", "assistant", "tool", "tool", "user"]
        );
        assert_eq!(built[3]["tool_call_id"], "call_1");
        assert_eq!(built[4]["tool_call_id"], "call_2");
        assert!(built[4]["content"].as_str().unwrap().contains("中断"));
    }

    #[test]
    fn history_skips_stray_tool_messages_and_handles_empty_content() {
        let assistant = message("assistant", "   ");
        let mut tool = message("tool", "orphan");
        tool.tool_call_id = Some("missing".to_string());
        let history = vec![message("user", "hi"), tool, assistant];
        let built = build_llm_history(&history, "sys");
        assert_eq!(built.len(), 3);
        assert_eq!(built[2]["role"], "assistant");
        assert_eq!(built[2]["content"], "   ");
    }

    // ---------- end-to-end agent tests with a mock OpenAI-compatible server ----------

    use crate::db::Db;
    use crate::mcp;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Mutex, RwLock};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::sync::mpsc;

    struct MockLlm {
        base_url: String,
        captured: Arc<Mutex<Vec<Value>>>,
        _server: tokio::task::JoinHandle<()>,
    }

    async fn spawn_mock_llm(scripts: Vec<String>) -> MockLlm {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let sink = captured.clone();
        let server = tokio::spawn(async move {
            for body in scripts {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf: Vec<u8> = Vec::new();
                let mut header_end: Option<usize> = None;
                let mut content_length = 0usize;
                let mut tmp = [0u8; 8192];
                loop {
                    let n =
                        match tokio::time::timeout(Duration::from_secs(5), socket.read(&mut tmp))
                            .await
                        {
                            Ok(Ok(n)) => n,
                            _ => break,
                        };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none()
                        && let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let headers = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
                        for line in headers.lines() {
                            if let Some(value) = line.strip_prefix("content-length:") {
                                content_length = value.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(end) = header_end
                        && buf.len() >= end + content_length
                    {
                        break;
                    }
                }
                if let Some(end) = header_end {
                    let body_end = (end + content_length).min(buf.len());
                    if let Ok(value) = serde_json::from_slice::<Value>(&buf[end..body_end]) {
                        sink.lock().unwrap().push(value);
                    }
                }
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        MockLlm {
            base_url: format!("http://{addr}/v1"),
            captured,
            _server: server,
        }
    }

    fn sse(chunks: &[Value]) -> String {
        let mut out = String::new();
        for chunk in chunks {
            out.push_str("data: ");
            out.push_str(&chunk.to_string());
            out.push_str("\n\n");
        }
        out.push_str("data: [DONE]\n\n");
        out
    }

    fn tool_call_stream(content: &str, call_id: &str, name: &str, arguments: &str) -> String {
        let chars: Vec<char> = arguments.chars().collect();
        let mid = chars.len() / 2;
        let first: String = chars[..mid].iter().collect();
        let rest: String = chars[mid..].iter().collect();
        let mut chunks = Vec::new();
        if !content.is_empty() {
            chunks.push(json!({"choices": [{"delta": {"content": content}}]}));
        }
        chunks.push(json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": call_id, "function": {"name": name, "arguments": first}}]}}]}));
        chunks.push(json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": rest}}]}}]}));
        chunks.push(json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]}));
        sse(&chunks)
    }

    fn final_stream(text: &str) -> String {
        sse(&[
            json!({"choices": [{"delta": {"content": text}}]}),
            json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
        ])
    }

    struct TestEnv {
        state: AppState,
        db: Db,
        ws: PathBuf,
        workspace_id: String,
        llm: MockLlm,
    }

    async fn setup_env(scripts: Vec<String>) -> TestEnv {
        let ws = std::env::temp_dir().join(format!("openwork-agent-test-{}", new_id()));
        std::fs::create_dir_all(&ws).unwrap();
        let ws = ws.canonicalize().unwrap();
        let db = Db::open_in_memory().unwrap();
        let llm = spawn_mock_llm(scripts).await;
        db.set_setting("provider_base_url", &llm.base_url).unwrap();
        db.set_setting("provider_model", "mock-model").unwrap();
        db.set_setting("provider_api_key", "sk-test").unwrap();
        db.set_setting("max_iterations", "6").unwrap();
        let workspace = Arc::new(RwLock::new(vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: ws.clone(),
        }]));
        let skills_root = std::env::temp_dir().join(format!("openwork-skills-{}", new_id()));
        std::fs::create_dir_all(&skills_root).unwrap();
        let skill_catalogs = skills::load_catalogs(&skills_root, &[]);
        let mcp_peer = mcp::start_builtin_mcp(workspace.clone(), skill_catalogs)
            .await
            .unwrap();
        let created = db
            .create_workspace("测试工作区", &[ws.to_string_lossy().to_string()], "folder", "#1b5c4b")
            .unwrap();
        let state = AppState {
            db: db.clone(),
            workspace,
            mcp: mcp_peer,
            mcp_servers: mcp_manager::McpManager::new(),
            skills_root,
            approvals: Arc::new(Mutex::new(HashMap::new())),
            cancels: Arc::new(Mutex::new(HashMap::new())),
            terminals: crate::terminal::TerminalManager::default(),
        };
        TestEnv {
            state,
            db,
            ws,
            workspace_id: created.id,
            llm,
        }
    }

    fn seed_session(env: &TestEnv, prompt: &str) -> (Session, Task) {
        let session = env
            .db
            .create_session("新对话", Some(&env.workspace_id))
            .unwrap();
        env.db
            .insert_message(NewMessage {
                session_id: &session.id,
                task_id: None,
                role: "user",
                content: prompt,
                tool_calls: None,
                tool_call_id: None,
                name: None,
            })
            .unwrap();
        let task = env.db.create_task(&session.id, prompt).unwrap();
        (session, task)
    }

    fn collecting_sink() -> (EventSink, Arc<Mutex<Vec<Value>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink_events = events.clone();
        let sink: EventSink = Arc::new(move |event| {
            sink_events
                .lock()
                .unwrap()
                .push(serde_json::to_value(event).unwrap());
        });
        (sink, events)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_without_workspace_replies_without_tools() {
        let env = setup_env(vec![final_stream("你好，我是 OpenWork。")]).await;
        let session = env.db.create_session("新对话", None).unwrap();
        env.db
            .insert_message(NewMessage {
                session_id: &session.id,
                task_id: None,
                role: "user",
                content: "你好",
                tool_calls: None,
                tool_call_id: None,
                name: None,
            })
            .unwrap();
        let task = env.db.create_task(&session.id, "你好").unwrap();
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].get("tools").is_none());
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("未指定工作区"));

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_uses_compressed_context_summary() {
        let env = setup_env(vec![final_stream("收到。")]).await;
        let (session, task) = seed_session(&env, "旧问题");
        env.db
            .insert_message(NewMessage {
                session_id: &session.id,
                task_id: None,
                role: "user",
                content: "新问题",
                tool_calls: None,
                tool_call_id: None,
                name: None,
            })
            .unwrap();
        env.db
            .set_session_context(&session.id, "旧对话摘要", 1)
            .unwrap();
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let messages = requests[0]["messages"].as_array().unwrap();
        let system = messages[0]["content"].as_str().unwrap();
        assert!(system.contains("旧对话摘要"));
        assert!(
            messages
                .iter()
                .any(|message| message["role"] == "user" && message["content"] == "新问题")
        );
        assert!(
            messages
                .iter()
                .all(|message| message["content"].as_str() != Some("旧问题"))
        );

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn web_search_tool_is_offered_without_workspace_when_enabled() {
        let env = setup_env(vec![final_stream("已查询。")]).await;
        env.db.set_setting("web_search_enabled", "true").unwrap();
        let session = env.db.create_session("新对话", None).unwrap();
        env.db
            .insert_message(NewMessage {
                session_id: &session.id,
                task_id: None,
                role: "user",
                content: "今天有什么新闻",
                tool_calls: None,
                tool_call_id: None,
                name: None,
            })
            .unwrap();
        let task = env.db.create_task(&session.id, "今天有什么新闻").unwrap();
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let tool_names: Vec<&str> = requests[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect();
        assert_eq!(tool_names, vec!["web_fetch", "web_search"]);
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("未指定工作区"));
        assert!(system.contains("web_search"));
        assert!(system.contains("web_fetch"));
        assert!(system.contains("当前日期"));

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_runs_file_tool_loop_end_to_end() {
        let args = json!({
            "path": "周报.md",
            "content": "# 周报\n本周完成了 OpenWork 桌面端骨架。"
        })
        .to_string();
        let env = setup_env(vec![
            tool_call_stream("好，我来写。", "call_write", "file_write", &args),
            final_stream("周报已生成，已保存为 `周报.md`。"),
        ])
        .await;
        let (session, task) = seed_session(&env, "帮我写周报");
        let (sink, events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(
            saved.status, TASK_COMPLETED,
            "task error: {:?}",
            saved.error
        );
        assert_eq!(saved.steps.len(), 1);
        assert_eq!(saved.steps[0].name, "file_write");
        assert_eq!(saved.steps[0].status, "completed");
        assert_eq!(saved.model.as_deref(), Some("mock-model"));
        assert!(saved.output_tokens > 0);
        assert!(saved.generation_ms > 0);

        let content = std::fs::read_to_string(env.ws.join("周报.md")).unwrap();
        assert_eq!(content, "# 周报\n本周完成了 OpenWork 桌面端骨架。");

        let artifacts = env.db.list_artifacts(&session.id).unwrap();
        assert_eq!(artifacts.len(), 1);
        assert_eq!(artifacts[0].relative_path, "周报.md");

        let messages = env.db.list_messages(&session.id).unwrap();
        let roles: Vec<&str> = messages.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, vec!["user", "assistant", "tool", "assistant"]);
        assert!(messages[1].tool_calls.is_some());
        assert!(messages[2].content.contains("已写入"));
        assert!(messages[3].content.contains("周报已生成"));

        let requests = env.llm.captured.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["model"], "mock-model");
        let tool_names: Vec<&str> = requests[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect();
        assert!(tool_names.contains(&"file_write"));
        assert!(tool_names.contains(&"terminal_run"));
        assert!(!tool_names.contains(&"web_search"));
        assert!(!tool_names.contains(&"web_fetch"));
        let second_messages = requests[1]["messages"].as_array().unwrap();
        assert!(second_messages.iter().any(|message| {
            message["role"] == "tool"
                && message["tool_call_id"] == "call_write"
                && message["content"].as_str().unwrap_or("").contains("已写入")
        }));

        let events = events.lock().unwrap().clone();
        let types: Vec<&str> = events
            .iter()
            .filter_map(|event| event["type"].as_str())
            .collect();
        assert!(types.contains(&"assistantDelta"));
        assert!(types.contains(&"artifactCreated"));
        let finished = events
            .iter()
            .find(|event| event["type"] == "runFinished")
            .unwrap();
        assert_eq!(finished["status"], "completed");

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    async fn start_terminal_flow(
        env: &TestEnv,
    ) -> (
        tokio::task::JoinHandle<()>,
        mpsc::UnboundedReceiver<Value>,
        Arc<Mutex<Vec<Value>>>,
    ) {
        let (session, task) = seed_session(env, "运行脚本");
        let events = Arc::new(Mutex::new(Vec::new()));
        let events_sink = events.clone();
        let (tx, rx) = mpsc::unbounded_channel::<Value>();
        let sink: EventSink = Arc::new(move |event| {
            let value = serde_json::to_value(event).unwrap();
            if value["type"] == "approvalRequested" {
                let _ = tx.send(value.clone());
            }
            events_sink.lock().unwrap().push(value);
        });
        let handle = tokio::spawn(run_task(
            sink,
            env.state.clone(),
            session.id.clone(),
            task.id.clone(),
        ));
        (handle, rx, events)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn terminal_requires_approval_and_runs_when_allowed() {
        let args = json!({
            "command": "printf approved-output > approved.txt",
            "reason": "验证审批流程"
        })
        .to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_term", "terminal_run", &args),
            final_stream("命令已执行完成。"),
        ])
        .await;
        let (handle, mut rx, events) = start_terminal_flow(&env).await;
        let session = env.db.list_sessions().unwrap().remove(0);

        let request = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("approval request timed out")
            .expect("approval channel closed");
        assert_eq!(request["type"], "approvalRequested");
        assert_eq!(request["command"], "printf approved-output > approved.txt");
        assert_eq!(request["reason"], "验证审批流程");
        assert_eq!(request["cwd"].as_str().unwrap(), env.ws.to_string_lossy());

        let waiting = env.db.list_tasks(&session.id).unwrap().remove(0);
        assert_eq!(waiting.status, TASK_WAITING_APPROVAL);
        assert!(
            !env.ws.join("approved.txt").exists(),
            "command must not run before approval"
        );

        let approval_id = request["approvalId"].as_str().unwrap();
        env.state.respond_approval(approval_id, true).unwrap();
        tokio::time::timeout(Duration::from_secs(15), handle)
            .await
            .expect("agent run timed out")
            .unwrap();

        let saved = env.db.get_task(&waiting.id).unwrap().unwrap();
        assert_eq!(
            saved.status, TASK_COMPLETED,
            "task error: {:?}",
            saved.error
        );
        assert_eq!(
            std::fs::read_to_string(env.ws.join("approved.txt")).unwrap(),
            "approved-output"
        );
        assert_eq!(saved.steps[0].name, "terminal_run");
        assert_eq!(saved.steps[0].status, "completed");

        let audit = env.db.list_audit(&session.id, 10).unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].decision, "allowed");
        assert_eq!(audit[0].exit_code, Some(0));
        assert!(audit[0].duration_ms.is_some());
        assert!(
            audit[0]
                .output_preview
                .as_deref()
                .unwrap_or("")
                .contains("没有输出")
        );

        let events = events.lock().unwrap().clone();
        assert!(
            events
                .iter()
                .any(|event| event["type"] == "approvalResolved" && event["approved"] == true)
        );

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn terminal_denied_does_not_run_and_is_audited() {
        let args = json!({"command": "printf nope > denied.txt"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_term", "terminal_run", &args),
            final_stream("好的，已按你的要求取消执行。"),
        ])
        .await;
        let (handle, mut rx, events) = start_terminal_flow(&env).await;
        let session = env.db.list_sessions().unwrap().remove(0);

        let request = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("approval request timed out")
            .expect("approval channel closed");
        let approval_id = request["approvalId"].as_str().unwrap();
        env.state.respond_approval(approval_id, false).unwrap();
        tokio::time::timeout(Duration::from_secs(15), handle)
            .await
            .expect("agent run timed out")
            .unwrap();

        let task = env.db.list_tasks(&session.id).unwrap().remove(0);
        assert_eq!(task.status, TASK_COMPLETED, "task error: {:?}", task.error);
        assert!(
            !env.ws.join("denied.txt").exists(),
            "denied command must not run"
        );
        assert_eq!(task.steps[0].status, "denied");

        let audit = env.db.list_audit(&session.id, 10).unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].decision, "denied");
        assert_eq!(audit[0].exit_code, None);

        let messages = env.db.list_messages(&session.id).unwrap();
        let last = messages.last().unwrap();
        assert_eq!(last.role, "assistant");
        assert!(last.content.contains("取消"));

        let events = events.lock().unwrap().clone();
        assert!(
            events
                .iter()
                .any(|event| event["type"] == "approvalResolved" && event["approved"] == false)
        );

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancelling_task_resolves_approval_and_marks_cancelled() {
        let args = json!({"command": "printf nope > cancelled.txt"}).to_string();
        let env = setup_env(vec![tool_call_stream("", "call_term", "terminal_run", &args)]).await;
        let (handle, mut rx, events) = start_terminal_flow(&env).await;

        let request = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("approval request timed out")
            .expect("approval channel closed");
        let task_id = request["taskId"].as_str().unwrap().to_string();

        assert!(env.state.cancel_task(&task_id));
        tokio::time::timeout(Duration::from_secs(15), handle)
            .await
            .expect("agent run timed out")
            .unwrap();

        let saved = env.db.get_task(&task_id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_CANCELLED);
        assert!(saved.steps.iter().all(|step| step.status == TASK_CANCELLED));
        assert!(!env.ws.join("cancelled.txt").exists());
        assert!(env.state.approvals.lock().unwrap().is_empty());

        let events = events.lock().unwrap().clone();
        assert!(
            events
                .iter()
                .any(|event| event["type"] == "approvalResolved" && event["approved"] == false)
        );
        assert!(
            events
                .iter()
                .any(|event| event["type"] == "runFinished" && event["status"] == "cancelled")
        );
        assert!(!env.state.cancel_task(&task_id));

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[test]
    fn approval_mode_parsing_and_risky_detection() {
        assert_eq!(ApprovalMode::parse("auto"), ApprovalMode::Auto);
        assert_eq!(ApprovalMode::parse("full"), ApprovalMode::Full);
        assert_eq!(ApprovalMode::parse("anything"), ApprovalMode::Ask);

        assert!(!is_risky_command("python3 scripts/report.py"));
        assert!(is_risky_command("rm -rf build"));
        assert!(is_risky_command("curl https://example.com"));
        assert!(is_risky_command("cat ~/.ssh/id_rsa"));
        assert!(is_risky_command("cp a /etc/hosts"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn full_mode_runs_terminal_without_approval() {
        let args = json!({"command": "printf full > full.txt"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_term", "terminal_run", &args),
            final_stream("命令已执行完成。"),
        ])
        .await;
        env.db.set_setting("approval_mode", "full").unwrap();
        let (session, task) = seed_session(&env, "运行脚本");
        let (sink, events) = collecting_sink();
        tokio::time::timeout(
            Duration::from_secs(15),
            run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()),
        )
        .await
        .expect("agent run timed out");

        assert_eq!(
            std::fs::read_to_string(env.ws.join("full.txt")).unwrap(),
            "full"
        );
        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let audit = env.db.list_audit(&session.id, 10).unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].decision, "allowed");
        assert!(
            !events
                .lock()
                .unwrap()
                .iter()
                .any(|event| event["type"] == "approvalRequested")
        );
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn auto_mode_skips_safe_command() {
        let args = json!({"command": "printf auto > auto.txt"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_term", "terminal_run", &args),
            final_stream("命令已执行完成。"),
        ])
        .await;
        env.db.set_setting("approval_mode", "auto").unwrap();
        let (session, task) = seed_session(&env, "运行脚本");
        let (sink, events) = collecting_sink();
        tokio::time::timeout(
            Duration::from_secs(15),
            run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()),
        )
        .await
        .expect("agent run timed out");

        assert_eq!(
            std::fs::read_to_string(env.ws.join("auto.txt")).unwrap(),
            "auto"
        );
        assert!(
            !events
                .lock()
                .unwrap()
                .iter()
                .any(|event| event["type"] == "approvalRequested")
        );
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn auto_mode_asks_for_risky_command() {
        let args = json!({"command": "rm removed.txt"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_term", "terminal_run", &args),
            final_stream("已取消。"),
        ])
        .await;
        env.db.set_setting("approval_mode", "auto").unwrap();
        let (handle, mut rx, _events) = start_terminal_flow(&env).await;
        let request = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("approval request timed out")
            .expect("approval channel closed");
        assert_eq!(request["type"], "approvalRequested");
        env.state
            .respond_approval(request["approvalId"].as_str().unwrap(), false)
            .unwrap();
        tokio::time::timeout(Duration::from_secs(15), handle)
            .await
            .expect("agent run timed out")
            .unwrap();
        let _ = std::fs::remove_dir_all(&env.ws);
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_injects_skills_and_reads_skill_body() {
        let args = json!({"name": "weekly-report"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("先看技能说明。", "call_skill", "skill_read", &args),
            final_stream("已按技能完成。"),
        ])
        .await;
        let skill_dir = env.state.skills_root.join("weekly-report");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: weekly-report\ndescription: 生成周报\n---\n\n# 步骤\n先收集要点再成文\n",
        )
        .unwrap();
        let (session, task) = seed_session(&env, "/weekly-report 本周总结");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        assert_eq!(saved.steps.len(), 1);
        assert_eq!(saved.steps[0].name, "skill_read");
        assert_eq!(saved.steps[0].status, "completed");

        let messages = env.db.list_messages(&session.id).unwrap();
        let tool_message = messages
            .iter()
            .find(|message| message.role == "tool")
            .unwrap();
        assert!(tool_message.content.contains("先收集要点再成文"));

        let requests = env.llm.captured.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("可用技能"));
        assert!(system.contains("weekly-report"));
        let tool_names: Vec<&str> = requests[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect();
        assert!(tool_names.contains(&"skill_read"));
        assert!(tool_names.contains(&"skill_list_files"));
        let _ = std::fs::remove_dir_all(&env.ws);
        let _ = std::fs::remove_dir_all(&env.state.skills_root);
    }

}
