import { useEffect, useMemo, useRef, useState, type ComponentType } from "react";
import {
  CalendarClock,
  Ellipsis,
  FolderKanban,
  FolderPlus,
  History,
  MessageSquareText,
  Pencil,
  Pin,
  Plus,
  Search,
  Settings,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import type { Session, Workspace } from "../lib/types";
import { cn } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";
import { PanelIcon } from "./PanelIcon";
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
          className="fixed z-50 w-[132px] rounded-xl border border-line bg-surface p-1 shadow-[0_18px_40px_-20px_rgba(20,18,14,0.5)]"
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

function RunningIndicator() {
  return (
    <span className="grid grid-cols-3 gap-[2px]" aria-hidden="true">
      {Array.from({ length: 9 }, (_, index) => {
        const row = Math.floor(index / 3);
        const col = index % 3;
        return (
          <span
            key={index}
            className="running-grid-dot size-[3px] rounded-full bg-brand"
            style={{ animationDelay: `${-((row + col) * 0.14)}s` }}
          />
        );
      })}
    </span>
  );
}

function SessionRow({
  session,
  active,
  running,
  onOpen,
  onDelete,
}: {
  session: Session;
  active: boolean;
  running: boolean;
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
      <div className="flex items-center justify-between gap-2 rounded-xl bg-surface/80 px-3 py-2.5 ring-1 ring-line">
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
        "group relative flex items-center rounded-xl transition-all",
        active
          ? "bg-surface shadow-[0_1px_2px_rgba(31,30,27,0.05)] ring-1 ring-line"
          : "hover:bg-surface/55",
      )}
    >
      {renaming ? (
        <div className="flex min-w-0 flex-1 items-center gap-2 px-3 py-2">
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
        <button type="button" onClick={onOpen} className="min-w-0 flex-1 px-3 py-2.5 text-left">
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
                active ? "font-semibold text-ink" : "font-medium text-ink-soft",
              )}
            >
              {session.title || "新对话"}
            </span>
            {session.pinned && (
              <Pin className="size-3 shrink-0 text-faint" strokeWidth={1.8} aria-label="已置顶" />
            )}
          </div>
        </button>
      )}
      {!renaming && (
        <div className="relative mr-1 flex size-7 shrink-0 items-center justify-center">
          {running && (
            <span
              role="status"
              aria-label="正在执行"
              title="正在执行"
              className="pointer-events-none absolute inset-0 flex items-center justify-center transition-opacity group-hover:opacity-0 group-focus-within:opacity-0"
            >
              <RunningIndicator />
            </span>
          )}
          <div
            className={cn(
              "flex items-center transition-opacity focus-within:opacity-100 group-hover:opacity-100",
              running ? "opacity-0" : active ? "opacity-100" : "opacity-0",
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

export function Sidebar({
  collapsed,
  resizing,
  onToggle,
  onOpenAutomations,
  onCloseAutomations,
}: {
  collapsed: boolean;
  resizing: boolean;
  onToggle: () => void;
  onOpenAutomations: () => void;
  onCloseAutomations: () => void;
}) {
  const sessions = useAppStore((state) => state.sessions);
  const runningTasks = useAppStore((state) => state.runningTasks);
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
  const switchWorkspace = useAppStore((state) => state.switchWorkspace);
  const searchHits = useAppStore((state) => state.searchHits);
  const setSearchHits = useAppStore((state) => state.setSearchHits);

  const [query, setQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [deletingWorkspace, setDeletingWorkspace] = useState<Workspace | null>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const focusSearchOnExpand = useRef(false);

  useEffect(() => {
    if (collapsed || !focusSearchOnExpand.current) return;
    focusSearchOnExpand.current = false;
    const frame = window.requestAnimationFrame(() => searchInputRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, [collapsed]);

  const expandForSearch = () => {
    focusSearchOnExpand.current = true;
    onToggle();
  };

  const workspaces = useMemo(() => bootstrap?.workspaces ?? [], [bootstrap?.workspaces]);
  const activeWorkspaceId = bootstrap?.activeWorkspaceId ?? null;
  const sessionsByWorkspace = useMemo(
    () =>
      new Map(
        workspaces.map((workspace) => [
          workspace.id,
          sessions.filter((session) => session.workspaceId === workspace.id),
        ]),
      ),
    [sessions, workspaces],
  );
  const unassignedSessions = useMemo(
    () => sessions.filter((session) => !session.workspaceId),
    [sessions],
  );
  useEffect(() => {
    const trimmed = query.trim();
    if (!trimmed) {
      setSearching(false);
      setSearchHits(null);
      return;
    }
    let cancelled = false;
    setSearching(true);
    const timer = window.setTimeout(async () => {
      try {
        const hits = await api.searchMessages(trimmed, 12);
        if (!cancelled) setSearchHits(hits);
      } catch {
        if (!cancelled) setSearchHits([]);
      } finally {
        if (!cancelled) setSearching(false);
      }
    }, 220);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [query, setSearchHits]);

  const filteredSessions = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return unassignedSessions;
    return unassignedSessions.filter((session) => session.title.toLowerCase().includes(q));
  }, [query, unassignedSessions]);

  const visibleHits = useMemo(() => {
    if (!searchHits) return null;
    const ids = new Set(unassignedSessions.map((session) => session.id));
    return searchHits.filter((hit) => ids.has(hit.sessionId));
  }, [searchHits, unassignedSessions]);

  const hasQuery = query.trim().length > 0;

  return (
    <>
    <aside
      style={{ width: collapsed ? 56 : "var(--sidebar-width)" }}
      className={cn(
        "relative flex h-full shrink-0 flex-col overflow-hidden",
        !resizing && "transition-[width] duration-200",
      )}
    >
      <div data-tauri-drag-region className="relative h-[64px] shrink-0">
        <button
          type="button"
          onClick={onToggle}
          aria-label={collapsed ? "展开侧边栏" : "收起侧边栏"}
          title={collapsed ? "展开侧边栏" : "收起侧边栏"}
          className="absolute right-1.5 top-[19px] flex size-8 items-center justify-center rounded-lg text-muted transition hover:bg-surface/70 hover:text-ink"
        >
          <PanelIcon side="left" />
        </button>
      </div>
      {!collapsed && (
        <div className="space-y-2.5 px-4 pt-1">
        <button
          type="button"
          onClick={() => {
            setQuery("");
            startDraft();
            onCloseAutomations();
          }}
          className="group flex w-full items-center gap-2.5 rounded-xl border border-line-strong/70 bg-surface px-3 py-2.5 text-[13px] font-semibold text-ink shadow-[0_1px_2px_rgba(31,30,27,0.04)] transition hover:border-brand/35 hover:shadow-[0_5px_16px_-10px_rgba(27,92,75,0.55)] active:scale-[0.995]"
        >
          <span className="flex size-6 items-center justify-center rounded-lg bg-brand text-white transition group-hover:bg-brand-strong">
            <Plus className="size-4" strokeWidth={2.3} />
          </span>
          新建任务
          <span className="ml-auto text-[10.5px] font-medium tracking-wide text-faint">⌘N</span>
        </button>

        <div className="relative">
          <Search className="pointer-events-none absolute left-3 top-1/2 size-3.5 -translate-y-1/2 text-faint" />
          <input
            ref={searchInputRef}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="搜索会话与消息"
            aria-label="搜索会话与消息"
            className="w-full rounded-xl border border-transparent bg-surface/45 py-2 pl-8 pr-7 text-[12.5px] text-ink outline-none transition placeholder:text-faint focus:border-line-strong/70 focus:bg-surface/85"
          />
          {query && (
            <button
              type="button"
              aria-label="清空搜索"
              onClick={() => setQuery("")}
              className="absolute right-2 top-1/2 -translate-y-1/2 rounded-md p-1 text-faint transition hover:text-ink"
            >
              <X className="size-3" />
            </button>
          )}
        </div>
        <button type="button" onClick={onOpenAutomations} className="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-[12.5px] font-medium text-ink-soft transition hover:bg-surface/60 hover:text-ink">
          <CalendarClock className="size-4 text-muted" strokeWidth={1.8} />自动化
        </button>
        </div>
      )}

      <div className={cn("mt-5 border-b border-line/80 px-3 pb-3", collapsed && "hidden")}>
        <div className="flex items-center justify-between px-2 pb-1">
          <span className="text-[10.5px] font-semibold uppercase tracking-[0.14em] text-faint">
            本机工作区
          </span>
          <button
            type="button"
            onClick={openWorkspaceDialog}
            aria-label="新建工作区"
            title="新建工作区"
            className="flex size-6 shrink-0 items-center justify-center rounded-lg text-faint transition hover:bg-surface/60 hover:text-ink"
          >
            <Plus className="size-3.5" strokeWidth={2} />
          </button>
        </div>
        <div className="space-y-1">
          {workspaces.map((workspace) => {
            const active = workspace.id === activeWorkspaceId;
            return (
              <div key={workspace.id}>
                <div
                  className={cn(
                    "group relative flex items-center rounded-xl transition-all",
                    active
                      ? "bg-surface shadow-[0_1px_2px_rgba(31,30,27,0.05)] ring-1 ring-line"
                      : "hover:bg-surface/55",
                  )}
                >
                  <button
                  type="button"
                  onClick={() => void switchWorkspace(workspace.id)}
                  title={workspace.folders.join("\n")}
                  className="flex min-w-0 flex-1 items-center gap-2 px-2 py-2 text-left"
                >
                  <WorkspaceIcon
                    icon={workspace.icon}
                    color={workspace.color}
                    className="size-4 shrink-0"
                  />
                  <span
                    className={cn(
                      "truncate text-[13px]",
                      active ? "font-semibold text-ink" : "font-medium text-ink-soft",
                    )}
                  >
                    {workspace.name}
                  </span>
                  {workspace.pinned && (
                    <Pin className="size-3 shrink-0 text-faint" strokeWidth={1.8} aria-label="已置顶" />
                  )}
                </button>
                <div
                  className={cn(
                    "mr-1 flex shrink-0 items-center gap-0.5 transition-opacity focus-within:opacity-100 group-hover:opacity-100",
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
                        label: "删除",
                        icon: Trash2,
                        danger: true,
                        onSelect: () => setDeletingWorkspace(workspace),
                      },
                    ]}
                  />
                  <button
                    type="button"
                    onClick={() => void startDraftInWorkspace(workspace.id)}
                    aria-label="新建会话"
                    title="新建会话"
                    className="rounded-lg p-1.5 text-faint transition hover:bg-canvas hover:text-ink"
                  >
                    <Plus className="size-3.5" strokeWidth={2} />
                  </button>
                </div>
                </div>
                <div className="ml-4 mt-1 space-y-1 border-l border-line/70 pl-2">
                  {(sessionsByWorkspace.get(workspace.id) ?? []).map((session) => (
                    <SessionRow
                      key={session.id}
                      session={session}
                      active={session.id === activeSessionId}
                      running={Boolean(runningTasks[session.id])}
                      onOpen={() => {
                        setQuery("");
                        onCloseAutomations();
                        if (!active) void switchWorkspace(workspace.id);
                        void openSession(session.id);
                      }}
                      onDelete={() => void removeSession(session.id)}
                    />
                  ))}
                </div>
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
      </div>

      <div className={cn("mt-5 flex items-center justify-between px-5 pb-2", collapsed && "hidden")}>
        <span className="text-[10.5px] font-semibold uppercase tracking-[0.14em] text-faint">
          {hasQuery ? "搜索结果" : "最近任务"}
        </span>
        {!hasQuery && unassignedSessions.length > 0 && (
          <span className="text-[10.5px] font-medium text-faint">{unassignedSessions.length}</span>
        )}
      </div>

      <div className={cn("scroll-thin min-h-0 flex-1 space-y-1 overflow-y-auto px-3 pb-3", collapsed && "hidden")}>
        {filteredSessions.map((session) => (
          <SessionRow
            key={session.id}
            session={session}
            active={session.id === activeSessionId}
            running={Boolean(runningTasks[session.id])}
            onOpen={() => {
              setQuery("");
              onCloseAutomations();
              void openSession(session.id);
            }}
            onDelete={() => void removeSession(session.id)}
          />
        ))}

        {!hasQuery && unassignedSessions.length === 0 && (
          <div className="px-3 pt-6 text-center text-[12px] text-faint">
            没有最近任务
          </div>
        )}

        {hasQuery && (
          <div className="pt-1">
            <div className="flex items-center gap-1.5 px-2 pb-1.5 pt-2 text-[10.5px] font-semibold uppercase tracking-[0.12em] text-faint">
              <MessageSquareText className="size-3" />
              消息匹配
              {searching && <span className="font-normal normal-case tracking-normal">搜索中…</span>}
            </div>
            {visibleHits && visibleHits.length > 0 ? (
              <div className="space-y-1">
                {visibleHits.map((hit) => (
                  <button
                    key={hit.messageId}
                    type="button"
                    onClick={() => {
                      setQuery("");
                      onCloseAutomations();
                      void openSession(hit.sessionId);
                    }}
                    className="block w-full rounded-xl px-3 py-2.5 text-left transition hover:bg-surface/60"
                  >
                    <div className="truncate text-[12px] font-medium text-ink-soft">
                      {hit.sessionTitle}
                    </div>
                    <div className="mt-0.5 line-clamp-2 text-[11.5px] leading-[1.55] text-muted">
                      {hit.snippet}
                    </div>
                  </button>
                ))}
              </div>
            ) : (
              !searching &&
              filteredSessions.length === 0 && (
                <div className="px-3 py-5 text-center text-[12px] text-faint">
                  没有找到相关内容
                </div>
              )
            )}
          </div>
        )}
      </div>

      <div className={cn("p-2", collapsed && "hidden")}>
        <button
          type="button"
          onClick={openSettings}
          aria-label="设置"
          title="设置"
          className="flex size-8 items-center justify-center rounded-lg text-muted transition hover:bg-surface/60 hover:text-ink"
        >
          <Settings className="size-4" strokeWidth={1.8} />
        </button>
      </div>

      {collapsed && (
        <div className="pointer-events-none absolute inset-0 z-10">
          <div
            aria-hidden="true"
            className="absolute bottom-[74px] left-1/2 top-[276px] w-px -translate-x-1/2 border-l border-dashed border-line-strong/80"
          />
          <nav
            aria-label="快捷入口"
            className="pointer-events-auto absolute left-1.5 top-16 flex w-11 flex-col items-center gap-1 rounded-[22px] border border-line bg-surface p-1 shadow-[0_10px_26px_-20px_rgba(20,18,14,0.45),0_1px_2px_rgba(31,30,27,0.04)]"
          >
            <button
              type="button"
              onClick={() => {
                setQuery("");
                startDraft();
                onCloseAutomations();
              }}
              aria-label="新建任务"
              title="新建任务"
              className="flex size-9 items-center justify-center rounded-xl bg-brand-soft text-brand transition hover:bg-brand hover:text-white"
            >
              <Plus className="size-[18px]" strokeWidth={2.2} />
            </button>
            <button
              type="button"
              onClick={expandForSearch}
              aria-label="搜索"
              title="搜索"
              className="flex size-9 items-center justify-center rounded-xl text-muted transition hover:bg-canvas hover:text-ink"
            >
              <Search className="size-[18px]" strokeWidth={1.8} />
            </button>
            <button
              type="button"
              onClick={onOpenAutomations}
              aria-label="自动化"
              title="自动化"
              className="flex size-9 items-center justify-center rounded-xl text-muted transition hover:bg-canvas hover:text-ink"
            >
              <CalendarClock className="size-[18px]" strokeWidth={1.8} />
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
              <History className="size-[18px]" strokeWidth={1.8} />
              {sessions.length > 0 && (
                <span className="absolute -right-0.5 -top-0.5 flex h-4 min-w-4 items-center justify-center rounded-full bg-brand px-1 text-[9.5px] font-semibold leading-none text-white ring-2 ring-surface">
                  {sessions.length > 99 ? "99+" : sessions.length}
                </span>
              )}
            </button>
          </nav>
          <div className="pointer-events-auto absolute bottom-3 left-1.5 flex w-11 flex-col items-center rounded-[22px] border border-line bg-surface p-1 shadow-[0_10px_26px_-20px_rgba(20,18,14,0.45),0_1px_2px_rgba(31,30,27,0.04)]">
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
    {deletingWorkspace && (
      <Modal onClose={() => setDeletingWorkspace(null)} className="max-w-[380px]">
        <div className="rounded-2xl border border-line bg-surface p-5 shadow-[0_32px_90px_-36px_rgba(20,18,14,0.6)]">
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
