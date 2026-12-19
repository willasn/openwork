import { useEffect, type KeyboardEvent as ReactKeyboardEvent, type RefObject } from "react";
import { AlertCircle, ArrowUp, Loader2, ShieldAlert, Sparkles } from "lucide-react";
import { cn } from "../lib/utils";

interface ComposerProps {
  value: string;
  onChange: (value: string) => void;
  onSend: () => void;
  sending: boolean;
  running: boolean;
  waitingApproval: boolean;
  configured: boolean;
  hasBootstrap: boolean;
  toolCount: number;
  onOpenSettings: () => void;
  textareaRef: RefObject<HTMLTextAreaElement | null>;
}

export function Composer({
  value,
  onChange,
  onSend,
  sending,
  running,
  waitingApproval,
  configured,
  hasBootstrap,
  toolCount,
  onOpenSettings,
  textareaRef,
}: ComposerProps) {
  useEffect(() => {
    const element = textareaRef.current;
    if (!element) return;
    element.style.height = "0px";
    const next = Math.min(Math.max(element.scrollHeight, 50), 200);
    element.style.height = `${next}px`;
  }, [value, textareaRef]);

  const canSend = value.trim().length > 0 && !sending && !running;

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      if (canSend) onSend();
    }
  };

  const placeholder = running
    ? waitingApproval
      ? "请先在弹窗中确认终端命令…"
      : "Agent 正在处理当前任务，完成后可以继续交代…"
    : "交代一件事，例如：整理工作区资料并写一份摘要…";

  return (
    <div className="shrink-0 px-6 pb-4 pt-1">
      <div className="mx-auto w-full max-w-[800px]">
        {hasBootstrap && !configured && (
          <div className="mb-2.5 flex items-center justify-between gap-3 rounded-xl border border-amber/20 bg-amber-soft/60 px-3.5 py-2 text-[12px] text-[#7a5219]">
            <span className="flex items-center gap-2">
              <AlertCircle className="size-3.5 shrink-0" strokeWidth={2} />
              配置模型后即可开始工作
            </span>
            <button
              type="button"
              onClick={onOpenSettings}
              className="shrink-0 font-semibold underline underline-offset-2 transition hover:text-ink"
            >
              打开设置
            </button>
          </div>
        )}

        <div className="rounded-2xl border border-line bg-white shadow-[0_12px_38px_-26px_rgba(31,30,27,0.5)] transition duration-200 focus-within:border-brand/35 focus-within:ring-4 focus-within:ring-brand/8">
          <textarea
            ref={textareaRef}
            value={value}
            rows={1}
            onChange={(event) => onChange(event.target.value)}
            onKeyDown={handleKeyDown}
            placeholder={placeholder}
            aria-label="输入任务内容"
            className="scroll-thin block max-h-[200px] min-h-[50px] w-full resize-none bg-transparent px-4 pb-1 pt-3.5 text-[14px] leading-[1.65] text-ink outline-none placeholder:text-faint"
          />
          <div className="flex items-center justify-between gap-3 pb-2.5 pl-4 pr-3">
            <div className="flex min-w-0 items-center gap-1.5 text-[11.5px] text-faint">
              {running ? (
                <>
                  <Loader2 className="size-3.5 shrink-0 animate-spin text-brand" strokeWidth={2} />
                  <span className="truncate text-muted">
                    {waitingApproval ? "等待你确认终端命令…" : "正在处理，请稍候…"}
                  </span>
                </>
              ) : (
                <>
                  <Sparkles className="size-3.5 shrink-0" strokeWidth={1.8} />
                  <span className="truncate">
                    {toolCount > 0 ? `${toolCount} 个内置工具 · 文件操作直连工作区` : "文件操作直连工作区"}
                  </span>
                </>
              )}
            </div>
            <button
              type="button"
              onClick={onSend}
              disabled={!canSend}
              aria-label="发送"
              title={waitingApproval ? "等待审批" : "发送（Enter）"}
              className={cn(
                "flex size-9 shrink-0 items-center justify-center rounded-xl transition duration-150",
                canSend
                  ? "bg-brand text-white shadow-[0_6px_16px_-8px_rgba(27,92,75,0.85)] hover:bg-brand-strong active:scale-95"
                  : "bg-canvas text-faint",
              )}
            >
              {waitingApproval ? (
                <ShieldAlert className="size-4 text-amber" strokeWidth={2} />
              ) : sending || running ? (
                <Loader2 className="size-4 animate-spin" strokeWidth={2} />
              ) : (
                <ArrowUp className="size-4" strokeWidth={2.3} />
              )}
            </button>
          </div>
        </div>

        <div className="mt-2 text-center text-[11px] leading-4 text-faint">
          Enter 发送 · Shift + Enter 换行 · 终端命令执行前会征求你的确认
        </div>
      </div>
    </div>
  );
}
