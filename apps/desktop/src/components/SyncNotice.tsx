import { AlertCircle, CheckCircle2 } from "lucide-react";
import { useAppStore } from "../store/useAppStore";

export function SyncNotice() {
  const notice = useAppStore((state) => state.syncNotice);
  const clearSyncNotice = useAppStore((state) => state.clearSyncNotice);
  if (!notice) return null;

  const isError = notice.tone === "error";
  return (
    <div className="pointer-events-none fixed bottom-5 right-5 z-[70]">
      <button
        type="button"
        onClick={clearSyncNotice}
        className="pointer-events-auto flex max-w-[380px] animate-fade-up items-center gap-2 rounded-lg bg-[#14161b] px-3 py-2 text-left text-[12px] font-medium text-[#f3f5fa] shadow-[0_14px_38px_-12px_rgba(15,23,42,0.55)] ring-1 ring-white/10 transition hover:bg-[#3c424e]"
      >
        {isError ? (
          <AlertCircle className="size-3.5 shrink-0 text-[#f59a8a]" strokeWidth={2} />
        ) : (
          <CheckCircle2 className="size-3.5 shrink-0 text-[#6fd6a8]" strokeWidth={2} />
        )}
        <span className="truncate">{notice.message}</span>
      </button>
    </div>
  );
}
