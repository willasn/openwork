import { useMemo } from "react";
import { Plus } from "lucide-react";
import { useScrollFade } from "../lib/useScrollFade";
import { cn } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { SessionRow, sessionActivity } from "./Sidebar";
import { WorkspaceIcon } from "./WorkspaceIcon";

const mac = navigator.platform.startsWith("Mac");

export function WorkspaceSessionSidebar() {
  const workspaceId = useAppStore((state) => state.windowWorkspaceId);
  const bootstrap = useAppStore((state) => state.bootstrap);
  const sessions = useAppStore((state) => state.sessions);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const runningTasks = useAppStore((state) => state.runningTasks);
  const approvals = useAppStore((state) => state.approvals);
  const openSession = useAppStore((state) => state.openSession);
  const removeSession = useAppStore((state) => state.removeSession);
  const startDraftInWorkspace = useAppStore((state) => state.startDraftInWorkspace);
  const { scrollRef, fadeRef } = useScrollFade<HTMLDivElement>();

  const workspace = bootstrap?.workspaces.find((item) => item.id === workspaceId) ?? null;
  const workspaceSessions = useMemo(
    () =>
      workspaceId
        ? sessions.filter((session) => session.workspaceId === workspaceId && !session.botId)
        : [],
    [sessions, workspaceId],
  );

  if (!workspace) return <aside className="w-[240px] shrink-0" />;

  return (
    <aside className="relative flex h-full w-[240px] shrink-0 flex-col overflow-hidden">
      <div
        data-tauri-drag-region
        className={cn("flex h-10 shrink-0 items-center gap-2 pr-4", mac ? "pl-[76px]" : "pl-4")}
      >
        <WorkspaceIcon
          icon={workspace.icon}
          color={workspace.color}
          className="size-4 shrink-0"
        />
        <span
          title={workspace.folders.join("\n")}
          className="min-w-0 flex-1 truncate text-[13px] font-semibold text-ink"
        >
          {workspace.name}
        </span>
        <button
          type="button"
          onClick={() => void startDraftInWorkspace(workspace.id)}
          aria-label="新建会话"
          title="新建会话"
          className="flex size-7 shrink-0 items-center justify-center rounded-lg text-faint transition hover:bg-surface/70 hover:text-ink"
        >
          <Plus className="size-3.5" strokeWidth={2} />
        </button>
      </div>

      <div ref={fadeRef} className="relative min-h-0 flex-1">
        <div ref={scrollRef} className="scroll-thin h-full overflow-y-auto px-3 pb-3 pt-1">
          <div className="space-y-0.5">
            {workspaceSessions.map((session) => (
              <SessionRow
                key={session.id}
                session={session}
                active={session.id === activeSessionId}
                activity={sessionActivity(session.id, runningTasks, approvals)}
                onOpen={() => void openSession(session.id)}
                onDelete={() => void removeSession(session.id)}
              />
            ))}
          </div>
          {workspaceSessions.length === 0 && (
            <div className="px-3 pt-6 text-center text-[12px] text-faint">还没有会话</div>
          )}
        </div>
        <div aria-hidden="true" className="scroll-fade-top" />
        <div aria-hidden="true" className="scroll-fade-bottom" />
      </div>
    </aside>
  );
}
