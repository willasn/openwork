import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Check, ChevronDown, ExternalLink } from "lucide-react";
import { cn } from "../lib/utils";
import { FileManagerIcon, detectOs, type DesktopOs } from "./PlatformIcons";

export type FileOpenMode = "manager" | "default";

const MODE_STORAGE_KEY = "openwork.fileOpenMode";

const MANAGER_LABEL: Record<DesktopOs, string> = {
  macos: "访达",
  windows: "文件资源管理器",
  linux: "文件管理器",
};

function readStoredMode(): FileOpenMode {
  try {
    const stored = window.localStorage.getItem(MODE_STORAGE_KEY);
    if (stored === "manager" || stored === "default") return stored;
  } catch {
    // storage may be unavailable
  }
  return "manager";
}

interface FileOpenMenuProps {
  onOpen: (mode: FileOpenMode) => void;
}

export function FileOpenMenu({ onOpen }: FileOpenMenuProps) {
  const os = useMemo(detectOs, []);
  const managerLabel = MANAGER_LABEL[os];
  const [mode, setMode] = useState<FileOpenMode>(readStoredMode);
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  const run = (next: FileOpenMode) => {
    setOpen(false);
    setMode(next);
    try {
      window.localStorage.setItem(MODE_STORAGE_KEY, next);
    } catch {
      // storage may be unavailable
    }
    onOpen(next);
  };

  const options: {
    value: FileOpenMode;
    label: string;
    icon: ReactNode;
  }[] = [
    {
      value: "manager",
      label: managerLabel,
      icon: <FileManagerIcon os={os} className="size-6 shrink-0" />,
    },
    {
      value: "default",
      label: "系统默认应用",
      icon: (
        <span className="flex size-6 shrink-0 items-center justify-center rounded-[7px] border border-line bg-canvas text-muted">
          <ExternalLink className="size-3.5" strokeWidth={1.9} />
        </span>
      ),
    },
  ];

  return (
    <div ref={rootRef} className="relative shrink-0">
      <div className="flex h-7 items-stretch overflow-hidden rounded-lg border border-line bg-surface">
        <button
          type="button"
          aria-label={mode === "manager" ? `在${managerLabel}中显示` : "用系统默认应用打开"}
          title={mode === "manager" ? `在${managerLabel}中显示` : "用系统默认应用打开"}
          onClick={() => run(mode)}
          className="flex w-7 items-center justify-center transition hover:bg-canvas"
        >
          <FileManagerIcon os={os} className="size-4 shrink-0" />
        </button>
        <span aria-hidden="true" className="my-1.5 w-px shrink-0 bg-line" />
        <button
          type="button"
          aria-haspopup="listbox"
          aria-expanded={open}
          aria-label="选择文件打开方式"
          title="选择文件打开方式"
          onClick={() => setOpen((value) => !value)}
          className={cn(
            "flex w-5 items-center justify-center text-muted transition hover:bg-canvas hover:text-ink",
            open && "bg-canvas text-ink",
          )}
        >
          <ChevronDown className="size-3 shrink-0" strokeWidth={2} />
        </button>
      </div>

      {open && (
        <div
          role="listbox"
          aria-label="选择文件打开方式"
          className="absolute right-0 top-full z-40 mt-1.5 w-[168px] rounded-2xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(20,18,14,0.55)]"
        >
          {options.map((option) => {
            const active = option.value === mode;
            return (
              <button
                key={option.value}
                type="button"
                role="option"
                aria-selected={active}
                onClick={() => run(option.value)}
                className={cn(
                  "flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left transition",
                  active ? "bg-canvas" : "hover:bg-canvas/70",
                )}
              >
                {option.icon}
                <span
                  className={cn(
                    "min-w-0 flex-1 truncate text-[12.5px] font-medium",
                    active ? "text-ink" : "text-ink-soft",
                  )}
                >
                  {option.label}
                </span>
                {active && <Check className="size-3.5 shrink-0 text-ink" strokeWidth={2.1} />}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
