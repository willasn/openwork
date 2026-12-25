import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { useAppStore } from "../store/useAppStore";
import { ApprovalDialog } from "./ApprovalDialog";
import { ChatView } from "./ChatView";
import { CreateWorkspaceDialog } from "./CreateWorkspaceDialog";
import { DiffReviewDialog } from "./DiffReviewDialog";
import { RightSidebar } from "./RightSidebar";
import { SettingsDialog } from "./SettingsDialog";
import { SyncNotice } from "./SyncNotice";
import { TerminalPanel } from "./TerminalPanel";
import { TitleBar } from "./TitleBar";
import { Toast } from "./Toast";
import { WorkspaceSessionSidebar } from "./WorkspaceSessionSidebar";

export function WorkspaceWindow() {
  const [rightPanelWidth, setRightPanelWidth] = useState(360);
  const [rightPanelMaximized, setRightPanelMaximized] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const rightPanelOpen = useAppStore((state) => state.rightPanelOpen);
  const bottomTerminalOpen = useAppStore((state) => state.bottomTerminalOpen);
  const settingsOpen = useAppStore((state) => state.settingsOpen);
  const workspaceDialogOpen = useAppStore((state) => state.workspaceDialogOpen);
  const activeWorkspaceId = useAppStore(
    (state) => state.bootstrap?.activeWorkspaceId ?? null,
  );
  const activeSessionId = useAppStore((state) => state.activeSessionId);

  useEffect(() => {
    if (!rightPanelOpen) setRightPanelMaximized(false);
  }, [rightPanelOpen]);

  const trackPanelHandle = (event: ReactPointerEvent<HTMLDivElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    const y = Math.min(rect.height - 12, Math.max(12, event.clientY - rect.top));
    event.currentTarget.style.setProperty("--sep-y", `${y}px`);
  };

  const beginResize = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const root = rootRef.current;
    if (!root) return;

    event.preventDefault();
    const handle = event.currentTarget;
    const pointerId = event.pointerId;
    const startX = event.clientX;
    const startWidth = rightPanelWidth;
    let latest = startWidth;
    let frame = 0;

    try {
      handle.setPointerCapture(pointerId);
    } catch {
      // pointer capture is best-effort
    }
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";

    const apply = () => {
      frame = 0;
      root.style.setProperty("--right-panel-width", `${latest}px`);
    };
    const onPointerMove = (moveEvent: PointerEvent) => {
      if (moveEvent.pointerId !== pointerId) return;
      latest = Math.min(760, Math.max(300, startWidth + (startX - moveEvent.clientX)));
      if (!frame) frame = window.requestAnimationFrame(apply);
    };
    const finish = (upEvent?: PointerEvent) => {
      if (upEvent && upEvent.pointerId !== pointerId) return;
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
      if (frame) {
        window.cancelAnimationFrame(frame);
        frame = 0;
      }
      apply();
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      try {
        handle.releasePointerCapture(pointerId);
      } catch {
        // ignore if capture was already released
      }
      setRightPanelWidth(latest);
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
  };

  return (
    <div
      ref={rootRef}
      style={{ "--right-panel-width": `${rightPanelWidth}px` } as CSSProperties}
      className="relative flex h-screen w-screen flex-col overflow-hidden bg-canvas text-ink"
    >
      <TitleBar />
      <div className="relative flex min-h-0 flex-1">
      <WorkspaceSessionSidebar />
      <div data-tauri-drag-region className="flex min-w-0 flex-1 px-[10px] pb-[10px]">
        {!rightPanelMaximized && (
          <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-[10px]">
            <ChatView />
            {bottomTerminalOpen && (
              <div className="flex h-[300px] min-h-0 shrink-0 flex-col overflow-hidden rounded-[16px] bg-surface ring-1 ring-line/70">
                <TerminalPanel
                  workspaceId={activeWorkspaceId}
                  sessionId={activeSessionId}
                />
              </div>
            )}
          </div>
        )}
        {rightPanelOpen && !rightPanelMaximized && (
          <div
            role="separator"
            aria-orientation="vertical"
            aria-label="调整右侧栏宽度"
            onPointerDown={beginResize}
            onPointerMove={trackPanelHandle}
            className="group relative z-20 -mx-[5px] w-2.5 shrink-0 cursor-col-resize touch-none select-none"
          >
            <div className="pointer-events-none absolute inset-y-0 left-1/2 w-px -translate-x-1/2 bg-line-strong/70" />
            <div
              style={{
                top: "var(--sep-y, 50%)",
                background:
                  "linear-gradient(to bottom, transparent, rgba(63,109,246,0.14) 28%, rgba(63,109,246,0.85) 50%, rgba(63,109,246,0.14) 72%, transparent)",
              }}
              className="pointer-events-none absolute left-1/2 h-[360px] w-px -translate-x-1/2 -translate-y-1/2 opacity-0 transition-opacity duration-200 group-hover:opacity-100 group-active:opacity-100"
            />
            <div
              style={{ top: "var(--sep-y, 50%)" }}
              className="pointer-events-none absolute left-1/2 flex -translate-x-1/2 -translate-y-1/2 flex-col gap-[3px] opacity-0 transition-opacity duration-150 group-hover:opacity-100 group-active:opacity-100"
            >
              <span className="h-[1.5px] w-2.5 rounded-full bg-brand/60" />
              <span className="h-[1.5px] w-2.5 rounded-full bg-brand/60" />
              <span className="h-[1.5px] w-2.5 rounded-full bg-brand/60" />
            </div>
          </div>
        )}
        <RightSidebar
          maximized={rightPanelMaximized}
          onToggleMaximize={() => setRightPanelMaximized((value) => !value)}
        />
      </div>
      </div>
      {settingsOpen && <SettingsDialog />}
      {workspaceDialogOpen && <CreateWorkspaceDialog />}
      <ApprovalDialog />
      <DiffReviewDialog />
      <Toast />
      <SyncNotice />
    </div>
  );
}
