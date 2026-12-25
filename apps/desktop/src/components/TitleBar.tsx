import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { House } from "lucide-react";
import type { Window } from "@tauri-apps/api/window";
import { cn } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { LogoMark } from "./Brand";
import { detectOs } from "./PlatformIcons";
import { PanelIcon } from "./PanelIcon";
import { TitleEditor } from "./TitleEditor";
import { TopBarActions } from "./TopBarActions";
import { WorkspaceIcon } from "./WorkspaceIcon";

export const HAS_CUSTOM_TITLEBAR = detectOs() === "windows";

function currentWindow(): Window | null {
  try {
    return getCurrentWindow();
  } catch {
    return null;
  }
}

function runWindowAction(action: (window: Window) => Promise<void>) {
  const win = currentWindow();
  if (!win) return;
  void action(win).catch(() => {});
}

export function WindowCaptionButtons() {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!HAS_CUSTOM_TITLEBAR) return;
    const win = currentWindow();
    if (!win) return;
    let alive = true;
    const sync = () => {
      win
        .isMaximized()
        .then((value) => {
          if (alive) setMaximized(value);
        })
        .catch(() => {});
    };
    sync();
    let unlisten: (() => void) | undefined;
    win
      .onResized(() => sync())
      .then((stop) => {
        if (alive) unlisten = stop;
        else stop();
      })
      .catch(() => {});
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);

  return (
    <div className="ml-1 flex h-full items-stretch">
      <button
        type="button"
        aria-label="最小化"
        title="最小化"
        onClick={() => runWindowAction((window) => window.minimize())}
        className="flex w-[46px] items-center justify-center text-ink-soft transition-colors hover:bg-rail-strong"
      >
        <svg viewBox="0 0 10 10" className="size-2.5">
          <path d="M0 5h10" stroke="currentColor" strokeWidth="1" />
        </svg>
      </button>
      <button
        type="button"
        aria-label={maximized ? "还原" : "最大化"}
        title={maximized ? "还原" : "最大化"}
        onClick={() => runWindowAction((window) => window.toggleMaximize())}
        className="flex w-[46px] items-center justify-center text-ink-soft transition-colors hover:bg-rail-strong"
      >
        {maximized ? (
          <svg viewBox="0 0 10 10" className="size-2.5">
            <path
              d="M2.5 2.5V1.5a1 1 0 0 1 1-1h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-1"
              fill="none"
              stroke="currentColor"
              strokeWidth="1"
            />
            <rect
              x="0.5"
              y="2.5"
              width="7"
              height="7"
              rx="1"
              fill="none"
              stroke="currentColor"
              strokeWidth="1"
            />
          </svg>
        ) : (
          <svg viewBox="0 0 10 10" className="size-2.5">
            <rect
              x="0.5"
              y="0.5"
              width="9"
              height="9"
              rx="1.5"
              fill="none"
              stroke="currentColor"
              strokeWidth="1"
            />
          </svg>
        )}
      </button>
      <button
        type="button"
        aria-label="关闭"
        title="关闭"
        onClick={() => runWindowAction((window) => window.close())}
        className="flex w-[46px] items-center justify-center text-ink-soft transition-colors hover:bg-[#c42b1c] hover:text-white"
      >
        <svg viewBox="0 0 10 10" className="size-2.5">
          <path d="M1 1l8 8M9 1 1 9" stroke="currentColor" strokeWidth="1" />
        </svg>
      </button>
    </div>
  );
}

export function TitleBar({
  showSidebarControls = false,
  sidebarCollapsed = false,
  onToggleSidebar,
  onHome,
}: {
  showSidebarControls?: boolean;
  sidebarCollapsed?: boolean;
  onToggleSidebar?: () => void;
  onHome?: () => void;
}) {
  const botsOpen = useAppStore((state) => state.botsOpen);
  const sessions = useAppStore((state) => state.sessions);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const bots = useAppStore((state) => state.bots);
  const openBotsView = useAppStore((state) => state.openBotsView);

  if (!HAS_CUSTOM_TITLEBAR) return null;

  const activeSession = sessions.find((session) => session.id === activeSessionId) ?? null;
  const activeBot = activeSession?.botId
    ? (bots.find((item) => item.bot.id === activeSession.botId)?.bot ?? null)
    : null;

  const iconButton =
    "flex size-7 shrink-0 items-center justify-center rounded-[7px] text-muted transition hover:bg-rail-strong hover:text-ink";

  return (
    <header
      data-tauri-drag-region="deep"
      className="relative z-30 flex h-9 shrink-0 select-none items-center gap-1.5 pl-2.5"
    >
      <LogoMark size={16} className="rounded-[4px]" />
      <span className="whitespace-nowrap text-[12px] font-medium text-muted">OpenWork</span>
      {showSidebarControls && (
        <>
          <span className="mx-1 h-3.5 w-px shrink-0 bg-line-strong" />
          <button
            type="button"
            onClick={onToggleSidebar}
            aria-label={sidebarCollapsed ? "展开侧边栏" : "收起侧边栏"}
            title={sidebarCollapsed ? "展开侧边栏" : "收起侧边栏"}
            className={iconButton}
          >
            <PanelIcon side="left" className="size-[15px]" />
          </button>
          <button
            type="button"
            onClick={onHome}
            aria-label="主页"
            title={botsOpen ? "返回主页" : "主页"}
            aria-current={botsOpen ? "page" : undefined}
            className={cn(iconButton, botsOpen && "bg-rail-strong text-ink")}
          >
            <House className="size-[15px]" strokeWidth={1.8} />
          </button>
        </>
      )}
      <span className="mx-1 h-3.5 w-px shrink-0 bg-line-strong" />
      <div className="flex min-w-0 items-center gap-2.5">
        {activeBot && (
          <button
            type="button"
            onClick={() => openBotsView(activeBot.id)}
            aria-label="回到机器人"
            title="回到机器人"
            className="flex shrink-0 items-center gap-1.5 rounded-lg border border-line bg-surface px-2 py-1 text-[11.5px] font-medium text-ink-soft transition hover:bg-canvas hover:text-ink"
          >
            <WorkspaceIcon
              icon={activeBot.icon}
              color={activeBot.color}
              className="size-3.5"
              strokeWidth={1.9}
            />
            <span className="max-w-[110px] truncate">{activeBot.name}</span>
          </button>
        )}
        <TitleEditor session={activeSession} dense />
      </div>
      <div className="min-w-0 flex-1" />
      <TopBarActions dense />
      <WindowCaptionButtons />
    </header>
  );
}
