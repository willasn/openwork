import {
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";
import { ArrowUp, Loader2, Monitor, Sparkles, Square } from "lucide-react";
import type { ApprovalMode, Workspace } from "../lib/types";
import { useAppStore } from "../store/useAppStore";
import { cn } from "../lib/utils";
import { ApprovalModeMenu } from "./ApprovalModeMenu";
import { BranchMenu } from "./BranchMenu";
import { ContextUsage, type ContextUsageProps } from "./ContextUsage";
import { ModelMenu } from "./ModelMenu";
import { WorkspaceMenu } from "./WorkspaceMenu";

const MIN_HEIGHT = 76;
const MAX_HEIGHT = 420;

interface ComposerProps {
  value: string;
  onChange: (value: string) => void;
  onSend: () => void;
  onStop: () => void;
  sending: boolean;
  running: boolean;
  waitingApproval: boolean;
  modelName: string;
  workspace: Workspace | null;
  workspaces: Workspace[];
  workspaceSelectable: boolean;
  onSelectWorkspace: (workspaceId: string | null) => void;
  onCreateWorkspace: () => void;
  onWorkspaceClick: () => void;
  approvalMode: ApprovalMode;
  onOpenSettings: () => void;
  textareaRef: RefObject<HTMLTextAreaElement | null>;
  height: number;
  onHeightChange: (height: number) => void;
  contextUsage: ContextUsageProps;
  hero?: boolean;
}

export function Composer({
  value,
  onChange,
  onSend,
  onStop,
  sending,
  running,
  waitingApproval,
  modelName,
  workspace,
  workspaces,
  workspaceSelectable,
  onSelectWorkspace,
  onCreateWorkspace,
  onWorkspaceClick,
  approvalMode,
  onOpenSettings,
  textareaRef,
  height,
  onHeightChange,
  contextUsage,
  hero = false,
}: ComposerProps) {
  const canSend = value.trim().length > 0 && !sending && !running;
  const skills = useAppStore((state) => state.bootstrap?.skills ?? []);
  const skillQuery =
    value.startsWith("/") && !value.includes(" ") && !value.includes("\n")
      ? value.slice(1).toLowerCase()
      : null;
  const skillSuggestions =
    skillQuery === null || running
      ? []
      : skills
          .filter(
            (skill) =>
              skill.enabled &&
              (skillQuery === "" || skill.name.toLowerCase().includes(skillQuery)),
          )
          .slice(0, 6);

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      if (canSend) onSend();
    }
  };

  const beginResize = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const handle = event.currentTarget;
    const pointerId = event.pointerId;
    const startY = event.clientY;
    const startHeight = height;
    let latest = startHeight;
    let frame = 0;

    try {
      handle.setPointerCapture(pointerId);
    } catch {
      // pointer capture is best-effort
    }
    document.body.style.cursor = "row-resize";
    document.body.style.userSelect = "none";

    const apply = () => {
      frame = 0;
      onHeightChange(latest);
    };
    const onPointerMove = (moveEvent: PointerEvent) => {
      if (moveEvent.pointerId !== pointerId) return;
      latest = Math.min(MAX_HEIGHT, Math.max(MIN_HEIGHT, startHeight + (startY - moveEvent.clientY)));
      if (!frame) frame = window.requestAnimationFrame(apply);
    };
    const finish = (upEvent?: PointerEvent) => {
      if (upEvent && upEvent.pointerId !== pointerId) return;
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
      if (frame) {
        window.cancelAnimationFrame(frame);
        frame = 0;
      }
      apply();
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      try {
        handle.releasePointerCapture(pointerId);
      } catch {
        // ignore if capture was already released
      }
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
  };

  const placeholder = running
    ? waitingApproval
      ? "请先在弹窗中确认终端命令…"
      : "Agent 正在处理当前任务，可随时停止…"
    : "交代一件事，例如：整理工作区资料并写一份摘要…";

  return (
    <div className={hero ? "shrink-0" : "shrink-0 px-6 pb-4 pt-2"}>
      <div className={hero ? "mx-auto w-full" : "mx-auto w-full max-w-[800px]"}>
        <div
          className={
            hero
              ? "relative rounded-3xl border border-line bg-white shadow-[0_24px_70px_-42px_rgba(31,30,27,0.55)] transition duration-200 focus-within:border-brand/35 focus-within:ring-4 focus-within:ring-brand/8"
              : "relative rounded-2xl border border-line bg-white shadow-[0_12px_38px_-26px_rgba(31,30,27,0.5)] transition duration-200 focus-within:border-brand/35 focus-within:ring-4 focus-within:ring-brand/8"
          }
        >
          <div
            role="separator"
            aria-orientation="horizontal"
            aria-label="调整输入框高度"
            onPointerDown={beginResize}
            className="group absolute left-1/2 top-0 z-10 flex h-5 w-[128px] -translate-x-1/2 -translate-y-1/2 cursor-row-resize touch-none items-center justify-center"
          >
            <span className="h-[6px] w-[92px] rounded-full border border-line bg-white transition group-hover:border-line-strong group-active:border-line-strong" />
          </div>
          {skillSuggestions.length > 0 && (
            <div className="absolute bottom-full left-0 right-0 z-20 mb-2 overflow-hidden rounded-xl border border-line bg-white shadow-[0_18px_45px_-24px_rgba(20,18,14,0.55)]">
              {skillSuggestions.map((skill) => (
                <button
                  key={skill.id}
                  type="button"
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => onChange(`/${skill.name} `)}
                  className="flex w-full items-start gap-2 px-3 py-2 text-left transition hover:bg-canvas"
                >
                  <Sparkles className="mt-0.5 size-3.5 shrink-0 text-brand" strokeWidth={1.9} />
                  <span className="min-w-0 flex-1">
                    <span className="block font-mono text-[11.5px] font-semibold text-ink">
                      /{skill.name}
                    </span>
                    {skill.description && (
                      <span className="mt-0.5 block truncate text-[11px] text-muted">
                        {skill.description}
                      </span>
                    )}
                  </span>
                </button>
              ))}
            </div>
          )}
          <textarea
            ref={textareaRef}
            value={value}
            rows={1}
            style={{ height }}
            onChange={(event) => onChange(event.target.value)}
            onKeyDown={handleKeyDown}
            placeholder={placeholder}
            aria-label="输入任务内容"
            className={
              hero
                ? "scroll-thin block w-full resize-none overflow-y-auto bg-transparent px-5 pb-2 pt-4 text-[15px] leading-[1.7] text-ink outline-none placeholder:text-faint"
                : "scroll-thin block w-full resize-none overflow-y-auto bg-transparent px-4 pb-1 pt-3.5 text-[14px] leading-[1.65] text-ink outline-none placeholder:text-faint"
            }
          />
          <div
            className={
              hero
                ? "flex items-center justify-between gap-3 pb-3 pl-4 pr-3.5"
                : "flex items-center justify-between gap-3 pb-2 pl-3 pr-2.5"
            }
          >
            {running ? (
              <div className="flex min-w-0 items-center gap-1.5 text-[12px] text-faint">
                <Loader2 className="size-3.5 shrink-0 animate-spin text-brand" strokeWidth={2} />
                <span className="truncate text-muted">
                  {waitingApproval ? "等待你确认终端命令…" : "正在处理，请稍候…"}
                </span>
              </div>
            ) : (
              <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                <span
                  title="在本机运行"
                  className="inline-flex h-[26px] shrink-0 items-center gap-1.5 rounded-lg bg-canvas px-2 text-[12px] text-muted"
                >
                  <Monitor className="size-3.5 shrink-0" strokeWidth={1.8} />
                  本地
                </span>
                <WorkspaceMenu
                  workspace={workspace}
                  workspaces={workspaces}
                  selectable={workspaceSelectable}
                  onSelect={onSelectWorkspace}
                  onCreate={onCreateWorkspace}
                  onBrowse={onWorkspaceClick}
                />
                {workspace && <BranchMenu workspace={workspace} />}
                <ApprovalModeMenu mode={approvalMode} disabled={running} />
              </div>
            )}
            <div className="flex shrink-0 items-center gap-1.5">
              {!running && (
                <ModelMenu modelName={modelName} onOpenSettings={onOpenSettings} />
              )}
              <ContextUsage {...contextUsage} />
              {running ? (
                <button
                  type="button"
                  onClick={onStop}
                  aria-label="停止"
                  title="停止对话"
                  className="flex size-8 shrink-0 items-center justify-center rounded-[10px] bg-ink text-white transition duration-150 hover:bg-ink-soft active:scale-95"
                >
                  <Square className="size-3.5" fill="currentColor" strokeWidth={0} />
                </button>
              ) : (
                <button
                  type="button"
                  onClick={onSend}
                  disabled={!canSend}
                  aria-label="发送"
                  title={sending ? "发送中" : "发送（Enter）"}
                  className={cn(
                    "flex size-8 shrink-0 items-center justify-center rounded-[10px] transition duration-150",
                    canSend
                      ? "bg-brand text-white shadow-[0_6px_16px_-8px_rgba(27,92,75,0.85)] hover:bg-brand-strong active:scale-95"
                      : "bg-canvas text-faint",
                  )}
                >
                  {sending ? (
                    <Loader2 className="size-4 animate-spin" strokeWidth={2} />
                  ) : (
                    <ArrowUp className="size-4" strokeWidth={2.3} />
                  )}
                </button>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
