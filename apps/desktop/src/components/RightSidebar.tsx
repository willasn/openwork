import { useEffect, useState, type ComponentType } from "react";
import { FolderTree, Globe, SquareTerminal, X } from "lucide-react";
import { cn } from "../lib/utils";
import { useAppStore, type RightPanelTab } from "../store/useAppStore";
import { BrowserPanel } from "./BrowserPanel";
import { FilesPanel } from "./FilesPanel";
import { TerminalPanel } from "./TerminalPanel";

const TABS: {
  id: RightPanelTab;
  label: string;
  icon: ComponentType<{ className?: string; strokeWidth?: number }>;
}[] = [
  { id: "files", label: "文件", icon: FolderTree },
  { id: "browser", label: "浏览器", icon: Globe },
  { id: "terminal", label: "终端", icon: SquareTerminal },
];

export function RightSidebar() {
  const tab = useAppStore((state) => state.rightPanelTab);
  const setTab = useAppStore((state) => state.setRightPanelTab);
  const setOpen = useAppStore((state) => state.setRightPanelOpen);
  const workspaceId = useAppStore((state) => state.bootstrap?.activeWorkspaceId ?? null);
  const [visited, setVisited] = useState<Set<RightPanelTab>>(() => new Set([tab]));

  useEffect(() => {
    setVisited((previous) => {
      if (previous.has(tab)) return previous;
      const next = new Set(previous);
      next.add(tab);
      return next;
    });
  }, [tab]);

  return (
    <aside
      aria-label="右侧栏"
      style={{ width: "var(--right-panel-width)" }}
      className="flex h-full shrink-0 flex-col overflow-hidden rounded-[16px] bg-surface ring-1 ring-line/70"
    >
      <header
        data-tauri-drag-region="deep"
        className="flex h-[58px] shrink-0 items-center gap-2 border-b border-line/80 px-2.5"
      >
        <div className="flex min-w-0 flex-1 rounded-xl border border-line/70 bg-canvas p-0.5">
          {TABS.map((item) => {
            const Icon = item.icon;
            const active = tab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                aria-pressed={active}
                title={item.id === "browser" ? "内置浏览器" : undefined}
                onClick={() => setTab(item.id)}
                className={cn(
                  "flex min-w-0 flex-1 items-center justify-center gap-1.5 rounded-[10px] px-2 py-1.5 text-[12px] font-medium transition",
                  active
                    ? "bg-white text-ink shadow-[0_1px_2px_rgba(31,30,27,0.08)]"
                    : "text-muted hover:text-ink",
                )}
              >
                <Icon className="size-3.5 shrink-0" strokeWidth={1.8} />
                <span className="truncate">{item.label}</span>
              </button>
            );
          })}
        </div>
        <button
          type="button"
          aria-label="关闭右侧栏"
          title="关闭右侧栏"
          onClick={() => setOpen(false)}
          className="flex size-8 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
        >
          <X className="size-4" strokeWidth={1.8} />
        </button>
      </header>

      <div className="relative min-h-0 flex-1 overflow-hidden">
        <div
          className={cn(
            "absolute inset-0 flex flex-col",
            tab !== "files" && "hidden",
          )}
        >
          <FilesPanel active={tab === "files"} />
        </div>
        {visited.has("browser") && (
          <div
            className={cn(
              "absolute inset-0 flex flex-col",
              tab !== "browser" && "hidden",
            )}
          >
            <BrowserPanel active={tab === "browser"} />
          </div>
        )}
        {visited.has("terminal") && (
          <div
            className={cn(
              "absolute inset-0 flex flex-col",
              tab !== "terminal" && "hidden",
            )}
          >
            <TerminalPanel workspaceId={workspaceId} />
          </div>
        )}
      </div>
    </aside>
  );
}
