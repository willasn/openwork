import { useState } from "react";
import { Activity, ChevronDown, ChevronRight, Loader2, Square } from "lucide-react";
import { cn, formatRelativeTime } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

export function ProcessPanel() {
  const processes = useAppStore((state) => state.processes);
  const stopProcess = useAppStore((state) => state.stopProcess);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [stopping, setStopping] = useState<string | null>(null);

  if (processes.length === 0) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center text-[12.5px] text-muted">
        <Activity className="size-5 text-faint" strokeWidth={1.7} />
        当前会话没有后台进程
      </div>
    );
  }

  return (
    <div className="scroll-thin flex h-full flex-col gap-2 overflow-y-auto p-3">
      {processes.map((proc) => {
        const open = !collapsed[proc.id];
        const running = proc.status === "running";
        return (
          <div key={proc.id} className="overflow-hidden rounded-xl border border-line bg-surface">
            <div className="flex items-center gap-2 px-3 py-2">
              <button
                type="button"
                onClick={() => setCollapsed((prev) => ({ ...prev, [proc.id]: open }))}
                className="flex min-w-0 flex-1 items-center gap-2 text-left"
              >
                {open ? (
                  <ChevronDown className="size-3.5 shrink-0 text-faint" strokeWidth={2} />
                ) : (
                  <ChevronRight className="size-3.5 shrink-0 text-faint" strokeWidth={2} />
                )}
                <span
                  className={cn(
                    "size-2 shrink-0 rounded-full",
                    running ? "bg-brand" : "bg-line-strong",
                  )}
                />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[12px] font-medium text-ink" title={proc.label}>
                    {proc.label}
                  </span>
                  <span
                    className="block truncate font-mono text-[10.5px] text-faint"
                    title={proc.command}
                  >
                    {proc.command}
                  </span>
                </span>
              </button>
              <span className="shrink-0 text-[10.5px] tabular-nums text-faint">
                {running
                  ? formatRelativeTime(proc.startedAt)
                  : proc.exitCode != null
                    ? `退出码 ${proc.exitCode}`
                    : "已退出"}
              </span>
              {running && (
                <button
                  type="button"
                  title="结束进程"
                  aria-label={`结束进程 ${proc.label}`}
                  disabled={stopping === proc.id}
                  onClick={async () => {
                    setStopping(proc.id);
                    try {
                      await stopProcess(proc.id);
                    } finally {
                      setStopping(null);
                    }
                  }}
                  className="flex size-6 shrink-0 items-center justify-center rounded-md text-muted transition hover:bg-danger-soft hover:text-danger disabled:opacity-50"
                >
                  {stopping === proc.id ? (
                    <Loader2 className="size-3 animate-spin" strokeWidth={2} />
                  ) : (
                    <Square className="size-3" fill="currentColor" strokeWidth={0} />
                  )}
                </button>
              )}
            </div>
            {open && (
              <pre className="scroll-thin max-h-[260px] overflow-auto whitespace-pre-wrap break-all border-t border-line/70 bg-[#18231f] px-3 py-2 font-mono text-[11px] leading-[1.6] text-[#e8f0ec]">
                {proc.output.trim() ? proc.output : "（暂无输出）"}
              </pre>
            )}
          </div>
        );
      })}
    </div>
  );
}
