import { useEffect, useRef, useState } from "react";
import {
  Activity, Check, FolderOpen, Globe, Maximize2, Minimize2, PackageOpen, PanelRight, Plus, SquareTerminal, X,
} from "lucide-react";
import { cn } from "../lib/utils";
import { useAppStore, type RightPanelTab } from "../store/useAppStore";
import { ArtifactsPanel } from "./ArtifactsPanel";
import { BrowserPanel } from "./BrowserPanel";
import { FilesPanel, type FilesPanelHandle } from "./FilesPanel";
import { ProcessPanel } from "./ProcessPanel";
import { TerminalPanel } from "./TerminalPanel";

const mac = navigator.platform.startsWith("Mac");
const tools = {
  files: { label: "工作区文件", icon: FolderOpen, shortcut: mac ? "⌘ ⌥ E" : "Ctrl Alt E" },
  artifacts: { label: "产物", icon: PackageOpen, shortcut: "" },
  browser: { label: "浏览器", icon: Globe, shortcut: mac ? "⌘ T" : "Ctrl T" },
  terminal: { label: "终端", icon: SquareTerminal, shortcut: mac ? "⌘ ⇧ J" : "Ctrl Shift J" },
  processes: { label: "Agent 进程", icon: Activity, shortcut: "" },
};
const toolIds = Object.keys(tools) as RightPanelTab[];
const iconButton = "flex size-8 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink";

export function RightSidebar({
  maximized,
  onToggleMaximize,
}: {
  maximized: boolean;
  onToggleMaximize: () => void;
}) {
  const open = useAppStore((state) => state.rightPanelOpen);
  const tabs = useAppStore((state) => state.rightPanelTabs);
  const tab = useAppStore((state) => state.rightPanelTab);
  const openTool = useAppStore((state) => state.openRightPanel);
  const closeTool = useAppStore((state) => state.closeRightPanelTab);
  const setOpen = useAppStore((state) => state.setRightPanelOpen);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const activeSessionWorkspaceId = useAppStore(
    (state) =>
      state.sessions.find((session) => session.id === state.activeSessionId)?.workspaceId ?? null,
  );
  const draftWorkspaceId = useAppStore((state) => state.draftWorkspaceId);
  const workspaceId = activeSessionId === null ? draftWorkspaceId : activeSessionWorkspaceId;
  const files = useRef<FilesPanelHandle>(null);
  const menu = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const [menuOpen, setMenuOpen] = useState(false);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || !(mac ? event.metaKey : event.ctrlKey)) return;
      const state = useAppStore.getState();
      if (state.settingsOpen || state.workspaceDialogOpen || state.approvals.length) return;
      let id: RightPanelTab;
      if (event.code === "KeyE" && event.altKey && !event.shiftKey) id = "files";
      else if (event.code === "KeyT" && !event.altKey && !event.shiftKey) id = "browser";
      else if (event.code === "KeyJ" && !event.altKey && event.shiftKey) id = "terminal";
      else return;
      event.preventDefault();
      setMenuOpen(false);
      openTool(id);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [openTool]);

  useEffect(() => {
    if (!menuOpen) return;
    if (!open || !tab) {
      setMenuOpen(false);
      return;
    }
    const outside = (event: PointerEvent) => {
      if (!menu.current?.contains(event.target as Node)) setMenuOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setMenuOpen(false);
      trigger.current?.focus();
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape);
    };
  }, [menuOpen, open, tab]);

  if (!open && !tabs.length) return null;

  return (
    <aside
      aria-label="右侧栏"
      style={maximized ? undefined : { width: "var(--right-panel-width)" }}
      className={cn(
        "@container h-full min-w-0 flex-col overflow-hidden rounded-[16px] bg-surface ring-1 ring-line/70",
        open ? "flex" : "hidden",
        maximized ? "flex-1" : "shrink-0",
      )}
    >
      <header
        data-tauri-drag-region="deep"
        className="relative z-20 flex h-10 shrink-0 items-center gap-0.5 border-b border-line/80 px-2"
      >
        <div className="flex min-w-0 flex-1 items-center gap-1">
          {tabs.map((id) => {
            const { icon: Icon, label } = tools[id];
            const active = id === tab;
            return (
              <div
                key={id}
                className={cn(
                  "flex items-center rounded-lg",
                  active ? "bg-canvas text-ink" : "text-muted hover:bg-canvas hover:text-ink",
                )}
              >
                {active && (
                  <button
                    type="button"
                    aria-label={`关闭${label}标签`}
                    title={`关闭${label}标签`}
                    onClick={() => id === "files" ? files.current?.requestCloseTab() : closeTool(id)}
                    className="flex size-8 items-center justify-center rounded-lg text-muted hover:text-ink"
                  >
                    <X className="size-3.5" />
                  </button>
                )}
                <button
                  type="button"
                  aria-label={label}
                  aria-pressed={active}
                  title={label}
                  onClick={() => openTool(id)}
                  className={cn("flex h-8 items-center justify-center gap-1.5 whitespace-nowrap rounded-lg pr-2 text-[12px] font-medium", !active && "pl-2")}
                >
                  {!active && <Icon className="size-4" strokeWidth={1.8} />}
                  <span
                    className={cn(
                      !active && tabs.length >= 3 && "hidden @[480px]:inline",
                      !active && tabs.length === 2 && "hidden @[330px]:inline",
                    )}
                  >
                    {label}
                  </span>
                </button>
              </div>
            );
          })}
        </div>
        {tab && (
          <div
            ref={menu}
            className="relative"
            onBlur={(event) => {
              if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) {
                setMenuOpen(false);
              }
            }}
          >
            <button
              ref={trigger}
              type="button"
              aria-label="打开工具"
              title="打开工具"
              aria-expanded={menuOpen}
              aria-haspopup="menu"
              onClick={() => setMenuOpen(!menuOpen)}
              className={cn(iconButton, menuOpen && "bg-canvas text-ink")}
            >
              <Plus className="size-5" strokeWidth={1.7} />
            </button>
            {menuOpen && (
              <div role="menu" aria-label="工具" className="absolute right-0 top-full mt-1 w-40 rounded-xl border border-line bg-surface p-1 shadow-[0_6px_18px_rgba(15,23,42,0.09)]">
                {toolIds.map((id) => {
                  const { label, icon: Icon } = tools[id];
                  return (
                    <button
                      key={id}
                      role="menuitem"
                      type="button"
                      onClick={() => {
                        setMenuOpen(false);
                        openTool(id);
                      }}
                      className="flex h-8 w-full items-center gap-2 rounded-lg px-2.5 text-[13px] text-ink-soft hover:bg-canvas"
                    >
                      <Icon className="size-4 text-muted" strokeWidth={1.8} />
                      {label}
                      {tabs.includes(id) && <Check className="ml-auto size-3.5 text-brand" />}
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}
        <button
          type="button"
          aria-label={maximized ? "还原右侧栏" : "放大右侧栏"}
          title={maximized ? "还原" : "放大"}
          aria-pressed={maximized}
          onClick={onToggleMaximize}
          className={iconButton}
        >
          {maximized ? <Minimize2 className="size-4" /> : <Maximize2 className="size-4" />}
        </button>
        <button type="button" aria-label="关闭右侧栏" title="收起右侧栏" onClick={() => setOpen(false)} className={iconButton}>
          <PanelRight className="size-4" />
        </button>
      </header>
      <div className="relative min-h-0 flex-1 overflow-hidden">
        {!tab && (
          <div className="flex h-full flex-col overflow-y-auto bg-[radial-gradient(ellipse_closest-side,rgba(63,109,246,0.09),transparent)] p-3">
            <div className="pointer-events-none absolute inset-0 bg-[radial-gradient(#3f6df624_0.55px,transparent_0.8px)] [background-size:8px_8px] [mask-image:radial-gradient(ellipse_closest-side,black,transparent)]" />
            <div className="relative m-auto flex w-full max-w-[276px] flex-col gap-[9px]">
              {toolIds.map((id) => {
                const { label, icon: Icon, shortcut } = tools[id];
                const title = id === "browser" ? "打开内置浏览器" : `打开${label}`;
                return (
                  <button
                    key={id}
                    type="button"
                    aria-label={title}
                    onClick={() => openTool(id)}
                    className="flex items-center gap-3 rounded-xl border border-line/80 bg-surface px-3 py-[11px] text-left transition hover:border-line-strong hover:shadow-sm"
                  >
                    <span className="grid size-[46px] place-items-center rounded-lg bg-canvas text-muted">
                      <Icon className="size-5" strokeWidth={1.8} />
                    </span>
                    <span className="flex flex-col gap-1 text-[14px] font-semibold">
                      {title}
                      {shortcut && (
                        <kbd className="font-sans text-[12px] font-medium text-muted">{shortcut}</kbd>
                      )}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        )}
        {tabs.includes("files") && (
          <div className={cn("absolute inset-0", tab !== "files" && "hidden")}>
            <FilesPanel active={open && tab === "files"} ref={files} />
          </div>
        )}
        {tabs.includes("artifacts") && (
          <div className={cn("absolute inset-0", tab !== "artifacts" && "hidden")}>
            <ArtifactsPanel active={open && tab === "artifacts"} />
          </div>
        )}
        {tabs.includes("browser") && (
          <div className={cn("absolute inset-0", tab !== "browser" && "hidden")}>
            <BrowserPanel active={open && tab === "browser" && !menuOpen} />
          </div>
        )}
        {tabs.includes("terminal") && (
          <div className={cn("absolute inset-0 flex flex-col", tab !== "terminal" && "hidden")}>
            <TerminalPanel workspaceId={workspaceId} sessionId={activeSessionId} />
          </div>
        )}
        {tabs.includes("processes") && (
          <div className={cn("absolute inset-0 flex flex-col", tab !== "processes" && "hidden")}>
            <ProcessPanel />
          </div>
        )}
      </div>
    </aside>
  );
}
