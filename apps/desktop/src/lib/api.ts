import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentEvent,
  Artifact,
  AuditEntry,
  Bootstrap,
  PublicSettings,
  SearchHit,
  SendMessageResult,
  Session,
  SessionDetail,
  SettingsInput,
  Task,
} from "./types";

export const api = {
  getBootstrap: () => invoke<Bootstrap>("get_bootstrap"),
  listSessions: () => invoke<Session[]>("list_sessions"),
  createSession: (title?: string) =>
    invoke<Session>("create_session", { title: title ?? null }),
  openSession: (sessionId: string) =>
    invoke<SessionDetail>("open_session", { sessionId }),
  renameSession: (sessionId: string, title: string) =>
    invoke<Session>("rename_session", { sessionId, title }),
  deleteSession: (sessionId: string) =>
    invoke<void>("delete_session", { sessionId }),
  sendMessage: (sessionId: string, content: string) =>
    invoke<SendMessageResult>("send_message", { sessionId, content }),
  respondApproval: (approvalId: string, allow: boolean) =>
    invoke<void>("respond_approval", { approvalId, allow }),
  saveSettings: (input: SettingsInput) =>
    invoke<PublicSettings>("save_settings", { input }),
  setWorkspace: (path: string) =>
    invoke<string>("set_workspace", { path }),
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
  listenAgentEvents: (handler: (event: AgentEvent) => void): Promise<UnlistenFn> =>
    listen<AgentEvent>("agent-event", (event) => handler(event.payload)),
};
