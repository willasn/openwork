import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentEvent,
  AgentProcess,
  ApprovalMode,
  Artifact,
  ArtifactPreview,
  AuditEntry,
  Bootstrap,
  BotDetail,
  BotInput,
  BotRoutine,
  BotView,
  BrowserBounds,
  BrowserState,
  CatalogProvider,
  ConfigFileName,
  ConfigFilesView,
  CreateWorkspaceInput,
  FetchModelsInput,
  FileChange,
  FileChangeDiff,
  GitAutoSyncEvent,
  GitBranchInfo,
  GitSyncConfigView,
  GitSyncInput,
  GitSyncResult,
  GitSyncTestResult,
  HistoryStats,
  McpServerInput,
  McpServerView,
  MediaProvider,
  MediaProviderInput,
  MemoItem,
  MessageAttachment,
  ModelProvider,
  ModelProviderInput,
  PermissionConfig,
  ProcessInfo,
  ProviderBalance,
  PublicSettings,
  RuleBrief,
  RulesState,
  RuleProviderInfo,
  RuleView,
  RuntimeEnvironment,
  SaveMemoryInput,
  SaveRuleInput,
  SaveRuleProviderInput,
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
  VerifyMediaProviderInput,
  VerifyModelProviderInput,
  Workspace,
  WorkspaceEntry,
  WorkspaceFile,
  WorkspaceListing,
  WorkspaceWriteResult,
  WorktreeRemoval,
} from "./types";

export const api = {
  mediaUrl: (artifactId: string) => {
    try {
      return convertFileSrc(artifactId, "openwork-media");
    } catch {
      return "";
    }
  },
  listBots: () => invoke<BotView[]>("list_bots"),
  getBotDetail: (botId: string) => invoke<BotDetail>("get_bot_detail", { botId }),
  saveBot: (input: BotInput) => invoke<BotView>("save_bot", { input }),
  setBotEnabled: (botId: string, enabled: boolean) =>
    invoke<BotView>("set_bot_enabled", { botId, enabled }),
  setBotRoutineEnabled: (routineId: string, enabled: boolean) =>
    invoke<BotRoutine>("set_bot_routine_enabled", { routineId, enabled }),
  runBotNow: (botId: string, routineId?: string | null) =>
    invoke<void>("run_bot_now", { botId, routineId: routineId ?? null }),
  deleteBot: (botId: string) => invoke<void>("delete_bot", { botId }),
  openBotChat: (botId: string) => invoke<Session>("open_bot_chat", { botId }),
  setSessionModel: (sessionId: string, providerId: string, modelId: string) =>
    invoke<Session>("set_session_model", { sessionId, providerId, modelId }),
  listenBotUpdated: (handler: () => void): Promise<UnlistenFn> =>
    listen("bot-updated", () => handler()),
  getBootstrap: () => invoke<Bootstrap>("get_bootstrap"),
  listSessions: () => invoke<Session[]>("list_sessions"),
  createSession: (title?: string, workspaceId?: string | null, worktree?: boolean) =>
    invoke<Session>("create_session", {
      title: title ?? null,
      workspaceId: workspaceId ?? null,
      worktree: worktree ?? null,
    }),
  openSession: (sessionId: string) =>
    invoke<SessionDetail>("open_session", { sessionId }),
  renameSession: (sessionId: string, title: string) =>
    invoke<Session>("rename_session", { sessionId, title }),
  setSessionPinned: (sessionId: string, pinned: boolean) =>
    invoke<Session>("set_session_pinned", { sessionId, pinned }),
  deleteSession: (sessionId: string) =>
    invoke<void>("delete_session", { sessionId }),
  getHistoryStats: () => invoke<HistoryStats>("get_history_stats"),
  clearHistory: () => invoke<HistoryStats>("clear_history"),
  compressSession: (sessionId: string) =>
    invoke<Session>("compress_session", { sessionId }),
  revertTaskFiles: (taskId: string, paths?: string[]) =>
    invoke<FileChange[]>("revert_task_files", { taskId, paths: paths ?? null }),
  revertFileChange: (taskId: string, path: string) =>
    invoke<FileChange[]>("revert_file_change", { taskId, path }),
  getFileChangeDiff: (taskId: string, path: string) =>
    invoke<FileChangeDiff>("get_file_change_diff", { taskId, path }),
  revertFileChangeHunk: (taskId: string, path: string, hunkId: string) =>
    invoke<FileChange[]>("revert_file_change_hunk", { taskId, path, hunkId }),
  sendMessage: (sessionId: string, content: string, attachments?: MessageAttachment[]) =>
    invoke<SendMessageResult>("send_message", {
      sessionId,
      content,
      attachments: attachments && attachments.length > 0 ? attachments : null,
    }),
  regenerateMessage: (sessionId: string) =>
    invoke<Task>("regenerate_message", { sessionId }),
  editMessage: (
    sessionId: string,
    messageId: string,
    content: string,
    attachments?: MessageAttachment[],
  ) =>
    invoke<Task>("edit_message", {
      sessionId,
      messageId,
      content,
      attachments: attachments && attachments.length > 0 ? attachments : null,
    }),
  branchSession: (sessionId: string, messageId: string) =>
    invoke<Session>("branch_session", { sessionId, messageId }),
  importChatAttachments: (
    workspaceId: string | null,
    paths: string[],
    sessionId?: string | null,
  ) =>
    invoke<MessageAttachment[]>("import_chat_attachments", {
      workspaceId,
      sessionId: sessionId ?? null,
      paths,
    }),
  saveChatAttachment: (
    workspaceId: string | null,
    filename: string,
    dataBase64: string,
    mime: string | null,
    sessionId?: string | null,
  ) =>
    invoke<MessageAttachment>("save_chat_attachment", {
      workspaceId,
      sessionId: sessionId ?? null,
      filename,
      dataBase64,
      mime,
    }),
  previewAttachment: (path: string) =>
    invoke<string | null>("preview_attachment", { path }),
  openAttachment: (path: string) => invoke<void>("open_attachment", { path }),
  steerMessage: (sessionId: string, content: string) =>
    invoke<boolean>("steer_message", { sessionId, content }),
  cancelTask: (taskId: string) => invoke<boolean>("cancel_task", { taskId }),
  resumeTask: (taskId: string) => invoke<Task>("resume_task", { taskId }),
  respondApproval: (
    approvalId: string,
    allow: boolean,
    remember?: "session" | "always" | null,
  ) => invoke<void>("respond_approval", { approvalId, allow, remember: remember ?? null }),
  listAgentProcesses: (sessionId: string) =>
    invoke<AgentProcess[]>("list_agent_processes", { sessionId }),
  stopAgentProcess: (processId: string) =>
    invoke<ProcessInfo>("stop_agent_process", { processId }),
  getPermissions: () => invoke<PermissionConfig>("get_permissions"),
  savePermissions: (config: PermissionConfig) =>
    invoke<PermissionConfig>("save_permissions", { config }),
  saveSettings: (input: SettingsInput) =>
    invoke<PublicSettings>("save_settings", { input }),
  setWindowTheme: (theme: "dark" | "light") =>
    invoke<void>("set_window_theme", { theme }),
  getRuntimeEnvironment: (refresh = false) =>
    invoke<RuntimeEnvironment>("get_runtime_environment", { refresh }),
  installOfficeLibraries: () =>
    invoke<RuntimeEnvironment>("install_office_libraries"),
  listMcpServers: () => invoke<McpServerView[]>("list_mcp_servers"),
  saveMcpServer: (input: McpServerInput) =>
    invoke<McpServerView>("save_mcp_server", { input }),
  deleteMcpServer: (id: string) => invoke<void>("delete_mcp_server", { id }),
  reconnectMcpServer: (id: string) =>
    invoke<McpServerView>("reconnect_mcp_server", { id }),
  testMcpServer: (input: McpServerInput) =>
    invoke<ToolInfo[]>("test_mcp_server", { input }),
  listSkills: (workspaceId?: string | null) =>
    invoke<SkillInfo[]>("list_skills", { workspaceId: workspaceId ?? null }),
  setSkillEnabled: (id: string, enabled: boolean) =>
    invoke<SkillInfo[]>("set_skill_enabled", { id, enabled }),
  openSkillsDir: () => invoke<void>("open_skills_dir"),
  importSkills: (paths: string[]) =>
    invoke<SkillImportResult>("import_skills", { paths }),
  listRuleProviders: () => invoke<RuleProviderInfo[]>("list_rule_providers"),
  saveRuleProvider: (input: SaveRuleProviderInput) =>
    invoke<RuleProviderInfo[]>("save_rule_provider", { input }),
  deleteRuleProvider: (id: string) =>
    invoke<RuleProviderInfo[]>("delete_rule_provider", { id }),
  getRulesState: (workspaceId?: string | null) =>
    invoke<RulesState>("get_rules_state", { workspaceId: workspaceId ?? null }),
  hasAgentsRule: (folders: string[]) => invoke<boolean>("has_agents_rule", { folders }),
  listGlobalRules: () => invoke<RuleView[]>("list_global_rules"),
  setGlobalRuleEnabled: (ruleId: string, enabled: boolean) =>
    invoke<RuleView[]>("set_global_rule_enabled", { ruleId, enabled }),
  saveGlobalRule: (input: SaveRuleInput) =>
    invoke<RuleView[]>("save_global_rule", { input }),
  deleteGlobalRule: (ruleId: string) => invoke<RuleView[]>("delete_global_rule", { ruleId }),
  openGlobalRulesDir: () => invoke<void>("open_global_rules_dir"),
  setRuleEnabled: (workspaceId: string | null, ruleId: string, enabled: boolean) =>
    invoke<RulesState>("set_rule_enabled", {
      workspaceId: workspaceId ?? null,
      ruleId,
      enabled,
    }),
  saveRule: (workspaceId: string | null, input: SaveRuleInput) =>
    invoke<RulesState>("save_rule", { workspaceId: workspaceId ?? null, input }),
  deleteRule: (workspaceId: string | null, ruleId: string) =>
    invoke<RulesState>("delete_rule", { workspaceId: workspaceId ?? null, ruleId }),
  saveMemory: (workspaceId: string | null, input: SaveMemoryInput) =>
    invoke<RulesState>("save_memory", { workspaceId: workspaceId ?? null, input }),
  openRulesDir: (workspaceId?: string | null) =>
    invoke<void>("open_rules_dir", { workspaceId: workspaceId ?? null }),
  listManualRules: async (workspaceId?: string | null): Promise<RuleBrief[]> =>
    (await invoke<RulesState>("get_rules_state", { workspaceId: workspaceId ?? null }))
      .manualRules,
  getModelCatalog: () => invoke<CatalogProvider[]>("get_model_catalog"),
  listModelProviders: () => invoke<ModelProvider[]>("list_model_providers"),
  getProviderBalances: () => invoke<ProviderBalance[]>("get_provider_balances"),
  saveModelProvider: (input: ModelProviderInput) =>
    invoke<PublicSettings>("save_model_provider", { input }),
  deleteModelProvider: (providerId: string) =>
    invoke<PublicSettings>("delete_model_provider", { providerId }),
  setActiveModel: (providerId: string, modelId: string) =>
    invoke<PublicSettings>("set_active_model", { providerId, modelId }),
  setTitleModel: (providerId: string | null, modelId: string | null) =>
    invoke<PublicSettings>("set_title_model", { providerId, modelId }),
  setActiveMediaModel: (kind: "image" | "video", providerId: string, modelId: string) =>
    invoke<PublicSettings>("set_active_media_model", { kind, providerId, modelId }),
  listMediaProviders: () => invoke<MediaProvider[]>("list_media_providers"),
  saveMediaProvider: (input: MediaProviderInput) =>
    invoke<PublicSettings>("save_media_provider", { input }),
  deleteMediaProvider: (providerId: string) =>
    invoke<PublicSettings>("delete_media_provider", { providerId }),
  verifyMediaProvider: (input: VerifyMediaProviderInput) =>
    invoke<void>("verify_media_provider", { input }),
  fetchProviderModels: (input: FetchModelsInput) =>
    invoke<string[]>("fetch_provider_models", { input }),
  verifyModelProvider: (input: VerifyModelProviderInput) =>
    invoke<void>("verify_model_provider", { input }),
  setApprovalMode: (mode: ApprovalMode) =>
    invoke<ApprovalMode>("set_approval_mode", { mode }),
  getGitSyncConfig: () =>
    invoke<GitSyncConfigView>("get_git_sync_config"),
  setGitAutoSync: (enabled: boolean) =>
    invoke<GitSyncConfigView>("set_git_auto_sync", { enabled }),
  testGitSync: (input: GitSyncInput) =>
    invoke<GitSyncTestResult>("test_git_sync", { input }),
  syncGitConfig: () =>
    invoke<GitSyncResult>("sync_git_config"),
  listenGitAutoSync: (handler: (event: GitAutoSyncEvent) => void): Promise<UnlistenFn> =>
    listen<GitAutoSyncEvent>("git-auto-sync", (event) => handler(event.payload)),
  listenGitConfigUpdated: (handler: () => void): Promise<UnlistenFn> =>
    listen("git-config-updated", () => handler()),
  listenNotificationOpen: (handler: (sessionId: string) => void): Promise<UnlistenFn> =>
    listen<string>("notification-open-session", (event) => handler(event.payload)),
  getMemoBoard: () => invoke<MemoItem[]>("get_memo_board"),
  saveMemoBoard: (items: MemoItem[]) => invoke<MemoItem[]>("save_memo_board", { items }),
  getConfigFiles: () => invoke<ConfigFilesView>("get_config_files"),
  saveConfigFile: (name: ConfigFileName, content: string) =>
    invoke<PublicSettings>("save_config_file", { name, content }),
  openConfigDir: () => invoke<void>("open_config_dir"),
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
  openWorkspaceWindow: (workspaceId: string) =>
    invoke<void>("open_workspace_window", { workspaceId }),
  gitRepoInfo: (workspaceId: string) =>
    invoke<GitBranchInfo>("git_repo_info", { workspaceId }),
  gitCheckoutBranch: (workspaceId: string, branch: string) =>
    invoke<GitBranchInfo>("git_checkout_branch", { workspaceId, branch }),
  enableSessionWorktree: (sessionId: string) =>
    invoke<Session>("enable_session_worktree", { sessionId }),
  removeSessionWorktree: (sessionId: string) =>
    invoke<WorktreeRemoval>("remove_session_worktree", { sessionId }),
  openSessionWorktree: (sessionId: string, target: "finder" | "terminal") =>
    invoke<void>("open_session_worktree", { sessionId, target }),
  searchMessages: (query: string, limit?: number) =>
    invoke<SearchHit[]>("search_messages", { query, limit: limit ?? 20 }),
  openArtifact: (artifactId: string) =>
    invoke<void>("open_artifact", { artifactId }),
  revealArtifact: (artifactId: string) =>
    invoke<void>("reveal_artifact", { artifactId }),
  previewArtifact: (artifactId: string) =>
    invoke<ArtifactPreview>("preview_artifact", { artifactId }),
  writeExportFile: (path: string, content: string) =>
    invoke<string>("write_export_file", { path, content }),
  openExternal: (url: string) => invoke<void>("open_external", { url }),
  listArtifacts: (sessionId: string) =>
    invoke<Artifact[]>("list_artifacts", { sessionId }),
  listTasks: (sessionId: string) => invoke<Task[]>("list_tasks", { sessionId }),
  listAudit: (sessionId: string) =>
    invoke<AuditEntry[]>("list_audit", { sessionId }),
  listWorkspaceDir: (path?: string, sessionId?: string | null) =>
    invoke<WorkspaceListing>("list_workspace_dir", {
      path: path ?? null,
      sessionId: sessionId ?? null,
    }),
  readWorkspaceFile: (path: string, sessionId?: string | null) =>
    invoke<WorkspaceFile>("read_workspace_file", {
      path,
      sessionId: sessionId ?? null,
    }),
  writeWorkspaceFile: (path: string, content: string, sessionId?: string | null) =>
    invoke<WorkspaceWriteResult>("write_workspace_file", {
      path,
      content,
      sessionId: sessionId ?? null,
    }),
  createWorkspaceFile: (path: string, sessionId?: string | null) =>
    invoke<WorkspaceWriteResult>("create_workspace_file", {
      path,
      sessionId: sessionId ?? null,
    }),
  createWorkspaceDir: (path: string, sessionId?: string | null) =>
    invoke<WorkspaceWriteResult>("create_workspace_dir", {
      path,
      sessionId: sessionId ?? null,
    }),
  renameWorkspaceFile: (path: string, newName: string, sessionId?: string | null) =>
    invoke<WorkspaceWriteResult>("rename_workspace_file", {
      path,
      newName,
      sessionId: sessionId ?? null,
    }),
  deleteWorkspaceFile: (path: string, sessionId?: string | null) =>
    invoke<void>("delete_workspace_file", { path, sessionId: sessionId ?? null }),
  workspaceFileAbsPath: (path: string, sessionId?: string | null) =>
    invoke<string>("workspace_file_abs_path", {
      path,
      sessionId: sessionId ?? null,
    }),
  searchWorkspaceFiles: (
    query: string,
    workspaceId?: string | null,
    limit?: number,
    sessionId?: string | null,
  ) =>
    invoke<WorkspaceEntry[]>("search_workspace_files", {
      query,
      workspaceId: workspaceId ?? null,
      limit: limit ?? null,
      sessionId: sessionId ?? null,
    }),
  openWorkspaceFile: (path: string, reveal = false, sessionId?: string | null) =>
    invoke<void>("open_workspace_file", {
      path,
      reveal,
      sessionId: sessionId ?? null,
    }),
  openWorkspaceIn: (workspaceId: string, target: "finder" | "terminal") =>
    invoke<void>("open_workspace_in", { workspaceId, target }),
  listenAgentEvents: (handler: (event: AgentEvent) => void): Promise<UnlistenFn> =>
    listen<AgentEvent>("agent-event", (event) => handler(event.payload)),
  createTerminal: (
    workspaceId: string | null,
    cols: number,
    rows: number,
    sessionId?: string | null,
  ) =>
    invoke<TerminalInfo>("terminal_create", {
      workspaceId,
      sessionId: sessionId ?? null,
      cols,
      rows,
    }),
  writeTerminal: (id: string, data: string) =>
    invoke<void>("terminal_write", { id, data }),
  resizeTerminal: (id: string, cols: number, rows: number) =>
    invoke<void>("terminal_resize", { id, cols, rows }),
  killTerminal: (id: string) => invoke<void>("terminal_kill", { id }),
  readClipboard: () => invoke<string>("clipboard_read"),
  writeClipboard: (text: string) => invoke<void>("clipboard_write", { text }),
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
  browserState: () => invoke<BrowserState | null>("browser_state"),
  listenBrowserNavigated: (handler: (url: string) => void): Promise<UnlistenFn> =>
    listen<string>("browser-navigated", (event) => handler(event.payload)),
  listenBrowserNewWindow: (handler: (url: string) => void): Promise<UnlistenFn> =>
    listen<string>("browser-new-window", (event) => handler(event.payload)),
};
