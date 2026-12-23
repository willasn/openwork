import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown, FolderOpen, GitBranch, GitFork, Search, SquareTerminal, Trash2 } from "lucide-react";
import { api } from "../lib/api";
import type { GitBranchInfo, Session, Workspace } from "../lib/types";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";

type ConfirmKind = "enable" | "remove" | null;

export function BranchMenu({
  workspace,
  session,
}: {
  workspace: Workspace;
  session: Session | null;
}) {
  const showToast = useAppStore((state) => state.showToast);
  const draftWorktree = useAppStore((state) => state.draftWorktree);
  const setDraftWorktree = useAppStore((state) => state.setDraftWorktree);
  const enableWorktree = useAppStore((state) => state.enableWorktree);
  const removeWorktree = useAppStore((state) => state.removeWorktree);
  const openWorktree = useAppStore((state) => state.openWorktree);
  const [info, setInfo] = useState<GitBranchInfo | null>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [switching, setSwitching] = useState(false);
  const [confirm, setConfirm] = useState<ConfirmKind>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const requestRef = useRef(0);

  const loadInfo = async () => {
    const requestId = ++requestRef.current;
    try {
      const next = await api.gitRepoInfo(workspace.id);
      if (requestId === requestRef.current) setInfo(next);
    } catch {
      if (requestId === requestRef.current) setInfo(null);
    }
  };

  useEffect(() => {
    setOpen(false);
    setQuery("");
    setSwitching(false);
    setConfirm(null);
    setInfo(null);
    void loadInfo();
    return () => {
      requestRef.current += 1;
    };
  }, [workspace.id]);

  useEffect(() => {
    setOpen(false);
    setQuery("");
    setConfirm(null);
    void loadInfo();
  }, [session?.id, session?.worktreePath]);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  const worktreeActive = Boolean(session?.worktreePath && session?.worktreeBranch);
  const draftMode = session === null;
  const draftWorktreeActive = draftMode && draftWorktree;

  const currentLabel = info?.current ?? "HEAD";
  const keyword = query.trim().toLowerCase();
  const filtered = keyword && info
    ? info.branches.filter((branch) => branch.toLowerCase().includes(keyword))
    : (info?.branches ?? []);

  const toggle = () => {
    if (open) {
      setOpen(false);
      return;
    }
    setQuery("");
    setOpen(true);
    if (!worktreeActive && !draftWorktreeActive) void loadInfo();
  };

  const checkout = async (branch: string) => {
    if (switching) return;
    if (branch === info?.current) {
      setOpen(false);
      return;
    }
    setSwitching(true);
    try {
      const next = await api.gitCheckoutBranch(workspace.id, branch);
      setInfo(next);
      setOpen(false);
    } catch (error) {
      showToast(errorMessage(error), "error");
    } finally {
      setSwitching(false);
    }
  };

  const confirmAction = () => {
    const kind = confirm;
    setConfirm(null);
    if (kind === "enable") {
      if (draftMode) {
        setDraftWorktree(true);
      } else if (session) {
        void enableWorktree(session.id);
      }
    } else if (kind === "remove" && session) {
      void removeWorktree(session.id);
    }
  };

  // Session worktree pill and menu.
  if (worktreeActive && session) {
    const branch = session.worktreeBranch ?? "";
    return (
      <>
        <div ref={rootRef} className="relative min-w-0">
          <button
            type="button"
            aria-haspopup="menu"
            aria-expanded={open}
            aria-label={`工作树分支：${branch}`}
            title={`独立工作树：${branch}`}
            onClick={toggle}
            className={cn(
              "inline-flex h-[26px] max-w-[200px] min-w-0 items-center gap-1.5 rounded-lg px-2 text-[12px] transition",
              open ? "bg-rail text-ink" : "bg-canvas text-muted hover:bg-rail hover:text-ink",
            )}
          >
            <GitFork className="size-3.5 shrink-0" strokeWidth={1.8} />
            <span className="truncate">{branch}</span>
            <ChevronDown
              className={cn("size-3 shrink-0 transition-transform", open && "rotate-180")}
              strokeWidth={1.9}
            />
          </button>
          {open && (
            <div
              role="menu"
              aria-label="工作树操作"
              className="absolute bottom-full left-0 z-30 mb-2 flex w-[224px] flex-col overflow-hidden rounded-2xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(15,23,42,0.55)]"
            >
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  setOpen(false);
                  void openWorktree(session.id, "finder");
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2 py-1.5 text-left text-[13px] text-ink-soft transition hover:bg-canvas hover:text-ink"
              >
                <FolderOpen className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
                <span className="min-w-0 flex-1 truncate">打开工作树目录</span>
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  setOpen(false);
                  void openWorktree(session.id, "terminal");
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2 py-1.5 text-left text-[13px] text-ink-soft transition hover:bg-canvas hover:text-ink"
              >
                <SquareTerminal className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
                <span className="min-w-0 flex-1 truncate">在终端中打开</span>
              </button>
              <div className="my-1 h-px bg-line/70" />
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  setOpen(false);
                  setConfirm("remove");
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2 py-1.5 text-left text-[13px] text-danger transition hover:bg-danger-soft"
              >
                <Trash2 className="size-3.5 shrink-0" strokeWidth={1.8} />
                <span className="min-w-0 flex-1 truncate">移除工作树</span>
              </button>
            </div>
          )}
        </div>
        {confirm && (
          <WorktreeConfirmModal
            kind={confirm}
            baseLabel={session.worktreeBase ?? undefined}
            onCancel={() => setConfirm(null)}
            onConfirm={confirmAction}
          />
        )}
      </>
    );
  }

  if (draftWorktreeActive) {
    return (
      <div ref={rootRef} className="relative min-w-0">
        <button
          type="button"
          aria-haspopup="menu"
          aria-expanded={open}
          aria-label="独立工作树"
          title="独立工作树"
          onClick={toggle}
          className={cn(
            "inline-flex h-[26px] max-w-[200px] min-w-0 items-center gap-1.5 rounded-lg px-2 text-[12px] transition",
            open ? "bg-rail text-ink" : "bg-canvas text-ink-soft hover:bg-rail",
          )}
        >
          <GitFork className="size-3.5 shrink-0" strokeWidth={1.8} />
          <span className="truncate">独立工作树</span>
          <ChevronDown
            className={cn("size-3 shrink-0 transition-transform", open && "rotate-180")}
            strokeWidth={1.9}
          />
        </button>
        {open && (
          <div
            role="menu"
            aria-label="工作树操作"
            className="absolute bottom-full left-0 z-30 mb-2 flex w-[208px] flex-col overflow-hidden rounded-2xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(15,23,42,0.55)]"
          >
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                setOpen(false);
                setDraftWorktree(false);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2 py-1.5 text-left text-[13px] text-ink-soft transition hover:bg-canvas hover:text-ink"
            >
              <GitBranch className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
              <span className="min-w-0 flex-1 truncate">取消独立工作树</span>
            </button>
          </div>
        )}
      </div>
    );
  }

  if (!info?.isRepo || info.branches.length === 0) return null;

  return (
    <>
      <div ref={rootRef} className="relative min-w-0">
        <button
          type="button"
          aria-haspopup="listbox"
          aria-expanded={open}
          aria-label={`当前分支：${currentLabel}`}
          title={`当前分支：${currentLabel}`}
          onClick={toggle}
          className={cn(
            "inline-flex h-[26px] max-w-[180px] min-w-0 items-center gap-1.5 rounded-lg px-2 text-[12px] transition",
            open ? "bg-rail text-ink" : "bg-canvas text-muted hover:bg-rail hover:text-ink",
          )}
        >
          <GitBranch className="size-3.5 shrink-0" strokeWidth={1.8} />
          <span className="truncate">{currentLabel}</span>
          <ChevronDown
            className={cn("size-3 shrink-0 transition-transform", open && "rotate-180")}
            strokeWidth={1.9}
          />
        </button>

        {open && (
          <div
            role="listbox"
            aria-label="切换分支"
            className="absolute bottom-full left-0 z-30 mb-2 flex w-[248px] flex-col overflow-hidden rounded-2xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(15,23,42,0.55)]"
          >
            <div className="relative">
              <Search
                className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-faint"
                strokeWidth={1.8}
              />
              <input
                autoFocus
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="搜索分支"
                aria-label="搜索分支"
                className="w-full rounded-xl border border-transparent bg-canvas py-1.5 pl-8 pr-2.5 text-[12.5px] text-ink outline-none transition placeholder:text-faint focus:border-line-strong/60 focus:bg-surface"
              />
            </div>
            <div className="px-2 pb-1 pt-2.5 text-[11.5px] font-semibold text-muted">本地分支</div>
            <div className="scroll-thin max-h-[220px] space-y-0.5 overflow-y-auto">
              {filtered.map((branch) => {
                const active = branch === info.current;
                return (
                  <button
                    key={branch}
                    type="button"
                    role="option"
                    aria-selected={active}
                    disabled={switching}
                    onClick={() => void checkout(branch)}
                    className={cn(
                      "flex w-full items-center gap-2 rounded-xl px-2 py-1.5 text-left text-[13px] transition disabled:opacity-60",
                      active ? "text-ink" : "text-ink-soft hover:bg-canvas hover:text-ink",
                    )}
                  >
                    <GitBranch className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
                    <span className="min-w-0 flex-1 truncate font-medium">{branch}</span>
                    {active && <Check className="size-3.5 shrink-0 text-ink" strokeWidth={2.1} />}
                  </button>
                );
              })}
              {filtered.length === 0 && (
                <div className="px-2 py-3 text-center text-[12px] text-faint">没有匹配的分支</div>
              )}
            </div>
            {info.worktreeSupported && (
              <>
                <div className="my-1 h-px bg-line/70" />
                <button
                  type="button"
                  onClick={() => {
                    setOpen(false);
                    setConfirm("enable");
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2 py-1.5 text-left text-[13px] text-ink-soft transition hover:bg-canvas hover:text-ink"
                >
                  <GitFork className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
                  <span className="min-w-0 flex-1 truncate">使用独立工作树</span>
                </button>
              </>
            )}
          </div>
        )}
      </div>
      {confirm && (
        <WorktreeConfirmModal
          kind={confirm}
          baseLabel={info.current ?? undefined}
          onCancel={() => setConfirm(null)}
          onConfirm={confirmAction}
        />
      )}
    </>
  );
}

function WorktreeConfirmModal({
  kind,
  baseLabel,
  onCancel,
  onConfirm,
}: {
  kind: "enable" | "remove";
  baseLabel?: string;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const enable = kind === "enable";
  return (
    <Modal onClose={onCancel} className="max-w-[390px]">
      <div className="rounded-2xl border border-line bg-surface p-5 shadow-[0_32px_90px_-36px_rgba(15,23,42,0.6)]">
        <h2 className="text-[15px] font-semibold text-ink">
          {enable ? "使用独立工作树" : "移除工作树"}
        </h2>
        <p className="mt-1.5 text-[12.5px] leading-[1.7] text-muted">
          {enable
            ? `从 ${baseLabel ?? "当前分支"} 的最新提交创建；未提交的修改与依赖不会带入。`
            : "已提交的改动会保留，未提交的修改会阻止移除。"}
        </p>
        <div className="mt-5 flex justify-end gap-2">
          <button
            type="button"
            onClick={onCancel}
            className="rounded-xl px-3.5 py-1.5 text-[12.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink"
          >
            取消
          </button>
          <button
            type="button"
            onClick={onConfirm}
            className={cn(
              "rounded-xl px-3.5 py-1.5 text-[12.5px] font-medium text-white transition",
              enable ? "bg-brand hover:bg-brand-strong" : "bg-danger hover:brightness-95",
            )}
          >
            {enable ? "启用" : "移除"}
          </button>
        </div>
      </div>
    </Modal>
  );
}
