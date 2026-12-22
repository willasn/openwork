import { useEffect, type ReactNode } from "react";
import { cn } from "../lib/utils";

interface ModalProps {
  onClose?: () => void;
  dismissable?: boolean;
  className?: string;
  label?: string;
  children: ReactNode;
}

export function Modal({ onClose, dismissable = true, className, label, children }: ModalProps) {
  useEffect(() => {
    if (!dismissable || !onClose) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [dismissable, onClose]);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-5"
      role="dialog"
      aria-modal="true"
      aria-label={label}
    >
      <div
        className="absolute inset-0 animate-fade-in bg-black/35 backdrop-blur-[3px]"
        onClick={() => {
          if (dismissable) onClose?.();
        }}
      />
      <div className={cn("relative w-full animate-scale-in", className)}>{children}</div>
    </div>
  );
}
