import { useEffect, useMemo, useState } from "react";
import {
  Folder,
  MessageSquareText,
  Plus,
  Search,
  Settings,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import type { Session } from "../lib/types";
import { baseName, cn, formatRelativeTime } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { BrandLockup } from "./Brand";

function SessionRow({
  session,
  active,
  onOpen,
  onDelete,
}: {
  session: Session;
  active: boolean;
  onOpen: () => void;
  onDelete: () => void;
}) {
  const [confirming, setConfirming] = useState(false);

  if (confirming) {
    return (
      <div className="flex items-center justify-between gap-2 rounded-xl bg-white/80 px-3 py-2.5 ring-1 ring-line">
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
          ? "bg-white shadow-[0_1px_2px_rgba(31,30,27,0.05)] ring-1 ring-line"
          : "hover:bg-white/55",
      )}
    >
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
        </div>
        <div className="mt-0.5 pl-3.5 text-[11px] leading-4 text-faint">
          {formatRelativeTime(session.updatedAt)}
        </div>
      </button>
      <button
        type="button"
        aria-label="删除会话"
        onClick={() => setConfirming(true)}
        className="mr-1.5 rounded-lg p-1.5 text-faint opacity-0 transition hover:bg-danger-soft hover:text-danger focus-visible:opacity-100 group-hover:opacity-100"
      >
        <Trash2 className="size-3.5" />
      </button>
    </div>
  );
}

export function Sidebar() {
  const sessions = useAppStore((state) => state.sessions);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const bootstrap = useAppStore((state) => state.bootstrap);
  const openSession = useAppStore((state) => state.openSession);
  const startDraft = useAppStore((state) => state.startDraft);
  const removeSession = useAppStore((state) => state.removeSession);
  const openSettings = useAppStore((state) => state.openSettings);
  const searchHits = useAppStore((state) => state.searchHits);
  const setSearchHits = useAppStore((state) => state.setSearchHits);

  const [query, setQuery] = useState("");
  const [searching, setSearching] = useState(false);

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
    if (!q) return sessions;
    return sessions.filter((session) => session.title.toLowerCase().includes(q));
  }, [query, sessions]);

  const workspaceName = bootstrap ? baseName(bootstrap.workspace) : "工作区";
  const configured = bootstrap?.settings.configured ?? false;
  const hasQuery = query.trim().length > 0;

  return (
    <aside className="flex h-full w-[268px] shrink-0 flex-col border-r border-line/80 bg-rail">
      <div className="px-5 pb-4 pt-5">
        <BrandLockup />
      </div>

      <div className="space-y-2.5 px-4">
        <button
          type="button"
          onClick={() => {
            setQuery("");
            startDraft();
          }}
          className="group flex w-full items-center gap-2.5 rounded-xl border border-line-strong/70 bg-white px-3 py-2.5 text-[13px] font-semibold text-ink shadow-[0_1px_2px_rgba(31,30,27,0.04)] transition hover:border-brand/35 hover:shadow-[0_5px_16px_-10px_rgba(27,92,75,0.55)] active:scale-[0.995]"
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
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="搜索会话与消息"
            aria-label="搜索会话与消息"
            className="w-full rounded-xl border border-transparent bg-white/45 py-2 pl-8 pr-7 text-[12.5px] text-ink outline-none transition placeholder:text-faint focus:border-line-strong/70 focus:bg-white/85"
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
      </div>

      <div className="mt-5 flex items-center justify-between px-5 pb-2">
        <span className="text-[10.5px] font-semibold uppercase tracking-[0.14em] text-faint">
          {hasQuery ? "搜索结果" : "最近任务"}
        </span>
        {!hasQuery && sessions.length > 0 && (
          <span className="text-[10.5px] font-medium text-faint">{sessions.length}</span>
        )}
      </div>

      <div className="scroll-thin min-h-0 flex-1 space-y-1 overflow-y-auto px-3 pb-3">
        {filteredSessions.map((session) => (
          <SessionRow
            key={session.id}
            session={session}
            active={session.id === activeSessionId}
            onOpen={() => {
              setQuery("");
              void openSession(session.id);
            }}
            onDelete={() => void removeSession(session.id)}
          />
        ))}

        {!hasQuery && sessions.length === 0 && (
          <div className="px-3 pt-6 text-center">
            <p className="text-[12px] leading-5 text-muted">还没有任务。</p>
            <p className="text-[11.5px] leading-5 text-faint">点上方「新建任务」开始。</p>
          </div>
        )}

        {hasQuery && (
          <div className="pt-1">
            <div className="flex items-center gap-1.5 px-2 pb-1.5 pt-2 text-[10.5px] font-semibold uppercase tracking-[0.12em] text-faint">
              <MessageSquareText className="size-3" />
              消息匹配
              {searching && <span className="font-normal normal-case tracking-normal">搜索中…</span>}
            </div>
            {searchHits && searchHits.length > 0 ? (
              <div className="space-y-1">
                {searchHits.map((hit) => (
                  <button
                    key={hit.messageId}
                    type="button"
                    onClick={() => {
                      setQuery("");
                      void openSession(hit.sessionId);
                    }}
                    className="block w-full rounded-xl px-3 py-2.5 text-left transition hover:bg-white/60"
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

      <div className="space-y-1.5 border-t border-line/80 p-3">
        <button
          type="button"
          onClick={openSettings}
          className="flex w-full items-center gap-2.5 rounded-xl border border-line/80 bg-white/50 px-3 py-2.5 text-left transition hover:bg-white"
        >
          <span className="flex size-7 shrink-0 items-center justify-center rounded-lg bg-brand-soft text-brand">
            <Folder className="size-3.5" strokeWidth={1.9} />
          </span>
          <span className="min-w-0 flex-1">
            <span className="block text-[10.5px] leading-4 text-faint">当前工作区</span>
            <span className="block truncate text-[12.5px] font-medium leading-4 text-ink-soft">
              {workspaceName}
            </span>
          </span>
        </button>

        <button
          type="button"
          onClick={openSettings}
          className="flex w-full items-center gap-2 rounded-xl px-3 py-2 text-[12.5px] font-medium text-ink-soft transition hover:bg-white/60"
        >
          <Settings className="size-4 text-muted" strokeWidth={1.8} />
          设置
          <span className="ml-auto flex items-center gap-1.5">
            {!configured && bootstrap ? (
              <span className="flex items-center gap-1 rounded-full bg-amber-soft px-2 py-0.5 text-[10.5px] font-medium text-amber">
                <span className="size-1.5 rounded-full bg-amber" />
                未配置模型
              </span>
            ) : (
              <kbd className="rounded-md border border-line bg-white/60 px-1.5 py-0.5 font-sans text-[10px] font-medium text-faint">
                ⌘,
              </kbd>
            )}
          </span>
        </button>
      </div>
    </aside>
  );
}
