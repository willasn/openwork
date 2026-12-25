export type MessageRole = "user" | "assistant" | "tool" | string;

export interface Session {
  id: string;
  title: string;
  workspaceId?: string | null;
  pinned?: boolean;
  contextSummary?: string | null;
  contextCutoffSeq?: number;
  worktreePath?: string | null;
  worktreeBranch?: string | null;
  worktreeBase?: string | null;
  worktreeSource?: string | null;
  botId?: string | null;
  routineId?: string | null;
  modelProviderId?: string | null;
  modelId?: string | null;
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
  ruleProviders?: string[];
  includeAgents?: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface RuleProviderInfo {
  id: string;
  label: string;
  directory: string;
  custom?: boolean;
}

export interface SaveRuleProviderInput {
  id?: string | null;
  name: string;
  path: string;
}

export interface RuleBrief {
  id: string;
  name: string;
  description: string;
}

export interface RuleView {
  id: string;
  name: string;
  fileName: string;
  source: string;
  label: string;
  scope: "global" | "workspace" | string;
  rootLabel?: string | null;
  relPath: string;
  trigger: "always" | "glob" | "model_decision" | "manual" | string;
  globs: string[];
  description: string;
  enabled: boolean;
  raw: string;
  truncated: boolean;
  path: string;
}

export interface MemoryView {
  scope: "user" | "project" | string;
  rootLabel?: string | null;
  path: string;
  content: string;
  enabled: boolean;
}

export interface RulesState {
  provider: string;
  providers: RuleProviderInfo[];
  detected: string[];
  rules: RuleView[];
  memory: MemoryView[];
  manualRules: RuleBrief[];
}

export interface SaveRuleInput {
  id?: string | null;
  name?: string | null;
  content: string;
}

export interface SaveMemoryInput {
  scope: "user" | "project";
  rootLabel?: string | null;
  content?: string | null;
  enabled?: boolean | null;
}

export interface GitBranchInfo {
  isRepo: boolean;
  current: string | null;
  branches: string[];
  worktreeSupported: boolean;
}

export interface WorktreeRemoval {
  session: Session;
  keptBranch: string | null;
}

export interface BotAbilities {
  image: boolean;
  video: boolean;
  web: boolean;
  browser: boolean;
  computer: boolean;
  skills: string[];
  connectors: string[];
}

export const EMPTY_BOT_ABILITIES: BotAbilities = {
  image: false,
  video: false,
  web: false,
  browser: false,
  computer: false,
  skills: [],
  connectors: [],
};

export type ScheduleKind = "once" | "daily" | "weekly" | "interval";

export interface ModelRef {
  providerId: string;
  modelId: string;
}

export interface Bot {
  id: string;
  name: string;
  title: string;
  icon: string;
  color: string;
  persona: string;
  workspaceId: string | null;
  abilities: BotAbilities;
  models: ModelRef[];
  defaultModel: ModelRef | null;
  imageModel: ModelRef | null;
  videoModel: ModelRef | null;
  enabled: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface BotRoutine {
  id: string;
  botId: string;
  name: string;
  prompt: string;
  scheduleKind: ScheduleKind;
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

export interface BotRoutineInput {
  id?: string;
  name: string;
  prompt: string;
  scheduleKind: ScheduleKind;
  scheduleValue: string;
  timezone: string;
  expiresAt: string | null;
  enabled: boolean;
}

export interface BotInput {
  id?: string;
  name: string;
  title: string;
  icon?: string;
  color?: string;
  persona: string;
  workspaceId: string | null;
  abilities: BotAbilities;
  models: ModelRef[];
  defaultModel: ModelRef | null;
  imageModel: ModelRef | null;
  videoModel: ModelRef | null;
  enabled: boolean;
  routines: BotRoutineInput[];
}

export interface BotView {
  bot: Bot;
  routines: BotRoutine[];
  running: boolean;
}

export interface BotRun {
  sessionId: string;
  routineId: string | null;
  title: string;
  kind: "routine" | "chat" | string;
  status: "running" | "completed" | "failed" | "cancelled" | "interrupted" | "pending" | string;
  error?: string | null;
  summary: string;
  createdAt: string;
  durationMs?: number | null;
  artifacts: Artifact[];
}

export interface BotDetail extends BotView {
  runs: BotRun[];
  memory: string;
}

export interface CreateWorkspaceInput {
  name: string;
  folders: string[];
  icon?: string;
  color?: string;
  ruleProviders?: string[];
  includeAgents?: boolean;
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

export interface MessageAttachment {
  mime: string;
  path: string;
}

export interface PendingAttachment extends MessageAttachment {
  previewUrl?: string | null;
}

export interface Message {
  seq: number;
  id: string;
  sessionId: string;
  taskId?: string | null;
  role: MessageRole;
  content: string;
  reasoning?: string | null;
  toolCalls?: OpenAiToolCall[] | null;
  toolCallId?: string | null;
  name?: string | null;
  attachments?: MessageAttachment[] | null;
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
  firstTokenMs?: number;
  createdAt: string;
  finishedAt?: string | null;
  steps: TaskStep[];
  fileChanges?: FileChange[];
  todos?: Todo[];
}

export interface RunningTaskInfo {
  id: string;
  status: string;
  startedAt: number;
}

export interface Todo {
  id: string;
  content: string;
  status: "pending" | "in_progress" | "completed" | string;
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

export interface PreviewSheet {
  name: string;
  rows: string[][];
  totalRows: number;
  totalCols: number;
}

export interface ArtifactPreview {
  artifact: Artifact;
  exists: boolean;
  kind: string;
  text: string | null;
  dataUrl: string | null;
  sheets: PreviewSheet[] | null;
  truncated: boolean;
  size: number;
  modifiedAt: string | null;
  canRevert: boolean;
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
  ruleSource?: string | null;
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

export interface GitSyncConfigView {
  username: string;
  email: string;
  repo: string;
  branch: string;
  hasPassword: boolean;
  passwordHint?: string | null;
  hasSyncKey: boolean;
  syncKeyHint?: string | null;
  autoSync: boolean;
}

export interface GitSyncInput {
  username: string;
  password?: string;
  syncKey?: string;
  email: string;
  repo: string;
  branch: string;
}

export interface GitSyncTestResult {
  config: GitSyncConfigView;
  fullName: string;
  branch: string;
  defaultBranch: string;
}

export interface GitSyncResult {
  fullName: string;
  branch: string;
  files: number;
  commit: string;
}

export interface GitAutoSyncEvent {
  ok: boolean;
  message: string;
  fullName?: string | null;
  branch?: string | null;
  files?: number | null;
  commit?: string | null;
}

export type ConfigFileName = "models" | "mcp" | "skills";

export interface MemoItem {
  id: string;
  text: string;
  done: boolean;
}

export interface ConfigFilesView {
  models: string;
  mcp: string;
  skills: string;
}

export type ApprovalMode = "ask" | "auto" | "full";

export type PermissionAction = "allow" | "ask" | "deny";

export interface PermissionCommandRule {
  pattern: string;
  decision: PermissionAction;
}

export interface PermissionPathRule {
  scope: string;
  decision: PermissionAction;
}

export interface PermissionConfig {
  version: number;
  mode: ApprovalMode | string;
  tools: Record<string, PermissionAction>;
  commandRules: PermissionCommandRule[];
  pathRules: PermissionPathRule[];
}

export interface PythonEnvironment {
  program: string;
  version: string;
  libraries: string[];
  missingLibraries: string[];
}

export interface RuntimeEnvironment {
  os: string;
  arch: string;
  shell: string;
  node: string | null;
  python: PythonEnvironment | null;
  git: string | null;
}

export interface ProcessInfo {
  id: string;
  taskId: string;
  sessionId: string;
  label: string;
  command: string;
  cwd: string;
  status: "running" | "exited" | string;
  exitCode?: number | null;
  startedAt: string;
  keepAlive: boolean;
}

export interface AgentProcess extends ProcessInfo {
  output: string;
}

export type ApiType = "chat_completions" | "responses" | "anthropic_messages";

export type ModelCapability = "vision" | "thinking";

export type ModelKind = "chat" | "image" | "video";

export type ImageProtocol =
  | "openai_images"
  | "google_images"
  | "ark_images"
  | "dashscope_images";

export type VideoProtocol = "ark_videos" | "dashscope_videos";

export type GenerationProtocol = ImageProtocol | VideoProtocol;

export type ThinkingEffort = "minimal" | "low" | "medium" | "high" | "xhigh" | "max";

export interface ModelConfig {
  contextWindows: string[];
  defaultContextWindow: string;
  capabilities: ModelCapability[];
  thinkingEfforts: ThinkingEffort[];
  thinkingEffort: ThinkingEffort | "";
  kind: ModelKind;
  protocol: GenerationProtocol | "";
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

export interface ProviderBalance {
  providerId: string;
  providerName: string;
  vendor: string;
  label: string;
  status: "ok" | "unsupported" | "missing_key" | "error" | string;
  currency?: string | null;
  balance?: number | null;
  unlimited?: boolean;
  detail?: string | null;
  error?: string | null;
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
  modelConfigs?: Record<string, ModelConfig>;
}

export interface MediaProvider {
  id: string;
  name: string;
  kind: "image" | "video";
  protocol: GenerationProtocol;
  baseUrl: string;
  hasApiKey: boolean;
  apiKeyHint?: string | null;
  modelIds: string[];
  modelNames: Record<string, string>;
  createdAt: string;
  updatedAt: string;
}

export interface MediaProviderInput {
  id?: string;
  name: string;
  kind: "image" | "video";
  protocol: GenerationProtocol;
  baseUrl: string;
  apiKey?: string;
  clearApiKey?: boolean;
  modelIds: string[];
  modelNames?: Record<string, string>;
}

export interface VerifyMediaProviderInput {
  kind: "image" | "video";
  protocol: GenerationProtocol;
  baseUrl: string;
  apiKey?: string;
  providerId?: string;
}

export interface CatalogModel {
  id: string;
  name: string;
  vision: boolean;
  reasoning: boolean;
  context: number;
  efforts: ThinkingEffort[];
}

export interface CatalogProvider {
  id: string;
  name: string;
  apiType: ApiType;
  baseUrl: string;
  models: CatalogModel[];
}

export type ThemeMode = "light" | "dark" | "system";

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
  approvalMode: ApprovalMode;
  theme: ThemeMode;
  webSearchEnabled: boolean;
  webSearchProvider: WebSearchProviderId;
  webSearchApiKeyHints: Partial<Record<WebSearchProviderId, string>>;
  computerControlEnabled: boolean;
  workspaceSessionLimit: number;
  configured: boolean;
  activeImageProviderId?: string | null;
  activeImageModelId?: string | null;
  activeVideoProviderId?: string | null;
  activeVideoModelId?: string | null;
  titleProviderId?: string | null;
  titleModelId?: string | null;
}

export interface Bootstrap {
  appVersion: string;
  workspaces: Workspace[];
  activeWorkspaceId: string | null;
  dbPath: string;
  settings: PublicSettings;
  tools: ToolInfo[];
  skills: SkillInfo[];
  manualRules: RuleBrief[];
}

export interface SessionDetail {
  session: Session;
  messages: Message[];
  tasks: Task[];
  artifacts: Artifact[];
  audit: AuditEntry[];
  fileChanges: FileChange[];
}

export interface HistoryStats {
  count: number;
  bytes: number;
}

export interface FileChange {
  path: string;
  added: number;
  removed: number;
  deleted?: boolean;
  reversible?: boolean;
}

export interface DiffLine {
  kind: "equal" | "insert" | "delete";
  oldLine: number | null;
  newLine: number | null;
  text: string;
}

export interface DiffHunk {
  id: string;
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  lines: DiffLine[];
}

export interface FileChangeDiff {
  path: string;
  added: number;
  removed: number;
  deleted: boolean;
  reversible: boolean;
  hunks: DiffHunk[];
}

export interface QueuedMessage {
  id: string;
  content: string;
  attachments?: MessageAttachment[];
}

export interface SendMessageResult {
  session: Session;
  message: Message;
  task: Task;
}

export interface SettingsInput {
  approvalMode?: ApprovalMode;
  theme?: ThemeMode;
  webSearchEnabled?: boolean;
  webSearchProvider?: WebSearchProviderId;
  webSearchApiKey?: string;
  clearWebSearchApiKey?: boolean;
  computerControlEnabled?: boolean;
  workspaceSessionLimit?: number;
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
  | {
      type: "assistantReasoningDelta";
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
      kind?: "terminal" | "mcp" | "file" | "computer" | string;
      command: string;
      cwd: string;
      reason?: string | null;
      mcpServer?: string | null;
      mcpTool?: string | null;
      mcpArguments?: string | null;
      toolName?: string | null;
      ruleSource?: string | null;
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
      type: "todoUpdated";
      sessionId: string;
      taskId: string;
      todos: Todo[];
    }
  | {
      type: "processUpdated";
      sessionId: string;
      taskId: string;
      process: ProcessInfo;
      delta?: string | null;
      cursor?: number;
    }
  | {
      type: "fileChangesUpdated";
      sessionId: string;
      taskId: string;
      files: FileChange[];
    }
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
  kind?: "terminal" | "mcp" | "file" | "computer" | string;
  command: string;
  cwd: string;
  reason?: string | null;
  mcpServer?: string | null;
  mcpTool?: string | null;
  mcpArguments?: string | null;
  toolName?: string | null;
  ruleSource?: string | null;
}

export interface BrowserBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface BrowserState {
  url: string;
}
