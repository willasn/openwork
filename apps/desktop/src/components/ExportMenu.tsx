import { useEffect, useRef, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { Copy, Download, FileCode2, FileText, Printer } from "lucide-react";
import { api } from "../lib/api";
import {
  buildSessionHtml,
  buildSessionMarkdown,
  copyPlainText,
  printExportHtml,
  safeFileName,
} from "../lib/exportSession";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

export function ExportMenu({ dense = false }: { dense?: boolean } = {}) {
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const sessions = useAppStore((state) => state.sessions);
  const messages = useAppStore((state) => state.messages);
  const artifacts = useAppStore((state) => state.artifacts);
  const showToast = useAppStore((state) => state.showToast);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape);
    };
  }, [open]);

  const session = activeSessionId
    ? sessions.find((item) => item.id === activeSessionId) ?? null
    : null;
  if (!session) return null;
  const input = { session, messages, artifacts };

  const exportFile = async (kind: "md" | "html") => {
    setOpen(false);
    if (busy) return;
    setBusy(true);
    try {
      const content =
        kind === "md" ? buildSessionMarkdown(input) : buildSessionHtml(input);
      const path = await save({
        title: kind === "md" ? "导出 Markdown" : "导出 HTML",
        defaultPath: `${safeFileName(session.title)}.${kind}`,
        filters: [
          kind === "md"
            ? { name: "Markdown", extensions: ["md"] }
            : { name: "HTML", extensions: ["html"] },
        ],
      });
      if (!path) return;
      await api.writeExportFile(path, content);
      showToast(kind === "md" ? "已导出 Markdown" : "已导出 HTML", "info");
    } catch (error) {
      showToast(errorMessage(error), "error");
    } finally {
      setBusy(false);
    }
  };

  const exportPdf = () => {
    setOpen(false);
    const ok = printExportHtml(buildSessionHtml(input));
    showToast(
      ok ? "已打开打印对话框，可选择「另存为 PDF」" : "无法打开打印预览",
      ok ? "info" : "error",
    );
  };

  const copyMarkdown = async () => {
    setOpen(false);
    try {
      const ok = await copyPlainText(buildSessionMarkdown(input));
      showToast(ok ? "已复制 Markdown" : "复制失败", ok ? "info" : "error");
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  };

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        aria-label="导出会话"
        title="导出会话"
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={busy}
        onClick={() => setOpen((value) => !value)}
        className={cn(
          "flex shrink-0 items-center justify-center transition",
          dense ? "size-7 rounded-[7px]" : "size-8 rounded-lg",
          open
            ? dense
              ? "bg-rail-strong text-ink"
              : "bg-canvas text-ink"
            : dense
              ? "text-muted hover:bg-rail-strong hover:text-ink"
              : "text-muted hover:bg-canvas hover:text-ink",
        )}
      >
        <Download className="size-4" strokeWidth={1.8} />
      </button>
      {open && (
        <div
          role="menu"
          aria-label="导出会话"
          className="absolute right-0 top-full z-50 mt-1 w-44 rounded-xl border border-line bg-surface p-1 shadow-[0_10px_28px_rgba(15,23,42,0.12)]"
        >
          <button
            type="button"
            role="menuitem"
            onClick={exportPdf}
            className="flex h-8 w-full items-center gap-2 rounded-lg px-2.5 text-[12.5px] text-ink-soft transition hover:bg-canvas"
          >
            <Printer className="size-3.5 text-muted" strokeWidth={1.8} />
            导出 PDF
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => void exportFile("md")}
            className="flex h-8 w-full items-center gap-2 rounded-lg px-2.5 text-[12.5px] text-ink-soft transition hover:bg-canvas"
          >
            <FileText className="size-3.5 text-muted" strokeWidth={1.8} />
            导出 Markdown
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => void exportFile("html")}
            className="flex h-8 w-full items-center gap-2 rounded-lg px-2.5 text-[12.5px] text-ink-soft transition hover:bg-canvas"
          >
            <FileCode2 className="size-3.5 text-muted" strokeWidth={1.8} />
            导出 HTML
          </button>
          <div className="my-1 h-px bg-line/70" />
          <button
            type="button"
            role="menuitem"
            onClick={() => void copyMarkdown()}
            className="flex h-8 w-full items-center gap-2 rounded-lg px-2.5 text-[12.5px] text-ink-soft transition hover:bg-canvas"
          >
            <Copy className="size-3.5 text-muted" strokeWidth={1.8} />
            复制为 Markdown
          </button>
        </div>
      )}
    </div>
  );
}
