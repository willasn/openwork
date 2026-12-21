import { useEffect, useId, useRef, useState, type ComponentType } from "react";
import { Check, ChevronDown } from "lucide-react";
import { api } from "../lib/api";
import type { Workspace } from "../lib/types";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

type OpenTarget = "finder" | "terminal";

const TARGET_STORAGE_KEY = "openwork.workspaceOpenTarget";

const TARGET_OPTIONS: { value: OpenTarget; label: string; icon: ComponentType<{ className?: string }> }[] = [
  { value: "finder", label: "访达", icon: FinderIcon },
  { value: "terminal", label: "终端", icon: TerminalIcon },
];

function FinderIcon({ className }: { className?: string }) {
  const id = useId();
  return (
    <svg viewBox="0 0 32 32" aria-hidden="true" className={className}>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#49c8ff" />
          <stop offset="1" stopColor="#0e92f4" />
        </linearGradient>
      </defs>
      <rect x="1" y="1" width="30" height="30" rx="7.5" fill={`url(#${id})`} />
      <path
        d="M16.5 4.5h5.5a5.5 5.5 0 0 1 5.5 5.5v12a5.5 5.5 0 0 1-5.5 5.5h-5.5V4.5Z"
        fill="#e2f5ff"
      />
      <rect x="11.3" y="11" width="2.4" height="4.4" rx="1.2" fill="#0a3a66" />
      <rect x="18.3" y="11" width="2.4" height="4.4" rx="1.2" fill="#0a3a66" />
      <path
        d="M9.8 18.6c1.7 3.4 4.4 5.1 6.6 5.1s4.9-1.7 6.6-5.1"
        fill="none"
        stroke="#0a3a66"
        strokeWidth="2"
        strokeLinecap="round"
      />
    </svg>
  );
}

function TerminalIcon({ className }: { className?: string }) {
  const id = useId();
  return (
    <svg viewBox="0 0 32 32" aria-hidden="true" className={className}>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#3d3d40" />
          <stop offset="1" stopColor="#111113" />
        </linearGradient>
      </defs>
      <rect x="1" y="1" width="30" height="30" rx="7.5" fill={`url(#${id})`} />
      <path
        d="M9.5 11.7 14 16l-4.5 4.3"
        fill="none"
        stroke="#ececef"
        strokeWidth="2.2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <path
        d="M16.5 20.6h6"
        fill="none"
        stroke="#ececef"
        strokeWidth="2.2"
        strokeLinecap="round"
      />
    </svg>
  );
}

function readStoredTarget(): OpenTarget {
  try {
    const stored = window.localStorage.getItem(TARGET_STORAGE_KEY);
    if (stored === "finder" || stored === "terminal") return stored;
  } catch {
    // storage may be unavailable
  }
  return "finder";
}

export function WorkspaceOpenMenu({ workspace }: { workspace: Workspace | null }) {
  const showToast = useAppStore((state) => state.showToast);
  const [target, setTarget] = useState<OpenTarget>(readStoredTarget);
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setOpen(false);
  }, [workspace?.id]);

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

  if (!workspace) return null;

  const current = TARGET_OPTIONS.find((option) => option.value === target) ?? TARGET_OPTIONS[0];
  const CurrentIcon = current.icon;

  const openIn = async (next: OpenTarget) => {
    setOpen(false);
    setTarget(next);
    try {
      window.localStorage.setItem(TARGET_STORAGE_KEY, next);
    } catch {
      // storage may be unavailable
    }
    try {
      await api.openWorkspaceIn(workspace.id, next);
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  };

  return (
    <div ref={rootRef} className="relative shrink-0">
      <div className="flex h-8 items-stretch overflow-hidden rounded-[10px] border border-line bg-white shadow-[0_1px_2px_rgba(31,30,27,0.04)]">
        <button
          type="button"
          aria-label={`在${current.label}中打开工作区`}
          title={`在${current.label}中打开工作区`}
          onClick={() => void openIn(target)}
          className="flex w-8 items-center justify-center transition hover:bg-canvas active:bg-rail"
        >
          <CurrentIcon className="size-[18px] shrink-0" />
        </button>
        <span aria-hidden="true" className="my-2 w-px shrink-0 bg-line" />
        <button
          type="button"
          aria-haspopup="listbox"
          aria-expanded={open}
          aria-label="选择打开方式"
          title="选择打开方式"
          onClick={() => setOpen((value) => !value)}
          className={cn(
            "flex w-7 items-center justify-center text-muted transition hover:bg-canvas hover:text-ink",
            open && "bg-canvas text-ink",
          )}
        >
          <ChevronDown className="size-3.5 shrink-0" strokeWidth={1.9} />
        </button>
      </div>

      {open && (
        <div
          role="listbox"
          aria-label="选择打开方式"
          className="absolute right-0 top-full z-40 mt-1.5 w-[184px] rounded-2xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(20,18,14,0.55)]"
        >
          {TARGET_OPTIONS.map((option) => {
            const active = option.value === target;
            const Icon = option.icon;
            return (
              <button
                key={option.value}
                type="button"
                role="option"
                aria-selected={active}
                onClick={() => void openIn(option.value)}
                className={cn(
                  "flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left transition",
                  active ? "bg-canvas" : "hover:bg-canvas/70",
                )}
              >
                <Icon className="size-6 shrink-0" />
                <span
                  className={cn(
                    "min-w-0 flex-1 truncate text-[13px] font-medium",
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
