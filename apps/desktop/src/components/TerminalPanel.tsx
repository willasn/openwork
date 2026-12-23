import { useEffect, useRef, useState, type ReactNode } from "react";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal as XTerminal, type ITheme } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import {
  Loader2,
  Moon,
  Plus,
  SquareSplitHorizontal,
  SquareSplitVertical,
  Sun,
  Terminal as TerminalIcon,
  X,
} from "lucide-react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../lib/api";
import type { TerminalInfo } from "../lib/types";
import { baseName, cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

const TERMINAL_THEMES: Record<"light" | "dark", ITheme> = {
  light: {
    background: "#ffffff",
    foreground: "#14161b",
    cursor: "#3f6df6",
    cursorAccent: "#ffffff",
    selectionBackground: "rgba(63, 109, 246, 0.2)",
    black: "#14161b",
    red: "#c34a3a",
    green: "#1f8a5b",
    yellow: "#b06f16",
    blue: "#2b6cb0",
    magenta: "#7a4f9c",
    cyan: "#1f8a8a",
    white: "#697180",
    brightBlack: "#98a0ae",
    brightRed: "#d05a45",
    brightGreen: "#2c9a6a",
    brightYellow: "#c4882b",
    brightBlue: "#3f6df6",
    brightMagenta: "#9066b8",
    brightCyan: "#2aa3a3",
    brightWhite: "#3c424e",
  },
  dark: {
    background: "#0f1217",
    foreground: "#e2e7f0",
    cursor: "#7aa7ff",
    cursorAccent: "#0f1217",
    selectionBackground: "rgba(91, 141, 255, 0.28)",
    black: "#1a1f28",
    red: "#e08b7a",
    green: "#7ec699",
    yellow: "#e2c07a",
    blue: "#7fb2f0",
    magenta: "#b79cd8",
    cyan: "#84cdd8",
    white: "#d5dce8",
    brightBlack: "#6b7485",
    brightRed: "#f0a696",
    brightGreen: "#9de0b6",
    brightYellow: "#efd49a",
    brightBlue: "#9dbdff",
    brightMagenta: "#cdb6e8",
    brightCyan: "#a3e0e8",
    brightWhite: "#eef2f8",
  },
};

function chromeFor(theme: "light" | "dark") {
  if (theme === "dark") {
    return {
      root: "border-[#262d38] bg-[#0f1217]",
      header: "border-[#1c222b]",
      icon: "text-[#7aa7ff]",
      label: "text-[#e2e7f0]",
      muted: "text-[#7d8798]",
      button: "text-[#8b95a7] hover:bg-[#1a202a] hover:text-[#e2e7f0]",
      toggle: "text-[#7aa7ff] hover:bg-[#1a202a] hover:text-[#9dbdff]",
      divider: "border-[#1c222b]",
      surface: "bg-[#0f1217]",
      banner: "border-[#1c222b] bg-[#151b24] text-[#9aa6b8]",
      bannerButton: "text-[#7aa7ff] hover:bg-[#1a202a]",
      errorTitle: "text-[#f0a08e]",
      retry: "border-[#2a3240] text-[#c3c9d4] hover:bg-[#1a202a]",
      activeRing: "shadow-[inset_0_0_0_1px_rgba(91,141,255,0.35)]",
      tabActive: "bg-[#1a202a] text-[#e2e7f0]",
      tabInactive: "text-[#8b95a7] hover:bg-[#131922] hover:text-[#e2e7f0]",
      tabClose: "text-[#8b95a7] hover:bg-[#232b37] hover:text-[#e2e7f0]",
    };
  }
  return {
    root: "border-line bg-surface",
    header: "border-line/80",
    icon: "text-brand",
    label: "text-ink-soft",
    muted: "text-muted",
    button: "text-muted hover:bg-canvas hover:text-ink",
    toggle: "text-brand hover:bg-canvas",
    divider: "border-line",
    surface: "bg-surface",
    banner: "border-line/80 bg-amber-soft text-muted",
    bannerButton: "text-brand hover:bg-surface/70",
    errorTitle: "text-danger",
    retry: "border-line text-ink-soft hover:bg-canvas",
    activeRing: "shadow-[inset_0_0_0_1px_rgba(63,109,246,0.35)]",
    tabActive: "bg-canvas text-ink shadow-[0_1px_2px_rgba(15,23,42,0.06)]",
    tabInactive: "text-muted hover:bg-canvas/70 hover:text-ink",
    tabClose: "text-muted hover:bg-line/60 hover:text-ink",
  };
}

type ThemeMode = "light" | "dark";
type SplitDirection = "row" | "column";

type LayoutNode =
  | { kind: "pane"; paneId: string }
  | { kind: "split"; id: string; direction: SplitDirection; children: [LayoutNode, LayoutNode] };

let paneCounter = 0;
const nextPaneId = () => `pane-${++paneCounter}`;

let tabCounter = 0;
const nextTabId = () => `tab-${++tabCounter}`;

interface TerminalTab {
  id: string;
  layout: LayoutNode;
  activePaneId: string;
}

function countPanes(node: LayoutNode): number {
  if (node.kind === "pane") return 1;
  return countPanes(node.children[0]) + countPanes(node.children[1]);
}

function firstPaneId(node: LayoutNode): string {
  return node.kind === "pane" ? node.paneId : firstPaneId(node.children[0]);
}

function removePane(node: LayoutNode, paneId: string): LayoutNode | null {
  if (node.kind === "pane") return node.paneId === paneId ? null : node;
  const [first, second] = node.children;
  const left = removePane(first, paneId);
  const right = removePane(second, paneId);
  if (left && right) {
    if (left === first && right === second) return node;
    return { ...node, children: [left, right] };
  }
  return left ?? right;
}

function splitPane(
  node: LayoutNode,
  targetPaneId: string,
  direction: SplitDirection,
  newPaneId: string,
  splitId: string,
): LayoutNode {
  if (node.kind === "pane") {
    if (node.paneId !== targetPaneId) return node;
    return {
      kind: "split",
      id: splitId,
      direction,
      children: [node, { kind: "pane", paneId: newPaneId }],
    };
  }
  const left = splitPane(node.children[0], targetPaneId, direction, newPaneId, splitId);
  const right = splitPane(node.children[1], targetPaneId, direction, newPaneId, splitId);
  if (left === node.children[0] && right === node.children[1]) return node;
  return { ...node, children: [left, right] };
}

interface TerminalPaneProps {
  workspaceId: string | null;
  sessionId: string | null;
  theme: ThemeMode;
  active: boolean;
  emphasizeActive: boolean;
  onActivate: () => void;
  onClose?: () => void;
}

function TerminalPane({
  workspaceId,
  sessionId,
  theme,
  active,
  emphasizeActive,
  onActivate,
  onClose,
}: TerminalPaneProps) {
  const chrome = chromeFor(theme);
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<XTerminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const [info, setInfo] = useState<TerminalInfo | null>(null);
  const [exited, setExited] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [restartKey, setRestartKey] = useState(0);
  const onActivateRef = useRef(onActivate);
  onActivateRef.current = onActivate;

  useEffect(() => {
    let disposed = false;
    let terminal: XTerminal | null = null;
    let observer: ResizeObserver | null = null;
    let currentId = "";
    const unlisteners: UnlistenFn[] = [];
    const pending = new Map<string, string>();

    setInfo(null);
    setExited(false);
    setError(null);

    const setup = async () => {
      const host = hostRef.current;
      if (!host) return;
      const term = new XTerminal({
        cursorBlink: true,
        fontFamily: '"SF Mono", "JetBrains Mono", ui-monospace, Menlo, Consolas, monospace',
        fontSize: 12.5,
        lineHeight: 1.45,
        scrollback: 5000,
        theme: TERMINAL_THEMES[theme],
      });
      const fit = new FitAddon();
      term.loadAddon(fit);
      fitRef.current = fit;
      term.open(host);
      fit.fit();
      terminal = term;
      termRef.current = term;
      term.attachCustomKeyEventHandler((event) => {
        if (event.type !== "keydown" || (!event.ctrlKey && !event.metaKey)) return true;
        const key = event.key.toLowerCase();
        if (key === "c") {
          const selection = term.getSelection();
          if (!selection && !event.shiftKey) return true;
          if (selection) {
            event.preventDefault();
            void api.writeClipboard(selection).catch(() => {});
          }
          return false;
        }
        if (key === "v") {
          event.preventDefault();
          void api
            .readClipboard()
            .then((text) => {
              if (text) term.paste(text);
            })
            .catch(() => {});
          return false;
        }
        return true;
      });

      const unlistenOutput = await api.listenTerminalOutput((payload) => {
        if (currentId && payload.id === currentId) {
          term.write(payload.data);
        } else {
          pending.set(payload.id, (pending.get(payload.id) ?? "") + payload.data);
        }
      });
      if (disposed) {
        unlistenOutput();
        return;
      }
      unlisteners.push(unlistenOutput);

      const unlistenExit = await api.listenTerminalExit((payload) => {
        if (currentId && payload.id === currentId) setExited(true);
      });
      if (disposed) {
        unlistenExit();
        return;
      }
      unlisteners.push(unlistenExit);

      try {
        const created = await api.createTerminal(workspaceId, term.cols, term.rows, sessionId);
        if (disposed) {
          void api.killTerminal(created.id).catch(() => {});
          return;
        }
        currentId = created.id;
        setInfo(created);
        const buffered = pending.get(created.id);
        if (buffered) term.write(buffered);
        pending.delete(created.id);

        term.onData((data) => {
          void api.writeTerminal(created.id, data).catch(() => {});
        });
        term.onResize(({ cols, rows }) => {
          void api.resizeTerminal(created.id, cols, rows).catch(() => {});
        });
        observer = new ResizeObserver(() => {
          try {
            fit.fit();
          } catch {
            // host temporarily detached
          }
        });
        observer.observe(host);
        term.focus();
      } catch (err) {
        if (!disposed) setError(errorMessage(err));
      }
    };

    void setup();

    return () => {
      disposed = true;
      observer?.disconnect();
      unlisteners.forEach((unlisten) => unlisten());
      if (currentId) void api.killTerminal(currentId).catch(() => {});
      termRef.current = null;
      fitRef.current = null;
      terminal?.dispose();
    };
  }, [workspaceId, sessionId, restartKey]);

  useEffect(() => {
    if (termRef.current) termRef.current.options.theme = TERMINAL_THEMES[theme];
  }, [theme]);

  useEffect(() => {
    if (!active) return;
    const frame = requestAnimationFrame(() => {
      try {
        fitRef.current?.fit();
      } catch {
        // host is not visible yet
      }
      termRef.current?.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [active]);

  const restart = () => setRestartKey((key) => key + 1);

  return (
    <div
      onMouseDown={() => {
        onActivateRef.current();
        termRef.current?.focus();
      }}
      className={cn(
        "group relative flex min-h-0 min-w-0 flex-1 overflow-hidden",
        chrome.surface,
        emphasizeActive && active && chrome.activeRing,
      )}
    >
      {onClose && (
        <button
          type="button"
          aria-label="关闭分屏"
          title="关闭分屏"
          onMouseDown={(event) => event.stopPropagation()}
          onClick={(event) => {
            event.stopPropagation();
            onClose();
          }}
          className={cn(
            "absolute right-2 top-2 z-20 flex size-6 items-center justify-center rounded-md border shadow-sm transition group-hover:visible group-hover:opacity-100",
            active ? "visible opacity-100" : "invisible opacity-0",
            chrome.surface,
            chrome.retry,
          )}
        >
          <X className="size-3.5" strokeWidth={1.8} />
        </button>
      )}
      {exited && !error && (
        <div
          className={cn(
            "absolute inset-x-0 top-0 z-10 flex items-center justify-between gap-3 border-b py-1.5 pl-3 text-[11px]",
            onClose ? "pr-10" : "pr-3",
            chrome.banner,
          )}
        >
          <span>终端已退出</span>
          <button
            type="button"
            onClick={restart}
            className={cn("rounded-md px-2 py-0.5 transition", chrome.bannerButton)}
          >
            重新打开
          </button>
        </div>
      )}
      <div className="absolute inset-0 p-2">
        <div ref={hostRef} className="h-full w-full" />
      </div>
      {error && (
        <div
          className={cn(
            "absolute inset-0 flex flex-col items-center justify-center gap-2 px-6 text-center",
            chrome.surface,
          )}
        >
          <div className={cn("text-[12px] font-medium", chrome.errorTitle)}>终端启动失败</div>
          <div className={cn("text-[11.5px] leading-[1.6]", chrome.muted)}>{error}</div>
          <button
            type="button"
            onClick={restart}
            className={cn(
              "mt-1 rounded-lg border px-2.5 py-1 text-[11px] transition",
              chrome.retry,
            )}
          >
            重试
          </button>
        </div>
      )}
      {!error && !info && !exited && (
        <div
          className={cn(
            "pointer-events-none absolute inset-0 flex items-center justify-center gap-1.5 text-[11.5px]",
            chrome.surface,
            chrome.muted,
          )}
        >
          <Loader2 className="size-3 animate-spin" strokeWidth={2} />
          正在启动终端…
        </div>
      )}
    </div>
  );
}

export function TerminalPanel({
  workspaceId,
  sessionId = null,
}: {
  workspaceId: string | null;
  sessionId?: string | null;
}) {
  const theme = useAppStore((state) => state.terminalTheme);
  const setTerminalTheme = useAppStore((state) => state.setTerminalTheme);
  const bootstrap = useAppStore((state) => state.bootstrap);
  const activeSession = useAppStore(
    (state) => state.sessions.find((session) => session.id === state.activeSessionId) ?? null,
  );
  const chrome = chromeFor(theme);
  const folder =
    activeSession?.worktreePath ||
    bootstrap?.workspaces.find((workspace) => workspace.id === workspaceId)?.folders[0] ||
    "";
  const tabLabel = activeSession?.worktreeBranch || (folder ? baseName(folder) : "本机");

  const [tabs, setTabs] = useState<TerminalTab[]>(() => {
    const paneId = nextPaneId();
    return [
      {
        id: nextTabId(),
        layout: { kind: "pane", paneId },
        activePaneId: paneId,
      },
    ];
  });
  const [activeTabId, setActiveTabId] = useState<string>(() => tabs[0]?.id ?? "");
  const splitCounter = useRef(0);

  const updateTab = (tabId: string, updater: (tab: TerminalTab) => TerminalTab) => {
    setTabs((current) => current.map((tab) => (tab.id === tabId ? updater(tab) : tab)));
  };

  const addPane = (direction: SplitDirection) => {
    const newPaneId = nextPaneId();
    const splitId = `split-${++splitCounter.current}`;
    updateTab(activeTabId, (tab) => ({
      ...tab,
      layout: splitPane(tab.layout, tab.activePaneId, direction, newPaneId, splitId),
      activePaneId: newPaneId,
    }));
  };

  const closePane = (tabId: string, paneId: string) => {
    updateTab(tabId, (tab) => {
      if (countPanes(tab.layout) <= 1) return tab;
      const layout = removePane(tab.layout, paneId);
      if (!layout) return tab;
      return {
        ...tab,
        layout,
        activePaneId: tab.activePaneId === paneId ? firstPaneId(layout) : tab.activePaneId,
      };
    });
  };

  const activatePane = (tabId: string, paneId: string) => {
    updateTab(tabId, (tab) => (tab.activePaneId === paneId ? tab : { ...tab, activePaneId: paneId }));
  };

  const addTab = () => {
    const paneId = nextPaneId();
    const tab: TerminalTab = {
      id: nextTabId(),
      layout: { kind: "pane", paneId },
      activePaneId: paneId,
    };
    setTabs((current) => [...current, tab]);
    setActiveTabId(tab.id);
  };

  const closeTab = (tabId: string) => {
    if (tabs.length <= 1) return;
    const index = tabs.findIndex((tab) => tab.id === tabId);
    if (index === -1) return;
    const next = tabs.filter((tab) => tab.id !== tabId);
    setTabs(next);
    if (tabId === activeTabId) {
      setActiveTabId(next[Math.min(index, next.length - 1)].id);
    }
  };

  const renderNode = (tab: TerminalTab, node: LayoutNode): ReactNode => {
    if (node.kind === "pane") {
      const paneCount = countPanes(tab.layout);
      return (
        <TerminalPane
          key={node.paneId}
          workspaceId={workspaceId}
          sessionId={sessionId}
          theme={theme}
          active={tab.id === activeTabId && node.paneId === tab.activePaneId}
          emphasizeActive={paneCount > 1}
          onActivate={() => activatePane(tab.id, node.paneId)}
          onClose={paneCount > 1 ? () => closePane(tab.id, node.paneId) : undefined}
        />
      );
    }
    const [first, second] = node.children;
    return (
      <div
        key={node.id}
        className={cn(
          "flex min-h-0 min-w-0 flex-1",
          node.direction === "row" ? "flex-row" : "flex-col",
        )}
      >
        <div className="flex min-h-0 min-w-0 flex-1">{renderNode(tab, first)}</div>
        <div
          className={cn(
            "flex min-h-0 min-w-0 flex-1 border-0",
            node.direction === "row" ? "border-l" : "border-t",
            chrome.divider,
          )}
        >
          {renderNode(tab, second)}
        </div>
      </div>
    );
  };

  const toolbarButton = cn(
    "flex size-7 items-center justify-center rounded-md transition",
    chrome.button,
  );
  const showTabClose = tabs.length > 1;

  return (
    <div className={cn("flex h-full min-h-0 flex-col", chrome.root)}>
      <div
        className={cn(
          "flex h-10 shrink-0 items-center justify-between gap-2 border-b px-2",
          chrome.header,
        )}
      >
        <div
          role="tablist"
          aria-label="终端标签"
          className="flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
        >
          {tabs.map((tab) => {
            const active = tab.id === activeTabId;
            const closable = showTabClose && active;
            return (
              <div
                key={tab.id}
                className={cn(
                  "relative flex h-7 shrink-0 items-center rounded-lg transition",
                  active ? chrome.tabActive : chrome.tabInactive,
                )}
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => setActiveTabId(tab.id)}
                  className={cn(
                    "flex h-full min-w-0 items-center gap-1.5 text-[11.5px]",
                    closable ? "pl-7 pr-2" : "px-2",
                  )}
                >
                  {!closable && (
                    <TerminalIcon
                      className={cn("size-3.5 shrink-0", active ? chrome.icon : chrome.muted)}
                      strokeWidth={1.8}
                    />
                  )}
                  <span
                    title={folder || undefined}
                    className="max-w-[140px] truncate font-medium"
                  >
                    {tabLabel}
                  </span>
                </button>
                {closable && (
                  <button
                    type="button"
                    aria-label="关闭终端"
                    title="关闭终端"
                    onClick={(event) => {
                      event.stopPropagation();
                      closeTab(tab.id);
                    }}
                    className={cn(
                      "absolute left-1 top-1 flex size-5 items-center justify-center rounded-md transition",
                      chrome.tabClose,
                    )}
                  >
                    <X className="size-3" strokeWidth={2} />
                  </button>
                )}
              </div>
            );
          })}
        </div>
        <div className="flex shrink-0 items-center gap-0.5">
          <button
            type="button"
            aria-label="左右分屏"
            title="左右分屏"
            onClick={() => addPane("row")}
            className={toolbarButton}
          >
            <SquareSplitHorizontal className="size-4" strokeWidth={1.8} />
          </button>
          <button
            type="button"
            aria-label="上下分屏"
            title="上下分屏"
            onClick={() => addPane("column")}
            className={toolbarButton}
          >
            <SquareSplitVertical className="size-4" strokeWidth={1.8} />
          </button>
          <button
            type="button"
            aria-label="新建终端"
            title="新建终端"
            onClick={addTab}
            className={toolbarButton}
          >
            <Plus className="size-4" strokeWidth={1.8} />
          </button>
          <button
            type="button"
            aria-label={theme === "light" ? "切换到深色终端" : "切换到浅色终端"}
            title={theme === "light" ? "切换到深色终端" : "切换到浅色终端"}
            onClick={() => setTerminalTheme(theme === "light" ? "dark" : "light")}
            className={cn(
              "flex size-7 items-center justify-center rounded-md transition",
              chrome.toggle,
            )}
          >
            {theme === "light" ? (
              <Moon className="size-4" strokeWidth={1.8} />
            ) : (
              <Sun className="size-4" strokeWidth={1.8} />
            )}
          </button>
        </div>
      </div>
      <div className="relative min-h-0 flex-1 overflow-hidden">
        {tabs.map((tab) => (
          <div
            key={tab.id}
            className={cn(
              "absolute inset-0 flex min-h-0 min-w-0 flex-col",
              tab.id !== activeTabId && "hidden",
            )}
          >
            {renderNode(tab, tab.layout)}
          </div>
        ))}
      </div>
    </div>
  );
}
