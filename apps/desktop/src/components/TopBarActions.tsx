import { cn } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { ExportMenu } from "./ExportMenu";
import { PanelIcon } from "./PanelIcon";
import { WorkspaceOpenMenu } from "./WorkspaceOpenMenu";

export function TopBarActions({ dense = false }: { dense?: boolean }) {
  const bootstrap = useAppStore((state) => state.bootstrap);
  const sessions = useAppStore((state) => state.sessions);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const draftWorkspaceId = useAppStore((state) => state.draftWorkspaceId);
  const rightPanelOpen = useAppStore((state) => state.rightPanelOpen);
  const setRightPanelOpen = useAppStore((state) => state.setRightPanelOpen);
  const bottomTerminalOpen = useAppStore((state) => state.bottomTerminalOpen);
  const toggleBottomTerminal = useAppStore((state) => state.toggleBottomTerminal);
  const pendingApprovals = useAppStore((state) => state.approvals.length);

  const activeSession = sessions.find((session) => session.id === activeSessionId) ?? null;
  const contextWorkspaceId =
    activeSessionId === null ? draftWorkspaceId : (activeSession?.workspaceId ?? null);
  const contextWorkspace =
    bootstrap?.workspaces.find((workspace) => workspace.id === contextWorkspaceId) ?? null;

  const iconButton = cn(
    "flex shrink-0 items-center justify-center transition",
    dense
      ? "size-7 rounded-[7px] hover:bg-rail-strong"
      : "size-8 rounded-lg hover:bg-canvas",
  );

  return (
    <div className="flex shrink-0 items-center gap-1.5">
      <WorkspaceOpenMenu workspace={contextWorkspace} />
      <ExportMenu dense={dense} />
      <button
        type="button"
        onClick={toggleBottomTerminal}
        aria-label={bottomTerminalOpen ? "收起底部终端" : "打开底部终端"}
        title={bottomTerminalOpen ? "收起底部终端" : "打开底部终端"}
        className={cn(
          iconButton,
          bottomTerminalOpen
            ? "bg-surface text-ink shadow-[0_1px_2px_rgba(15,23,42,0.06)] ring-1 ring-line"
            : "text-muted hover:text-ink",
        )}
      >
        <PanelIcon side="bottom" />
      </button>
      <button
        type="button"
        onClick={() => setRightPanelOpen(!rightPanelOpen)}
        aria-label={rightPanelOpen ? "收起右侧栏" : "打开右侧栏"}
        title={rightPanelOpen ? "收起右侧栏" : "打开右侧栏"}
        className={cn(
          iconButton,
          "relative",
          rightPanelOpen
            ? "bg-surface text-ink shadow-[0_1px_2px_rgba(15,23,42,0.06)] ring-1 ring-line"
            : "text-muted hover:text-ink",
        )}
      >
        <PanelIcon side="right" />
        {pendingApprovals > 0 && (
          <span className="absolute -right-0.5 -top-0.5 flex min-w-4 items-center justify-center rounded-full bg-amber px-1 py-px text-[9.5px] font-semibold leading-3.5 text-canvas">
            {pendingApprovals}
          </span>
        )}
      </button>
    </div>
  );
}
