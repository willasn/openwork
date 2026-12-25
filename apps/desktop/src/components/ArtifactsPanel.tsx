import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  File,
  FileCode,
  FileImage,
  FileSpreadsheet,
  FileText,
  Film,
  FolderOpen,
  Loader2,
  PackageOpen,
  Presentation,
  RefreshCw,
  RotateCcw,
} from "lucide-react";
import { api } from "../lib/api";
import type { Artifact, ArtifactPreview } from "../lib/types";
import { cn, errorMessage, fileExtension, formatBytes } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Markdown } from "./Markdown";
import { Modal } from "./Modal";

const MAX_TABLE_ROWS = 500;

export function artifactIcon(name: string) {
  const ext = fileExtension(name);
  if (["xlsx", "xls", "xlsm", "ods", "csv", "tsv"].includes(ext)) return FileSpreadsheet;
  if (["pptx", "ppt"].includes(ext)) return Presentation;
  if (["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg"].includes(ext)) return FileImage;
  if (["mp4", "webm", "mov", "m4v"].includes(ext)) return Film;
  if (["md", "markdown", "txt", "log", "rst", "pdf", "docx", "doc"].includes(ext)) return FileText;
  if (["json", "js", "jsx", "ts", "tsx", "py", "rs", "go", "sh", "css", "html", "htm", "sql"].includes(ext)) return FileCode;
  return File;
}

function parseCsv(text: string, delimiter: string): { rows: string[][]; truncated: boolean } {
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = "";
  let quoted = false;
  let truncated = false;
  for (let index = 0; index < text.length; index += 1) {
    const char = text[index];
    if (quoted) {
      if (char === '"') {
        if (text[index + 1] === '"') {
          cell += '"';
          index += 1;
        } else {
          quoted = false;
        }
      } else {
        cell += char;
      }
      continue;
    }
    if (char === '"') {
      quoted = true;
    } else if (char === delimiter) {
      row.push(cell);
      cell = "";
    } else if (char === "\n") {
      row.push(cell);
      rows.push(row);
      row = [];
      cell = "";
      if (rows.length >= MAX_TABLE_ROWS) {
        truncated = true;
        break;
      }
    } else if (char !== "\r") {
      cell += char;
    }
  }
  if (!truncated && (cell.length > 0 || row.length > 0)) {
    row.push(cell);
    rows.push(row);
  }
  return { rows, truncated };
}

function DataTable({ rows, startRow = 0 }: { rows: string[][]; startRow?: number }) {
  if (rows.length === 0) return null;
  const columns = rows.reduce((max, row) => Math.max(max, row.length), 0);
  const [header, ...body] = rows;
  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-auto">
      <table className="w-full border-collapse text-[11.5px]">
        <thead>
          <tr>
            <th className="sticky left-0 top-0 z-20 w-8 border-b border-r border-line bg-panel px-2 py-1.5 text-right font-mono text-[10px] font-normal text-faint">
              {startRow === 0 ? "" : "#"}
            </th>
            {Array.from({ length: columns }, (_, index) => (
              <th
                key={index}
                className="sticky top-0 z-10 whitespace-nowrap border-b border-r border-line bg-panel px-2.5 py-1.5 text-left font-semibold text-ink-soft last:border-r-0"
              >
                {header[index] ?? ""}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {body.map((row, rowIndex) => (
            <tr key={rowIndex} className="odd:bg-surface even:bg-canvas/50">
              <td className="sticky left-0 z-[1] border-b border-r border-line bg-inherit px-2 py-1 text-right font-mono text-[10px] text-faint">
                {rowIndex + (startRow === 0 ? 2 : startRow + 1)}
              </td>
              {Array.from({ length: columns }, (_, colIndex) => (
                <td
                  key={colIndex}
                  className="max-w-[220px] truncate whitespace-nowrap border-b border-r border-line px-2.5 py-1 text-ink-soft last:border-r-0"
                  title={row[colIndex] ?? ""}
                >
                  {row[colIndex] ?? ""}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function CsvPreview({ text }: { text: string }) {
  const { rows, truncated } = useMemo(() => {
    const delimiter = text.includes("\t") ? "\t" : ",";
    return parseCsv(text, delimiter);
  }, [text]);
  if (rows.length === 0) {
    return <div className="p-4 text-[12px] text-muted">空表格</div>;
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <DataTable rows={rows} />
      {truncated && (
        <div className="shrink-0 border-t border-line px-3 py-1.5 text-[10.5px] text-faint">
          仅显示前 {MAX_TABLE_ROWS} 行
        </div>
      )}
    </div>
  );
}

function SheetsPreview({ preview }: { preview: ArtifactPreview }) {
  const sheets = preview.sheets ?? [];
  const [active, setActive] = useState(0);
  useEffect(() => {
    setActive(0);
  }, [preview.artifact.id, preview.modifiedAt]);
  const sheet = sheets[Math.min(active, Math.max(sheets.length - 1, 0))];
  if (!sheet) {
    return <div className="p-4 text-[12px] text-muted">工作簿中没有可预览的内容</div>;
  }
  const clipped = sheet.totalRows > sheet.rows.length || sheet.totalCols > Math.max(sheet.rows[0]?.length ?? 0, 0);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {sheets.length > 1 && (
        <div className="scroll-thin flex shrink-0 gap-1 overflow-x-auto border-b border-line px-2 py-1.5">
          {sheets.map((item, index) => (
            <button
              key={item.name}
              type="button"
              onClick={() => setActive(index)}
              className={cn(
                "whitespace-nowrap rounded-lg px-2.5 py-1 text-[11.5px] font-medium transition",
                index === active
                  ? "bg-brand-soft text-brand"
                  : "text-muted hover:bg-canvas hover:text-ink",
              )}
            >
              {item.name}
            </button>
          ))}
        </div>
      )}
      <DataTable rows={sheet.rows} startRow={0} />
      <div className="shrink-0 border-t border-line px-3 py-1.5 text-[10.5px] text-faint">
        {sheet.name} · {sheet.totalRows} 行 × {sheet.totalCols} 列
        {clipped ? "（仅显示部分）" : ""}
      </div>
    </div>
  );
}

export function ArtifactsPanel({ active }: { active: boolean }) {
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const artifacts = useAppStore((state) => state.artifacts);
  const workspaceRevision = useAppStore((state) => state.workspaceRevision);
  const reloadActive = useAppStore((state) => state.reloadActive);
  const revertTaskFiles = useAppStore((state) => state.revertTaskFiles);
  const showToast = useAppStore((state) => state.showToast);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [preview, setPreview] = useState<ArtifactPreview | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmRevert, setConfirmRevert] = useState(false);
  const [reverting, setReverting] = useState(false);
  const [listRefreshing, setListRefreshing] = useState(false);
  const requestRef = useRef(0);

  const selected = artifacts.find((artifact) => artifact.id === selectedId) ?? null;

  useEffect(() => {
    setSelectedId(null);
    setPreview(null);
    setError(null);
    setConfirmRevert(false);
  }, [activeSessionId]);

  const loadPreview = useCallback(async (artifactId: string, silent = false) => {
    const requestId = ++requestRef.current;
    if (!silent) {
      setLoading(true);
      setPreview(null);
    }
    setError(null);
    try {
      const result = await api.previewArtifact(artifactId);
      if (requestRef.current === requestId) setPreview(result);
    } catch (failure) {
      if (requestRef.current === requestId) {
        setError(errorMessage(failure));
        setPreview(null);
      }
    } finally {
      if (requestRef.current === requestId) setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (!selectedId || !active) return;
    void loadPreview(selectedId);
  }, [selectedId, active, loadPreview, selected?.size, selected?.createdAt, workspaceRevision]);

  useEffect(() => {
    if (selectedId && !selected) {
      setSelectedId(null);
      setPreview(null);
      setError(null);
    }
  }, [selectedId, selected]);

  const openArtifact = async (artifact: Artifact, reveal = false) => {
    try {
      if (reveal) await api.revealArtifact(artifact.id);
      else await api.openArtifact(artifact.id);
    } catch (failure) {
      showToast(errorMessage(failure), "error");
    }
  };

  const doRevert = async () => {
    if (!selected?.taskId || reverting) return;
    setReverting(true);
    try {
      await revertTaskFiles(selected.taskId, selected.relativePath);
      setConfirmRevert(false);
      if (selectedId) await loadPreview(selectedId);
    } finally {
      setReverting(false);
    }
  };

  const refreshList = async () => {
    if (!activeSessionId || listRefreshing) return;
    setListRefreshing(true);
    try {
      await reloadActive(activeSessionId);
    } finally {
      setListRefreshing(false);
    }
  };

  if (!activeSessionId) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center">
        <PackageOpen className="size-8 text-faint" strokeWidth={1.4} />
        <p className="text-[12.5px] text-muted">还没有产物</p>
      </div>
    );
  }

  if (!selectedId || (!selected && !loading && !error)) {
    return (
      <div className="flex h-full min-h-0 flex-col bg-surface">
        <div className="flex h-10 shrink-0 items-center justify-between border-b border-line/80 px-3">
          <span className="text-[12px] font-medium text-muted">
            {artifacts.length > 0 ? `${artifacts.length} 个产物` : "产物"}
          </span>
          <button
            type="button"
            aria-label="刷新产物"
            title="刷新产物"
            disabled={listRefreshing}
            onClick={() => void refreshList()}
            className="flex size-7 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-50"
          >
            <RefreshCw className={cn("size-3.5", listRefreshing && "animate-spin")} strokeWidth={1.9} />
          </button>
        </div>
        {artifacts.length === 0 ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-2 px-6 text-center">
            <PackageOpen className="size-8 text-faint" strokeWidth={1.4} />
            <p className="text-[12.5px] text-muted">还没有产物</p>
          </div>
        ) : (
          <div className="scroll-thin min-h-0 flex-1 overflow-y-auto p-2">
            {artifacts.map((artifact) => {
              const Icon = artifactIcon(artifact.name);
              return (
                <button
                  key={artifact.id}
                  type="button"
                  onClick={() => setSelectedId(artifact.id)}
                  className="group flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left transition hover:bg-canvas"
                >
                  <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-canvas text-muted group-hover:bg-surface">
                    <Icon className="size-4" strokeWidth={1.8} />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-[12.5px] font-medium text-ink">
                      {artifact.name}
                    </span>
                    <span className="mt-0.5 block truncate text-[10.5px] text-faint">
                      {artifact.relativePath} · {formatBytes(artifact.size)}
                    </span>
                  </span>
                  <ChevronRight className="size-3.5 shrink-0 text-faint" strokeWidth={2} />
                </button>
              );
            })}
          </div>
        )}
      </div>
    );
  }

  const title = preview?.artifact.name ?? selected?.name ?? "产物";
  const activeArtifact = preview?.artifact ?? selected;
  const kind = preview?.kind ?? "";
  const isDocument = kind === "pdf" || kind === "docx" || kind === "pptx";

  return (
    <div className="flex h-full min-h-0 flex-col bg-surface">
      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-line/80 px-2">
        <button
          type="button"
          aria-label="返回产物列表"
          title="返回产物列表"
          onClick={() => {
            setSelectedId(null);
            setPreview(null);
            setError(null);
          }}
          className="flex size-7 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
        >
          <ChevronLeft className="size-4" strokeWidth={1.9} />
        </button>
        <span className="min-w-0 flex-1 truncate text-[12px] font-semibold text-ink" title={title}>
          {title}
        </span>
        {activeArtifact && (
          <>
            {preview?.canRevert && (
              <button
                type="button"
                aria-label="还原产物"
                title="还原到生成前"
                onClick={() => setConfirmRevert(true)}
                className="flex size-7 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-amber"
              >
                <RotateCcw className="size-3.5" strokeWidth={1.9} />
              </button>
            )}
            <button
              type="button"
              aria-label="刷新预览"
              title="刷新预览"
              onClick={() => selectedId && void loadPreview(selectedId, true)}
              className="flex size-7 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
            >
              <RefreshCw className={cn("size-3.5", loading && "animate-spin")} strokeWidth={1.9} />
            </button>
            <button
              type="button"
              aria-label="在文件夹中显示"
              title="在文件夹中显示"
              onClick={() => void openArtifact(activeArtifact, true)}
              className="flex size-7 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
            >
              <FolderOpen className="size-3.5" strokeWidth={1.8} />
            </button>
            <button
              type="button"
              aria-label="用系统程序打开"
              title="用系统程序打开"
              onClick={() => void openArtifact(activeArtifact)}
              className="flex size-7 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
            >
              <ExternalLink className="size-3.5" strokeWidth={1.8} />
            </button>
          </>
        )}
      </div>

      {error ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
          <AlertTriangle className="size-7 text-amber" strokeWidth={1.6} />
          <p className="break-words text-[11.5px] leading-[1.65] text-muted">{error}</p>
          <button
            type="button"
            onClick={() => selectedId && void loadPreview(selectedId)}
            className="rounded-xl border border-line bg-surface px-3 py-1.5 text-[11.5px] font-medium text-ink-soft transition hover:bg-canvas"
          >
            重试
          </button>
        </div>
      ) : loading && !preview ? (
        <div className="flex flex-1 items-center justify-center gap-2 text-[12px] text-muted">
          <Loader2 className="size-4 animate-spin" />
          正在生成预览…
        </div>
      ) : preview ? (
        <>
          {!preview.exists ? (
            <div className="flex flex-1 flex-col items-center justify-center gap-2 px-6 text-center">
              <AlertTriangle className="size-7 text-amber" strokeWidth={1.6} />
              <p className="text-[12.5px] font-medium text-ink-soft">文件已不存在</p>
              <p className="text-[11px] text-faint">可能已被移动或删除</p>
            </div>
          ) : preview.kind === "markdown" ? (
            <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-4 py-3">
              <Markdown content={preview.text ?? ""} />
            </div>
          ) : preview.kind === "text" ? (
            <div className="scroll-thin min-h-0 flex-1 overflow-auto">
              <pre className="whitespace-pre-wrap break-words p-4 font-mono text-[11.5px] leading-[1.65] text-ink-soft">
                {preview.text ?? ""}
              </pre>
            </div>
          ) : preview.kind === "csv" ? (
            <CsvPreview text={preview.text ?? ""} />
          ) : preview.kind === "html" ? (
            <div className="min-h-0 flex-1 overflow-hidden bg-white">
              <iframe
                title={`预览 ${title}`}
                sandbox="allow-scripts"
                srcDoc={preview.text ?? ""}
                className="h-full w-full border-0 bg-white"
              />
            </div>
          ) : preview.kind === "image" && preview.dataUrl ? (
            <div className="scroll-thin flex min-h-0 flex-1 items-center justify-center overflow-auto bg-canvas p-4">
              <img
                src={preview.dataUrl}
                alt={title}
                className="max-w-full rounded-lg border border-line bg-surface shadow-sm"
              />
            </div>
          ) : preview.kind === "video" ? (
            <div className="scroll-thin flex min-h-0 flex-1 items-center justify-center overflow-auto bg-canvas p-4">
              {api.mediaUrl(preview.artifact.id) ? (
                <video
                  key={preview.artifact.id}
                  controls
                  preload="metadata"
                  src={api.mediaUrl(preview.artifact.id)}
                  className="max-h-full max-w-full rounded-lg border border-line bg-black shadow-sm"
                />
              ) : (
                <p className="text-[12px] text-muted">当前环境不支持视频预览</p>
              )}
            </div>
          ) : preview.kind === "xlsx" ? (
            <SheetsPreview preview={preview} />
          ) : preview.kind === "pdf" || preview.kind === "docx" || preview.kind === "pptx" ? (
            <div className="scroll-thin min-h-0 flex-1 overflow-auto">
              <pre className="whitespace-pre-wrap break-words p-4 font-sans text-[12px] leading-[1.7] text-ink-soft">
                {preview.text ?? ""}
              </pre>
            </div>
          ) : (
            <div className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
              <File className="size-8 text-faint" strokeWidth={1.4} />
              <p className="text-[12.5px] text-muted">暂不支持预览</p>
              <button
                type="button"
                onClick={() => void openArtifact(preview.artifact)}
                className="inline-flex items-center gap-1.5 rounded-xl border border-line bg-surface px-3 py-1.5 text-[11.5px] font-medium text-ink-soft transition hover:bg-canvas"
              >
                <ExternalLink className="size-3.5" strokeWidth={1.8} />
                用系统程序打开
              </button>
            </div>
          )}
          <div className="flex shrink-0 items-center justify-between gap-2 border-t border-line bg-panel/60 px-3 py-1.5 text-[10.5px] text-faint">
            <span className="min-w-0 truncate" title={preview.artifact.relativePath}>
              {isDocument ? "文本预览 · 完整版式请用系统程序打开" : preview.artifact.relativePath}
            </span>
            <span className="shrink-0">
              {preview.truncated ? "已截断 · " : ""}
              {formatBytes(preview.size)}
            </span>
          </div>
        </>
      ) : null}

      {confirmRevert && selected && (
        <Modal onClose={() => !reverting && setConfirmRevert(false)} className="max-w-[360px]">
          <div className="rounded-2xl border border-line bg-surface p-4 shadow-[0_24px_70px_-28px_rgba(15,23,42,0.6)]">
            <div className="text-[13px] font-semibold text-ink">还原这个产物？</div>
            <p className="mt-2 break-all rounded-lg bg-canvas px-2.5 py-2 font-mono text-[11.5px] leading-[1.6] text-muted">
              {selected.relativePath}
            </p>
            <p className="mt-2 text-[11.5px] leading-4 text-muted">
              将恢复到本次任务生成或修改前的状态。
            </p>
            <div className="mt-4 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setConfirmRevert(false)}
                disabled={reverting}
                className="rounded-lg px-3 py-1.5 text-[12px] font-medium text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-60"
              >
                取消
              </button>
              <button
                type="button"
                onClick={() => void doRevert()}
                disabled={reverting}
                className="rounded-lg bg-brand px-3 py-1.5 text-[12px] font-semibold text-white transition hover:bg-brand-strong disabled:opacity-60"
              >
                {reverting ? "还原中…" : "还原"}
              </button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
