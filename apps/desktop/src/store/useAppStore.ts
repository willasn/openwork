import { create } from "zustand";
import { api } from "../lib/api";
import type {
  AgentEvent,
  ApprovalRequest,
  Artifact,
  AuditEntry,
  Bootstrap,
  Message,
  SearchHit,
  Session,
  SettingsInput,
  Task,
} from "../lib/types";
import { errorMessage, isTaskActive } from "../lib/utils";

export type InspectorTab = "tasks" | "artifacts" | "audit";

interface StreamingState {
  taskId: string;
  messageId: string;
  content: string;
}

interface ToastState {
  id: number;
  message: string;
  tone: "info" | "error";
}

interface AppStore {
  ready: boolean;
  initError: string | null;
  bootstrap: Bootstrap | null;
  sessions: Session[];
  activeSessionId: string | null;
  messages: Message[];
  tasks: Task[];
  artifacts: Artifact[];
  audit: AuditEntry[];
  streaming: Record<string, StreamingState>;
  approvals: ApprovalRequest[];
  loadingSession: boolean;
  sending: boolean;
  settingsOpen: boolean;
  inspectorOpen: boolean;
  inspectorTab: InspectorTab;
  searchHits: SearchHit[] | null;
  toast: ToastState | null;

  init: () => Promise<void>;
  openSession: (sessionId: string) => Promise<void>;
  reloadActive: (sessionId: string) => Promise<void>;
  startDraft: () => void;
  sendMessage: (content: string) => Promise<void>;
  removeSession: (sessionId: string) => Promise<void>;
  renameSession: (sessionId: string, title: string) => Promise<void>;
  respondApproval: (approvalId: string, allow: boolean) => Promise<void>;
  saveSettings: (input: SettingsInput) => Promise<void>;
  updateWorkspace: (path: string) => Promise<string>;
  setSearchHits: (hits: SearchHit[] | null) => void;
  handleEvent: (event: AgentEvent) => void;
  openSettings: () => void;
  closeSettings: () => void;
  setInspectorOpen: (open: boolean) => void;
  setInspectorTab: (tab: InspectorTab) => void;
  showToast: (message: string, tone?: "info" | "error") => void;
  clearToast: () => void;
}

function sortSessions(sessions: Session[]): Session[] {
  return [...sessions].sort((a, b) => {
    const byUpdated = b.updatedAt.localeCompare(a.updatedAt);
    if (byUpdated !== 0) return byUpdated;
    return b.createdAt.localeCompare(a.createdAt);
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

const EMPTY_VIEW = {
  messages: [] as Message[],
  tasks: [] as Task[],
  artifacts: [] as Artifact[],
  audit: [] as AuditEntry[],
};

let toastCounter = 0;

export const useAppStore = create<AppStore>((set, get) => ({
  ready: false,
  initError: null,
  bootstrap: null,
  sessions: [],
  activeSessionId: null,
  ...EMPTY_VIEW,
  streaming: {},
  approvals: [],
  loadingSession: false,
  sending: false,
  settingsOpen: false,
  inspectorOpen: true,
  inspectorTab: "tasks",
  searchHits: null,
  toast: null,

  init: async () => {
    try {
      const [bootstrap, sessions] = await Promise.all([api.getBootstrap(), api.listSessions()]);
      set({ bootstrap, sessions: sortSessions(sessions), ready: true, initError: null });
      if (sessions.length > 0) {
        await get().openSession(sortSessions(sessions)[0].id);
      }
    } catch (error) {
      set({ ready: true, initError: errorMessage(error) });
    }
  },

  openSession: async (sessionId) => {
    set({
      activeSessionId: sessionId,
      ...EMPTY_VIEW,
      loadingSession: true,
      searchHits: null,
    });
    try {
      const detail = await api.openSession(sessionId);
      if (get().activeSessionId !== sessionId) return;
      const current = get();
      set({
        sessions: upsertSession(current.sessions, detail.session),
        messages: mergeLoadedMessages(detail.messages, current.messages),
        tasks: mergeLiveTasks(detail.tasks, current.tasks),
        artifacts: detail.artifacts.length > 0 ? detail.artifacts : current.artifacts,
        audit: detail.audit.length > 0 ? detail.audit : current.audit,
        loadingSession: false,
      });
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
      set({
        sessions: upsertSession(current.sessions, detail.session),
        messages: mergeLoadedMessages(detail.messages, current.messages),
        tasks: [...detail.tasks, ...extraTasks],
        artifacts: [...detail.artifacts, ...extraArtifacts].sort((a, b) =>
          b.createdAt.localeCompare(a.createdAt),
        ),
        audit: detail.audit,
      });
    } catch {
      // A failed refresh should not interrupt the user; the next open will resync.
    }
  },

  startDraft: () => {
    set({ activeSessionId: null, ...EMPTY_VIEW, loadingSession: false, searchHits: null });
  },

  sendMessage: async (content) => {
    const trimmed = content.trim();
    const before = get();
    if (!trimmed || before.sending) return;
    if (!before.bootstrap?.settings.configured) {
      set({ settingsOpen: true });
      before.showToast("请先在设置中填写模型名称", "info");
      return;
    }
    set({ sending: true });
    try {
      let sessionId = before.activeSessionId;
      if (!sessionId) {
        const session = await api.createSession();
        set({
          activeSessionId: session.id,
          sessions: sortSessions([...get().sessions.filter((item) => item.id !== session.id), session]),
          ...EMPTY_VIEW,
        });
        sessionId = session.id;
      }
      const result = await api.sendMessage(sessionId, trimmed);
      const current = get();
      const sessions = upsertSession(current.sessions, result.session);
      if (current.activeSessionId === sessionId) {
        set({
          sessions,
          messages: upsertMessage(current.messages, result.message),
          tasks: upsertTask(current.tasks, result.task),
        });
      } else {
        set({ sessions });
      }
    } catch (error) {
      const message = errorMessage(error);
      get().showToast(message, "error");
      if (message.includes("尚未配置模型")) set({ settingsOpen: true });
    } finally {
      set({ sending: false });
    }
  },

  removeSession: async (sessionId) => {
    try {
      await api.deleteSession(sessionId);
      const remaining = get().sessions.filter((item) => item.id !== sessionId);
      set({ sessions: remaining });
      if (get().activeSessionId === sessionId) {
        set({ activeSessionId: null, ...EMPTY_VIEW });
        if (remaining.length > 0) {
          await get().openSession(remaining[0].id);
        }
      }
    } catch (error) {
      get().showToast(errorMessage(error), "error");
    }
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

  respondApproval: async (approvalId, allow) => {
    try {
      await api.respondApproval(approvalId, allow);
    } catch (error) {
      set({ approvals: get().approvals.filter((item) => item.approvalId !== approvalId) });
      get().showToast(errorMessage(error), "error");
    }
  },

  saveSettings: async (input) => {
    const settings = await api.saveSettings(input);
    const bootstrap = get().bootstrap;
    if (bootstrap) {
      set({ bootstrap: { ...bootstrap, settings }, settingsOpen: false });
    }
    get().showToast("设置已保存", "info");
  },

  updateWorkspace: async (path) => {
    const workspace = await api.setWorkspace(path);
    const bootstrap = get().bootstrap;
    if (bootstrap) {
      set({ bootstrap: { ...bootstrap, workspace } });
    }
    return workspace;
  },

  setSearchHits: (hits) => set({ searchHits: hits }),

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
        set({
          messages: upsertMessage(state.messages, event.message),
          streaming,
        });
        break;
      }
      case "assistantDelta": {
        const current = state.streaming[event.sessionId];
        const content =
          current && current.messageId === event.messageId ? current.content + event.delta : event.delta;
        set({
          streaming: {
            ...state.streaming,
            [event.sessionId]: { taskId: event.taskId, messageId: event.messageId, content },
          },
        });
        break;
      }
      case "taskUpdated": {
        const task = event.task;
        const streaming = { ...state.streaming };
        if (!isTaskActive(task)) {
          const current = streaming[task.sessionId];
          if (current && current.taskId === task.id) delete streaming[task.sessionId];
        }
        if (task.sessionId === state.activeSessionId) {
          set({ tasks: upsertTask(state.tasks, task), streaming });
        } else {
          set({ streaming });
        }
        break;
      }
      case "approvalRequested": {
        if (state.approvals.some((item) => item.approvalId === event.approvalId)) break;
        const request: ApprovalRequest = {
          approvalId: event.approvalId,
          sessionId: event.sessionId,
          taskId: event.taskId,
          stepId: event.stepId,
          command: event.command,
          cwd: event.cwd,
          reason: event.reason,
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
      case "runFinished": {
        const streaming = { ...state.streaming };
        const current = streaming[event.sessionId];
        if (current && current.taskId === event.taskId) delete streaming[event.sessionId];
        set({
          streaming,
          approvals: state.approvals.filter((item) => item.taskId !== event.taskId),
        });
        if (state.activeSessionId === event.sessionId) {
          void get().reloadActive(event.sessionId);
        }
        break;
      }
      default:
        break;
    }
  },

  openSettings: () => set({ settingsOpen: true }),
  closeSettings: () => set({ settingsOpen: false }),
  setInspectorOpen: (open) => set({ inspectorOpen: open }),
  setInspectorTab: (tab) => set({ inspectorTab: tab }),

  showToast: (message, tone = "info") => {
    const id = ++toastCounter;
    set({ toast: { id, message, tone } });
    window.setTimeout(() => {
      if (get().toast?.id === id) set({ toast: null });
    }, 4200);
  },
  clearToast: () => set({ toast: null }),
}));
