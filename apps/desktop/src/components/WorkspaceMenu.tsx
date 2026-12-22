import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown, CircleSlash, FolderPlus } from "lucide-react";
import type { Workspace } from "../lib/types";
import { cn } from "../lib/utils";
import { WorkspaceIcon } from "./WorkspaceIcon";

interface WorkspaceMenuProps {
  workspace: Workspace | null;
  workspaces: Workspace[];
  selectable: boolean;
  onSelect: (workspaceId: string | null) => void;
  onCreate: () => void;
}

export function WorkspaceMenu({
  workspace,
  workspaces,
  selectable,
  onSelect,
  onCreate,
}: WorkspaceMenuProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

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

  useEffect(() => {
    if (!selectable) setOpen(false);
  }, [selectable]);

  const pick = (workspaceId: string | null) => {
    setOpen(false);
    onSelect(workspaceId);
  };

  return (
    <div ref={rootRef} className="relative min-w-0">
      {workspace && !selectable ? (
        <span
          title={workspace.folders.join("\n")}
          className="inline-flex h-[26px] max-w-[200px] min-w-0 items-center gap-1.5 rounded-lg bg-canvas px-2 text-[12px] text-muted"
        >
          <WorkspaceIcon icon={workspace.icon} color={workspace.color} className="size-3.5 shrink-0" />
          <span className="truncate">{workspace.name}</span>
        </span>
      ) : (
        <button
          type="button"
          aria-haspopup={selectable ? "listbox" : undefined}
          aria-expanded={selectable ? open : undefined}
          onClick={() => {
            if (selectable) setOpen((value) => !value);
            else onCreate();
          }}
          title={selectable ? "选择工作区" : "新建工作区并添加文件夹"}
          className={cn(
            "inline-flex h-[26px] max-w-[200px] min-w-0 items-center gap-1.5 rounded-lg px-2 text-[12px] transition",
            workspace
              ? "bg-canvas text-muted hover:bg-rail hover:text-ink"
              : "border border-dashed border-line-strong text-muted hover:border-brand/45 hover:text-ink",
          )}
        >
          {workspace ? (
            <WorkspaceIcon icon={workspace.icon} color={workspace.color} className="size-3.5 shrink-0" />
          ) : (
            <FolderPlus className="size-3.5 shrink-0" strokeWidth={1.8} />
          )}
          <span className="truncate">{workspace ? workspace.name : "选择工作区"}</span>
          {selectable && (
            <ChevronDown
              className={cn("size-3 shrink-0 transition-transform", open && "rotate-180")}
              strokeWidth={1.9}
            />
          )}
        </button>
      )}

      {selectable && open && (
        <div
          role="listbox"
          aria-label="选择工作区"
          className="scroll-thin absolute bottom-full left-0 z-30 mb-2 max-h-[280px] w-[260px] overflow-y-auto rounded-2xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(15,23,42,0.55)]"
        >
          <button
            type="button"
            role="option"
            aria-selected={!workspace}
            onClick={() => pick(null)}
            className={cn(
              "flex w-full items-center gap-2 rounded-xl px-2.5 py-2 text-left transition",
              !workspace ? "bg-canvas" : "hover:bg-canvas/70",
            )}
          >
            <CircleSlash className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
            <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-ink-soft">
              不指定工作区
            </span>
            {!workspace && <Check className="size-3.5 shrink-0 text-ink" strokeWidth={2.1} />}
          </button>

          {workspaces.length > 0 && <div className="my-1 h-px bg-line/70" />}

          {workspaces.map((item) => {
            const active = item.id === workspace?.id;
            return (
              <button
                key={item.id}
                type="button"
                role="option"
                aria-selected={active}
                onClick={() => pick(item.id)}
                title={item.folders.join("\n")}
                className={cn(
                  "flex w-full items-center gap-2 rounded-xl px-2.5 py-2 text-left transition",
                  active ? "bg-canvas" : "hover:bg-canvas/70",
                )}
              >
                <WorkspaceIcon
                  icon={item.icon}
                  color={item.color}
                  className="size-3.5 shrink-0"
                />
                <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-ink-soft">
                  {item.name}
                </span>
                {active && <Check className="size-3.5 shrink-0 text-ink" strokeWidth={2.1} />}
              </button>
            );
          })}

          <div className="my-1 h-px bg-line/70" />
          <button
            type="button"
            onClick={() => {
              setOpen(false);
              onCreate();
            }}
            className="flex w-full items-center gap-2 rounded-xl px-2.5 py-2 text-left text-[12.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink"
          >
            <FolderPlus className="size-3.5 shrink-0" strokeWidth={1.8} />
            新建工作区
          </button>
        </div>
      )}
    </div>
  );
}
