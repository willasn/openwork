use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
pub const DEFAULT_MAX_ITERATIONS: u32 = 12;
pub const API_TYPE_CHAT: &str = "chat_completions";
pub const API_TYPE_RESPONSES: &str = "responses";
pub const API_TYPE_ANTHROPIC: &str = "anthropic_messages";
pub const KEY_ACTIVE_MODEL_PROVIDER: &str = "active_model_provider_id";
pub const KEY_ACTIVE_MODEL_ID: &str = "active_model_id";
pub const KEY_WEB_SEARCH_ENABLED: &str = "web_search_enabled";
pub const KEY_WEB_SEARCH_PROVIDER: &str = "web_search_provider";
pub const KEY_WEB_SEARCH_API_KEY: &str = "web_search_api_key";
pub const APPROVAL_MODE_ASK: &str = "ask";
pub const APPROVAL_MODE_AUTO: &str = "auto";
pub const APPROVAL_MODE_FULL: &str = "full";
pub const TASK_RUNNING: &str = "running";
pub const TASK_WAITING_APPROVAL: &str = "waiting_approval";
pub const TASK_COMPLETED: &str = "completed";
pub const TASK_FAILED: &str = "failed";
pub const TASK_CANCELLED: &str = "cancelled";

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
    pub created_at: String,
    pub updated_at: String,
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
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchInfo {
    pub is_repo: bool,
    pub current: Option<String>,
    pub branches: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Automation {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub workspace_id: Option<String>,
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
pub struct AutomationInput {
    pub id: Option<String>,
    pub name: String,
    pub prompt: String,
    pub workspace_id: Option<String>,
    pub schedule_kind: String,
    pub schedule_value: String,
    pub timezone: String,
    pub expires_at: Option<String>,
    pub enabled: bool,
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
    pub tool_calls: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub created_at: String,
}

pub struct NewMessage<'a> {
    pub session_id: &'a str,
    pub task_id: Option<&'a str>,
    pub role: &'a str,
    pub content: &'a str,
    pub tool_calls: Option<&'a Value>,
    pub tool_call_id: Option<&'a str>,
    pub name: Option<&'a str>,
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
    pub created_at: String,
    pub finished_at: Option<String>,
    #[serde(default)]
    pub steps: Vec<TaskStep>,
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
pub struct AuditEntry {
    pub seq: i64,
    pub id: String,
    pub session_id: String,
    pub task_id: Option<String>,
    pub tool: String,
    pub command: String,
    pub cwd: String,
    pub decision: String,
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
    pub created_at: String,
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
    pub created_at: String,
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
    pub max_iterations: u32,
    pub approval_mode: String,
    pub web_search_enabled: bool,
    pub web_search_provider: String,
    pub web_search_api_key_hints: BTreeMap<String, String>,
    pub configured: bool,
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
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SettingsInput {
    #[serde(default)]
    pub max_iterations: Option<u32>,
    #[serde(default)]
    pub approval_mode: Option<String>,
    #[serde(default)]
    pub web_search_enabled: Option<bool>,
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
