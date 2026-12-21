import { useEffect, useRef, useState, type ComponentType } from "react";
import { Check, ChevronDown, Hand, Shield, ShieldAlert } from "lucide-react";
import type { ApprovalMode } from "../lib/types";
import { cn } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

interface ModeOption {
  value: ApprovalMode;
  label: string;
  description: string;
  icon: ComponentType<{ className?: string; strokeWidth?: number }>;
  danger?: boolean;
}

export const APPROVAL_MODE_OPTIONS: ModeOption[] = [
  {
    value: "ask",
    label: "每次询问",
    description: "执行命令、修改 Workspace 外文件或访问网络前，始终询问",
    icon: Hand,
  },
  {
    value: "auto",
    label: "自动审批",
    description: "仅在检测到潜在风险时询问",
    icon: Shield,
  },
  {
    value: "full",
    label: "完全访问",
    description: "不再询问，可自由访问你的文件、终端和网络",
    icon: ShieldAlert,
    danger: true,
  },
];

export function approvalModeOption(mode: ApprovalMode): ModeOption {
  return APPROVAL_MODE_OPTIONS.find((option) => option.value === mode) ?? APPROVAL_MODE_OPTIONS[0];
}

export function ApprovalModeMenu({ mode, disabled }: { mode: ApprovalMode; disabled?: boolean }) {
  const setApprovalMode = useAppStore((state) => state.setApprovalMode);
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const current = approvalModeOption(mode);
  const CurrentIcon = current.icon;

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

  const select = (value: ApprovalMode) => {
    setOpen(false);
    if (value !== mode) void setApprovalMode(value);
  };

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={`权限模式：${current.label}`}
        title="选择权限模式"
        onClick={() => setOpen((value) => !value)}
        className={cn(
          "inline-flex h-[26px] min-w-0 items-center gap-1.5 rounded-lg px-2 text-[12px] transition disabled:opacity-60",
          current.danger ? "bg-danger-soft text-danger" : "bg-canvas text-muted hover:text-ink",
        )}
      >
        <CurrentIcon className="size-3.5 shrink-0" strokeWidth={1.8} />
        <span className="truncate">{current.label}</span>
        <ChevronDown
          className={cn(
            "size-3 shrink-0 transition-transform",
            open && "rotate-180",
          )}
          strokeWidth={1.9}
        />
      </button>

      {open && (
        <div
          role="listbox"
          aria-label="权限模式"
          className="absolute bottom-full left-0 z-30 mb-2 w-[320px] overflow-hidden rounded-2xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(20,18,14,0.55)]"
        >
          {APPROVAL_MODE_OPTIONS.map((option) => {
            const Icon = option.icon;
            const active = option.value === mode;
            return (
              <button
                key={option.value}
                type="button"
                role="option"
                aria-selected={active}
                onClick={() => select(option.value)}
                className={cn(
                  "flex w-full items-start gap-2.5 rounded-xl px-2.5 py-2 text-left transition",
                  active
                    ? option.danger
                      ? "bg-danger-soft/60"
                      : "bg-canvas"
                    : "hover:bg-canvas/70",
                )}
              >
                <Icon
                  className={cn(
                    "mt-0.5 size-4 shrink-0",
                    option.danger ? "text-danger" : "text-muted",
                  )}
                  strokeWidth={1.8}
                />
                <span className="min-w-0 flex-1">
                  <span
                    className={cn(
                      "block text-[13px] font-semibold",
                      option.danger ? "text-danger" : "text-ink",
                    )}
                  >
                    {option.label}
                  </span>
                  <span
                    className={cn(
                      "mt-0.5 block text-[11.5px] leading-[1.6]",
                      option.danger ? "text-[#a2472f]" : "text-muted",
                    )}
                  >
                    {option.description}
                  </span>
                </span>
                {active && (
                  <Check
                    className={cn(
                      "mt-0.5 size-4 shrink-0",
                      option.danger ? "text-danger" : "text-ink",
                    )}
                    strokeWidth={2.1}
                  />
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
