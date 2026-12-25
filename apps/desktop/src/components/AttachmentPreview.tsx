import { ExternalLink, X } from "lucide-react";
import { api } from "../lib/api";
import { errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";

export function openAttachmentWithSystem(path: string) {
  void api.openAttachment(path).catch((error) => {
    useAppStore.getState().showToast(errorMessage(error), "error");
  });
}

export function AttachmentPreviewModal({
  name,
  src,
  path,
  onClose,
}: {
  name: string;
  src: string;
  path: string;
  onClose: () => void;
}) {
  return (
    <Modal onClose={onClose} label="附件预览" className="max-w-[880px]">
      <div className="flex max-h-[86vh] flex-col overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_24px_70px_-28px_rgba(15,23,42,0.6)]">
        <div className="flex shrink-0 items-center justify-between gap-3 border-b border-line py-2 pl-4 pr-2">
          <span className="min-w-0 truncate text-[12.5px] font-medium text-ink" title={path}>
            {name}
          </span>
          <div className="flex shrink-0 items-center gap-1">
            <button
              type="button"
              aria-label="用系统程序打开"
              title="用系统程序打开"
              onClick={() => openAttachmentWithSystem(path)}
              className="flex size-7 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
            >
              <ExternalLink className="size-3.5" strokeWidth={1.8} />
            </button>
            <button
              type="button"
              aria-label="关闭预览"
              title="关闭"
              onClick={onClose}
              className="flex size-7 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
            >
              <X className="size-4" strokeWidth={1.8} />
            </button>
          </div>
        </div>
        <div className="scroll-thin flex min-h-0 flex-1 items-center justify-center overflow-auto bg-canvas p-4">
          <img
            src={src}
            alt={name}
            className="max-h-[70vh] w-auto max-w-full rounded-lg border border-line bg-surface object-contain"
          />
        </div>
      </div>
    </Modal>
  );
}
