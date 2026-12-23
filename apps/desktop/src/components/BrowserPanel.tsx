import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  ExternalLink,
  Globe,
  RotateCw,
  X,
} from "lucide-react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../lib/api";
import type { BrowserBounds } from "../lib/types";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

function normalizeUrl(raw: string): string | null {
  let value = raw.trim();
  if (!value) return null;
  if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(value)) {
    value = /^(localhost|127\.0\.0\.1|\[::1\])(?::\d+)?(\/|$)/i.test(value)
      ? `http://${value}`
      : `https://${value}`;
  }
  try {
    const url = new URL(value);
    if (url.protocol !== "http:" && url.protocol !== "https:") return null;
    return url.toString();
  } catch {
    return null;
  }
}

const toolbarButton = cn(
  "flex size-7 shrink-0 items-center justify-center rounded-lg text-muted transition",
  "hover:bg-canvas hover:text-ink disabled:pointer-events-none disabled:opacity-40",
);

export function BrowserPanel({ active }: { active: boolean }) {
  const settingsOpen = useAppStore((state) => state.settingsOpen);
  const workspaceDialogOpen = useAppStore((state) => state.workspaceDialogOpen);
  const approvals = useAppStore((state) => state.approvals);
  const overlayOpen = settingsOpen || workspaceDialogOpen || approvals.length > 0;

  const [url, setUrl] = useState("");
  const [input, setInput] = useState("");
  const [hasPage, setHasPage] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const viewportRef = useRef<HTMLDivElement>(null);
  const visible = active && hasPage && !overlayOpen;

  const readBounds = useCallback((): BrowserBounds | null => {
    const element = viewportRef.current;
    if (!element) return null;
    const rect = element.getBoundingClientRect();
    if (rect.width < 1 || rect.height < 1) return null;
    return {
      x: Math.round(rect.left),
      y: Math.round(rect.top),
      width: Math.round(rect.width),
      height: Math.round(rect.height),
    };
  }, []);

  const navigateTo = useCallback(
    async (raw: string) => {
      const next = normalizeUrl(raw);
      if (!next) {
        setError("请输入有效的 http/https 网址");
        return;
      }
      const bounds = readBounds();
      if (!bounds) {
        setError("浏览器区域暂不可用");
        return;
      }
      setError(null);
      try {
        await api.browserOpen(next, bounds);
        setUrl(next);
        setInput(next);
        setHasPage(true);
      } catch (caught) {
        setError(errorMessage(caught));
      }
    },
    [readBounds],
  );

  useEffect(() => {
    let disposed = false;
    api
      .browserState()
      .then((state) => {
        if (disposed || !state?.url) return;
        setUrl(state.url);
        setInput(state.url);
        setHasPage(true);
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
    };
  }, []);

  useEffect(() => {
    let disposed = false;
    const unlisteners: UnlistenFn[] = [];
    const setup = async () => {
      const unlistenNavigated = await api.listenBrowserNavigated((next) => {
        setUrl(next);
        setInput(next);
        setHasPage(true);
      });
      if (disposed) {
        unlistenNavigated();
        return;
      }
      unlisteners.push(unlistenNavigated);

      const unlistenNewWindow = await api.listenBrowserNewWindow((next) => {
        void navigateTo(next);
      });
      if (disposed) {
        unlistenNewWindow();
        return;
      }
      unlisteners.push(unlistenNewWindow);
    };
    void setup().catch((caught) => {
      if (!disposed) console.error("failed to subscribe to browser events", caught);
    });
    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
      void api.browserClose().catch(() => undefined);
    };
  }, [navigateTo]);

  useEffect(() => {
    if (!hasPage) return;
    const syncBounds = () => {
      const element = viewportRef.current;
      if (!element) return;
      const rect = element.getBoundingClientRect();
      const bounds: BrowserBounds = {
        x: Math.round(rect.left),
        y: Math.round(rect.top),
        width: Math.round(rect.width),
        height: Math.round(rect.height),
      };
      const shouldShow = visible && rect.width >= 1 && rect.height >= 1;
      void api.browserSetBounds(bounds, shouldShow).catch(() => undefined);
    };

    syncBounds();
    let frame = 0;
    const schedule = () => {
      if (frame) window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => {
        frame = 0;
        syncBounds();
      });
    };
    const observer = new ResizeObserver(schedule);
    if (viewportRef.current) observer.observe(viewportRef.current);
    window.addEventListener("resize", schedule);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", schedule);
      if (frame) window.cancelAnimationFrame(frame);
    };
  }, [hasPage, visible]);

  const history = (action: "back" | "forward" | "reload") => {
    if (!hasPage) return;
    void api.browserHistory(action).catch((caught) => setError(errorMessage(caught)));
  };

  const openExternal = () => {
    if (!url) return;
    void api.openExternal(url).catch((caught) => setError(errorMessage(caught)));
  };

  return (
    <div className="flex h-full min-h-0 flex-col bg-surface">
      <div className="flex h-10 shrink-0 items-center gap-0.5 border-b border-line/80 px-2">
        <button
          type="button"
          aria-label="后退"
          title="后退"
          disabled={!hasPage}
          onClick={() => history("back")}
          className={toolbarButton}
        >
          <ArrowLeft className="size-3.5" strokeWidth={1.9} />
        </button>
        <button
          type="button"
          aria-label="前进"
          title="前进"
          disabled={!hasPage}
          onClick={() => history("forward")}
          className={toolbarButton}
        >
          <ArrowRight className="size-3.5" strokeWidth={1.9} />
        </button>
        <button
          type="button"
          aria-label="重新加载"
          title="重新加载"
          disabled={!hasPage}
          onClick={() => history("reload")}
          className={toolbarButton}
        >
          <RotateCw className="size-3.5" strokeWidth={1.9} />
        </button>
        <form
          className="mx-1 min-w-0 flex-1"
          onSubmit={(event) => {
            event.preventDefault();
            void navigateTo(input);
          }}
        >
          <input
            value={input}
            onChange={(event) => setInput(event.target.value)}
            spellCheck={false}
            autoCapitalize="off"
            autoComplete="off"
            aria-label="浏览器地址"
            placeholder="输入网址"
            className="h-7 w-full rounded-lg border border-line bg-panel/70 px-2.5 font-mono text-[11.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:bg-surface"
          />
        </form>
        <button
          type="button"
          aria-label="在系统浏览器中打开"
          title="在系统浏览器中打开"
          disabled={!hasPage}
          onClick={openExternal}
          className={toolbarButton}
        >
          <ExternalLink className="size-3.5" strokeWidth={1.8} />
        </button>
      </div>

      {error && (
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-danger/20 bg-danger-soft px-2.5 py-2 text-[11.5px] text-danger">
          <span className="min-w-0 break-words">{error}</span>
          <button
            type="button"
            aria-label="关闭错误提示"
            onClick={() => setError(null)}
            className="shrink-0 rounded-md p-1 transition hover:bg-surface/50"
          >
            <X className="size-3.5" />
          </button>
        </div>
      )}

      <div className="relative min-h-0 flex-1 bg-surface">
        <div
          ref={viewportRef}
          className="absolute inset-0 flex items-center justify-center bg-panel/30 px-8 text-center"
        >
          {!hasPage && (
            <div className="flex flex-col items-center gap-2.5">
              <span className="flex size-11 items-center justify-center rounded-2xl border border-line bg-surface text-muted">
                <Globe className="size-5" strokeWidth={1.6} />
              </span>
              <p className="text-[12px] leading-[1.65] text-muted">输入网址开始浏览</p>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
