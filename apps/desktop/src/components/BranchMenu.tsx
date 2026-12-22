import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown, GitBranch, Search } from "lucide-react";
import { api } from "../lib/api";
import type { GitBranchInfo, Workspace } from "../lib/types";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

export function BranchMenu({ workspace }: { workspace: Workspace }) {
  const showToast = useAppStore((state) => state.showToast);
  const [info, setInfo] = useState<GitBranchInfo | null>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [switching, setSwitching] = useState(false);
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
    setInfo(null);
    void loadInfo();
    return () => {
      requestRef.current += 1;
    };
  }, [workspace.id]);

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

  if (!info?.isRepo || info.branches.length === 0) return null;

  const currentLabel = info.current ?? "HEAD";
  const keyword = query.trim().toLowerCase();
  const filtered = keyword
    ? info.branches.filter((branch) => branch.toLowerCase().includes(keyword))
    : info.branches;

  const toggle = () => {
    if (open) {
      setOpen(false);
      return;
    }
    setQuery("");
    setOpen(true);
    void loadInfo();
  };

  const checkout = async (branch: string) => {
    if (switching) return;
    if (branch === info.current) {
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

  return (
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
          className="absolute bottom-full left-0 z-30 mb-2 flex w-[248px] flex-col overflow-hidden rounded-2xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(20,18,14,0.55)]"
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
        </div>
      )}
    </div>
  );
}
