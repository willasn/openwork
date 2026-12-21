export type MessageRole = "user" | "assistant" | "tool" | string;

export interface Session {
  id: string;
  title: string;
  workspaceId?: string | null;
  pinned?: boolean;
  contextSummary?: string | null;
  contextCutoffSeq?: number;
  createdAt: string;
  updatedAt: string;
}

export interface Workspace {
  id: string;
  name: string;
  folders: string[];
  icon: string;
  color: string;
  pinned?: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface GitBranchInfo {
  isRepo: boolean;
  current: string | null;
  branches: string[];
}

export interface Automation {
  id: string;
  name: string;
  prompt: string;
  workspaceId: string | null;
  scheduleKind: "once" | "daily" | "weekly" | "interval";
  scheduleValue: string;
  timezone: string;
  expiresAt: string | null;
  enabled: boolean;
  nextRunAt: string;
  lastRunAt: string | null;
  lastStatus: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface AutomationInput {
  id?: string;
  name: string;
  prompt: string;
  workspaceId: string | null;
  scheduleKind: "once" | "daily" | "weekly" | "interval";
  scheduleValue: string;
  timezone: string;
  expiresAt: string | null;
  enabled: boolean;
}

export interface CreateWorkspaceInput {
  name: string;
  folders: string[];
  icon?: string;
  color?: string;
}

export interface UpdateWorkspaceInput extends CreateWorkspaceInput {
  id: string;
}

export interface OpenAiToolCall {
  id: string;
  type: "function";
  function: {
    name: string;
    arguments: string;
  };
}

export interface Message {
  seq: number;
  id: string;
  sessionId: string;
  taskId?: string | null;
  role: MessageRole;
  content: string;
  toolCalls?: OpenAiToolCall[] | null;
  toolCallId?: string | null;
  name?: string | null;
  createdAt: string;
}

export interface TaskStep {
  seq: number;
  id: string;
  taskId: string;
  sessionId: string;
  kind: "tool" | string;
  name: string;
  status: "running" | "waiting_approval" | "completed" | "failed" | "denied" | string;
  detail?: Record<string, unknown> | null;
  output?: string | null;
  createdAt: string;
}

export interface Task {
  id: string;
  sessionId: string;
  title: string;
  status: "running" | "waiting_approval" | "completed" | "failed" | "cancelled" | string;
  error?: string | null;
  model?: string | null;
  inputTokens?: number;
  outputTokens?: number;
  cachedTokens?: number;
  reasoningTokens?: number;
  generationMs?: number;
  createdAt: string;
  finishedAt?: string | null;
  steps: TaskStep[];
}

export interface Artifact {
  id: string;
  sessionId: string;
  taskId?: string | null;
  name: string;
  path: string;
  relativePath: string;
  size: number;
  mime: string;
  createdAt: string;
}

export interface AuditEntry {
  seq: number;
  id: string;
  sessionId: string;
  taskId?: string | null;
  tool: string;
  command: string;
  cwd: string;
  decision: "allowed" | "denied" | string;
  exitCode?: number | null;
  durationMs?: number | null;
  outputPreview?: string | null;
  createdAt: string;
}

export interface SearchHit {
  sessionId: string;
  sessionTitle: string;
  messageId: string;
  snippet: string;
  createdAt: string;
}

export interface ToolInfo {
  name: string;
  description: string;
}

export type McpTransport = "stdio" | "http";

export interface McpServer {
  id: string;
  name: string;
  transport: McpTransport | string;
  command: string;
  args: string[];
  env: Record<string, string>;
  url: string;
  headers: Record<string, string>;
  enabled: boolean;
  approvalPolicy: "ask" | "auto" | string;
  disabledTools: string[];
  createdAt: string;
  updatedAt: string;
}

export interface McpServerInput {
  id?: string;
  name: string;
  transport: McpTransport | string;
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  url?: string;
  headers?: Record<string, string>;
  enabled?: boolean;
  approvalPolicy?: "ask" | "auto" | string;
  disabledTools?: string[];
}

export interface McpToolView {
  name: string;
  description: string;
  disabled: boolean;
}

export interface McpServerView extends McpServer {
  status: "connected" | "connecting" | "error" | "disabled" | string;
  lastError?: string | null;
  tools: McpToolView[];
}

export interface SkillInfo {
  id: string;
  name: string;
  description: string;
  source: "global" | "workspace" | "mcp" | string;
  enabled: boolean;
}

export interface SkillImportResult {
  imported: string[];
  skipped: string[];
  errors: string[];
}

export type ApprovalMode = "ask" | "auto" | "full";

export type ApiType = "chat_completions" | "responses" | "anthropic_messages";

export type ModelCapability = "vision" | "thinking";

export type ThinkingEffort = "minimal" | "low" | "medium" | "high" | "xhigh" | "max";

export interface ModelConfig {
  contextWindows: string[];
  defaultContextWindow: string;
  capabilities: ModelCapability[];
  thinkingEfforts: ThinkingEffort[];
  thinkingEffort: ThinkingEffort | "";
}

export interface ModelProvider {
  id: string;
  name: string;
  apiType: ApiType;
  baseUrl: string;
  hasApiKey: boolean;
  apiKeyHint?: string | null;
  modelIds: string[];
  modelNames: Record<string, string>;
  modelConfigs: Record<string, ModelConfig>;
  createdAt: string;
  updatedAt: string;
}

export interface ModelProviderInput {
  id?: string;
  name: string;
  apiType: ApiType;
  baseUrl: string;
  apiKey?: string;
  clearApiKey?: boolean;
  modelIds: string[];
  modelNames?: Record<string, string>;
  modelConfigs?: Record<string, ModelConfig>;
}

export interface FetchModelsInput {
  apiType: ApiType;
  baseUrl: string;
  apiKey?: string;
  providerId?: string;
}

export interface VerifyModelProviderInput {
  apiType: ApiType;
  baseUrl: string;
  apiKey?: string;
  modelIds: string[];
  providerId?: string;
}

export type WebSearchProviderId =
  | "exa"
  | "tavily"
  | "parallel"
  | "firecrawl"
  | "perplexity"
  | "tinyfish";

export interface PublicSettings {
  baseUrl: string;
  model: string;
  modelDisplayName: string;
  activeProviderId?: string | null;
  hasApiKey: boolean;
  apiKeyHint?: string | null;
  maxIterations: number;
  approvalMode: ApprovalMode;
  webSearchEnabled: boolean;
  webSearchProvider: WebSearchProviderId;
  webSearchApiKeyHints: Partial<Record<WebSearchProviderId, string>>;
  configured: boolean;
}

export interface Bootstrap {
  appVersion: string;
  workspaces: Workspace[];
  activeWorkspaceId: string | null;
  dbPath: string;
  settings: PublicSettings;
  tools: ToolInfo[];
  skills: SkillInfo[];
}

export interface SessionDetail {
  session: Session;
  messages: Message[];
  tasks: Task[];
  artifacts: Artifact[];
  audit: AuditEntry[];
}

export interface SendMessageResult {
  session: Session;
  message: Message;
  task: Task;
}

export interface SettingsInput {
  maxIterations?: number;
  approvalMode?: ApprovalMode;
  webSearchEnabled?: boolean;
  webSearchProvider?: WebSearchProviderId;
  webSearchApiKey?: string;
  clearWebSearchApiKey?: boolean;
}

export type AgentEvent =
  | { type: "sessionUpdated"; session: Session }
  | { type: "messageCreated"; message: Message }
  | {
      type: "assistantDelta";
      sessionId: string;
      taskId: string;
      messageId: string;
      delta: string;
    }
  | { type: "taskUpdated"; task: Task }
  | {
      type: "approvalRequested";
      approvalId: string;
      sessionId: string;
      taskId: string;
      stepId: string;
      kind?: "terminal" | "mcp" | string;
      command: string;
      cwd: string;
      reason?: string | null;
      mcpServer?: string | null;
      mcpTool?: string | null;
      mcpArguments?: string | null;
    }
  | {
      type: "approvalResolved";
      approvalId: string;
      sessionId: string;
      taskId: string;
      approved: boolean;
    }
  | { type: "artifactCreated"; artifact: Artifact }
  | {
      type: "runFinished";
      sessionId: string;
      taskId: string;
      status: string;
      error?: string | null;
    };

export interface WorkspaceEntry {
  name: string;
  path: string;
  kind: "dir" | "file" | string;
  size?: number | null;
}

export interface WorkspaceListing {
  path: string;
  entries: WorkspaceEntry[];
}

export interface WorkspaceFile {
  path: string;
  content: string;
  size: number;
}

export interface WorkspaceWriteResult {
  path: string;
  size: number;
}

export interface TerminalInfo {
  id: string;
  cwd: string;
  shell: string;
}

export interface TerminalOutputEvent {
  id: string;
  data: string;
}

export interface TerminalExitEvent {
  id: string;
}

export interface ApprovalRequest {
  approvalId: string;
  sessionId: string;
  taskId: string;
  stepId: string;
  kind?: "terminal" | "mcp" | string;
  command: string;
  cwd: string;
  reason?: string | null;
  mcpServer?: string | null;
  mcpTool?: string | null;
  mcpArguments?: string | null;
}

export interface BrowserBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}
