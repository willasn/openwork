import { useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import {
  Bot,
  Check,
  ChevronDown,
  FileText,
  Folder,
  Loader2,
  Search,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import type { SearchHit, Session, Workspace, WorkspaceEntry } from "../lib/types";
import { cn, formatClock } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { HighlightMatches } from "./Highlight";
import { Modal } from "./Modal";
import { WorkspaceIcon } from "./WorkspaceIcon";

const EMPTY_WORKSPACES: Workspace[] = [];

type ResultTab = "all" | "tasks" | "files";

const RESULT_TABS: { id: ResultTab; label: string }[] = [
  { id: "all", label: "全部" },
  { id: "tasks", label: "任务" },
  { id: "files", label: "文件" },
];

type SearchResult =
  | { kind: "workspace"; key: string; workspace: Workspace }
  | {
      kind: "session";
      key: string;
      session: Session;
      snippet?: string;
      time: string;
    }
  | { kind: "file"; key: string; workspace: Workspace; entry: WorkspaceEntry };

function formatResultTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const now = new Date();
  if (
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate()
  ) {
    return formatClock(iso);
  }
  if (date.getFullYear() === now.getFullYear()) {
    return `${date.getMonth() + 1}月${date.getDate()}日`;
  }
  return `${date.getFullYear()}/${date.getMonth() + 1}/${date.getDate()}`;
}

export function SearchDialog({ onClose }: { onClose: () => void }) {
  const sessions = useAppStore((state) => state.sessions);
  const workspaces = useAppStore((state) => state.bootstrap?.workspaces ?? EMPTY_WORKSPACES);
  const activeWorkspaceId = useAppStore(
    (state) => state.bootstrap?.activeWorkspaceId ?? null,
  );
  const openSession = useAppStore((state) => state.openSession);
  const switchWorkspace = useAppStore((state) => state.switchWorkspace);
  const requestOpenWorkspaceFile = useAppStore((state) => state.requestOpenWorkspaceFile);

  const [query, setQuery] = useState("");
  const [scope, setScope] = useState("all");
  const [tab, setTab] = useState<ResultTab>("all");
  const [menuOpen, setMenuOpen] = useState(false);
  const [activeIndex, setActiveIndex] = useState(0);
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [fileResults, setFileResults] = useState<
    { workspace: Workspace; entry: WorkspaceEntry }[]
  >([]);
  const [searching, setSearching] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const trimmed = query.trim();
  const hasQuery = trimmed.length > 0;

  useEffect(() => {
    if (!menuOpen) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) setMenuOpen(false);
    };
    document.addEventListener("mousedown", handlePointerDown);
    return () => document.removeEventListener("mousedown", handlePointerDown);
  }, [menuOpen]);

  useEffect(() => {
    if (!trimmed) {
      setHits([]);
      setFileResults([]);
      setSearching(false);
      return;
    }
    let cancelled = false;
    setSearching(true);
    const timer = window.setTimeout(async () => {
      const targetWorkspaces =
        scope === "all" ? workspaces : workspaces.filter((workspace) => workspace.id === scope);
      try {
        const [messageHits, fileGroups] = await Promise.all([
          api.searchMessages(trimmed, 50).catch(() => [] as SearchHit[]),
          Promise.all(
            targetWorkspaces.map(async (workspace) => {
              try {
                const entries = await api.searchWorkspaceFiles(trimmed, workspace.id, 20);
                return entries
                  .filter((entry) => entry.kind === "file")
                  .map((entry) => ({ workspace, entry }));
              } catch {
                return [];
              }
            }),
          ),
        ]);
        if (cancelled) return;
        setHits(messageHits);
        setFileResults(fileGroups.flat().slice(0, 50));
      } finally {
        if (!cancelled) setSearching(false);
      }
    }, 180);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [trimmed, scope, workspaces]);

  const workspaceById = useMemo(
    () => new Map(workspaces.map((workspace) => [workspace.id, workspace])),
    [workspaces],
  );

  const baseResults = useMemo<SearchResult[]>(() => {
    if (!hasQuery) {
      return sessions
        .filter((session) => scope === "all" || session.workspaceId === scope)
        .slice(0, 50)
        .map((session) => ({
          kind: "session",
          key: `session-${session.id}`,
          session,
          time: formatResultTime(session.updatedAt),
        }));
    }
    const needle = trimmed.toLowerCase();
    const sessionById = new Map(sessions.map((session) => [session.id, session]));
    const inScope = (session: Session | undefined | null): session is Session =>
      Boolean(session) && (scope === "all" || session?.workspaceId === scope);

    const workspaceMatches = workspaces
      .filter(
        (workspace) =>
          (scope === "all" || workspace.id === scope) &&
          workspace.name.toLowerCase().includes(needle),
      )
      .map<SearchResult>((workspace) => ({
        kind: "workspace",
        key: `workspace-${workspace.id}`,
        workspace,
      }));

    const hitSessionIds = new Set<string>();
    const messageMatches: SearchResult[] = [];
    for (const hit of hits) {
      const session = sessionById.get(hit.sessionId);
      if (!inScope(session)) continue;
      hitSessionIds.add(session.id);
      messageMatches.push({
        kind: "session",
        key: `hit-${hit.messageId}`,
        session,
        snippet: hit.snippet,
        time: formatResultTime(hit.createdAt),
      });
    }

    const titleMatches = sessions
      .filter(
        (session) =>
          inScope(session) &&
          !hitSessionIds.has(session.id) &&
          session.title.toLowerCase().includes(needle),
      )
      .map<SearchResult>((session) => ({
        kind: "session",
        key: `session-${session.id}`,
        session,
        time: formatResultTime(session.updatedAt),
      }));

    const fileMatches = fileResults.map<SearchResult>(({ workspace, entry }) => ({
      kind: "file",
      key: `file-${workspace.id}-${entry.path}`,
      workspace,
      entry,
    }));

    return [...workspaceMatches, ...titleMatches, ...messageMatches, ...fileMatches];
  }, [hasQuery, sessions, scope, trimmed, hits, workspaces, fileResults]);

  const displayResults = useMemo(() => {
    const filtered =
      !hasQuery || tab === "all"
        ? baseResults
        : tab === "tasks"
          ? baseResults.filter((item) => item.kind !== "file")
          : baseResults.filter((item) => item.kind === "file");
    if (!hasQuery && tab === "files") return [];
    return filtered.slice(0, 50);
  }, [baseResults, hasQuery, tab]);

  useEffect(() => {
    setActiveIndex(0);
  }, [trimmed, scope, tab]);

  useEffect(() => {
    if (activeIndex >= displayResults.length) {
      setActiveIndex(Math.max(0, displayResults.length - 1));
      return;
    }
    const node = listRef.current?.querySelector<HTMLElement>(`[data-index="${activeIndex}"]`);
    node?.scrollIntoView({ block: "nearest" });
  }, [activeIndex, displayResults.length, trimmed, scope, tab]);

  const activeWorkspace = workspaces.find((workspace) => workspace.id === activeWorkspaceId) ?? null;
  const scopeWorkspace =
    scope === "all" ? null : (workspaces.find((workspace) => workspace.id === scope) ?? null);
  const scopeLabel = scopeWorkspace ? scopeWorkspace.name : "所有工作区";

  const openResult = (item: SearchResult) => {
    const highlight = trimmed;
    onClose();
    if (item.kind === "workspace") {
      void switchWorkspace(item.workspace.id);
      return;
    }
    if (item.kind === "session") {
      void openSession(item.session.id, highlight);
      return;
    }
    void (async () => {
      if (item.workspace.id !== activeWorkspaceId) {
        await switchWorkspace(item.workspace.id);
      }
      requestOpenWorkspaceFile(item.entry.path);
    })();
  };

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape" && menuOpen) {
      event.preventDefault();
      event.stopPropagation();
      setMenuOpen(false);
      return;
    }
    const inInput = event.target === inputRef.current;
    if (!inInput) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      if (displayResults.length === 0) return;
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      setActiveIndex(
        (prev) => (prev + step + displayResults.length) % displayResults.length,
      );
      return;
    }
    if (event.key === "Enter") {
      if (event.nativeEvent.isComposing) return;
      const item = displayResults[activeIndex];
      if (!item) return;
      event.preventDefault();
      openResult(item);
    }
  };

  const metaForSession = (session: Session): string => {
    const workspace = workspaceById.get(session.workspaceId ?? "") ?? null;
    if (!workspace) return "未指定工作区 · Local";
    return `${workspace.name} · Local · ${workspace.folders[0] ?? ""}`;
  };

  return (
    <Modal onClose={onClose} className="max-w-[720px]" label="搜索">
      <div
        onKeyDown={handleKeyDown}
        className="flex h-[min(620px,74vh)] flex-col overflow-hidden rounded-[20px] border border-line bg-surface shadow-[0_28px_80px_-30px_rgba(15,23,42,0.5)]"
      >
        <div className="flex shrink-0 items-center gap-3 border-b border-line/70 px-5 py-4">
          <Search className="size-[18px] shrink-0 text-ink-soft" strokeWidth={1.9} />
          <input
            ref={inputRef}
            autoFocus
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="搜索工作区名称、任务或本机文件名..."
            aria-label="搜索工作区、任务或本机文件名"
            className="min-w-0 flex-1 bg-transparent text-[14.5px] text-ink outline-none placeholder:text-faint"
          />
          <button
            type="button"
            onClick={onClose}
            aria-label="关闭搜索"
            className="flex size-[22px] shrink-0 items-center justify-center rounded-full bg-ink text-canvas transition hover:bg-ink-soft"
          >
            <X className="size-3" strokeWidth={2.6} />
          </button>
        </div>

        <div className="flex shrink-0 items-center justify-between gap-3 px-5 pb-2 pt-3">
          <span className="text-[12.5px] font-medium text-ink-soft">
            {hasQuery ? "搜索结果" : "最近任务"}
          </span>
          <div className="flex items-center gap-2.5 text-[12px] text-muted">
            <div ref={menuRef} className="relative">
              <button
                type="button"
                onClick={() => setMenuOpen((value) => !value)}
                aria-haspopup="listbox"
                aria-expanded={menuOpen}
                aria-label="筛选工作区"
                className="flex items-center gap-1.5 rounded-lg px-1.5 py-1 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
              >
                <Folder className="size-3.5" strokeWidth={1.8} />
                <span className="max-w-[140px] truncate">{scopeLabel}</span>
                <ChevronDown
                  className={cn("size-3 transition-transform", menuOpen && "rotate-180")}
                  strokeWidth={1.9}
                />
              </button>
              {menuOpen && (
                <div
                  role="listbox"
                  aria-label="筛选工作区"
                  className="scroll-thin absolute right-0 top-full z-30 mt-1 max-h-[240px] w-[210px] overflow-y-auto rounded-xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(15,23,42,0.55)]"
                >
                  <button
                    type="button"
                    role="option"
                    aria-selected={scope === "all"}
                    onClick={() => {
                      setScope("all");
                      setMenuOpen(false);
                      inputRef.current?.focus();
                    }}
                    className={cn(
                      "flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-[12.5px] transition",
                      scope === "all" ? "bg-canvas text-ink" : "text-ink-soft hover:bg-canvas/70",
                    )}
                  >
                    <Folder className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
                    <span className="min-w-0 flex-1 truncate font-medium">所有工作区</span>
                    {scope === "all" && <Check className="size-3.5 shrink-0 text-ink" strokeWidth={2.1} />}
                  </button>
                  {workspaces.length > 0 && <div className="my-1 h-px bg-line/70" />}
                  {workspaces.map((workspace) => {
                    const selected = scope === workspace.id;
                    return (
                      <button
                        key={workspace.id}
                        type="button"
                        role="option"
                        aria-selected={selected}
                        onClick={() => {
                          setScope(workspace.id);
                          setMenuOpen(false);
                          inputRef.current?.focus();
                        }}
                        title={workspace.folders.join("\n")}
                        className={cn(
                          "flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-[12.5px] transition",
                          selected ? "bg-canvas text-ink" : "text-ink-soft hover:bg-canvas/70",
                        )}
                      >
                        <WorkspaceIcon
                          icon={workspace.icon}
                          color={workspace.color}
                          className="size-3.5 shrink-0"
                        />
                        <span className="min-w-0 flex-1 truncate font-medium">
                          {workspace.name}
                        </span>
                        {selected && <Check className="size-3.5 shrink-0 text-ink" strokeWidth={2.1} />}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
            <span className="hidden items-center gap-1 sm:flex">
              <kbd className="flex h-5 min-w-5 items-center justify-center rounded-md border border-line bg-surface px-1 text-[10.5px] text-muted">
                ↑
              </kbd>
              <kbd className="flex h-5 min-w-5 items-center justify-center rounded-md border border-line bg-surface px-1 text-[10.5px] text-muted">
                ↓
              </kbd>
              <span>选择</span>
            </span>
            <span className="hidden items-center gap-1 sm:flex">
              <kbd className="flex h-5 items-center justify-center rounded-md border border-line bg-surface px-1.5 text-[10.5px] text-muted">
                Enter
              </kbd>
              <span>打开</span>
            </span>
            <span className="tabular-nums">{displayResults.length} 个</span>
          </div>
        </div>

        <div ref={listRef} className="scroll-thin min-h-0 flex-1 overflow-y-auto px-3 pb-2 pt-1">
          {displayResults.length > 0 ? (
            <div className="space-y-0.5">
              {displayResults.map((item, index) => {
                const active = index === activeIndex;
                const workspace =
                  item.kind === "workspace"
                    ? item.workspace
                    : item.kind === "file"
                      ? item.workspace
                      : (workspaceById.get(item.session.workspaceId ?? "") ?? null);
                const meta =
                  item.kind === "session"
                    ? metaForSession(item.session)
                    : item.kind === "file"
                      ? `${item.workspace.name} · Local · ${item.workspace.folders[0] ?? ""}`
                      : "";
                return (
                  <button
                    key={item.key}
                    type="button"
                    data-index={index}
                    onMouseEnter={() => setActiveIndex(index)}
                    onClick={() => openResult(item)}
                    className={cn(
                      "flex w-full items-start gap-3 rounded-xl px-3 py-2.5 text-left transition",
                      active ? "bg-canvas" : "hover:bg-canvas/60",
                    )}
                  >
                    <span className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-lg bg-rail/80 text-ink-soft">
                      {item.kind === "workspace" ? (
                        workspace ? (
                          <WorkspaceIcon
                            icon={workspace.icon}
                            color={workspace.color}
                            className="size-3.5"
                          />
                        ) : null
                      ) : item.kind === "file" ? (
                        <FileText className="size-3.5" strokeWidth={1.8} />
                      ) : (
                        <Bot className="size-3.5" strokeWidth={1.8} />
                      )}
                    </span>
                    <span className="min-w-0 flex-1">
                      <span className="flex items-center gap-4">
                        <span className="min-w-0 flex-[0_1_260px] truncate text-[13.5px] font-medium text-ink">
                          {item.kind === "workspace" ? (
                            <HighlightMatches text={item.workspace.name} query={trimmed} />
                          ) : item.kind === "file" ? (
                            <HighlightMatches text={item.entry.path} query={trimmed} />
                          ) : (
                            <HighlightMatches
                              text={item.session.title || "新对话"}
                              query={trimmed}
                            />
                          )}
                        </span>
                        <span className="hidden min-w-0 flex-1 truncate text-[12px] text-muted md:block">
                          {item.kind === "workspace"
                            ? `Local · ${item.workspace.folders[0] ?? ""}`
                            : meta}
                        </span>
                        <span className="shrink-0 text-[12px] tabular-nums text-muted">
                          {item.kind === "session" ? item.time : ""}
                        </span>
                      </span>
                      {item.kind === "session" && item.snippet && (
                        <span className="mt-1 block truncate text-[12px] leading-5 text-muted">
                          <HighlightMatches text={item.snippet} query={trimmed} />
                        </span>
                      )}
                    </span>
                  </button>
                );
              })}
            </div>
          ) : (
            <div className="flex h-full min-h-[180px] flex-col items-center justify-center gap-2 text-center text-[12.5px] text-faint">
              {searching ? (
                <>
                  <Loader2 className="size-4 animate-spin" strokeWidth={2} />
                  搜索中…
                </>
              ) : hasQuery ? (
                "没有找到相关内容"
              ) : tab === "files" ? (
                "输入关键词搜索文件"
              ) : (
                "还没有任务"
              )}
            </div>
          )}
        </div>

        <div className="flex shrink-0 items-center justify-between border-t border-line/70 px-4 py-2.5">
          <div className="flex items-center gap-1">
            {RESULT_TABS.map(({ id, label }) => (
              <button
                key={id}
                type="button"
                onClick={() => {
                  setTab(id);
                  inputRef.current?.focus();
                }}
                className={cn(
                  "rounded-lg px-3 py-1 text-[12.5px] font-medium transition",
                  tab === id
                    ? "bg-canvas text-ink"
                    : "text-muted hover:bg-canvas/60 hover:text-ink",
                )}
              >
                {label}
              </button>
            ))}
          </div>
          <span className="truncate pl-3 text-[12px] text-muted">
            当前工作区：{activeWorkspace?.name ?? "未选择"}
          </span>
        </div>
      </div>
    </Modal>
  );
}
