import {
  useEffect,
  useRef,
  useState,
  type ClipboardEvent as ReactClipboardEvent,
  type DragEvent as ReactDragEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";
import { BookOpen, ArrowUp, CornerDownRight, FileDiff, Loader2, Monitor, Paperclip, Sparkles, Square, X } from "lucide-react";
import type { ApprovalMode, FileChange, PendingAttachment, QueuedMessage, Workspace } from "../lib/types";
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
  approvalMode: ApprovalMode;
  onOpenSettings: () => void;
  textareaRef: RefObject<HTMLTextAreaElement | null>;
  height: number;
  onHeightChange: (height: number) => void;
  contextUsage: ContextUsageProps;
  queued: QueuedMessage[];
  onSteerQueued: (id: string) => void;
  onEditQueued: (id: string) => void;
  onRemoveQueued: (id: string) => void;
  fileChanges: FileChange[];
  onOpenChangedFile: (path: string) => void;
  onRevertChangedFile: (path: string) => void;
  attachments: PendingAttachment[];
  attaching: boolean;
  draggingFiles: boolean;
  onAttachFiles: (files: File[]) => void;
  onRemoveAttachment: (path: string) => void;
  hero?: boolean;
}

const MAX_ATTACHMENTS = 8;
const MAX_ATTACHMENT_BYTES = 20 * 1024 * 1024;

function attachmentFileName(path: string): string {
  return path.split(/[\\/]/).pop() || "附件";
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
  approvalMode,
  onOpenSettings,
  textareaRef,
  height,
  onHeightChange,
  contextUsage,
  queued,
  onSteerQueued,
  onEditQueued,
  onRemoveQueued,
  fileChanges,
  onOpenChangedFile,
  onRevertChangedFile,
  attachments,
  attaching,
  draggingFiles,
  onAttachFiles,
  onRemoveAttachment,
  hero = false,
}: ComposerProps) {
  const canSend = (value.trim().length > 0 || attachments.length > 0) && !sending;
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [localDragActive, setLocalDragActive] = useState(false);
  const dragActive = localDragActive || draggingFiles;
  const skills = useAppStore((state) => state.bootstrap?.skills ?? []);
  const manualRules = useAppStore((state) => state.bootstrap?.manualRules ?? []);
  const refreshManualRules = useAppStore((state) => state.refreshManualRules);

  useEffect(() => {
    void refreshManualRules();
  }, [workspace?.id, refreshManualRules]);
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
  const ruleMatch = !running && skillQuery === null ? /(?:^|\s)#([^\s#]*)$/.exec(value) : null;
  const ruleQuery = ruleMatch ? ruleMatch[1].toLowerCase() : null;
  const ruleSuggestions =
    ruleQuery === null
      ? []
      : manualRules
          .filter(
            (rule) =>
              ruleQuery === "" ||
              rule.name.toLowerCase().includes(ruleQuery) ||
              rule.description.toLowerCase().includes(ruleQuery),
          )
          .slice(0, 6);
  const applyRuleSuggestion = (name: string) => {
    if (ruleQuery === null) return;
    const start = value.length - ruleQuery.length - 1;
    onChange(`${value.slice(0, start)}#${name} `);
  };

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      if (canSend) onSend();
    }
  };

  const pickFiles = (files: File[]) => {
    const usable = files.filter((file) => file.size <= MAX_ATTACHMENT_BYTES);
    if (usable.length < files.length) {
      useAppStore.getState().showToast("单个附件不能超过 20 MB", "info");
    }
    const room = MAX_ATTACHMENTS - attachments.length;
    if (room <= 0) {
      useAppStore.getState().showToast(`单条消息最多 ${MAX_ATTACHMENTS} 个附件`, "info");
      return;
    }
    if (usable.length > room) {
      useAppStore.getState().showToast(`单条消息最多 ${MAX_ATTACHMENTS} 个附件`, "info");
    }
    const accepted = usable.slice(0, room);
    if (accepted.length > 0) onAttachFiles(accepted);
  };

  const handlePaste = (event: ReactClipboardEvent<HTMLTextAreaElement>) => {
    if (event.clipboardData.getData("text/plain").trim()) return;
    const files: File[] = [];
    for (const item of Array.from(event.clipboardData.items)) {
      if (item.kind !== "file") continue;
      const file = item.getAsFile();
      if (file) files.push(file);
    }
    if (files.length === 0) files.push(...Array.from(event.clipboardData.files));
    if (files.length === 0) return;
    event.preventDefault();
    pickFiles(files);
  };

  const handleDragOver = (event: ReactDragEvent<HTMLDivElement>) => {
    if (!event.dataTransfer.types.includes("Files")) return;
    event.preventDefault();
    setLocalDragActive(true);
  };

  const handleDragLeave = (event: ReactDragEvent<HTMLDivElement>) => {
    if (event.currentTarget.contains(event.relatedTarget as Node | null)) return;
    setLocalDragActive(false);
  };

  const handleDrop = (event: ReactDragEvent<HTMLDivElement>) => {
    const files = Array.from(event.dataTransfer.files);
    setLocalDragActive(false);
    if (files.length === 0) return;
    event.preventDefault();
    pickFiles(files);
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
      : "Agent 正在处理当前任务，输入内容将加入队列…"
    : "交代一件事，例如：整理工作区资料并写一份摘要…";

  const totalAdded = fileChanges.reduce((sum, file) => sum + file.added, 0);
  const totalRemoved = fileChanges.reduce((sum, file) => sum + file.removed, 0);

  return (
    <div className={hero ? "shrink-0" : "shrink-0 px-6 pb-4 pt-2"}>
      <div className={hero ? "mx-auto w-full" : "mx-auto w-full max-w-[800px]"}>
        {fileChanges.length > 0 && (
          <div className="mb-2 flex justify-center">
            <div className="group relative">
              <div className="inline-flex cursor-default items-center gap-2 rounded-lg border border-line bg-surface px-2.5 py-1 text-[12px] font-medium text-ink-soft shadow-[0_6px_18px_-12px_rgba(15,23,42,0.5)]">
                <FileDiff className="size-3.5 text-muted" strokeWidth={1.8} />
                <span>{fileChanges.length} 个文件已修改</span>
                <span className="text-emerald-600">+{totalAdded}</span>
                <span className="text-red-500">-{totalRemoved}</span>
              </div>
              <div className="invisible absolute bottom-full left-1/2 z-30 -translate-x-1/2 pb-2 opacity-0 transition group-hover:visible group-hover:opacity-100 group-focus-within:visible group-focus-within:opacity-100">
                <div className="w-[340px] max-w-[70vw] rounded-xl border border-line bg-surface p-1.5 shadow-[0_18px_45px_-24px_rgba(15,23,42,0.55)]">
                  <div className="px-2 pb-1 pt-0.5 text-[11px] text-faint">
                    {fileChanges.length} 个文件已修改
                  </div>
                  <div className="scroll-thin max-h-[220px] overflow-y-auto">
                    {fileChanges.map((file) => (
                      <div
                        key={file.path}
                        className="flex w-full items-center gap-1 rounded-lg px-1 transition hover:bg-canvas"
                      >
                        <button
                          type="button"
                          title={file.path}
                          onClick={() => onOpenChangedFile(file.path)}
                          className="flex min-w-0 flex-1 items-center gap-2 rounded-md px-1 py-1.5 text-left"
                        >
                          <span
                            className={cn(
                              "min-w-0 flex-1 truncate font-mono text-[11.5px] text-ink-soft",
                              file.deleted && "line-through text-muted",
                            )}
                          >
                            {file.path}
                          </span>
                          <span className="shrink-0 text-[11px] font-medium text-emerald-600">
                            +{file.added}
                          </span>
                          <span className="shrink-0 text-[11px] font-medium text-red-500">
                            -{file.removed}
                          </span>
                        </button>
                        {file.reversible !== false && (
                          <button
                            type="button"
                            title="还原该文件到任务开始前"
                            onClick={(event) => {
                              event.stopPropagation();
                              onRevertChangedFile(file.path);
                            }}
                            className="shrink-0 rounded-md px-1.5 py-0.5 text-[11px] text-muted transition hover:bg-surface hover:text-ink"
                          >
                            还原
                          </button>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              </div>
            </div>
          </div>
        )}
        {queued.length > 0 && (
          <div className="mb-1.5 flex flex-col gap-1">
            {queued.map((item) => (
              <div
                key={item.id}
                className="flex items-center gap-2 rounded-xl border border-line bg-surface px-3 py-1.5 text-[12.5px] text-ink-soft"
              >
                <CornerDownRight className="size-3.5 shrink-0 text-faint" strokeWidth={1.8} />
                <span className="min-w-0 flex-1 truncate">{item.content || "附件"}{item.attachments?.length ? ` · ${item.attachments.length} 个附件` : ""}</span>
                <button
                  type="button"
                  onClick={() => onSteerQueued(item.id)}
                  title="立即插话给当前运行的 Agent"
                  className="shrink-0 rounded-md px-1.5 py-0.5 text-[11.5px] text-muted transition hover:bg-canvas hover:text-ink"
                >
                  插话
                </button>
                <button
                  type="button"
                  onClick={() => onEditQueued(item.id)}
                  title="取出到输入框编辑"
                  className="shrink-0 rounded-md px-1.5 py-0.5 text-[11.5px] text-muted transition hover:bg-canvas hover:text-ink"
                >
                  编辑
                </button>
                <button
                  type="button"
                  onClick={() => onRemoveQueued(item.id)}
                  title="删除排队消息"
                  className="shrink-0 rounded-md px-1.5 py-0.5 text-[11.5px] text-muted transition hover:bg-canvas hover:text-ink"
                >
                  删除
                </button>
              </div>
            ))}
          </div>
        )}
        <div
          onDragOver={handleDragOver}
          onDragLeave={handleDragLeave}
          onDrop={handleDrop}
          className={
            hero
              ? "relative rounded-3xl border border-line bg-surface shadow-[0_24px_70px_-42px_rgba(15,23,42,0.55)] transition duration-200 focus-within:border-brand/35 focus-within:ring-4 focus-within:ring-brand/8"
              : "relative rounded-2xl border border-line bg-surface shadow-[0_12px_38px_-26px_rgba(15,23,42,0.5)] transition duration-200 focus-within:border-brand/35 focus-within:ring-4 focus-within:ring-brand/8"
          }
        >
          {dragActive && (
            <div className={cn("pointer-events-none absolute inset-0 z-30 flex items-center justify-center border-2 border-dashed border-brand/50 bg-surface/90 text-[12.5px] font-medium text-brand backdrop-blur-[1px]", hero ? "rounded-3xl" : "rounded-2xl")}>
              释放以添加附件
            </div>
          )}
          <div
            role="separator"
            aria-orientation="horizontal"
            aria-label="调整输入框高度"
            onPointerDown={beginResize}
            className="group absolute left-1/2 top-0 z-10 flex h-5 w-[128px] -translate-x-1/2 -translate-y-1/2 cursor-row-resize touch-none items-center justify-center"
          >
            <span className="h-[6px] w-[92px] rounded-full border border-line bg-surface transition group-hover:border-line-strong group-active:border-line-strong" />
          </div>
          {skillSuggestions.length > 0 && (
            <div className="absolute bottom-full left-0 right-0 z-20 mb-2 overflow-hidden rounded-xl border border-line bg-surface shadow-[0_18px_45px_-24px_rgba(15,23,42,0.55)]">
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
          {ruleSuggestions.length > 0 && (
            <div className="absolute bottom-full left-0 right-0 z-20 mb-2 overflow-hidden rounded-xl border border-line bg-surface shadow-[0_18px_45px_-24px_rgba(15,23,42,0.55)]">
              {ruleSuggestions.map((rule) => (
                <button
                  key={rule.id}
                  type="button"
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => applyRuleSuggestion(rule.name)}
                  className="flex w-full items-start gap-2 px-3 py-2 text-left transition hover:bg-canvas"
                >
                  <BookOpen className="mt-0.5 size-3.5 shrink-0 text-brand" strokeWidth={1.9} />
                  <span className="min-w-0 flex-1">
                    <span className="block font-mono text-[11.5px] font-semibold text-ink">
                      #{rule.name}
                    </span>
                    {rule.description && (
                      <span className="mt-0.5 block truncate text-[11px] text-muted">
                        {rule.description}
                      </span>
                    )}
                  </span>
                </button>
              ))}
            </div>
          )}
          {attachments.length > 0 && (
            <div className="scroll-thin flex flex-wrap gap-2 px-4 pt-3">
              {attachments.map((item) => {
                const name = attachmentFileName(item.path);
                const isImage = item.mime.toLowerCase().startsWith("image/");
                return (
                  <div key={item.path} className="group relative">
                    {isImage ? (
                      item.previewUrl ? (
                        <img src={item.previewUrl} alt={name} title={name} className="size-16 rounded-lg border border-line object-cover" />
                      ) : (
                        <span className="flex size-16 items-center justify-center rounded-lg border border-line bg-canvas text-faint" title={name}>
                          <Paperclip className="size-4" />
                        </span>
                      )
                    ) : (
                      <span className="flex h-16 max-w-[180px] items-center gap-1.5 rounded-lg border border-line bg-canvas px-2.5 text-[11.5px] text-ink-soft" title={item.path}>
                        <Paperclip className="size-3.5 shrink-0 text-muted" />
                        <span className="truncate">{name}</span>
                      </span>
                    )}
                    <button
                      type="button"
                      aria-label="移除附件"
                      onClick={() => onRemoveAttachment(item.path)}
                      className="absolute -right-1.5 -top-1.5 flex size-4 items-center justify-center rounded-full bg-ink text-canvas opacity-80 transition hover:opacity-100"
                    >
                      <X className="size-2.5" strokeWidth={2.5} />
                    </button>
                  </div>
                );
              })}
              {attaching && (
                <span className="flex size-16 items-center justify-center rounded-lg border border-dashed border-line text-faint">
                  <Loader2 className="size-4 animate-spin" />
                </span>
              )}
            </div>
          )}
          <textarea
            ref={textareaRef}
            value={value}
            rows={1}
            style={{ height }}
            onChange={(event) => onChange(event.target.value)}
            onKeyDown={handleKeyDown}
            onPaste={handlePaste}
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
            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
              <input
                ref={fileInputRef}
                type="file"
                multiple
                className="hidden"
                onChange={(event) => {
                  const files = Array.from(event.target.files ?? []);
                  event.target.value = "";
                  if (files.length > 0) pickFiles(files);
                }}
              />
              <button
                type="button"
                title="添加附件"
                aria-label="添加附件"
                disabled={attaching}
                onClick={() => fileInputRef.current?.click()}
                className="flex size-[26px] shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-50"
              >
                {attaching ? <Loader2 className="size-3.5 animate-spin" strokeWidth={1.8} /> : <Paperclip className="size-3.5" strokeWidth={1.8} />}
              </button>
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
              />
              {workspace && <BranchMenu workspace={workspace} />}
              <ApprovalModeMenu mode={approvalMode} disabled={running} />
            </div>
            <div className="flex shrink-0 items-center gap-1.5">
              <ModelMenu modelName={modelName} onOpenSettings={onOpenSettings} />
              <ContextUsage {...contextUsage} />
              {running ? (
                <>
                  {(value.trim().length > 0 || attachments.length > 0) && (
                    <button
                      type="button"
                      onClick={onSend}
                      disabled={!canSend}
                      aria-label="加入队列"
                      title="加入队列（Enter）"
                      className={cn(
                        "flex size-8 shrink-0 items-center justify-center rounded-[10px] transition duration-150",
                        canSend
                          ? "bg-brand text-white shadow-[0_6px_16px_-8px_rgba(63,109,246,0.85)] hover:bg-brand-strong active:scale-95"
                          : "bg-canvas text-faint",
                      )}
                    >
                      <ArrowUp className="size-4" strokeWidth={2.3} />
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={onStop}
                    aria-label="停止"
                    title="停止对话"
                    className="flex size-8 shrink-0 items-center justify-center rounded-[10px] bg-ink text-canvas transition duration-150 hover:bg-ink-soft active:scale-95"
                  >
                    <Square className="size-3.5" fill="currentColor" strokeWidth={0} />
                  </button>
                </>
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
                      ? "bg-brand text-white shadow-[0_6px_16px_-8px_rgba(63,109,246,0.85)] hover:bg-brand-strong active:scale-95"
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
