import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Loader2 } from "lucide-react";

export interface ContextUsageProps {
  usedTokens: number;
  limitTokens: number;
  windowLabel: string;
  compressing: boolean;
  canCompress: boolean;
  onCompress: () => void;
}

export function ContextUsage({
  usedTokens,
  limitTokens,
  windowLabel,
  compressing,
  canCompress,
  onCompress,
}: ContextUsageProps) {
  const [open, setOpen] = useState(false);
  const [position, setPosition] = useState<{
    left: number;
    top: number;
    above: boolean;
  } | null>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);
  const closeTimer = useRef<number | null>(null);

  const rawPercent = limitTokens > 0 ? (usedTokens / limitTokens) * 100 : 0;
  const percent = Math.min(100, Math.max(0, rawPercent));
  const percentLabel = percent > 0 && percent < 0.5 ? "<1%" : `${Math.round(percent)}%`;

  const cancelClose = () => {
    if (closeTimer.current !== null) {
      window.clearTimeout(closeTimer.current);
      closeTimer.current = null;
    }
  };

  useEffect(() => {
    if (!open) return;
    const close = () => setOpen(false);
    const handlePointerDown = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (!target) return;
      if (triggerRef.current?.contains(target) || popoverRef.current?.contains(target)) return;
      setOpen(false);
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    window.addEventListener("scroll", close, true);
    window.addEventListener("resize", close);
    document.addEventListener("pointerdown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("resize", close);
      document.removeEventListener("pointerdown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  useEffect(
    () => () => {
      if (closeTimer.current !== null) window.clearTimeout(closeTimer.current);
    },
    [],
  );

  const scheduleClose = () => {
    cancelClose();
    closeTimer.current = window.setTimeout(() => setOpen(false), 140);
  };

  const openPopover = () => {
    cancelClose();
    const rect = triggerRef.current?.getBoundingClientRect();
    if (!rect) return;
    const width = 164;
    const margin = 12;
    const left = Math.max(
      margin,
      Math.min(rect.left + rect.width / 2 - width / 2, window.innerWidth - width - margin),
    );
    const above = rect.top > 180;
    setPosition({ left, top: above ? rect.top - 8 : rect.bottom + 8, above });
    setOpen(true);
  };

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        aria-label={`上下文使用率 ${percentLabel}`}
        aria-expanded={open}
        onMouseEnter={openPopover}
        onMouseLeave={scheduleClose}
        onFocus={openPopover}
        onClick={openPopover}
        className="inline-flex h-[26px] shrink-0 items-center gap-1.5 rounded-lg px-1 text-[11.5px] text-faint transition hover:bg-canvas hover:text-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/20"
      >
        <span className="relative h-1.5 w-10 overflow-hidden rounded-full bg-line/80">
          <span
            className="absolute inset-y-0 left-0 rounded-full bg-brand transition-[width] duration-300"
            style={{ width: `${percent}%` }}
          />
        </span>
        <span className="tabular-nums">{percentLabel}</span>
      </button>
      {open &&
        position &&
        createPortal(
          <div
            ref={popoverRef}
            role="dialog"
            aria-label="上下文使用率"
            onMouseEnter={cancelClose}
            onMouseLeave={scheduleClose}
            style={
              position.above
                ? { left: position.left, top: position.top, transform: "translateY(-100%)" }
                : { left: position.left, top: position.top }
            }
            className="fixed z-50 w-[164px] rounded-xl border border-line bg-surface p-2.5 text-left shadow-[0_18px_44px_-22px_rgba(20,18,14,0.5)]"
          >
            <div className="text-[11px] text-muted">上下文使用率</div>
            <div className="mt-1 flex items-baseline gap-1">
              <span className="text-[15px] font-semibold tabular-nums tracking-[-0.02em] text-ink">
                {percentLabel}
              </span>
              <span className="text-[11.5px] font-medium text-muted">of {windowLabel}</span>
            </div>
            <div className="mt-2 border-t border-line/70 pt-2">
              <button
                type="button"
                onClick={onCompress}
                disabled={compressing || !canCompress}
                className="flex h-6 w-full items-center justify-center gap-1 rounded-md bg-canvas text-[11px] font-medium text-ink-soft transition hover:bg-rail disabled:cursor-default disabled:text-faint"
              >
                {compressing && <Loader2 className="size-3 animate-spin" strokeWidth={2} />}
                {compressing ? "压缩中…" : "压缩"}
              </button>
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}
