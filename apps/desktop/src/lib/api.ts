import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentEvent,
  Automation,
  AutomationInput,
  ApprovalMode,
  Artifact,
  AuditEntry,
  Bootstrap,
  BrowserBounds,
  CreateWorkspaceInput,
  FetchModelsInput,
  GitBranchInfo,
  McpServerInput,
  McpServerView,
  ModelProvider,
  ModelProviderInput,
  PublicSettings,
  SearchHit,
  SendMessageResult,
  SkillImportResult,
  SkillInfo,
  Session,
  SessionDetail,
  SettingsInput,
  Task,
  TerminalExitEvent,
  TerminalInfo,
  TerminalOutputEvent,
  ToolInfo,
  UpdateWorkspaceInput,
  VerifyModelProviderInput,
  Workspace,
  WorkspaceEntry,
  WorkspaceFile,
  WorkspaceListing,
  WorkspaceWriteResult,
} from "./types";

export const api = {
  listAutomations: () => invoke<Automation[]>("list_automations"),
  saveAutomation: (input: AutomationInput) => invoke<Automation>("save_automation", { input }),
  deleteAutomation: (id: string) => invoke<void>("delete_automation", { id }),
  getBootstrap: () => invoke<Bootstrap>("get_bootstrap"),
  listSessions: () => invoke<Session[]>("list_sessions"),
  createSession: (title?: string, workspaceId?: string | null) =>
    invoke<Session>("create_session", {
      title: title ?? null,
      workspaceId: workspaceId ?? null,
    }),
  openSession: (sessionId: string) =>
    invoke<SessionDetail>("open_session", { sessionId }),
  renameSession: (sessionId: string, title: string) =>
    invoke<Session>("rename_session", { sessionId, title }),
  setSessionPinned: (sessionId: string, pinned: boolean) =>
    invoke<Session>("set_session_pinned", { sessionId, pinned }),
  deleteSession: (sessionId: string) =>
    invoke<void>("delete_session", { sessionId }),
  compressSession: (sessionId: string) =>
    invoke<Session>("compress_session", { sessionId }),
  sendMessage: (sessionId: string, content: string) =>
    invoke<SendMessageResult>("send_message", { sessionId, content }),
  cancelTask: (taskId: string) => invoke<boolean>("cancel_task", { taskId }),
  respondApproval: (approvalId: string, allow: boolean) =>
    invoke<void>("respond_approval", { approvalId, allow }),
  saveSettings: (input: SettingsInput) =>
    invoke<PublicSettings>("save_settings", { input }),
  listMcpServers: () => invoke<McpServerView[]>("list_mcp_servers"),
  saveMcpServer: (input: McpServerInput) =>
    invoke<McpServerView>("save_mcp_server", { input }),
  deleteMcpServer: (id: string) => invoke<void>("delete_mcp_server", { id }),
  reconnectMcpServer: (id: string) =>
    invoke<McpServerView>("reconnect_mcp_server", { id }),
  testMcpServer: (input: McpServerInput) =>
    invoke<ToolInfo[]>("test_mcp_server", { input }),
  listSkills: () => invoke<SkillInfo[]>("list_skills"),
  setSkillEnabled: (id: string, enabled: boolean) =>
    invoke<SkillInfo[]>("set_skill_enabled", { id, enabled }),
  openSkillsDir: () => invoke<void>("open_skills_dir"),
  importSkills: (paths: string[]) =>
    invoke<SkillImportResult>("import_skills", { paths }),
  listModelProviders: () => invoke<ModelProvider[]>("list_model_providers"),
  saveModelProvider: (input: ModelProviderInput) =>
    invoke<PublicSettings>("save_model_provider", { input }),
  deleteModelProvider: (providerId: string) =>
    invoke<PublicSettings>("delete_model_provider", { providerId }),
  setActiveModel: (providerId: string, modelId: string) =>
    invoke<PublicSettings>("set_active_model", { providerId, modelId }),
  fetchProviderModels: (input: FetchModelsInput) =>
    invoke<string[]>("fetch_provider_models", { input }),
  verifyModelProvider: (input: VerifyModelProviderInput) =>
    invoke<void>("verify_model_provider", { input }),
  setApprovalMode: (mode: ApprovalMode) =>
    invoke<ApprovalMode>("set_approval_mode", { mode }),
  createWorkspace: (input: CreateWorkspaceInput) =>
    invoke<Workspace>("create_workspace", { input }),
  updateWorkspace: (input: UpdateWorkspaceInput) =>
    invoke<Workspace>("update_workspace", { input }),
  setWorkspacePinned: (workspaceId: string, pinned: boolean) =>
    invoke<Workspace>("set_workspace_pinned", { workspaceId, pinned }),
  deleteWorkspace: (workspaceId: string) =>
    invoke<void>("delete_workspace", { workspaceId }),
  setActiveWorkspace: (workspaceId: string) =>
    invoke<Workspace>("set_active_workspace", { workspaceId }),
  gitRepoInfo: (workspaceId: string) =>
    invoke<GitBranchInfo>("git_repo_info", { workspaceId }),
  gitCheckoutBranch: (workspaceId: string, branch: string) =>
    invoke<GitBranchInfo>("git_checkout_branch", { workspaceId, branch }),
  searchMessages: (query: string, limit?: number) =>
    invoke<SearchHit[]>("search_messages", { query, limit: limit ?? 20 }),
  openArtifact: (artifactId: string) =>
    invoke<void>("open_artifact", { artifactId }),
  revealArtifact: (artifactId: string) =>
    invoke<void>("reveal_artifact", { artifactId }),
  openExternal: (url: string) => invoke<void>("open_external", { url }),
  listArtifacts: (sessionId: string) =>
    invoke<Artifact[]>("list_artifacts", { sessionId }),
  listTasks: (sessionId: string) => invoke<Task[]>("list_tasks", { sessionId }),
  listAudit: (sessionId: string) =>
    invoke<AuditEntry[]>("list_audit", { sessionId }),
  listWorkspaceDir: (path?: string) =>
    invoke<WorkspaceListing>("list_workspace_dir", { path: path ?? null }),
  readWorkspaceFile: (path: string) =>
    invoke<WorkspaceFile>("read_workspace_file", { path }),
  writeWorkspaceFile: (path: string, content: string) =>
    invoke<WorkspaceWriteResult>("write_workspace_file", { path, content }),
  createWorkspaceFile: (path: string) =>
    invoke<WorkspaceWriteResult>("create_workspace_file", { path }),
  createWorkspaceDir: (path: string) =>
    invoke<WorkspaceWriteResult>("create_workspace_dir", { path }),
  renameWorkspaceFile: (path: string, newName: string) =>
    invoke<WorkspaceWriteResult>("rename_workspace_file", { path, newName }),
  deleteWorkspaceFile: (path: string) =>
    invoke<void>("delete_workspace_file", { path }),
  workspaceFileAbsPath: (path: string) =>
    invoke<string>("workspace_file_abs_path", { path }),
  searchWorkspaceFiles: (query: string) =>
    invoke<WorkspaceEntry[]>("search_workspace_files", { query }),
  openWorkspaceFile: (path: string, reveal = false) =>
    invoke<void>("open_workspace_file", { path, reveal }),
  openWorkspaceIn: (workspaceId: string, target: "finder" | "terminal") =>
    invoke<void>("open_workspace_in", { workspaceId, target }),
  listenAgentEvents: (handler: (event: AgentEvent) => void): Promise<UnlistenFn> =>
    listen<AgentEvent>("agent-event", (event) => handler(event.payload)),
  createTerminal: (workspaceId: string | null, cols: number, rows: number) =>
    invoke<TerminalInfo>("terminal_create", { workspaceId, cols, rows }),
  writeTerminal: (id: string, data: string) =>
    invoke<void>("terminal_write", { id, data }),
  resizeTerminal: (id: string, cols: number, rows: number) =>
    invoke<void>("terminal_resize", { id, cols, rows }),
  killTerminal: (id: string) => invoke<void>("terminal_kill", { id }),
  listenTerminalOutput: (handler: (event: TerminalOutputEvent) => void): Promise<UnlistenFn> =>
    listen<TerminalOutputEvent>("terminal-output", (event) => handler(event.payload)),
  listenTerminalExit: (handler: (event: TerminalExitEvent) => void): Promise<UnlistenFn> =>
    listen<TerminalExitEvent>("terminal-exit", (event) => handler(event.payload)),
  browserOpen: (url: string, bounds: BrowserBounds) =>
    invoke<void>("browser_open", { url, bounds }),
  browserSetBounds: (bounds: BrowserBounds, visible: boolean) =>
    invoke<void>("browser_set_bounds", { bounds, visible }),
  browserHistory: (action: "back" | "forward" | "reload") =>
    invoke<void>("browser_history", { action }),
  browserClose: () => invoke<void>("browser_close"),
  listenBrowserNavigated: (handler: (url: string) => void): Promise<UnlistenFn> =>
    listen<string>("browser-navigated", (event) => handler(event.payload)),
  listenBrowserNewWindow: (handler: (url: string) => void): Promise<UnlistenFn> =>
    listen<string>("browser-new-window", (event) => handler(event.payload)),
};
