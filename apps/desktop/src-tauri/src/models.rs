use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
pub const DEFAULT_MAX_ITERATIONS: u32 = 12;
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
    pub created_at: String,
    pub updated_at: String,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSettings {
    pub base_url: String,
    pub model: String,
    pub has_api_key: bool,
    pub api_key_hint: Option<String>,
    pub max_iterations: u32,
    pub configured: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub app_version: String,
    pub workspace: String,
    pub db_path: String,
    pub settings: PublicSettings,
    pub tools: Vec<ToolInfo>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsInput {
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_api_key: bool,
    #[serde(default)]
    pub max_iterations: Option<u32>,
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
        command: String,
        cwd: String,
        reason: Option<String>,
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

impl AgentEvent {
    pub fn name(&self) -> &'static str {
        "agent-event"
    }
}
