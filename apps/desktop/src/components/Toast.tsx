import { AlertCircle, CheckCircle2 } from "lucide-react";
import { useAppStore } from "../store/useAppStore";

export function Toast() {
  const toast = useAppStore((state) => state.toast);
  const clearToast = useAppStore((state) => state.clearToast);
  if (!toast) return null;

  const isError = toast.tone === "error";
  return (
    <div className="pointer-events-none fixed inset-x-0 bottom-7 z-[70] flex justify-center px-6">
      <button
        type="button"
        onClick={clearToast}
        className="pointer-events-auto flex max-w-[560px] animate-fade-up items-center gap-2.5 rounded-full bg-[#14161b] px-4 py-2.5 text-left text-[12.5px] font-medium text-[#f3f5fa] shadow-[0_14px_38px_-12px_rgba(15,23,42,0.55)] ring-1 ring-white/10 transition hover:bg-[#3c424e]"
      >
        {isError ? (
          <AlertCircle className="size-4 shrink-0 text-[#f59a8a]" strokeWidth={2} />
        ) : (
          <CheckCircle2 className="size-4 shrink-0 text-[#6fd6a8]" strokeWidth={2} />
        )}
        <span>{toast.message}</span>
      </button>
    </div>
  );
}
