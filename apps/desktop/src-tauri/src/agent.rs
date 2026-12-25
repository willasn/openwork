use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::future::join_all;
use serde_json::{Value, json};
use similar::{ChangeTag, TextDiff};
use tokio::process::Command;
use tokio::sync::watch;

use crate::browser;
use crate::computer;
use crate::error::{AppError, AppResult};
use crate::llm::{self, ProviderConfig, ToolCall};
use crate::mcp;
use crate::mcp_manager;
use crate::models::*;
use crate::permissions::{self, Decision};
use crate::rules::{self, RuleRegistry, RuleTrigger, MEMORY_TOOL, RULE_TOOL_READ};
use crate::skills::{self, SkillRegistry, SKILL_TOOL_LIST_FILES, SKILL_TOOL_READ};
use crate::snapshots;
use crate::state::{AppState, PendingApproval};
use crate::webfetch;
use crate::websearch;

const APPROVAL_TIMEOUT: Duration = Duration::from_secs(600);
const AUTO_COMPACT_PERCENT: u64 = 80;
const REPEATED_TOOL_ROUND_LIMIT: u32 = 3;
const COMPACT_SYSTEM_PROMPT: &str = "你是对话上下文压缩助手。请将用户与助手的对话（含工具结果）压缩为简洁、准确、可继续工作的中文摘要。保留目标与约束、关键结论与数据、重要文件路径和命令、已完成事项与待办。只输出摘要正文，不要寒暄，不要编造未出现的信息。";
const TITLE_SYSTEM_PROMPT: &str = "你是会话标题生成助手。根据用户的第一条消息，用不超过 20 个字概括对话主题，直接输出标题：不要引号、序号、结尾标点，不要解释，也不要回答问题。";
const TITLE_SOURCE_CHARS: usize = 600;
const TITLE_MAX_CHARS: usize = 20;
const AUTO_COMPACT_CONTINUE_PROMPT: &str =
    "对话上下文已自动压缩，此前内容见系统提示中的摘要。请继续完成当前任务。";
const LAST_STEP_PROMPT: &str = "\n\n[最后一步] 工具已停用，请不要再调用工具：直接总结已完成的内容、尚未完成的事项和建议的下一步，供用户决定是否继续。";
const TERMINAL_TIMEOUT: Duration = Duration::from_secs(120);
const MODEL_TOOL_OUTPUT_CHARS: usize = 12_000;
const STEP_OUTPUT_CHARS: usize = 4_000;
const MCP_LIST_MAX_ITEMS: usize = 100;
const BUILTIN_TOOL_SERVER: &str = "builtin";
const DEFERRED_BUILTIN_TOOLS: &[&str] = &[
    "process_start",
    "process_output",
    "process_input",
    "process_signal",
    "process_stop",
    "process_list",
];

fn is_deferred_builtin_tool(name: &str) -> bool {
    DEFERRED_BUILTIN_TOOLS.contains(&name)
}
const EXPLORE_MAX_ROUNDS: usize = 8;
const EXPLORE_TOOL_OUTPUT_CHARS: usize = 8_000;
const MENTION_MAX_FILES: usize = 3;
const MENTION_FILE_CHARS: usize = 4_000;
const EXPLORE_SYSTEM_PROMPT: &str = "你是 OpenWork 的只读探索子代理。请只使用只读工具（file_list、file_read、grep、glob，以及可用的 web_search、web_fetch）高效调查给定问题：优先用 grep/glob 缩小范围，再分段 file_read 关键片段；不要写文件或执行终端命令。信息足够后直接用简洁的中文结论回答，并给出依据的文件路径与行号。";
const GENERAL_SYSTEM_PROMPT: &str = "你是 OpenWork 的通用子代理。请在隔离上下文中独立完成父代理交给你的子任务：可使用文件、终端、进程、网页与外部工具（写文件/执行命令仍受同样的权限审批约束），不要创建新的子代理。完成后用简洁的中文汇报结果、产物路径与关键结论。";
const GENERAL_MAX_ROUNDS: usize = 12;
const SUBAGENT_OUTPUT_CHARS: usize = 12_000;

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

fn config_for_provider(provider: &ModelProvider, model: &str) -> ProviderConfig {
    let model = model.trim().to_string();
    let model_display_name = provider.display_name_for(&model);
    let thinking_effort = provider
        .model_configs
        .get(&model)
        .filter(|config| config.capabilities.iter().any(|cap| cap == "thinking"))
        .map(|config| config.thinking_effort.trim().to_string())
        .filter(|effort| !effort.is_empty());
    let vision = provider
        .model_configs
        .get(&model)
        .is_some_and(|config| config.capabilities.iter().any(|cap| cap == "vision"));
    ProviderConfig {
        api_type: provider.api_type.clone(),
        base_url: provider.base_url.trim().trim_end_matches('/').to_string(),
        api_key: provider.api_key.trim().to_string(),
        model,
        model_display_name,
        session_id: String::new(),
        thinking_effort,
        vision,
    }
}

pub fn model_provider_config(
    config: &crate::config::ConfigStore,
    provider_id: &str,
    model_id: &str,
) -> AppResult<ProviderConfig> {
    let provider = config
        .get_model_provider(provider_id)?
        .ok_or_else(|| AppError::msg("模型服务商不存在或已被删除"))?;
    if !provider.model_ids.iter().any(|id| id == model_id) {
        return Err(AppError::msg("该模型不在服务商的配置中"));
    }
    if provider
        .model_configs
        .get(model_id)
        .is_some_and(|config| config.kind_or_chat() != MODEL_KIND_CHAT)
    {
        return Err(AppError::msg("所选模型不是对话模型"));
    }
    let output = config_for_provider(&provider, model_id);
    if output.base_url.is_empty() {
        return Err(AppError::msg("模型服务商缺少接口地址"));
    }
    Ok(output)
}

pub fn bot_provider_config(
    config: &crate::config::ConfigStore,
    db: &crate::db::Db,
    bot: &Bot,
) -> AppResult<ProviderConfig> {
    if let Some(model) = &bot.default_model {
        return model_provider_config(config, &model.provider_id, &model.model_id)
            .map_err(|error| AppError::msg(format!("机器人绑定的默认模型不可用：{error}")));
    }
    provider_config(config, db)
}

fn session_override_ref(session: &Session) -> Option<(String, String)> {
    let (provider_id, model_id) = (
        session.model_provider_id.as_deref()?,
        session.model_id.as_deref()?,
    );
    if provider_id.trim().is_empty() || model_id.trim().is_empty() {
        return None;
    }
    Some((provider_id.to_string(), model_id.to_string()))
}

fn bot_binds_model(bot: &Bot, provider_id: &str, model_id: &str) -> bool {
    bot.models
        .iter()
        .any(|model| model.provider_id == provider_id && model.model_id == model_id)
}

pub fn session_model_ref(session: &Session, bot: Option<&Bot>) -> Option<(String, String)> {
    let override_ref = session_override_ref(session);
    match bot {
        Some(bot) => {
            if let Some((provider_id, model_id)) = override_ref
                && bot_binds_model(bot, &provider_id, &model_id)
            {
                return Some((provider_id, model_id));
            }
            bot.default_model
                .as_ref()
                .map(|model| (model.provider_id.clone(), model.model_id.clone()))
        }
        None => override_ref,
    }
}

pub fn session_provider_config(
    config: &crate::config::ConfigStore,
    db: &crate::db::Db,
    session: &Session,
    bot: Option<&Bot>,
) -> AppResult<ProviderConfig> {
    let override_ref = session_override_ref(session);
    match bot {
        Some(bot) => {
            if let Some((provider_id, model_id)) = override_ref
                && bot_binds_model(bot, &provider_id, &model_id)
            {
                return model_provider_config(config, &provider_id, &model_id)
                    .map_err(|error| AppError::msg(format!("会话所选模型不可用：{error}")));
            }
            bot_provider_config(config, db, bot)
        }
        None => {
            if let Some((provider_id, model_id)) = override_ref {
                return model_provider_config(config, &provider_id, &model_id)
                    .map_err(|error| AppError::msg(format!("会话所选模型不可用：{error}")));
            }
            provider_config(config, db)
        }
    }
}

pub fn title_provider_config(
    config: &crate::config::ConfigStore,
    db: &crate::db::Db,
    session: &Session,
    bot: Option<&Bot>,
) -> AppResult<ProviderConfig> {
    if let Some((provider, model)) = config.title_model_provider()?
        && !provider.base_url.trim().is_empty()
        && !model.trim().is_empty()
    {
        return Ok(config_for_provider(&provider, &model));
    }
    session_provider_config(config, db, session, bot)
}

pub fn provider_config(
    config: &crate::config::ConfigStore,
    db: &crate::db::Db,
) -> AppResult<ProviderConfig> {
    if let Some((provider, model)) = config.active_model_provider()? {
        let base_url = provider.base_url.trim().trim_end_matches('/').to_string();
        if !base_url.is_empty() && !model.trim().is_empty() {
            return Ok(config_for_provider(&provider, &model));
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
    let api_key = db
        .get_setting("provider_api_key")?
        .map(|value| crate::secrets::open_or_original(&value))
        .unwrap_or_default();
    let model = model.trim().to_string();
    Ok(ProviderConfig {
        api_type: API_TYPE_CHAT.to_string(),
        base_url: base_url.trim().trim_end_matches('/').to_string(),
        api_key,
        model_display_name: model.clone(),
        model,
        session_id: String::new(),
        thinking_effort: None,
        vision: false,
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

pub fn is_risky_command(command: &str) -> bool {
    let lower = command.to_lowercase();
    if lower.contains("~")
        || lower.contains("../")
        || lower.contains("..\\")
        || lower.contains("git push")
        || lower.contains("npm publish")
    {
        return true;
    }
    let tokens: Vec<&str> = lower
        .split(|c: char| {
            c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '`' | '$' | '<' | '>')
        })
        .map(|token| token.trim_matches(|c| matches!(c, '"' | '\'' | ',')))
        .filter(|token| !token.is_empty())
        .collect();
    if tokens
        .iter()
        .any(|token| RISKY_BINARIES.contains(token))
    {
        return true;
    }
    tokens.iter().any(|token| looks_like_absolute_path(token))
}

/// 绝对路径判断只接受纯路径字符，避免把节点脚本里的正则字面量（如 `/^model/`、`/gm`）误判成越界路径。
fn looks_like_absolute_path(token: &str) -> bool {
    let Some(rest) = token.strip_prefix('/') else {
        return false;
    };
    if rest.is_empty() || rest.ends_with('/') || token == "/dev/null" {
        return false;
    }
    if !rest
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '~'))
    {
        return false;
    }
    rest.contains('/')
        || matches!(
            rest,
            "etc" | "root" | "home" | "usr" | "bin" | "sbin" | "var" | "tmp" | "opt" | "proc"
                | "sys" | "dev" | "boot" | "mnt" | "srv" | "run" | "users"
        )
}

fn parse_context_window_tokens(label: &str) -> u64 {
    let upper = label.trim().to_ascii_uppercase();
    let (number, scale) = if let Some(number) = upper.strip_suffix('K') {
        (number, 1_000u64)
    } else if let Some(number) = upper.strip_suffix('M') {
        (number, 1_000_000u64)
    } else {
        (upper.as_str(), 1u64)
    };
    number
        .trim()
        .parse::<f64>()
        .ok()
        .map(|value| (value * scale as f64).round() as u64)
        .filter(|tokens| *tokens > 0)
        .unwrap_or(200_000)
}

fn context_window_limit(config: &crate::config::ConfigStore) -> u64 {
    if let Ok(Some((provider, model))) = config.active_model_provider()
        && let Some(model_config) = provider.model_configs.get(&model)
    {
        return parse_context_window_tokens(&model_config.default_context_window);
    }
    200_000
}

fn model_context_window_limit(
    config: &crate::config::ConfigStore,
    provider_id: &str,
    model_id: &str,
) -> u64 {
    if let Ok(Some(provider)) = config.get_model_provider(provider_id)
        && let Some(model_config) = provider.model_configs.get(model_id)
    {
        return parse_context_window_tokens(&model_config.default_context_window);
    }
    context_window_limit(config)
}

fn estimate_request_tokens(messages: &[Value], tools: &[Value]) -> u64 {
    let mut tokens = 0u64;
    for message in messages {
        if let Some(content) = message.get("content").and_then(Value::as_str) {
            tokens += llm::estimate_text_tokens(content);
        }
        if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
            for call in calls {
                tokens += llm::estimate_text_tokens(&call.to_string());
            }
        }
    }
    for tool in tools {
        tokens += llm::estimate_text_tokens(&tool.to_string());
    }
    tokens
}

fn tool_call_signature(calls: &[ToolCall]) -> String {
    calls
        .iter()
        .map(|call| format!("{}({})", call.name, call.arguments.trim()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn prompt_with_summary(base: &str, summary: Option<&str>) -> String {
    match summary.map(str::trim).filter(|value| !value.is_empty()) {
        Some(summary) => format!("{base}\n\n## 此前对话摘要\n{summary}"),
        None => base.to_string(),
    }
}

pub fn render_context_transcript(summary: Option<&str>, messages: &[Message]) -> String {
    let summary_block = summary
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("【此前对话摘要】\n{value}"))
        .unwrap_or_default();
    let mut parts: Vec<String> = Vec::new();
    for message in messages {
        match message.role.as_str() {
            "user" => {
                let content = truncate_chars(strip_mode_marker(&message.content).trim(), 4000);
                if !content.is_empty() {
                    parts.push(format!("用户：\n{content}"));
                }
            }
            "assistant" => {
                let mut section = truncate_chars(message.content.trim(), 4000);
                if let Some(calls) = message.tool_calls.as_ref().and_then(Value::as_array) {
                    for call in calls {
                        let name = call
                            .pointer("/function/name")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let arguments = call
                            .pointer("/function/arguments")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if name.is_empty() {
                            continue;
                        }
                        if !section.is_empty() {
                            section.push('\n');
                        }
                        section.push_str(&format!(
                            "调用工具 {name}({})",
                            truncate_chars(arguments, 800)
                        ));
                    }
                }
                if !section.trim().is_empty() {
                    parts.push(format!("助手：\n{}", truncate_chars(&section, 4000)));
                }
            }
            "tool" => {
                let content = truncate_chars(message.content.trim(), 2500);
                if !content.is_empty() {
                    let name = message.name.as_deref().unwrap_or("工具");
                    parts.push(format!("工具结果（{name}）：\n{content}"));
                }
            }
            _ => {}
        }
    }
    let body = parts.join("\n\n");
    let summary_len = summary_block.chars().count();
    let max_body = 60_000usize.saturating_sub(summary_len + 2);
    let body = if body.chars().count() > max_body {
        let skip = body.chars().count() - max_body;
        body.chars().skip(skip).collect::<String>()
    } else {
        body
    };
    match (summary_block.is_empty(), body.is_empty()) {
        (true, _) => body,
        (false, true) => summary_block,
        (false, false) => format!("{summary_block}\n\n{body}"),
    }
}

pub async fn summarize_conversation(
    client: &reqwest::Client,
    provider: &ProviderConfig,
    transcript: &str,
) -> AppResult<String> {
    let payload = vec![
        json!({"role": "system", "content": COMPACT_SYSTEM_PROMPT}),
        json!({"role": "user", "content": format!("请压缩以下对话内容：\n\n{transcript}")}),
    ];
    let collected = Arc::new(Mutex::new(String::new()));
    let sink = collected.clone();
    let outcome = llm::stream_chat(client, provider, &payload, &[], move |delta| {
        if let llm::StreamDelta::Content(text) = delta {
            sink.lock()
                .unwrap_or_else(|error| error.into_inner())
                .push_str(&text);
        }
    })
    .await?;
    let streamed = collected
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let raw = if outcome.content.trim().is_empty() {
        streamed
    } else {
        outcome.content
    };
    let summary = truncate_chars(raw.trim(), 12_000);
    if summary.is_empty() {
        return Err(AppError::msg("模型返回了空的压缩结果，请稍后重试"));
    }
    Ok(summary)
}

fn sanitize_title(raw: &str) -> String {
    for line in raw.lines() {
        let mut cleaned = line.trim();
        for prefix in ["标题：", "标题:", "Title:", "Title："] {
            if let Some(rest) = cleaned.strip_prefix(prefix) {
                cleaned = rest.trim();
            }
        }
        let cleaned = cleaned
            .trim_start_matches(|ch: char| {
                ch.is_whitespace()
                    || matches!(
                        ch,
                        '#' | '*' | '-' | '>' | '"' | '\'' | '`' | '“' | '‘' | '「' | '《'
                    )
            })
            .trim_end_matches(|ch: char| {
                ch.is_whitespace()
                    || matches!(
                        ch,
                        '*' | '#'
                            | '。'
                            | '.'
                            | '！'
                            | '!'
                            | '？'
                            | '?'
                            | '；'
                            | ';'
                            | '"'
                            | '\''
                            | '`'
                            | '”'
                            | '’'
                            | '」'
                            | '》'
                    )
            });
        if !cleaned.is_empty() {
            return truncate_chars(cleaned, TITLE_MAX_CHARS);
        }
    }
    String::new()
}

pub async fn generate_session_title(
    client: &reqwest::Client,
    provider: &ProviderConfig,
    first_message: &str,
) -> AppResult<String> {
    let source = truncate_chars(strip_mode_marker(first_message).trim(), TITLE_SOURCE_CHARS);
    if source.trim().is_empty() {
        return Err(AppError::msg("首条消息为空，无法生成标题"));
    }
    let payload = vec![
        json!({"role": "system", "content": TITLE_SYSTEM_PROMPT}),
        json!({"role": "user", "content": format!("请为以下对话生成标题：\n\n{source}")}),
    ];
    let collected = Arc::new(Mutex::new(String::new()));
    let sink = collected.clone();
    let outcome = llm::stream_chat(client, provider, &payload, &[], move |delta| {
        if let llm::StreamDelta::Content(text) = delta {
            sink.lock()
                .unwrap_or_else(|error| error.into_inner())
                .push_str(&text);
        }
    })
    .await?;
    let streamed = collected
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let raw = if outcome.content.trim().is_empty() {
        streamed
    } else {
        outcome.content
    };
    let title = sanitize_title(&raw);
    if title.is_empty() {
        return Err(AppError::msg("模型返回了空标题"));
    }
    Ok(title)
}

async fn auto_compact_session_context(
    sink: &EventSink,
    state: &AppState,
    client: &reqwest::Client,
    provider: &ProviderConfig,
    session_id: &str,
) -> AppResult<bool> {
    let session = state
        .db
        .get_session(session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let cutoff = session.context_cutoff_seq;
    let messages: Vec<Message> = state
        .db
        .list_messages(session_id)?
        .into_iter()
        .filter(|message| message.seq > cutoff)
        .collect();
    if messages.is_empty() {
        return Ok(false);
    }
    let transcript = render_context_transcript(session.context_summary.as_deref(), &messages);
    if transcript.trim().is_empty() {
        return Ok(false);
    }
    let summary = summarize_conversation(client, provider, &transcript).await?;
    let cutoff_seq = messages
        .iter()
        .map(|message| message.seq)
        .max()
        .unwrap_or(cutoff);
    let updated = state
        .db
        .set_session_context(session_id, &summary, cutoff_seq)?;
    emit(
        sink,
        AgentEvent::SessionUpdated {
            session: updated,
        },
    );
    Ok(true)
}

fn approval_prompt(mode: ApprovalMode) -> &'static str {
    match mode {
        ApprovalMode::Ask => "终端命令执行前必须由用户逐条审批；提交前先在 reason 里说明目的。若用户拒绝，不要重复同一命令，改为解释或换方案。",
        ApprovalMode::Auto => "仅当命令存在潜在风险（删除、越界路径、网络访问、提权等）时才会请求用户审批；提交前仍在 reason 里说明目的。若用户拒绝，不要重复同一命令。",
        ApprovalMode::Full => "用户已授予完全访问权限，终端命令会直接执行，无需等待审批；仍只执行任务真正需要的命令。",
    }
}

pub fn session_source_roots(
    db: &crate::db::Db,
    session: &Session,
) -> AppResult<Vec<WorkspaceRoot>> {
    let Some(workspace_id) = session.workspace_id.as_deref() else {
        return Ok(Vec::new());
    };
    let workspace = db
        .get_workspace(workspace_id)?
        .ok_or_else(|| AppError::msg("会话关联的工作区不存在"))?;
    Ok(build_workspace_roots(&workspace.folders))
}

pub fn session_workspace_roots(
    db: &crate::db::Db,
    session: &Session,
) -> AppResult<Vec<WorkspaceRoot>> {
    let mut roots = session_source_roots(db, session)?;
    if session.workspace_id.is_some() && roots.is_empty() {
        return Err(AppError::msg("工作区文件夹不可用，请检查文件夹是否仍存在"));
    }
    if let Some(worktree_path) = session.worktree_path.as_deref() {
        if roots.is_empty() {
            return Err(AppError::msg("工作区文件夹不可用，请检查文件夹是否仍存在"));
        }
        let source = session
            .worktree_source
            .as_deref()
            .map(PathBuf::from)
            .ok_or_else(|| AppError::msg("工作树缺少来源信息，请移除工作树后重试"))?;
        let root = roots
            .iter_mut()
            .find(|root| root.path == source)
            .ok_or_else(|| AppError::msg("工作树绑定的原工作区文件夹已变化，请移除工作树后重试"))?;
        let canonical = PathBuf::from(worktree_path)
            .canonicalize()
            .map_err(|_| AppError::msg("工作树目录不存在，请移除工作树后重试"))?;
        if !canonical.is_dir() {
            return Err(AppError::msg("工作树目录不可用，请移除工作树后重试"));
        }
        root.path = canonical;
    }
    Ok(roots)
}

fn system_prompt(
    roots: &[WorkspaceRoot],
    mode: ApprovalMode,
    web_search_enabled: bool,
    computer_control_enabled: bool,
    skill_prompt: Option<&str>,
) -> String {
    let base = system_prompt_base(roots, mode, web_search_enabled, computer_control_enabled);
    match skill_prompt {
        Some(section) if !section.trim().is_empty() => format!("{base}\n\n{section}"),
        _ => base,
    }
}

const COMPUTER_PROMPT: &str = "操作图形界面时：先用 screen_capture 看清当前屏幕，用 window_list / window_focus 找到并切换到目标窗口；鼠标工具坐标直接使用最近一次截屏的截图坐标（非主屏要传对应的 monitor 编号），工具会自动换算；每次点击、输入或拖拽后重新截屏确认结果；找不到元素时不要盲目点击，操作未生效先查明原因再重试。";

const MODE_MARKER_GOAL: &str = "[mode:goal]";
const MODE_MARKER_PLAN: &str = "[mode:plan]";
const GOAL_MODE_PROMPT: &str = "\n\n## 目标模式\n用户已锁定本次任务目标：围绕目标持续推进，直到目标真正达成并验证结果。不要在中途停下向用户确认；只有缺少关键输入或需要用户审批时才暂停。每轮结束前检查目标是否已完全满足，未满足就继续执行。";
const PLAN_MODE_PROMPT: &str = "\n\n## 计划模式\n本次任务先拆解后执行：开始前先梳理步骤并用 todo_write 建立清晰的待办计划，再按计划逐步推进，每完成一步更新状态；遇到阻塞时说明原因并调整计划，结束后对照计划逐项核对结果。";

fn mode_marker_prompt(content: &str) -> Option<&'static str> {
    let trimmed = content.trim_end();
    if trimmed.ends_with(MODE_MARKER_GOAL) {
        Some(GOAL_MODE_PROMPT)
    } else if trimmed.ends_with(MODE_MARKER_PLAN) {
        Some(PLAN_MODE_PROMPT)
    } else {
        None
    }
}

fn strip_mode_marker(content: &str) -> &str {
    let trimmed = content.trim_end();
    for marker in [MODE_MARKER_GOAL, MODE_MARKER_PLAN] {
        if let Some(rest) = trimmed.strip_suffix(marker) {
            return rest.trim_end();
        }
    }
    content
}

fn system_prompt_base(
    roots: &[WorkspaceRoot],
    mode: ApprovalMode,
    web_search_enabled: bool,
    computer_control_enabled: bool,
) -> String {
    let today = chrono::Local::now().format("%Y-%m-%d");
    if roots.is_empty() {
        if !web_search_enabled && !computer_control_enabled {
            return "你是 OpenWork，一个本地优先的 AI 办公 Agent 工作台。请帮助用户把工作真正做完，产出可直接使用的文件或结论。\n\n\
当前任务未指定工作区，本次没有文件或终端工具可用。请直接根据对话内容回答或协助用户，不要声称读取、写入文件或执行了命令。\n\n\
工作方式：\n\
1. 默认使用用户的语言回复；默认中文。回复清晰、直接，最终结果用 Markdown 排版。\n\
2. 若任务需要访问本地文件或执行命令，请说明需要先在输入框选择工作区。"
                .to_string();
        }
        let mut available = Vec::new();
        if web_search_enabled {
            available.push("可以使用 web_search 搜索网页、web_fetch 读取网页正文");
        }
        if computer_control_enabled {
            available.push("可以使用电脑控制工具查看并操作本机桌面");
        }
        let mut steps = vec![
            "1. 默认使用用户的语言回复；默认中文。回复清晰、直接，最终结果用 Markdown 排版。"
                .to_string(),
        ];
        if web_search_enabled {
            steps.push(format!(
                "{}. 遇到需要实时信息、外部资料或你不确定的事实时，先用 web_search 搜索；需要核对来源原文或读取用户给出的链接时，用 web_fetch 抓取正文；回答中保留来源链接，不要编造链接或来源。",
                steps.len() + 1
            ));
        }
        if computer_control_enabled {
            steps.push(format!("{}. {COMPUTER_PROMPT}", steps.len() + 1));
        }
        steps.push(format!(
            "{}. 若任务需要访问本地文件或执行命令，请说明需要先在输入框选择工作区。",
            steps.len() + 1
        ));
        return format!(
            "你是 OpenWork，一个本地优先的 AI 办公 Agent 工作台。请帮助用户把工作真正做完，产出可直接使用的文件或结论。\n\n\
当前任务未指定工作区，本次没有文件或终端工具可用，但{}。请根据对话内容和工具结果回答，不要声称读取、写入文件或执行了命令。\n\
当前日期：{today}\n\n\
工作方式：\n{}",
            available.join("；"),
            steps.join("\n")
        );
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
    let web_tools_note = if web_search_enabled {
        "、web_search、web_fetch"
    } else {
        ""
    };
    let computer_tools_note = if computer_control_enabled {
        "、screen_capture、window_list、window_focus、mouse_move、mouse_click、mouse_drag、mouse_scroll、key_press、type_text"
    } else {
        ""
    };
    let tools_desc = format!(
        "你拥有内置工具：file_list、file_read、file_write、edit、file_move、file_copy、file_delete、file_mkdir、grep、glob、explore、task、task_status、todo_write、process_start、process_output、process_input、process_signal、process_stop、process_list、terminal_run{web_tools_note}{computer_tools_note}。找文件名用 glob，搜内容用 grep（可用 glob/type 过滤，output_mode 控制只返回文件或计数）；file_read 返回带行号内容并支持 start_line/end_line 分段续读，也可直接读取图片、PDF（page_start/page_end）与 DOCX/XLSX/PPTX 摘要；修改已有文件优先用 edit（old 片段必须带足够上下文保证唯一，支持多条 edits 与 replace_all），新建或整文件重写才用 file_write；移动、复制、删除、建目录用 file_move、file_copy、file_delete、file_mkdir（删除需用户审批，非空目录递归需 recursive=true）；大范围调查可交给 explore 子代理，独立子任务用 task（subagent_type=explore 只读 / general 可执行写操作，需要并发时 background=true 后用 task_status 查询）；多步骤任务（预计 3 步以上）先用 todo_write 建立计划并在每步完成后更新；需要长期运行的服务（开发服务器、watch、REPL、交互式脚本）用 process_start 后台启动，再配合 process_output 按 cursor 增量读取、process_input 交互输入、process_signal/process_stop 结束；交付文件用 file_write。"
    );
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
    if computer_control_enabled {
        steps.push(format!("{}. {COMPUTER_PROMPT}", steps.len() + 1));
    }
    let approval = approval_prompt(mode);
    let shell_note = if cfg!(target_os = "windows") {
        "终端是 Windows 的 cmd，请使用 cmd/PowerShell 语法，不要使用 grep、ls、cat 等 Unix 命令。"
    } else {
        "终端为 sh。"
    };
    steps.push(format!(
        "{}. 仅在需要运行脚本、转换/生成 Office 文档（如通过 python-docx、python-pptx、openpyxl）、处理数据或批量操作时才用 terminal_run；{shell_note}{approval}",
        steps.len() + 1
    ));
    steps.push(format!(
        "{}. 同一轮里可以并行发起多个独立的只读检索（grep/glob/file_read/explore）；用户消息里的 @路径 是工作区文件提及，会自动附带文件内容，@机器人名 是机器人提及，会自动附带该机器人的角色设定与工作记忆；回答「架构是什么」「项目是干嘛的」这类问题时，先用 glob/grep 收集关键证据，信息足够就直接给出结论；不要写临时脚本验证已经能直接读到的内容，也不要在问题已能回答时继续扩展调查。",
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

fn extract_rule_mentions(content: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in content.split_whitespace() {
        let Some(rest) = raw.strip_prefix('#') else {
            continue;
        };
        let trimmed = rest
            .trim_start_matches('#')
            .trim_end_matches(|c: char| {
                matches!(
                    c,
                    ',' | '，'
                        | '。'
                        | '.'
                        | '；'
                        | ';'
                        | ':'
                        | '：'
                        | ')'
                        | '）'
                        | '、'
                        | '！'
                        | '!'
                        | '?'
                        | '？'
                        | ']'
                        | '】'
                )
            });
        if trimmed.is_empty() || out.iter().any(|item| item == trimmed) {
            continue;
        }
        out.push(trimmed.to_string());
    }
    out
}

fn extract_file_mentions(content: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in content.split_whitespace() {
        let Some(rest) = raw.strip_prefix('@') else {
            continue;
        };
        let trimmed = rest.trim_end_matches(|c: char| {
            matches!(
                c,
                ',' | '，'
                    | '。'
                    | '.'
                    | '；'
                    | ';'
                    | ':'
                    | '：'
                    | ')'
                    | '）'
                    | '、'
                    | '！'
                    | '!'
                    | '?'
                    | '？'
                    | ']'
                    | '】'
            )
        });
        if trimmed.is_empty() || out.iter().any(|item| item == trimmed) {
            continue;
        }
        out.push(trimmed.to_string());
    }
    out
}

/// Expands `@relative/path` mentions in user messages into attached file contents.
fn expand_file_mentions(roots: &[WorkspaceRoot], messages: &mut [Value]) {
    if roots.is_empty() {
        return;
    }
    let mut budget = MENTION_MAX_FILES;
    for message in messages.iter_mut() {
        if message.get("role").and_then(Value::as_str) != Some("user") {
            continue;
        }
        let Some(content) = message.get("content") else {
            continue;
        };
        let text = match content {
            Value::String(text) => text.clone(),
            Value::Array(parts) => parts
                .iter()
                .find(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                .and_then(|part| part.get("text").and_then(Value::as_str))
                .map(str::to_string)
                .unwrap_or_default(),
            _ => continue,
        };
        if text.trim().is_empty() || text.contains("[用户 @ 提及的文件]") {
            continue;
        }
        let mut sections: Vec<String> = Vec::new();
        for mention in extract_file_mentions(&text) {
            if budget == 0 {
                break;
            }
            let Ok((_, target, display)) = mcp::resolve_existing_in(roots, &mention) else {
                continue;
            };
            let Ok(meta) = std::fs::metadata(&target) else {
                continue;
            };
            if !meta.is_file() || meta.len() > mcp::MAX_READ_BYTES {
                continue;
            }
            let Ok(file_text) = std::fs::read_to_string(&target) else {
                continue;
            };
            budget -= 1;
            sections.push(format!(
                "### {display}\n{}",
                truncate_chars(file_text.trim_end(), MENTION_FILE_CHARS)
            ));
        }
        if sections.is_empty() {
            continue;
        }
        let expanded = format!("{text}\n\n[用户 @ 提及的文件]\n{}", sections.join("\n\n"));
        if content.is_string() {
            message["content"] = Value::String(expanded);
        } else if let Some(parts) = message.get_mut("content").and_then(Value::as_array_mut)
            && let Some(part) = parts
                .iter_mut()
                .find(|part| part.get("type").and_then(Value::as_str) == Some("text"))
        {
            part["text"] = Value::String(expanded);
        }
    }
}

const MENTION_MAX_BOTS: usize = 3;
const MENTION_BOT_PERSONA_CHARS: usize = 2_000;
const MENTION_BOT_MEMORY_CHARS: usize = 1_500;

fn mention_boundary_char(c: char) -> bool {
    !c.is_ascii_alphanumeric() && c != '_' && c != '@'
}

fn mention_boundary_before(text: &str, index: usize) -> bool {
    text[..index].chars().next_back().map_or(true, mention_boundary_char)
}

fn mention_boundary_after(text: &str, index: usize) -> bool {
    text[index..].chars().next().map_or(true, mention_boundary_char)
}

fn extract_bot_mentions(content: &str, bots: &[Bot]) -> Vec<Bot> {
    let mut matched: Vec<(usize, &Bot)> = Vec::new();
    for bot in bots {
        let name = bot.name.trim();
        if name.is_empty() || matched.iter().any(|(_, item)| item.id == bot.id) {
            continue;
        }
        let needle = format!("@{name}");
        let mut from = 0;
        while let Some(pos) = content[from..].find(&needle) {
            let start = from + pos;
            let end = start + needle.len();
            if mention_boundary_before(content, start) && mention_boundary_after(content, end) {
                matched.push((start, bot));
                break;
            }
            from = end;
        }
    }
    matched.sort_by_key(|(start, _)| *start);
    matched.into_iter().map(|(_, bot)| bot.clone()).collect()
}

fn bot_mention_section(bot: &Bot, memory_root: &Path) -> String {
    let title = bot.title.trim();
    let heading = if title.is_empty() {
        bot.name.trim().to_string()
    } else {
        format!("{}（{}）", bot.name.trim(), title)
    };
    let mut parts = vec![format!("### {heading}")];
    let persona = bot.persona.trim();
    if !persona.is_empty() {
        parts.push(format!(
            "角色设定：\n{}",
            truncate_chars(persona, MENTION_BOT_PERSONA_CHARS)
        ));
    }
    let mut abilities: Vec<&str> = Vec::new();
    if bot.abilities.image {
        abilities.push("生图");
    }
    if bot.abilities.video {
        abilities.push("生视频");
    }
    if bot.abilities.web {
        abilities.push("联网搜索");
    }
    if bot.abilities.browser {
        abilities.push("浏览器");
    }
    if bot.abilities.computer {
        abilities.push("电脑控制");
    }
    if !bot.abilities.skills.is_empty() {
        abilities.push("技能");
    }
    if !bot.abilities.connectors.is_empty() {
        abilities.push("连接器");
    }
    if !abilities.is_empty() {
        parts.push(format!("已开启能力：{}", abilities.join("、")));
    }
    let memory = std::fs::read_to_string(rules::bot_memory_path(memory_root, &bot.id))
        .unwrap_or_default();
    let memory = memory.trim();
    if !memory.is_empty() {
        parts.push(format!(
            "工作记忆：\n{}",
            truncate_chars(memory, MENTION_BOT_MEMORY_CHARS)
        ));
    }
    parts.join("\n\n")
}

/// Expands `@机器人名` mentions in user messages into the referenced bot's profile and memory.
fn expand_bot_mentions(bots: &[Bot], memory_root: &Path, messages: &mut [Value]) {
    if bots.is_empty() {
        return;
    }
    for message in messages.iter_mut() {
        if message.get("role").and_then(Value::as_str) != Some("user") {
            continue;
        }
        let Some(content) = message.get("content") else {
            continue;
        };
        let text = match content {
            Value::String(text) => text.clone(),
            Value::Array(parts) => parts
                .iter()
                .find(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                .and_then(|part| part.get("text").and_then(Value::as_str))
                .map(str::to_string)
                .unwrap_or_default(),
            _ => continue,
        };
        if text.trim().is_empty() || text.contains("[用户 @ 提及的机器人]") {
            continue;
        }
        let mentions = extract_bot_mentions(&text, bots);
        if mentions.is_empty() {
            continue;
        }
        let sections: Vec<String> = mentions
            .iter()
            .take(MENTION_MAX_BOTS)
            .map(|bot| bot_mention_section(bot, memory_root))
            .collect();
        let expanded = format!(
            "{text}\n\n[用户 @ 提及的机器人]\n{}",
            sections.join("\n\n")
        );
        if content.is_string() {
            message["content"] = Value::String(expanded);
        } else if let Some(parts) = message.get_mut("content").and_then(Value::as_array_mut)
            && let Some(part) = parts
                .iter_mut()
                .find(|part| part.get("type").and_then(Value::as_str) == Some("text"))
        {
            part["text"] = Value::String(expanded);
        }
    }
}

fn collect_mentioned_bots(messages: &[Message], cutoff_seq: i64, bots: &[Bot]) -> Vec<Bot> {
    let mut found: Vec<Bot> = Vec::new();
    for message in messages
        .iter()
        .filter(|message| message.role == "user" && message.seq > cutoff_seq)
    {
        for bot in extract_bot_mentions(&message.content, bots) {
            if !found.iter().any(|item| item.id == bot.id) {
                found.push(bot);
            }
        }
    }
    found
}

fn merge_bot_abilities(base: &BotAbilities, mentioned: &[Bot]) -> BotAbilities {
    let mut merged = base.clone();
    for bot in mentioned {
        let abilities = &bot.abilities;
        merged.image |= abilities.image;
        merged.video |= abilities.video;
        merged.web |= abilities.web;
        merged.browser |= abilities.browser;
        merged.computer |= abilities.computer;
        for id in &abilities.skills {
            if !merged.skills.contains(id) {
                merged.skills.push(id.clone());
            }
        }
        for id in &abilities.connectors {
            if !merged.connectors.contains(id) {
                merged.connectors.push(id.clone());
            }
        }
    }
    merged
}

fn collect_media_models(
    session: Option<&ModelRef>,
    mentioned: &[Bot],
    allows: impl Fn(&BotAbilities) -> bool,
    pick: impl Fn(&Bot) -> Option<&ModelRef>,
) -> Vec<ModelRef> {
    let mut models: Vec<ModelRef> = Vec::new();
    let mut push = |model: &ModelRef| {
        if !models
            .iter()
            .any(|item| item.provider_id == model.provider_id && item.model_id == model.model_id)
        {
            models.push(model.clone());
        }
    };
    if let Some(model) = session {
        push(model);
    }
    for bot in mentioned.iter().filter(|bot| allows(&bot.abilities)) {
        if let Some(model) = pick(bot) {
            push(model);
        }
    }
    models
}

const MAX_INLINE_IMAGE_BYTES: u64 = 5 * 1024 * 1024;

fn tool_message_content(tool_message: &Message) -> Value {
    let attachments = tool_message.attachments.as_deref().unwrap_or(&[]);
    if attachments.is_empty() {
        return Value::String(tool_message.content.clone());
    }
    let mut parts = vec![json!({"type": "text", "text": tool_message.content})];
    for attachment in attachments {
        let Ok(metadata) = std::fs::metadata(&attachment.path) else {
            continue;
        };
        if metadata.len() > MAX_INLINE_IMAGE_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&attachment.path) else {
            continue;
        };
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
        parts.push(json!({
            "type": "image_url",
            "image_url": {"url": format!("data:{};base64,{}", attachment.mime, encoded)}
        }));
    }
    if parts.len() == 1 {
        Value::String(tool_message.content.clone())
    } else {
        Value::Array(parts)
    }
}

fn attachment_file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("附件")
        .to_string()
}

fn image_part(attachment: &MessageAttachment) -> Option<Value> {
    let metadata = std::fs::metadata(&attachment.path).ok()?;
    if metadata.len() > MAX_INLINE_IMAGE_BYTES {
        return None;
    }
    let bytes = std::fs::read(&attachment.path).ok()?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(json!({
        "type": "image_url",
        "image_url": {"url": format!("data:{};base64,{}", attachment.mime, encoded)}
    }))
}

fn user_message_content(message: &Message, vision: bool) -> Value {
    let content = strip_mode_marker(&message.content);
    let attachments = message.attachments.as_deref().unwrap_or(&[]);
    if attachments.is_empty() {
        return Value::String(content.to_string());
    }
    let mut notes = Vec::new();
    let mut images = Vec::new();
    let mut has_image = false;
    for attachment in attachments {
        let name = attachment_file_name(&attachment.path);
        notes.push(format!("- {name}：{}", attachment.path));
        if attachment.mime.to_ascii_lowercase().starts_with("image/") {
            has_image = true;
            if vision && let Some(part) = image_part(attachment) {
                images.push(part);
            }
        }
    }
    let mut sections = Vec::new();
    if !content.trim().is_empty() {
        sections.push(content.to_string());
    }
    if !notes.is_empty() {
        sections.push(format!("[用户附件]\n{}", notes.join("\n")));
    }
    if has_image && !vision {
        sections.push("（当前模型未启用视觉能力，无法直接查看图片；可在模型设置中开启“视觉”或切换支持视觉的模型。）".to_string());
    } else if has_image && images.is_empty() {
        sections.push(format!(
            "（图片超过 {} MB 内联上限，未随消息发送；可切换更小的图片或使用文件路径处理。）",
            MAX_INLINE_IMAGE_BYTES / (1024 * 1024)
        ));
    }
    let text = sections.join("\n\n");
    if images.is_empty() {
        return Value::String(text);
    }
    let mut parts = vec![json!({"type": "text", "text": text})];
    parts.extend(images);
    Value::Array(parts)
}

/// Converts persisted chat history into sanitized OpenAI-compatible messages.
/// Any assistant tool_call without a matching tool result gets a synthetic result so
/// a previously interrupted run can never poison the next turn.
/// When `include_reasoning` is set, assistant messages carry their stored
/// `reasoning_content` back; DeepSeek requires it whenever the request sends tools.
pub fn build_llm_history(
    history: &[Message],
    system: &str,
    include_reasoning: bool,
    vision: bool,
) -> Vec<Value> {
    let mut out = vec![json!({"role": "system", "content": system})];
    let mut index = 0;
    while index < history.len() {
        let message = &history[index];
        match message.role.as_str() {
            "user" => {
                out.push(json!({
                    "role": "user",
                    "content": user_message_content(message, vision)
                }));
                index += 1;
            }
            "assistant" => {
                let calls = message
                    .tool_calls
                    .as_ref()
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let reasoning = include_reasoning
                    .then(|| {
                        message
                            .reasoning
                            .as_deref()
                            .map(str::trim)
                            .filter(|text| !text.is_empty())
                    })
                    .flatten();
                if calls.is_empty() {
                    let mut assistant = json!({"role": "assistant", "content": message.content});
                    if let Some(reasoning) = reasoning {
                        assistant["reasoning_content"] = json!(reasoning);
                    }
                    out.push(assistant);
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
                if let Some(reasoning) = reasoning {
                    assistant["reasoning_content"] = json!(reasoning);
                }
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
                            "content": tool_message_content(tool_message)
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
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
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

fn register_artifact_file(
    sink: &EventSink,
    state: &AppState,
    session_id: &str,
    task_id: &str,
    path: &Path,
    relative_path: &str,
) -> AppResult<()> {
    if !path.is_file() {
        return Ok(());
    }
    let metadata = std::fs::metadata(path)?;
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| relative_path.to_string());
    let artifact = state.db.upsert_artifact(NewArtifact {
        session_id,
        task_id: Some(task_id),
        name: &name,
        path: &path.to_string_lossy(),
        relative_path,
        size: metadata.len() as i64,
        mime: mime_for_path(path),
    })?;
    emit(sink, AgentEvent::ArtifactCreated { artifact });
    Ok(())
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
        register_artifact_file(
            sink,
            state,
            session_id,
            task_id,
            &canonical,
            &relative,
        )
    })();
    if let Err(error) = result {
        eprintln!("[openwork] failed to register artifact: {error}");
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct TokenUsage {
    input: i64,
    output: i64,
    cached: i64,
    reasoning: i64,
}

impl TokenUsage {
    fn is_empty(&self) -> bool {
        self.input == 0 && self.output == 0 && self.cached == 0 && self.reasoning == 0
    }
}

struct ToolOutcome {
    model_text: String,
    step_status: String,
    step_output: String,
    attachments: Vec<MessageAttachment>,
    usage: TokenUsage,
}

impl ToolOutcome {
    fn success(model_text: String, step_output: String) -> Self {
        Self {
            model_text,
            step_status: "completed".to_string(),
            step_output,
            attachments: Vec::new(),
            usage: TokenUsage::default(),
        }
    }

    fn success_with_attachments(
        model_text: String,
        step_output: String,
        attachments: Vec<MessageAttachment>,
    ) -> Self {
        Self {
            model_text,
            step_status: "completed".to_string(),
            step_output,
            attachments,
            usage: TokenUsage::default(),
        }
    }

    fn failed(model_text: String, step_status: &str) -> Self {
        Self {
            step_output: model_text.clone(),
            model_text,
            step_status: step_status.to_string(),
            attachments: Vec::new(),
            usage: TokenUsage::default(),
        }
    }

    fn with_usage(mut self, usage: TokenUsage) -> Self {
        self.usage = usage;
        self
    }
}

fn truncate_text(text: &str, max_chars: usize) -> String {
    truncate_chars(text, max_chars)
}

fn decode_terminal_output(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    if cfg!(target_os = "windows") {
        let (decoded, _, _) = encoding_rs::GBK.decode(bytes);
        decoded.into_owned()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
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
    let decision = state
        .permissions
        .decide("terminal_run", raw_args, mode);
    let (approved, rule_source) = match decision {
        Decision::Allow { rule_source } => (true, rule_source),
        Decision::Deny {
            reason: deny_reason,
            rule_source,
        } => {
            let audit_id = state
                .db
                .insert_audit(NewAudit {
                    session_id,
                    task_id: Some(task_id),
                    tool: "terminal_run",
                    command: &command,
                    cwd: &cwd_display,
                    decision: "denied",
                    rule_source: Some(&rule_source),
                })
                .unwrap_or_default();
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    None,
                    0,
                    &truncate_chars(&deny_reason, 400),
                );
            }
            let _ = state
                .db
                .set_step_status(step_id, "denied", Some(&deny_reason));
            let _ = emit_task(sink, state, task_id);
            if state.is_unattended(task_id) {
                state.abort_task(
                    task_id,
                    format!("无人值守运行：操作被安全规则禁止（{deny_reason}），已终止本次运行。"),
                );
            }
            return ToolOutcome {
                model_text: format!(
                    "该命令被安全规则禁止执行：{deny_reason}。不要尝试绕过；请向用户说明或改用其他方案。"
                ),
                step_status: "denied".to_string(),
                step_output: deny_reason,
                attachments: Vec::new(),
                usage: TokenUsage::default(),
            };
        }
        Decision::Ask {
            reason: decide_reason,
            rule_source,
        } => {
            let (allowed, remember) = request_approval(
                sink,
                state,
                session_id,
                task_id,
                step_id,
                "terminal",
                "terminal_run",
                command.clone(),
                cwd_display.clone(),
                reason.or(Some(decide_reason)),
                Some(rule_source.clone()),
                None,
            )
            .await;
            let rule_source = if allowed {
                match remember_scope(&remember) {
                    Some(scope) => state
                        .permissions
                        .remember("terminal_run", Some(&command), scope)
                        .unwrap_or(rule_source),
                    None => rule_source,
                }
            } else {
                rule_source
            };
            (allowed, rule_source)
        }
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
            rule_source: Some(&rule_source),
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
            attachments: Vec::new(),
            usage: TokenUsage::default(),
        };
    }

    let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
    let _ = state.db.set_step_status(step_id, "running", None);
    let _ = emit_task(sink, state, task_id);

    let started = Instant::now();
    let mut command_builder = if cfg!(target_os = "windows") {
        let mut cmd = Command::new("cmd");
        // Windows 默认 GBK 代码页，先切到 UTF-8 再执行，避免中文输出乱码回传给模型。
        cmd.arg("/C").arg(format!("chcp 65001>nul & {command}"));
        cmd.env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8");
        cmd
    } else {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        let mut cmd = Command::new(shell);
        cmd.arg("-c").arg(&command);
        cmd
    };
    command_builder.env_clear();
    for (key, value) in permissions::sanitized_env_vars() {
        command_builder.env(key, value);
    }
    if cfg!(target_os = "windows") {
        command_builder
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8");
    }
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
            let stdout = decode_terminal_output(&output.stdout)
                .trim_end()
                .to_string();
            let stderr = decode_terminal_output(&output.stderr)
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
            combined = permissions::redact_secrets(
                &combined,
                &permissions::collect_secrets(&state.db, &state.config),
            );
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
                    attachments: Vec::new(),
                    usage: TokenUsage::default(),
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

#[derive(Clone)]
struct ExternalToolRoute {
    exposed_name: String,
    server_id: String,
    server_name: String,
    original_name: String,
    approval_policy: String,
    description: String,
    schema: Value,
}

#[derive(Clone)]
struct BaselineRecord {
    original: Option<String>,
    baseline_exists: bool,
    snapshot_path: Option<String>,
}

impl BaselineRecord {
    fn reversible(&self) -> bool {
        self.snapshot_path.as_deref() != Some(snapshots::SKIPPED_SNAPSHOT)
    }
}

#[derive(Default)]
struct TaskFileChanges {
    /// State before the first modification in this task, keyed by display path.
    baselines: HashMap<String, BaselineRecord>,
    files: HashMap<String, FileChange>,
}

struct FileWriteBaseline {
    target: PathBuf,
    display: String,
}

struct BackgroundTaskState {
    status: String,
    output: String,
}

#[derive(Clone)]
struct TaskTools {
    workspace: mcp::WorkspaceDirs,
    context_roots: Arc<Vec<WorkspaceRoot>>,
    peer: rmcp::service::Peer<rmcp::RoleClient>,
    client: reqwest::Client,
    provider: ProviderConfig,
    web_search_enabled: bool,
    external: Vec<ExternalToolRoute>,
    deferred_builtin: Arc<Vec<Value>>,
    skills: Arc<SkillRegistry>,
    skill_tools_enabled: bool,
    rules: Arc<RuleRegistry>,
    rule_tools_enabled: bool,
    touched_paths: Arc<Mutex<HashSet<String>>>,
    manual_rules: Arc<Mutex<HashSet<String>>>,
    file_changes: Arc<Mutex<TaskFileChanges>>,
    depth: u8,
    reads: Arc<Mutex<HashMap<String, (u64, u128)>>>,
    background: Arc<Mutex<HashMap<String, BackgroundTaskState>>>,
    bot_id: Option<String>,
    bot_abilities: Option<BotAbilities>,
    image_models: Vec<ModelRef>,
    video_models: Vec<ModelRef>,
}

impl TaskTools {
    fn with_depth(&self, depth: u8) -> Self {
        let mut child = self.clone();
        child.depth = depth;
        child
    }

    fn bot_ability(&self, check: impl FnOnce(&BotAbilities) -> bool) -> bool {
        self.bot_abilities.as_ref().is_some_and(check)
    }
}

#[derive(Debug, Clone, Copy)]
struct TaskBudget {
    max_rounds: Option<u32>,
    max_wall_seconds: Option<u64>,
    max_total_tokens: Option<u64>,
}

impl TaskBudget {
    fn exhausted(&self, rounds: u32, elapsed: Duration, tokens: u64) -> bool {
        self.max_rounds.is_some_and(|max| rounds >= max)
            || self
                .max_wall_seconds
                .is_some_and(|max| elapsed.as_secs() > max)
            || self.max_total_tokens.is_some_and(|max| tokens > max)
    }

    fn near_limit(&self, rounds: u32, elapsed: Duration, tokens: u64) -> bool {
        self.max_rounds.is_some_and(|max| rounds * 10 >= max * 8)
            || self
                .max_wall_seconds
                .is_some_and(|max| elapsed.as_secs() * 10 >= max * 8)
            || self
                .max_total_tokens
                .is_some_and(|max| tokens * 10 >= max * 8)
    }
}

fn task_budget(db: &crate::db::Db) -> TaskBudget {
    let parse = |key: &str| -> Option<u64> {
        db.get_setting(key)
            .ok()
            .flatten()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|value| *value > 0)
    };
    TaskBudget {
        max_rounds: parse("task_max_rounds").map(|value| value.min(500) as u32),
        max_wall_seconds: parse("task_max_wall_seconds"),
        max_total_tokens: parse("task_max_total_tokens"),
    }
}

fn diff_line_counts(old: &str, new: &str) -> (u32, u32) {
    if old == new {
        return (0, 0);
    }
    let diff = TextDiff::from_lines(old, new);
    let mut added = 0u32;
    let mut removed = 0u32;
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Insert => added += 1,
            ChangeTag::Delete => removed += 1,
            ChangeTag::Equal => {}
        }
    }
    (added, removed)
}

fn capture_file_baseline(
    workspace: &mcp::WorkspaceDirs,
    tool_name: &str,
    path_arg: &str,
) -> Option<FileWriteBaseline> {
    let roots = mcp::load_roots(workspace).ok()?;
    let (target, display) = if tool_name == "file_write" {
        mcp::resolve_for_write_in(&roots, path_arg).ok()?
    } else {
        let (_, target, display) = mcp::resolve_existing_in(&roots, path_arg).ok()?;
        (target, display)
    };
    Some(FileWriteBaseline { target, display })
}

fn ensure_baseline_snapshot(
    snapshots_root: &Path,
    task_id: &str,
    file_changes: &Arc<Mutex<TaskFileChanges>>,
    baseline: &FileWriteBaseline,
) {
    let already_captured = {
        let guard = file_changes.lock().unwrap_or_else(|e| e.into_inner());
        guard.baselines.contains_key(&baseline.display)
    };
    if already_captured {
        return;
    }
    let captured = snapshots::capture(snapshots_root, task_id, &baseline.display, &baseline.target);
    let record = BaselineRecord {
        original: captured.original_text,
        baseline_exists: captured.baseline_exists,
        snapshot_path: captured.snapshot_path,
    };
    let mut guard = file_changes.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .baselines
        .entry(baseline.display.clone())
        .or_insert(record);
}

fn record_file_change(
    sink: &EventSink,
    state: &AppState,
    file_changes: &Arc<Mutex<TaskFileChanges>>,
    session_id: &str,
    task_id: &str,
    baseline: &FileWriteBaseline,
    deleted: bool,
) {
    let new_content = if deleted {
        String::new()
    } else {
        mcp::read_text_file(&baseline.target).unwrap_or_default()
    };
    let (added, removed, files, record) = {
        let mut guard = file_changes.lock().unwrap_or_else(|e| e.into_inner());
        let record = guard
            .baselines
            .get(&baseline.display)
            .cloned()
            .unwrap_or_else(|| BaselineRecord {
                original: None,
                baseline_exists: baseline.target.exists() && !deleted,
                snapshot_path: Some(snapshots::SKIPPED_SNAPSHOT.to_string()),
            });
        let old_content = record.original.clone().unwrap_or_default();
        let (added, removed) = diff_line_counts(&old_content, &new_content);
        let change = FileChange {
            path: baseline.display.clone(),
            added,
            removed,
            deleted,
            reversible: record.reversible(),
        };
        guard.files.insert(baseline.display.clone(), change);
        let mut files: Vec<FileChange> = guard.files.values().cloned().collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        (added, removed, files, record)
    };
    let _ = state.db.upsert_file_change(
        task_id,
        session_id,
        &baseline.display,
        added,
        removed,
        deleted,
        record.baseline_exists,
        record.snapshot_path.as_deref(),
    );
    emit(
        sink,
        AgentEvent::FileChangesUpdated {
            session_id: session_id.to_string(),
            task_id: task_id.to_string(),
            files,
        },
    );
}

fn drain_steer_messages(
    sink: &EventSink,
    state: &AppState,
    session_id: &str,
    task_id: &str,
) -> AppResult<usize> {
    let steers = state.take_steers(task_id);
    let mut inserted = 0usize;
    for content in steers {
        let trimmed = content.trim();
        if trimmed.is_empty() {
            continue;
        }
        let message = state.db.insert_message(NewMessage {
            session_id,
            task_id: None,
            role: "user",
            content: trimmed,
            reasoning: None,
            tool_calls: None,
            tool_call_id: None,
            name: None,
            attachments: None,
        })?;
        emit(sink, AgentEvent::MessageCreated { message });
        inserted += 1;
    }
    if inserted > 0 {
        let _ = state.db.touch_session(session_id);
        if let Ok(Some(session)) = state.db.get_session(session_id) {
            emit(sink, AgentEvent::SessionUpdated { session });
        }
    }
    Ok(inserted)
}

fn explore_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "explore",
            "description": "把独立的只读调查交给子代理在隔离上下文中完成并返回简明结论，适合需要多轮搜索/阅读多个文件的问题；多个独立调查可在同一轮并行调用 explore。",
            "parameters": {
                "type": "object",
                "properties": {
                    "question": {
                        "type": "string",
                        "description": "要调查的问题或目标，尽量具体"
                    }
                },
                "required": ["question"]
            }
        }
    })
}

fn is_read_only_tool(name: &str) -> bool {
    matches!(
        name,
        "file_list"
            | "file_read"
            | "grep"
            | "glob"
            | "web_search"
            | "web_fetch"
            | "explore"
            | "session_search"
            | "session_read"
            | "render_preview"
            | "mcp_list"
            | "mcp_get"
            | SKILL_TOOL_READ
            | SKILL_TOOL_LIST_FILES
            | RULE_TOOL_READ
    )
}

fn todo_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "todo_write",
            "description": "全量设置当前任务的待办计划（Todo 列表）。多步骤任务（预计 3 步以上）先用它建立计划，每完成一步更新状态；每次调用会用传入列表替换旧列表。",
            "parameters": {
                "type": "object",
                "properties": {
                    "todos": {
                        "type": "array",
                        "description": "按顺序排列的待办项",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": {"type": "string", "description": "可选稳定 id，省略时自动生成"},
                                "content": {"type": "string", "description": "待办内容"},
                                "status": {"type": "string", "enum": ["pending", "in_progress", "completed"], "description": "状态"}
                            },
                            "required": ["content", "status"]
                        }
                    }
                },
                "required": ["todos"]
            }
        }
    })
}

fn task_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "task",
            "description": "把独立子任务交给隔离上下文的子代理完成并返回摘要：subagent_type=explore 只读调查，general 继承父级工具集（写操作/终端仍受同样的权限审批约束）。background=true 时立即返回子任务 id，可用 task_status 查询结果；子代理不能再创建子代理。",
            "parameters": {
                "type": "object",
                "properties": {
                    "description": {"type": "string", "description": "3-5 词的任务摘要"},
                    "prompt": {"type": "string", "description": "交给子代理的完整指令与背景"},
                    "subagent_type": {"type": "string", "enum": ["explore", "general"], "description": "子代理类型，默认 explore"},
                    "background": {"type": "boolean", "description": "是否后台运行，默认 false"}
                },
                "required": ["description", "prompt"]
            }
        }
    })
}

fn session_search_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "session_search",
            "description": "搜索本机的历史会话消息（跨会话搜索用户提问与助手回复，返回命中片段、会话标题、时间和会话 id）。适合回答“上次/上周那版方案怎么定的”等需要回顾历史对话的问题；多个词用空格分隔表示同时包含，找不到时可换更短的核心词。",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "搜索关键词，空格分隔多个词表示同时包含；建议用项目名、方案名、主题词等 2-6 个核心词"},
                    "limit": {"type": "integer", "description": "返回条数，默认 8，最多 20"}
                },
                "required": ["query"]
            }
        }
    })
}

fn session_read_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "session_read",
            "description": "读取指定历史会话的对话记录（用户与助手的文本消息，按时间顺序，默认最近 40 条）。通常在 session_search 命中后调用，用于获取完整上下文。",
            "parameters": {
                "type": "object",
                "properties": {
                    "session_id": {"type": "string", "description": "会话 id（来自 session_search 结果）"},
                    "limit": {"type": "integer", "description": "读取最近多少条对话，默认 40，最多 100"}
                },
                "required": ["session_id"]
            }
        }
    })
}

fn env_probe_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "env_probe",
            "description": "复查当前运行环境（OS、shell、node/python/git 版本与 Office 相关 Python 库），结果与系统提示中的环境块一致。",
            "parameters": {
                "type": "object",
                "properties": {}
            }
        }
    })
}

fn render_preview_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "render_preview",
            "description": "回读并自检已生成的产物（pdf/docx/xlsx/pptx/图片/文本等）：返回页数、段落与表格、工作表行列等结构摘要；PDF 会用 pymupdf 渲染前几页为图片附件，Office 文档在已安装 LibreOffice 时转 PDF 再渲染，用于核对版式、分页与内容遮挡。生成或修改产物后建议调用。",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "工作区内的产物路径"},
                    "pages": {"type": "integer", "description": "渲染前几页，默认 2，最多 5"}
                },
                "required": ["path"]
            }
        }
    })
}

fn mcp_lazy_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "mcp_list",
                "description": "查看按需加载的工具清单（只返回工具名与简短用途，不含参数格式）。server 填 \"builtin\" 查看内置按需工具；省略 server 时列出内置按需工具数量和已连接的外部 MCP 服务器；指定服务器名时列出其工具，可用 query 按关键词过滤。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "server": {"type": "string", "description": "服务器名称（外部 MCP 服务器名或 id；内置按需工具填 \"builtin\"），省略时列出来源与数量"},
                        "query": {"type": "string", "description": "按工具名或描述过滤的关键词，省略时列出该来源全部工具"}
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "mcp_get",
                "description": "读取某个按需加载工具（内置按需工具或外部 MCP 工具）的完整说明和参数 JSON Schema。调用前先获取参数格式。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "server": {"type": "string", "description": "服务器名称；内置按需工具填 \"builtin\""},
                        "tool": {"type": "string", "description": "工具名（来自提示词或 mcp_list）"}
                    },
                    "required": ["server", "tool"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "mcp_call",
                "description": "调用按需加载的工具（内置按需工具或外部 MCP 工具）。先用 mcp_get 读取参数格式，再把参数对象传给 arguments。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "server": {"type": "string", "description": "服务器名称；内置按需工具填 \"builtin\""},
                        "tool": {"type": "string", "description": "工具名（来自提示词或 mcp_list）"},
                        "arguments": {"type": "object", "description": "传给该工具的参数对象，需符合 mcp_get 返回的 schema"}
                    },
                    "required": ["server", "tool"]
                }
            }
        }),
    ]
}

fn is_builtin_tool_server(server: &str) -> bool {
    server.eq_ignore_ascii_case(BUILTIN_TOOL_SERVER) || server == "内置"
}

fn find_external_route<'a>(
    tools: &'a TaskTools,
    server: &str,
    tool: &str,
) -> Option<&'a ExternalToolRoute> {
    let server = server.trim();
    let tool = tool.trim();
    tools
        .external
        .iter()
        .find(|route| {
            (route.server_name.eq_ignore_ascii_case(server) || route.server_id == server)
                && route.original_name == tool
        })
        .or_else(|| {
            tools.external.iter().find(|route| {
                (route.server_name.eq_ignore_ascii_case(server) || route.server_id == server)
                    && route.original_name.eq_ignore_ascii_case(tool)
            })
        })
}

fn deferred_builtin_name(def: &Value) -> &str {
    def["function"]["name"].as_str().unwrap_or("")
}

fn find_deferred_builtin<'a>(tools: &'a TaskTools, tool: &str) -> Option<&'a Value> {
    let tool = tool.trim();
    tools
        .deferred_builtin
        .iter()
        .find(|def| deferred_builtin_name(def) == tool)
        .or_else(|| {
            tools
                .deferred_builtin
                .iter()
                .find(|def| deferred_builtin_name(def).eq_ignore_ascii_case(tool))
        })
}

fn mcp_server_summary(tools: &TaskTools) -> String {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for route in &tools.external {
        match counts.iter_mut().find(|(name, _)| name == &route.server_name) {
            Some((_, count)) => *count += 1,
            None => counts.push((route.server_name.clone(), 1)),
        }
    }
    counts
        .into_iter()
        .map(|(name, count)| format!("{name}（{count} 个工具）"))
        .collect::<Vec<_>>()
        .join("、")
}

fn mcp_lazy_prompt(tools: &TaskTools) -> Option<String> {
    let mut lines = Vec::new();
    if !tools.deferred_builtin.is_empty() {
        let names: Vec<&str> = tools
            .deferred_builtin
            .iter()
            .filter_map(|def| def["function"]["name"].as_str())
            .collect();
        lines.push(format!(
            "- 内置按需工具：{}。调用前先 mcp_get(server=\"builtin\", tool=\"工具名\") 读取参数格式，再用 mcp_call 调用。",
            names.join("、")
        ));
    }
    if !tools.external.is_empty() {
        lines.push(format!(
            "- 外部 MCP：{}。先用 mcp_list(server=\"服务器名\", query=\"关键词\") 查看工具名与用途，再用 mcp_get 读取参数格式、mcp_call 调用。",
            mcp_server_summary(tools)
        ));
    }
    if lines.is_empty() {
        return None;
    }
    Some(format!(
        "\n\n## 按需加载的工具\n以下工具未随请求附带参数格式，需要时再加载；与任务无关时不要调用。\n{}",
        lines.join("\n")
    ))
}

fn run_mcp_list(tools: &TaskTools, args: &Value) -> ToolOutcome {
    let server = args
        .get("server")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if server.is_empty() {
        let mut lines = Vec::new();
        if !tools.deferred_builtin.is_empty() {
            lines.push(format!(
                "- {BUILTIN_TOOL_SERVER}：{} 个内置按需工具",
                tools.deferred_builtin.len()
            ));
        }
        let mut names: Vec<(String, usize)> = Vec::new();
        for route in &tools.external {
            match names.iter_mut().find(|(name, _)| name == &route.server_name) {
                Some((_, count)) => *count += 1,
                None => names.push((route.server_name.clone(), 1)),
            }
        }
        for (name, count) in names {
            lines.push(format!("- {name}：{count} 个工具"));
        }
        if lines.is_empty() {
            return ToolOutcome::success(
                "当前没有按需加载的工具。".to_string(),
                "无按需工具".to_string(),
            );
        }
        lines.insert(0, "按需加载的工具来源：".to_string());
        lines.push("用 mcp_list(server=\"builtin\" 或服务器名, query=\"关键词\") 查看工具名与用途。".to_string());
        return ToolOutcome::success(lines.join("\n"), "已列出工具来源".to_string());
    }
    if is_builtin_tool_server(server) {
        let matched: Vec<&Value> = tools
            .deferred_builtin
            .iter()
            .filter(|def| {
                let name = def["function"]["name"].as_str().unwrap_or("");
                let description = def["function"]["description"].as_str().unwrap_or("");
                query.is_empty()
                    || name.to_ascii_lowercase().contains(&query)
                    || description.to_ascii_lowercase().contains(&query)
            })
            .collect();
        if matched.is_empty() {
            return ToolOutcome::failed(
                format!("内置按需工具中没有匹配「{query}」的工具，可去掉 query 查看全部。"),
                "failed",
            );
        }
        let mut lines = vec![format!("{BUILTIN_TOOL_SERVER} 的内置按需工具（{} 个）：", matched.len())];
        for def in matched {
            let name = def["function"]["name"].as_str().unwrap_or("");
            let summary = truncate_chars(def["function"]["description"].as_str().unwrap_or(""), 80);
            if summary.is_empty() {
                lines.push(format!("- {name}"));
            } else {
                lines.push(format!("- {name}：{summary}"));
            }
        }
        lines.push("选定工具后用 mcp_get(server=\"builtin\", tool) 读取参数格式。".to_string());
        let text = lines.join("\n");
        return ToolOutcome::success(
            truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
            truncate_text(&text, STEP_OUTPUT_CHARS),
        );
    }
    let matched: Vec<&ExternalToolRoute> = tools
        .external
        .iter()
        .filter(|route| {
            route.server_name.eq_ignore_ascii_case(server) || route.server_id == server
        })
        .filter(|route| {
            query.is_empty()
                || route.original_name.to_ascii_lowercase().contains(&query)
                || route.description.to_ascii_lowercase().contains(&query)
        })
        .collect();
    if matched.is_empty() {
        let found_server = tools
            .external
            .iter()
            .any(|route| route.server_name.eq_ignore_ascii_case(server) || route.server_id == server);
        let message = if found_server {
            format!("服务器 {server} 没有匹配「{query}」的工具，可去掉 query 查看全部。")
        } else {
            format!("未找到 MCP 服务器：{server}。可用服务器：{}", mcp_server_summary(tools))
        };
        return ToolOutcome::failed(message, "failed");
    }
    let total = matched.len();
    let mut lines = vec![format!("{server} 的工具（{total} 个）：")];
    for route in matched.iter().take(MCP_LIST_MAX_ITEMS) {
        let summary = truncate_chars(&route.description, 80);
        if summary.is_empty() {
            lines.push(format!("- {}", route.original_name));
        } else {
            lines.push(format!("- {}：{}", route.original_name, summary));
        }
    }
    if total > MCP_LIST_MAX_ITEMS {
        lines.push(format!(
            "（仅显示前 {MCP_LIST_MAX_ITEMS} 个，还有 {} 个匹配；可用 query 缩小范围）",
            total - MCP_LIST_MAX_ITEMS
        ));
    }
    lines.push("选定工具后用 mcp_get(server, tool) 读取参数格式。".to_string());
    let text = lines.join("\n");
    ToolOutcome::success(
        truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
        truncate_text(&text, STEP_OUTPUT_CHARS),
    )
}

fn run_mcp_get(tools: &TaskTools, args: &Value) -> ToolOutcome {
    let server = args
        .get("server")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let tool = args.get("tool").and_then(Value::as_str).unwrap_or("").trim();
    if server.is_empty() || tool.is_empty() {
        return ToolOutcome::failed("mcp_get 需要 server 和 tool 参数，可先用 mcp_list 查看。".to_string(), "failed");
    }
    if is_builtin_tool_server(server) {
        let Some(def) = find_deferred_builtin(tools, tool) else {
            return ToolOutcome::failed(
                format!("未找到内置按需工具：{tool}。可先用 mcp_list(server=\"builtin\") 确认工具名。"),
                "failed",
            );
        };
        let function = &def["function"];
        let name = function["name"].as_str().unwrap_or(tool);
        let description = function["description"].as_str().unwrap_or("").trim();
        let description = if description.is_empty() { "（无描述）" } else { description };
        let params = function.get("parameters").cloned().unwrap_or_else(|| json!({}));
        let text = format!(
            "{BUILTIN_TOOL_SERVER}/{name}：{description}\n\n参数 Schema：\n{}\n\n调用方式：mcp_call(server=\"{BUILTIN_TOOL_SERVER}\", tool=\"{name}\", arguments={{...}})",
            serde_json::to_string_pretty(&params).unwrap_or_else(|_| "{}".to_string())
        );
        return ToolOutcome::success(
            truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
            truncate_text(&text, STEP_OUTPUT_CHARS),
        );
    }
    let Some(route) = find_external_route(tools, server, tool) else {
        return ToolOutcome::failed(
            format!("未找到 MCP 工具：{server}/{tool}。先用 mcp_list 确认服务器和工具名。"),
            "failed",
        );
    };
    let description = if route.description.trim().is_empty() {
        "（无描述）"
    } else {
        route.description.trim()
    };
    let text = format!(
        "{}/{}：{description}\n\n参数 Schema：\n{}\n\n调用方式：mcp_call(server=\"{}\", tool=\"{}\", arguments={{...}})",
        route.server_name,
        route.original_name,
        serde_json::to_string_pretty(&route.schema).unwrap_or_else(|_| "{}".to_string()),
        route.server_name,
        route.original_name
    );
    ToolOutcome::success(
        truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
        truncate_text(&text, STEP_OUTPUT_CHARS),
    )
}

fn generate_image_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "generate_image",
            "description": "使用已配置的生图模型生成图片（文生图/参考图编辑），当前会话或被 @ 的机器人绑定模型优先，否则用全局默认。可用于配图、海报、封面等。有工作区时结果保存到工作区 generated/ 目录并登记为产物，无工作区时保存到临时目录并登记为产物；返回文件路径；支持视觉的模型会直接收到生成的图片。机器人已开启的能力会自动放行，否则按权限规则审批；可能产生费用，未明确需要时不要批量生成。",
            "parameters": {
                "type": "object",
                "properties": {
                    "prompt": {"type": "string", "description": "画面描述/编辑指令，尽量具体"},
                    "images": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "可选，参考图或待编辑图片路径（工作区相对路径；无工作区时可用绝对路径），最多 10 张"
                    },
                    "size": {"type": "string", "description": "可选，输出尺寸，如 1024x1024 或服务商档位 2K；与 aspect_ratio 二选一即可"},
                    "aspect_ratio": {"type": "string", "description": "可选，宽高比，如 1:1、16:9、9:16、4:3"},
                    "count": {"type": "integer", "description": "生成张数，默认 1，最多 4"},
                    "seed": {"type": "integer", "description": "可选，随机种子"}
                },
                "required": ["prompt"]
            }
        }
    })
}

fn generate_video_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "generate_video",
            "description": "使用已配置的生视频模型生成短视频（文生视频或以图片为首帧的图生视频），当前会话或被 @ 的机器人绑定模型优先，否则用全局默认。生成通常需要 1-5 分钟；有工作区时结果保存到工作区 generated/ 目录并登记为产物，可在右侧「产物」面板播放，无工作区时保存到临时目录并登记为产物。机器人已开启的能力会自动放行，否则按权限规则审批；按条计费，未明确需要时不要调用。",
            "parameters": {
                "type": "object",
                "properties": {
                    "prompt": {"type": "string", "description": "视频画面与动作描述"},
                    "image": {"type": "string", "description": "可选，首帧图片路径（工作区相对路径；无工作区时可用绝对路径）"},
                    "aspect_ratio": {"type": "string", "description": "可选，宽高比，如 16:9、9:16、1:1"},
                    "duration": {"type": "integer", "description": "可选，时长（秒），以所选模型支持范围为准，常见 5 或 10"},
                    "resolution": {"type": "string", "description": "可选，分辨率档位，如 480P、720P、1080P"},
                    "seed": {"type": "integer", "description": "可选，随机种子"}
                },
                "required": ["prompt"]
            }
        }
    })
}

fn browser_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "browser_open",
                "description": "在内置浏览器中打开 http/https 网页（复用右侧浏览器面板，操作过程用户可见）。静态页面优先用 web_fetch；需要登录态、JS 渲染或点击流程时使用浏览器工具。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": {"type": "string", "description": "要打开的网页地址"}
                    },
                    "required": ["url"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "browser_snapshot",
                "description": "获取当前浏览器页面的快照：标题、网址、可交互元素编号（ref）与页面文本。点击或输入前先调用它获取最新 ref；操作后重新快照确认结果。",
                "parameters": {"type": "object", "properties": {}}
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "browser_click",
                "description": "点击当前浏览器页面中指定 ref 的元素（ref 来自最近一次 browser_snapshot）。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ref": {"type": "string", "description": "元素编号，例如 e3"}
                    },
                    "required": ["ref"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "browser_type",
                "description": "向当前浏览器页面中指定 ref 的输入框/文本域/下拉框写入内容；submit=true 时回车并提交表单。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ref": {"type": "string", "description": "输入元素编号，例如 e5"},
                        "text": {"type": "string", "description": "要输入的内容"},
                        "submit": {"type": "boolean", "description": "输入后是否提交，默认 false"}
                    },
                    "required": ["ref", "text"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "browser_press",
                "description": "向当前浏览器页面发送按键，例如 Enter、Escape、Tab、Shift+Tab、ArrowDown、Backspace。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "key": {"type": "string", "description": "按键名，例如 Enter"}
                    },
                    "required": ["key"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "browser_extract",
                "description": "提取当前浏览器页面的标题、网址与可见正文文本（最多约 12000 字），适合读取交互后的页面内容。",
                "parameters": {"type": "object", "properties": {}}
            }
        }),
    ]
}

fn task_status_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "task_status",
            "description": "查询后台子任务（task 的 background=true）的状态与结果。",
            "parameters": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "后台子任务 id"}
                },
                "required": ["id"]
            }
        }
    })
}

fn format_history_time(raw: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|value| {
            value
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| raw.to_string())
}

fn run_session_search(state: &AppState, args: &Value) -> ToolOutcome {
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if query.is_empty() {
        return ToolOutcome::failed("session_search 缺少 query 参数".to_string(), "failed");
    }
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(8)
        .clamp(1, 20) as u32;
    let hits = match state.db.search_session_history(query, limit) {
        Ok(hits) => hits,
        Err(error) => {
            return ToolOutcome::failed(format!("搜索历史会话失败：{error}"), "failed");
        }
    };
    if hits.is_empty() {
        let text = format!(
            "未在历史会话中找到与「{query}」匹配的消息。可以换用更短的核心词（如项目名、方案名、主题词）后重试。"
        );
        return ToolOutcome::success(
            truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
            truncate_text(&text, STEP_OUTPUT_CHARS),
        );
    }
    let mut lines = vec![format!("找到 {} 条历史消息（关键词：{query}）：", hits.len())];
    for (index, hit) in hits.iter().enumerate() {
        let role = if hit.role == "user" { "用户" } else { "助手" };
        let title = if hit.session_title.trim().is_empty() {
            "未命名会话"
        } else {
            hit.session_title.trim()
        };
        lines.push(format!(
            "{}. [{}] 《{}》· {role} · 会话 id: {}\n   {}",
            index + 1,
            format_history_time(&hit.created_at),
            title,
            hit.session_id,
            hit.snippet.trim().replace(['\r', '\n'], " ")
        ));
    }
    lines.push("需要查看某个会话的完整上下文时，用 session_read 传入会话 id。".to_string());
    let text = lines.join("\n");
    ToolOutcome::success(
        truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
        truncate_text(&text, STEP_OUTPUT_CHARS),
    )
}

fn run_session_read(state: &AppState, args: &Value) -> ToolOutcome {
    let session_id = args
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if session_id.is_empty() {
        return ToolOutcome::failed("session_read 缺少 session_id 参数".to_string(), "failed");
    }
    let session = match state.db.get_session(session_id) {
        Ok(Some(session)) => session,
        Ok(None) => return ToolOutcome::failed(format!("会话不存在：{session_id}"), "failed"),
        Err(error) => return ToolOutcome::failed(format!("读取会话失败：{error}"), "failed"),
    };
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(40)
        .clamp(1, 100) as usize;
    let messages = match state.db.list_messages(session_id) {
        Ok(messages) => messages,
        Err(error) => return ToolOutcome::failed(format!("读取会话消息失败：{error}"), "failed"),
    };
    let visible: Vec<&Message> = messages
        .iter()
        .filter(|message| {
            matches!(message.role.as_str(), "user" | "assistant")
                && !message.content.trim().is_empty()
        })
        .collect();
    if visible.is_empty() {
        let text = format!("会话 {session_id} 没有可读的对话文本。");
        return ToolOutcome::success(
            truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
            truncate_text(&text, STEP_OUTPUT_CHARS),
        );
    }
    let total = visible.len();
    let start = total.saturating_sub(limit);
    let slice = &visible[start..];
    let title = if session.title.trim().is_empty() {
        "未命名会话"
    } else {
        session.title.trim()
    };
    let mut lines = vec![format!(
        "会话《{title}》id: {}（共 {total} 条对话，显示最近 {} 条）：",
        session.id,
        slice.len()
    )];
    for message in slice {
        let role = if message.role == "user" { "用户" } else { "助手" };
        let content = truncate_chars(message.content.trim(), 1500);
        lines.push(format!(
            "[{}] {role}：{content}",
            format_history_time(&message.created_at)
        ));
    }
    if start > 0 {
        lines.push(format!("（更早的 {start} 条对话未显示）"));
    }
    let text = lines.join("\n\n");
    ToolOutcome::success(
        truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
        truncate_text(&text, STEP_OUTPUT_CHARS),
    )
}

async fn run_render_preview(state: &AppState, tools: &TaskTools, args: &Value) -> ToolOutcome {
    let raw_path = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if raw_path.is_empty() {
        return ToolOutcome::failed("render_preview 缺少 path 参数".to_string(), "failed");
    }
    let (canonical, _display) = match mcp::resolve_existing(&tools.workspace, raw_path) {
        Ok(value) => value,
        Err(message) => return ToolOutcome::failed(message, "failed"),
    };
    if !canonical.is_file() {
        return ToolOutcome::failed(format!("文件不存在：{raw_path}"), "failed");
    }
    let name = canonical
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(raw_path)
        .to_string();
    let pages = args
        .get("pages")
        .and_then(Value::as_u64)
        .unwrap_or(2)
        .clamp(1, 5) as usize;
    let out_dir = state
        .screenshots_root
        .join(format!("render-{}", crate::models::new_id()));
    let vision = tools.provider.vision;
    let path_for_task = canonical.clone();
    let name_for_task = name.clone();
    let out_for_task = out_dir.clone();
    let rendered = tokio::task::spawn_blocking(move || {
        crate::preview::render(&path_for_task, &name_for_task, pages, vision, &out_for_task)
    })
    .await;
    match rendered {
        Ok(Ok(result)) => {
            let mut text = result.summary;
            let mut attachments: Vec<MessageAttachment> = Vec::new();
            for image in result.images {
                let path = image.to_string_lossy().to_string();
                let mime = crate::attachments::mime_for_name(&path).to_string();
                attachments.push(MessageAttachment { mime, path });
            }
            if attachments.is_empty() {
                let _ = std::fs::remove_dir_all(&out_dir);
            }
            if !attachments.is_empty() && !vision {
                text.push_str("\n（当前模型未开启视觉能力，页图未作为附件发送。）");
            }
            let step_output = truncate_text(&text, STEP_OUTPUT_CHARS);
            ToolOutcome::success_with_attachments(
                truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                step_output,
                attachments,
            )
        }
        Ok(Err(message)) => ToolOutcome::failed(
            truncate_text(&format!("render_preview 失败：{message}"), MODEL_TOOL_OUTPUT_CHARS),
            "failed",
        ),
        Err(error) => ToolOutcome::failed(
            format!("render_preview 执行失败：{error}"),
            "failed",
        ),
    }
}

fn run_todo_write(
    sink: &EventSink,
    state: &AppState,
    session_id: &str,
    task_id: &str,
    args: &Value,
) -> ToolOutcome {
    let Some(items) = args.get("todos").and_then(Value::as_array) else {
        return ToolOutcome::failed("todo_write 缺少 todos 数组".to_string(), "failed");
    };
    if items.len() > 50 {
        return ToolOutcome::failed("todo 数量过多（上限 50）".to_string(), "failed");
    }
    let mut todos: Vec<Todo> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let content = item
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if content.is_empty() {
            continue;
        }
        let status = match item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("pending")
            .trim()
        {
            "in_progress" => "in_progress",
            "completed" => "completed",
            _ => "pending",
        };
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("todo-{}", index + 1));
        todos.push(Todo {
            id,
            content: truncate_chars(content, 300),
            status: status.to_string(),
        });
    }
    match state.db.set_task_todos(task_id, &todos) {
        Ok(saved) => {
            emit(
                sink,
                AgentEvent::TodoUpdated {
                    session_id: session_id.to_string(),
                    task_id: task_id.to_string(),
                    todos: saved.clone(),
                },
            );
            let _ = emit_task(sink, state, task_id);
            let mut text = format!("已更新任务计划（{} 项）：", saved.len());
            for todo in &saved {
                let mark = match todo.status.as_str() {
                    "completed" => "[x]",
                    "in_progress" => "[>]",
                    _ => "[ ]",
                };
                text.push_str(&format!("\n{mark} {} {}", todo.content, todo.status));
            }
            ToolOutcome::success(truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS), truncate_text(&text, STEP_OUTPUT_CHARS))
        }
        Err(error) => ToolOutcome::failed(format!("保存任务计划失败：{error}"), "failed"),
    }
}

fn run_task_status(tools: &TaskTools, args: &Value) -> ToolOutcome {
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if id.is_empty() {
        return ToolOutcome::failed("task_status 缺少 id 参数".to_string(), "failed");
    }
    let guard = tools.background.lock().unwrap_or_else(|e| e.into_inner());
    match guard.get(id) {
        Some(task) if task.status == "running" => ToolOutcome::success(
            format!("后台子任务 {id} 仍在运行，请稍后再查。"),
            "运行中".to_string(),
        ),
        Some(task) => {
            let text = format!("后台子任务 {id} 已完成：\n{}", task.output);
            ToolOutcome::success(
                truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                truncate_text(&task.output, STEP_OUTPUT_CHARS),
            )
        }
        None => ToolOutcome::failed(format!("未找到后台子任务：{id}"), "failed"),
    }
}

async fn run_explore_subagent(
    state: &AppState,
    tools: &TaskTools,
    question: &str,
) -> ToolOutcome {
    let sub_tools = match tools.peer.list_all_tools().await {
        Ok(all) => {
            let visible: Vec<_> = all
                .into_iter()
                .filter(|tool| {
                    let name = tool.name.as_ref();
                    matches!(name, "file_list" | "file_read" | "grep" | "glob")
                        || (tools.web_search_enabled && is_web_tool(name))
                })
                .collect();
            openai_tools(&visible)
        }
        Err(error) => {
            return ToolOutcome::failed(format!("探索子代理读取工具列表失败：{error}"), "failed");
        }
    };
    let mut messages = vec![
        json!({"role": "system", "content": EXPLORE_SYSTEM_PROMPT}),
        json!({"role": "user", "content": question}),
    ];
    let mut last_content = String::new();
    let mut usage = TokenUsage::default();
    for _ in 0..EXPLORE_MAX_ROUNDS {
        let outcome =
            match llm::stream_chat(&tools.client, &tools.provider, &messages, &sub_tools, |_| {})
                .await
            {
                Ok(outcome) => outcome,
                Err(error) => {
                    return ToolOutcome::failed(format!("探索子代理调用失败：{error}"), "failed")
                        .with_usage(usage);
                }
            };
        usage.input += outcome.input_tokens.unwrap_or(0) as i64;
        usage.output += outcome.output_token_count() as i64;
        usage.cached += outcome.cached_tokens.unwrap_or(0) as i64;
        usage.reasoning += outcome.reasoning_tokens.unwrap_or(0) as i64;
        if let Some(stream_error) = outcome.error.as_deref() {
            if !outcome.content.trim().is_empty() {
                last_content = outcome.content.clone();
            }
            let _ = last_content;
            return ToolOutcome::failed(format!("探索子代理{stream_error}"), "failed")
                .with_usage(usage);
        }
        if !outcome.content.trim().is_empty() {
            last_content = outcome.content.clone();
        }
        if outcome.tool_calls.is_empty() {
            let text = outcome.content.trim().to_string();
            if text.is_empty() {
                return ToolOutcome::failed("探索子代理没有返回内容".to_string(), "failed")
                    .with_usage(usage);
            }
            return ToolOutcome {
                model_text: truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                step_status: "completed".to_string(),
                step_output: truncate_text(&text, STEP_OUTPUT_CHARS),
                attachments: Vec::new(),
                usage,
            };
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
        let content_value = if outcome.content.trim().is_empty() {
            Value::Null
        } else {
            json!(outcome.content)
        };
        let mut assistant_message = json!({
            "role": "assistant",
            "content": content_value,
            "tool_calls": stored_calls
        });
        if llm::is_deepseek(&tools.provider.base_url) && !outcome.reasoning.trim().is_empty() {
            assistant_message["reasoning_content"] = json!(outcome.reasoning);
        }
        messages.push(assistant_message);
        for call in &outcome.tool_calls {
            let parsed_args =
                serde_json::from_str::<Value>(&call.arguments).unwrap_or_else(|_| json!({}));
            let text = match call.name.as_str() {
                "file_list" | "file_read" | "grep" | "glob" => {
                    match mcp::call_tool(&tools.peer, &call.name, &parsed_args).await {
                        Ok((text, false)) => text,
                        Ok((text, true)) => format!("工具执行失败：{text}"),
                        Err(error) => format!("工具执行失败：{error}"),
                    }
                }
                "web_search" if tools.web_search_enabled => {
                    run_web_search(&tools.client, state, &parsed_args)
                        .await
                        .model_text
                }
                "web_fetch" if tools.web_search_enabled => {
                    run_web_fetch(&parsed_args).await.model_text
                }
                other => format!("子代理无权调用工具：{other}"),
            };
            messages.push(json!({
                "role": "tool",
                "tool_call_id": call.id,
                "content": truncate_text(&text, EXPLORE_TOOL_OUTPUT_CHARS)
            }));
        }
    }
    let note = if last_content.trim().is_empty() {
        "探索子代理达到轮数上限仍未得出结论，请缩小问题范围后重试。".to_string()
    } else {
        format!(
            "探索子代理达到轮数上限，阶段性结论：\n{}",
            last_content.trim()
        )
    };
    ToolOutcome {
        model_text: truncate_text(&note, MODEL_TOOL_OUTPUT_CHARS),
        step_status: "completed".to_string(),
        step_output: truncate_text(&note, STEP_OUTPUT_CHARS),
        attachments: Vec::new(),
        usage,
    }
}

async fn run_general_subagent(
    sink: &EventSink,
    state: &AppState,
    tools: &TaskTools,
    session_id: &str,
    task_id: &str,
    description: &str,
    prompt: &str,
) -> ToolOutcome {
    let roots = match mcp::load_roots(&tools.workspace) {
        Ok(roots) => roots,
        Err(error) => return ToolOutcome::failed(error, "failed"),
    };
    let mut sub_tools: Vec<Value> = Vec::new();
    match tools.peer.list_all_tools().await {
        Ok(all) => {
            let visible: Vec<_> = all
                .into_iter()
                .filter(|tool| {
                    let name = tool.name.as_ref();
                    if computer::is_tool(name) {
                        // 子代理结果只回传文本，无法附带截图，因此不向其开放电脑控制工具。
                        false
                    } else if is_web_tool(name) {
                        tools.web_search_enabled
                    } else {
                        !roots.is_empty()
                    }
                })
                .filter(|tool| !is_deferred_builtin_tool(tool.name.as_ref()))
                .collect();
            if !visible.is_empty() {
                sub_tools.extend(openai_tools(&visible));
            }
        }
        Err(error) => {
            return ToolOutcome::failed(format!("子代理读取工具列表失败：{error}"), "failed");
        }
    }
    if !roots.is_empty() {
        sub_tools.push(todo_tool_definition());
    }
    if !tools.external.is_empty() || !tools.deferred_builtin.is_empty() {
        sub_tools.extend(mcp_lazy_tool_definitions());
    }
    if tools.skill_tools_enabled && !roots.is_empty() {
        sub_tools.extend(skills::skill_tool_definitions());
    }
    if tools.rule_tools_enabled {
        sub_tools.push(rules::rule_tool_definition());
    }
    sub_tools.push(rules::memory_tool_definition());
    let mut system_prompt = GENERAL_SYSTEM_PROMPT.to_string();
    if let Some(always) = tools.rules.always_prompt() {
        system_prompt.push_str(&always);
    }
    if let Some(decision) = tools.rules.model_decision_prompt() {
        system_prompt.push_str(&decision);
    }
    if let Some(section) = mcp_lazy_prompt(tools) {
        system_prompt.push_str(&section);
    }
    let user_content = if description.trim().is_empty() {
        prompt.to_string()
    } else {
        format!("子任务：{}\n\n{prompt}", description.trim())
    };
    let mut messages = vec![
        json!({"role": "system", "content": system_prompt}),
        json!({"role": "user", "content": user_content}),
    ];
    let child_tools = tools.with_depth(tools.depth + 1);
    let mut last_content = String::new();
    let mut usage = TokenUsage::default();
    for _ in 0..GENERAL_MAX_ROUNDS {
        let outcome =
            match llm::stream_chat(&tools.client, &tools.provider, &messages, &sub_tools, |_| {})
                .await
            {
                Ok(outcome) => outcome,
                Err(error) => {
                    return ToolOutcome::failed(format!("通用子代理调用失败：{error}"), "failed")
                        .with_usage(usage);
                }
            };
        usage.input += outcome.input_tokens.unwrap_or(0) as i64;
        usage.output += outcome.output_token_count() as i64;
        usage.cached += outcome.cached_tokens.unwrap_or(0) as i64;
        usage.reasoning += outcome.reasoning_tokens.unwrap_or(0) as i64;
        if let Some(stream_error) = outcome.error.as_deref() {
            if !outcome.content.trim().is_empty() {
                last_content = outcome.content.clone();
            }
            let _ = last_content;
            return ToolOutcome::failed(format!("通用子代理{stream_error}"), "failed")
                .with_usage(usage);
        }
        if !outcome.content.trim().is_empty() {
            last_content = outcome.content.clone();
        }
        if outcome.tool_calls.is_empty() {
            let text = outcome.content.trim().to_string();
            if text.is_empty() {
                return ToolOutcome::failed("通用子代理没有返回内容".to_string(), "failed")
                    .with_usage(usage);
            }
            return ToolOutcome {
                model_text: truncate_text(&text, SUBAGENT_OUTPUT_CHARS),
                step_status: "completed".to_string(),
                step_output: truncate_text(&text, STEP_OUTPUT_CHARS),
                attachments: Vec::new(),
                usage,
            };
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
        let content_value = if outcome.content.trim().is_empty() {
            Value::Null
        } else {
            json!(outcome.content)
        };
        let mut assistant_message = json!({
            "role": "assistant",
            "content": content_value,
            "tool_calls": stored_calls
        });
        if llm::is_deepseek(&tools.provider.base_url) && !outcome.reasoning.trim().is_empty() {
            assistant_message["reasoning_content"] = json!(outcome.reasoning);
        }
        messages.push(assistant_message);
        for call in &outcome.tool_calls {
            let tool_outcome =
                execute_tool(sink, state, &child_tools, session_id, task_id, call.clone()).await;
            usage.input += tool_outcome.usage.input;
            usage.output += tool_outcome.usage.output;
            usage.cached += tool_outcome.usage.cached;
            usage.reasoning += tool_outcome.usage.reasoning;
            let text = if tool_outcome.step_status == "completed" {
                tool_outcome.model_text
            } else {
                format!("工具执行未成功：{}", tool_outcome.model_text)
            };
            messages.push(json!({
                "role": "tool",
                "tool_call_id": call.id,
                "content": truncate_text(&text, EXPLORE_TOOL_OUTPUT_CHARS)
            }));
        }
    }
    let note = if last_content.trim().is_empty() {
        "通用子代理达到轮数上限仍未完成，请缩小任务范围后重试。".to_string()
    } else {
        format!(
            "通用子代理达到轮数上限，阶段性结果：\n{}",
            last_content.trim()
        )
    };
    ToolOutcome {
        model_text: truncate_text(&note, SUBAGENT_OUTPUT_CHARS),
        step_status: "completed".to_string(),
        step_output: truncate_text(&note, STEP_OUTPUT_CHARS),
        attachments: Vec::new(),
        usage,
    }
}

async fn run_subagent(
    sink: &EventSink,
    state: &AppState,
    tools: &TaskTools,
    session_id: &str,
    task_id: &str,
    subtype: &str,
    description: &str,
    prompt: &str,
) -> ToolOutcome {
    if subtype == "general" {
        run_general_subagent(sink, state, tools, session_id, task_id, description, prompt).await
    } else {
        let question = if description.trim().is_empty() {
            prompt.to_string()
        } else {
            format!("任务：{}\n\n{prompt}", description.trim())
        };
        run_explore_subagent(state, tools, &question).await
    }
}

async fn run_task_tool(
    sink: &EventSink,
    state: &AppState,
    tools: &TaskTools,
    session_id: &str,
    task_id: &str,
    args: &Value,
) -> ToolOutcome {
    let description = args
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let prompt = args
        .get("prompt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if prompt.is_empty() {
        return ToolOutcome::failed("task 缺少 prompt 参数".to_string(), "failed");
    }
    let subtype = match args
        .get("subagent_type")
        .and_then(Value::as_str)
        .unwrap_or("explore")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "general" => "general",
        _ => "explore",
    };
    let background = args
        .get("background")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !background {
        return run_subagent(
            sink, state, tools, session_id, task_id, subtype, &description, &prompt,
        )
        .await;
    }
    let id = new_id();
    tools
        .background
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            id.clone(),
            BackgroundTaskState {
                status: "running".to_string(),
                output: String::new(),
            },
        );
    let sink = sink.clone();
    let state = state.clone();
    let child_tools = tools.clone();
    let session_id = session_id.to_string();
    let task_id = task_id.to_string();
    let bg_id = id.clone();
    let bg_map = tools.background.clone();
    let description_clone = description.clone();
    tokio::spawn(async move {
        let outcome = run_subagent(
            &sink,
            &state,
            &child_tools,
            &session_id,
            &task_id,
            subtype,
            &description_clone,
            &prompt,
        )
        .await;
        let mut guard = bg_map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(&bg_id) {
            entry.status = "completed".to_string();
            entry.output = outcome.model_text;
        }
    });
    let label = if description.is_empty() {
        subtype.to_string()
    } else {
        format!("{subtype}：{description}")
    };
    ToolOutcome::success(
        format!("已在后台启动子任务 id={id}（{label}）。可继续其他工作，稍后用 task_status 查询结果。"),
        "后台子任务已启动".to_string(),
    )
}

fn emit_process_update(
    sink: &EventSink,
    info: &crate::process::ProcessInfo,
    delta: Option<String>,
    cursor: u64,
) {
    emit(
        sink,
        AgentEvent::ProcessUpdated {
            session_id: info.session_id.clone(),
            task_id: info.task_id.clone(),
            process: ProcessSnapshot::from_info(info),
            delta,
            cursor,
        },
    );
}

async fn run_process_tool(
    sink: &EventSink,
    state: &AppState,
    tools: &TaskTools,
    session_id: &str,
    task_id: &str,
    step_id: &str,
    name: &str,
    args: &Value,
) -> ToolOutcome {
    let arg_str = |key: &str| -> String {
        args.get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string()
    };
    match name {
        "process_start" => {
            let command = arg_str("command");
            if command.is_empty() {
                return ToolOutcome::failed("process_start 缺少 command 参数".to_string(), "failed");
            }
            let reason = args
                .get("reason")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            let roots = match mcp::load_roots(&tools.workspace) {
                Ok(roots) if !roots.is_empty() => roots,
                Ok(_) => return ToolOutcome::failed("尚未选择工作区，无法启动进程".to_string(), "failed"),
                Err(error) => return ToolOutcome::failed(error, "failed"),
            };
            let cwd_rel = arg_str("cwd");
            let cwd = if cwd_rel.is_empty() {
                roots[0].path.clone()
            } else {
                match mcp::resolve_existing_in(&roots, &cwd_rel) {
                    Ok((_, target, _)) if target.is_dir() => target,
                    Ok(_) => return ToolOutcome::failed(format!("cwd 不是目录：{cwd_rel}"), "failed"),
                    Err(error) => return ToolOutcome::failed(error, "failed"),
                }
            };
            let cwd_display = cwd.to_string_lossy().to_string();
            let mode = approval_mode(&state.db);
            let decision = state.permissions.decide("process_start", args, mode);
            let (approved, rule_source) = match decision {
                Decision::Allow { rule_source } => (true, rule_source),
                Decision::Deny {
                    reason: deny_reason,
                    rule_source,
                } => {
                    let audit_id = state
                        .db
                        .insert_audit(NewAudit {
                            session_id,
                            task_id: Some(task_id),
                            tool: "process_start",
                            command: &command,
                            cwd: &cwd_display,
                            decision: "denied",
                            rule_source: Some(&rule_source),
                        })
                        .unwrap_or_default();
                    if !audit_id.is_empty() {
                        let _ = state.db.update_audit_result(
                            &audit_id,
                            None,
                            0,
                            &truncate_chars(&deny_reason, 400),
                        );
                    }
                    let _ = state
                        .db
                        .set_step_status(step_id, "denied", Some(&deny_reason));
                    let _ = emit_task(sink, state, task_id);
                    if state.is_unattended(task_id) {
                        state.abort_task(
                            task_id,
                            format!("无人值守运行：操作被安全规则禁止（{deny_reason}），已终止本次运行。"),
                        );
                    }
                    return ToolOutcome {
                        model_text: format!(
                            "该命令被安全规则禁止执行：{deny_reason}。不要尝试绕过；请向用户说明或改用其他方案。"
                        ),
                        step_status: "denied".to_string(),
                        step_output: deny_reason,
                        attachments: Vec::new(),
                        usage: TokenUsage::default(),
                    };
                }
                Decision::Ask {
                    reason: decide_reason,
                    rule_source,
                } => {
                    let (allowed, remember) = request_approval(
                        sink,
                        state,
                        session_id,
                        task_id,
                        step_id,
                        "terminal",
                        "process_start",
                        command.clone(),
                        cwd_display.clone(),
                        reason.or(Some(decide_reason)),
                        Some(rule_source.clone()),
                        None,
                    )
                    .await;
                    let rule_source = if allowed {
                        match remember_scope(&remember) {
                            Some(scope) => state
                                .permissions
                                .remember("process_start", Some(&command), scope)
                                .unwrap_or(rule_source),
                            None => rule_source,
                        }
                    } else {
                        rule_source
                    };
                    (allowed, rule_source)
                }
            };
            let audit_id = state
                .db
                .insert_audit(NewAudit {
                    session_id,
                    task_id: Some(task_id),
                    tool: "process_start",
                    command: &command,
                    cwd: &cwd_display,
                    decision: if approved { "allowed" } else { "denied" },
                    rule_source: Some(&rule_source),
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
                        "用户拒绝了这次进程启动。不要重复同一命令；请说明情况，或改用不需要该命令的方案。"
                            .to_string(),
                    step_status: "denied".to_string(),
                    step_output: "用户拒绝执行".to_string(),
                    attachments: Vec::new(),
                    usage: TokenUsage::default(),
                };
            }
            let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
            let _ = state.db.set_step_status(step_id, "running", None);
            let _ = emit_task(sink, state, task_id);
            let keep_alive = args
                .get("keep_alive")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let shell = arg_str("shell");
            let label = arg_str("label");
            let started = state.processes.start(
                task_id,
                session_id,
                &command,
                &cwd,
                if shell.is_empty() { None } else { Some(shell.as_str()) },
                if label.is_empty() { None } else { Some(label.as_str()) },
                keep_alive,
            );
            match started {
                Ok((info, chunk)) => {
                    let secrets = permissions::collect_secrets(&state.db, &state.config);
                    let output = if chunk.text.trim().is_empty() {
                        "（暂无输出）".to_string()
                    } else {
                        permissions::redact_secrets(&chunk.text, &secrets)
                    };
                    let status = if chunk.running {
                        "运行中".to_string()
                    } else {
                        format!(
                            "已退出（退出码 {}）",
                            chunk
                                .exit_code
                                .map(|code| code.to_string())
                                .unwrap_or_else(|| "未知".to_string())
                        )
                    };
                    if !audit_id.is_empty() {
                        let _ = state.db.update_audit_result(
                            &audit_id,
                            chunk.exit_code,
                            0,
                            &truncate_chars(&output, 400),
                        );
                    }
                    emit_process_update(sink, &info, Some(output.clone()), chunk.cursor);
                    let text = format!(
                        "后台进程已启动：process_id={}\n状态：{status}\n输出：\n{output}\nnext_cursor={}\n提示：用 process_output 传入 cursor 增量读取输出；交互输入用 process_input；结束后用 process_stop。任务结束时默认自动终止该进程{}。",
                        info.id,
                        chunk.cursor,
                        if keep_alive { "（keep_alive=true，将保留）" } else { "" }
                    );
                    ToolOutcome::success(
                        truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                        truncate_text(&text, STEP_OUTPUT_CHARS),
                    )
                }
                Err(error) => {
                    let message = error.to_string();
                    if !audit_id.is_empty() {
                        let _ = state.db.update_audit_result(
                            &audit_id,
                            None,
                            0,
                            &truncate_chars(&message, 400),
                        );
                    }
                    let _ = emit_task(sink, state, task_id);
                    ToolOutcome::failed(message, "failed")
                }
            }
        }
        "process_output" => {
            let process_id = arg_str("process_id");
            if process_id.is_empty() {
                return ToolOutcome::failed("process_output 缺少 process_id 参数".to_string(), "failed");
            }
            let cursor = args.get("cursor").and_then(Value::as_u64);
            let wait_ms = args.get("wait_ms").and_then(Value::as_u64);
            let max_chars = args.get("max_chars").and_then(Value::as_u64).map(|v| v as usize);
            match state.processes.read(&process_id, cursor, wait_ms, max_chars) {
                Ok(chunk) => {
                    let status = if chunk.running {
                        "运行中".to_string()
                    } else {
                        format!(
                            "已退出（退出码 {}）",
                            chunk
                                .exit_code
                                .map(|code| code.to_string())
                                .unwrap_or_else(|| "未知".to_string())
                        )
                    };
                    let secrets = permissions::collect_secrets(&state.db, &state.config);
                    let body = if chunk.text.trim().is_empty() {
                        "（没有新的输出）".to_string()
                    } else {
                        permissions::redact_secrets(&chunk.text, &secrets)
                    };
                    let text = format!(
                        "进程 {process_id}：{status}\n{body}\nnext_cursor={}",
                        chunk.cursor
                    );
                    if let Ok(info) = state.processes.info(&process_id) {
                        let delta = if chunk.text.trim().is_empty() {
                            None
                        } else {
                            Some(body.clone())
                        };
                        emit_process_update(sink, &info, delta, chunk.cursor);
                    }
                    ToolOutcome::success(
                        truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                        truncate_text(&text, STEP_OUTPUT_CHARS),
                    )
                }
                Err(error) => ToolOutcome::failed(error.to_string(), "failed"),
            }
        }
        "process_input" => {
            let process_id = arg_str("process_id");
            if process_id.is_empty() {
                return ToolOutcome::failed("process_input 缺少 process_id 参数".to_string(), "failed");
            }
            let data = args.get("data").and_then(Value::as_str).unwrap_or("");
            match state.processes.input(&process_id, data) {
                Ok(()) => ToolOutcome::success(
                    format!("已向进程 {process_id} 写入 {} 字节。", data.len()),
                    "已写入输入".to_string(),
                ),
                Err(error) => ToolOutcome::failed(error.to_string(), "failed"),
            }
        }
        "process_signal" => {
            let process_id = arg_str("process_id");
            if process_id.is_empty() {
                return ToolOutcome::failed("process_signal 缺少 process_id 参数".to_string(), "failed");
            }
            let signal = arg_str("signal");
            let result = match signal.as_str() {
                "interrupt" => state
                    .processes
                    .interrupt(&process_id)
                    .map(|_| "已发送中断信号（Ctrl-C 风格）。".to_string()),
                "terminate" | "kill" => state.processes.stop(&process_id).map(|info| {
                    format!(
                        "已结束进程 {}（退出码 {}）。",
                        info.id,
                        info.exit_code
                            .map(|code| code.to_string())
                            .unwrap_or_else(|| "无".to_string())
                    )
                }),
                other => Err(AppError::msg(format!(
                    "不支持的信号：{other}（可用 interrupt 或 terminate）"
                ))),
            };
            match result {
                Ok(text) => {
                    if let Ok(info) = state.processes.info(&process_id) {
                        emit_process_update(sink, &info, None, 0);
                    }
                    ToolOutcome::success(text.clone(), text)
                }
                Err(error) => ToolOutcome::failed(error.to_string(), "failed"),
            }
        }
        "process_stop" => {
            let process_id = arg_str("process_id");
            if process_id.is_empty() {
                return ToolOutcome::failed("process_stop 缺少 process_id 参数".to_string(), "failed");
            }
            let _ = state.db.insert_audit(NewAudit {
                session_id,
                task_id: Some(task_id),
                tool: "process_stop",
                command: &format!("stop {process_id}"),
                cwd: "",
                decision: "allowed",
                rule_source: None,
            });
            match state.processes.stop(&process_id) {
                Ok(info) => {
                    emit_process_update(sink, &info, None, 0);
                    let text = format!(
                        "已结束进程 {}（状态：{}，退出码：{}）。",
                        info.id,
                        info.status,
                        info.exit_code
                            .map(|code| code.to_string())
                            .unwrap_or_else(|| "无".to_string())
                    );
                    ToolOutcome::success(text.clone(), text)
                }
                Err(error) => ToolOutcome::failed(error.to_string(), "failed"),
            }
        }
        "process_list" => {
            let list = state.processes.list(None, Some(session_id));
            if list.is_empty() {
                return ToolOutcome::success("当前任务没有后台进程。".to_string(), "无后台进程".to_string());
            }
            let mut text = format!("当前任务的后台进程（{} 个）：", list.len());
            for info in &list {
                text.push_str(&format!(
                    "\n- {} [{}] {}（{}，启动于 {}）",
                    info.id, info.status, info.label, info.command, info.started_at
                ));
            }
            ToolOutcome::success(truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS), truncate_text(&text, STEP_OUTPUT_CHARS))
        }
        other => ToolOutcome::failed(format!("未知进程工具：{other}"), "failed"),
    }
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

#[allow(clippy::too_many_arguments)]
fn human_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn allow_by_bot_ability(decision: Decision, allowed: bool) -> Decision {
    if allowed && let Decision::Ask { .. } = decision {
        return Decision::Allow {
            rule_source: "bot:ability".to_string(),
        };
    }
    decision
}

fn resolve_generation_media_model(
    state: &AppState,
    kind: &str,
    bounds: &[ModelRef],
) -> AppResult<Option<(MediaProvider, String)>> {
    for bound in bounds {
        if let Some(pair) = state.config.bound_media_model(kind, bound)? {
            return Ok(Some(pair));
        }
    }
    state.config.active_media_model(kind)
}

async fn run_generation_tool(
    sink: &EventSink,
    state: &AppState,
    tools: &TaskTools,
    session_id: &str,
    task_id: &str,
    step_id: &str,
    kind: &str,
    raw_args: &Value,
) -> ToolOutcome {
    let is_image = kind == MODEL_KIND_IMAGE;
    let tool_name = if is_image { "generate_image" } else { "generate_video" };
    let fail = |message: String| ToolOutcome::failed(message, "failed");
    let prompt = raw_args
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    if is_image && prompt.is_empty() {
        return fail("generate_image 缺少 prompt 参数".to_string());
    }
    let bounds = if is_image {
        &tools.image_models
    } else {
        &tools.video_models
    };
    let kind_label = if is_image { "生图" } else { "生视频" };
    let (provider, model_id) = match resolve_generation_media_model(state, kind, bounds) {
        Ok(Some(pair)) => pair,
        Ok(None) => {
            return fail(format!(
                "尚未配置{kind_label}模型：请在「设置 → 图视频生成」中添加{kind_label}模型并设为默认，或在机器人设置中绑定{kind_label}模型"
            ));
        }
        Err(error) => return fail(format!("读取生成模型配置失败：{error}")),
    };
    let media = match crate::generation::media_config(&provider, &model_id) {
        Ok(media) => media,
        Err(error) => return fail(error.to_string()),
    };
    let model_display = provider.display_name_for(&model_id);

    let mut raw_paths: Vec<String> = Vec::new();
    if let Some(items) = raw_args.get("images").and_then(Value::as_array) {
        for item in items {
            if let Some(path) = item.as_str().map(str::trim).filter(|value| !value.is_empty()) {
                raw_paths.push(path.to_string());
            }
        }
    }
    if let Some(path) = raw_args
        .get("image")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        raw_paths.push(path.to_string());
    }
    let workspace_empty = tools
        .workspace
        .read()
        .map(|roots| roots.is_empty())
        .unwrap_or(true);
    let mut reference_images = Vec::new();
    for raw in &raw_paths {
        let resolved = if workspace_empty && Path::new(raw).is_absolute() {
            Path::new(raw)
                .canonicalize()
                .map_err(|error| format!("参考图不可用：{raw}（{error}）"))
                .and_then(|path| {
                    if path.is_file() {
                        Ok(path)
                    } else {
                        Err(format!("参考图不是文件：{raw}"))
                    }
                })
        } else {
            mcp::resolve_existing(&tools.workspace, raw)
                .map_err(|message| format!("参考图不可用：{message}"))
                .and_then(|(path, _)| {
                    if path.is_file() {
                        Ok(path)
                    } else {
                        Err(format!("参考图不是文件：{raw}"))
                    }
                })
        };
        match resolved {
            Ok(path) => reference_images.push(path),
            Err(message) => return fail(message),
        }
    }
    if reference_images.len() > 10 {
        return fail("参考图最多 10 张".to_string());
    }
    if !is_image && prompt.is_empty() && reference_images.is_empty() {
        return fail("generate_video 需要提供 prompt 或首帧图片".to_string());
    }
    let request = crate::generation::GenerateRequest {
        prompt,
        reference_images,
        size: raw_args.get("size").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string),
        aspect_ratio: raw_args.get("aspect_ratio").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string),
        count: raw_args
            .get("count")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .clamp(1, 4) as u32,
        duration: raw_args
            .get("duration")
            .and_then(Value::as_u64)
            .map(|value| value.clamp(1, 60) as u32),
        resolution: raw_args.get("resolution").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string),
        seed: raw_args.get("seed").and_then(Value::as_i64),
    };

    let kind_label = if is_image { "图片" } else { "视频" };
    let command = format!(
        "生成{kind_label} · {model_display} · {}",
        truncate_chars(&request.prompt, 80)
    );
    let cwd = if is_image { "图像生成" } else { "视频生成" }.to_string();
    let reason = Some(format!(
        "调用 {}/{} 生成{kind_label}（按次计费，可能产生费用）",
        provider.name, model_display
    ));
    let mode = approval_mode(&state.db);
    let decision = state.permissions.decide(tool_name, raw_args, mode);
    let ability_allowed = if is_image {
        tools.bot_ability(|a| a.image)
    } else {
        tools.bot_ability(|a| a.video)
    };
    let decision = allow_by_bot_ability(decision, ability_allowed);
    let (approved, rule_source) = match decision {
        Decision::Allow { rule_source } => (true, rule_source),
        Decision::Deny {
            reason: deny_reason,
            rule_source,
        } => {
            let audit_id = state
                .db
                .insert_audit(NewAudit {
                    session_id,
                    task_id: Some(task_id),
                    tool: tool_name,
                    command: &command,
                    cwd: &cwd,
                    decision: "denied",
                    rule_source: Some(&rule_source),
                })
                .unwrap_or_default();
            if !audit_id.is_empty() {
                let _ = state
                    .db
                    .update_audit_result(&audit_id, None, 0, &truncate_chars(&deny_reason, 400));
            }
            let _ = state
                .db
                .set_step_status(step_id, "denied", Some(&deny_reason));
            let _ = emit_task(sink, state, task_id);
            if state.is_unattended(task_id) {
                state.abort_task(
                    task_id,
                    format!("无人值守运行：操作被安全规则禁止（{deny_reason}），已终止本次运行。"),
                );
            }
            return ToolOutcome {
                model_text: format!(
                    "该生成操作被安全规则禁止：{deny_reason}。不要尝试绕过；请向用户说明或改用其他方案。"
                ),
                step_status: "denied".to_string(),
                step_output: deny_reason,
                attachments: Vec::new(),
                usage: TokenUsage::default(),
            };
        }
        Decision::Ask {
            reason: decide_reason,
            rule_source,
        } => {
            let (allowed, remember) = request_approval(
                sink,
                state,
                session_id,
                task_id,
                step_id,
                "generation",
                tool_name,
                command.clone(),
                cwd.clone(),
                reason.or(Some(decide_reason)),
                Some(rule_source.clone()),
                None,
            )
            .await;
            let rule_source = if allowed {
                match remember_scope(&remember) {
                    Some(scope) => state
                        .permissions
                        .remember(tool_name, None, scope)
                        .unwrap_or(rule_source),
                    None => rule_source,
                }
            } else {
                rule_source
            };
            (allowed, rule_source)
        }
    };
    let audit_id = state
        .db
        .insert_audit(NewAudit {
            session_id,
            task_id: Some(task_id),
            tool: tool_name,
            command: &command,
            cwd: &cwd,
            decision: if approved { "allowed" } else { "denied" },
            rule_source: Some(&rule_source),
        })
        .unwrap_or_default();
    if !approved {
        let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
        let _ = state
            .db
            .set_step_status(step_id, "denied", Some("用户拒绝执行"));
        let _ = emit_task(sink, state, task_id);
        return ToolOutcome {
            model_text: format!(
                "用户拒绝了这次{kind_label}生成请求。不要重复相同调用；请向用户说明情况，或在用户确认后再试。"
            ),
            step_status: "denied".to_string(),
            step_output: "用户拒绝执行".to_string(),
            attachments: Vec::new(),
            usage: TokenUsage::default(),
        };
    }
    let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
    let _ = state.db.set_step_status(step_id, "running", None);
    let _ = emit_task(sink, state, task_id);
    let started = Instant::now();
    let result: AppResult<Vec<crate::generation::GeneratedMedia>> = if is_image {
        crate::generation::generate_image(&tools.client, &media, &request).await
    } else {
        let cancel_state = state.clone();
        let cancel_task = task_id.to_string();
        let is_cancelled = move || cancel_state.is_task_cancelled(&cancel_task);
        crate::generation::generate_video(&tools.client, &media, &request, &is_cancelled)
            .await
            .map(|item| vec![item])
    };
    let duration_ms = started.elapsed().as_millis() as i64;
    match result {
        Ok(items) => {
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
            let saved = (|| -> Result<Vec<(String, PathBuf, usize)>, String> {
                let mut out = Vec::new();
                for (index, item) in items.iter().enumerate() {
                    let suffix = if items.len() > 1 {
                        format!("-{}", index + 1)
                    } else {
                        String::new()
                    };
                    let short: String = crate::models::new_id().chars().take(8).collect();
                    let stem = if is_image { "image" } else { "video" };
                    let file_name = format!(
                        "{stem}-{stamp}-{short}{suffix}.{}",
                        item.extension
                    );
                    if workspace_empty {
                        let dir = std::env::temp_dir().join("openwork-generated");
                        std::fs::create_dir_all(&dir)
                            .map_err(|error| format!("创建输出目录失败：{error}"))?;
                        let path = dir.join(file_name);
                        std::fs::write(&path, &item.bytes)
                            .map_err(|error| format!("写入生成文件失败：{error}"))?;
                        let display = path.to_string_lossy().to_string();
                        if let Err(error) = register_artifact_file(
                            sink,
                            state,
                            session_id,
                            task_id,
                            &path,
                            &display,
                        ) {
                            eprintln!("[openwork] failed to register artifact: {error}");
                        }
                        out.push((display, path, item.bytes.len()));
                        continue;
                    }
                    let relative = format!("generated/{file_name}");
                    let (path, resolved_relative) =
                        mcp::resolve_for_write(&tools.workspace, &relative)?;
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent)
                            .map_err(|error| format!("创建输出目录失败：{error}"))?;
                    }
                    std::fs::write(&path, &item.bytes)
                        .map_err(|error| format!("写入生成文件失败：{error}"))?;
                    register_artifact(
                        sink,
                        state,
                        &tools.workspace,
                        session_id,
                        task_id,
                        &resolved_relative,
                    );
                    out.push((resolved_relative, path, item.bytes.len()));
                }
                Ok(out)
            })();
            match saved {
                Ok(saved) => {
                    let mut lines = Vec::new();
                    let mut attachments = Vec::new();
                    for (relative, path, size) in &saved {
                        lines.push(format!("- {relative}（{}）", human_bytes(*size)));
                        if is_image && tools.provider.vision && attachments.len() < 2 {
                            let mime = crate::attachments::mime_for_name(relative).to_string();
                            attachments.push(MessageAttachment {
                                mime,
                                path: path.to_string_lossy().to_string(),
                            });
                        }
                    }
                    let mut text = format!(
                        "已用 {model_display} 生成{}：\n{}",
                        if is_image { "图片" } else { "视频" },
                        lines.join("\n")
                    );
                    if is_image && !attachments.is_empty() {
                        text.push_str("\n已作为附件提供，可直接查看图片内容。");
                    }
                    if workspace_empty {
                        text.push_str("\n当前会话未绑定工作区，文件保存在临时目录，已登记为产物。");
                    } else if !is_image {
                        text.push_str("\n文件已登记为产物，用户可在右侧「产物」面板播放。");
                    }
                    text.push_str(
                        "\n交付文件会在回复末尾自动展示；除非用户询问位置，回复中不要粘贴完整本地路径或重复列出文件清单。",
                    );
                    if !audit_id.is_empty() {
                        let _ = state.db.update_audit_result(
                            &audit_id,
                            Some(0),
                            duration_ms,
                            &truncate_chars(&text, 400),
                        );
                    }
                    let _ = emit_task(sink, state, task_id);
                    ToolOutcome::success_with_attachments(
                        truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                        truncate_text(&text, STEP_OUTPUT_CHARS),
                        attachments,
                    )
                }
                Err(message) => {
                    if !audit_id.is_empty() {
                        let _ = state.db.update_audit_result(
                            &audit_id,
                            Some(1),
                            duration_ms,
                            &truncate_chars(&message, 400),
                        );
                    }
                    let _ = emit_task(sink, state, task_id);
                    fail(format!("保存生成结果失败：{message}"))
                }
            }
        }
        Err(error) => {
            let cancelled = state.is_task_cancelled(task_id);
            let message = if cancelled {
                format!("已取消{kind_label}生成")
            } else {
                format!("{kind_label}生成失败：{error}")
            };
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    Some(1),
                    duration_ms,
                    &truncate_chars(&message, 400),
                );
            }
            let _ = emit_task(sink, state, task_id);
            ToolOutcome::failed(
                truncate_text(&message, MODEL_TOOL_OUTPUT_CHARS),
                if cancelled { "cancelled" } else { "failed" },
            )
        }
    }
}

async fn run_browser_tool(
    sink: &EventSink,
    state: &AppState,
    tools: &TaskTools,
    session_id: &str,
    task_id: &str,
    step_id: &str,
    tool: &str,
    raw_args: &Value,
) -> ToolOutcome {
    let command = browser::summarize(tool, raw_args);
    let cwd = "内置浏览器".to_string();
    let mode = approval_mode(&state.db);
    let decision = state.permissions.decide(tool, raw_args, mode);
    let decision = allow_by_bot_ability(decision, tools.bot_ability(|a| a.browser));
    let (approved, rule_source) = match decision {
        Decision::Allow { rule_source } => (true, rule_source),
        Decision::Deny {
            reason: deny_reason,
            rule_source,
        } => {
            let audit_id = state
                .db
                .insert_audit(NewAudit {
                    session_id,
                    task_id: Some(task_id),
                    tool,
                    command: &command,
                    cwd: &cwd,
                    decision: "denied",
                    rule_source: Some(&rule_source),
                })
                .unwrap_or_default();
            if !audit_id.is_empty() {
                let _ = state
                    .db
                    .update_audit_result(&audit_id, None, 0, &truncate_chars(&deny_reason, 400));
            }
            let _ = state
                .db
                .set_step_status(step_id, "denied", Some(&deny_reason));
            let _ = emit_task(sink, state, task_id);
            if state.is_unattended(task_id) {
                state.abort_task(
                    task_id,
                    format!("无人值守运行：操作被安全规则禁止（{deny_reason}），已终止本次运行。"),
                );
            }
            return ToolOutcome {
                model_text: format!(
                    "该浏览器操作被安全规则禁止：{deny_reason}。不要尝试绕过；请向用户说明或改用其他方案。"
                ),
                step_status: "denied".to_string(),
                step_output: deny_reason,
                attachments: Vec::new(),
                usage: TokenUsage::default(),
            };
        }
        Decision::Ask {
            reason: decide_reason,
            rule_source,
        } => {
            let (allowed, remember) = request_approval(
                sink,
                state,
                session_id,
                task_id,
                step_id,
                "browser",
                tool,
                command.clone(),
                cwd.clone(),
                Some(decide_reason),
                Some(rule_source.clone()),
                None,
            )
            .await;
            let rule_source = if allowed {
                match remember_scope(&remember) {
                    Some(scope) => state
                        .permissions
                        .remember(tool, None, scope)
                        .unwrap_or(rule_source),
                    None => rule_source,
                }
            } else {
                rule_source
            };
            (allowed, rule_source)
        }
    };
    let audit_id = state
        .db
        .insert_audit(NewAudit {
            session_id,
            task_id: Some(task_id),
            tool,
            command: &command,
            cwd: &cwd,
            decision: if approved { "allowed" } else { "denied" },
            rule_source: Some(&rule_source),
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
                "用户拒绝了这次浏览器操作。不要重复同一操作；请说明情况，或改用不需要该操作的方案。"
                    .to_string(),
            step_status: "denied".to_string(),
            step_output: "用户拒绝执行".to_string(),
            attachments: Vec::new(),
            usage: TokenUsage::default(),
        };
    }
    let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
    let _ = state.db.set_step_status(step_id, "running", None);
    let _ = emit_task(sink, state, task_id);
    let started = Instant::now();
    let result = browser::execute_agent_tool(tool, raw_args).await;
    let duration_ms = started.elapsed().as_millis() as i64;
    let outcome = match result {
        Ok(text) => {
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    Some(0),
                    duration_ms,
                    &truncate_chars(&text, 400),
                );
            }
            ToolOutcome::success(
                truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                truncate_text(&text, STEP_OUTPUT_CHARS),
            )
        }
        Err(message) => {
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    Some(1),
                    duration_ms,
                    &truncate_chars(&message, 400),
                );
            }
            ToolOutcome::failed(
                truncate_text(&format!("浏览器操作失败：{message}"), MODEL_TOOL_OUTPUT_CHARS),
                "failed",
            )
        }
    };
    let _ = emit_task(sink, state, task_id);
    outcome
}

#[allow(clippy::too_many_arguments)]
async fn run_computer_tool(
    sink: &EventSink,
    state: &AppState,
    tools: &TaskTools,
    session_id: &str,
    task_id: &str,
    step_id: &str,
    tool: &str,
    raw_args: &Value,
) -> ToolOutcome {
    if !computer::enabled(&state.db) {
        return ToolOutcome::failed(
            "电脑控制功能未开启：请在「设置 → 运行与工具」中打开电脑控制开关后再试。".to_string(),
            "failed",
        );
    }
    let command = computer::summarize(tool, raw_args);
    let cwd = "本机桌面".to_string();
    let mode = approval_mode(&state.db);
    let decision = state.permissions.decide(tool, raw_args, mode);
    let decision = allow_by_bot_ability(decision, tools.bot_ability(|a| a.computer));
    let (approved, rule_source) = match decision {
        Decision::Allow { rule_source } => (true, rule_source),
        Decision::Deny {
            reason: deny_reason,
            rule_source,
        } => {
            let audit_id = state
                .db
                .insert_audit(NewAudit {
                    session_id,
                    task_id: Some(task_id),
                    tool,
                    command: &command,
                    cwd: &cwd,
                    decision: "denied",
                    rule_source: Some(&rule_source),
                })
                .unwrap_or_default();
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    None,
                    0,
                    &truncate_chars(&deny_reason, 400),
                );
            }
            let _ = state
                .db
                .set_step_status(step_id, "denied", Some(&deny_reason));
            let _ = emit_task(sink, state, task_id);
            if state.is_unattended(task_id) {
                state.abort_task(
                    task_id,
                    format!("无人值守运行：操作被安全规则禁止（{deny_reason}），已终止本次运行。"),
                );
            }
            return ToolOutcome {
                model_text: format!(
                    "该电脑操作被安全规则禁止：{deny_reason}。不要尝试绕过；请向用户说明或改用其他方案。"
                ),
                step_status: "denied".to_string(),
                step_output: deny_reason,
                attachments: Vec::new(),
                usage: TokenUsage::default(),
            };
        }
        Decision::Ask {
            reason: decide_reason,
            rule_source,
        } => {
            let (allowed, remember) = request_approval(
                sink,
                state,
                session_id,
                task_id,
                step_id,
                "computer",
                tool,
                command.clone(),
                cwd.clone(),
                Some(decide_reason),
                Some(rule_source.clone()),
                None,
            )
            .await;
            let rule_source = if allowed {
                match remember_scope(&remember) {
                    Some(scope) => state
                        .permissions
                        .remember(tool, None, scope)
                        .unwrap_or(rule_source),
                    None => rule_source,
                }
            } else {
                rule_source
            };
            (allowed, rule_source)
        }
    };
    let audit_id = state
        .db
        .insert_audit(NewAudit {
            session_id,
            task_id: Some(task_id),
            tool,
            command: &command,
            cwd: &cwd,
            decision: if approved { "allowed" } else { "denied" },
            rule_source: Some(&rule_source),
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
                "用户拒绝了这次电脑操作。不要重复同一操作；请说明情况，或改用不需要该操作的方案。"
                    .to_string(),
            step_status: "denied".to_string(),
            step_output: "用户拒绝执行".to_string(),
            attachments: Vec::new(),
            usage: TokenUsage::default(),
        };
    }
    let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
    let _ = state.db.set_step_status(step_id, "running", None);
    let _ = emit_task(sink, state, task_id);

    let started = Instant::now();
    let tool_name = tool.to_string();
    let args_clone = raw_args.clone();
    let result = tokio::task::spawn_blocking(move || computer::execute(&tool_name, &args_clone))
        .await;
    let duration_ms = started.elapsed().as_millis() as i64;
    let outcome = match result {
        Ok(Ok(output)) => {
            let mut text = output.text;
            let mut attachments: Vec<MessageAttachment> = Vec::new();
            if let Some(image) = output.image {
                if tools.provider.vision {
                    match computer::save_screenshot(
                        &state.screenshots_root,
                        &image.bytes,
                        image.mime,
                    ) {
                        Ok(path) => {
                            attachments.push(MessageAttachment {
                                mime: image.mime.to_string(),
                                path: path.to_string_lossy().to_string(),
                            });
                            text.push_str("\n截图已作为附件随本结果提供，请直接查看图像内容。");
                        }
                        Err(error) => text.push_str(&format!("\n截图保存失败：{error}")),
                    }
                } else {
                    text.push_str(
                        "\n当前模型未启用视觉能力（vision），无法查看截图内容；可在模型设置中为当前模型开启“视觉”能力或切换支持视觉的模型。",
                    );
                }
            }
            let step_output = truncate_text(&text, STEP_OUTPUT_CHARS);
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    Some(0),
                    duration_ms,
                    &truncate_chars(&text, 400),
                );
            }
            ToolOutcome::success_with_attachments(
                truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                step_output,
                attachments,
            )
        }
        Ok(Err(message)) => {
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    Some(1),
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
            let message = format!("电脑控制执行异常：{error}");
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

fn run_rule_read(rules: &RuleRegistry, args: &Value) -> ToolOutcome {
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if name.is_empty() {
        return ToolOutcome::failed("rule_read 缺少 name 参数".to_string(), "failed");
    }
    match rules.read(name) {
        Ok(text) => ToolOutcome::success(
            truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
            truncate_text(&text, STEP_OUTPUT_CHARS),
        ),
        Err(error) => ToolOutcome::failed(error, "failed"),
    }
}

fn resolve_memory_path(
    state: &AppState,
    roots: &[WorkspaceRoot],
    bot_id: Option<&str>,
    scope: &str,
    root_label: Option<&str>,
) -> Result<(PathBuf, String), String> {
    match scope {
        "user" => Ok((
            rules::user_memory_path(&state.memory_root),
            "用户记忆".to_string(),
        )),
        "bot" => match bot_id {
            Some(id) => Ok((
                rules::bot_memory_path(&state.memory_root, id),
                "工作记忆".to_string(),
            )),
            None => Err("当前会话不是机器人会话，没有工作记忆".to_string()),
        },
        "project" => {
            let root = match root_label.map(str::trim).filter(|label| !label.is_empty()) {
                Some(label) => roots
                    .iter()
                    .find(|root| root.label == label)
                    .ok_or_else(|| format!("工作区文件夹不存在：{label}"))?,
                None => roots
                    .first()
                    .ok_or_else(|| "当前任务没有工作区，无法读写项目记忆".to_string())?,
            };
            Ok((
                rules::project_memory_path(&root.path),
                format!("项目记忆（{}）", root.label),
            ))
        }
        other => Err(format!("未知的记忆作用域：{other}")),
    }
}

async fn run_memory_tool(
    state: &AppState,
    tools: &TaskTools,
    session_id: &str,
    task_id: &str,
    args: &Value,
) -> ToolOutcome {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("read")
        .trim();
    let scope = args
        .get("scope")
        .and_then(Value::as_str)
        .unwrap_or("user")
        .trim();
    let root_label = args.get("root").and_then(Value::as_str);
    let roots = tools.context_roots.as_slice();
    match action {
        "read" => {
            if scope == "project" && roots.is_empty() {
                return ToolOutcome::failed(
                    "当前任务没有工作区，无法读取项目记忆".to_string(),
                    "failed",
                );
            }
            let mut parts: Vec<String> = Vec::new();
            if scope == "bot" {
                let Some(bot_id) = tools.bot_id.as_deref() else {
                    return ToolOutcome::failed(
                        "当前会话不是机器人会话，无法读取工作记忆".to_string(),
                        "failed",
                    );
                };
                let path = rules::bot_memory_path(&state.memory_root, bot_id);
                let content = std::fs::read_to_string(&path).unwrap_or_default();
                parts.push(format!(
                    "【工作记忆】\n{}",
                    if content.trim().is_empty() {
                        "（空）"
                    } else {
                        content.trim()
                    }
                ));
            } else if scope == "user" || scope.is_empty() {
                let path = rules::user_memory_path(&state.memory_root);
                let content = std::fs::read_to_string(&path).unwrap_or_default();
                parts.push(format!(
                    "【用户记忆】\n{}",
                    if content.trim().is_empty() {
                        "（空）"
                    } else {
                        content.trim()
                    }
                ));
            } else if scope == "project" {
                let targets: Vec<&WorkspaceRoot> = match root_label.map(str::trim).filter(|v| !v.is_empty()) {
                    Some(label) => roots.iter().filter(|root| root.label == label).collect(),
                    None => roots.iter().collect(),
                };
                if targets.is_empty() {
                    return ToolOutcome::failed("工作区文件夹不存在".to_string(), "failed");
                }
                for root in targets {
                    let path = rules::project_memory_path(&root.path);
                    let content = std::fs::read_to_string(&path).unwrap_or_default();
                    parts.push(format!(
                        "【项目记忆（{}）】\n{}",
                        root.label,
                        if content.trim().is_empty() {
                            "（空）"
                        } else {
                            content.trim()
                        }
                    ));
                }
            } else {
                return ToolOutcome::failed(format!("未知的记忆作用域：{scope}"), "failed");
            }
            let text = parts.join("\n\n");
            ToolOutcome::success(
                truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                truncate_text(&text, STEP_OUTPUT_CHARS),
            )
        }
        "append" | "replace" => {
            let content = args
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if content.is_empty() {
                return ToolOutcome::failed("缺少 content 参数".to_string(), "failed");
            }
            let (path, label) =
                match resolve_memory_path(state, roots, tools.bot_id.as_deref(), scope, root_label) {
                    Ok(found) => found,
                    Err(error) => return ToolOutcome::failed(error, "failed"),
                };
            let result = if action == "append" {
                rules::append_memory(&path, content)
            } else {
                let section = args
                    .get("section")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if section.is_empty() {
                    return ToolOutcome::failed("replace 缺少 section 参数".to_string(), "failed");
                }
                rules::replace_memory_section(&path, section, content)
            };
            if let Err(error) = result {
                return ToolOutcome::failed(error.to_string(), "failed");
            }
            let command = format!("{action} {scope}");
            let cwd = path
                .parent()
                .map(|parent| parent.to_string_lossy().to_string())
                .unwrap_or_default();
            let _ = state.db.insert_audit(NewAudit {
                session_id,
                task_id: Some(task_id),
                tool: MEMORY_TOOL,
                command: &command,
                cwd: &cwd,
                decision: "allowed",
                rule_source: Some(&label),
            });
            let note = if action == "append" {
                format!("已追加到{}。", label)
            } else {
                format!("已更新{}的小节。", label)
            };
            ToolOutcome::success(
                note.clone(),
                truncate_text(&note, STEP_OUTPUT_CHARS),
            )
        }
        other => ToolOutcome::failed(format!("未知的 action：{other}"), "failed"),
    }
}

fn record_touched_paths(tools: &TaskTools, tool_name: &str, args: &Value) {
    if !matches!(
        tool_name,
        "file_read"
            | "file_write"
            | "edit"
            | "file_delete"
            | "file_move"
            | "file_copy"
            | "file_mkdir"
            | "file_list"
    ) {
        return;
    }
    let mut guard = tools
        .touched_paths
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for key in ["path", "from", "to"] {
        if let Some(value) = args.get(key).and_then(Value::as_str) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                guard.insert(trimmed.to_string());
            }
        }
    }
}

async fn run_external_tool(
    sink: &EventSink,
    state: &AppState,
    tools: &TaskTools,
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
    let mode = approval_mode(&state.db);
    let decision = state.permissions.decide_external(
        &route.exposed_name,
        &route.approval_policy,
        raw_args,
        mode,
    );
    let decision = allow_by_bot_ability(
        decision,
        tools.bot_ability(|a| a.connectors.contains(&route.server_id)),
    );
    let (approved, rule_source) = match decision {
        Decision::Allow { rule_source } => (true, rule_source),
        Decision::Deny {
            reason: deny_reason,
            rule_source,
        } => {
            let audit_id = state
                .db
                .insert_audit(NewAudit {
                    session_id,
                    task_id: Some(task_id),
                    tool: "mcp",
                    command: &route.original_name,
                    cwd: &route.server_name,
                    decision: "denied",
                    rule_source: Some(&rule_source),
                })
                .unwrap_or_default();
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    None,
                    0,
                    &truncate_chars(&deny_reason, 400),
                );
            }
            let _ = state
                .db
                .set_step_status(step_id, "denied", Some(&deny_reason));
            let _ = emit_task(sink, state, task_id);
            if state.is_unattended(task_id) {
                state.abort_task(
                    task_id,
                    format!("无人值守运行：操作被安全规则禁止（{deny_reason}），已终止本次运行。"),
                );
            }
            return ToolOutcome {
                model_text: format!(
                    "该 MCP 工具调用被安全规则禁止：{deny_reason}。不要尝试绕过；请向用户说明或改用其他方案。"
                ),
                step_status: "denied".to_string(),
                step_output: deny_reason,
                attachments: Vec::new(),
                usage: TokenUsage::default(),
            };
        }
        Decision::Ask {
            reason: decide_reason,
            rule_source,
        } => {
            let (allowed, remember) = request_approval(
                sink,
                state,
                session_id,
                task_id,
                step_id,
                "mcp",
                &route.exposed_name,
                route.original_name.clone(),
                route.server_name.clone(),
                Some(decide_reason),
                Some(rule_source.clone()),
                Some((
                    route.server_name.clone(),
                    route.original_name.clone(),
                    args_preview.clone(),
                )),
            )
            .await;
            let rule_source = if allowed {
                match remember_scope(&remember) {
                    Some(scope) => state
                        .permissions
                        .remember(&route.exposed_name, None, scope)
                        .unwrap_or(rule_source),
                    None => rule_source,
                }
            } else {
                rule_source
            };
            (allowed, rule_source)
        }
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
            rule_source: Some(&rule_source),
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
            attachments: Vec::new(),
            usage: TokenUsage::default(),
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

    let secrets = permissions::collect_secrets(&state.db, &state.config);
    let outcome = match result {
        Ok((text, false)) => {
            let text = if text.trim().is_empty() {
                "（工具没有返回文本内容）".to_string()
            } else {
                permissions::redact_secrets(&text, &secrets)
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
                permissions::redact_secrets(&text, &secrets)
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

#[allow(clippy::too_many_arguments)]
async fn request_approval(
    sink: &EventSink,
    state: &AppState,
    session_id: &str,
    task_id: &str,
    step_id: &str,
    kind: &str,
    tool_name: &str,
    command: String,
    cwd: String,
    reason: Option<String>,
    rule_source: Option<String>,
    mcp: Option<(String, String, String)>,
) -> (bool, Option<String>) {
    if state.is_unattended(task_id) {
        let reason = format!(
            "无人值守运行：{tool_name}（{}）需要人工审批，已终止本次运行。可在权限设置中把它设为 allow 后重试。",
            truncate_chars(&command, 60)
        );
        state.abort_task(task_id, reason);
        return (false, Some("unattended".to_string()));
    }
    let approval_id = new_id();
    let (sender, receiver) =
        tokio::sync::oneshot::channel::<crate::state::ApprovalReply>();
    let pending_count = {
        let mut guard = state.approvals.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(
            approval_id.clone(),
            PendingApproval {
                task_id: task_id.to_string(),
                sender,
            },
        );
        guard.len()
    };
    crate::notify::sync_badge(pending_count);
    let summary = match &mcp {
        Some((server, tool, args)) => format!("{server}/{tool} {}", truncate_chars(args, 40)),
        None => format!("{tool_name}：{command}"),
    };
    crate::notify::notify_approval(&summary);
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
            kind: kind.to_string(),
            command,
            cwd,
            reason,
            mcp_server: mcp.as_ref().map(|item| item.0.clone()),
            mcp_tool: mcp.as_ref().map(|item| item.1.clone()),
            mcp_arguments: mcp.as_ref().map(|item| item.2.clone()),
            tool_name: Some(tool_name.to_string()),
            rule_source,
        },
    );
    let reply = match tokio::time::timeout(APPROVAL_TIMEOUT, receiver).await {
        Ok(Ok(reply)) => reply,
        _ => crate::state::ApprovalReply {
            allow: false,
            remember: None,
        },
    };
    if !reply.allow {
        let remaining = {
            let mut guard = state.approvals.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(&approval_id);
            guard.len()
        };
        crate::notify::sync_badge(remaining);
    }
    emit(
        sink,
        AgentEvent::ApprovalResolved {
            approval_id,
            session_id: session_id.to_string(),
            task_id: task_id.to_string(),
            approved: reply.allow,
        },
    );
    (reply.allow, reply.remember)
}

fn remember_scope(remember: &Option<String>) -> Option<&str> {
    remember
        .as_deref()
        .filter(|scope| *scope == "session" || *scope == "always")
}

async fn run_file_delete(
    sink: &EventSink,
    state: &AppState,
    tools: &TaskTools,
    session_id: &str,
    task_id: &str,
    step_id: &str,
    raw_args: &Value,
) -> ToolOutcome {
    let path_arg = raw_args
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if path_arg.is_empty() {
        return ToolOutcome::failed("file_delete 缺少 path 参数".to_string(), "failed");
    }
    let recursive = raw_args
        .get("recursive")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let roots = match mcp::load_roots(&tools.workspace) {
        Ok(roots) => roots,
        Err(error) => return ToolOutcome::failed(error, "failed"),
    };
    let display = match mcp::resolve_existing_in(&roots, &path_arg) {
        Ok((_, _, display)) => display,
        Err(error) => return ToolOutcome::failed(error, "failed"),
    };
    let cwd = roots[0].path.to_string_lossy().to_string();
    let mode = approval_mode(&state.db);
    let decision = state.permissions.decide("file_delete", raw_args, mode);
    let delete_command = if recursive {
        format!("file_delete {display}（递归）")
    } else {
        format!("file_delete {display}")
    };
    let delete_reason = Some(format!(
        "删除工作区内的{}",
        if recursive { "目录（递归）" } else { "文件或空目录" }
    ));
    let (approved, rule_source) = match decision {
        Decision::Allow { rule_source } => (true, rule_source),
        Decision::Deny {
            reason: deny_reason,
            rule_source,
        } => {
            let audit_id = state
                .db
                .insert_audit(NewAudit {
                    session_id,
                    task_id: Some(task_id),
                    tool: "file_delete",
                    command: &delete_command,
                    cwd: &cwd,
                    decision: "denied",
                    rule_source: Some(&rule_source),
                })
                .unwrap_or_default();
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    None,
                    0,
                    &truncate_chars(&deny_reason, 400),
                );
            }
            let _ = state
                .db
                .set_step_status(step_id, "denied", Some(&deny_reason));
            let _ = emit_task(sink, state, task_id);
            if state.is_unattended(task_id) {
                state.abort_task(
                    task_id,
                    format!("无人值守运行：操作被安全规则禁止（{deny_reason}），已终止本次运行。"),
                );
            }
            return ToolOutcome {
                model_text: format!(
                    "该文件删除被安全规则禁止：{deny_reason}。不要尝试绕过；请向用户说明或改用其他方案。"
                ),
                step_status: "denied".to_string(),
                step_output: deny_reason,
                attachments: Vec::new(),
                usage: TokenUsage::default(),
            };
        }
        Decision::Ask {
            reason: decide_reason,
            rule_source,
        } => {
            let (allowed, remember) = request_approval(
                sink,
                state,
                session_id,
                task_id,
                step_id,
                "file",
                "file_delete",
                delete_command.clone(),
                cwd.clone(),
                delete_reason.or(Some(decide_reason)),
                Some(rule_source.clone()),
                None,
            )
            .await;
            let rule_source = if allowed {
                match remember_scope(&remember) {
                    Some(scope) => state
                        .permissions
                        .remember("file_delete", None, scope)
                        .unwrap_or(rule_source),
                    None => rule_source,
                }
            } else {
                rule_source
            };
            (allowed, rule_source)
        }
    };
    let audit_id = state
        .db
        .insert_audit(NewAudit {
            session_id,
            task_id: Some(task_id),
            tool: "file_delete",
            command: &format!("file_delete {display}"),
            cwd: &cwd,
            decision: if approved { "allowed" } else { "denied" },
            rule_source: Some(&rule_source),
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
                "用户拒绝了这次文件删除。不要重复同一操作；请说明情况，或改用不需要删除的方案。"
                    .to_string(),
            step_status: "denied".to_string(),
            step_output: "用户拒绝执行".to_string(),
            attachments: Vec::new(),
            usage: TokenUsage::default(),
        };
    }
    let _ = state.db.set_task_status(task_id, TASK_RUNNING, None);
    let _ = state.db.set_step_status(step_id, "running", None);
    let _ = emit_task(sink, state, task_id);

    let started = Instant::now();
    let result = mcp::call_tool(&tools.peer, "file_delete", raw_args).await;
    let duration_ms = started.elapsed().as_millis() as i64;
    match result {
        Ok((text, false)) => {
            if !audit_id.is_empty() {
                let _ = state.db.update_audit_result(
                    &audit_id,
                    Some(0),
                    duration_ms,
                    &truncate_chars(&text, 400),
                );
            }
            let _ = emit_task(sink, state, task_id);
            ToolOutcome::success(
                truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                truncate_text(&text, STEP_OUTPUT_CHARS),
            )
        }
        Ok((text, true)) => {
            let message = if text.trim().is_empty() {
                "file_delete 执行失败".to_string()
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
            let _ = emit_task(sink, state, task_id);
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
            let _ = emit_task(sink, state, task_id);
            ToolOutcome::failed(truncate_text(&message, MODEL_TOOL_OUTPUT_CHARS), "failed")
        }
    }
}

fn repeated_read_hint(tools: &TaskTools, args: &Value) -> Option<String> {
    let path = args.get("path").and_then(Value::as_str)?;
    let key = format!(
        "{}|{}|{}|{}|{}",
        path,
        args.get("start_line").and_then(Value::as_u64).unwrap_or(0),
        args.get("end_line").and_then(Value::as_u64).unwrap_or(0),
        args.get("page_start").and_then(Value::as_u64).unwrap_or(0),
        args.get("page_end").and_then(Value::as_u64).unwrap_or(0),
    );
    let (target, _) = mcp::resolve_existing(&tools.workspace, path).ok()?;
    let meta = std::fs::metadata(&target).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let fingerprint = (meta.len(), mtime);
    let mut guard = tools.reads.lock().unwrap_or_else(|e| e.into_inner());
    if guard.get(&key) == Some(&fingerprint) {
        return Some(
            "（提示：本任务中已读取过该文件的相同范围且内容未变化，请直接使用此前结果，勿重复读取。）"
                .to_string(),
        );
    }
    guard.insert(key, fingerprint);
    None
}

fn execute_tool<'a>(
    sink: &'a EventSink,
    state: &'a AppState,
    tools: &'a TaskTools,
    session_id: &'a str,
    task_id: &'a str,
    call: ToolCall,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ToolOutcome> + Send + 'a>> {
    Box::pin(async move {
    let parsed_args = serde_json::from_str::<Value>(&call.arguments).unwrap_or_else(|_| json!({}));
    record_touched_paths(tools, &call.name, &parsed_args);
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

    let baseline = if matches!(call.name.as_str(), "file_write" | "edit" | "file_delete") {
        parsed_args
            .get("path")
            .and_then(Value::as_str)
            .and_then(|path| capture_file_baseline(&tools.workspace, &call.name, path))
    } else {
        None
    };
    if let Some(baseline) = &baseline {
        ensure_baseline_snapshot(&state.snapshots_root, task_id, &tools.file_changes, baseline);
    }

    let outcome = match call.name.as_str() {
        "file_delete" => {
            let outcome =
                run_file_delete(sink, state, tools, session_id, task_id, &step.id, &parsed_args)
                    .await;
            if outcome.step_status == "completed"
                && let Some(baseline) = &baseline
            {
                record_file_change(
                    sink,
                    state,
                    &tools.file_changes,
                    session_id,
                    task_id,
                    baseline,
                    true,
                );
            }
            outcome
        }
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
        name if computer::is_tool(name) => {
            run_computer_tool(
                sink,
                state,
                tools,
                session_id,
                task_id,
                &step.id,
                name,
                &parsed_args,
            )
            .await
        }
        SKILL_TOOL_READ => run_skill_read(&tools.skills, &parsed_args).await,
        SKILL_TOOL_LIST_FILES => run_skill_list_files(&tools.skills, &parsed_args),
        RULE_TOOL_READ => run_rule_read(&tools.rules, &parsed_args),
        MEMORY_TOOL => run_memory_tool(state, tools, session_id, task_id, &parsed_args).await,
        "todo_write" => {
            if tools.depth > 0 {
                ToolOutcome::failed("子代理不能更新任务计划".to_string(), "failed")
            } else {
                run_todo_write(sink, state, session_id, task_id, &parsed_args)
            }
        }
        "task_status" => run_task_status(tools, &parsed_args),
        "session_search" => run_session_search(state, &parsed_args),
        "session_read" => run_session_read(state, &parsed_args),
        "env_probe" => {
            let summary = crate::runtime::env_summary();
            ToolOutcome::success(
                truncate_text(&summary, MODEL_TOOL_OUTPUT_CHARS),
                truncate_text(&summary, STEP_OUTPUT_CHARS),
            )
        }
        "render_preview" => run_render_preview(state, tools, &parsed_args).await,
        "mcp_list" => run_mcp_list(tools, &parsed_args),
        "mcp_get" => run_mcp_get(tools, &parsed_args),
        "mcp_call" => {
            let server = parsed_args
                .get("server")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let tool = parsed_args
                .get("tool")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if server.is_empty() || tool.is_empty() {
                ToolOutcome::failed(
                    "mcp_call 需要 server 和 tool 参数，可先用 mcp_list 查看。".to_string(),
                    "failed",
                )
            } else {
                let call_args = match parsed_args.get("arguments") {
                    None | Some(Value::Null) => Ok(json!({})),
                    Some(Value::Object(map)) => Ok(Value::Object(map.clone())),
                    Some(Value::String(raw)) => serde_json::from_str::<Value>(raw)
                        .ok()
                        .filter(Value::is_object)
                        .ok_or_else(|| "arguments 需要是合法的 JSON 对象".to_string()),
                    Some(_) => Err("arguments 需要是 JSON 对象".to_string()),
                };
                match call_args {
                    Err(message) => ToolOutcome::failed(message, "failed"),
                    Ok(call_args) if is_builtin_tool_server(server) => {
                        if find_deferred_builtin(tools, tool).is_none() {
                            ToolOutcome::failed(
                                format!("未找到内置按需工具：{tool}。可先用 mcp_list(server=\"builtin\") 确认工具名。"),
                                "failed",
                            )
                        } else {
                            let source = ToolCall {
                                id: format!("mcp_call_{}", new_id()),
                                name: parsed_args
                                    .get("tool")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .trim()
                                    .to_string(),
                                arguments: serde_json::to_string(&call_args)
                                    .unwrap_or_else(|_| "{}".to_string()),
                            };
                            execute_tool(sink, state, tools, session_id, task_id, source).await
                        }
                    }
                    Ok(call_args) => {
                        if let Some(route) = find_external_route(tools, server, tool) {
                            run_external_tool(
                                sink,
                                state,
                                tools,
                                route,
                                session_id,
                                task_id,
                                &step.id,
                                &call_args,
                            )
                            .await
                        } else {
                            ToolOutcome::failed(
                                format!("未找到 MCP 工具：{server}/{tool}。先用 mcp_list 确认服务器和工具名。"),
                                "failed",
                            )
                        }
                    }
                }
            }
        }
        "generate_image" => {
            run_generation_tool(
                sink,
                state,
                tools,
                session_id,
                task_id,
                &step.id,
                MODEL_KIND_IMAGE,
                &parsed_args,
            )
            .await
        }
        "generate_video" => {
            run_generation_tool(
                sink,
                state,
                tools,
                session_id,
                task_id,
                &step.id,
                MODEL_KIND_VIDEO,
                &parsed_args,
            )
            .await
        }
        name if browser::is_tool(name) => {
            run_browser_tool(
                sink,
                state,
                tools,
                session_id,
                task_id,
                &step.id,
                name,
                &parsed_args,
            )
            .await
        }
        "explore" => {
            if tools.depth > 0 {
                ToolOutcome::failed("子代理不能继续创建子代理".to_string(), "failed")
            } else {
                let question = parsed_args
                    .get("question")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if question.is_empty() {
                    ToolOutcome::failed("explore 缺少 question 参数".to_string(), "failed")
                } else {
                    run_explore_subagent(state, tools, &question).await
                }
            }
        }
        "task" => {
            if tools.depth > 0 {
                ToolOutcome::failed("子代理不能继续创建子代理".to_string(), "failed")
            } else {
                run_task_tool(sink, state, tools, session_id, task_id, &parsed_args).await
            }
        }
        "process_start" | "process_output" | "process_input" | "process_signal"
        | "process_stop" | "process_list" => {
            run_process_tool(
                sink,
                state,
                tools,
                session_id,
                task_id,
                &step.id,
                &call.name,
                &parsed_args,
            )
            .await
        }
        "file_list" | "file_read" | "file_write" | "edit" | "file_move" | "file_copy"
        | "file_mkdir" | "grep" | "glob" => {
            match mcp::call_tool_detailed(&tools.peer, &call.name, &parsed_args).await {
                Ok(output) if !output.is_error => {
                    let mut text = output.text;
                    let mut attachments: Vec<MessageAttachment> = Vec::new();
                    if call.name == "file_read" && !output.images.is_empty() {
                        let image = &output.images[0];
                        if tools.provider.vision {
                            if let Some(path) = parsed_args.get("path").and_then(Value::as_str)
                                && let Ok((canonical, _)) =
                                    mcp::resolve_existing(&tools.workspace, path)
                            {
                                attachments.push(MessageAttachment {
                                    mime: image.mime.clone(),
                                    path: canonical.to_string_lossy().to_string(),
                                });
                                text.push_str("\n图片已作为附件随本结果提供，请直接查看图片内容。");
                            } else {
                                text.push_str("\n图片无法附加，请稍后重试或改用其他方式。");
                            }
                        } else {
                            text.push_str(
                                "\n当前模型未启用视觉能力（vision），无法查看图片内容；可在模型设置中为当前模型开启“视觉”能力或切换支持视觉的模型，或先用 OCR 提取文字。",
                            );
                        }
                    }
                    if call.name == "file_write" {
                        if let Some(path) = parsed_args.get("path").and_then(Value::as_str) {
                            register_artifact(
                                sink,
                                state,
                                &tools.workspace,
                                session_id,
                                task_id,
                                path,
                            );
                        }
                        if let Some(baseline) = &baseline {
                            record_file_change(
                                sink,
                                state,
                                &tools.file_changes,
                                session_id,
                                task_id,
                                baseline,
                                false,
                            );
                        }
                    }
                    if call.name == "edit"
                        && let Some(baseline) = &baseline
                    {
                        record_file_change(
                            sink,
                            state,
                            &tools.file_changes,
                            session_id,
                            task_id,
                            baseline,
                            false,
                        );
                    }
                    if call.name == "file_read"
                        && let Some(hint) = repeated_read_hint(tools, &parsed_args)
                    {
                        text.push_str(&format!("\n{hint}"));
                    }
                    let step_output = truncate_text(&text, STEP_OUTPUT_CHARS);
                    ToolOutcome::success_with_attachments(
                        truncate_text(&text, MODEL_TOOL_OUTPUT_CHARS),
                        step_output,
                        attachments,
                    )
                }
                Ok(output) => {
                    let message = if output.text.trim().is_empty() {
                        format!("{} 执行失败", call.name)
                    } else {
                        output.text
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
                    tools,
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
    })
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
    let session = state
        .db
        .get_session(session_id)?
        .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
    let bot = match session.bot_id.as_deref() {
        Some(bot_id) => state.db.get_bot(bot_id)?,
        None => None,
    };
    let mut provider = session_provider_config(&state.config, &state.db, &session, bot.as_ref())?;
    provider.session_id = session_id.to_string();
    let _ = state.db.set_task_model(task_id, &provider.model_display_name);
    let mut total_input_tokens: i64 = 0;
    let mut total_output_tokens: i64 = 0;
    let mut total_cached_tokens: i64 = 0;
    let mut total_reasoning_tokens: i64 = 0;
    let mut total_generation_ms: i64 = 0;
    let mut first_token_ms: i64 = 0;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .build()?;
    let roots = session_workspace_roots(&state.db, &session)?;
    let context_roots = session_source_roots(&state.db, &session)?;
    let mention_bots: Vec<Bot> = state
        .db
        .list_bots()?
        .into_iter()
        .filter(|item| session.bot_id.as_deref() != Some(item.id.as_str()))
        .collect();
    let mentioned_bots = collect_mentioned_bots(
        &state.db.list_messages(session_id)?,
        session.context_cutoff_seq,
        &mention_bots,
    );
    let bot_abilities = match bot.as_ref() {
        Some(bot) => Some(merge_bot_abilities(&bot.abilities, &mentioned_bots)),
        None if !mentioned_bots.is_empty() => Some(merge_bot_abilities(
            &BotAbilities::default(),
            &mentioned_bots,
        )),
        None => None,
    };
    let image_models = collect_media_models(
        bot.as_ref()
            .filter(|bot| bot.abilities.image)
            .and_then(|bot| bot.image_model.as_ref()),
        &mentioned_bots,
        |abilities| abilities.image,
        |bot| bot.image_model.as_ref(),
    );
    let video_models = collect_media_models(
        bot.as_ref()
            .filter(|bot| bot.abilities.video)
            .and_then(|bot| bot.video_model.as_ref()),
        &mentioned_bots,
        |abilities| abilities.video,
        |bot| bot.video_model.as_ref(),
    );
    let task_workspace: mcp::WorkspaceDirs = Arc::new(RwLock::new(roots.clone()));
    let skill_catalogs = skills::load_catalogs(&state.skills_root, &context_roots);
    let task_mcp = mcp::start_builtin_mcp(task_workspace.clone(), skill_catalogs.clone()).await?;

    let mut connected = state.mcp_servers.snapshot_for_task().await;
    if let Some(abilities) = &bot_abilities {
        connected.retain(|server| abilities.connectors.contains(&server.server_id));
    }
    let mut skill_registry = SkillRegistry::new(skill_catalogs, &state.config);
    let mut external_routes: Vec<ExternalToolRoute> = Vec::new();
    for server in &connected {
        skill_registry
            .add_external_peer(&server.server_id, &server.name, server.peer.clone())
            .await;
        for tool in &server.tools {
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
            external_routes.push(ExternalToolRoute {
                exposed_name,
                server_id: server.server_id.clone(),
                server_name: server.name.clone(),
                original_name,
                approval_policy: server.approval_policy.clone(),
                description: mcp_manager::sanitize_tool_description(
                    tool.description.as_deref().unwrap_or("")
                ),
                schema: mcp_manager::sanitize_tool_schema(tool.input_schema.as_ref()),
            });
        }
    }
    if let Some(abilities) = &bot_abilities {
        let allowed: HashSet<String> = abilities.skills.iter().cloned().collect();
        skill_registry.retain_ids(&allowed);
    }
    let skill_prompt = skill_registry.system_prompt_section();
    let skill_tools_enabled = skill_prompt.is_some();

    let rule_workspace = session
        .workspace_id
        .as_deref()
        .and_then(|id| state.db.get_workspace(id).ok().flatten());
    let (rule_providers, include_agents) = match rule_workspace {
        Some(workspace) => (workspace.rule_providers, workspace.include_agents),
        None => (vec!["openwork".to_string()], true),
    };
    let rule_registry = Arc::new(RuleRegistry::load(
        &context_roots,
        &state.rules_root,
        &rule_providers,
        include_agents,
        &state.config,
    ));
    let rule_tools_enabled = rule_registry
        .enabled_rules()
        .any(|rule| rule.trigger == RuleTrigger::ModelDecision);
    let memory_snapshot =
        rules::MemorySnapshot::load(&state.memory_root, &context_roots, &state.config);

    let bot_allows = |check: fn(&BotAbilities) -> bool| {
        bot_abilities
            .as_ref()
            .is_none_or(|abilities| check(abilities))
    };
    let web_search_enabled = websearch::enabled(&state.db) && bot_allows(|a| a.web);
    let computer_enabled = computer::enabled(&state.db) && bot_allows(|a| a.computer);
    let browser_enabled = bot_allows(|a| a.browser);
    let image_ready = bot_allows(|a| a.image)
        && resolve_generation_media_model(state, MODEL_KIND_IMAGE, &image_models)
            .ok()
            .flatten()
            .is_some();
    let video_ready = bot_allows(|a| a.video)
        && resolve_generation_media_model(state, MODEL_KIND_VIDEO, &video_models)
            .ok()
            .flatten()
            .is_some();
    let mut tools_payload: Vec<Value> = Vec::new();
    let mut deferred_builtin: Vec<Value> = Vec::new();
    if !roots.is_empty() || web_search_enabled || computer_enabled {
        let all_tools = task_mcp
            .list_all_tools()
            .await
            .map_err(|error| AppError::msg(format!("读取内置工具失败：{error}")))?;
        let visible_tools: Vec<_> = all_tools
            .into_iter()
            .filter(|tool| {
                let name = tool.name.as_ref();
                if computer::is_tool(name) {
                    computer_enabled
                } else if is_web_tool(name) {
                    web_search_enabled
                } else {
                    !roots.is_empty()
                }
            })
            .collect();
        let (deferred, active): (Vec<_>, Vec<_>) = visible_tools
            .into_iter()
            .partition(|tool| is_deferred_builtin_tool(tool.name.as_ref()));
        if !active.is_empty() {
            tools_payload.extend(openai_tools(&active));
        }
        deferred_builtin.extend(openai_tools(&deferred));
    }
    tools_payload.push(todo_tool_definition());
    tools_payload.push(task_status_tool_definition());
    deferred_builtin.push(session_search_tool_definition());
    deferred_builtin.push(session_read_tool_definition());
    if browser_enabled {
        deferred_builtin.extend(browser_tool_definitions());
    }
    if !roots.is_empty() {
        tools_payload.push(explore_tool_definition());
        tools_payload.push(task_tool_definition());
        deferred_builtin.push(env_probe_tool_definition());
        deferred_builtin.push(render_preview_tool_definition());
    }
    if image_ready {
        tools_payload.push(generate_image_tool_definition());
    }
    if video_ready {
        tools_payload.push(generate_video_tool_definition());
    }
    if !external_routes.is_empty() || !deferred_builtin.is_empty() {
        tools_payload.extend(mcp_lazy_tool_definitions());
    }
    if skill_tools_enabled {
        tools_payload.extend(skills::skill_tool_definitions());
    }
    if rule_tools_enabled {
        tools_payload.push(rules::rule_tool_definition());
    }
    tools_payload.push(rules::memory_tool_definition());
    let tools = TaskTools {
        workspace: task_workspace,
        context_roots: Arc::new(context_roots),
        peer: task_mcp,
        client: client.clone(),
        provider: provider.clone(),
        web_search_enabled,
        external: external_routes,
        deferred_builtin: Arc::new(deferred_builtin),
        skills: Arc::new(skill_registry),
        skill_tools_enabled,
        rules: rule_registry.clone(),
        rule_tools_enabled,
        touched_paths: Arc::new(Mutex::new(HashSet::new())),
        manual_rules: Arc::new(Mutex::new(HashSet::new())),
        file_changes: Arc::new(Mutex::new(TaskFileChanges::default())),
        depth: 0,
        reads: Arc::new(Mutex::new(HashMap::new())),
        background: Arc::new(Mutex::new(HashMap::new())),
        bot_id: session.bot_id.clone(),
        bot_abilities,
        image_models,
        video_models,
    };
    let mut base_prompt = system_prompt(
        &roots,
        approval_mode(&state.db),
        web_search_enabled,
        computer_enabled,
        skill_prompt.as_deref(),
    );
    if let Some(bot) = &bot {
        let mut section = format!("\n\n## 你的身份\n你是「{}」", bot.name.trim());
        let title = bot.title.trim();
        if !title.is_empty() {
            section.push_str(&format!("，{title}"));
        }
        section.push('。');
        let persona = bot.persona.trim();
        if !persona.is_empty() {
            section.push('\n');
            section.push_str(persona);
        }
        section.push_str("\n你是一名持续在岗的数字员工：每次工作都会留下记录。把跨会话仍有用的偏好、结论与产出经验用 memory 工具（scope=bot）写入你的工作记忆，不要记录一次性的琐碎内容。");
        base_prompt.push_str(&section);
    }
    if let Some(always) = rule_registry.always_prompt() {
        base_prompt.push_str(&always);
    }
    if let Some(decision) = rule_registry.model_decision_prompt() {
        base_prompt.push_str(&decision);
    }
    if let Some(memory) = memory_snapshot.prompt_section() {
        base_prompt.push_str(&memory);
    }
    if let Some(bot) = &bot
        && let Ok(content) =
            std::fs::read_to_string(rules::bot_memory_path(&state.memory_root, &bot.id))
    {
        let summary = rules::memory_summary(&content);
        if !summary.trim().is_empty() {
            base_prompt.push_str(&format!(
                "\n\n## 工作记忆\n以下是你长期积累的工作记忆摘要，需要完整内容或整理时调用 memory 工具（scope=bot）：\n{}",
                summary.trim()
            ));
        }
    }
    if let Some(branch) = session.worktree_branch.as_deref() {
        base_prompt.push_str(&format!(
            "\n\n## 独立工作树\n当前会话在独立 Git 工作树中运行（分支：{branch}），文件与命令默认以该工作树为根；提交后的改动需要合并回主工作区。"
        ));
    }
    base_prompt.push_str(
        "\n\n## 历史会话\n需要回顾过往讨论（例如“上次/上周那版方案怎么定的”）时，先用 session_search 按关键词搜索历史消息，再用 session_read 读取命中会话的上下文；引用历史结论时说明来源会话标题与时间，不要凭空编造。",
    );
    if browser_enabled {
        base_prompt.push_str(
            "\n\n## 内置浏览器\n静态页面优先用 web_fetch；需要登录态、JS 交互或点击流程时用 browser_open 打开网页，browser_snapshot 获取元素编号与页面文本，再用 browser_click / browser_type / browser_press 操作，browser_extract 读取正文。元素 ref 每次快照后可能变化，操作前先取最新快照；操作后重新快照确认结果。",
        );
    }
    if let Some(section) = mcp_lazy_prompt(&tools) {
        base_prompt.push_str(&section);
    }
    if image_ready || video_ready {
        let mut section = String::from(
            "

## 图像与视频生成",
        );
        if image_ready {
            section.push_str(if roots.is_empty() {
                "
需要配图、封面、海报或基于已有图片编辑时用 generate_image（可传已有图片路径）；"
            } else {
                "
需要配图、封面、海报或基于已有图片编辑时用 generate_image（可传工作区内的参考图路径）；"
            });
        }
        if video_ready {
            section.push_str("
需要短视频或让图片动起来时用 generate_video（可传首帧图片路径，通常需 1-5 分钟）；");
        }
        if roots.is_empty() {
            section.push_str(
                "
当前会话未绑定工作区：生成文件保存在临时目录并登记为产物。",
            );
        } else {
            section.push_str(
                "
生成文件保存在工作区 generated/ 目录并登记为产物。",
            );
        }
        section.push_str(
            "
交付文件会在回复末尾自动展示（可直接打开或在文件夹中显示）；回复中简要说明结果与建议即可，不要粘贴完整本地路径或重复列出文件清单，除非用户询问位置。",
        );
        section.push_str(if tools.bot_abilities.is_some() {
            "机器人已开启的能力会自动放行，按次计费，未经用户明确要求不要生成或批量生成。"
        } else {
            "首次调用会请求用户审批且按次计费，未经用户明确要求不要生成或批量生成。"
        });
        base_prompt.push_str(&section);
    }
    if state.is_unattended(task_id) {
        base_prompt.push_str(
            "\n\n## 无人值守运行\n本次运行由日程自动触发，无人实时值守：已开启的能力与权限中设为 allow 的操作会自动放行，其他需要审批的操作会直接终止本次运行。若缺少权限，请直接说明需要放行哪条工具或命令规则。",
        );
    }
    if !roots.is_empty() {
        base_prompt.push_str(&format!(
            "\n\n## 运行环境（自动探测）\n{}\n如需复查可用 env_probe；缺少 Office 库或 LibreOffice 时不要反复盲试脚本，直接说明缺少项并提示用户在 设置 → 运行环境 点击「一键安装 Office 库」，或改用不依赖它们的方式。",
            crate::runtime::env_summary()
        ));
    }
    let context_limit = match session_model_ref(&session, bot.as_ref()) {
        Some((provider_id, model_id)) => {
            model_context_window_limit(&state.config, &provider_id, &model_id)
        }
        None => context_window_limit(&state.config),
    };
    let budget = task_budget(&state.db);
    let run_started = Instant::now();
    let mut rounds: u32 = 0;
    let mut last_input_tokens: Option<u64> = None;
    let mut last_tool_signature: Option<String> = None;
    let mut repeated_tool_rounds: u32 = 0;

    loop {
        if *cancel_rx.borrow() {
            return Ok(RunOutcome::Cancelled);
        }
        if let Some(reason) = state.take_task_abort(task_id) {
            return Err(AppError::msg(reason));
        }
        rounds += 1;
        let spent_tokens =
            total_input_tokens.max(0) as u64 + total_output_tokens.max(0) as u64;
        let last_step =
            budget.exhausted(rounds.saturating_sub(1), run_started.elapsed(), spent_tokens);
        let budget_near =
            !last_step && budget.near_limit(rounds, run_started.elapsed(), spent_tokens);
        drain_steer_messages(sink, state, session_id, task_id)?;
        let current = state
            .db
            .get_session(session_id)?
            .ok_or_else(|| AppError::msg("会话不存在或已被删除"))?;
        let context_cutoff_seq = current.context_cutoff_seq;
        let mut history = state.db.list_messages(session_id)?;
        if context_cutoff_seq > 0 {
            history.retain(|message| message.seq > context_cutoff_seq);
        }
        for message in history.iter().filter(|message| message.role == "user") {
            if let Ok(mut touched) = tools.touched_paths.lock() {
                for mention in extract_file_mentions(&message.content) {
                    touched.insert(mention);
                }
            }
            if let Ok(mut manual) = tools.manual_rules.lock() {
                for rule_name in extract_rule_mentions(&message.content) {
                    manual.insert(rule_name);
                }
            }
        }
        let (touched_snapshot, manual_snapshot) = {
            let touched = tools
                .touched_paths
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_default();
            let manual = tools
                .manual_rules
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_default();
            (touched, manual)
        };
        let mut prompt = prompt_with_summary(&base_prompt, current.context_summary.as_deref());
        if let Some(mode_prompt) = history
            .iter()
            .rev()
            .find(|message| message.role == "user")
            .and_then(|message| mode_marker_prompt(&message.content))
        {
            prompt.push_str(mode_prompt);
        }
        if let Some(section) = tools
            .rules
            .activate_prompt(&touched_snapshot, &manual_snapshot)
        {
            prompt.push_str(&section);
        }
        if last_step {
            prompt.push_str(LAST_STEP_PROMPT);
        } else if budget_near {
            prompt.push_str("\n\n[预算提醒] 任务即将达到轮数/时间/token 预算上限，请尽快收敛并给出结论或阶段性结果。");
        }
        let request_tools: &[Value] = if last_step { &[] } else { &tools_payload };
        let include_reasoning = llm::is_deepseek(&provider.base_url) && !request_tools.is_empty();
        let mut llm_messages = build_llm_history(&history, &prompt, include_reasoning, provider.vision);
        expand_file_mentions(&roots, &mut llm_messages);
        expand_bot_mentions(&mention_bots, &state.memory_root, &mut llm_messages);
        let has_summary = current
            .context_summary
            .as_deref()
            .is_some_and(|summary| !summary.trim().is_empty());
        if has_summary && !history.iter().any(|message| message.role == "user") {
            llm_messages.insert(
                1,
                json!({"role": "user", "content": AUTO_COMPACT_CONTINUE_PROMPT}),
            );
        }
        let used_tokens = last_input_tokens
            .unwrap_or_else(|| estimate_request_tokens(&llm_messages, request_tools));
        last_input_tokens = None;
        if used_tokens * 100 >= context_limit * AUTO_COMPACT_PERCENT
            && history
                .iter()
                .any(|message| message.seq > context_cutoff_seq)
        {
            let compacted = tokio::select! {
                biased;
                _ = wait_cancelled(&mut cancel_rx) => return Ok(RunOutcome::Cancelled),
                result = auto_compact_session_context(
                    sink,
                    state,
                    &client,
                    &provider,
                    session_id,
                ) => result,
            };
            if matches!(compacted, Ok(true)) {
                continue;
            }
        }
        let message_id = new_id();
        let streamed = Arc::new(Mutex::new(String::new()));
        let streamed_delta = streamed.clone();
        let streamed_reasoning = Arc::new(Mutex::new(String::new()));
        let streamed_reasoning_delta = streamed_reasoning.clone();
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
                let partial_reasoning = streamed_reasoning
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if (!partial.trim().is_empty() || !partial_reasoning.trim().is_empty())
                    && let Ok(message) = state.db.insert_message(NewMessage {
                        session_id,
                        task_id: Some(task_id),
                        role: "assistant",
                        content: &partial,
                        reasoning: Some(partial_reasoning.as_str())
                            .filter(|text| !text.trim().is_empty()),
                        tool_calls: None,
                        tool_call_id: None,
                        name: None,
                        attachments: None,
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
                request_tools,
                move |delta| match delta {
                    llm::StreamDelta::Content(text) => {
                        streamed_delta
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_str(&text);
                        emit(
                            &delta_app,
                            AgentEvent::AssistantDelta {
                                session_id: delta_session.clone(),
                                task_id: delta_task.clone(),
                                message_id: delta_message.clone(),
                                delta: text,
                            },
                        );
                    }
                    llm::StreamDelta::Reasoning(text) => {
                        streamed_reasoning_delta
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_str(&text);
                        emit(
                            &delta_app,
                            AgentEvent::AssistantReasoningDelta {
                                session_id: delta_session.clone(),
                                task_id: delta_task.clone(),
                                message_id: delta_message.clone(),
                                delta: text,
                            },
                        );
                    }
                },
            ) => result?,
        };
        total_input_tokens += outcome.input_tokens.unwrap_or(0) as i64;
        total_output_tokens += outcome.output_token_count() as i64;
        total_cached_tokens += outcome.cached_tokens.unwrap_or(0) as i64;
        total_reasoning_tokens += outcome.reasoning_tokens.unwrap_or(0) as i64;
        total_generation_ms += request_started.elapsed().as_millis().max(1) as i64;
        if first_token_ms == 0 {
            first_token_ms = outcome.first_token_ms.unwrap_or(0);
        }
        let _ = state.db.set_task_usage(
            task_id,
            total_input_tokens,
            total_output_tokens,
            total_cached_tokens,
            total_reasoning_tokens,
            total_generation_ms,
            first_token_ms,
        );
        last_input_tokens = Some(
            outcome.input_tokens.unwrap_or_else(|| {
                estimate_request_tokens(&llm_messages, request_tools)
            }) + outcome.output_token_count(),
        );

        if let Some(stream_error) = outcome.error.as_deref() {
            if !outcome.content.trim().is_empty() || !outcome.reasoning.trim().is_empty() {
                if let Ok(message) = state.db.insert_message(NewMessage {
                    session_id,
                    task_id: Some(task_id),
                    role: "assistant",
                    content: &outcome.content,
                    reasoning: Some(outcome.reasoning.as_str())
                        .filter(|text| !text.trim().is_empty()),
                    tool_calls: None,
                    tool_call_id: None,
                    name: None,
                    attachments: None,
                }) {
                    emit(sink, AgentEvent::MessageCreated { message });
                }
            }
            return Err(AppError::msg(stream_error));
        }

        if outcome.content.trim().is_empty() && (outcome.tool_calls.is_empty() || last_step) {
            return Err(AppError::msg("模型返回了空响应，请检查模型配置或稍后重试"));
        }

        if outcome.tool_calls.is_empty() || last_step {
            let message = state.db.insert_message(NewMessage {
                session_id,
                task_id: Some(task_id),
                role: "assistant",
                content: &outcome.content,
                reasoning: Some(outcome.reasoning.as_str())
                    .filter(|text| !text.trim().is_empty()),
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
            })?;
            emit(sink, AgentEvent::MessageCreated { message });
            let steered = drain_steer_messages(sink, state, session_id, task_id)?;
            if steered > 0 {
                continue;
            }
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

        let signature = tool_call_signature(&outcome.tool_calls);
        if last_tool_signature.as_deref() == Some(signature.as_str()) {
            repeated_tool_rounds += 1;
        } else {
            last_tool_signature = Some(signature);
            repeated_tool_rounds = 1;
        }
        if repeated_tool_rounds >= REPEATED_TOOL_ROUND_LIMIT {
            return Err(AppError::msg(
                "Agent 连续多轮重复完全相同的工具调用，已自动停止，避免死循环。请检查工具结果后重试或调整指令。",
            ));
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
            reasoning: Some(outcome.reasoning.as_str())
                .filter(|text| !text.trim().is_empty()),
            tool_calls: Some(&tool_calls_value),
            tool_call_id: None,
            name: None,
            attachments: None,
        })?;
        emit(
            sink,
            AgentEvent::MessageCreated {
                message: assistant_message,
            },
        );

        let mut call_index = 0usize;
        while call_index < outcome.tool_calls.len() {
            if *cancel_rx.borrow() {
                return Ok(RunOutcome::Cancelled);
            }
            if is_read_only_tool(&outcome.tool_calls[call_index].name) {
                let mut batch_end = call_index + 1;
                while batch_end < outcome.tool_calls.len()
                    && is_read_only_tool(&outcome.tool_calls[batch_end].name)
                {
                    batch_end += 1;
                }
                let batch = &outcome.tool_calls[call_index..batch_end];
                let results = tokio::select! {
                    biased;
                    _ = wait_cancelled(&mut cancel_rx) => return Ok(RunOutcome::Cancelled),
                    results = join_all(batch.iter().map(|call| {
                        execute_tool(sink, state, &tools, session_id, task_id, call.clone())
                    })) => results,
                };
                for (call, tool_outcome) in batch.iter().zip(results) {
                    let usage = tool_outcome.usage;
                    if !usage.is_empty() {
                        total_input_tokens += usage.input;
                        total_output_tokens += usage.output;
                        total_cached_tokens += usage.cached;
                        total_reasoning_tokens += usage.reasoning;
                        let _ = state.db.set_task_usage(
                            task_id,
                            total_input_tokens,
                            total_output_tokens,
                            total_cached_tokens,
                            total_reasoning_tokens,
                            total_generation_ms,
                            first_token_ms,
                        );
                    }
                    let attachments = tool_outcome.attachments.clone();
                    let tool_message = state.db.insert_message(NewMessage {
                        session_id,
                        task_id: Some(task_id),
                        role: "tool",
                        content: &tool_outcome.model_text,
                        reasoning: None,
                        tool_calls: None,
                        tool_call_id: Some(&call.id),
                        name: Some(&call.name),
                        attachments: if attachments.is_empty() {
                            None
                        } else {
                            Some(attachments.as_slice())
                        },
                    })?;
                    emit(
                        sink,
                        AgentEvent::MessageCreated {
                            message: tool_message,
                        },
                    );
                }
                call_index = batch_end;
            } else {
                let call = &outcome.tool_calls[call_index];
                let tool_outcome = tokio::select! {
                    biased;
                    _ = wait_cancelled(&mut cancel_rx) => return Ok(RunOutcome::Cancelled),
                    outcome = execute_tool(sink, state, &tools, session_id, task_id, call.clone()) => outcome,
                };
                if let Some(reason) = state.take_task_abort(task_id) {
                    return Err(AppError::msg(reason));
                }
                let usage = tool_outcome.usage;
                if !usage.is_empty() {
                    total_input_tokens += usage.input;
                    total_output_tokens += usage.output;
                    total_cached_tokens += usage.cached;
                    total_reasoning_tokens += usage.reasoning;
                    let _ = state.db.set_task_usage(
                        task_id,
                        total_input_tokens,
                        total_output_tokens,
                        total_cached_tokens,
                        total_reasoning_tokens,
                        total_generation_ms,
                        first_token_ms,
                    );
                }
                let attachments = tool_outcome.attachments.clone();
                let tool_message = state.db.insert_message(NewMessage {
                    session_id,
                    task_id: Some(task_id),
                    role: "tool",
                    content: &tool_outcome.model_text,
                    reasoning: None,
                    tool_calls: None,
                    tool_call_id: Some(&call.id),
                    name: Some(&call.name),
                    attachments: if attachments.is_empty() {
                        None
                    } else {
                        Some(attachments.as_slice())
                    },
                })?;
                emit(
                    sink,
                    AgentEvent::MessageCreated {
                        message: tool_message,
                    },
                );
                call_index += 1;
            }
        }
    }
}

pub async fn run_task(sink: EventSink, state: AppState, session_id: String, task_id: String) {
    let cancel_rx = state.register_cancel(&task_id);
    let result = run_task_inner(&sink, &state, &session_id, &task_id, cancel_rx).await;
    state.unregister_cancel(&task_id);
    state.clear_steers(&task_id);
    state.clear_unattended(&task_id);
    state.processes.stop_task_processes(&task_id);
    for info in state.processes.list(Some(&task_id), None) {
        emit_process_update(&sink, &info, None, 0);
    }
    let session_title = state
        .db
        .get_session(&session_id)
        .ok()
        .flatten()
        .map(|session| session.title)
        .unwrap_or_default();
    match result {
        Ok(RunOutcome::Completed) => {
            crate::notify::notify_task_finished(
                &session_id,
                TASK_COMPLETED,
                &session_title,
                None,
            );
        }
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
                    session_id: session_id.clone(),
                    task_id,
                    status: TASK_FAILED.to_string(),
                    error: Some(message.clone()),
                },
            );
            crate::notify::notify_task_finished(
                &session_id,
                TASK_FAILED,
                &session_title,
                Some(&message),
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
            reasoning: None,
            tool_calls: None,
            tool_call_id: None,
            name: None,
            attachments: None,
            created_at: now_iso(),
        }
    }

    #[test]
    fn sanitize_title_extracts_single_line_title() {
        assert_eq!(sanitize_title("标题：修复登录超时问题。"), "修复登录超时问题");
        assert_eq!(sanitize_title("\n\"整理周报数据\"\n这是说明"), "整理周报数据");
        assert_eq!(sanitize_title("# **重构模型配置**"), "重构模型配置");
        assert_eq!(sanitize_title("   \n  "), "");
        let long = sanitize_title("这是一个非常非常非常非常非常非常长的标题内容需要被截断处理");
        assert_eq!(long.chars().count(), TITLE_MAX_CHARS + 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn generate_session_title_calls_model_without_tools() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let sse_body = final_stream("标题：修复登录超时。");
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&raw[..pos]).to_ascii_lowercase();
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            line.strip_prefix("content-length:")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if raw.len() >= pos + 4 + content_length {
                        break;
                    }
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse_body.len(),
                sse_body
            );
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.shutdown().await;
            String::from_utf8_lossy(&raw).to_string()
        });
        let config = ProviderConfig {
            api_type: API_TYPE_CHAT.to_string(),
            base_url: format!("http://{addr}/v1"),
            api_key: String::new(),
            model: "mock".to_string(),
            model_display_name: "mock".to_string(),
            session_id: String::new(),
            thinking_effort: None,
            vision: false,
        };
        let client = reqwest::Client::new();
        let title = generate_session_title(&client, &config, "登录一直超时，帮我排查。")
            .await
            .unwrap();
        assert_eq!(title, "修复登录超时");
        let request = server.await.unwrap();
        assert!(request.contains("标题生成助手"));
        assert!(request.contains("登录一直超时"));
        assert!(!request.contains("\"tools\""));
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
        let built = build_llm_history(&history, "sys", false, true);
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
        let built = build_llm_history(&history, "sys", false, true);
        assert_eq!(built.len(), 3);
        assert_eq!(built[2]["role"], "assistant");
        assert_eq!(built[2]["content"], "   ");
    }

    #[test]
    fn mode_marker_selects_prompt_and_strips_from_history() {
        let goal = message("user", "把项目做完\n\n[mode:goal]");
        assert_eq!(mode_marker_prompt(&goal.content), Some(GOAL_MODE_PROMPT));
        let built = build_llm_history(&[goal], "sys", false, true);
        assert_eq!(built[1]["content"], "把项目做完");

        let plan = message("user", "拆解任务\n\n[mode:plan]");
        assert_eq!(mode_marker_prompt(&plan.content), Some(PLAN_MODE_PROMPT));
        assert_eq!(
            user_message_content(&plan, true),
            Value::String("拆解任务".to_string())
        );
        assert_eq!(mode_marker_prompt("普通消息"), None);
    }

    #[test]
    fn history_passes_reasoning_content_back_when_requested() {
        let mut assistant_with_calls = message("assistant", "先读文件");
        assistant_with_calls.reasoning = Some("思考一轮".to_string());
        assistant_with_calls.tool_calls = Some(json!([
            {"id":"call_1","type":"function","function":{"name":"file_read","arguments":"{}"}}
        ]));
        let mut tool = message("tool", "内容");
        tool.tool_call_id = Some("call_1".to_string());
        let mut assistant_plain = message("assistant", "结论");
        assistant_plain.reasoning = Some("总结思考".to_string());
        let history = vec![
            message("user", "读一下"),
            assistant_with_calls,
            tool,
            assistant_plain,
        ];

        let with_reasoning = build_llm_history(&history, "sys", true, true);
        assert_eq!(with_reasoning[2]["reasoning_content"], "思考一轮");
        assert_eq!(with_reasoning[4]["reasoning_content"], "总结思考");

        let without_reasoning = build_llm_history(&history, "sys", false, true);
        assert!(without_reasoning[2].get("reasoning_content").is_none());
        assert!(without_reasoning[4].get("reasoning_content").is_none());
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
        let workspace = Arc::new(RwLock::new(vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: ws.clone(),
        }]));
        let skills_root = std::env::temp_dir().join(format!("openwork-skills-{}", new_id()));
        std::fs::create_dir_all(&skills_root).unwrap();
        let rules_root = std::env::temp_dir().join(format!("openwork-rules-root-{}", new_id()));
        std::fs::create_dir_all(&rules_root).unwrap();
        let memory_root = std::env::temp_dir().join(format!("openwork-memory-root-{}", new_id()));
        std::fs::create_dir_all(&memory_root).unwrap();
        let snapshots_root = std::env::temp_dir().join(format!("openwork-snapshots-{}", new_id()));
        std::fs::create_dir_all(&snapshots_root).unwrap();
        let screenshots_root = std::env::temp_dir().join(format!("openwork-screenshots-{}", new_id()));
        std::fs::create_dir_all(&screenshots_root).unwrap();
        let skill_catalogs = skills::load_catalogs(&skills_root, &[]);
        let mcp_peer = mcp::start_builtin_mcp(workspace.clone(), skill_catalogs)
            .await
            .unwrap();
        let created = db
            .create_workspace(
                "测试工作区",
                &[ws.to_string_lossy().to_string()],
                "folder",
                "#1b5c4b",
                &["openwork".to_string()],
                true,
            )
            .unwrap();
        let config_dir = std::env::temp_dir().join(format!("openwork-agent-config-{}", new_id()));
        let state = AppState {
            db: db.clone(),
            config: crate::config::ConfigStore::open(&config_dir).unwrap(),
            workspace,
            mcp: mcp_peer,
            mcp_servers: mcp_manager::McpManager::new(),
            skills_root,
            rules_root,
            memory_root,
            snapshots_root,
            screenshots_root,
            attachments_root: std::env::temp_dir().join(format!("openwork-attachments-{}", new_id())),
            worktrees_root: std::env::temp_dir().join(format!("openwork-worktrees-{}", new_id())),
            approvals: Arc::new(Mutex::new(HashMap::new())),
            cancels: Arc::new(Mutex::new(HashMap::new())),
            steers: Arc::new(Mutex::new(HashMap::new())),
            unattended: Arc::new(Mutex::new(HashSet::new())),
            aborts: Arc::new(Mutex::new(HashMap::new())),
            routine_runs: Arc::new(Mutex::new(HashSet::new())),
            terminals: crate::terminal::TerminalManager::default(),
            processes: crate::process::ProcessManager::default(),
            quitting: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            permissions: permissions::PermissionStore::open(&config_dir).unwrap(),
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
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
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
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
            })
            .unwrap();
        let task = env.db.create_task(&session.id, "你好").unwrap();
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        assert_eq!(requests.len(), 1);
        let tool_names: Vec<&str> = requests[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect();
        assert_eq!(
            tool_names,
            vec![
                "todo_write",
                "task_status",
                "mcp_list",
                "mcp_get",
                "mcp_call",
                "memory"
            ]
        );
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("未指定工作区"));

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    fn enable_bot_image_model(env: &TestEnv) -> Bot {
        enable_bot_image_model_at(env, "https://example.invalid/v1")
    }

    fn enable_bot_image_model_at(env: &TestEnv, base_url: &str) -> Bot {
        let provider = env
            .state
            .config
            .insert_media_provider(
                "生图服务",
                MODEL_KIND_IMAGE,
                PROTOCOL_OPENAI_IMAGES,
                base_url,
                "sk-test",
                &["image-model".to_string()],
                &std::collections::BTreeMap::new(),
            )
            .unwrap();
        env.db
            .save_bot(
                &BotInput {
                    id: None,
                    name: "生图专家".to_string(),
                    title: "视觉设计师".to_string(),
                    icon: None,
                    color: None,
                    persona: String::new(),
                    workspace_id: None,
                    abilities: BotAbilities {
                        image: true,
                        ..BotAbilities::default()
                    },
                    models: vec![],
                    default_model: None,
                    image_model: Some(ModelRef {
                        provider_id: provider.id,
                        model_id: "image-model".to_string(),
                    }),
                    video_model: None,
                    enabled: true,
                    routines: vec![],
                },
                &[],
            )
            .unwrap()
    }

    async fn spawn_mock_image_api() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0u8; 8192];
                let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buf).await;
                let png = base64::engine::general_purpose::STANDARD
                    .encode(b"\x89PNG\r\n\x1a\nhello");
                let body = json!({"data": [{"b64_json": png}]}).to_string();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = tokio::io::AsyncWriteExt::write_all(&mut socket, response.as_bytes())
                    .await;
            }
        });
        format!("http://{addr}/v1")
    }

    fn request_tool_names(request: &Value) -> Vec<String> {
        request["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_string))
            .collect()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn mentioned_bot_enables_image_tool_in_workspace_chat() {
        let env = setup_env(vec![final_stream("已生成。")]).await;
        enable_bot_image_model(&env);
        let (session, task) = seed_session(&env, "请 @生图专家 帮我生成一张图片");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let tool_names = request_tool_names(&requests[0]);
        assert!(
            tool_names.iter().any(|name| name == "generate_image"),
            "{tool_names:?}"
        );
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("工作区 generated/"), "{system}");
        let user = requests[0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["role"] == "user")
            .unwrap();
        assert!(
            user["content"]
                .as_str()
                .unwrap()
                .contains("[用户 @ 提及的机器人]")
        );

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn mentioned_bot_enables_image_tool_without_workspace() {
        let env = setup_env(vec![final_stream("已生成。")]).await;
        enable_bot_image_model(&env);
        let prompt = "请 @生图专家 帮我生成一张图片";
        let session = env.db.create_session("新对话", None).unwrap();
        env.db
            .insert_message(NewMessage {
                session_id: &session.id,
                task_id: None,
                role: "user",
                content: prompt,
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
            })
            .unwrap();
        let task = env.db.create_task(&session.id, prompt).unwrap();
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let tool_names = request_tool_names(&requests[0]);
        assert!(
            tool_names.iter().any(|name| name == "generate_image"),
            "{tool_names:?}"
        );
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("临时目录"), "{system}");

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn mentioned_bot_auto_allows_generation_without_approval() {
        let image_base = spawn_mock_image_api().await;
        let args = json!({"prompt": "一只橘猫", "aspect_ratio": "1:1"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_gen", "generate_image", &args),
            final_stream("已生成。"),
        ])
        .await;
        enable_bot_image_model_at(&env, &image_base);
        let session = env.db.create_session("新对话", None).unwrap();
        env.db
            .insert_message(NewMessage {
                session_id: &session.id,
                task_id: None,
                role: "user",
                content: "请 @生图专家 帮我生成张图片看看",
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
            })
            .unwrap();
        let task = env
            .db
            .create_task(&session.id, "请 @生图专家 帮我生成张图片看看")
            .unwrap();
        let (sink, events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        assert_eq!(saved.steps.len(), 1);
        assert_eq!(saved.steps[0].name, "generate_image");
        assert_eq!(
            saved.steps[0].status, "completed",
            "{:?}",
            saved.steps[0].output
        );
        let artifacts = env.db.list_artifacts(&session.id).unwrap();
        assert_eq!(artifacts.len(), 1);
        assert_eq!(artifacts[0].task_id.as_deref(), Some(task.id.as_str()));
        assert!(std::path::Path::new(&artifacts[0].path).is_file());
        let _ = std::fs::remove_file(&artifacts[0].path);
        let events = events.lock().unwrap().clone();
        assert!(
            !events
                .iter()
                .any(|event| event["type"] == "approvalRequested"),
            "{events:?}"
        );
        let requests = env.llm.captured.lock().unwrap().clone();
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("自动放行"), "{system}");

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bot_chat_without_workspace_uses_bound_image_model() {
        let env = setup_env(vec![final_stream("已生成。")]).await;
        let bot = enable_bot_image_model(&env);
        let session = env
            .db
            .create_bot_session("生图专家 · 对话", None, &bot.id, None)
            .unwrap();
        env.db
            .insert_message(NewMessage {
                session_id: &session.id,
                task_id: None,
                role: "user",
                content: "画一张简单的图片",
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
            })
            .unwrap();
        let task = env.db.create_task(&session.id, "画一张简单的图片").unwrap();
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let tool_names = request_tool_names(&requests[0]);
        assert!(
            tool_names.iter().any(|name| name == "generate_image"),
            "{tool_names:?}"
        );
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("你的身份"), "{system}");
        assert!(system.contains("临时目录"), "{system}");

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
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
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
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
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
        assert!(tool_names.contains(&"web_fetch"));
        assert!(tool_names.contains(&"web_search"));
        assert!(tool_names.contains(&"todo_write"));
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("未指定工作区"));
        assert!(system.contains("web_search"));
        assert!(system.contains("web_fetch"));
        assert!(system.contains("当前日期"));

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn computer_control_tools_are_offered_without_workspace_when_enabled() {
        let env = setup_env(vec![final_stream("好的。")]).await;
        env.db
            .set_setting(crate::models::KEY_COMPUTER_CONTROL_ENABLED, "true")
            .unwrap();
        let session = env.db.create_session("新对话", None).unwrap();
        env.db
            .insert_message(NewMessage {
                session_id: &session.id,
                task_id: None,
                role: "user",
                content: "帮我截个屏",
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
            })
            .unwrap();
        let task = env.db.create_task(&session.id, "帮我截个屏").unwrap();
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
        assert!(tool_names.contains(&"screen_capture"));
        assert!(tool_names.contains(&"window_list"));
        assert!(tool_names.contains(&"mouse_click"));
        assert!(tool_names.contains(&"type_text"));
        assert!(!tool_names.contains(&"file_write"));
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("screen_capture"));
        assert!(system.contains("电脑控制"));

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn computer_tools_are_hidden_and_rejected_when_disabled() {
        let args = json!({"monitor": 1}).to_string();
        let env = setup_env(vec![
            tool_call_stream("好，我来截屏。", "call_shot", "screen_capture", &args),
            final_stream("电脑控制未开启。"),
        ])
        .await;
        let (session, task) = seed_session(&env, "帮我截个屏");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        let requests = env.llm.captured.lock().unwrap().clone();
        let tool_names: Vec<&str> = requests[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect();
        assert!(!tool_names.contains(&"screen_capture"));
        assert!(!tool_names.contains(&"mouse_click"));
        let step = &saved.steps[0];
        assert_eq!(step.name, "screen_capture");
        assert_eq!(step.status, "failed");
        let output = step.output.as_deref().unwrap_or("");
        assert!(output.contains("电脑控制功能未开启"), "{output}");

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

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_streams_and_persists_reasoning() {
        let env = setup_env(vec![sse(&[
            json!({"choices": [{"delta": {"reasoning_content": "先思考"}}]}),
            json!({"choices": [{"delta": {"reasoning_content": "再回答"}}]}),
            json!({"choices": [{"delta": {"content": "结论"}}]}),
            json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
        ])])
        .await;
        let (session, task) = seed_session(&env, "想一想");
        let (sink, events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let messages = env.db.list_messages(&session.id).unwrap();
        let assistant = messages
            .iter()
            .find(|message| message.role == "assistant")
            .unwrap();
        assert_eq!(assistant.reasoning.as_deref(), Some("先思考再回答"));
        assert_eq!(assistant.content, "结论");

        let events = events.lock().unwrap().clone();
        let reasoning: Vec<&str> = events
            .iter()
            .filter(|event| event["type"] == "assistantReasoningDelta")
            .filter_map(|event| event["delta"].as_str())
            .collect();
        assert_eq!(reasoning, vec!["先思考", "再回答"]);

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
        let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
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
        env.state.respond_approval(approval_id, true, None).unwrap();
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
        env.state.respond_approval(approval_id, false, None).unwrap();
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

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn hard_deny_rule_cannot_be_bypassed_by_full_mode() {
        let args = json!({"command": "shutdown -h now"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_term", "terminal_run", &args),
            final_stream("该命令被禁止，已改用其他方案。"),
        ])
        .await;
        env.db.set_setting("approval_mode", "full").unwrap();
        let (session, task) = seed_session(&env, "关机");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;
        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "error: {:?}", saved.error);
        assert_eq!(saved.steps[0].status, "denied");
        let audit = env.db.list_audit(&session.id, 10).unwrap();
        assert_eq!(audit[0].decision, "denied");
        assert!(
            audit[0]
                .rule_source
                .as_deref()
                .unwrap_or("")
                .contains("command_rule")
        );
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn session_remember_skips_second_approval() {
        let args = json!({"command": "echo remembered-ok"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_1", "terminal_run", &args),
            tool_call_stream("", "call_2", "terminal_run", &args),
            final_stream("两次都完成了。"),
        ])
        .await;
        let (session, task) = seed_session(&env, "跑两次");
        let events = Arc::new(Mutex::new(Vec::new()));
        let events_sink = events.clone();
        let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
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
        let request = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("approval request timed out")
            .expect("approval channel closed");
        let approval_id = request["approvalId"].as_str().unwrap();
        env.state
            .respond_approval(approval_id, true, Some("session"))
            .unwrap();
        tokio::time::timeout(Duration::from_secs(20), handle)
            .await
            .expect("agent run timed out")
            .unwrap();
        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "error: {:?}", saved.error);
        let events = events.lock().unwrap().clone();
        let approval_count = events
            .iter()
            .filter(|event| event["type"] == "approvalRequested")
            .count();
        assert_eq!(approval_count, 1);
        assert_eq!(saved.steps.len(), 2);
        assert!(saved.steps.iter().all(|step| step.status == "completed"));
        let audit = env.db.list_audit(&session.id, 10).unwrap();
        assert!(audit
            .iter()
            .any(|entry| entry.rule_source.as_deref() == Some("user:session_rule")));
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn todo_write_updates_task_plan_and_emits_event() {
        let args = json!({"todos":[
            {"content":"读取文件","status":"completed"},
            {"id":"t2","content":"生成报告","status":"in_progress"}
        ]})
        .to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_todo", "todo_write", &args),
            final_stream("已完成。"),
        ])
        .await;
        let (session, task) = seed_session(&env, "多步骤任务");
        let (sink, events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;
        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "error: {:?}", saved.error);
        assert_eq!(saved.todos.len(), 2);
        assert_eq!(saved.todos[1].id, "t2");
        assert_eq!(saved.todos[1].status, "in_progress");
        let events = events.lock().unwrap().clone();
        assert!(events.iter().any(|event| {
            event["type"] == "todoUpdated"
                && event["todos"].as_array().is_some_and(|items| items.len() == 2)
        }));
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn background_process_tools_run_and_return_output() {
        let start_args = json!({"command": "echo openwork-proc-ok", "label": "echo-test"})
            .to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_proc", "process_start", &start_args),
            final_stream("进程已启动。"),
        ])
        .await;
        env.db.set_setting("approval_mode", "auto").unwrap();
        let (session, task) = seed_session(&env, "跑个后台进程");
        let (sink, events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;
        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "error: {:?}", saved.error);
        assert_eq!(saved.steps[0].name, "process_start");
        assert_eq!(saved.steps[0].status, "completed");
        let output = saved.steps[0].output.clone().unwrap_or_default();
        assert!(output.contains("openwork-proc-ok"), "output: {output}");
        let audit = env.db.list_audit(&session.id, 10).unwrap();
        assert!(audit
            .iter()
            .any(|entry| entry.tool == "process_start" && entry.decision == "allowed"));
        let events = events.lock().unwrap().clone();
        assert!(events.iter().any(|event| {
            event["type"] == "processUpdated"
                && event["delta"].as_str().unwrap_or("").contains("openwork-proc-ok")
        }));
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn explore_task_subagent_returns_summary() {
        let args = json!({
            "description": "调查项目",
            "prompt": "项目做什么",
            "subagent_type": "explore"
        })
        .to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_task", "task", &args),
            final_stream("子代理结论：这是一个测试项目。"),
            final_stream("调查结果：这是一个测试项目。"),
        ])
        .await;
        let (session, task) = seed_session(&env, "调查一下项目");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;
        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "error: {:?}", saved.error);
        assert!(saved.steps[0]
            .output
            .clone()
            .unwrap_or_default()
            .contains("子代理结论"));
        let requests = env.llm.captured.lock().unwrap().clone();
        assert_eq!(requests.len(), 3);
        let sub_system = requests[1]["messages"][0]["content"].as_str().unwrap();
        assert!(sub_system.contains("只读探索子代理"));
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn llm_retries_transient_server_error() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let sse_body = final_stream("重试后成功");
        let server = tokio::spawn(async move {
            for attempt in 0..2 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let response = if attempt == 0 {
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_string()
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        sse_body.len(),
                        sse_body
                    )
                };
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        let config = ProviderConfig {
            api_type: API_TYPE_CHAT.to_string(),
            base_url: format!("http://{addr}/v1"),
            api_key: String::new(),
            model: "mock".to_string(),
            model_display_name: "mock".to_string(),
            session_id: String::new(),
            thinking_effort: None,
            vision: false,
        };
        let client = reqwest::Client::new();
        let outcome = llm::stream_chat(
            &client,
            &config,
            &[json!({"role": "user", "content": "hi"})],
            &[],
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(outcome.content, "重试后成功");
        server.await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn task_budget_wraps_up_gracefully() {
        let args = json!({"path":"a.txt","content":"data"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_w", "file_write", &args),
            final_stream("已完成文件写入，无剩余事项。"),
        ])
        .await;
        env.db.set_setting("task_max_rounds", "1").unwrap();
        let (session, task) = seed_session(&env, "写文件");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;
        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        assert!(saved.error.is_none());
        assert!(env.ws.join("a.txt").exists());
        let requests = env.llm.captured.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].get("tools").is_none());
        let system = requests[1]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("最后一步"));
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn interrupted_task_can_resume_from_history() {
        let env = setup_env(vec![final_stream("恢复后继续完成。")]).await;
        let (session, task) = seed_session(&env, "继续任务");
        let calls = json!([{"id":"call_prev","type":"function","function":{"name":"file_read","arguments":"{\"path\":\"a.txt\"}"}}]);
        env.db
            .insert_message(NewMessage {
                session_id: &session.id,
                task_id: Some(&task.id),
                role: "assistant",
                content: "",
                reasoning: None,
                tool_calls: Some(&calls),
                tool_call_id: None,
                name: None,
                attachments: None,
            })
            .unwrap();
        assert_eq!(env.db.recover_interrupted_tasks().unwrap(), 1);
        let recovered = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(recovered.status, TASK_INTERRUPTED);
        env.db.set_task_status(&task.id, TASK_RUNNING, None).unwrap();
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;
        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        assert!(requests[0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| message["role"] == "tool"
                && message["tool_call_id"] == "call_prev"));
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[test]
    fn user_mentions_expand_to_file_contents() {
        let ws = std::env::temp_dir().join(format!(
            "openwork-mention-test-{}",
            crate::models::new_id()
        ));
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(ws.join("app.ts"), "export const server = 'nestjs';").unwrap();
        let roots = vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: ws.canonicalize().unwrap(),
        }];
        let mut messages = vec![json!({
            "role": "user",
            "content": "帮我看看 @app.ts 的架构，再读一下 @missing.ts"
        })];
        expand_file_mentions(&roots, &mut messages);
        let content = messages[0]["content"].as_str().unwrap();
        assert!(content.contains("[用户 @ 提及的文件]"), "{content}");
        assert!(content.contains("### app.ts"), "{content}");
        assert!(content.contains("export const server = 'nestjs';"), "{content}");
        assert!(!content.contains("### missing.ts"), "{content}");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn bot_mentions_expand_to_profile_and_memory() {
        let root = std::env::temp_dir().join(format!(
            "openwork-bot-mention-test-{}",
            crate::models::new_id()
        ));
        let make_bot = |id: &str, name: &str, persona: &str| Bot {
            id: id.to_string(),
            name: name.to_string(),
            title: "设计师".to_string(),
            icon: "bot".to_string(),
            color: "#3b82f6".to_string(),
            persona: persona.to_string(),
            workspace_id: None,
            abilities: BotAbilities::default(),
            models: vec![],
            default_model: None,
            image_model: None,
            video_model: None,
            enabled: true,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let bot = make_bot("b1", "小图", "只做海报");
        let other = make_bot("b2", "小图2", "只做视频");
        let memory_path = rules::bot_memory_path(&root, &bot.id);
        std::fs::create_dir_all(memory_path.parent().unwrap()).unwrap();
        std::fs::write(&memory_path, "偏好竖版 3:4").unwrap();
        let mut messages = vec![json!({
            "role": "user",
            "content": "请 @小图 出图，再问问 @小图2 的进度"
        })];
        expand_bot_mentions(&[bot.clone(), other.clone()], &root, &mut messages);
        let content = messages[0]["content"].as_str().unwrap();
        assert!(content.contains("[用户 @ 提及的机器人]"), "{content}");
        assert!(content.contains("### 小图（设计师）"), "{content}");
        assert!(content.contains("只做海报"), "{content}");
        assert!(content.contains("偏好竖版 3:4"), "{content}");
        assert!(content.contains("### 小图2（设计师）"), "{content}");
        let mentions = extract_bot_mentions("@小图2 你好", &[bot, other]);
        assert_eq!(mentions.len(), 1);
        assert_eq!(mentions[0].id, "b2");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mentioned_bots_extend_abilities_and_media_models() {
        let model = |provider: &str, id: &str| ModelRef {
            provider_id: provider.to_string(),
            model_id: id.to_string(),
        };
        let make_bot = |id: &str,
                        name: &str,
                        abilities: BotAbilities,
                        image_model: Option<ModelRef>| Bot {
            id: id.to_string(),
            name: name.to_string(),
            title: String::new(),
            icon: "bot".to_string(),
            color: "#3b82f6".to_string(),
            persona: String::new(),
            workspace_id: None,
            abilities,
            models: vec![],
            default_model: None,
            image_model,
            video_model: None,
            enabled: true,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let mentioned = make_bot(
            "b2",
            "生图专家",
            BotAbilities {
                image: true,
                skills: vec!["poster".to_string()],
                ..BotAbilities::default()
            },
            Some(model("p2", "image-2")),
        );
        let idle = make_bot(
            "b3",
            "其它",
            BotAbilities::default(),
            Some(model("p3", "image-3")),
        );
        let merged = merge_bot_abilities(&BotAbilities::default(), &[mentioned.clone()]);
        assert!(merged.image);
        assert!(!merged.video);
        assert_eq!(merged.skills, vec!["poster".to_string()]);
        let models = collect_media_models(
            Some(&model("p1", "image-1")),
            &[mentioned.clone(), idle],
            |abilities| abilities.image,
            |bot| bot.image_model.as_ref(),
        );
        let ids: Vec<&str> = models.iter().map(|item| item.model_id.as_str()).collect();
        assert_eq!(ids, vec!["image-1", "image-2"]);

        let message = |seq: i64, role: &str, content: &str| Message {
            seq,
            id: format!("m{seq}"),
            session_id: "s".to_string(),
            task_id: None,
            role: role.to_string(),
            content: content.to_string(),
            reasoning: None,
            tool_calls: None,
            tool_call_id: None,
            name: None,
            attachments: None,
            created_at: String::new(),
        };
        let found = collect_mentioned_bots(
            &[
                message(1, "user", "@生图专家 早期消息"),
                message(2, "user", "现在再试 @生图专家"),
                message(3, "assistant", "参考 @其它"),
            ],
            1,
            &[mentioned, make_bot("b4", "其它", BotAbilities::default(), None)],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "b2");
        assert_eq!(found[0].name, "生图专家");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_loads_workspace_agents_md() {
        let env = setup_env(vec![final_stream("好的。")]).await;
        std::fs::write(env.ws.join("AGENTS.md"), "# 约定\n使用 NestJS 架构").unwrap();
        let (session, task) = seed_session(&env, "这个项目架构是什么");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("工作区约定"), "{system}");
        assert!(system.contains("使用 NestJS 架构"), "{system}");

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_loads_only_selected_rule_provider() {
        let env = setup_env(vec![final_stream("好的。")]).await;
        std::fs::create_dir_all(env.ws.join(".qoder/rules")).unwrap();
        std::fs::write(
            env.ws.join(".qoder/rules/project_rules.md"),
            "---\ntrigger: always_on\n---\nQODER 规则正文",
        )
        .unwrap();
        std::fs::create_dir_all(env.ws.join(".trae/rules")).unwrap();
        std::fs::write(
            env.ws.join(".trae/rules/project_rules.md"),
            "---\nalwaysApply: true\n---\nTRAE 规则正文",
        )
        .unwrap();
        env.db
            .set_workspace_rule_provider(&env.workspace_id, "qoder")
            .unwrap();
        let (session, task) = seed_session(&env, "开始工作");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("QODER 规则正文"), "{system}");
        assert!(system.contains("当前规则类型：Qoder"), "{system}");
        assert!(!system.contains("TRAE 规则正文"), "{system}");

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_memory_tool_appends_and_summary_is_injected() {
        let append_args =
            json!({"action": "append", "scope": "user", "content": "偏好中文要点列表"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_memory", "memory", &append_args),
            final_stream("已记住。"),
        ])
        .await;
        std::fs::create_dir_all(&env.state.memory_root).unwrap();
        std::fs::write(
            rules::user_memory_path(&env.state.memory_root),
            "# 记忆\n\n## 摘要\n用户偏好简洁回复\n",
        )
        .unwrap();
        let (session, task) = seed_session(&env, "记住以后用要点列表回答");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("用户偏好简洁回复"), "{system}");
        let tool_names: Vec<&str> = requests[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect();
        assert!(tool_names.contains(&"memory"), "{tool_names:?}");
        let memory = std::fs::read_to_string(rules::user_memory_path(&env.state.memory_root)).unwrap();
        assert!(memory.contains("偏好中文要点列表"), "{memory}");

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bot_session_injects_persona_memory_and_gates_capabilities() {
        let append_args =
            json!({"action": "append", "scope": "bot", "content": "海报默认竖版 3:4"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_memory", "memory", &append_args),
            final_stream("已完成。"),
            final_stream("第二次完成。"),
        ])
        .await;
        let bot_input = BotInput {
            id: None,
            name: "小图".to_string(),
            title: "视觉设计师".to_string(),
            icon: None,
            color: None,
            persona: "只做暖色手绘风海报".to_string(),
            workspace_id: Some(env.workspace_id.clone()),
            abilities: BotAbilities::default(),
            models: vec![],
            default_model: None,
            image_model: None,
            video_model: None,
            enabled: true,
            routines: vec![],
        };
        let bot = env.db.save_bot(&bot_input, &[]).unwrap();
        let memory_path = rules::bot_memory_path(&env.state.memory_root, &bot.id);
        std::fs::create_dir_all(memory_path.parent().unwrap()).unwrap();
        std::fs::write(&memory_path, "# 记忆\n\n## 摘要\n偏好竖版 3:4\n").unwrap();
        let session = env
            .db
            .create_bot_session("小图 · 对话", Some(&env.workspace_id), &bot.id, None)
            .unwrap();
        env.db
            .insert_message(NewMessage {
                session_id: &session.id,
                task_id: None,
                role: "user",
                content: "做一张海报",
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
            })
            .unwrap();
        let task = env.db.create_task(&session.id, "做一张海报").unwrap();
        let (sink, _events) = collecting_sink();
        run_task(
            sink,
            env.state.clone(),
            session.id.clone(),
            task.id.clone(),
        )
        .await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("你是「小图」，视觉设计师"), "{system}");
        assert!(system.contains("只做暖色手绘风海报"), "{system}");
        assert!(system.contains("偏好竖版 3:4"), "{system}");
        assert!(system.contains("scope=bot"), "{system}");
        assert!(!system.contains("## 内置浏览器"), "{system}");
        assert!(!system.contains("web_search"), "{system}");
        let tool_names: Vec<&str> = requests[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect();
        assert!(!tool_names.contains(&"web_search"), "{tool_names:?}");
        assert!(
            !tool_names.iter().any(|name| name.starts_with("browser_")),
            "{tool_names:?}"
        );
        let memory = std::fs::read_to_string(&memory_path).unwrap();
        assert!(memory.contains("海报默认竖版 3:4"), "{memory}");
        assert!(!rules::user_memory_path(&env.state.memory_root).exists());

        // Turning on the browser ability exposes the browser prompt for this bot.
        let mut edit = bot_input.clone();
        edit.id = Some(bot.id.clone());
        edit.abilities.browser = true;
        env.db.save_bot(&edit, &[]).unwrap();
        let session2 = env
            .db
            .create_bot_session("小图 · 对话 2", Some(&env.workspace_id), &bot.id, None)
            .unwrap();
        env.db
            .insert_message(NewMessage {
                session_id: &session2.id,
                task_id: None,
                role: "user",
                content: "打开网页看看",
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
            })
            .unwrap();
        let task2 = env.db.create_task(&session2.id, "打开网页看看").unwrap();
        let (sink2, _events2) = collecting_sink();
        run_task(
            sink2,
            env.state.clone(),
            session2.id.clone(),
            task2.id.clone(),
        )
        .await;
        let saved2 = env.db.get_task(&task2.id).unwrap().unwrap();
        assert_eq!(saved2.status, TASK_COMPLETED, "task error: {:?}", saved2.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let last_system = requests
            .last()
            .unwrap()["messages"][0]["content"]
            .as_str()
            .unwrap();
        assert!(last_system.contains("## 内置浏览器"), "{last_system}");

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn agent_activates_glob_and_manual_rules() {
        let read_args = json!({"path": "src/app.ts"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_read", "file_read", &read_args),
            final_stream("完成"),
        ])
        .await;
        std::fs::create_dir_all(env.ws.join("src")).unwrap();
        std::fs::write(env.ws.join("src/app.ts"), "export const app = 1;").unwrap();
        std::fs::create_dir_all(env.ws.join(".openwork/rules")).unwrap();
        std::fs::write(
            env.ws.join(".openwork/rules/glob.md"),
            "---\ntrigger: glob\nglob:\n  - src/**/*.ts\n---\nGLOB 规则正文",
        )
        .unwrap();
        std::fs::write(
            env.ws.join(".openwork/rules/manual-rule.md"),
            "---\ntrigger: manual\n---\nMANUAL 规则正文",
        )
        .unwrap();
        let (session, task) = seed_session(&env, "查看 src/app.ts 并参考 #manual-rule");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        assert!(requests.len() >= 2);
        let first_system = requests[0]["messages"][0]["content"].as_str().unwrap();
        assert!(first_system.contains("MANUAL 规则正文"), "{first_system}");
        assert!(!first_system.contains("GLOB 规则正文"), "{first_system}");
        let second_system = requests[1]["messages"][0]["content"].as_str().unwrap();
        assert!(second_system.contains("GLOB 规则正文"), "{second_system}");
        assert!(second_system.contains("已激活的规则"), "{second_system}");

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn explore_subagent_runs_read_only_loop() {
        let explore_args = json!({"question": "项目入口在哪"}).to_string();
        let glob_args = json!({"pattern": "*.txt"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_explore", "explore", &explore_args),
            tool_call_stream("", "call_glob", "glob", &glob_args),
            final_stream("结论：入口是 readme.txt"),
            final_stream("架构说明在 readme.txt。"),
        ])
        .await;
        std::fs::write(env.ws.join("readme.txt"), "OpenWork 架构说明").unwrap();
        let (session, task) = seed_session(&env, "看看项目结构");
        let (sink, _events) = collecting_sink();
        let result = tokio::time::timeout(
            Duration::from_secs(15),
            run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()),
        )
        .await;
        assert!(result.is_ok(), "explore run timed out");

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        assert_eq!(requests.len(), 4);
        let sub_tools: Vec<&str> = requests[1]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect();
        assert!(sub_tools.contains(&"grep"));
        assert!(sub_tools.contains(&"glob"));
        assert!(sub_tools.contains(&"file_read"));
        assert!(!sub_tools.contains(&"file_write"));
        assert!(!sub_tools.contains(&"terminal_run"));
        assert!(!sub_tools.contains(&"explore"));
        let sub_system = requests[1]["messages"][0]["content"].as_str().unwrap();
        assert!(sub_system.contains("只读探索子代理"), "{sub_system}");

        let explore_step = saved
            .steps
            .iter()
            .find(|step| step.name == "explore")
            .expect("explore step should exist");
        assert_eq!(explore_step.status, "completed");
        assert!(
            explore_step
                .output
                .as_deref()
                .is_some_and(|output| output.contains("结论：入口是 readme.txt"))
        );

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_records_file_changes_for_writes() {
        let write1 = json!({"path": "notes.txt", "content": "a\nc\nd\n"}).to_string();
        let write2 = json!({"path": "notes.txt", "content": "a\nc\nd\ne\n"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_w1", "file_write", &write1),
            tool_call_stream("", "call_w2", "file_write", &write2),
            final_stream("已完成。"),
        ])
        .await;
        std::fs::write(env.ws.join("notes.txt"), "a\nb\n").unwrap();
        let (session, task) = seed_session(&env, "改一下 notes");
        let (sink, events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let changes = env.db.latest_file_changes(&session.id).unwrap();
        assert_eq!(
            changes,
            vec![crate::models::FileChange {
                path: "notes.txt".to_string(),
                added: 3,
                removed: 1,
                deleted: false,
                reversible: true,
            }]
        );
        let events = events.lock().unwrap().clone();
        let last_update = events
            .iter()
            .rev()
            .find(|event| event["type"] == "fileChangesUpdated")
            .expect("file change event should be emitted");
        assert_eq!(last_update["files"][0]["path"], "notes.txt");
        assert_eq!(last_update["files"][0]["added"], 3);
        assert_eq!(last_update["files"][0]["removed"], 1);

        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_edits_files_with_snapshot_and_records_changes() {
        let args = json!({
            "path": "notes.txt",
            "edits": [{"old": "beta", "new": "BETA"}]
        })
        .to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_edit", "edit", &args),
            final_stream("已修改。"),
        ])
        .await;
        std::fs::write(env.ws.join("notes.txt"), "alpha\nbeta\ngamma\n").unwrap();
        let (session, task) = seed_session(&env, "把 beta 改成大写");
        let (sink, events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        assert_eq!(saved.steps.len(), 1);
        assert_eq!(saved.steps[0].name, "edit");
        assert_eq!(
            std::fs::read_to_string(env.ws.join("notes.txt")).unwrap(),
            "alpha\nBETA\ngamma\n"
        );
        let changes = env.db.latest_file_changes(&session.id).unwrap();
        assert_eq!(
            changes,
            vec![FileChange {
                path: "notes.txt".to_string(),
                added: 1,
                removed: 1,
                deleted: false,
                reversible: true,
            }]
        );
        let records = env.db.file_change_records(&task.id).unwrap();
        assert_eq!(records.len(), 1);
        assert!(records[0].baseline_exists);
        assert!(records[0].reversible());
        let snapshot_path = records[0].snapshot_path.as_ref().unwrap();
        assert!(std::path::Path::new(snapshot_path).is_file());
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|event| event["type"] == "fileChangesUpdated"));

        let roots = vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: env.ws.clone(),
        }];
        snapshots::revert(&records[0], &roots).unwrap();
        assert_eq!(
            std::fs::read_to_string(env.ws.join("notes.txt")).unwrap(),
            "alpha\nbeta\ngamma\n"
        );

        let _ = std::fs::remove_dir_all(&env.ws);
        let _ = std::fs::remove_dir_all(&env.state.snapshots_root);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn file_delete_requires_approval_and_can_be_reverted() {
        let args = json!({"path": "victim.txt"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_del", "file_delete", &args),
            final_stream("已删除。"),
        ])
        .await;
        std::fs::write(env.ws.join("victim.txt"), "line1\nline2\n").unwrap();
        let (handle, mut rx, _events) = start_terminal_flow(&env).await;
        let session = env.db.list_sessions().unwrap().remove(0);

        let request = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("approval request timed out")
            .expect("approval channel closed");
        assert_eq!(request["type"], "approvalRequested");
        assert_eq!(request["kind"], "file");
        assert!(request["command"].as_str().unwrap().contains("victim.txt"));
        assert!(
            env.ws.join("victim.txt").exists(),
            "file must not be deleted before approval"
        );
        env.state
            .respond_approval(request["approvalId"].as_str().unwrap(), true, None)
            .unwrap();
        tokio::time::timeout(Duration::from_secs(15), handle)
            .await
            .expect("agent run timed out")
            .unwrap();

        let task_id = request["taskId"].as_str().unwrap().to_string();
        let saved = env.db.get_task(&task_id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        assert!(!env.ws.join("victim.txt").exists());
        let changes = env.db.latest_file_changes(&session.id).unwrap();
        assert_eq!(
            changes,
            vec![FileChange {
                path: "victim.txt".to_string(),
                added: 0,
                removed: 2,
                deleted: true,
                reversible: true,
            }]
        );
        let audit = env.db.list_audit(&session.id, 10).unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].tool, "file_delete");
        assert_eq!(audit[0].decision, "allowed");

        let records = env.db.file_change_records(&task_id).unwrap();
        let roots = vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: env.ws.clone(),
        }];
        snapshots::revert(&records[0], &roots).unwrap();
        assert_eq!(
            std::fs::read_to_string(env.ws.join("victim.txt")).unwrap(),
            "line1\nline2\n"
        );

        let _ = std::fs::remove_dir_all(&env.ws);
        let _ = std::fs::remove_dir_all(&env.state.snapshots_root);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn file_delete_denied_keeps_file_and_audits() {
        let args = json!({"path": "victim.txt"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_del", "file_delete", &args),
            final_stream("好的，不删了。"),
        ])
        .await;
        std::fs::write(env.ws.join("victim.txt"), "keep me").unwrap();
        let (handle, mut rx, _events) = start_terminal_flow(&env).await;
        let session = env.db.list_sessions().unwrap().remove(0);
        let request = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("approval request timed out")
            .expect("approval channel closed");
        env.state
            .respond_approval(request["approvalId"].as_str().unwrap(), false, None)
            .unwrap();
        tokio::time::timeout(Duration::from_secs(15), handle)
            .await
            .expect("agent run timed out")
            .unwrap();

        assert!(env.ws.join("victim.txt").exists());
        let audit = env.db.list_audit(&session.id, 10).unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].decision, "denied");
        assert!(env.db.latest_file_changes(&session.id).unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&env.ws);
        let _ = std::fs::remove_dir_all(&env.state.snapshots_root);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_image_read_without_vision_returns_text_hint() {
        let args = json!({"path": "logo.png"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_img", "file_read", &args),
            final_stream("无法查看图片。"),
        ])
        .await;
        std::fs::write(env.ws.join("logo.png"), b"\x89PNG\r\n\x1a\nfake").unwrap();
        let (session, task) = seed_session(&env, "看下图片");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let messages = env.db.list_messages(&session.id).unwrap();
        let tool_message = messages.iter().find(|message| message.role == "tool").unwrap();
        assert!(tool_message.attachments.is_none());
        assert!(tool_message.content.contains("未启用视觉能力"), "{}", tool_message.content);
        let requests = env.llm.captured.lock().unwrap().clone();
        let second = requests[1]["messages"].as_array().unwrap();
        let tool_request = second
            .iter()
            .find(|message| message["role"] == "tool" && message["tool_call_id"] == "call_img")
            .unwrap();
        assert!(tool_request["content"].is_string(), "{}", tool_request["content"]);

        let _ = std::fs::remove_dir_all(&env.ws);
        let _ = std::fs::remove_dir_all(&env.state.snapshots_root);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn agent_image_read_with_vision_attaches_image() {
        let args = json!({"path": "logo.png"}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_img", "file_read", &args),
            final_stream("看到了图片。"),
        ])
        .await;
        let mut configs = std::collections::BTreeMap::new();
        configs.insert(
            "mock-model".to_string(),
            ModelConfig {
                context_windows: vec!["200K".to_string()],
                default_context_window: "200K".to_string(),
                capabilities: vec!["vision".to_string()],
                thinking_efforts: Vec::new(),
                thinking_effort: String::new(),
                kind: MODEL_KIND_CHAT.to_string(),
                protocol: String::new(),
            },
        );
        let provider = env
            .state
            .config
            .insert_model_provider(
                "视觉模型",
                API_TYPE_CHAT,
                &env.llm.base_url,
                "sk-test",
                &["mock-model".to_string()],
                &std::collections::BTreeMap::new(),
                &configs,
            )
            .unwrap();
        env.state
            .config
            .set_active_model(&provider.id, "mock-model")
            .unwrap();
        std::fs::write(env.ws.join("logo.png"), b"\x89PNG\r\n\x1a\nfake").unwrap();
        let (session, task) = seed_session(&env, "看下图片");
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let messages = env.db.list_messages(&session.id).unwrap();
        let tool_message = messages.iter().find(|message| message.role == "tool").unwrap();
        let attachments = tool_message
            .attachments
            .as_ref()
            .expect("image attachment should be stored");
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].mime, "image/png");
        assert!(attachments[0].path.ends_with("logo.png"));
        let requests = env.llm.captured.lock().unwrap().clone();
        let second = requests[1]["messages"].as_array().unwrap();
        let tool_request = second
            .iter()
            .find(|message| message["role"] == "tool" && message["tool_call_id"] == "call_img")
            .unwrap();
        let parts = tool_request["content"]
            .as_array()
            .expect("vision tool content should be multimodal array");
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(parts[1]["type"], "image_url");
        assert!(parts[1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));

        let _ = std::fs::remove_dir_all(&env.ws);
        let _ = std::fs::remove_dir_all(&env.state.snapshots_root);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_drains_steer_messages_before_next_round() {
        let env = setup_env(vec![final_stream("收到插话。")]).await;
        let (session, task) = seed_session(&env, "做点事");
        env.state.push_steer(&task.id, "补充：优先说明架构".to_string());
        let (sink, _events) = collecting_sink();
        run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()).await;

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let requests = env.llm.captured.lock().unwrap().clone();
        let messages = requests[0]["messages"].as_array().unwrap();
        assert!(
            messages
                .iter()
                .any(|message| message["role"] == "user" && message["content"] == "补充：优先说明架构")
        );
        let stored = env.db.list_messages(&session.id).unwrap();
        assert!(
            stored
                .iter()
                .any(|message| message.role == "user" && message.content == "补充：优先说明架构")
        );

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
        assert!(!is_risky_command(
            "node -e \"const s=require('fs').readFileSync('a','utf8');console.log([...s.matchAll(/^model (\\w+)/gm)].length)\""
        ));
        assert!(!is_risky_command(
            "powershell -NoProfile -Command \"Select-String -Path docs/README.md -Pattern '^model ' | ForEach-Object { $_.Line }\""
        ));
        assert!(!is_risky_command("grep -rn \"architecture\" docs/README.md"));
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
            .respond_approval(request["approvalId"].as_str().unwrap(), false, None)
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

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_keeps_running_past_old_round_limit() {
        let mut scripts = Vec::new();
        for index in 0..15 {
            let args = json!({
                "path": format!("file-{index}.md"),
                "content": format!("内容 {index}")
            })
            .to_string();
            scripts.push(tool_call_stream(
                "",
                &format!("call_write_{index}"),
                "file_write",
                &args,
            ));
        }
        scripts.push(final_stream("全部文件已生成。"));
        let env = setup_env(scripts).await;
        let (session, task) = seed_session(&env, "生成 15 个文件");
        let (sink, _events) = collecting_sink();
        tokio::time::timeout(
            Duration::from_secs(30),
            run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()),
        )
        .await
        .expect("agent run timed out");

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        assert_eq!(saved.steps.len(), 15);
        assert_eq!(env.llm.captured.lock().unwrap().len(), 16);
        assert_eq!(
            std::fs::read_to_string(env.ws.join("file-14.md")).unwrap(),
            "内容 14"
        );
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_stops_repeated_identical_tool_rounds() {
        let args = json!({}).to_string();
        let env = setup_env(vec![
            tool_call_stream("", "call_1", "file_list", &args),
            tool_call_stream("", "call_2", "file_list", &args),
            tool_call_stream("", "call_3", "file_list", &args),
        ])
        .await;
        let (session, task) = seed_session(&env, "列一下目录");
        let (sink, _events) = collecting_sink();
        tokio::time::timeout(
            Duration::from_secs(15),
            run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()),
        )
        .await
        .expect("agent run timed out");

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_FAILED);
        assert!(
            saved.error.unwrap_or_default().contains("重复"),
            "expected repeated-call guard to explain the stop"
        );
        assert_eq!(env.llm.captured.lock().unwrap().len(), 3);
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn agent_auto_compacts_context_when_window_is_tight() {
        let env = setup_env(vec![
            final_stream("此前对话摘要：用户要写一份报告。"),
            final_stream("已基于摘要继续完成。"),
        ])
        .await;
        let mut configs = std::collections::BTreeMap::new();
        configs.insert(
            "mock-model".to_string(),
            ModelConfig {
                context_windows: vec!["100".to_string()],
                default_context_window: "100".to_string(),
                capabilities: Vec::new(),
                thinking_efforts: Vec::new(),
                thinking_effort: String::new(),
                kind: MODEL_KIND_CHAT.to_string(),
                protocol: String::new(),
            },
        );
        let provider = env
            .state
            .config
            .insert_model_provider(
                "紧凑窗口",
                API_TYPE_CHAT,
                &env.llm.base_url,
                "sk-test",
                &["mock-model".to_string()],
                &std::collections::BTreeMap::new(),
                &configs,
            )
            .unwrap();
        env.state
            .config
            .set_active_model(&provider.id, "mock-model")
            .unwrap();

        let (session, task) = seed_session(&env, &"请帮我分析这份很长的资料。".repeat(20));
        let (sink, events) = collecting_sink();
        tokio::time::timeout(
            Duration::from_secs(15),
            run_task(sink, env.state.clone(), session.id.clone(), task.id.clone()),
        )
        .await
        .expect("agent run timed out");

        let saved = env.db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(saved.status, TASK_COMPLETED, "task error: {:?}", saved.error);
        let refreshed = env.db.get_session(&session.id).unwrap().unwrap();
        assert_eq!(
            refreshed.context_summary.as_deref(),
            Some("此前对话摘要：用户要写一份报告。")
        );
        assert!(refreshed.context_cutoff_seq > 0);

        let requests = env.llm.captured.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert!(requests[0]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("压缩助手"));
        assert!(requests[1]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("此前对话摘要"));
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|event| event["type"] == "sessionUpdated"));
        let _ = std::fs::remove_dir_all(&env.ws);
    }

    #[test]
    fn user_message_with_attachments_inlines_images_and_lists_files() {
        let dir = std::env::temp_dir().join(format!("openwork-user-att-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("shot.png");
        std::fs::write(&image, [137u8, 80, 78, 71]).unwrap();
        let doc = dir.join("contract.pdf");
        std::fs::write(&doc, b"pdf").unwrap();
        let mut user = message("user", "帮我看下这份合同和截图");
        user.attachments = Some(vec![
            MessageAttachment {
                mime: "image/png".to_string(),
                path: image.to_string_lossy().to_string(),
            },
            MessageAttachment {
                mime: "application/pdf".to_string(),
                path: doc.to_string_lossy().to_string(),
            },
        ]);
        let history = build_llm_history(&[user], "sys", false, true);
        let content = &history[1]["content"];
        let parts = content.as_array().expect("user content should be multimodal");
        assert_eq!(parts[0]["type"], "text");
        let text = parts[0]["text"].as_str().unwrap();
        assert!(text.contains("[用户附件]"));
        assert!(text.contains("shot.png"));
        assert!(text.contains("contract.pdf"));
        assert_eq!(parts[1]["type"], "image_url");
        assert!(parts[1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn user_message_without_vision_keeps_image_as_file_reference() {
        let dir = std::env::temp_dir().join(format!("openwork-user-att-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("shot.png");
        std::fs::write(&image, [137u8, 80, 78, 71]).unwrap();
        let mut user = message("user", "帮我看下截图");
        user.attachments = Some(vec![MessageAttachment {
            mime: "image/png".to_string(),
            path: image.to_string_lossy().to_string(),
        }]);
        let history = build_llm_history(&[user], "sys", false, false);
        let text = history[1]["content"]
            .as_str()
            .expect("non-vision user content should stay plain text");
        assert!(text.contains("shot.png"));
        assert!(text.contains("未启用视觉能力"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
