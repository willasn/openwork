import { useEffect, useState } from "react";
import { ExternalLink, FileDiff, FileText, Loader2, RotateCcw, X } from "lucide-react";
import { api } from "../lib/api";
import type { DiffHunk, FileChange, FileChangeDiff } from "../lib/types";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";

const EMPTY_FILES: FileChange[] = [];
const headerButton =
  "inline-flex shrink-0 items-center gap-1 rounded-lg px-2 py-1 text-[11.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-60";

export function DiffReviewDialog() {
  const review = useAppStore((state) => state.diffReview);
  if (!review) return null;
  return <DiffReviewContent key={review.taskId} taskId={review.taskId} initialPath={review.path} />;
}

function DiffReviewContent({
  taskId,
  initialPath,
}: {
  taskId: string;
  initialPath: string | null;
}) {
  const close = useAppStore((state) => state.closeDiffReview);
  const files = useAppStore((state) => {
    const task = state.tasks.find((item) => item.id === taskId);
    return task?.fileChanges ?? EMPTY_FILES;
  });
  const openFile = useAppStore((state) => state.requestOpenWorkspaceFile);
  const revertTaskFiles = useAppStore((state) => state.revertTaskFiles);
  const revertChangeHunk = useAppStore((state) => state.revertChangeHunk);

  const [selectedPath, setSelectedPath] = useState<string | null>(() =>
    initialPath && files.some((file) => file.path === initialPath)
      ? initialPath
      : (files[0]?.path ?? null),
  );
  const [diff, setDiff] = useState<FileChangeDiff | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);
  const [busyHunk, setBusyHunk] = useState<string | null>(null);
  const [busyFile, setBusyFile] = useState(false);

  useEffect(() => {
    if (files.length === 0) {
      setSelectedPath(null);
      return;
    }
    if (!selectedPath || !files.some((file) => file.path === selectedPath)) {
      setSelectedPath(files[0].path);
    }
  }, [files, selectedPath]);

  useEffect(() => {
    if (files.length === 0) close();
  }, [files.length, close]);

  useEffect(() => {
    if (!selectedPath) {
      setDiff(null);
      setError(null);
      setLoading(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setError(null);
    api
      .getFileChangeDiff(taskId, selectedPath)
      .then((result) => {
        if (cancelled) return;
        setDiff(result);
        setLoading(false);
      })
      .catch((err) => {
        if (cancelled) return;
        setDiff(null);
        setError(errorMessage(err));
        setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [taskId, selectedPath, revision]);

  const totalAdded = files.reduce((sum, file) => sum + file.added, 0);
  const totalRemoved = files.reduce((sum, file) => sum + file.removed, 0);
  const selectedChange = files.find((file) => file.path === selectedPath) ?? null;

  const handleRevertHunk = async (hunkId: string) => {
    if (!selectedPath || busyHunk || busyFile) return;
    setBusyHunk(hunkId);
    try {
      const ok = await revertChangeHunk(taskId, selectedPath, hunkId);
      if (ok) setRevision((value) => value + 1);
    } finally {
      setBusyHunk(null);
    }
  };

  const handleRevertFile = async () => {
    if (!selectedPath || busyFile || busyHunk) return;
    setBusyFile(true);
    try {
      await revertTaskFiles(taskId, selectedPath);
    } finally {
      setBusyFile(false);
    }
  };

  const handleOpenFile = () => {
    if (!selectedPath) return;
    openFile(selectedPath);
    close();
  };

  return (
    <Modal onClose={close} className="max-w-[1040px]" label="变更审阅">
      <div className="flex h-[min(80vh,680px)] overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_24px_70px_-28px_rgba(15,23,42,0.6)]">
        <aside className="flex w-[236px] shrink-0 flex-col border-r border-line bg-panel/50">
          <div className="flex h-11 shrink-0 items-center justify-between gap-2 border-b border-line px-3">
            <span className="flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
              <FileDiff className="size-3.5 text-muted" strokeWidth={1.9} />
              变更审阅
            </span>
            <button
              type="button"
              aria-label="关闭"
              title="关闭"
              onClick={close}
              className="flex size-7 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
            >
              <X className="size-3.5" />
            </button>
          </div>
          <div className="flex shrink-0 items-center gap-2 px-3 py-2 text-[11px] text-muted">
            <span>{files.length} 个文件</span>
            <span className="text-emerald-600">+{totalAdded}</span>
            <span className="text-red-500">-{totalRemoved}</span>
          </div>
          <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-1.5 pb-2">
            {files.map((file) => {
              const active = file.path === selectedPath;
              return (
                <button
                  key={file.path}
                  type="button"
                  title={file.path}
                  onClick={() => setSelectedPath(file.path)}
                  className={cn(
                    "flex w-full items-center gap-1.5 rounded-lg px-2 py-1.5 text-left transition",
                    active ? "bg-canvas text-ink" : "text-ink-soft hover:bg-canvas/70",
                  )}
                >
                  <FileText className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
                  <span
                    className={cn(
                      "min-w-0 flex-1 truncate font-mono text-[11.5px]",
                      file.deleted && "line-through text-muted",
                    )}
                  >
                    {file.path}
                  </span>
                  <span className="shrink-0 text-[10.5px] font-medium text-emerald-600">
                    +{file.added}
                  </span>
                  <span className="shrink-0 text-[10.5px] font-medium text-red-500">
                    -{file.removed}
                  </span>
                </button>
              );
            })}
          </div>
        </aside>
        <section className="flex min-h-0 min-w-0 flex-1 flex-col">
          <header className="flex h-11 shrink-0 items-center gap-2 border-b border-line px-3.5">
            <span
              className="min-w-0 flex-1 truncate font-mono text-[12px] font-medium text-ink"
              title={selectedPath ?? undefined}
            >
              {selectedPath ?? ""}
            </span>
            {selectedChange && !selectedChange.deleted && (
              <button type="button" onClick={handleOpenFile} className={headerButton}>
                <ExternalLink className="size-3.5" strokeWidth={1.8} />
                打开文件
              </button>
            )}
            {selectedChange && selectedChange.reversible !== false && (
              <button
                type="button"
                disabled={busyFile || Boolean(busyHunk)}
                onClick={() => void handleRevertFile()}
                className={headerButton}
              >
                {busyFile ? (
                  <Loader2 className="size-3.5 animate-spin" />
                ) : (
                  <RotateCcw className="size-3.5" strokeWidth={1.8} />
                )}
                {busyFile ? "还原中…" : "还原文件"}
              </button>
            )}
          </header>
          <div className="scroll-thin min-h-0 flex-1 overflow-auto bg-surface">
            {loading ? (
              <div className="flex h-full items-center justify-center gap-2 text-[12px] text-faint">
                <Loader2 className="size-3.5 animate-spin" />
                加载中…
              </div>
            ) : error ? (
              <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center">
                <span className="text-[12px] text-danger">{error}</span>
                <button
                  type="button"
                  onClick={() => setRevision((value) => value + 1)}
                  className="rounded-lg border border-line px-2.5 py-1 text-[11.5px] text-ink-soft transition hover:bg-canvas"
                >
                  重试
                </button>
              </div>
            ) : !diff || !diff.reversible ? (
              <div className="flex h-full items-center justify-center text-[12px] text-faint">
                该文件未保留快照，无法查看差异
              </div>
            ) : diff.hunks.length === 0 ? (
              <div className="flex h-full items-center justify-center text-[12px] text-faint">
                没有差异
              </div>
            ) : (
              diff.hunks.map((hunk) => (
                <HunkBlock
                  key={hunk.id}
                  hunk={hunk}
                  busy={busyHunk === hunk.id}
                  disabled={Boolean(busyHunk) || busyFile}
                  onRevert={() => void handleRevertHunk(hunk.id)}
                />
              ))
            )}
          </div>
        </section>
      </div>
    </Modal>
  );
}

function HunkBlock({
  hunk,
  busy,
  disabled,
  onRevert,
}: {
  hunk: DiffHunk;
  busy: boolean;
  disabled: boolean;
  onRevert: () => void;
}) {
  return (
    <div className="border-b border-line/60 last:border-0">
      <div className="sticky top-0 z-10 flex h-8 items-center justify-between gap-2 border-b border-line/60 bg-panel/90 px-3 backdrop-blur-[2px]">
        <span className="font-mono text-[11px] text-faint">
          {`@@ -${hunk.oldStart},${hunk.oldLines} +${hunk.newStart},${hunk.newLines} @@`}
        </span>
        <button
          type="button"
          title="回退这处修改为修改前内容"
          disabled={disabled}
          onClick={onRevert}
          className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium text-muted transition hover:bg-surface hover:text-ink disabled:opacity-60"
        >
          {busy ? (
            <Loader2 className="size-3 animate-spin" />
          ) : (
            <RotateCcw className="size-3" strokeWidth={1.8} />
          )}
          回退
        </button>
      </div>
      <div className="font-mono text-[11.5px] leading-[20px]">
        {hunk.lines.map((line, index) => {
          const text = line.text.replace(/\r?\n$/, "");
          return (
            <div
              key={index}
              className={cn(
                "flex w-max min-w-full items-start",
                line.kind === "insert" && "bg-emerald-500/[0.09]",
                line.kind === "delete" && "bg-red-500/[0.08]",
              )}
            >
              <span className="w-11 shrink-0 select-none pr-2 text-right text-[10.5px] tabular-nums text-faint">
                {line.oldLine ?? ""}
              </span>
              <span className="w-11 shrink-0 select-none pr-2 text-right text-[10.5px] tabular-nums text-faint">
                {line.newLine ?? ""}
              </span>
              <span
                className={cn(
                  "w-4 shrink-0 select-none text-center",
                  line.kind === "insert"
                    ? "text-emerald-600"
                    : line.kind === "delete"
                      ? "text-red-500"
                      : "text-transparent",
                )}
              >
                {line.kind === "insert" ? "+" : line.kind === "delete" ? "-" : " "}
              </span>
              <span className="min-h-[20px] whitespace-pre pr-5 text-ink-soft">
                {text || "\u00a0"}
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
