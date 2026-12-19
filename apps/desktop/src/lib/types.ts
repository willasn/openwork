export type MessageRole = "user" | "assistant" | "tool" | string;

export interface Session {
  id: string;
  title: string;
  createdAt: string;
  updatedAt: string;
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

export interface PublicSettings {
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  apiKeyHint?: string | null;
  maxIterations: number;
  configured: boolean;
}

export interface Bootstrap {
  appVersion: string;
  workspace: string;
  dbPath: string;
  settings: PublicSettings;
  tools: ToolInfo[];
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
  baseUrl: string;
  model: string;
  apiKey?: string;
  clearApiKey?: boolean;
  maxIterations?: number;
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
      command: string;
      cwd: string;
      reason?: string | null;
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

export interface ApprovalRequest {
  approvalId: string;
  sessionId: string;
  taskId: string;
  stepId: string;
  command: string;
  cwd: string;
  reason?: string | null;
}
