import { create } from "zustand";
import { api } from "../lib/api";
import type {
  AgentEvent,
  AgentProcess,
  ApprovalMode,
  ApprovalRequest,
  Artifact,
  AuditEntry,
  Bootstrap,
  BotView,
  CreateWorkspaceInput,
  FileChange,
  MediaProvider,
  MediaProviderInput,
  Message,
  MessageAttachment,
  ModelConfig,
  ModelProvider,
  ModelProviderInput,
  ProviderBalance,
  QueuedMessage,
  RuleBrief,
  RunningTaskInfo,
  Session,
  SettingsInput,
  SkillInfo,
  Task,
  ThemeMode,
  ThinkingEffort,
  UpdateWorkspaceInput,
  Workspace,
} from "../lib/types";
import { resolveModelConfig } from "../lib/modelConfig";
import { errorMessage, isTaskActive } from "../lib/utils";

export type RightPanelTab = "files" | "artifacts" | "browser" | "terminal" | "processes";

interface StreamingState {
  taskId: string;
  messageId: string;
  content: string;
  reasoning: string;
}

interface ToastState {
  id: number;
  message: string;
  tone: "info" | "error";
}

export interface DiffReviewTarget {
  taskId: string;
  path: string | null;
}

interface AppStore {
  ready: boolean;
  initError: string | null;
  bootstrap: Bootstrap | null;
  modelProviders: ModelProvider[];
  mediaProviders: MediaProvider[];
  providerBalances: Record<string, ProviderBalance>;
  providerBalancesLoading: boolean;
  providerBalancesLoaded: boolean;
  sessions: Session[];
  activeSessionId: string | null;
  windowWorkspaceId: string | null;
  draftWorkspaceId: string | null;
  draftWorktree: boolean;
  bots: BotView[];
  botsRevision: number;
  configRevision: number;
  botsOpen: boolean;
  botsFocusId: string | null;
  messages: Message[];
  tasks: Task[];
  artifacts: Artifact[];
  audit: AuditEntry[];
  fileChanges: FileChange[];
  processes: AgentProcess[];
  workspaceRevision: number;
  queuedMessages: Record<string, QueuedMessage[]>;
  fileFocusRequest: { id: number; path: string } | null;
  diffReview: DiffReviewTarget | null;
  streaming: Record<string, StreamingState>;
  runningTasks: Record<string, RunningTaskInfo>;
  approvals: ApprovalRequest[];
  loadingSession: boolean;
  sending: boolean;
  compressingContext: boolean;
  settingsOpen: boolean;
  initialSettingsSection: "general" | "model";
  workspaceDialogOpen: boolean;
  editingWorkspaceId: string | null;
  rightPanelOpen: boolean;
  rightPanelTab: RightPanelTab | null;
  rightPanelTabs: RightPanelTab[];
  bottomTerminalOpen: boolean;
  terminalTheme: "light" | "dark";
  messageHighlight: string;
  composerInsert: { id: number; text: string } | null;
  pendingUserMessage: { id: string } | null;
  toast: ToastState | null;
  syncNotice: ToastState | null;

  init: (options?: { workspaceId?: string }) => Promise<void>;
  refreshBots: () => Promise<void>;
  openBotsView: (botId?: string | null) => void;
  closeBotsView: () => void;
  setBotsFocus: (botId: string | null) => void;
  openBotChat: (botId: string) => Promise<void>;
  setSessionModel: (sessionId: string, providerId: string, modelId: string) => Promise<void>;
  openSession: (sessionId: string, highlight?: string) => Promise<void>;
  reloadActive: (sessionId: string) => Promise<void>;
  startDraft: () => void;
  startDraftInWorkspace: (workspaceId: string) => Promise<void>;
  setDraftWorkspace: (workspaceId: string | null) => void;
  setDraftWorktree: (enabled: boolean) => void;
  enableWorktree: (sessionId: string) => Promise<void>;
  removeWorktree: (sessionId: string) => Promise<void>;
  openWorktree: (sessionId: string, target: "finder" | "terminal") => Promise<void>;
  sendMessage: (
    content: string,
    targetSessionId?: string,
    attachments?: MessageAttachment[],
  ) => Promise<void>;
  regenerateMessage: (sessionId: string) => Promise<boolean>;
  editAndResend: (
    sessionId: string,
    messageId: string,
    content: string,
    attachments?: MessageAttachment[],
  ) => Promise<boolean>;
  branchFromMessage: (sessionId: string, messageId: string) => Promise<boolean>;
  enqueueMessage: (content: string, attachments?: MessageAttachment[]) => void;
  removeQueuedMessage: (sessionId: string, id: string) => void;
  steerQueuedMessage: (sessionId: string, id: string) => Promise<void>;
  requestOpenWorkspaceFile: (path: string) => void;
  clearFileFocusRequest: () => void;
  revertTaskFiles: (taskId: string, path?: string) => Promise<void>;
  revertChangeHunk: (taskId: string, path: string, hunkId: string) => Promise<boolean>;
  openDiffReview: (taskId: string, path?: string | null) => void;
  closeDiffReview: () => void;
  stopRun: () => Promise<void>;
  stopProcess: (processId: string) => Promise<void>;
  removeSession: (sessionId: string) => Promise<void>;
  clearHistory: () => Promise<void>;
  renameSession: (sessionId: string, title: string) => Promise<void>;
  pinSession: (sessionId: string, pinned: boolean) => Promise<void>;
  compressContext: (sessionId: string) => Promise<void>;
  respondApproval: (
    approvalId: string,
    allow: boolean,
    remember?: "session" | "always" | null,
  ) => Promise<void>;
  resumeTask: (taskId: string) => Promise<void>;
  saveSettings: (input: SettingsInput) => Promise<void>;
  setTheme: (theme: ThemeMode) => Promise<void>;
  loadModelProviders: () => Promise<void>;
  refreshProviderBalances: () => Promise<void>;
  saveModelProvider: (
    input: ModelProviderInput,
    options?: { silent?: boolean },
  ) => Promise<void>;
  deleteModelProvider: (providerId: string) => Promise<void>;
  loadMediaProviders: () => Promise<void>;
  saveMediaProvider: (input: MediaProviderInput) => Promise<void>;
  deleteMediaProvider: (providerId: string) => Promise<void>;
  setActiveModel: (providerId: string, modelId: string) => Promise<void>;
  setTitleModel: (providerId: string | null, modelId: string | null) => Promise<void>;
  setActiveMediaModel: (
    kind: "image" | "video",
    providerId: string,
    modelId: string,
  ) => Promise<void>;
  setModelThinkingEffort: (
    providerId: string,
    modelId: string,
    effort: ThinkingEffort,
  ) => Promise<void>;
  setApprovalMode: (mode: ApprovalMode) => Promise<void>;
  createWorkspace: (input: CreateWorkspaceInput) => Promise<Workspace>;
  updateWorkspace: (input: UpdateWorkspaceInput) => Promise<Workspace>;
  pinWorkspace: (workspaceId: string, pinned: boolean) => Promise<void>;
  deleteWorkspace: (workspaceId: string) => Promise<void>;
  openWorkspaceWindow: (workspaceId: string) => Promise<void>;
  switchWorkspace: (workspaceId: string) => Promise<void>;
  setMessageHighlight: (query: string) => void;
  insertComposer: (text: string) => void;
  handleEvent: (event: AgentEvent) => void;
  openSettings: () => void;
  openModelSettings: () => void;
  closeSettings: () => void;
  openWorkspaceDialog: () => void;
  openWorkspaceEdit: (workspaceId: string) => void;
  closeWorkspaceDialog: () => void;
  openRightPanel: (tab: RightPanelTab) => void;
  setRightPanelOpen: (open: boolean) => void;
  closeRightPanelTab: (tab: RightPanelTab) => void;
  toggleBottomTerminal: () => void;
  setTerminalTheme: (theme: "light" | "dark") => void;
  setSkills: (skills: SkillInfo[]) => void;
  refreshSkills: () => Promise<void>;
  setManualRules: (rules: RuleBrief[]) => void;
  refreshManualRules: () => Promise<void>;
  showToast: (message: string, tone?: "info" | "error") => void;
  clearToast: () => void;
  showSyncNotice: (message: string, tone?: "info" | "error") => void;
  clearSyncNotice: () => void;
  refreshAfterRemoteConfig: () => Promise<void>;
}

function sortSessions(sessions: Session[]): Session[] {
  return [...sessions].sort((a, b) => {
    const pinnedDiff = Number(Boolean(b.pinned)) - Number(Boolean(a.pinned));
    if (pinnedDiff !== 0) return pinnedDiff;
    const byUpdated = b.updatedAt.localeCompare(a.updatedAt);
    if (byUpdated !== 0) return byUpdated;
    return b.createdAt.localeCompare(a.createdAt);
  });
}

function sortWorkspaces(workspaces: Workspace[]): Workspace[] {
  return [...workspaces].sort((a, b) => {
    const pinnedDiff = Number(Boolean(b.pinned)) - Number(Boolean(a.pinned));
    if (pinnedDiff !== 0) return pinnedDiff;
    return a.createdAt.localeCompare(b.createdAt);
  });
}

function upsertSession(sessions: Session[], session: Session): Session[] {
  const index = sessions.findIndex((item) => item.id === session.id);
  if (index === -1) return sortSessions([...sessions, session]);
  const next = [...sessions];
  next[index] = session;
  return sortSessions(next);
}

function upsertMessage(messages: Message[], message: Message): Message[] {
  const index = messages.findIndex((item) => item.id === message.id);
  if (index === -1) {
    return [...messages, message].sort((a, b) => a.seq - b.seq);
  }
  if (messages[index].seq === message.seq && messages[index].content === message.content) {
    return messages;
  }
  const next = [...messages];
  next[index] = message;
  return next.sort((a, b) => a.seq - b.seq);
}

function upsertTask(tasks: Task[], task: Task): Task[] {
  const index = tasks.findIndex((item) => item.id === task.id);
  if (index === -1) return [...tasks, task];
  const next = [...tasks];
  next[index] = task;
  return next;
}

function upsertArtifact(artifacts: Artifact[], artifact: Artifact): Artifact[] {
  const index = artifacts.findIndex((item) => item.id === artifact.id);
  if (index === -1) {
    return [artifact, ...artifacts].sort((a, b) => b.createdAt.localeCompare(a.createdAt));
  }
  const next = [...artifacts];
  next[index] = artifact;
  return next;
}

function mergeLoadedMessages(fetched: Message[], existing: Message[]): Message[] {
  const map = new Map<string, Message>();
  for (const message of fetched) map.set(message.id, message);
  for (const message of existing) {
    if (!map.has(message.id)) map.set(message.id, message);
  }
  return [...map.values()].sort((a, b) => a.seq - b.seq);
}

/** Tasks coming from live events while a session request was in flight are newer than the snapshot. */
function mergeLiveTasks(fetched: Task[], existing: Task[]): Task[] {
  const map = new Map<string, Task>();
  for (const task of fetched) map.set(task.id, task);
  for (const task of existing) map.set(task.id, task);
  return [...map.values()].sort((a, b) => a.createdAt.localeCompare(b.createdAt));
}

function withRunningTask(
  runningTasks: Record<string, RunningTaskInfo>,
  task: Task,
  startedAtOverride?: number,
): Record<string, RunningTaskInfo> {
  if (!isTaskActive(task)) {
    if (runningTasks[task.sessionId]?.id !== task.id) return runningTasks;
    const next = { ...runningTasks };
    delete next[task.sessionId];
    return next;
  }
  const existing = runningTasks[task.sessionId];
  const createdAt = Date.parse(task.createdAt);
  return {
    ...runningTasks,
    [task.sessionId]: {
      id: task.id,
      status: task.status,
      startedAt:
        startedAtOverride ??
        (existing?.id === task.id
          ? existing.startedAt
          : Number.isFinite(createdAt)
            ? createdAt
            : Date.now()),
    },
  };
}

const CLOSED_RIGHT_PANEL = {
  rightPanelOpen: false,
  rightPanelTabs: [] as RightPanelTab[],
  rightPanelTab: null,
};

const EMPTY_VIEW = {
  messages: [] as Message[],
  tasks: [] as Task[],
  artifacts: [] as Artifact[],
  audit: [] as AuditEntry[],
  fileChanges: [] as FileChange[],
  processes: [] as AgentProcess[],
  messageHighlight: "",
  diffReview: null as DiffReviewTarget | null,
};

let toastCounter = 0;
let syncNoticeCounter = 0;
let optimisticCounter = 0;
let balanceRequestId = 0;
let balanceRefreshTimer: number | undefined;

function scheduleProviderBalanceRefresh() {
  if (balanceRefreshTimer) window.clearTimeout(balanceRefreshTimer);
  balanceRefreshTimer = window.setTimeout(() => {
    balanceRefreshTimer = undefined;
    void useAppStore.getState().refreshProviderBalances();
  }, 1200);
}

export const useAppStore = create<AppStore>((set, get) => ({
  ready: false,
  initError: null,
  bootstrap: null,
  modelProviders: [],
  mediaProviders: [],
  providerBalances: {},
  providerBalancesLoading: false,
  providerBalancesLoaded: false,
  sessions: [],
  activeSessionId: null,
  windowWorkspaceId: null,
  draftWorkspaceId: null,
  draftWorktree: false,
  bots: [],
  botsRevision: 0,
  configRevision: 0,
  botsOpen: false,
  botsFocusId: null,
  ...EMPTY_VIEW,
  workspaceRevision: 0,
  queuedMessages: {},
  fileFocusRequest: null,
  streaming: {},
  runningTasks: {},
  approvals: [],
  loadingSession: false,
  sending: false,
  compressingContext: false,
  settingsOpen: false,
  initialSettingsSection: "general",
  workspaceDialogOpen: false,
  editingWorkspaceId: null,
  ...CLOSED_RIGHT_PANEL,
  bottomTerminalOpen: false,
  terminalTheme: "light",
  composerInsert: null,
  pendingUserMessage: null,
  toast: null,
  syncNotice: null,

  init: async (options) => {
    const windowWorkspaceId = options?.workspaceId ?? null;
    try {
      const [bootstrap, sessions, modelProviders, mediaProviders, bots] = await Promise.all([
        api.getBootstrap(),
        api.listSessions(),
        api.listModelProviders(),
        api.listMediaProviders(),
        api.listBots(),
      ]);
      const sorted = sortSessions(sessions);
      const activeId =
        windowWorkspaceId &&
        bootstrap.workspaces.some((workspace) => workspace.id === windowWorkspaceId)
          ? windowWorkspaceId
          : bootstrap.activeWorkspaceId;
      set({
        windowWorkspaceId,
        bootstrap: {
          ...bootstrap,
          workspaces: sortWorkspaces(bootstrap.workspaces),
          activeWorkspaceId: activeId,
        },
        sessions: sorted,
        modelProviders,
        mediaProviders,
        bots,
        ready: true,
        initError: null,
      });
      if (modelProviders.length > 0) void get().refreshProviderBalances();
      if (windowWorkspaceId) {
        void get().refreshManualRules();
        void get().refreshSkills();
      }
      const activeSessions = activeId
        ? sorted.filter((session) => session.workspaceId === activeId && !session.botId)
        : [];
      if (activeSessions.length > 0) {
        await get().openSession(activeSessions[0].id);
      } else if (windowWorkspaceId) {
        set({ draftWorkspaceId: windowWorkspaceId });
      }
    } catch (error) {
      set({ ready: true, initError: errorMessage(error) });
    }
  },

  refreshBots: async () => {
    try {
      const bots = await api.listBots();
      set((state) => ({ bots, botsRevision: state.botsRevision + 1 }));
    } catch {
      // Bot list refresh is best-effort; the next view visit reloads it.
    }
  },

  openBotsView: (botId) => {
    set({ botsOpen: true, botsFocusId: botId ?? null });
    void get().refreshBots();
  },

  closeBotsView: () => set({ botsOpen: false, botsFocusId: null }),

  setBotsFocus: (botId) => set({ botsFocusId: botId }),

  openBotChat: async (botId) => {
    try {
      const session = await api.openBotChat(botId);
      set({ botsOpen: false, botsFocusId: null });
      await get().openSession(session.id);
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  setSessionModel: async (sessionId, providerId, modelId) => {
    try {
      const session = await api.setSessionModel(sessionId, providerId, modelId);
      set((state) => ({ sessions: upsertSession(state.sessions, session) }));
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  openSession: async (sessionId, highlight) => {
    const existing = get();
    if (existing.windowWorkspaceId) {
      const known = existing.sessions.find((item) => item.id === sessionId);
      if (known && known.workspaceId !== existing.windowWorkspaceId) return;
    }
    set({
      activeSessionId: sessionId,
      draftWorkspaceId: null,
      draftWorktree: false,
      botsOpen: false,
      botsFocusId: null,
      ...EMPTY_VIEW,
      messageHighlight: highlight?.trim() ?? "",
      loadingSession: true,
    });
    try {
      const detail = await api.openSession(sessionId);
      if (get().activeSessionId !== sessionId) return;
      const windowWorkspaceId = get().windowWorkspaceId;
      if (windowWorkspaceId && detail.session.workspaceId !== windowWorkspaceId) {
        set({
          activeSessionId: null,
          draftWorkspaceId: windowWorkspaceId,
          loadingSession: false,
          ...EMPTY_VIEW,
        });
        return;
      }
      const current = get();
      const activeTask = detail.tasks.find((task) => isTaskActive(task));
      const runningTasks = activeTask
        ? withRunningTask(current.runningTasks, activeTask)
        : current.runningTasks;
      set({
        sessions: upsertSession(current.sessions, detail.session),
        messages: mergeLoadedMessages(detail.messages, current.messages),
        tasks: mergeLiveTasks(detail.tasks, current.tasks),
        artifacts: detail.artifacts.length > 0 ? detail.artifacts : current.artifacts,
        audit: detail.audit.length > 0 ? detail.audit : current.audit,
        fileChanges: detail.fileChanges ?? [],
        runningTasks,
        loadingSession: false,
      });
      void api
        .listAgentProcesses(sessionId)
        .then((processes) => {
          if (get().activeSessionId === sessionId) set({ processes });
        })
        .catch(() => {});
    } catch (error) {
      if (get().activeSessionId === sessionId) {
        set({ loadingSession: false });
        get().showToast(errorMessage(error), "error");
      }
    }
  },

  reloadActive: async (sessionId) => {
    try {
      const detail = await api.openSession(sessionId);
      if (get().activeSessionId !== sessionId) return;
      const current = get();
      const fetchedTaskIds = new Set(detail.tasks.map((task) => task.id));
      const extraTasks = current.tasks.filter((task) => !fetchedTaskIds.has(task.id));
      const fetchedArtifactIds = new Set(detail.artifacts.map((artifact) => artifact.id));
      const extraArtifacts = current.artifacts.filter((artifact) => !fetchedArtifactIds.has(artifact.id));
      const activeTask = detail.tasks.find((task) => isTaskActive(task));
      const runningTasks = activeTask
        ? withRunningTask(current.runningTasks, activeTask)
        : current.runningTasks;
      set({
        sessions: upsertSession(current.sessions, detail.session),
        messages: mergeLoadedMessages(detail.messages, current.messages),
        tasks: [...detail.tasks, ...extraTasks],
        artifacts: [...detail.artifacts, ...extraArtifacts].sort((a, b) =>
          b.createdAt.localeCompare(a.createdAt),
        ),
        audit: detail.audit,
        fileChanges: detail.fileChanges ?? [],
        runningTasks,
      });
    } catch {
      // A failed refresh should not interrupt the user; the next open will resync.
    }
  },

  startDraft: () => {
    set({
      activeSessionId: null,
      draftWorkspaceId: get().windowWorkspaceId,
      draftWorktree: false,
      botsOpen: false,
      botsFocusId: null,
      ...EMPTY_VIEW,
      loadingSession: false,
      ...CLOSED_RIGHT_PANEL,
    });
  },

  startDraftInWorkspace: async (workspaceId) => {
    const before = get();
    if (before.windowWorkspaceId && workspaceId !== before.windowWorkspaceId) return;
    if (!before.bootstrap?.workspaces.some((workspace) => workspace.id === workspaceId)) return;
    try {
      if (before.bootstrap.activeWorkspaceId !== workspaceId) {
        const workspace = await api.setActiveWorkspace(workspaceId);
        const bootstrap = get().bootstrap;
        if (bootstrap) {
          set({ bootstrap: { ...bootstrap, activeWorkspaceId: workspace.id } });
        }
      }
      set({
        activeSessionId: null,
        draftWorkspaceId: workspaceId,
        draftWorktree: false,
        botsOpen: false,
        botsFocusId: null,
        ...EMPTY_VIEW,
        loadingSession: false,
        ...CLOSED_RIGHT_PANEL,
      });
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  setDraftWorkspace: (workspaceId) => {
    const before = get();
    if (workspaceId === null) {
      set({ draftWorkspaceId: before.windowWorkspaceId, draftWorktree: false });
      return;
    }
    if (before.windowWorkspaceId && workspaceId !== before.windowWorkspaceId) return;
    const workspace = before.bootstrap?.workspaces.find((item) => item.id === workspaceId);
    if (!workspace) return;
    set({ draftWorkspaceId: workspace.id, draftWorktree: false });
    if (before.bootstrap?.activeWorkspaceId === workspace.id) return;
    void (async () => {
      try {
        const active = await api.setActiveWorkspace(workspace.id);
        const bootstrap = get().bootstrap;
        if (bootstrap) set({ bootstrap: { ...bootstrap, activeWorkspaceId: active.id } });
        void get().refreshSkills();
      } catch (error) {
        get().showToast(errorMessage(error), "error");
      }
    })();
  },

  sendMessage: async (content, targetSessionId, attachments) => {
    const trimmed = content.trim();
    const files = attachments ?? [];
    const before = get();
    if ((!trimmed && files.length === 0) || before.sending) return;
    if (!before.bootstrap?.settings.configured) {
      before.openModelSettings();
      before.showToast("请先在设置中添加并启用一个模型", "info");
      return;
    }
    const optimistic: Message = {
      seq: Number.MAX_SAFE_INTEGER,
      id: `local-${++optimisticCounter}`,
      sessionId: targetSessionId ?? before.activeSessionId ?? "",
      role: "user",
      content: trimmed,
      attachments: files.length > 0 ? files : undefined,
      createdAt: new Date().toISOString(),
    };
    const showOptimistic = !targetSessionId || targetSessionId === before.activeSessionId;
    set(
      showOptimistic
        ? {
            sending: true,
            messages: [...before.messages, optimistic],
            pendingUserMessage: { id: optimistic.id },
          }
        : { sending: true },
    );
    let createdSessionId: string | null = null;
    try {
      let sessionId = targetSessionId ?? before.activeSessionId;
      if (!sessionId) {
        const session = await api.createSession(
          undefined,
          before.draftWorkspaceId,
          before.draftWorktree,
        );
        createdSessionId = session.id;
        set({
          activeSessionId: session.id,
          draftWorkspaceId: null,
          draftWorktree: false,
          sessions: sortSessions([...get().sessions.filter((item) => item.id !== session.id), session]),
          ...EMPTY_VIEW,
          messages: showOptimistic ? [{ ...optimistic, sessionId: session.id }] : [],
          pendingUserMessage: showOptimistic ? { id: optimistic.id } : null,
        });
        sessionId = session.id;
      }
      if (get().activeSessionId === sessionId) {
        set({ fileChanges: [] });
      }
      const result = await api.sendMessage(sessionId, trimmed, files);
      const current = get();
      const pendingId = current.pendingUserMessage?.id;
      const messages = pendingId
        ? current.messages.filter((item) => item.id !== pendingId)
        : current.messages;
      const sessions = upsertSession(current.sessions, result.session);
      const runningTasks = withRunningTask(current.runningTasks, result.task);
      if (current.activeSessionId === sessionId) {
        set({
          sessions,
          messages: upsertMessage(messages, result.message),
          tasks: upsertTask(current.tasks, result.task),
          runningTasks,
          pendingUserMessage: null,
        });
      } else {
        set({ sessions, runningTasks, pendingUserMessage: null });
      }
    } catch (error) {
      const pendingId = get().pendingUserMessage?.id;
      if (createdSessionId) {
        await api.deleteSession(createdSessionId).catch(() => {});
        const current = get();
        const sessions = current.sessions.filter((item) => item.id !== createdSessionId);
        if (current.activeSessionId === createdSessionId) {
          set({
            sessions,
            activeSessionId: null,
            draftWorkspaceId: before.draftWorkspaceId,
            draftWorktree: before.draftWorktree,
            ...EMPTY_VIEW,
            pendingUserMessage: null,
          });
        } else {
          set({ sessions, pendingUserMessage: null });
        }
      } else if (pendingId) {
        set({
          messages: get().messages.filter((item) => item.id !== pendingId),
          pendingUserMessage: null,
        });
      }
      const message = errorMessage(error);
      get().showToast(message, "error");
      if (message.includes("尚未配置模型")) get().openModelSettings();
    } finally {
      set({ sending: false, pendingUserMessage: null });
    }
  },

  regenerateMessage: async (sessionId) => {
    try {
      const task = await api.regenerateMessage(sessionId);
      const detail = await api.openSession(sessionId);
      const current = get();
      const sessions = upsertSession(current.sessions, detail.session);
      if (current.activeSessionId === sessionId) {
        set({
          sessions,
          messages: detail.messages,
          tasks: detail.tasks,
          artifacts: detail.artifacts,
          audit: detail.audit,
          fileChanges: detail.fileChanges ?? [],
          runningTasks: withRunningTask(current.runningTasks, task),
        });
      } else {
        set({ sessions });
      }
      return true;
    } catch (error) {
      get().showToast(errorMessage(error), "error");
      return false;
    }
  },

  editAndResend: async (sessionId, messageId, content, attachments) => {
    try {
      const task = await api.editMessage(sessionId, messageId, content, attachments);
      const detail = await api.openSession(sessionId);
      const current = get();
      const sessions = upsertSession(current.sessions, detail.session);
      if (current.activeSessionId === sessionId) {
        set({
          sessions,
          messages: detail.messages,
          tasks: detail.tasks,
          artifacts: detail.artifacts,
          audit: detail.audit,
          fileChanges: detail.fileChanges ?? [],
          runningTasks: withRunningTask(current.runningTasks, task),
        });
      } else {
        set({ sessions });
      }
      return true;
    } catch (error) {
      get().showToast(errorMessage(error), "error");
      return false;
    }
  },

  branchFromMessage: async (sessionId, messageId) => {
    try {
      const session = await api.branchSession(sessionId, messageId);
      await get().openSession(session.id);
      get().showToast("已创建分支会话", "info");
      return true;
    } catch (error) {
      get().showToast(errorMessage(error), "error");
      return false;
    }
  },

  setDraftWorktree: (enabled) => set({ draftWorktree: enabled }),

  enableWorktree: async (sessionId) => {
    try {
      const session = await api.enableSessionWorktree(sessionId);
      set({ sessions: upsertSession(get().sessions, session) });
      if (session.worktreeBranch) {
        get().showToast(`已启用独立工作树：${session.worktreeBranch}`, "info");
      }
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  removeWorktree: async (sessionId) => {
    try {
      const result = await api.removeSessionWorktree(sessionId);
      set({ sessions: upsertSession(get().sessions, result.session) });
      if (get().activeSessionId === sessionId) await get().reloadActive(sessionId);
      else set({ workspaceRevision: get().workspaceRevision + 1 });
      get().showToast(
        result.keptBranch
          ? `已移除工作树，分支 ${result.keptBranch} 保留`
          : "已移除工作树",
        "info",
      );
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  openWorktree: async (sessionId, target) => {
    try {
      await api.openSessionWorktree(sessionId, target);
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  stopRun: async () => {
    const state = get();
    const sessionId = state.activeSessionId;
    if (!sessionId) return;
    const taskId =
      state.runningTasks[sessionId]?.id ??
      [...state.tasks].reverse().find((task) => isTaskActive(task))?.id;
    if (!taskId) return;
    try {
      await api.cancelTask(taskId);
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  stopProcess: async (processId) => {
    try {
      const info = await api.stopAgentProcess(processId);
      set((state) => ({
        processes: state.processes.map((item) =>
          item.id === processId ? { ...item, ...info } : item,
        ),
      }));
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  removeSession: async (sessionId) => {
    try {
      await api.deleteSession(sessionId);
      const remaining = get().sessions.filter((item) => item.id !== sessionId);
      const runningTasks = { ...get().runningTasks };
      delete runningTasks[sessionId];
      set({ sessions: remaining, runningTasks });
      if (get().activeSessionId === sessionId) {
        const windowWorkspaceId = get().windowWorkspaceId;
        set({
          activeSessionId: null,
          draftWorkspaceId: windowWorkspaceId,
          draftWorktree: false,
          ...EMPTY_VIEW,
          ...CLOSED_RIGHT_PANEL,
        });
        const next = windowWorkspaceId
          ? remaining.filter(
              (session) => session.workspaceId === windowWorkspaceId && !session.botId,
            )
          : remaining;
        if (next.length > 0) {
          await get().openSession(next[0].id);
        }
      }
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  clearHistory: async () => {
    await api.clearHistory();
    set({
      sessions: [],
      streaming: {},
      runningTasks: {},
      approvals: [],
      queuedMessages: {},
    });
    get().startDraft();
  },

  renameSession: async (sessionId, title) => {
    const trimmed = title.trim();
    if (!trimmed) return;
    const existing = get().sessions.find((item) => item.id === sessionId);
    if (existing && existing.title === trimmed) return;
    try {
      const session = await api.renameSession(sessionId, trimmed);
      set({ sessions: upsertSession(get().sessions, session) });
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  pinSession: async (sessionId, pinned) => {
    try {
      const session = await api.setSessionPinned(sessionId, pinned);
      set({ sessions: upsertSession(get().sessions, session) });
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  compressContext: async (sessionId) => {
    if (get().compressingContext) return;
    set({ compressingContext: true });
    try {
      const session = await api.compressSession(sessionId);
      set({ sessions: upsertSession(get().sessions, session) });
      get().showToast("上下文已压缩", "info");
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    } finally {
      set({ compressingContext: false });
    }
  },

  respondApproval: async (approvalId, allow, remember) => {
    try {
      await api.respondApproval(approvalId, allow, remember ?? null);
    } catch (error) {
      set({ approvals: get().approvals.filter((item) => item.approvalId !== approvalId) });
      get().showToast(errorMessage(error), "error");
    }
  },

  resumeTask: async (taskId) => {
    try {
      const task = await api.resumeTask(taskId);
      set((state) => ({
        tasks: upsertTask(state.tasks, task),
        runningTasks: withRunningTask(state.runningTasks, task, Date.now()),
      }));
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  saveSettings: async (input) => {
    const settings = await api.saveSettings(input);
    const bootstrap = get().bootstrap;
    if (bootstrap) {
      set({ bootstrap: { ...bootstrap, settings } });
    }
    get().showToast("设置已保存", "info");
  },

  setTheme: async (theme) => {
    const previous = get().bootstrap;
    if (!previous || previous.settings.theme === theme) return;
    set({ bootstrap: { ...previous, settings: { ...previous.settings, theme } } });
    try {
      const settings = await api.saveSettings({ theme });
      const bootstrap = get().bootstrap;
      if (bootstrap) set({ bootstrap: { ...bootstrap, settings } });
    } catch (error) {
      set({ bootstrap: previous });
      get().showToast(errorMessage(error), "error");
    }
  },

  loadModelProviders: async () => {
    try {
      const modelProviders = await api.listModelProviders();
      set({ modelProviders });
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  refreshProviderBalances: async () => {
    const requestId = ++balanceRequestId;
    set({ providerBalancesLoading: true });
    try {
      const list = await api.getProviderBalances();
      if (requestId !== balanceRequestId) return;
      const providerBalances: Record<string, ProviderBalance> = {};
      for (const item of list) providerBalances[item.providerId] = item;
      set({
        providerBalances,
        providerBalancesLoading: false,
        providerBalancesLoaded: true,
      });
    } catch {
      if (requestId !== balanceRequestId) return;
      set({ providerBalancesLoading: false, providerBalancesLoaded: true });
    }
  },

  saveModelProvider: async (input, options) => {
    const settings = await api.saveModelProvider(input);
    const bootstrap = get().bootstrap;
    if (bootstrap) set({ bootstrap: { ...bootstrap, settings } });
    await get().loadModelProviders();
    if (!options?.silent) {
      void get().refreshProviderBalances();
      get().showToast(input.id ? "模型配置已保存" : "模型已添加", "info");
    }
  },

  deleteModelProvider: async (providerId) => {
    try {
      const settings = await api.deleteModelProvider(providerId);
      const bootstrap = get().bootstrap;
      if (bootstrap) set({ bootstrap: { ...bootstrap, settings } });
      await get().loadModelProviders();
      void get().refreshProviderBalances();
      get().showToast("模型配置已删除", "info");
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  loadMediaProviders: async () => {
    try {
      const mediaProviders = await api.listMediaProviders();
      set({ mediaProviders });
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  saveMediaProvider: async (input) => {
    const settings = await api.saveMediaProvider(input);
    const bootstrap = get().bootstrap;
    if (bootstrap) set({ bootstrap: { ...bootstrap, settings } });
    await get().loadMediaProviders();
    get().showToast(input.id ? "生成模型已保存" : "生成模型已添加", "info");
  },

  deleteMediaProvider: async (providerId) => {
    try {
      const settings = await api.deleteMediaProvider(providerId);
      const bootstrap = get().bootstrap;
      if (bootstrap) set({ bootstrap: { ...bootstrap, settings } });
      await get().loadMediaProviders();
      get().showToast("生成模型已删除", "info");
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  setActiveModel: async (providerId, modelId) => {
    try {
      const settings = await api.setActiveModel(providerId, modelId);
      const bootstrap = get().bootstrap;
      if (bootstrap) set({ bootstrap: { ...bootstrap, settings } });
      get().showToast(`已切换到 ${settings.modelDisplayName || modelId}`, "info");
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  setTitleModel: async (providerId, modelId) => {
    try {
      const settings = await api.setTitleModel(providerId, modelId);
      const bootstrap = get().bootstrap;
      if (bootstrap) set({ bootstrap: { ...bootstrap, settings } });
      get().showToast(providerId ? "会话标题模型已更新" : "会话标题将跟随当前会话模型", "info");
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  setActiveMediaModel: async (kind, providerId, modelId) => {
    try {
      const settings = await api.setActiveMediaModel(kind, providerId, modelId);
      const bootstrap = get().bootstrap;
      if (bootstrap) set({ bootstrap: { ...bootstrap, settings } });
      get().showToast(kind === "image" ? "默认生图模型已更新" : "默认生视频模型已更新", "info");
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  setModelThinkingEffort: async (providerId, modelId, effort) => {
    const provider = get().modelProviders.find((item) => item.id === providerId);
    if (!provider) return;
    const modelConfigs: Record<string, ModelConfig> = {};
    for (const id of provider.modelIds) {
      modelConfigs[id] = resolveModelConfig(provider.modelConfigs[id]);
    }
    const config = modelConfigs[modelId];
    if (
      !config ||
      !config.capabilities.includes("thinking") ||
      !config.thinkingEfforts.includes(effort) ||
      config.thinkingEffort === effort
    ) {
      return;
    }
    modelConfigs[modelId] = { ...config, thinkingEffort: effort };
    try {
      await get().saveModelProvider(
        {
          id: provider.id,
          name: provider.name,
          apiType: provider.apiType,
          baseUrl: provider.baseUrl,
          modelIds: provider.modelIds,
          modelNames: provider.modelNames,
          modelConfigs,
        },
        { silent: true },
      );
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  setApprovalMode: async (mode) => {
    try {
      const saved = await api.setApprovalMode(mode);
      const bootstrap = get().bootstrap;
      if (bootstrap) {
        set({
          bootstrap: {
            ...bootstrap,
            settings: { ...bootstrap.settings, approvalMode: saved },
          },
        });
      }
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  createWorkspace: async (input) => {
    const workspace = await api.createWorkspace(input);
    const bootstrap = get().bootstrap;
    if (bootstrap) {
      set({
        bootstrap: {
          ...bootstrap,
          workspaces: sortWorkspaces([...bootstrap.workspaces, workspace]),
          activeWorkspaceId: workspace.id,
        },
        workspaceDialogOpen: false,
        editingWorkspaceId: null,
        activeSessionId: null,
        draftWorkspaceId: workspace.id,
        draftWorktree: false,
        ...EMPTY_VIEW,
        ...CLOSED_RIGHT_PANEL,
        loadingSession: false,
      });
    }
    void get().refreshSkills();
    get().showToast(`工作区「${workspace.name}」已创建`, "info");
    return workspace;
  },

  updateWorkspace: async (input) => {
    const workspace = await api.updateWorkspace(input);
    const bootstrap = get().bootstrap;
    if (bootstrap) {
      set({
        bootstrap: {
          ...bootstrap,
          workspaces: sortWorkspaces(
            bootstrap.workspaces.map((item) => (item.id === workspace.id ? workspace : item)),
          ),
        },
        workspaceDialogOpen: false,
        editingWorkspaceId: null,
      });
    }
    get().showToast("工作区已更新", "info");
    return workspace;
  },

  pinWorkspace: async (workspaceId, pinned) => {
    try {
      const workspace = await api.setWorkspacePinned(workspaceId, pinned);
      const bootstrap = get().bootstrap;
      if (bootstrap) {
        set({
          bootstrap: {
            ...bootstrap,
            workspaces: sortWorkspaces(
              bootstrap.workspaces.map((item) => (item.id === workspace.id ? workspace : item)),
            ),
          },
        });
      }
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  deleteWorkspace: async (workspaceId) => {
    const before = get();
    const bootstrap = before.bootstrap;
    const target = bootstrap?.workspaces.find((item) => item.id === workspaceId);
    if (!bootstrap || !target) return;
    try {
      await api.deleteWorkspace(workspaceId);
      const wasActive = bootstrap.activeWorkspaceId === workspaceId;
      const remaining = sortWorkspaces(
        bootstrap.workspaces.filter((item) => item.id !== workspaceId),
      );
      const sessions = get().sessions.map((session) =>
        session.workspaceId === workspaceId ? { ...session, workspaceId: null } : session,
      );
      if (wasActive) {
        const nextActive = remaining[0] ?? null;
        set({
          bootstrap: {
            ...bootstrap,
            workspaces: remaining,
            activeWorkspaceId: nextActive?.id ?? null,
          },
          sessions,
          activeSessionId: null,
          draftWorkspaceId: nextActive?.id ?? null,
          draftWorktree: false,
          ...EMPTY_VIEW,
          loadingSession: false,
          ...CLOSED_RIGHT_PANEL,
        });
      } else {
        set({
          bootstrap: { ...bootstrap, workspaces: remaining },
          sessions,
        });
      }
      get().showToast(`工作区「${target.name}」已删除`, "info");
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  openWorkspaceWindow: async (workspaceId) => {
    try {
      await api.openWorkspaceWindow(workspaceId);
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  switchWorkspace: async (workspaceId) => {
    const before = get();
    if (before.windowWorkspaceId) return;
    if (before.bootstrap?.activeWorkspaceId === workspaceId) return;
    try {
      const workspace = await api.setActiveWorkspace(workspaceId);
      const bootstrap = get().bootstrap;
      if (!bootstrap) return;
      set({
        bootstrap: { ...bootstrap, activeWorkspaceId: workspace.id },
        activeSessionId: null,
        draftWorkspaceId: workspace.id,
        draftWorktree: false,
        botsOpen: false,
        botsFocusId: null,
        ...EMPTY_VIEW,
        loadingSession: false,
        ...CLOSED_RIGHT_PANEL,
      });
      void get().refreshSkills();
      const activeSessions = sortSessions(
        get().sessions.filter(
          (session) => session.workspaceId === workspace.id && !session.botId,
        ),
      );
      if (activeSessions.length > 0) {
        await get().openSession(activeSessions[0].id);
      }
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  setMessageHighlight: (query) => set({ messageHighlight: query }),

  insertComposer: (text) =>
    set((state) => ({
      composerInsert: { id: (state.composerInsert?.id ?? 0) + 1, text },
    })),

  enqueueMessage: (content, attachments) => {
    const trimmed = content.trim();
    const files = attachments ?? [];
    if (!trimmed && files.length === 0) return;
    const sessionId = get().activeSessionId;
    if (!sessionId) return;
    const item: QueuedMessage = {
      id: `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
      content: trimmed,
      attachments: files.length > 0 ? files : undefined,
    };
    set((state) => ({
      queuedMessages: {
        ...state.queuedMessages,
        [sessionId]: [...(state.queuedMessages[sessionId] ?? []), item],
      },
    }));
  },

  removeQueuedMessage: (sessionId, id) =>
    set((state) => {
      const next = (state.queuedMessages[sessionId] ?? []).filter((item) => item.id !== id);
      const queuedMessages = { ...state.queuedMessages };
      if (next.length > 0) queuedMessages[sessionId] = next;
      else delete queuedMessages[sessionId];
      return { queuedMessages };
    }),

  steerQueuedMessage: async (sessionId, id) => {
    const state = get();
    const item = (state.queuedMessages[sessionId] ?? []).find((entry) => entry.id === id);
    if (!item) return;
    if (!state.runningTasks[sessionId]) {
      get().removeQueuedMessage(sessionId, id);
      await get().sendMessage(item.content, sessionId, item.attachments);
      return;
    }
    try {
      const attachmentNote = item.attachments?.length
        ? `\n\n[附件]\n${item.attachments
            .map((file) => `- ${file.path.split(/[\\/]/).pop() || "附件"}：${file.path}`)
            .join("\n")}`
        : "";
      await api.steerMessage(sessionId, `${item.content}${attachmentNote}`.trim());
      get().removeQueuedMessage(sessionId, id);
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  requestOpenWorkspaceFile: (path) =>
    set((state) => ({
      rightPanelOpen: true,
      rightPanelTab: "files",
      rightPanelTabs: state.rightPanelTabs.includes("files")
        ? state.rightPanelTabs
        : [...state.rightPanelTabs, "files"],
      fileFocusRequest: { id: (state.fileFocusRequest?.id ?? 0) + 1, path },
    })),

  clearFileFocusRequest: () => set({ fileFocusRequest: null }),

  revertTaskFiles: async (taskId, path) => {
    const sessionId = get().activeSessionId;
    try {
      if (path) {
        await api.revertFileChange(taskId, path);
      } else {
        await api.revertTaskFiles(taskId);
      }
      if (sessionId) await get().reloadActive(sessionId);
      set((state) => ({ workspaceRevision: state.workspaceRevision + 1 }));
      get().showToast(path ? "已还原该文件" : "已撤销本次文件修改", "info");
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
  },

  revertChangeHunk: async (taskId, path, hunkId) => {
    const sessionId = get().activeSessionId;
    try {
      await api.revertFileChangeHunk(taskId, path, hunkId);
      if (sessionId) await get().reloadActive(sessionId);
      set((state) => ({ workspaceRevision: state.workspaceRevision + 1 }));
      get().showToast("已回退这处修改", "info");
      return true;
    } catch (error) {
      get().showToast(errorMessage(error), "error");
      return false;
    }
  },

  openDiffReview: (taskId, path) => set({ diffReview: { taskId, path: path ?? null } }),
  closeDiffReview: () => set({ diffReview: null }),

  handleEvent: (event) => {
    const state = get();
    switch (event.type) {
      case "sessionUpdated": {
        set({ sessions: upsertSession(state.sessions, event.session) });
        break;
      }
      case "messageCreated": {
        if (event.message.sessionId !== state.activeSessionId) break;
        const streaming = { ...state.streaming };
        const current = streaming[event.message.sessionId];
        if (current && current.messageId === event.message.id) {
          delete streaming[event.message.sessionId];
        }
        const pending = state.pendingUserMessage;
        const pendingId = event.message.role === "user" ? pending?.id : undefined;
        set({
          messages: upsertMessage(
            pendingId ? state.messages.filter((item) => item.id !== pendingId) : state.messages,
            event.message,
          ),
          streaming,
          ...(pendingId ? { pendingUserMessage: null } : {}),
        });
        break;
      }
      case "assistantDelta": {
        const current = state.streaming[event.sessionId];
        const same = current && current.messageId === event.messageId;
        set({
          streaming: {
            ...state.streaming,
            [event.sessionId]: {
              taskId: event.taskId,
              messageId: event.messageId,
              content: (same ? current.content : "") + event.delta,
              reasoning: same ? current.reasoning : "",
            },
          },
        });
        break;
      }
      case "assistantReasoningDelta": {
        const current = state.streaming[event.sessionId];
        const same = current && current.messageId === event.messageId;
        set({
          streaming: {
            ...state.streaming,
            [event.sessionId]: {
              taskId: event.taskId,
              messageId: event.messageId,
              content: same ? current.content : "",
              reasoning: (same ? current.reasoning : "") + event.delta,
            },
          },
        });
        break;
      }
      case "taskUpdated": {
        const task = event.task;
        const streaming = { ...state.streaming };
        const runningTasks = withRunningTask(state.runningTasks, task);
        if (!isTaskActive(task)) {
          const current = streaming[task.sessionId];
          if (current && current.taskId === task.id) delete streaming[task.sessionId];
        }
        if (task.sessionId === state.activeSessionId) {
          set({ tasks: upsertTask(state.tasks, task), streaming, runningTasks });
        } else {
          set({ streaming, runningTasks });
        }
        break;
      }
      case "approvalRequested": {
        if (state.approvals.some((item) => item.approvalId === event.approvalId)) break;
        if (
          state.windowWorkspaceId &&
          event.sessionId !== state.activeSessionId &&
          !state.sessions.some(
            (session) =>
              session.id === event.sessionId && session.workspaceId === state.windowWorkspaceId,
          )
        )
          break;
        const request: ApprovalRequest = {
          approvalId: event.approvalId,
          sessionId: event.sessionId,
          taskId: event.taskId,
          stepId: event.stepId,
          kind: event.kind ?? "terminal",
          command: event.command,
          cwd: event.cwd,
          reason: event.reason,
          mcpServer: event.mcpServer,
          mcpTool: event.mcpTool,
          mcpArguments: event.mcpArguments,
          toolName: event.toolName,
          ruleSource: event.ruleSource,
        };
        set({ approvals: [...state.approvals, request] });
        break;
      }
      case "approvalResolved": {
        set({
          approvals: state.approvals.filter((item) => item.approvalId !== event.approvalId),
        });
        break;
      }
      case "artifactCreated": {
        if (event.artifact.sessionId !== state.activeSessionId) break;
        set({ artifacts: upsertArtifact(state.artifacts, event.artifact) });
        break;
      }
      case "processUpdated": {
        if (event.sessionId !== state.activeSessionId) break;
        const existing = state.processes.find((item) => item.id === event.process.id);
        const output = ((existing?.output ?? "") + (event.delta ?? "")).slice(-60000);
        const nextItem: AgentProcess = { ...event.process, output };
        set({
          processes: existing
            ? state.processes.map((item) => (item.id === event.process.id ? nextItem : item))
            : [...state.processes, nextItem],
        });
        break;
      }
      case "todoUpdated": {
        if (event.sessionId !== state.activeSessionId) break;
        set({
          tasks: state.tasks.map((task) =>
            task.id === event.taskId ? { ...task, todos: event.todos } : task,
          ),
        });
        break;
      }
      case "fileChangesUpdated": {
        if (event.sessionId !== state.activeSessionId) break;
        set({
          fileChanges: event.files,
          tasks: state.tasks.map((task) =>
            task.id === event.taskId ? { ...task, fileChanges: event.files } : task,
          ),
        });
        break;
      }
      case "runFinished": {
        const streaming = { ...state.streaming };
        const current = streaming[event.sessionId];
        if (current && current.taskId === event.taskId) delete streaming[event.sessionId];
        const runningTasks = { ...state.runningTasks };
        if (runningTasks[event.sessionId]?.id === event.taskId) {
          delete runningTasks[event.sessionId];
        }
        set({
          streaming,
          runningTasks,
          approvals: state.approvals.filter((item) => item.taskId !== event.taskId),
        });
        if (state.activeSessionId === event.sessionId) {
          void get().reloadActive(event.sessionId);
        }
        scheduleProviderBalanceRefresh();
        if (event.status !== "cancelled") {
          const sendNextQueued = () => {
            const latest = get();
            if (latest.sending) {
              window.setTimeout(sendNextQueued, 150);
              return;
            }
            const next = latest.queuedMessages[event.sessionId]?.[0];
            if (!next) return;
            if (!latest.bootstrap?.settings.configured) return;
            latest.removeQueuedMessage(event.sessionId, next.id);
            void latest.sendMessage(next.content, event.sessionId, next.attachments);
          };
          window.setTimeout(sendNextQueued, 0);
        }
        break;
      }
      default:
        break;
    }
  },

  openSettings: () => set({ settingsOpen: true, initialSettingsSection: "general" }),
  openModelSettings: () => set({ settingsOpen: true, initialSettingsSection: "model" }),
  closeSettings: () => set({ settingsOpen: false }),
  openWorkspaceDialog: () => set({ workspaceDialogOpen: true, editingWorkspaceId: null }),
  openWorkspaceEdit: (workspaceId) =>
    set({ workspaceDialogOpen: true, editingWorkspaceId: workspaceId }),
  closeWorkspaceDialog: () =>
    set({ workspaceDialogOpen: false, editingWorkspaceId: null }),
  openRightPanel: (tab) =>
    set((state) => ({
      rightPanelOpen: true,
      rightPanelTab: tab,
      rightPanelTabs: state.rightPanelTabs.includes(tab)
        ? state.rightPanelTabs
        : [...state.rightPanelTabs, tab],
    })),
  setRightPanelOpen: (open) => set({ rightPanelOpen: open }),
  closeRightPanelTab: (tab) =>
    set((state) => {
      const index = state.rightPanelTabs.indexOf(tab);
      const tabs = state.rightPanelTabs.filter((id) => id !== tab);
      return {
        rightPanelTabs: tabs,
        rightPanelTab: state.rightPanelTab === tab
          ? tabs[index] ?? tabs[index - 1] ?? null
          : state.rightPanelTab,
      };
    }),
  toggleBottomTerminal: () => set((state) => ({ bottomTerminalOpen: !state.bottomTerminalOpen })),
  setTerminalTheme: (theme) => set({ terminalTheme: theme }),

  setSkills: (skills) => {
    const bootstrap = get().bootstrap;
    if (bootstrap) set({ bootstrap: { ...bootstrap, skills } });
  },

  refreshSkills: async () => {
    try {
      const bootstrap = get().bootstrap;
      const skills = await api.listSkills(bootstrap?.activeWorkspaceId ?? null);
      const latest = get().bootstrap;
      if (latest) set({ bootstrap: { ...latest, skills } });
    } catch {
      // Skills refresh is best-effort; the next settings visit reloads them.
    }
  },

  refreshAfterRemoteConfig: async () => {
    try {
      const [bootstrap, modelProviders, mediaProviders] = await Promise.all([
        api.getBootstrap(),
        api.listModelProviders(),
        api.listMediaProviders(),
      ]);
      const windowWorkspaceId = get().windowWorkspaceId;
      set((state) => ({
        bootstrap: {
          ...bootstrap,
          workspaces: sortWorkspaces(bootstrap.workspaces),
          activeWorkspaceId:
            windowWorkspaceId &&
            bootstrap.workspaces.some((workspace) => workspace.id === windowWorkspaceId)
              ? windowWorkspaceId
              : bootstrap.activeWorkspaceId,
        },
        modelProviders,
        mediaProviders,
        configRevision: state.configRevision + 1,
      }));
      void get().refreshProviderBalances();
      void get().refreshBots();
      void get().refreshManualRules();
    } catch {
      // Remote config refresh is best-effort; the next action reloads state.
    }
  },

  setManualRules: (manualRules) => {
    const bootstrap = get().bootstrap;
    if (bootstrap) set({ bootstrap: { ...bootstrap, manualRules } });
  },

  refreshManualRules: async () => {
    try {
      const bootstrap = get().bootstrap;
      if (!bootstrap) return;
      const manualRules = await api.listManualRules(bootstrap.activeWorkspaceId);
      const latest = get().bootstrap;
      if (latest) set({ bootstrap: { ...latest, manualRules } });
    } catch {
      // Manual rules auto-complete is best-effort.
    }
  },

  showToast: (message, tone = "info") => {
    const id = ++toastCounter;
    set({ toast: { id, message, tone } });
    window.setTimeout(() => {
      if (get().toast?.id === id) set({ toast: null });
    }, 4200);
  },
  clearToast: () => set({ toast: null }),
  showSyncNotice: (message, tone = "info") => {
    const id = ++syncNoticeCounter;
    set({ syncNotice: { id, message, tone } });
    window.setTimeout(() => {
      if (get().syncNotice?.id === id) set({ syncNotice: null });
    }, 2000);
  },
  clearSyncNotice: () => set({ syncNotice: null }),
}));
