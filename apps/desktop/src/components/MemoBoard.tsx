import { useEffect, useRef, useState } from "react";
import { Check, ClipboardList, Plus, X } from "lucide-react";
import { api } from "../lib/api";
import type { MemoItem } from "../lib/types";
import { cn } from "../lib/utils";

const LEGACY_STORAGE_KEY = "openwork.memo-board.v1";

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
        onClick={() => setOpen((value) => !value)}
        className={cn(
          "fixed bottom-[22px] right-[22px] z-40 grid size-11 place-items-center rounded-[15px] border bg-surface shadow-[var(--shadow-fab)] transition-[transform,box-shadow,border-color,color,background-color] duration-[220ms] ease-[cubic-bezier(0.22,1,0.36,1)] hover:-translate-y-0.5 hover:border-line-strong hover:text-ink hover:shadow-[var(--shadow-fab-hover)] active:translate-y-0 active:scale-95",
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
        className={cn(
          "fixed bottom-[78px] right-[22px] z-40 flex w-[320px] max-w-[calc(100vw-28px)] origin-bottom-right flex-col overflow-hidden rounded-[18px] border border-line bg-surface shadow-[var(--shadow-float)] transition-[opacity,transform,visibility] duration-200 ease-[cubic-bezier(0.22,1,0.36,1)]",
          open
            ? "visible translate-y-0 scale-100 opacity-100"
            : "pointer-events-none invisible translate-y-2 scale-[0.94] opacity-0",
        )}
      >
        <header className="flex items-center gap-2 pb-2.5 pl-4 pr-3.5 pt-3.5">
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
