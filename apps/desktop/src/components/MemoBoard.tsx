import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Check, ClipboardList, Plus, X } from "lucide-react";
import { api } from "../lib/api";
import type { MemoItem } from "../lib/types";
import { cn } from "../lib/utils";

const LEGACY_STORAGE_KEY = "openwork.memo-board.v1";
const DOCK_STORAGE_KEY = "openwork.memo-board.dock.v1";
const FAB_SIZE = 44;
const EDGE_MARGIN = 22;
const BOARD_WIDTH = 320;
const BOARD_GAP = 12;
const BOARD_VIEW_PAD = 14;

type DockEdge = "left" | "right" | "top" | "bottom";

interface DockState {
  edge: DockEdge;
  offset: number;
}

const DEFAULT_DOCK: DockState = { edge: "right", offset: 0 };

function clamp(value: number, min: number, max: number) {
  return Math.min(Math.max(value, min), Math.max(min, max));
}

function loadDock(): DockState {
  try {
    const raw = window.localStorage.getItem(DOCK_STORAGE_KEY);
    if (!raw) return DEFAULT_DOCK;
    const parsed = JSON.parse(raw) as Partial<DockState> | null;
    const edge = parsed?.edge;
    if (
      (edge === "left" || edge === "right" || edge === "top" || edge === "bottom") &&
      typeof parsed?.offset === "number" &&
      Number.isFinite(parsed.offset)
    ) {
      return { edge, offset: parsed.offset };
    }
  } catch {
    // Ignore storage failures and fall back to the default corner.
  }
  return DEFAULT_DOCK;
}

function dockedFabPosition(dock: DockState, vw: number, vh: number) {
  const alongX = clamp(dock.offset, 0, vw - EDGE_MARGIN * 2 - FAB_SIZE);
  const alongY = clamp(dock.offset, 0, vh - EDGE_MARGIN * 2 - FAB_SIZE);
  switch (dock.edge) {
    case "left":
      return { x: EDGE_MARGIN, y: vh - EDGE_MARGIN - FAB_SIZE - alongY };
    case "top":
      return { x: EDGE_MARGIN + alongX, y: EDGE_MARGIN };
    case "bottom":
      return { x: EDGE_MARGIN + alongX, y: vh - EDGE_MARGIN - FAB_SIZE };
    default:
      return { x: vw - EDGE_MARGIN - FAB_SIZE, y: vh - EDGE_MARGIN - FAB_SIZE - alongY };
  }
}

function snapToEdge(x: number, y: number, vw: number, vh: number): DockState {
  const cx = x + FAB_SIZE / 2;
  const cy = y + FAB_SIZE / 2;
  const candidates: Array<[DockEdge, number]> = [
    ["left", cx],
    ["right", vw - cx],
    ["top", cy],
    ["bottom", vh - cy],
  ];
  const edge = candidates.reduce((best, item) => (item[1] < best[1] ? item : best))[0];
  if (edge === "left" || edge === "right") {
    return {
      edge,
      offset: clamp(vh - EDGE_MARGIN - FAB_SIZE - y, 0, vh - EDGE_MARGIN * 2 - FAB_SIZE),
    };
  }
  return {
    edge,
    offset: clamp(x - EDGE_MARGIN, 0, vw - EDGE_MARGIN * 2 - FAB_SIZE),
  };
}

function boardPlacement(
  fabX: number,
  fabY: number,
  boardWidth: number,
  boardHeight: number,
  vw: number,
  vh: number,
) {
  const clampX = (value: number) => clamp(value, BOARD_VIEW_PAD, vw - boardWidth - BOARD_VIEW_PAD);
  const clampY = (value: number) => clamp(value, BOARD_VIEW_PAD, vh - boardHeight - BOARD_VIEW_PAD);
  const alignRight = fabX + FAB_SIZE / 2 > vw / 2;
  const above = fabY - BOARD_GAP - boardHeight >= BOARD_VIEW_PAD;
  const below = fabY + FAB_SIZE + BOARD_GAP + boardHeight <= vh - BOARD_VIEW_PAD;
  if (above || below) {
    const top = above ? fabY - BOARD_GAP - boardHeight : fabY + FAB_SIZE + BOARD_GAP;
    const left = alignRight ? fabX + FAB_SIZE - boardWidth : fabX;
    const vertical = above ? "bottom" : "top";
    return {
      left: clampX(left),
      top: clampY(top),
      origin: `${vertical} ${alignRight ? "right" : "left"}`,
    };
  }
  const fitsLeft = fabX - BOARD_GAP - boardWidth >= BOARD_VIEW_PAD;
  return {
    left: clampX(fitsLeft ? fabX - BOARD_GAP - boardWidth : fabX + FAB_SIZE + BOARD_GAP),
    top: clampY(fabY + FAB_SIZE / 2 - boardHeight / 2),
    origin: fitsLeft ? "right center" : "left center",
  };
}

function newId(): string {
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
}

function loadLegacyItems(): MemoItem[] {
  try {
    const raw = window.localStorage.getItem(LEGACY_STORAGE_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(
      (item): item is MemoItem =>
        typeof item === "object" &&
        item !== null &&
        typeof (item as MemoItem).id === "string" &&
        typeof (item as MemoItem).text === "string" &&
        typeof (item as MemoItem).done === "boolean",
    );
  } catch {
    return [];
  }
}

export function MemoBoard() {
  const [open, setOpen] = useState(false);
  const [items, setItems] = useState<MemoItem[]>([]);
  const [draft, setDraft] = useState("");
  const persistedRef = useRef("[]");
  const fabRef = useRef<HTMLButtonElement>(null);
  const boardRef = useRef<HTMLElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const [dock, setDock] = useState<DockState>(loadDock);
  const [viewport, setViewport] = useState(() => ({
    w: window.innerWidth,
    h: window.innerHeight,
  }));
  const [dragPos, setDragPos] = useState<{ x: number; y: number } | null>(null);
  const [boardHeight, setBoardHeight] = useState(300);
  const dragRef = useRef<{
    pointerId: number;
    startX: number;
    startY: number;
    originX: number;
    originY: number;
    x: number;
    y: number;
    moved: boolean;
  } | null>(null);
  const clickGuardRef = useRef(false);

  useEffect(() => {
    const onResize = () =>
      setViewport({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  useEffect(() => {
    const node = boardRef.current;
    if (!node) return;
    const update = () => setBoardHeight(node.offsetHeight);
    update();
    const observer = new ResizeObserver(update);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  const boardWidth = Math.min(BOARD_WIDTH, viewport.w - BOARD_VIEW_PAD * 2);
  const docked = dockedFabPosition(dock, viewport.w, viewport.h);
  const fabX = dragPos?.x ?? docked.x;
  const fabY = dragPos?.y ?? docked.y;
  const boardPos = boardPlacement(fabX, fabY, boardWidth, boardHeight, viewport.w, viewport.h);

  const beginDrag = (event: ReactPointerEvent<HTMLElement>) => {
    if (event.button !== 0) return;
    dragRef.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      originX: fabX,
      originY: fabY,
      x: fabX,
      y: fabY,
      moved: false,
    };
    event.currentTarget.setPointerCapture(event.pointerId);
  };

  const moveDrag = (event: ReactPointerEvent<HTMLElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    const dx = event.clientX - drag.startX;
    const dy = event.clientY - drag.startY;
    if (!drag.moved && Math.hypot(dx, dy) < 4) return;
    drag.moved = true;
    drag.x = clamp(drag.originX + dx, 4, window.innerWidth - FAB_SIZE - 4);
    drag.y = clamp(drag.originY + dy, 4, window.innerHeight - FAB_SIZE - 4);
    setDragPos({ x: drag.x, y: drag.y });
  };

  const endDrag = (event: ReactPointerEvent<HTMLElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    dragRef.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    if (!drag.moved) {
      setDragPos(null);
      return;
    }
    const next = snapToEdge(drag.x, drag.y, window.innerWidth, window.innerHeight);
    setDock(next);
    setDragPos(null);
    try {
      window.localStorage.setItem(DOCK_STORAGE_KEY, JSON.stringify(next));
    } catch {
      // Ignore storage failures; the position still applies for this session.
    }
  };

  const handleFabPointerUp = (event: ReactPointerEvent<HTMLButtonElement>) => {
    const moved = dragRef.current?.moved ?? false;
    endDrag(event);
    if (moved) {
      clickGuardRef.current = true;
      window.setTimeout(() => {
        clickGuardRef.current = false;
      }, 0);
    }
  };

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;

    const reload = async () => {
      try {
        const stored = await api.getMemoBoard();
        if (disposed) return;
        persistedRef.current = JSON.stringify(stored);
        setItems(stored);
      } catch {
        // Keep the in-memory list when the backend is unavailable.
      }
    };

    const hydrate = async () => {
      try {
        let stored = await api.getMemoBoard();
        if (disposed) return;
        if (stored.length === 0) {
          const legacy = loadLegacyItems();
          if (legacy.length > 0) {
            stored = await api.saveMemoBoard(legacy);
            if (disposed) return;
            try {
              window.localStorage.removeItem(LEGACY_STORAGE_KEY);
            } catch {
              // Ignore storage failures after migration.
            }
          }
        }
        persistedRef.current = JSON.stringify(stored);
        setItems(stored);
      } catch {
        // Keep the empty list; later edits still attempt to save.
      }
    };

    void hydrate();
    api
      .listenGitConfigUpdated(() => {
        void reload();
      })
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    const serialized = JSON.stringify(items);
    if (serialized === persistedRef.current) return;
    persistedRef.current = serialized;
    void api.saveMemoBoard(items).catch(() => {});
  }, [items]);

  useEffect(() => {
    if (!open) return;
    const timer = window.setTimeout(() => inputRef.current?.focus({ preventScroll: true }), 80);
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
        fabRef.current?.focus({ preventScroll: true });
      }
    };
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (target && !boardRef.current?.contains(target) && !fabRef.current?.contains(target)) {
        setOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("pointerdown", onPointerDown);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("pointerdown", onPointerDown);
    };
  }, [open]);

  const pending = items.filter((item) => !item.done);
  const done = items.filter((item) => item.done);

  const addItem = () => {
    const text = draft.trim();
    if (!text) return;
    setItems((current) => [{ id: newId(), text, done: false }, ...current]);
    setDraft("");
  };

  const toggleItem = (id: string) => {
    setItems((current) =>
      current.map((item) => (item.id === id ? { ...item, done: !item.done } : item)),
    );
  };

  const removeItem = (id: string) => {
    setItems((current) => current.filter((item) => item.id !== id));
  };

  const clearDone = () => {
    setItems((current) => current.filter((item) => !item.done));
  };

  const renderItem = (item: MemoItem) => (
    <div
      key={item.id}
      className="group/item flex items-start gap-[9px] rounded-[10px] py-[7px] pl-2.5 pr-2 transition-colors hover:bg-panel"
    >
      <button
        type="button"
        role="checkbox"
        aria-checked={item.done}
        aria-label={item.done ? "标记为未完成" : "标记为完成"}
        onClick={() => toggleItem(item.id)}
        className={cn(
          "mt-px grid size-[17px] shrink-0 place-items-center rounded-[6px] border-[1.5px] transition-[background-color,border-color,transform] duration-150 active:scale-90",
          item.done
            ? "border-brand bg-brand hover:border-brand-strong hover:bg-brand-strong"
            : "border-line-strong bg-surface hover:border-brand",
        )}
      >
        <Check
          className={cn(
            "size-[11px] text-white transition-[opacity,transform] duration-150",
            item.done ? "scale-100 opacity-100" : "scale-50 opacity-0",
          )}
          strokeWidth={3.4}
        />
      </button>
      <span
        className={cn(
          "min-w-0 flex-1 break-words text-[12.5px] leading-[18px] transition-colors",
          item.done ? "text-faint line-through decoration-faint/70" : "text-ink",
        )}
      >
        {item.text}
      </span>
      <button
        type="button"
        aria-label="删除"
        onClick={() => removeItem(item.id)}
        className="-mt-0.5 grid size-[22px] shrink-0 place-items-center rounded-[7px] text-faint opacity-0 transition hover:bg-danger-soft hover:text-danger focus-visible:opacity-100 group-hover/item:opacity-100"
      >
        <X className="size-[13px]" strokeWidth={2} />
      </button>
    </div>
  );

  return (
    <>
      <button
        ref={fabRef}
        type="button"
        aria-expanded={open}
        aria-controls="memo-board"
        aria-label={pending.length ? `打开留言板，${pending.length} 项待办` : "打开留言板"}
        onClick={() => {
          if (clickGuardRef.current) return;
          setOpen((value) => !value);
        }}
        onPointerDown={beginDrag}
        onPointerMove={moveDrag}
        onPointerUp={handleFabPointerUp}
        onPointerCancel={endDrag}
        style={{ left: fabX, top: fabY }}
        className={cn(
          "fixed z-40 grid size-11 touch-none select-none place-items-center rounded-[15px] border bg-surface shadow-[var(--shadow-fab)]",
          dragPos
            ? "cursor-grabbing transition-none"
            : "cursor-grab transition-[left,top,transform,box-shadow,border-color,color,background-color] duration-[220ms] ease-[cubic-bezier(0.22,1,0.36,1)] hover:-translate-y-0.5 hover:border-line-strong hover:text-ink hover:shadow-[var(--shadow-fab-hover)] active:translate-y-0 active:scale-95",
          open ? "border-brand/35 text-brand" : "border-line text-ink-soft",
        )}
      >
        <ClipboardList className="size-5" strokeWidth={1.8} />
        {pending.length > 0 && (
          <span className="absolute -right-[5px] -top-[5px] grid h-[17px] min-w-[17px] place-items-center rounded-full border-2 border-surface bg-brand px-1 text-[10px] font-semibold tabular-nums text-white">
            {pending.length > 99 ? "99+" : pending.length}
          </span>
        )}
      </button>

      <section
        id="memo-board"
        ref={boardRef}
        aria-label="留言板"
        aria-hidden={!open}
        style={{
          left: boardPos.left,
          top: boardPos.top,
          width: boardWidth,
          transformOrigin: boardPos.origin,
        }}
        className={cn(
          "fixed z-40 flex flex-col overflow-hidden rounded-[18px] border border-line bg-surface shadow-[var(--shadow-float)] transition-[opacity,transform,visibility] duration-200 ease-[cubic-bezier(0.22,1,0.36,1)]",
          open
            ? "visible translate-y-0 scale-100 opacity-100"
            : "pointer-events-none invisible translate-y-2 scale-[0.94] opacity-0",
        )}
      >
        <header
          onPointerDown={(event) => {
            if ((event.target as HTMLElement).closest("button")) return;
            beginDrag(event);
          }}
          onPointerMove={moveDrag}
          onPointerUp={endDrag}
          onPointerCancel={endDrag}
          className="flex cursor-grab touch-none select-none items-center gap-2 pb-2.5 pl-4 pr-3.5 pt-3.5 active:cursor-grabbing"
        >
          <span className="text-[13.5px] font-semibold tracking-[-0.01em]">留言板</span>
          <span className="text-[11px] tabular-nums text-muted">
            {items.length > 0 &&
              (pending.length > 0 ? (
                <>
                  <span className="font-semibold text-brand">{pending.length}</span> 项待办
                </>
              ) : (
                "全部完成"
              ))}
          </span>
          <button
            type="button"
            aria-label="收起留言板"
            onClick={() => {
              setOpen(false);
              fabRef.current?.focus({ preventScroll: true });
            }}
            className="ml-auto grid size-[26px] place-items-center rounded-lg text-faint transition hover:bg-panel hover:text-ink"
          >
            <X className="size-[15px]" strokeWidth={2} />
          </button>
        </header>

        <div className="px-3.5 pb-3">
          <div className="group flex h-[38px] items-center gap-2 rounded-[11px] border border-line bg-panel pl-[11px] pr-2.5 transition-[border-color,box-shadow,background-color] focus-within:border-brand/55 focus-within:bg-surface focus-within:shadow-[0_0_0_3px_color-mix(in_srgb,var(--color-brand)_13%,transparent)]">
            <Plus
              className="size-[15px] shrink-0 text-faint transition-colors group-focus-within:text-brand"
              strokeWidth={2}
            />
            <input
              ref={inputRef}
              value={draft}
              onChange={(event) => setDraft(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && !event.nativeEvent.isComposing) addItem();
              }}
              maxLength={120}
              placeholder="添加一条待办…"
              autoComplete="off"
              className="min-w-0 flex-1 bg-transparent text-[12.5px] outline-none placeholder:text-faint"
            />
            <span className="hidden h-[22px] shrink-0 items-center rounded-md border border-line bg-surface px-1.5 text-[10.5px] text-muted group-focus-within:flex">
              Enter
            </span>
          </div>
        </div>

        <div className="scroll-thin max-h-[296px] overflow-y-auto px-2 pb-1.5">
          {items.length === 0 ? (
            <div className="flex flex-col items-center gap-2 pb-[30px] pt-[26px] text-[12px] text-faint">
              <ClipboardList className="size-[22px] opacity-55" strokeWidth={1.6} />
              <span>暂无待办</span>
            </div>
          ) : (
            <>
              {pending.map(renderItem)}
              {done.length > 0 && (
                <>
                  <div className="flex items-center gap-2 px-2.5 pb-[5px] pt-2 text-[10.5px] tracking-[0.02em] text-faint">
                    已完成
                    <span className="h-px flex-1 bg-line" />
                  </div>
                  {done.map(renderItem)}
                </>
              )}
            </>
          )}
        </div>

        {done.length > 0 && (
          <footer className="flex min-h-[38px] items-center justify-end border-t border-line pb-[9px] pl-4 pr-3.5 pt-[5px]">
            <button
              type="button"
              onClick={clearDone}
              className="rounded-md px-1.5 py-1 text-[11px] text-muted transition hover:bg-danger-soft hover:text-danger"
            >
              清除已完成
            </button>
          </footer>
        )}
      </section>
    </>
  );
}
