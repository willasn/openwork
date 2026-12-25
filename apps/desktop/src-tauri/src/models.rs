use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
pub const API_TYPE_CHAT: &str = "chat_completions";
pub const API_TYPE_RESPONSES: &str = "responses";
pub const API_TYPE_ANTHROPIC: &str = "anthropic_messages";
pub const MODEL_KIND_CHAT: &str = "chat";
pub const MODEL_KIND_IMAGE: &str = "image";
pub const MODEL_KIND_VIDEO: &str = "video";
pub const PROTOCOL_OPENAI_IMAGES: &str = "openai_images";
pub const PROTOCOL_GOOGLE_IMAGES: &str = "google_images";
pub const PROTOCOL_ARK_IMAGES: &str = "ark_images";
pub const PROTOCOL_DASHSCOPE_IMAGES: &str = "dashscope_images";
pub const PROTOCOL_ARK_VIDEOS: &str = "ark_videos";
pub const PROTOCOL_DASHSCOPE_VIDEOS: &str = "dashscope_videos";
pub const KEY_ACTIVE_MODEL_PROVIDER: &str = "active_model_provider_id";
pub const KEY_ACTIVE_MODEL_ID: &str = "active_model_id";
pub const KEY_WEB_SEARCH_ENABLED: &str = "web_search_enabled";
pub const KEY_WEB_SEARCH_PROVIDER: &str = "web_search_provider";
pub const KEY_WEB_SEARCH_API_KEY: &str = "web_search_api_key";
pub const KEY_COMPUTER_CONTROL_ENABLED: &str = "computer_control_enabled";
pub const KEY_WORKSPACE_SESSION_LIMIT: &str = "workspace_session_limit";
pub const DEFAULT_WORKSPACE_SESSION_LIMIT: u32 = 2;
pub const MAX_WORKSPACE_SESSION_LIMIT: u32 = 50;
pub const KEY_THEME: &str = "ui_theme";
pub const APPROVAL_MODE_ASK: &str = "ask";
pub const APPROVAL_MODE_AUTO: &str = "auto";
pub const APPROVAL_MODE_FULL: &str = "full";
pub const TASK_RUNNING: &str = "running";
pub const TASK_WAITING_APPROVAL: &str = "waiting_approval";
pub const TASK_COMPLETED: &str = "completed";
pub const TASK_FAILED: &str = "failed";
pub const TASK_CANCELLED: &str = "cancelled";
pub const TASK_INTERRUPTED: &str = "interrupted";

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let prefix: String = text.chars().take(max_chars).collect();
    format!("{prefix}…")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub title: String,
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub context_summary: Option<String>,
    #[serde(default)]
    pub context_cutoff_seq: i64,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub worktree_branch: Option<String>,
    #[serde(default)]
    pub worktree_base: Option<String>,
    #[serde(default)]
    pub worktree_source: Option<String>,
    #[serde(default)]
    pub bot_id: Option<String>,
    #[serde(default)]
    pub routine_id: Option<String>,
    #[serde(default)]
    pub model_provider_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

fn default_rule_providers() -> Vec<String> {
    vec!["openwork".to_string()]
}

fn default_include_agents() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub folders: Vec<String>,
    pub icon: String,
    pub color: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default = "default_rule_providers")]
    pub rule_providers: Vec<String>,
    #[serde(default = "default_include_agents")]
    pub include_agents: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchInfo {
    pub is_repo: bool,
    pub current: Option<String>,
    pub branches: Vec<String>,
    pub worktree_supported: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeRemoval {
    pub session: Session,
    pub kept_branch: Option<String>,
}

pub(crate) fn default_bot_icon() -> String {
    "bot".to_string()
}

pub(crate) fn default_bot_color() -> String {
    "#3b82f6".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BotAbilities {
    #[serde(default)]
    pub image: bool,
    #[serde(default)]
    pub video: bool,
    #[serde(default)]
    pub web: bool,
    #[serde(default)]
    pub browser: bool,
    #[serde(default)]
    pub computer: bool,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub connectors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModelRef {
    pub provider_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bot {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default = "default_bot_icon")]
    pub icon: String,
    #[serde(default = "default_bot_color")]
    pub color: String,
    #[serde(default)]
    pub persona: String,
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub abilities: BotAbilities,
    #[serde(default)]
    pub models: Vec<ModelRef>,
    #[serde(default)]
    pub default_model: Option<ModelRef>,
    #[serde(default)]
    pub image_model: Option<ModelRef>,
    #[serde(default)]
    pub video_model: Option<ModelRef>,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRoutine {
    pub id: String,
    pub bot_id: String,
    pub name: String,
    pub prompt: String,
    pub schedule_kind: String,
    pub schedule_value: String,
    pub timezone: String,
    pub expires_at: Option<String>,
    pub enabled: bool,
    pub next_run_at: String,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRoutineInput {
    pub id: Option<String>,
    pub name: String,
    pub prompt: String,
    pub schedule_kind: String,
    pub schedule_value: String,
    pub timezone: String,
    pub expires_at: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotInput {
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub persona: String,
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub abilities: BotAbilities,
    #[serde(default)]
    pub models: Vec<ModelRef>,
    #[serde(default)]
    pub default_model: Option<ModelRef>,
    #[serde(default)]
    pub image_model: Option<ModelRef>,
    #[serde(default)]
    pub video_model: Option<ModelRef>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub routines: Vec<BotRoutineInput>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotView {
    pub bot: Bot,
    pub routines: Vec<BotRoutine>,
    pub running: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRun {
    pub session_id: String,
    pub routine_id: Option<String>,
    pub title: String,
    /// `routine` or `chat`
    pub kind: String,
    pub status: String,
    pub error: Option<String>,
    pub summary: String,
    pub created_at: String,
    pub duration_ms: Option<i64>,
    pub artifacts: Vec<Artifact>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotDetail {
    pub bot: Bot,
    pub routines: Vec<BotRoutine>,
    pub running: bool,
    pub runs: Vec<BotRun>,
    pub memory: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkspaceInput {
    pub name: String,
    pub folders: Vec<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub rule_providers: Option<Vec<String>>,
    #[serde(default)]
    pub include_agents: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateWorkspaceInput {
    pub id: String,
    pub name: String,
    pub folders: Vec<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub rule_providers: Option<Vec<String>>,
    #[serde(default)]
    pub include_agents: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct WorkspaceRoot {
    pub label: String,
    pub path: PathBuf,
}

pub fn build_workspace_roots(folders: &[String]) -> Vec<WorkspaceRoot> {
    let mut roots: Vec<WorkspaceRoot> = Vec::new();
    for folder in folders {
        let Ok(canonical) = PathBuf::from(folder).canonicalize() else {
            continue;
        };
        if !canonical.is_dir() {
            continue;
        }
        let base = canonical
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "workspace".to_string());
        let mut label = base.clone();
        let mut suffix = 2;
        while roots.iter().any(|root| root.label == label) {
            label = format!("{base}-{suffix}");
            suffix += 1;
        }
        roots.push(WorkspaceRoot {
            label,
            path: canonical,
        });
    }
    roots
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MessageAttachment {
    pub mime: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub seq: i64,
    pub id: String,
    pub session_id: String,
    pub task_id: Option<String>,
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<MessageAttachment>>,
    pub created_at: String,
}

pub struct NewMessage<'a> {
    pub session_id: &'a str,
    pub task_id: Option<&'a str>,
    pub role: &'a str,
    pub content: &'a str,
    pub reasoning: Option<&'a str>,
    pub tool_calls: Option<&'a Value>,
    pub tool_call_id: Option<&'a str>,
    pub name: Option<&'a str>,
    pub attachments: Option<&'a [MessageAttachment]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStep {
    pub seq: i64,
    pub id: String,
    pub task_id: String,
    pub session_id: String,
    pub kind: String,
    pub name: String,
    pub status: String,
    pub detail: Option<Value>,
    pub output: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub session_id: String,
    pub title: String,
    pub status: String,
    pub error: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub input_tokens: i64,
    #[serde(default)]
    pub output_tokens: i64,
    #[serde(default)]
    pub cached_tokens: i64,
    #[serde(default)]
    pub reasoning_tokens: i64,
    #[serde(default)]
    pub generation_ms: i64,
    #[serde(default)]
    pub first_token_ms: i64,
    pub created_at: String,
    pub finished_at: Option<String>,
    #[serde(default)]
    pub steps: Vec<TaskStep>,
    #[serde(default)]
    pub file_changes: Vec<FileChange>,
    #[serde(default)]
    pub todos: Vec<Todo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Todo {
    pub id: String,
    pub content: String,
    pub status: String,
}

pub struct NewStep<'a> {
    pub task_id: &'a str,
    pub session_id: &'a str,
    pub kind: &'a str,
    pub name: &'a str,
    pub status: &'a str,
    pub detail: Option<&'a Value>,
    pub output: Option<&'a str>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub id: String,
    pub session_id: String,
    pub task_id: Option<String>,
    pub name: String,
    pub path: String,
    pub relative_path: String,
    pub size: i64,
    pub mime: String,
    pub created_at: String,
}

pub struct NewArtifact<'a> {
    pub session_id: &'a str,
    pub task_id: Option<&'a str>,
    pub name: &'a str,
    pub path: &'a str,
    pub relative_path: &'a str,
    pub size: i64,
    pub mime: &'a str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
    pub total_cols: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactPreview {
    pub artifact: Artifact,
    pub exists: bool,
    pub kind: String,
    pub text: Option<String>,
    pub data_url: Option<String>,
    pub sheets: Option<Vec<PreviewSheet>>,
    pub truncated: bool,
    pub size: i64,
    pub modified_at: Option<String>,
    pub can_revert: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub seq: i64,
    pub id: String,
    pub session_id: String,
    pub task_id: Option<String>,
    pub tool: String,
    pub command: String,
    pub cwd: String,
    pub decision: String,
    #[serde(default)]
    pub rule_source: Option<String>,
    pub exit_code: Option<i64>,
    pub duration_ms: Option<i64>,
    pub output_preview: Option<String>,
    pub created_at: String,
}

pub struct NewAudit<'a> {
    pub session_id: &'a str,
    pub task_id: Option<&'a str>,
    pub tool: &'a str,
    pub command: &'a str,
    pub cwd: &'a str,
    pub decision: &'a str,
    pub rule_source: Option<&'a str>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub session_id: String,
    pub session_title: String,
    pub message_id: String,
    pub snippet: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct SessionSearchHit {
    pub session_id: String,
    pub session_title: String,
    pub message_id: String,
    pub role: String,
    pub snippet: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryStats {
    pub count: i64,
    pub bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub name: String,
    pub description: String,
}

pub const MCP_TRANSPORT_STDIO: &str = "stdio";
pub const MCP_TRANSPORT_HTTP: &str = "http";
pub const MCP_APPROVAL_ASK: &str = "ask";
pub const MCP_APPROVAL_AUTO: &str = "auto";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServer {
    pub id: String,
    pub name: String,
    pub transport: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_mcp_approval")]
    pub approval_policy: String,
    #[serde(default)]
    pub disabled_tools: Vec<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

fn default_mcp_approval() -> String {
    MCP_APPROVAL_ASK.to_string()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub transport: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default = "default_mcp_approval")]
    pub approval_policy: String,
    #[serde(default)]
    pub disabled_tools: Vec<String>,
}

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolView {
    pub name: String,
    pub description: String,
    pub disabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerView {
    #[serde(flatten)]
    pub server: McpServer,
    pub status: String,
    pub last_error: Option<String>,
    pub tools: Vec<McpToolView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillImportResult {
    #[serde(default)]
    pub imported: Vec<String>,
    #[serde(default)]
    pub skipped: Vec<String>,
    #[serde(default)]
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// `global` | `workspace` | `mcp`
    pub source: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncConfig {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub sync_key: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub auto_sync: bool,
    #[serde(default)]
    pub last_sync_commit: String,
    #[serde(default)]
    pub last_sync_digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncConfigView {
    pub username: String,
    pub email: String,
    pub repo: String,
    pub branch: String,
    pub has_password: bool,
    pub password_hint: Option<String>,
    pub has_sync_key: bool,
    pub sync_key_hint: Option<String>,
    pub auto_sync: bool,
}

impl GitSyncConfig {
    pub fn view(&self) -> GitSyncConfigView {
        let has_password = !self.password.trim().is_empty();
        let has_sync_key = !self.sync_key.trim().is_empty();
        GitSyncConfigView {
            username: self.username.clone(),
            email: self.email.clone(),
            repo: self.repo.clone(),
            branch: if self.branch.trim().is_empty() {
                "main".to_string()
            } else {
                self.branch.clone()
            },
            has_password,
            password_hint: api_key_hint(&self.password),
            has_sync_key,
            sync_key_hint: api_key_hint(&self.sync_key),
            auto_sync: self.auto_sync,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncInput {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub sync_key: Option<String>,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub auto_sync: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncTestResult {
    pub config: GitSyncConfigView,
    pub full_name: String,
    pub branch: String,
    pub default_branch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncResult {
    pub full_name: String,
    pub branch: String,
    pub files: usize,
    pub commit: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitAutoSyncEvent {
    pub ok: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFilesView {
    pub models: String,
    pub mcp: String,
    pub skills: String,
}

pub fn api_key_hint(api_key: &str) -> Option<String> {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let chars: Vec<char> = trimmed.chars().collect();
    let start = chars.len().saturating_sub(4);
    let tail: String = chars[start..].iter().collect();
    Some(format!("••••{tail}"))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ModelConfig {
    #[serde(default, alias = "windows")]
    pub context_windows: Vec<String>,
    #[serde(default, alias = "default")]
    pub default_context_window: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub thinking_efforts: Vec<String>,
    #[serde(default)]
    pub thinking_effort: String,
    /// `chat`（默认）| `image` | `video`
    #[serde(default)]
    pub kind: String,
    /// 媒体模型的接口协议，见 PROTOCOL_* 常量
    #[serde(default)]
    pub protocol: String,
}

impl ModelConfig {
    pub fn kind_or_chat(&self) -> &str {
        match self.kind.trim() {
            MODEL_KIND_IMAGE => MODEL_KIND_IMAGE,
            MODEL_KIND_VIDEO => MODEL_KIND_VIDEO,
            _ => MODEL_KIND_CHAT,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProvider {
    pub id: String,
    pub name: String,
    pub api_type: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    pub model_ids: Vec<String>,
    #[serde(default)]
    pub model_names: BTreeMap<String, String>,
    #[serde(default)]
    pub model_configs: BTreeMap<String, ModelConfig>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicModelProvider {
    pub id: String,
    pub name: String,
    pub api_type: String,
    pub base_url: String,
    pub has_api_key: bool,
    pub api_key_hint: Option<String>,
    pub model_ids: Vec<String>,
    pub model_names: BTreeMap<String, String>,
    pub model_configs: BTreeMap<String, ModelConfig>,
    pub created_at: String,
    pub updated_at: String,
}

impl ModelProvider {
    pub fn display_name_for(&self, model_id: &str) -> String {
        if let Some(name) = self.model_names.get(model_id) {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        let provider_name = self.name.trim();
        if self.model_ids.len() == 1
            && !provider_name.is_empty()
            && provider_name != "自定义模型"
        {
            return provider_name.to_string();
        }
        model_id.to_string()
    }

    pub fn into_public(self) -> PublicModelProvider {
        let has_api_key = !self.api_key.trim().is_empty();
        let api_key_hint = api_key_hint(&self.api_key);
        PublicModelProvider {
            id: self.id,
            name: self.name,
            api_type: self.api_type,
            base_url: self.base_url,
            has_api_key,
            api_key_hint,
            model_ids: self.model_ids,
            model_names: self.model_names,
            model_configs: self.model_configs,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProviderInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    pub api_type: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_api_key: bool,
    pub model_ids: Vec<String>,
    #[serde(default)]
    pub model_names: BTreeMap<String, String>,
    #[serde(default)]
    pub model_configs: BTreeMap<String, ModelConfig>,
}

/// 生成模型服务（生图 / 生视频），与对话模型服务分开配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaProvider {
    pub id: String,
    pub name: String,
    /// `image` | `video`
    pub kind: String,
    /// 接口协议，见 PROTOCOL_* 常量
    #[serde(default)]
    pub protocol: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    pub model_ids: Vec<String>,
    #[serde(default)]
    pub model_names: BTreeMap<String, String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicMediaProvider {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub protocol: String,
    pub base_url: String,
    pub has_api_key: bool,
    pub api_key_hint: Option<String>,
    pub model_ids: Vec<String>,
    pub model_names: BTreeMap<String, String>,
    pub created_at: String,
    pub updated_at: String,
}

impl MediaProvider {
    pub fn display_name_for(&self, model_id: &str) -> String {
        if let Some(name) = self.model_names.get(model_id) {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        let provider_name = self.name.trim();
        if self.model_ids.len() == 1
            && !provider_name.is_empty()
            && provider_name != "自定义模型"
        {
            return provider_name.to_string();
        }
        model_id.to_string()
    }

    pub fn into_public(self) -> PublicMediaProvider {
        let has_api_key = !self.api_key.trim().is_empty();
        let api_key_hint = api_key_hint(&self.api_key);
        PublicMediaProvider {
            id: self.id,
            name: self.name,
            kind: self.kind,
            protocol: self.protocol,
            base_url: self.base_url,
            has_api_key,
            api_key_hint,
            model_ids: self.model_ids,
            model_names: self.model_names,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaProviderInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub protocol: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_api_key: bool,
    pub model_ids: Vec<String>,
    #[serde(default)]
    pub model_names: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyMediaProviderInput {
    pub kind: String,
    #[serde(default)]
    pub protocol: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchModelsInput {
    pub api_type: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyModelProviderInput {
    pub api_type: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub model_ids: Vec<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model_configs: BTreeMap<String, ModelConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSettings {
    pub base_url: String,
    pub model: String,
    pub model_display_name: String,
    pub active_provider_id: Option<String>,
    pub has_api_key: bool,
    pub api_key_hint: Option<String>,
    pub approval_mode: String,
    pub theme: String,
    pub web_search_enabled: bool,
    pub web_search_provider: String,
    pub web_search_api_key_hints: BTreeMap<String, String>,
    pub computer_control_enabled: bool,
    pub workspace_session_limit: u32,
    pub configured: bool,
    #[serde(default)]
    pub active_image_provider_id: Option<String>,
    #[serde(default)]
    pub active_image_model_id: Option<String>,
    #[serde(default)]
    pub active_video_provider_id: Option<String>,
    #[serde(default)]
    pub active_video_model_id: Option<String>,
    #[serde(default)]
    pub title_provider_id: Option<String>,
    #[serde(default)]
    pub title_model_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub app_version: String,
    pub workspaces: Vec<Workspace>,
    pub active_workspace_id: Option<String>,
    pub db_path: String,
    pub settings: PublicSettings,
    pub tools: Vec<ToolInfo>,
    #[serde(default)]
    pub skills: Vec<SkillInfo>,
    #[serde(default)]
    pub manual_rules: Vec<RuleBrief>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleBrief {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SettingsInput {
    #[serde(default)]
    pub approval_mode: Option<String>,
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub web_search_enabled: Option<bool>,
    #[serde(default)]
    pub computer_control_enabled: Option<bool>,
    #[serde(default)]
    pub workspace_session_limit: Option<u32>,
    #[serde(default)]
    pub web_search_provider: Option<String>,
    #[serde(default)]
    pub web_search_api_key: Option<String>,
    #[serde(default)]
    pub clear_web_search_api_key: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDetail {
    pub session: Session,
    pub messages: Vec<Message>,
    pub tasks: Vec<Task>,
    pub artifacts: Vec<Artifact>,
    pub audit: Vec<AuditEntry>,
    pub file_changes: Vec<FileChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub reversible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: String,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub id: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChangeDiff {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub deleted: bool,
    pub reversible: bool,
    pub hunks: Vec<DiffHunk>,
}

#[derive(Debug, Clone)]
pub struct FileChangeRecord {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub deleted: bool,
    pub baseline_exists: bool,
    pub snapshot_path: Option<String>,
}

impl FileChangeRecord {
    pub fn reversible(&self) -> bool {
        self.snapshot_path.as_deref() != Some(crate::snapshots::SKIPPED_SNAPSHOT)
    }

    pub fn to_change(&self) -> FileChange {
        FileChange {
            path: self.path.clone(),
            added: self.added,
            removed: self.removed,
            deleted: self.deleted,
            reversible: self.reversible(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessSnapshot {
    pub id: String,
    pub task_id: String,
    pub session_id: String,
    pub label: String,
    pub command: String,
    pub cwd: String,
    pub status: String,
    pub exit_code: Option<i64>,
    pub started_at: String,
    pub keep_alive: bool,
}

impl ProcessSnapshot {
    pub fn from_info(info: &crate::process::ProcessInfo) -> Self {
        Self {
            id: info.id.clone(),
            task_id: info.task_id.clone(),
            session_id: info.session_id.clone(),
            label: info.label.clone(),
            command: info.command.clone(),
            cwd: info.cwd.clone(),
            status: info.status.clone(),
            exit_code: info.exit_code,
            started_at: info.started_at.clone(),
            keep_alive: info.keep_alive,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageResult {
    pub session: Session,
    pub message: Message,
    pub task: Task,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEntry {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceListing {
    pub path: String,
    pub entries: Vec<WorkspaceEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFile {
    pub path: String,
    pub content: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceWriteResult {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AgentEvent {
    #[serde(rename_all = "camelCase")]
    SessionUpdated { session: Session },
    #[serde(rename_all = "camelCase")]
    MessageCreated { message: Message },
    #[serde(rename_all = "camelCase")]
    AssistantDelta {
        session_id: String,
        task_id: String,
        message_id: String,
        delta: String,
    },
    #[serde(rename_all = "camelCase")]
    AssistantReasoningDelta {
        session_id: String,
        task_id: String,
        message_id: String,
        delta: String,
    },
    #[serde(rename_all = "camelCase")]
    TaskUpdated { task: Task },
    #[serde(rename_all = "camelCase")]
    ApprovalRequested {
        approval_id: String,
        session_id: String,
        task_id: String,
        step_id: String,
        /// `terminal` | `mcp`
        #[serde(default = "default_approval_kind")]
        kind: String,
        command: String,
        cwd: String,
        reason: Option<String>,
        #[serde(default)]
        mcp_server: Option<String>,
        #[serde(default)]
        mcp_tool: Option<String>,
        #[serde(default)]
        mcp_arguments: Option<String>,
        #[serde(default)]
        tool_name: Option<String>,
        #[serde(default)]
        rule_source: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ApprovalResolved {
        approval_id: String,
        session_id: String,
        task_id: String,
        approved: bool,
    },
    #[serde(rename_all = "camelCase")]
    ArtifactCreated { artifact: Artifact },
    #[serde(rename_all = "camelCase")]
    FileChangesUpdated {
        session_id: String,
        task_id: String,
        files: Vec<FileChange>,
    },
    #[serde(rename_all = "camelCase")]
    ProcessUpdated {
        session_id: String,
        task_id: String,
        process: ProcessSnapshot,
        delta: Option<String>,
        cursor: u64,
    },
    #[serde(rename_all = "camelCase")]
    TodoUpdated {
        session_id: String,
        task_id: String,
        todos: Vec<Todo>,
    },
    #[serde(rename_all = "camelCase")]
    RunFinished {
        session_id: String,
        task_id: String,
        status: String,
        error: Option<String>,
    },
}

#[allow(dead_code)]
fn default_approval_kind() -> String {
    "terminal".to_string()
}

impl AgentEvent {
    pub fn name(&self) -> &'static str {
        "agent-event"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemoItem {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub done: bool,
}
