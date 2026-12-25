import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentType,
  type CSSProperties,
} from "react";
import {
  AppWindow,
  Bot,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  Ellipsis,
  FolderKanban,
  FolderPlus,
  FolderClock,
  House,
  Pencil,
  Pin,
  Plus,
  Search,
  Settings,
  Trash2,
} from "lucide-react";
import type { ApprovalRequest, RunningTaskInfo, Session, Workspace } from "../lib/types";
import { useScrollFade } from "../lib/useScrollFade";
import { cn, formatRunClock } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { BalanceWidget } from "./BalanceWidget";
import { Modal } from "./Modal";
import { PanelIcon } from "./PanelIcon";
import { HAS_CUSTOM_TITLEBAR } from "./TitleBar";
import { WorkspaceIcon } from "./WorkspaceIcon";

interface RowMenuItem {
  label: string;
  icon: ComponentType<{ className?: string; strokeWidth?: number }>;
  onSelect: () => void;
  danger?: boolean;
}

function RowMenu({ label, items }: { label: string; items: RowMenuItem[] }) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ top: number; right: number } | null>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const toggle = () => {
    if (open) {
      setOpen(false);
      return;
    }
    const rect = buttonRef.current?.getBoundingClientRect();
    if (!rect) return;
    const menuHeight = items.length * 32 + 12;
    const openUp = rect.bottom + menuHeight + 8 > window.innerHeight;
    setPos({
      top: openUp ? Math.max(8, rect.top - menuHeight - 4) : rect.bottom + 4,
      right: Math.max(8, window.innerWidth - rect.right),
    });
    setOpen(true);
  };

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node;
      if (!buttonRef.current?.contains(target) && !menuRef.current?.contains(target)) {
        setOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    const close = () => setOpen(false);
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    window.addEventListener("resize", close);
    window.addEventListener("scroll", close, true);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", close, true);
    };
  }, [open]);

  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={toggle}
        className={cn(
          "rounded-lg p-1.5 text-faint transition hover:bg-canvas hover:text-ink",
          open && "bg-canvas text-ink",
        )}
      >
        <Ellipsis className="size-3.5" />
      </button>
      {open && pos && (
        <div
          ref={menuRef}
          role="menu"
          aria-label={label}
          style={{ top: pos.top, right: pos.right }}
          className="fixed z-50 w-[148px] rounded-xl border border-line bg-surface p-1 shadow-[0_18px_40px_-20px_rgba(15,23,42,0.5)]"
        >
          {items.map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.label}
                type="button"
                role="menuitem"
                onClick={() => {
                  setOpen(false);
                  item.onSelect();
                }}
                className={cn(
                  "flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] font-medium transition",
                  item.danger
                    ? "text-danger hover:bg-danger-soft"
                    : "text-ink-soft hover:bg-canvas hover:text-ink",
                )}
              >
                <Icon className="size-3.5 shrink-0" strokeWidth={1.8} />
                {item.label}
              </button>
            );
          })}
        </div>
      )}
    </>
  );
}

export type SessionActivity =
  | { kind: "running"; startedAt: number }
  | { kind: "waiting" }
  | { kind: "blocked" };

export function sessionActivity(
  sessionId: string,
  runningTasks: Record<string, RunningTaskInfo>,
  approvals: ApprovalRequest[],
): SessionActivity | null {
  if (approvals.some((item) => item.sessionId === sessionId)) return { kind: "waiting" };
  const task = runningTasks[sessionId];
  if (!task) return null;
  if (task.status === "waiting_approval") return { kind: "blocked" };
  return { kind: "running", startedAt: task.startedAt };
}

function useRunClock(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [active]);
  return now;
}

export function SessionActivityIndicator({ activity }: { activity: SessionActivity }) {
  const now = useRunClock(activity.kind === "running");
  if (activity.kind === "running") {
    const elapsed = formatRunClock(now - activity.startedAt);
    return (
      <span
        role="status"
        aria-label={`正在执行，已用时 ${elapsed}`}
        title={`正在执行 · ${elapsed}`}
        className="whitespace-nowrap text-[11px] font-medium tabular-nums text-muted"
      >
        {elapsed}
      </span>
    );
  }
  const waiting = activity.kind === "waiting";
  return (
    <span
      role="status"
      aria-label={waiting ? "等待你确认" : "任务已阻塞"}
      title={waiting ? "等待你确认" : "任务已阻塞"}
      className="flex items-center gap-1 whitespace-nowrap text-[11px] font-medium text-amber"
    >
      <span className="size-1.5 rounded-full bg-amber" aria-hidden="true" />
      {waiting ? "待确认" : "阻塞"}
    </span>
  );
}

export function SessionRow({
  session,
  active,
  activity,
  onOpen,
  onDelete,
}: {
  session: Session;
  active: boolean;
  activity: SessionActivity | null;
  onOpen: () => void;
  onDelete: () => void;
}) {
  const renameSession = useAppStore((state) => state.renameSession);
  const pinSession = useAppStore((state) => state.pinSession);
  const [confirming, setConfirming] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [draftTitle, setDraftTitle] = useState(session.title);
  const cancelRenameRef = useRef(false);

  const startRename = () => {
    setDraftTitle(session.title);
    cancelRenameRef.current = false;
    setRenaming(true);
  };

  const commitRename = () => {
    setRenaming(false);
    const next = draftTitle.trim();
    if (next && next !== session.title) void renameSession(session.id, next);
  };

  if (confirming) {
    return (
      <div className="flex items-center justify-between gap-2 rounded-lg bg-surface px-2 py-1.5 ring-1 ring-line">
        <span className="truncate text-[12px] text-ink-soft">删除这个任务？</span>
        <div className="flex shrink-0 items-center gap-1">
          <button
            type="button"
            onClick={() => setConfirming(false)}
            className="rounded-lg px-2 py-1 text-[11.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink"
          >
            取消
          </button>
          <button
            type="button"
            onClick={() => {
              setConfirming(false);
              onDelete();
            }}
            className="rounded-lg bg-danger px-2 py-1 text-[11.5px] font-medium text-white transition hover:brightness-95"
          >
            删除
          </button>
        </div>
      </div>
    );
  }

  return (
    <div
      className={cn(
        "group relative flex items-center rounded-lg transition-colors",
        active ? "bg-brand-soft" : "hover:bg-rail",
      )}
    >
      {renaming ? (
        <div className="flex min-w-0 flex-1 items-center gap-2 px-2 py-1.5">
          <span className="size-1.5 shrink-0 rounded-full bg-brand" />
          <input
            autoFocus
            value={draftTitle}
            maxLength={80}
            aria-label="会话标题"
            onChange={(event) => setDraftTitle(event.target.value)}
            onBlur={() => {
              if (cancelRenameRef.current) {
                cancelRenameRef.current = false;
                setRenaming(false);
                return;
              }
              commitRename();
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                event.currentTarget.blur();
              } else if (event.key === "Escape") {
                cancelRenameRef.current = true;
                setDraftTitle(session.title);
                setRenaming(false);
              }
            }}
            className="min-w-0 flex-1 rounded-md border border-brand/35 bg-surface px-1.5 py-0.5 text-[13px] font-medium text-ink outline-none ring-2 ring-brand/10"
          />
        </div>
      ) : (
        <button type="button" onClick={onOpen} className="min-w-0 flex-1 px-2 py-1.5 text-left">
          <div className="flex items-center gap-2">
            <span
              className={cn(
                "size-1.5 shrink-0 rounded-full bg-brand transition-opacity",
                active ? "opacity-100" : "opacity-0",
              )}
            />
            <span
              className={cn(
                "truncate text-[13px] leading-5",
                active ? "font-semibold text-brand-strong" : "font-medium text-ink-soft group-hover:text-ink",
              )}
            >
              {session.title || "新对话"}
            </span>
            {session.pinned && (
              <Pin
                className={cn("size-3 shrink-0", active ? "text-brand" : "text-faint")}
                strokeWidth={1.8}
                aria-label="已置顶"
              />
            )}
          </div>
        </button>
      )}
      {!renaming && (
        <div className="relative mr-1 flex h-7 min-w-7 shrink-0 items-center justify-end">
          {activity && (
            <span className="pointer-events-none flex items-center transition-opacity group-hover:opacity-0 group-focus-within:opacity-0">
              <SessionActivityIndicator activity={activity} />
            </span>
          )}
          <div
            className={cn(
              "flex h-7 items-center justify-center transition-opacity focus-within:opacity-100 group-hover:opacity-100",
              activity
                ? "pointer-events-none absolute right-0 w-7 opacity-0 group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100"
                : active
                  ? "opacity-100"
                  : "opacity-0",
            )}
          >
            <RowMenu
              label="会话更多操作"
              items={[
                {
                  label: session.pinned ? "取消置顶" : "置顶",
                  icon: Pin,
                  onSelect: () => void pinSession(session.id, !session.pinned),
                },
                { label: "重命名", icon: Pencil, onSelect: startRename },
                {
                  label: "删除",
                  icon: Trash2,
                  danger: true,
                  onSelect: () => setConfirming(true),
                },
              ]}
            />
          </div>
        </div>
      )}
    </div>
  );
}

const BURST_PARTICLES = [
  { x: -10, y: -7, delay: 0 },
  { x: 0, y: -11, delay: 10 },
  { x: 9, y: -8, delay: 20 },
  { x: 11, y: 1, delay: 0 },
  { x: 9, y: 8, delay: 15 },
  { x: 0, y: 11, delay: 5 },
  { x: -9, y: 8, delay: 20 },
  { x: -11, y: 0, delay: 10 },
];

function WorkspaceIconButton({
  workspace,
  open,
  onToggle,
}: {
  workspace: Workspace;
  open: boolean;
  onToggle: (button: HTMLButtonElement) => void;
}) {
  const [burst, setBurst] = useState(0);
  const [bursting, setBursting] = useState(false);
  const color = workspace.color || "var(--color-brand)";

  useEffect(() => {
    if (!bursting) return;
    const timer = window.setTimeout(() => setBursting(false), 560);
    return () => window.clearTimeout(timer);
  }, [burst, bursting]);

  return (
    <button
      type="button"
      aria-label={`${workspace.name} 会话列表`}
      aria-haspopup="dialog"
      aria-expanded={open}
      title={`${workspace.name} 会话列表`}
      onClick={(event) => {
        setBurst((value) => value + 1);
        setBursting(true);
        onToggle(event.currentTarget);
      }}
      className="relative flex size-5 shrink-0 cursor-pointer items-center justify-center rounded-md transition-transform duration-150 hover:scale-110 active:scale-95"
    >
      <WorkspaceIcon
        icon={workspace.icon}
        color={workspace.color}
        className="size-4 shrink-0"
      />
      {bursting && (
        <span key={burst} aria-hidden="true" className="pointer-events-none absolute inset-0">
          <span className="workspace-burst-ring" style={{ borderColor: color }} />
          {BURST_PARTICLES.map((particle, index) => (
            <span
              key={index}
              className="workspace-burst-dot"
              style={
                {
                  "--burst-x": `${particle.x}px`,
                  "--burst-y": `${particle.y}px`,
                  animationDelay: `${particle.delay}ms`,
                  background: color,
                } as CSSProperties
              }
            />
          ))}
        </span>
      )}
    </button>
  );
}

export function Sidebar({
  collapsed,
  resizing,
  botsOpen,
  onHome,
  onToggle,
  onOpenSearch,
  onOpenBots,
  onCloseBots,
}: {
  collapsed: boolean;
  resizing: boolean;
  botsOpen: boolean;
  onHome: () => void;
  onToggle: () => void;
  onOpenSearch: () => void;
  onOpenBots: () => void;
  onCloseBots: () => void;
}) {
  const sessions = useAppStore((state) => state.sessions);
  const visibleSessions = useMemo(
    () => sessions.filter((session) => !session.botId),
    [sessions],
  );
  const runningTasks = useAppStore((state) => state.runningTasks);
  const approvals = useAppStore((state) => state.approvals);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const bootstrap = useAppStore((state) => state.bootstrap);
  const openSession = useAppStore((state) => state.openSession);
  const startDraft = useAppStore((state) => state.startDraft);
  const removeSession = useAppStore((state) => state.removeSession);
  const openSettings = useAppStore((state) => state.openSettings);
  const openWorkspaceDialog = useAppStore((state) => state.openWorkspaceDialog);
  const openWorkspaceEdit = useAppStore((state) => state.openWorkspaceEdit);
  const pinWorkspace = useAppStore((state) => state.pinWorkspace);
  const deleteWorkspace = useAppStore((state) => state.deleteWorkspace);
  const startDraftInWorkspace = useAppStore((state) => state.startDraftInWorkspace);
  const openWorkspaceWindow = useAppStore((state) => state.openWorkspaceWindow);
  const switchWorkspace = useAppStore((state) => state.switchWorkspace);

  const [deletingWorkspace, setDeletingWorkspace] = useState<Workspace | null>(null);
  const [collapsedWorkspaces, setCollapsedWorkspaces] = useState<Set<string>>(new Set());
  const [expandedWorkspaces, setExpandedWorkspaces] = useState<Set<string>>(new Set());
  const [sessionPanel, setSessionPanel] = useState<{
    workspaceId: string;
    style: CSSProperties;
  } | null>(null);
  const sessionPanelRef = useRef<HTMLDivElement>(null);
  const sessionPanelTriggerRef = useRef<HTMLButtonElement | null>(null);
  const [view, setView] = useState<"workspaces" | "recent">("workspaces");
  const { scrollRef: recentScrollRef, fadeRef: recentFadeRef } = useScrollFade<HTMLDivElement>();

  const toggleWorkspaceExpanded = (id: string) => {
    setExpandedWorkspaces((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const toggleWorkspaceCollapsed = (id: string) => {
    setCollapsedWorkspaces((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const expandWorkspace = (id: string) => {
    setCollapsedWorkspaces((prev) => {
      if (!prev.has(id)) return prev;
      const next = new Set(prev);
      next.delete(id);
      return next;
    });
  };

  const workspaces = useMemo(() => bootstrap?.workspaces ?? [], [bootstrap?.workspaces]);
  const activeWorkspaceId = bootstrap?.activeWorkspaceId ?? null;
  const sessionsByWorkspace = useMemo(
    () =>
      new Map(
        workspaces.map((workspace) => [
          workspace.id,
          visibleSessions.filter((session) => session.workspaceId === workspace.id),
        ]),
      ),
    [visibleSessions, workspaces],
  );
  const unassignedSessions = useMemo(
    () => visibleSessions.filter((session) => !session.workspaceId),
    [visibleSessions],
  );
  const sessionLimit = useAppStore(
    (state) => state.bootstrap?.settings.workspaceSessionLimit ?? 2,
  );

  useEffect(() => {
    if (!activeSessionId) return;
    const active = visibleSessions.find((session) => session.id === activeSessionId);
    const workspaceId = active?.workspaceId;
    if (!workspaceId) return;
    const list = sessionsByWorkspace.get(workspaceId);
    if (!list) return;
    const index = list.findIndex((session) => session.id === activeSessionId);
    if (index < sessionLimit) return;
    setExpandedWorkspaces((prev) => {
      if (prev.has(workspaceId)) return prev;
      const next = new Set(prev);
      next.add(workspaceId);
      return next;
    });
  }, [activeSessionId, sessionLimit, sessionsByWorkspace, visibleSessions]);

  useEffect(() => {
    if (!sessionPanel) return;
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node;
      if (sessionPanelRef.current?.contains(target)) return;
      if (sessionPanelTriggerRef.current?.contains(target)) return;
      setSessionPanel(null);
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setSessionPanel(null);
    };
    const close = () => setSessionPanel(null);
    const handleScroll = (event: Event) => {
      const target = event.target;
      if (target instanceof Node && sessionPanelRef.current?.contains(target)) return;
      setSessionPanel(null);
    };
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    window.addEventListener("resize", close);
    window.addEventListener("scroll", handleScroll, true);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", handleScroll, true);
    };
  }, [sessionPanel]);

  const toggleSessionPanel = (workspace: Workspace, trigger: HTMLButtonElement) => {
    sessionPanelTriggerRef.current = trigger;
    if (sessionPanel?.workspaceId === workspace.id) {
      setSessionPanel(null);
      return;
    }
    const rect = trigger.getBoundingClientRect();
    const width = 248;
    const gap = 8;
    const left = Math.max(8, Math.min(rect.left - 6, window.innerWidth - width - 8));
    const spaceBelow = window.innerHeight - rect.bottom - gap - 8;
    const spaceAbove = rect.top - gap - 8;
    const openAbove = spaceBelow < 220 && spaceAbove > spaceBelow;
    const maxHeight = Math.max(120, Math.min(320, openAbove ? spaceAbove : spaceBelow));
    const style: CSSProperties = openAbove
      ? { left, width, bottom: window.innerHeight - rect.top + gap, maxHeight }
      : { left, width, top: rect.bottom + gap, maxHeight };
    setSessionPanel({ workspaceId: workspace.id, style });
  };

  const openSessionFromPanel = (workspace: Workspace, sessionId: string) => {
    setSessionPanel(null);
    onCloseBots();
    expandWorkspace(workspace.id);
    if (workspace.id !== activeWorkspaceId) void switchWorkspace(workspace.id);
    void openSession(sessionId);
  };

  const panelWorkspace = sessionPanel
    ? workspaces.find((workspace) => workspace.id === sessionPanel.workspaceId) ?? null
    : null;
  const panelSessions = panelWorkspace
    ? sessionsByWorkspace.get(panelWorkspace.id) ?? []
    : [];

  return (
    <>
    <aside
      style={{ width: collapsed ? 56 : "var(--sidebar-width)" }}
      className={cn(
        "relative flex h-full shrink-0 flex-col overflow-hidden",
        !resizing && "transition-[width] duration-200",
      )}
    >
      {!HAS_CUSTOM_TITLEBAR && (
        <div data-tauri-drag-region className="relative h-10 shrink-0">
          <button
            type="button"
            onClick={onHome}
            aria-label="主页"
            title={botsOpen ? "返回主页" : "主页"}
            aria-current={botsOpen ? "page" : undefined}
            className={cn(
              "absolute right-9 top-1 flex size-8 items-center justify-center rounded-lg transition hover:bg-surface/70 hover:text-ink",
              botsOpen ? "bg-rail text-ink" : "text-muted",
              collapsed && "hidden",
            )}
          >
            <House className="size-4" strokeWidth={1.8} />
          </button>
          <button
            type="button"
            onClick={onToggle}
            aria-label={collapsed ? "展开侧边栏" : "收起侧边栏"}
            title={collapsed ? "展开侧边栏" : "收起侧边栏"}
            className="absolute right-1.5 top-1 flex size-8 items-center justify-center rounded-lg text-muted transition hover:bg-surface/70 hover:text-ink"
          >
            <PanelIcon side="left" />
          </button>
        </div>
      )}

      <div
        className={cn(
          "flex items-center justify-between px-4 pb-1.5",
          HAS_CUSTOM_TITLEBAR ? "mt-3" : "mt-1.5",
          collapsed && "hidden",
        )}
      >
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setView("workspaces")}
            aria-label="本地工作区"
            title="本地工作区"
            aria-pressed={view === "workspaces"}
            className={cn(
              "flex size-7 items-center justify-center rounded-lg transition",
              view === "workspaces"
                ? "bg-rail text-ink"
                : "text-faint hover:bg-rail/60 hover:text-ink",
            )}
          >
            <FolderKanban className="size-3.5" strokeWidth={1.9} />
          </button>
          <button
            type="button"
            onClick={() => setView("recent")}
            aria-label="最近任务"
            title="最近任务"
            aria-pressed={view === "recent"}
            className={cn(
              "flex size-7 items-center justify-center rounded-lg transition",
              view === "recent"
                ? "bg-rail text-ink"
                : "text-faint hover:bg-rail/60 hover:text-ink",
            )}
          >
            <FolderClock className="size-3.5" strokeWidth={1.9} />
          </button>
          <button
            type="button"
            onClick={onOpenSearch}
            aria-label="搜索"
            title="搜索"
            className="flex size-7 items-center justify-center rounded-lg text-faint transition hover:bg-rail/60 hover:text-ink"
          >
            <Search className="size-3.5" strokeWidth={1.9} />
          </button>
          <button
            type="button"
            onClick={() => (botsOpen ? onCloseBots() : onOpenBots())}
            aria-label="机器人军团"
            title="机器人军团"
            aria-pressed={botsOpen}
            className={cn(
              "flex size-7 items-center justify-center rounded-lg transition",
              botsOpen
                ? "bg-rail text-ink"
                : "text-faint hover:bg-rail/60 hover:text-ink",
            )}
          >
            <Bot className="size-3.5" strokeWidth={1.9} />
          </button>
        </div>
        {view === "workspaces" ? (
          <button
            type="button"
            onClick={openWorkspaceDialog}
            aria-label="新建工作区"
            title="新建工作区"
            className="flex size-7 shrink-0 items-center justify-center rounded-lg text-faint transition hover:bg-surface/60 hover:text-ink"
          >
            <Plus className="size-3.5" strokeWidth={2} />
          </button>
        ) : (
          <button
            type="button"
            onClick={() => {
              startDraft();
              onCloseBots();
            }}
            aria-label="新建临时任务"
            title="新建临时任务"
            className="flex size-7 shrink-0 items-center justify-center rounded-lg text-faint transition hover:bg-surface/60 hover:text-ink"
          >
            <Plus className="size-3.5" strokeWidth={2} />
          </button>
        )}
      </div>

      <div ref={recentFadeRef} className={cn("relative min-h-0 flex-1", collapsed && "hidden")}>
      <div
        ref={recentScrollRef}
        className="scroll-thin h-full overflow-y-auto px-3 pb-3 pt-1"
      >
      {view === "workspaces" && (
        <div className="space-y-0.5">
          {workspaces.map((workspace) => {
            const active = workspace.id === activeWorkspaceId;
            const wsSessions = sessionsByWorkspace.get(workspace.id) ?? [];
            const collapsedGroup = collapsedWorkspaces.has(workspace.id);
            const expandedGroup = expandedWorkspaces.has(workspace.id);
            const hiddenCount = Math.max(0, wsSessions.length - sessionLimit);
            const shownSessions = expandedGroup ? wsSessions : wsSessions.slice(0, sessionLimit);
            return (
              <div key={workspace.id}>
                <div className="group relative flex h-8 items-center rounded-lg pl-0.5 pr-1 transition-colors hover:bg-rail">
                  {wsSessions.length > 0 ? (
                    <button
                      type="button"
                      onClick={() => toggleWorkspaceCollapsed(workspace.id)}
                      aria-label={collapsedGroup ? "展开会话" : "折叠会话"}
                      aria-expanded={!collapsedGroup}
                      className="flex size-4 shrink-0 items-center justify-center text-faint transition hover:text-ink"
                    >
                      {collapsedGroup ? (
                        <ChevronRight className="size-3.5" strokeWidth={1.9} />
                      ) : (
                        <ChevronDown className="size-3.5" strokeWidth={1.9} />
                      )}
                    </button>
                  ) : (
                    <span className="size-4 shrink-0" />
                  )}
                  <div className="flex min-w-0 flex-1 items-center gap-1.5 py-1.5 pl-1">
                    <WorkspaceIconButton
                      workspace={workspace}
                      open={sessionPanel?.workspaceId === workspace.id}
                      onToggle={(button) => toggleSessionPanel(workspace, button)}
                    />
                    <button
                      type="button"
                      onClick={() => {
                        expandWorkspace(workspace.id);
                        void switchWorkspace(workspace.id);
                      }}
                      title={workspace.folders.join("\n")}
                      className="flex min-w-0 flex-1 items-center gap-2 text-left"
                    >
                      <span
                        className={cn(
                          "truncate text-[13px]",
                          active ? "font-semibold text-ink" : "font-medium text-muted",
                        )}
                      >
                        {workspace.name}
                      </span>
                      {workspace.pinned && (
                        <Pin className="size-3 shrink-0 text-faint" strokeWidth={1.8} aria-label="已置顶" />
                      )}
                    </button>
                  </div>
                  <div
                    className={cn(
                      "flex shrink-0 items-center gap-0.5 transition-opacity focus-within:opacity-100 group-hover:opacity-100",
                      active ? "opacity-100" : "opacity-0",
                    )}
                  >
                    <RowMenu
                      label="工作区更多操作"
                      items={[
                        {
                          label: workspace.pinned ? "取消置顶" : "置顶",
                          icon: Pin,
                          onSelect: () => void pinWorkspace(workspace.id, !workspace.pinned),
                        },
                        {
                          label: "编辑",
                          icon: Pencil,
                          onSelect: () => openWorkspaceEdit(workspace.id),
                        },
                        {
                          label: "新建独立窗口",
                          icon: AppWindow,
                          onSelect: () => void openWorkspaceWindow(workspace.id),
                        },
                        {
                          label: "删除",
                          icon: Trash2,
                          danger: true,
                          onSelect: () => setDeletingWorkspace(workspace),
                        },
                      ]}
                    />
                    <button
                      type="button"
                      onClick={() => {
                        expandWorkspace(workspace.id);
                        void startDraftInWorkspace(workspace.id);
                      }}
                      aria-label="新建会话"
                      title="新建会话"
                      className="rounded-lg p-1.5 text-faint transition hover:bg-canvas hover:text-ink"
                    >
                      <Plus className="size-3.5" strokeWidth={2} />
                    </button>
                  </div>
                </div>
                {!collapsedGroup && wsSessions.length > 0 && (
                  <div className="mb-1 mt-0.5 space-y-0.5 pl-[22px]">
                    {shownSessions.map((session) => (
                      <SessionRow
                        key={session.id}
                        session={session}
                        active={session.id === activeSessionId}
                        activity={sessionActivity(session.id, runningTasks, approvals)}
                        onOpen={() => {
                          onCloseBots();
                          if (!active) void switchWorkspace(workspace.id);
                          void openSession(session.id);
                        }}
                        onDelete={() => void removeSession(session.id)}
                      />
                    ))}
                    {hiddenCount > 0 && (
                      <button
                        type="button"
                        aria-expanded={expandedGroup}
                        onClick={() => toggleWorkspaceExpanded(workspace.id)}
                        className="flex w-full items-center gap-1.5 rounded-lg px-2 py-1 text-left text-[12px] font-medium text-faint transition hover:bg-rail hover:text-ink"
                      >
                        {expandedGroup ? (
                          <ChevronUp className="size-3.5 shrink-0" strokeWidth={1.9} />
                        ) : (
                          <ChevronDown className="size-3.5 shrink-0" strokeWidth={1.9} />
                        )}
                        {expandedGroup ? "收起" : `展开其余 ${hiddenCount} 条`}
                      </button>
                    )}
                  </div>
                )}
              </div>
            );
          })}
          {workspaces.length === 0 && (
            <>
              <div className="px-2 pb-0.5 text-[11.5px] leading-5 text-faint">还没有工作区</div>
              <button
                type="button"
                onClick={openWorkspaceDialog}
                className="flex w-full items-center gap-2 rounded-xl border border-dashed border-line-strong px-2.5 py-2 text-left text-[12.5px] font-medium text-muted transition hover:border-brand/40 hover:bg-surface/60 hover:text-ink"
              >
                <FolderPlus className="size-4 shrink-0" strokeWidth={1.8} />
                新建工作区
              </button>
            </>
          )}
        </div>
      )}
      {view === "recent" && (
        <>
          <div className="space-y-0.5 pl-2">
            {unassignedSessions.map((session) => (
              <SessionRow
                key={session.id}
                session={session}
                active={session.id === activeSessionId}
                activity={sessionActivity(session.id, runningTasks, approvals)}
                onOpen={() => {
                  onCloseBots();
                  void openSession(session.id);
                }}
                onDelete={() => void removeSession(session.id)}
              />
            ))}
          </div>

          {unassignedSessions.length === 0 && (
            <div className="px-3 pt-6 text-center text-[12px] text-faint">
              没有最近任务
            </div>
          )}
        </>
      )}
      </div>
      <div aria-hidden="true" className="scroll-fade-top" />
      <div aria-hidden="true" className="scroll-fade-bottom" />
      </div>

      <div className={cn("flex items-center gap-1 p-2", collapsed && "hidden")}>
        <button
          type="button"
          onClick={openSettings}
          aria-label="设置"
          title="设置"
          className="flex size-8 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-surface/60 hover:text-ink"
        >
          <Settings className="size-4" strokeWidth={1.8} />
        </button>
        <BalanceWidget collapsed={false} />
      </div>

      {collapsed && (
        <div className="pointer-events-none absolute inset-0 z-10">
          <div
            aria-hidden="true"
            className="absolute bottom-[110px] left-1/2 top-[276px] w-px -translate-x-1/2 border-l border-dashed border-line-strong/80"
          />
          <nav
            aria-label="快捷入口"
            className={cn(
              "pointer-events-auto absolute left-1.5 flex w-11 flex-col items-center gap-1 rounded-[22px] border border-line bg-surface p-1 shadow-[0_10px_26px_-20px_rgba(15,23,42,0.45),0_1px_2px_rgba(15,23,42,0.04)]",
              HAS_CUSTOM_TITLEBAR ? "top-3" : "top-12",
            )}
          >
            <button
              type="button"
              onClick={onHome}
              aria-label="主页"
              title={botsOpen ? "返回主页" : "主页"}
              aria-current={botsOpen ? "page" : undefined}
              className={cn(
                "flex size-9 items-center justify-center rounded-xl transition hover:bg-canvas hover:text-ink",
                botsOpen ? "bg-rail text-ink" : "text-muted",
              )}
            >
              <House className="size-[18px]" strokeWidth={1.8} />
            </button>
            <button
              type="button"
              onClick={() => {
                startDraft();
                onCloseBots();
              }}
              aria-label="新建任务"
              title="新建任务"
              className="flex size-9 items-center justify-center rounded-xl bg-brand-soft text-brand transition hover:bg-brand hover:text-white"
            >
              <Plus className="size-[18px]" strokeWidth={2.2} />
            </button>
            <button
              type="button"
              onClick={onOpenSearch}
              aria-label="搜索"
              title="搜索"
              className="flex size-9 items-center justify-center rounded-xl text-muted transition hover:bg-canvas hover:text-ink"
            >
              <Search className="size-[18px]" strokeWidth={1.8} />
            </button>
            <button
              type="button"
              onClick={onOpenBots}
              aria-label="机器人军团"
              title="机器人军团"
              className={cn(
                "flex size-9 items-center justify-center rounded-xl transition hover:bg-canvas hover:text-ink",
                botsOpen ? "bg-rail text-ink" : "text-muted",
              )}
            >
              <Bot className="size-[18px]" strokeWidth={1.8} />
            </button>
            <button
              type="button"
              onClick={onToggle}
              aria-label="工作区"
              title="工作区"
              className="flex size-9 items-center justify-center rounded-xl text-muted transition hover:bg-canvas hover:text-ink"
            >
              <FolderKanban className="size-[18px]" strokeWidth={1.8} />
            </button>
            <button
              type="button"
              onClick={onToggle}
              aria-label="最近任务"
              title="最近任务"
              className="relative flex size-9 items-center justify-center rounded-xl text-muted transition hover:bg-canvas hover:text-ink"
            >
              <FolderClock className="size-[18px]" strokeWidth={1.8} />
              {visibleSessions.length > 0 && (
                <span className="absolute -right-0.5 -top-0.5 flex h-4 min-w-4 items-center justify-center rounded-full bg-brand px-1 text-[9.5px] font-semibold leading-none text-white ring-2 ring-surface">
                  {visibleSessions.length > 99 ? "99+" : visibleSessions.length}
                </span>
              )}
            </button>
          </nav>
          <div className="pointer-events-auto absolute bottom-3 left-1.5 flex w-11 flex-col items-center rounded-[22px] border border-line bg-surface p-1 shadow-[0_10px_26px_-20px_rgba(15,23,42,0.45),0_1px_2px_rgba(15,23,42,0.04)]">
            <BalanceWidget collapsed />
            <button
              type="button"
              onClick={openSettings}
              aria-label="设置"
              title="设置"
              className="flex size-9 items-center justify-center rounded-xl text-muted transition hover:bg-canvas hover:text-ink"
            >
              <Settings className="size-[18px]" strokeWidth={1.8} />
            </button>
          </div>
        </div>
      )}
    </aside>
    {sessionPanel && panelWorkspace && (
      <div
        ref={sessionPanelRef}
        role="dialog"
        aria-label={`${panelWorkspace.name} 会话列表`}
        style={sessionPanel.style}
        className="animate-scale-in fixed z-50 flex w-[248px] flex-col overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_18px_40px_-20px_rgba(15,23,42,0.5)]"
      >
        <div className="flex shrink-0 items-center gap-2 border-b border-line px-3 py-2.5">
          <WorkspaceIcon
            icon={panelWorkspace.icon}
            color={panelWorkspace.color}
            className="size-4 shrink-0"
          />
          <span className="min-w-0 flex-1 truncate text-[12.5px] font-semibold text-ink">
            {panelWorkspace.name}
          </span>
          <span className="shrink-0 text-[11px] text-faint">{panelSessions.length} 条</span>
        </div>
        {panelSessions.length === 0 ? (
          <div className="px-3 py-5 text-center text-[12px] text-faint">暂无会话</div>
        ) : (
          <div className="scroll-thin min-h-0 flex-1 overflow-y-auto p-1.5">
            {panelSessions.map((session) => {
              const active = session.id === activeSessionId;
              const activity = sessionActivity(session.id, runningTasks, approvals);
              return (
                <button
                  key={session.id}
                  type="button"
                  onClick={() => openSessionFromPanel(panelWorkspace, session.id)}
                  className={cn(
                    "group flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left transition-colors",
                    active ? "bg-brand-soft" : "hover:bg-rail",
                  )}
                >
                  <span
                    className={cn(
                      "size-1.5 shrink-0 rounded-full bg-brand transition-opacity",
                      active ? "opacity-100" : "opacity-0",
                    )}
                  />
                  <span
                    className={cn(
                      "min-w-0 flex-1 truncate text-[12.5px] leading-5",
                      active
                        ? "font-semibold text-brand-strong"
                        : "font-medium text-ink-soft group-hover:text-ink",
                    )}
                  >
                    {session.title || "新对话"}
                  </span>
                  {activity && <SessionActivityIndicator activity={activity} />}
                  {session.pinned && (
                    <Pin
                      className={cn("size-3 shrink-0", active ? "text-brand" : "text-faint")}
                      strokeWidth={1.8}
                      aria-label="已置顶"
                    />
                  )}
                </button>
              );
            })}
          </div>
        )}
      </div>
    )}
    {deletingWorkspace && (
      <Modal onClose={() => setDeletingWorkspace(null)} className="max-w-[380px]">
        <div className="rounded-2xl border border-line bg-surface p-5 shadow-[0_32px_90px_-36px_rgba(15,23,42,0.6)]">
          <h2 className="text-[15px] font-semibold text-ink">删除工作区</h2>
          <p className="mt-1.5 text-[12.5px] leading-[1.7] text-muted">
            删除「{deletingWorkspace.name}」？其中的会话会保留在最近任务中。
          </p>
          <div className="mt-5 flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setDeletingWorkspace(null)}
              className="rounded-xl px-3.5 py-1.5 text-[12.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink"
            >
              取消
            </button>
            <button
              type="button"
              onClick={() => {
                const target = deletingWorkspace;
                setDeletingWorkspace(null);
                void deleteWorkspace(target.id);
              }}
              className="rounded-xl bg-danger px-3.5 py-1.5 text-[12.5px] font-medium text-white transition hover:brightness-95"
            >
              删除
            </button>
          </div>
        </div>
      </Modal>
    )}
    </>
  );
}
