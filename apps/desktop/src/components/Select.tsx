import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";
import { cn } from "../lib/utils";

export interface SelectOption<T extends string> {
  value: T;
  label: string;
}

interface SelectProps<T extends string> {
  id?: string;
  value: T;
  options: SelectOption<T>[];
  onChange: (value: T) => void;
  disabled?: boolean;
  ariaLabel?: string;
  className?: string;
}

export function Select<T extends string>({
  id,
  value,
  options,
  onChange,
  disabled,
  ariaLabel,
  className,
}: SelectProps<T>) {
  const [open, setOpen] = useState(false);
  const [activeIndex, setActiveIndex] = useState(0);
  const rootRef = useRef<HTMLDivElement>(null);
  const listboxId = useRef(`select-listbox-${Math.random().toString(36).slice(2, 9)}`).current;
  const selectedIndex = Math.max(
    options.findIndex((option) => option.value === value),
    0,
  );
  const selected = options[selectedIndex];

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", handlePointerDown);
    return () => document.removeEventListener("mousedown", handlePointerDown);
  }, [open]);

  const toggle = () => {
    if (disabled) return;
    setActiveIndex(selectedIndex);
    setOpen((prev) => !prev);
  };

  const commit = (index: number) => {
    const option = options[index];
    setOpen(false);
    if (option && option.value !== value) onChange(option.value);
  };

  return (
    <div ref={rootRef} className={cn("relative", className)}>
      <button
        id={id}
        type="button"
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listboxId : undefined}
        aria-activedescendant={
          open && options.length > 0 ? `${listboxId}-option-${activeIndex}` : undefined
        }
        aria-label={ariaLabel}
        disabled={disabled}
        onClick={toggle}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            if (!open) {
              setActiveIndex(selectedIndex);
              setOpen(true);
            } else {
              const step = event.key === "ArrowDown" ? 1 : -1;
              setActiveIndex((prev) => (prev + step + options.length) % options.length);
            }
          } else if (event.key === "Enter" || event.key === " ") {
            if (open) {
              event.preventDefault();
              commit(activeIndex);
            }
          } else if (event.key === "Escape" && open) {
            event.preventDefault();
            event.stopPropagation();
            setOpen(false);
          }
        }}
        className={cn(
          "flex h-11 w-full cursor-pointer items-center justify-between gap-2 rounded-xl border border-line bg-surface px-3.5 text-left text-[13.5px] font-medium text-ink outline-none transition focus-visible:border-brand/40 focus-visible:ring-4 focus-visible:ring-brand/8",
          open && "border-brand/40 ring-4 ring-brand/8",
          disabled && "cursor-default opacity-55",
        )}
      >
        <span className="truncate">{selected?.label}</span>
        <ChevronDown
          className={cn(
            "size-4 shrink-0 text-muted transition-transform duration-150",
            open && "rotate-180",
          )}
          strokeWidth={1.9}
        />
      </button>

      {open && (
        <div
          id={listboxId}
          role="listbox"
          aria-label={ariaLabel}
          className="scroll-thin absolute left-0 right-0 top-full z-50 mt-1.5 max-h-[240px] animate-fade-in overflow-y-auto rounded-2xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(20,18,14,0.55)]"
        >
          {options.map((option, index) => {
            const active = option.value === value;
            const highlighted = index === activeIndex;
            return (
              <div
                key={option.value}
                id={`${listboxId}-option-${index}`}
                role="option"
                aria-selected={active}
                onMouseEnter={() => setActiveIndex(index)}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => commit(index)}
                className={cn(
                  "flex cursor-pointer items-center justify-between gap-2 rounded-xl px-2.5 py-2 text-[13px] transition-colors",
                  active ? "font-medium text-ink" : "text-ink-soft",
                  highlighted ? "bg-canvas" : "hover:bg-canvas/70",
                )}
              >
                <span className="truncate">{option.label}</span>
                {active && <Check className="size-3.5 shrink-0 text-brand" strokeWidth={2.1} />}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
