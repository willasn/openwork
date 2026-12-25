import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { AlertTriangle, Loader2, RefreshCw } from "lucide-react";
import { api } from "./lib/api";
import { applyTheme, getStoredTheme, watchSystemTheme } from "./lib/theme";
import { getWindowMode } from "./lib/windowMode";
import { useAppStore } from "./store/useAppStore";
import { ApprovalDialog } from "./components/ApprovalDialog";
import { ChatView } from "./components/ChatView";
import { CreateWorkspaceDialog } from "./components/CreateWorkspaceDialog";
import { LogoMark } from "./components/Brand";
import { RightSidebar } from "./components/RightSidebar";
import { SearchDialog } from "./components/SearchDialog";
import { SettingsDialog } from "./components/SettingsDialog";
import { Sidebar } from "./components/Sidebar";
import { TitleBar } from "./components/TitleBar";
import { TerminalPanel } from "./components/TerminalPanel";
import { MemoBoard } from "./components/MemoBoard";
import { Toast } from "./components/Toast";
import { SyncNotice } from "./components/SyncNotice";
import { BotLegionView } from "./components/BotLegionView";
import { DiffReviewDialog } from "./components/DiffReviewDialog";
import { WorkspaceWindow } from "./components/WorkspaceWindow";

const WINDOW_MODE = getWindowMode();

function BootScreen() {
  return (
    <div className="flex h-screen w-screen flex-col items-center justify-center gap-4 bg-canvas">
      <LogoMark size={44} />
      <div className="text-center">
        <div className="text-[15px] font-semibold tracking-[-0.01em] text-ink">OpenWork</div>
        <div className="mt-1.5 flex items-center justify-center gap-2 text-[12px] text-muted">
          <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
          正在准备本地工作台…
        </div>
      </div>
    </div>
  );
}

function BootError({ message }: { message: string }) {
  return (
    <div className="flex h-screen w-screen items-center justify-center bg-canvas px-8">
      <div className="w-full max-w-[460px] rounded-2xl border border-line bg-surface p-6 shadow-[0_24px_60px_-40px_rgba(15,23,42,0.55)]">
        <div className="flex items-center gap-2.5">
          <span className="flex size-9 items-center justify-center rounded-xl bg-danger-soft text-danger">
            <AlertTriangle className="size-4.5" strokeWidth={1.9} />
          </span>
          <div>
            <div className="text-[14px] font-semibold text-ink">工作台启动失败</div>
            <div className="text-[11.5px] text-muted">本地服务初始化时遇到了问题</div>
          </div>
        </div>
        <p className="mt-4 whitespace-pre-wrap break-words rounded-xl bg-canvas px-3.5 py-3 font-mono text-[11.5px] leading-[1.7] text-ink-soft">
          {message}
        </p>
        <button
          type="button"
          onClick={() => {
            useAppStore.setState({ ready: false, initError: null });
            void useAppStore
              .getState()
              .init(
                WINDOW_MODE.kind === "workspace"
                  ? { workspaceId: WINDOW_MODE.workspaceId }
                  : undefined,
              );
          }}
          className="mt-4 inline-flex items-center gap-2 rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white transition hover:bg-brand-strong"
        >
          <RefreshCw className="size-3.5" strokeWidth={2} />
          重试
        </button>
      </div>
    </div>
  );
}

export default function App() {
  const ready = useAppStore((state) => state.ready);
  const initError = useAppStore((state) => state.initError);
  const settingsOpen = useAppStore((state) => state.settingsOpen);
  const workspaceDialogOpen = useAppStore((state) => state.workspaceDialogOpen);
  const rightPanelOpen = useAppStore((state) => state.rightPanelOpen);
  const bottomTerminalOpen = useAppStore((state) => state.bottomTerminalOpen);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const contextWorkspaceId = useAppStore((state) =>
    state.activeSessionId === null
      ? state.draftWorkspaceId
      : (state.sessions.find((session) => session.id === state.activeSessionId)?.workspaceId ??
        null),
  );
  const theme = useAppStore((state) => state.bootstrap?.settings.theme ?? null);
  const botsOpen = useAppStore((state) => state.botsOpen);
  const [sidebarWidth, setSidebarWidth] = useState(268);
  const [searchOpen, setSearchOpen] = useState(false);
  const [rightPanelWidth, setRightPanelWidth] = useState(360);
  const [rightPanelMaximized, setRightPanelMaximized] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [resizing, setResizing] = useState<"sidebar" | "panel" | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);

  const trackPanelHandle = (event: ReactPointerEvent<HTMLDivElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    const y = Math.min(rect.height - 12, Math.max(12, event.clientY - rect.top));
    event.currentTarget.style.setProperty("--sep-y", `${y}px`);
  };

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    let unlistenAutoSync: (() => void) | undefined;
    let unlistenConfigUpdated: (() => void) | undefined;
    let unlistenNotificationOpen: (() => void) | undefined;
    let unlistenBotUpdated: (() => void) | undefined;
    api
      .listenAgentEvents((event) => useAppStore.getState().handleEvent(event))
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch((error) => {
        console.error("failed to subscribe to agent events", error);
      });
    api
      .listenGitAutoSync((event) => {
        useAppStore.getState().showSyncNotice(event.message, event.ok ? "info" : "error");
      })
      .then((stop) => {
        if (disposed) stop();
        else unlistenAutoSync = stop;
      })
      .catch((error) => {
        console.error("failed to subscribe to auto sync events", error);
      });
    api
      .listenGitConfigUpdated(() => {
        void useAppStore.getState().refreshAfterRemoteConfig();
      })
      .then((stop) => {
        if (disposed) stop();
        else unlistenConfigUpdated = stop;
      })
      .catch((error) => {
        console.error("failed to subscribe to config update events", error);
      });
    api
      .listenNotificationOpen((sessionId) => {
        void useAppStore.getState().openSession(sessionId);
      })
      .then((stop) => {
        if (disposed) stop();
        else unlistenNotificationOpen = stop;
      })
      .catch((error) => {
        console.error("failed to subscribe to notification open events", error);
      });
    api
      .listenBotUpdated(() => {
        void useAppStore.getState().refreshBots();
      })
      .then((stop) => {
        if (disposed) stop();
        else unlistenBotUpdated = stop;
      })
      .catch((error) => {
        console.error("failed to subscribe to bot updates", error);
      });
    void useAppStore
      .getState()
      .init(
        WINDOW_MODE.kind === "workspace"
          ? { workspaceId: WINDOW_MODE.workspaceId }
          : undefined,
      );
    return () => {
      disposed = true;
      unlisten?.();
      unlistenAutoSync?.();
      unlistenConfigUpdated?.();
      unlistenNotificationOpen?.();
      unlistenBotUpdated?.();
    };
  }, []);

  const beginResize = (type: "sidebar" | "panel", event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const root = rootRef.current;
    if (!root) return;

    event.preventDefault();
    const handle = event.currentTarget;
    const pointerId = event.pointerId;
    const startX = event.clientX;
    const startWidth = type === "sidebar" ? sidebarWidth : rightPanelWidth;
    const minWidth = type === "sidebar" ? 220 : 300;
    const maxWidth = type === "sidebar" ? 420 : 760;
    const cssVar = type === "sidebar" ? "--sidebar-width" : "--right-panel-width";
    let latest = startWidth;
    let frame = 0;

    try {
      handle.setPointerCapture(pointerId);
    } catch {
      // pointer capture is best-effort
    }
    setResizing(type);
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";

    const apply = () => {
      frame = 0;
      root.style.setProperty(cssVar, `${latest}px`);
    };
    const onPointerMove = (moveEvent: PointerEvent) => {
      if (moveEvent.pointerId !== pointerId) return;
      const delta = type === "sidebar" ? moveEvent.clientX - startX : startX - moveEvent.clientX;
      latest = Math.min(maxWidth, Math.max(minWidth, startWidth + delta));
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
      setResizing(null);
      if (type === "sidebar") setSidebarWidth(latest);
      else setRightPanelWidth(latest);
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
  };

  useEffect(() => {
    if (!rightPanelOpen) setRightPanelMaximized(false);
  }, [rightPanelOpen]);

  useEffect(() => {
    if (!theme) return;
    const sync = () => {
      const resolved = applyTheme(theme);
      useAppStore.getState().setTerminalTheme(resolved);
    };
    sync();
    if (theme !== "system") return;
    return watchSystemTheme(sync);
  }, [theme]);

  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key !== "openwork.theme") return;
      const resolved = applyTheme(getStoredTheme());
      useAppStore.getState().setTerminalTheme(resolved);
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const modifier = event.metaKey || event.ctrlKey;
      if (!modifier) return;
      if (event.key.toLowerCase() === "n") {
        event.preventDefault();
        useAppStore.getState().startDraft();
      } else if (event.key === ",") {
        event.preventDefault();
        useAppStore.getState().openSettings();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  if (!ready) return <BootScreen />;
  if (initError) return <BootError message={initError} />;
  if (WINDOW_MODE.kind === "workspace") return <WorkspaceWindow />;

  return (
    <div
      ref={rootRef}
      style={
        {
          "--sidebar-width": `${sidebarWidth}px`,
          "--right-panel-width": `${rightPanelWidth}px`,
        } as CSSProperties
      }
      className="relative flex h-screen w-screen flex-col overflow-hidden bg-canvas text-ink"
    >
      <TitleBar
        showSidebarControls
        sidebarCollapsed={sidebarCollapsed}
        onToggleSidebar={() => setSidebarCollapsed((value) => !value)}
        onHome={() => {
          useAppStore.getState().startDraft();
        }}
      />
      <div className="relative flex min-h-0 flex-1">
      <Sidebar
        collapsed={sidebarCollapsed}
        resizing={resizing === "sidebar"}
        botsOpen={botsOpen}
        onHome={() => {
          useAppStore.getState().startDraft();
        }}
        onToggle={() => setSidebarCollapsed((value) => !value)}
        onOpenSearch={() => setSearchOpen(true)}
        onOpenBots={() => useAppStore.getState().openBotsView()}
        onCloseBots={() => useAppStore.getState().closeBotsView()}
      />
      {!sidebarCollapsed && (
        <div
          role="separator"
          aria-orientation="vertical"
          aria-label="调整左侧栏宽度"
          onPointerDown={(event) => beginResize("sidebar", event)}
          onPointerMove={trackPanelHandle}
          style={{ left: "calc(var(--sidebar-width) + 10px)" }}
          className="group absolute inset-y-0 z-30 w-2.5 -translate-x-1/2 cursor-col-resize touch-none select-none"
        >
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
      <div
        data-tauri-drag-region
        className="flex min-w-0 flex-1 px-[10px] pb-[10px]"
      >
        {botsOpen ? (
          <BotLegionView />
        ) : (
          <>
            {!rightPanelMaximized && (
              <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-[10px]">
                <ChatView />
                {bottomTerminalOpen && (
                  <div className="flex h-[300px] min-h-0 shrink-0 flex-col overflow-hidden rounded-[16px] bg-surface ring-1 ring-line/70">
                    <TerminalPanel
                      workspaceId={contextWorkspaceId}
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
                onPointerDown={(event) => beginResize("panel", event)}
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
          </>
        )}
      </div>
      </div>
      {searchOpen && <SearchDialog onClose={() => setSearchOpen(false)} />}
      {settingsOpen && <SettingsDialog />}
      {workspaceDialogOpen && <CreateWorkspaceDialog />}
      <ApprovalDialog />
      <DiffReviewDialog />
      <MemoBoard />
      <Toast />
      <SyncNotice />
    </div>
  );
}
