use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::process::Command;

use crate::error::{AppError, AppResult};
use crate::llm::{self, ProviderConfig, ToolCall};
use crate::mcp;
use crate::models::*;
use crate::state::{AppState, PendingApproval};

const MAX_ITERATIONS_CAP: u32 = 30;
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(600);
const TERMINAL_TIMEOUT: Duration = Duration::from_secs(120);
const MODEL_TOOL_OUTPUT_CHARS: usize = 12_000;
const STEP_OUTPUT_CHARS: usize = 4_000;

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
    let base_url = read_setting(db, "provider_base_url", DEFAULT_BASE_URL);
    let model = read_setting(db, "provider_model", "");
    if base_url.trim().is_empty() || model.trim().is_empty() {
        return Err(AppError::msg(
            "尚未配置模型：请在设置中填写 Base URL 和模型名称",
        ));
    }
    let api_key = db.get_setting("provider_api_key")?.unwrap_or_default();
    Ok(ProviderConfig {
        base_url: base_url.trim().trim_end_matches('/').to_string(),
        api_key,
        model: model.trim().to_string(),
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

fn system_prompt(workspace: &Path) -> String {
    format!(
        "你是 OpenWork，一个本地优先的 AI 办公 Agent 工作台。请帮助用户把工作真正做完，产出可直接使用的文件或结论。\n\n\
当前工作区：{ws}\n\n\
工作方式：\n\
1. 默认使用用户的语言回复；默认中文。回复清晰、直接，最终结果用 Markdown 排版。\n\
2. 你拥有内置工具：file_list、file_read、file_write、terminal_run。需要了解资料时先读文件；需要交付文件时用 file_write 写入工作区（相对路径）。\n\
3. 需要运行脚本、转换/生成 Office 文档（如通过 python-docx、python-pptx、openpyxl）、处理数据或批量操作时，用 terminal_run。终端命令必须由用户逐条审批；提交前先在 reason 里说明目的。若用户拒绝，不要重复同一命令，改为解释或换方案。\n\
4. 所有文件操作都应限制在当前工作区内；终端命令默认在当前工作区目录下运行。不要尝试访问工作区之外的敏感文件。\n\
5. 不要凭空声称文件已生成或命令已执行——以工具实际返回为准。完成后用简短条目总结产物路径与关键结论。\n\
6. 若任务信息不足，先做合理假设并把假设写清楚；只有确实无法推进时才向用户提问。",
        ws = workspace.display()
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
    session_id: &str,
    task_id: &str,
    raw_path: &str,
) {
    let result: AppResult<()> = (|| {
        let root = state
            .workspace
            .read()
            .map_err(|_| AppError::msg("工作区状态不可用"))?
            .clone()
            .canonicalize()?;
        let candidate = Path::new(raw_path);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            root.join(candidate)
        };
        let canonical = joined.canonicalize()?;
        if !canonical.starts_with(&root) || !canonical.is_file() {
            return Ok(());
        }
        let relative = canonical
            .strip_prefix(&root)
            .unwrap_or(&canonical)
            .to_string_lossy()
            .replace('\\', "/");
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
    let cwd_path = match state
        .workspace
        .read()
        .map_err(|_| AppError::msg("工作区状态不可用"))
        .and_then(|guard| Ok(guard.clone()))
    {
        Ok(path) => path,
        Err(error) => return ToolOutcome::failed(error.to_string(), "failed"),
    };
    let Ok(cwd) = cwd_path.canonicalize() else {
        return ToolOutcome::failed("工作区目录不可用".to_string(), "failed");
    };
    let cwd_display = cwd.to_string_lossy().to_string();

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
            command: command.clone(),
            cwd: cwd_display.clone(),
            reason,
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

async fn execute_tool(
    sink: &EventSink,
    state: &AppState,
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
            run_terminal(sink, state, session_id, task_id, &step.id, &parsed_args).await
        }
        "file_list" | "file_read" | "file_write" => {
            match mcp::call_tool(&state.mcp, &call.name, &parsed_args).await {
                Ok((text, false)) => {
                    if call.name == "file_write"
                        && let Some(path) = parsed_args.get("path").and_then(Value::as_str)
                    {
                        register_artifact(sink, state, session_id, task_id, path);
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
        other => ToolOutcome::failed(format!("未知工具：{other}"), "failed"),
    };

    let _ = state
        .db
        .set_step_status(&step.id, &outcome.step_status, Some(&outcome.step_output));
    let _ = emit_task(sink, state, task_id);
    outcome
}

async fn run_task_inner(
    sink: &EventSink,
    state: &AppState,
    session_id: &str,
    task_id: &str,
) -> AppResult<()> {
    let provider = provider_config(&state.db)?;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .build()?;
    let workspace = state
        .workspace
        .read()
        .map_err(|_| AppError::msg("工作区状态不可用"))?
        .clone();
    let tools = state
        .mcp
        .list_all_tools()
        .await
        .map_err(|error| AppError::msg(format!("读取内置工具失败：{error}")))?;
    let tools_payload = openai_tools(&tools);
    let prompt = system_prompt(&workspace);
    let max_rounds = max_iterations(&state.db);

    for _round in 0..max_rounds {
        let history = state.db.list_messages(session_id)?;
        let llm_messages = build_llm_history(&history, &prompt);
        let message_id = new_id();
        let delta_app = sink.clone();
        let delta_session = session_id.to_string();
        let delta_task = task_id.to_string();
        let delta_message = message_id.clone();
        let outcome = llm::stream_chat(
            &client,
            &provider,
            &llm_messages,
            &tools_payload,
            move |delta| {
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
        )
        .await?;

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
            return Ok(());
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
            let tool_outcome = execute_tool(sink, state, session_id, task_id, call).await;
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
    if let Err(error) = run_task_inner(&sink, &state, &session_id, &task_id).await {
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
        let workspace = Arc::new(RwLock::new(ws.clone()));
        let mcp_peer = mcp::start_builtin_mcp(workspace.clone()).await.unwrap();
        let state = AppState {
            db: db.clone(),
            workspace,
            mcp: mcp_peer,
            approvals: Arc::new(Mutex::new(HashMap::new())),
        };
        TestEnv { state, db, ws, llm }
    }

    fn seed_session(env: &TestEnv, prompt: &str) -> (Session, Task) {
        let session = env.db.create_session("新对话").unwrap();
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
}
