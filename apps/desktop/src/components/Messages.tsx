import {
  memo,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import {
  AlertCircle,
  Ban,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Coins,
  Copy,
  ExternalLink,
  FileDiff,
  FolderOpen,
  GitBranch,
  ListChecks,
  Loader2,
  PackageOpen,
  Paperclip,
  Pencil,
  RefreshCw,
  RotateCcw,
  ShieldAlert,
  Target,
  XCircle,
  Zap,
} from "lucide-react";
import { api } from "../lib/api";
import {
  appendMessageMode,
  messageModeInfo,
  splitMessageMode,
} from "../lib/messageMode";
import type { Artifact, Message, MessageAttachment, Task, TaskStep } from "../lib/types";
import type { FlightTarget, SendFlight } from "../lib/sendFlight";
import { useScrollFade } from "../lib/useScrollFade";
import {
  cn,
  errorMessage,
  formatBytes,
  formatDuration,
  formatFullDateTime,
  formatRunDuration,
  formatTokenCount,
  formatTokenSpeed,
  isImageMime,
  isTaskActive,
  toolLabel,
} from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { artifactIcon } from "./ArtifactsPanel";
import { AttachmentPreviewModal, openAttachmentWithSystem } from "./AttachmentPreview";
import { FlightGhost } from "./FlightGhost";
import { LogoMark } from "./Brand";
import { HighlightMatches } from "./Highlight";
import { Markdown } from "./Markdown";

interface StreamingInfo {
  taskId: string;
  messageId: string;
  content: string;
  reasoning: string;
}

interface AssistantTurn {
  kind: "assistant";
  key: string;
  taskId: string | null;
  createdAt: string;
  messages: Message[];
}

type Turn =
  | { kind: "user"; key: string; message: Message }
  | AssistantTurn;

type TimelineSegment =
  | { kind: "text"; key: string; content: string; streaming?: boolean }
  | { kind: "reasoning"; key: string; content: string; streaming?: boolean }
  | { kind: "step"; key: string; step: TaskStep };

function CopyMessageButton({
  text,
  label,
  className,
}: {
  text: string;
  label: string;
  className?: string;
}) {
  const [copied, setCopied] = useState(false);
  const timerRef = useRef<number | null>(null);
  useEffect(
    () => () => {
      if (timerRef.current) window.clearTimeout(timerRef.current);
    },
    [],
  );
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      if (timerRef.current) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => setCopied(false), 1600);
    } catch {
      // Clipboard permission can be unavailable; keep the button silent.
    }
  };
  return (
    <button
      type="button"
      onClick={() => void copy()}
      aria-label={copied ? "已复制" : label}
      title={copied ? "已复制" : label}
      className={cn(
        "flex size-6 items-center justify-center rounded-md text-faint transition hover:bg-surface hover:text-ink",
        className,
      )}
    >
      {copied ? (
        <Check className="size-3.5 text-brand" strokeWidth={2.1} />
      ) : (
        <Copy className="size-3.5" strokeWidth={1.8} />
      )}
    </button>
  );
}

function IconAction({
  label,
  disabled,
  onClick,
  children,
}: {
  label: string;
  disabled?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={onClick}
      className="flex size-6 items-center justify-center rounded-md text-faint transition hover:bg-surface hover:text-ink disabled:opacity-40"
    >
      {children}
    </button>
  );
}

function AttachmentView({ attachment }: { attachment: MessageAttachment }) {
  const [src, setSrc] = useState<string | null>(null);
  const [previewing, setPreviewing] = useState(false);
  const isImage = isImageMime(attachment.mime);
  const name = attachment.path.split(/[\\/]/).pop() || "附件";
  useEffect(() => {
    if (!isImage) return;
    let cancelled = false;
    api
      .previewAttachment(attachment.path)
      .then((data) => {
        if (!cancelled) setSrc(data);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [attachment.path, isImage]);
  const handleOpen = () => {
    if (isImage && src) setPreviewing(true);
    else openAttachmentWithSystem(attachment.path);
  };
  if (isImage) {
    return (
      <>
        <button
          type="button"
          onClick={handleOpen}
          title={name}
          aria-label={`查看附件 ${name}`}
          className="block cursor-pointer rounded-xl transition hover:ring-2 hover:ring-brand/25 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/40"
        >
          {src ? (
            <img
              src={src}
              alt={name}
              className="max-h-44 max-w-full rounded-xl border border-brand/10 object-contain"
            />
          ) : (
            <span className="inline-flex h-20 w-28 items-center justify-center rounded-xl border border-brand/10 bg-white/60 px-2 text-center text-[11px] text-muted">
              {name}
            </span>
          )}
        </button>
        {previewing && src && (
          <AttachmentPreviewModal
            name={name}
            src={src}
            path={attachment.path}
            onClose={() => setPreviewing(false)}
          />
        )}
      </>
    );
  }
  return (
    <button
      type="button"
      onClick={handleOpen}
      title={attachment.path}
      className="inline-flex max-w-[220px] cursor-pointer items-center gap-1.5 rounded-lg border border-brand/10 bg-white/60 px-2.5 py-1.5 text-[12px] text-ink-soft transition hover:border-brand/30 hover:bg-white/80"
    >
      <Paperclip className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
      <span className="truncate">{name}</span>
    </button>
  );
}

function UserMessage({
  message,
  highlight,
  hasLater,
  busy,
  hidden,
  suppressEnter,
}: {
  message: Message;
  highlight?: string;
  hasLater: boolean;
  busy: boolean;
  hidden?: boolean;
  suppressEnter?: boolean;
}) {
  const createdAt = formatFullDateTime(message.createdAt);
  const attachments = message.attachments ?? [];
  const parsed = splitMessageMode(message.content);
  const visibleContent = parsed.content;
  const modeInfo = parsed.mode ? messageModeInfo(parsed.mode) : null;
  const ModeIcon = parsed.mode === "goal" ? Target : ListChecks;
  const sessionId = useAppStore((state) => state.activeSessionId);
  const editAndResend = useAppStore((state) => state.editAndResend);
  const branchFromMessage = useAppStore((state) => state.branchFromMessage);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(visibleContent);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!editing) setDraft(visibleContent);
  }, [visibleContent, editing]);

  const retry = async () => {
    if (!sessionId || busy) return;
    if (hasLater && !window.confirm("将丢弃这条消息之后的内容并重新执行，是否继续？")) return;
    await editAndResend(sessionId, message.id, message.content, message.attachments ?? undefined);
  };

  const save = async () => {
    if (!sessionId || saving) return;
    const content = draft.trim();
    if (!content && attachments.length === 0) return;
    setSaving(true);
    try {
      const ok = await editAndResend(
        sessionId,
        message.id,
        appendMessageMode(content, parsed.mode),
        message.attachments ?? undefined,
      );
      if (ok) setEditing(false);
    } finally {
      setSaving(false);
    }
  };

  if (editing) {
    return (
      <div className="flex animate-fade-up flex-col items-end gap-1">
        <div className="w-full max-w-[82%] rounded-2xl rounded-br-md border border-brand/30 bg-surface px-4 py-3 text-[14px] leading-[1.7] text-ink shadow-[0_1px_1px_rgba(63,109,246,0.04)] ring-4 ring-brand/8">
          <textarea
            autoFocus
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            rows={Math.min(8, Math.max(2, draft.split("\n").length))}
            className="scroll-thin w-full resize-none bg-transparent outline-none"
            aria-label="编辑消息"
          />
          <div className="mt-2 flex items-center justify-between gap-2">
            <span className="text-[11px] text-faint">保存后将丢弃此后的对话并重新执行</span>
            <div className="flex shrink-0 gap-1.5">
              <button
                type="button"
                onClick={() => {
                  setDraft(visibleContent);
                  setEditing(false);
                }}
                className="rounded-lg px-2.5 py-1 text-[12px] text-muted transition hover:bg-canvas"
              >
                取消
              </button>
              <button
                type="button"
                disabled={saving || (!draft.trim() && attachments.length === 0)}
                onClick={() => void save()}
                className="rounded-lg bg-brand px-2.5 py-1 text-[12px] font-semibold text-white transition hover:bg-brand-strong disabled:opacity-50"
              >
                {saving ? "发送中…" : "保存并重发"}
              </button>
            </div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div
      className={cn("flex flex-col items-end gap-1", !suppressEnter && "animate-fade-up")}
      style={hidden ? { visibility: "hidden" } : undefined}
    >
      <div
        data-user-bubble
        className="max-w-[82%] rounded-2xl rounded-br-md border border-brand/10 bg-brand-soft px-4 py-3 text-[14px] leading-[1.7] text-ink shadow-[0_1px_1px_rgba(63,109,246,0.04)]"
      >
        {attachments.length > 0 && (
          <div className={cn("flex flex-wrap justify-end gap-2", (visibleContent.trim() || modeInfo) && "mb-2")}>
            {attachments.map((attachment, index) => (
              <AttachmentView key={`${attachment.path}-${index}`} attachment={attachment} />
            ))}
          </div>
        )}
        {modeInfo && (
          <div className="mb-1.5 flex justify-end">
            <span className="inline-flex items-center gap-1 rounded-md bg-surface/70 px-1.5 py-0.5 text-[11px] font-medium text-brand">
              <ModeIcon className="size-3 shrink-0" strokeWidth={1.9} />
              {modeInfo.label}
            </span>
          </div>
        )}
        {visibleContent.trim() && (
          <div data-user-bubble-content className="whitespace-pre-wrap break-words">
            <HighlightMatches text={visibleContent} query={highlight} />
          </div>
        )}
      </div>
      <div className="flex items-center gap-1.5">
        {createdAt && <span className="text-[12px] text-faint tabular-nums">{createdAt}</span>}
        <CopyMessageButton text={visibleContent} label="复制问题" className="-my-1" />
        <IconAction
          label="编辑并重发"
          disabled={busy}
          onClick={() => {
            setDraft(visibleContent);
            setEditing(true);
          }}
        >
          <Pencil className="size-3" strokeWidth={1.8} />
        </IconAction>
        <IconAction label={hasLater ? "从这里重试（丢弃后续内容）" : "重新发送"} disabled={busy} onClick={() => void retry()}>
          <RotateCcw className="size-3" strokeWidth={1.8} />
        </IconAction>
        <IconAction
          label="从这里分支会话"
          disabled={busy || !sessionId}
          onClick={() => {
            if (!sessionId) return;
            void branchFromMessage(sessionId, message.id);
          }}
        >
          <GitBranch className="size-3" strokeWidth={1.8} />
        </IconAction>
      </div>
    </div>
  );
}

interface TurnMark {
  key: string;
  content: string;
}

function TurnRail({ marks, onJump }: { marks: TurnMark[]; onJump: (key: string) => void }) {
  const [hovered, setHovered] = useState<number | null>(null);
  const active = hovered === null ? null : (marks[hovered] ?? null);
  return (
    <div className="pointer-events-none absolute right-4 top-1/2 z-10 -translate-y-1/2">
      <div
        className="pointer-events-auto relative flex flex-col items-end gap-1.5 py-1"
        onMouseLeave={() => setHovered(null)}
      >
        {marks.map((mark, index) => (
          <button
            key={mark.key}
            type="button"
            aria-label={`定位到第 ${index + 1} 轮对话`}
            onMouseEnter={() => setHovered(index)}
            onClick={() => {
              setHovered(null);
              onJump(mark.key);
            }}
            className={cn(
              "h-[2px] rounded-full transition-all duration-150",
              hovered === index ? "w-4 bg-ink/60" : "w-2.5 bg-line-strong hover:bg-ink/40",
            )}
          />
        ))}
        {active && (
          <div className="pointer-events-none absolute right-full top-1/2 mr-3 w-[280px] -translate-y-1/2 rounded-xl border border-line bg-surface p-3.5 shadow-[0_20px_50px_-24px_rgba(15,23,42,0.45)]">
            <div className="scroll-thin max-h-[min(300px,45vh)] overflow-y-auto whitespace-pre-wrap break-words text-[12.5px] leading-[1.7] text-ink-soft">
              {active.content}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function stepStatusMeta(status: string): {
  label: string;
  tone: string;
  icon: ReactNode;
} {
  switch (status) {
    case "running":
      return {
        label: "执行中",
        tone: "text-brand",
        icon: <Loader2 className="size-2.5 animate-spin" strokeWidth={2.2} />,
      };
    case "waiting_approval":
      return {
        label: "等待确认",
        tone: "text-amber",
        icon: <ShieldAlert className="size-2.5" strokeWidth={2.1} />,
      };
    case "completed":
      return {
        label: "完成",
        tone: "text-muted",
        icon: <CheckCircle2 className="size-2.5 text-brand" strokeWidth={2.1} />,
      };
    case "denied":
      return {
        label: "已拒绝",
        tone: "text-muted",
        icon: <Ban className="size-2.5" strokeWidth={2} />,
      };
    case "cancelled":
      return {
        label: "已中断",
        tone: "text-muted",
        icon: <Ban className="size-2.5" strokeWidth={2} />,
      };
    default:
      return {
        label: "失败",
        tone: "text-danger",
        icon: <XCircle className="size-2.5" strokeWidth={2.1} />,
      };
  }
}

function parseArguments(raw: string | undefined): Record<string, unknown> | null {
  if (!raw) return null;
  try {
    const value: unknown = JSON.parse(raw);
    return value && typeof value === "object" && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

function ProcessStep({ step }: { step: TaskStep }) {
  const status = stepStatusMeta(step.status);
  const detail = step.detail ?? {};
  const command = typeof detail.command === "string" ? detail.command : "";
  const reason = typeof detail.reason === "string" ? detail.reason : "";
  const path = typeof detail.path === "string" ? detail.path : "";
  const query = typeof detail.query === "string" ? detail.query : "";
  const url = typeof detail.url === "string" ? detail.url : "";
  const output = step.output?.trim() ?? "";
  const target =
    step.name === "terminal_run"
      ? command
      : step.name === "web_search"
        ? query
        : step.name === "web_fetch"
          ? url
          : path && path !== "."
            ? path
            : "";
  const expandable = Boolean(output || reason) || (step.name === "terminal_run" && Boolean(command));
  const [open, setOpen] = useState(step.status === "failed" || step.status === "waiting_approval");
  const showLabel =
    step.status === "running" ||
    step.status === "waiting_approval" ||
    step.status === "failed" ||
    step.status === "denied";

  return (
    <div
      className={cn(
        "rounded-lg transition",
        step.status === "failed" && "bg-danger-soft/40",
        step.status === "waiting_approval" && "bg-amber-soft/50",
        open && expandable && "bg-surface/80 ring-1 ring-line/60",
      )}
    >
      <div className="flex items-center gap-2 px-2 py-1.5">
        <span className={cn("flex size-3.5 shrink-0 items-center justify-center", status.tone)}>
          {status.icon}
        </span>
        <span className="shrink-0 text-[12px] text-ink-soft">{toolLabel(step.name)}</span>
        {target ? (
          <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-muted" title={target}>
            {target}
          </span>
        ) : (
          <span className="flex-1" />
        )}
        {showLabel && (
          <span className={cn("shrink-0 text-[11px]", status.tone)}>{status.label}</span>
        )}
        {expandable && (
          <button
            type="button"
            onClick={() => setOpen((value) => !value)}
            aria-label={open ? "收起步骤详情" : "展开步骤详情"}
            aria-expanded={open}
            title={open ? "收起步骤详情" : "展开步骤详情"}
            className="-mr-1 flex size-5 shrink-0 items-center justify-center rounded-md text-faint transition hover:bg-canvas hover:text-ink"
          >
            <ChevronDown
              className={cn("size-3 transition-transform", open && "rotate-180")}
              strokeWidth={2}
            />
          </button>
        )}
      </div>
      {open && expandable && (
        <div className="space-y-1.5 border-t border-line/60 px-2 py-1.5">
          {step.name === "terminal_run" && command && (
            <code className="block break-all rounded-lg border border-line/70 bg-canvas px-2.5 py-1.5 font-mono text-[10.5px] leading-[1.6] text-ink-soft">
              {command}
            </code>
          )}
          {reason && (
            <div className="text-[11px] leading-[1.55] text-muted">目的：{reason}</div>
          )}
          {output && (
            <pre className="scroll-thin max-h-44 overflow-auto whitespace-pre-wrap break-words font-mono text-[10.5px] leading-[1.6] text-muted">
              {output}
            </pre>
          )}
        </div>
      )}
    </div>
  );
}

function ProcessNote({ content, highlight }: { content: string; highlight?: string }) {
  return (
    <div className="px-2 py-1.5">
      <Markdown content={content} className="markdown-compact" highlight={highlight} />
    </div>
  );
}

function ReasoningNote({ content, thinking }: { content: string; thinking: boolean }) {
  const [open, setOpen] = useState(false);
  const preview = useMemo(() => {
    const line = content
      .split(/\r?\n/)
      .map((item) => item.trim())
      .find(Boolean);
    return (line ?? content).replace(/\s+/g, " ");
  }, [content]);

  return (
    <div className={cn("rounded-lg transition", open && "bg-surface/80 ring-1 ring-line/60")}>
      <div className="flex items-center gap-2 px-2 py-1.5">
        <span
          className={cn(
            "flex size-3.5 shrink-0 items-center justify-center",
            thinking ? "text-brand" : "text-muted",
          )}
        >
          {thinking ? (
            <Loader2 className="size-2.5 animate-spin" strokeWidth={2.2} />
          ) : (
            <CheckCircle2 className="size-2.5 text-brand" strokeWidth={2.1} />
          )}
        </span>
        <span className="shrink-0 text-[12px] text-ink-soft">
          {thinking ? "思考中" : "已思考"}
        </span>
        {open ? (
          <span className="flex-1" />
        ) : (
          <span className="min-w-0 flex-1 truncate text-[11.5px] text-muted" title={preview}>
            {preview}
          </span>
        )}
        <button
          type="button"
          onClick={() => setOpen((value) => !value)}
          aria-label={open ? "收起思考过程" : "展开思考过程"}
          aria-expanded={open}
          title={open ? "收起思考过程" : "展开思考过程"}
          className="-mr-1 flex size-5 shrink-0 items-center justify-center rounded-md text-faint transition hover:bg-canvas hover:text-ink"
        >
          <ChevronDown
            className={cn("size-3 transition-transform", open && "rotate-180")}
            strokeWidth={2}
          />
        </button>
      </div>
      {open && (
        <div className="border-t border-line/60 px-2 py-1.5">
          <div className="scroll-thin max-h-56 overflow-y-auto whitespace-pre-wrap break-words text-[11px] leading-[1.65] text-muted">
            {content}
          </div>
        </div>
      )}
    </div>
  );
}

function formatElapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return minutes > 0 ? `${minutes}分${seconds}秒` : `${seconds}秒`;
}

function useNow(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [active]);
  return now;
}

interface ProcessBoxProps {
  items: TimelineSegment[];
  task: Task | null;
  active: boolean;
  highlight?: string;
}

function ProcessBox({ items, task, active, highlight }: ProcessBoxProps) {
  const [userOpen, setUserOpen] = useState<boolean | null>(null);
  const needle = highlight?.trim().toLowerCase() ?? "";
  const hasMatch =
    needle.length > 0 &&
    items.some(
      (item) => item.kind === "text" && item.content.toLowerCase().includes(needle),
    );
  const open = userOpen ?? (active || hasMatch);
  const now = useNow(active);
  const bodyRef = useRef<HTMLDivElement>(null);
  const stickToBottom = useRef(true);

  const toolCount = items.reduce((count, item) => count + (item.kind === "step" ? 1 : 0), 0);
  const hasReasoning = items.some((item) => item.kind === "reasoning");
  const waiting = task?.status === "waiting_approval";
  const startedAt = task?.createdAt ? Date.parse(task.createdAt) : NaN;
  const elapsed = active && Number.isFinite(startedAt) ? formatElapsed(now - startedAt) : "";
  const title = active
    ? waiting
      ? "等待确认"
      : "正在执行中"
    : toolCount > 0
      ? `执行工具 ${toolCount} 次`
      : hasReasoning
        ? "已思考"
        : "执行过程";

  useEffect(() => {
    if (!open || !active) return;
    const element = bodyRef.current;
    if (!element || !stickToBottom.current) return;
    element.scrollTop = element.scrollHeight;
  }, [open, active, items]);

  useEffect(() => {
    if (open) stickToBottom.current = true;
  }, [open]);

  return (
    <div className="overflow-hidden rounded-xl border border-line/70 bg-panel/60">
      <button
        type="button"
        onClick={() => setUserOpen((value) => !(value ?? active))}
        aria-expanded={open}
        title={open ? "收起执行过程" : "展开执行过程"}
        className="flex w-full items-center gap-2 px-2.5 py-2 text-left transition hover:bg-panel"
      >
        <ChevronRight
          className={cn("size-3.5 shrink-0 text-faint transition-transform", open && "rotate-90")}
          strokeWidth={2}
        />
        {active && (
          <Loader2 className="size-3 shrink-0 animate-spin text-brand" strokeWidth={2.2} />
        )}
        <span className={cn("text-[12px] font-medium", active ? "text-ink-soft" : "text-muted")}>
          {title}
        </span>
        {elapsed && <span className="text-[11.5px] tabular-nums text-faint">· {elapsed}</span>}
      </button>
      {open && (
        <div
          ref={bodyRef}
          onScroll={() => {
            const element = bodyRef.current;
            if (!element) return;
            stickToBottom.current =
              element.scrollHeight - element.scrollTop - element.clientHeight < 24;
          }}
          className="scroll-thin max-h-[240px] overflow-y-auto border-t border-line/60 px-1 py-1"
        >
          {items.map((item, index) =>
            item.kind === "text" ? (
              <ProcessNote key={item.key} content={item.content} highlight={highlight} />
            ) : item.kind === "reasoning" ? (
              <ReasoningNote
                key={item.key}
                content={item.content}
                thinking={active && item.streaming === true && index === items.length - 1}
              />
            ) : (
              <ProcessStep key={item.key} step={item.step} />
            ),
          )}
        </div>
      )}
    </div>
  );
}

function ThinkingIndicator() {
  return (
    <div className="flex items-center gap-2 py-0.5 text-[12.5px] text-muted">
      <span className="flex items-center gap-1">
        <span className="typing-dot" />
        <span className="typing-dot" />
        <span className="typing-dot" />
      </span>
      正在思考…
    </div>
  );
}

function buildTurns(messages: Message[], tasks: Task[]): Turn[] {
  const turns: Turn[] = [];
  for (const message of messages) {
    if (message.role === "user") {
      turns.push({ kind: "user", key: message.id, message });
      continue;
    }
    if (message.role !== "assistant") continue;
    const calls = message.toolCalls ?? [];
    if (message.content.trim().length === 0 && calls.length === 0) continue;
    const previous = turns[turns.length - 1];
    if (
      message.taskId &&
      previous?.kind === "assistant" &&
      previous.taskId === message.taskId
    ) {
      previous.messages.push(message);
      continue;
    }
    turns.push({
      kind: "assistant",
      key: `turn-${message.taskId ?? message.id}`,
      taskId: message.taskId ?? null,
      createdAt: message.createdAt,
      messages: [message],
    });
  }

  // Tasks are created in order alongside user messages, so an interrupted task
  // with no persisted assistant message still lines up with its user turn.
  const attached = new Set<string>();
  const userTurnIndexes: number[] = [];
  turns.forEach((turn, index) => {
    if (turn.kind === "user") userTurnIndexes.push(index);
    else if (turn.taskId) attached.add(turn.taskId);
  });
  const orphanByUserTurn = new Map<number, Task>();
  tasks.forEach((task, index) => {
    if (task.status !== "cancelled" || attached.has(task.id)) return;
    const userTurnIndex = userTurnIndexes[index];
    if (userTurnIndex === undefined) return;
    orphanByUserTurn.set(userTurnIndex, task);
  });
  if (orphanByUserTurn.size === 0) return turns;

  const merged: Turn[] = [];
  turns.forEach((turn, index) => {
    merged.push(turn);
    const task = orphanByUserTurn.get(index);
    if (task) {
      merged.push({
        kind: "assistant",
        key: `turn-${task.id}`,
        taskId: task.id,
        createdAt: task.createdAt,
        messages: [],
      });
    }
  });
  return merged;
}

function buildTimeline(
  turn: AssistantTurn,
  steps: TaskStep[],
  live: boolean,
  streamingContent: string,
  streamingReasoning: string,
): TimelineSegment[] {
  const segments: TimelineSegment[] = [];
  const pending = [...steps];
  const takeStep = (name: string): TaskStep | undefined => {
    const index = pending.findIndex((step) => step.name === name);
    if (index === -1) return undefined;
    return pending.splice(index, 1)[0];
  };

  for (const message of turn.messages) {
    if (message.reasoning && message.reasoning.trim().length > 0) {
      segments.push({
        kind: "reasoning",
        key: `reasoning-${message.id}`,
        content: message.reasoning,
      });
    }
    if (message.content.trim().length > 0) {
      segments.push({ kind: "text", key: `text-${message.id}`, content: message.content });
    }
    for (const call of message.toolCalls ?? []) {
      const name = call.function?.name ?? "";
      const step = takeStep(name);
      if (step) {
        segments.push({ kind: "step", key: step.id, step });
      } else {
        // The step row can arrive a moment after the assistant message that requested it.
        segments.push({
          kind: "step",
          key: `call-${call.id}`,
          step: {
            seq: 0,
            id: `call-${call.id}`,
            taskId: turn.taskId ?? "",
            sessionId: "",
            kind: "tool",
            name,
            status: "running",
            detail: parseArguments(call.function?.arguments),
            output: null,
            createdAt: message.createdAt,
          },
        });
      }
    }
  }
  for (const step of pending) {
    segments.push({ kind: "step", key: step.id, step });
  }
  if (live && streamingReasoning.trim().length > 0) {
    segments.push({
      kind: "reasoning",
      key: `stream-reasoning-${turn.key}`,
      content: streamingReasoning,
      streaming: true,
    });
  }
  if (live && streamingContent.trim().length > 0) {
    segments.push({
      kind: "text",
      key: `stream-${turn.key}`,
      content: streamingContent,
      streaming: true,
    });
  }
  return segments;
}

const EMPTY_STEPS: TaskStep[] = [];

interface TokenDetails {
  input: number;
  output: number;
  total: number;
}

function getTokenDetails(task: Task): TokenDetails | null {
  const input = Math.max(task.inputTokens ?? 0, 0);
  const output = Math.max(task.outputTokens ?? 0, 0);
  const total = input + output;
  if (total <= 0) return null;
  return { input, output, total };
}

function TokenRow({ label, value, strong }: { label: string; value: string; strong?: boolean }) {
  return (
    <div className="flex items-center justify-between gap-3 text-[12px] leading-5">
      <span className="text-muted">{label}</span>
      <span className={cn("tabular-nums text-ink", strong ? "font-semibold" : "font-medium")}>
        {value}
      </span>
    </div>
  );
}

function TokenStats({ task }: { task: Task }) {
  const details = useMemo(() => getTokenDetails(task), [task]);
  const [open, setOpen] = useState(false);
  const [position, setPosition] = useState<{
    left: number;
    top: number;
    above: boolean;
  } | null>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const closeTimer = useRef<number | null>(null);

  const cancelClose = () => {
    if (closeTimer.current !== null) {
      window.clearTimeout(closeTimer.current);
      closeTimer.current = null;
    }
  };

  useEffect(() => {
    if (!open) return;
    const close = () => setOpen(false);
    window.addEventListener("scroll", close, true);
    window.addEventListener("resize", close);
    return () => {
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("resize", close);
    };
  }, [open]);

  useEffect(
    () => () => {
      if (closeTimer.current !== null) window.clearTimeout(closeTimer.current);
    },
    [],
  );

  if (!details) return null;

  const scheduleClose = () => {
    cancelClose();
    closeTimer.current = window.setTimeout(() => setOpen(false), 140);
  };

  const openPopover = () => {
    cancelClose();
    const rect = triggerRef.current?.getBoundingClientRect();
    if (!rect) return;
    const width = 220;
    const margin = 12;
    const left = Math.max(
      margin,
      Math.min(rect.left + rect.width / 2 - width / 2, window.innerWidth - width - margin),
    );
    const above = rect.top > 240;
    setPosition({ left, top: above ? rect.top - 8 : rect.bottom + 8, above });
    setOpen(true);
  };

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        aria-label={`Token 用量 ${formatTokenCount(details.total)}`}
        aria-expanded={open}
        onMouseEnter={openPopover}
        onMouseLeave={scheduleClose}
        onFocus={openPopover}
        onBlur={scheduleClose}
        onClick={openPopover}
        className="inline-flex items-center gap-1 rounded-md text-faint transition hover:text-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/20"
      >
        <Coins className="size-3" strokeWidth={1.8} />
        <span>{formatTokenCount(details.total)}</span>
      </button>
      {open &&
        position &&
        createPortal(
          <div
            role="tooltip"
            onMouseEnter={cancelClose}
            onMouseLeave={scheduleClose}
            style={
              position.above
                ? { left: position.left, top: position.top, transform: "translateY(-100%)" }
                : { left: position.left, top: position.top }
            }
            className="fixed z-50 w-[220px] rounded-2xl border border-line bg-surface p-3.5 text-left shadow-[0_22px_60px_-24px_rgba(15,23,42,0.55)]"
          >
            <div className="text-[12px] font-semibold text-ink">Token 用量</div>
            <div className="mt-3 space-y-1.5">
              <TokenRow label="输入" value={formatTokenCount(details.input)} />
              <TokenRow label="输出" value={formatTokenCount(details.output)} />
            </div>
            <div className="mt-3 border-t border-line/70 pt-2.5">
              <TokenRow label="总消耗" value={formatTokenCount(details.total)} strong />
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}

function TaskOutcome({
  task,
  leading,
  className,
}: {
  task: Task;
  leading?: ReactNode;
  className?: string;
}) {
  if (task.status !== "completed" && task.status !== "cancelled") return null;
  const durationMs = task.finishedAt
    ? Date.parse(task.finishedAt) - Date.parse(task.createdAt)
    : NaN;
  const duration = formatRunDuration(durationMs);
  const model = task.model?.trim() ?? "";
  const hasTokens = (task.inputTokens ?? 0) + (task.outputTokens ?? 0) > 0;
  const speed =
    (task.outputTokens ?? 0) > 0 && (task.generationMs ?? 0) > 0
      ? formatTokenSpeed(((task.outputTokens ?? 0) * 1000) / (task.generationMs ?? 0))
      : "";
  const firstTokenLatency = task.firstTokenMs ?? 0;
  const speedTitle =
    firstTokenLatency > 0
      ? `输出速度\n首字延迟 ${formatDuration(firstTokenLatency)}`
      : "输出速度";
  const items: ReactNode[] = [];
  if (task.status === "completed") {
    items.push(
      <span
        key="completed"
        role="img"
        aria-label="已完成"
        title="已完成"
        className="inline-flex items-center text-brand"
      >
        <CheckCircle2 className="size-3" strokeWidth={2.1} />
      </span>,
    );
  } else {
    items.push(
      <span key="cancelled" className="inline-flex items-center gap-1">
        <Ban className="size-3" strokeWidth={2} />
        已中断
      </span>,
    );
  }
  if (duration) items.push(<span key="duration">用时 {duration}</span>);
  if (model) {
    items.push(
      <span
        key="model"
        aria-label={model}
        className="group/model relative inline-flex min-w-0 max-w-[150px]"
      >
        <span className="truncate">{model}</span>
        <span
          role="tooltip"
          className="pointer-events-none invisible absolute bottom-full left-0 z-30 mb-1.5 whitespace-nowrap rounded-md border border-line bg-surface px-2 py-1 text-[11px] leading-4 text-ink-soft opacity-0 shadow-[0_8px_24px_-12px_rgba(15,23,42,0.45)] transition duration-150 group-hover/model:visible group-hover/model:opacity-100"
        >
          {model}
        </span>
      </span>,
    );
  }
  if (hasTokens) items.push(<TokenStats key="tokens" task={task} />);
  if (speed) {
    items.push(
      <span key="speed" className="inline-flex items-center gap-1 tabular-nums" title={speedTitle}>
        <Zap className="size-3" strokeWidth={1.8} />
        {speed}
      </span>,
    );
  }
  if (!leading && items.length === 0) return null;
  return (
    <div
      className={cn(
        "flex flex-wrap items-center gap-x-1.5 gap-y-1 text-[11.5px] leading-5 text-faint",
        className,
      )}
    >
      {leading}
      {items.flatMap((item, index) =>
        index === 0
          ? [item]
          : [<span key={`sep-${index}`} aria-hidden="true">·</span>, item],
      )}
    </div>
  );
}

function DeliverableActions({ artifact }: { artifact: Artifact }) {
  const showToast = useAppStore((state) => state.showToast);
  const run = async (reveal: boolean) => {
    try {
      if (reveal) await api.revealArtifact(artifact.id);
      else await api.openArtifact(artifact.id);
    } catch (failure) {
      showToast(errorMessage(failure), "error");
    }
  };
  return (
    <>
      <IconAction label="用系统程序打开" onClick={() => void run(false)}>
        <ExternalLink className="size-3.5" strokeWidth={1.8} />
      </IconAction>
      <IconAction label="在文件夹中显示" onClick={() => void run(true)}>
        <FolderOpen className="size-3.5" strokeWidth={1.8} />
      </IconAction>
    </>
  );
}

function DeliverableImage({ artifact }: { artifact: Artifact }) {
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const showToast = useAppStore((state) => state.showToast);
  useEffect(() => {
    let cancelled = false;
    setSrc(null);
    setFailed(false);
    api
      .previewArtifact(artifact.id)
      .then((preview) => {
        if (cancelled) return;
        if (preview.exists && preview.dataUrl) setSrc(preview.dataUrl);
        else setFailed(true);
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [artifact.id]);
  const open = async () => {
    try {
      await api.openArtifact(artifact.id);
    } catch (failure) {
      showToast(errorMessage(failure), "error");
    }
  };
  const Icon = artifactIcon(artifact.name);
  return (
    <div className="overflow-hidden rounded-xl border border-line/80 bg-surface transition hover:border-line-strong hover:shadow-sm">
      <button
        type="button"
        onClick={() => void open()}
        aria-label={`打开 ${artifact.name}`}
        title="用系统程序打开"
        className="flex aspect-[16/10] w-full items-center justify-center overflow-hidden bg-canvas"
      >
        {src ? (
          <img src={src} alt={artifact.name} className="h-full w-full object-contain" />
        ) : failed ? (
          <Icon className="size-7 text-faint" strokeWidth={1.5} />
        ) : (
          <Loader2 className="size-4 animate-spin text-faint" strokeWidth={2} />
        )}
      </button>
      <div className="flex items-center gap-1.5 border-t border-line/60 px-2.5 py-1.5">
        <span
          className="min-w-0 flex-1 truncate text-[11.5px] font-medium text-ink-soft"
          title={artifact.name}
        >
          {artifact.name}
        </span>
        <span className="shrink-0 text-[10.5px] tabular-nums text-faint">
          {formatBytes(artifact.size)}
        </span>
        <DeliverableActions artifact={artifact} />
      </div>
    </div>
  );
}

function DeliverableRow({ artifact }: { artifact: Artifact }) {
  const Icon = artifactIcon(artifact.name);
  return (
    <div className="flex items-center gap-2.5 rounded-xl border border-line/80 bg-surface px-2.5 py-2 transition hover:border-line-strong hover:shadow-sm">
      <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-canvas text-muted">
        <Icon className="size-4" strokeWidth={1.8} />
      </span>
      <span className="min-w-0 flex-1">
        <span
          className="block truncate text-[12px] font-medium text-ink-soft"
          title={artifact.name}
        >
          {artifact.name}
        </span>
        <span className="mt-0.5 block truncate text-[10.5px] text-faint" title={artifact.path}>
          {artifact.relativePath} · {formatBytes(artifact.size)}
        </span>
      </span>
      <DeliverableActions artifact={artifact} />
    </div>
  );
}

function Deliverables({ artifacts }: { artifacts: Artifact[] }) {
  if (artifacts.length === 0) return null;
  const images = artifacts.filter((artifact) =>
    artifact.mime.toLowerCase().startsWith("image/"),
  );
  const files = artifacts.filter(
    (artifact) => !artifact.mime.toLowerCase().startsWith("image/"),
  );
  return (
    <div className="mt-3">
      <div className="mb-1.5 flex items-center gap-1.5 text-[11.5px] font-medium text-muted">
        <PackageOpen className="size-3.5" strokeWidth={1.8} />
        <span>交付产物</span>
        <span className="text-faint tabular-nums">{artifacts.length}</span>
      </div>
      {images.length > 0 && (
        <div
          className={cn(
            "grid gap-2.5",
            images.length === 1
              ? "max-w-[420px] grid-cols-1"
              : images.length === 2
                ? "grid-cols-2"
                : "grid-cols-2 sm:grid-cols-3",
          )}
        >
          {images.map((artifact) => (
            <DeliverableImage key={artifact.id} artifact={artifact} />
          ))}
        </div>
      )}
      {files.length > 0 && (
        <div
          className={cn(
            "grid gap-2",
            images.length > 0 && "mt-2.5",
            files.length > 1 && "sm:grid-cols-2",
          )}
        >
          {files.map((artifact) => (
            <DeliverableRow key={artifact.id} artifact={artifact} />
          ))}
        </div>
      )}
    </div>
  );
}

interface AssistantMessageProps {
  turn: AssistantTurn;
  task: Task | null;
  live: boolean;
  streamingContent: string;
  streamingReasoning: string;
  highlight?: string;
  busy: boolean;
  isLatest: boolean;
  branchMessageId: string | null;
}

const AssistantMessage = memo(function AssistantMessage({
  turn,
  task,
  live,
  streamingContent,
  streamingReasoning,
  highlight,
  busy,
  isLatest,
  branchMessageId,
}: AssistantMessageProps) {
  const steps = task?.steps ?? EMPTY_STEPS;
  const segments = useMemo(
    () => buildTimeline(turn, steps, live, streamingContent, streamingReasoning),
    [turn, steps, live, streamingContent, streamingReasoning],
  );
  const sessionArtifacts = useAppStore((state) => state.artifacts);
  const deliverables = useMemo(
    () =>
      turn.taskId
        ? sessionArtifacts
            .filter((artifact) => artifact.taskId === turn.taskId)
            .sort(
              (a, b) =>
                a.createdAt.localeCompare(b.createdAt) || a.name.localeCompare(b.name),
            )
        : [],
    [sessionArtifacts, turn.taskId],
  );
  const active = task ? isTaskActive(task) : live;
  const lastSegment = segments[segments.length - 1];
  const conclusion = lastSegment?.kind === "text" ? lastSegment : null;
  const processItems = conclusion ? segments.slice(0, -1) : segments;
  const showProcess = processItems.length > 0;
  const showThinking = active && !conclusion && !showProcess;
  const showCopy = Boolean(conclusion) && !conclusion?.streaming;
  const createdAt = turn.createdAt || task?.createdAt || "";
  const hasBody = showProcess || Boolean(conclusion) || showThinking;
  const sessionId = useAppStore((state) => state.activeSessionId);
  const regenerateMessage = useAppStore((state) => state.regenerateMessage);
  const branchFromMessage = useAppStore((state) => state.branchFromMessage);
  const [regenerating, setRegenerating] = useState(false);
  const canAct = !active && !live;
  const actionCount = (showCopy ? 1 : 0) + (branchMessageId && sessionId ? 1 : 0) + (isLatest ? 1 : 0);
  const outcomeActions = canAct && actionCount > 0 ? (
    <span className="flex items-center gap-0.5">
      {showCopy && conclusion && (
        <CopyMessageButton text={conclusion.content} label="复制回答" className="-ml-1 size-5" />
      )}
      {branchMessageId && sessionId && (
        <IconAction
          label="从这条回复分支会话"
          disabled={busy}
          onClick={() => void branchFromMessage(sessionId, branchMessageId)}
        >
          <GitBranch className="size-3" strokeWidth={1.8} />
        </IconAction>
      )}
      {isLatest && (
        <IconAction
          label="重新生成"
          disabled={busy || regenerating}
          onClick={async () => {
            if (!sessionId) return;
            setRegenerating(true);
            try {
              await regenerateMessage(sessionId);
            } finally {
              setRegenerating(false);
            }
          }}
        >
          <RefreshCw className={cn("size-3", regenerating && "animate-spin")} strokeWidth={1.8} />
        </IconAction>
      )}
    </span>
  ) : showCopy && conclusion ? (
    <CopyMessageButton text={conclusion.content} label="复制回答" className="-ml-1 size-5" />
  ) : undefined;

  return (
    <div className="flex animate-fade-up gap-3.5">
      <div className="mt-0.5 shrink-0">
        <LogoMark size={28} />
      </div>
      <div className="min-w-0 flex-1">
        {(live || hasBody) && (
          <div className="mb-2 flex items-center gap-2 text-[12px]">
            <span className="font-semibold text-ink">OpenWork</span>
            {createdAt && (
              <span className="tabular-nums text-faint">{formatFullDateTime(createdAt)}</span>
            )}
            {live && <span className="text-faint">正在回复</span>}
          </div>
        )}
        {hasBody && (
          <div className="space-y-3">
            {showProcess && (
              <ProcessBox items={processItems} task={task} active={active} highlight={highlight} />
            )}
            {conclusion && (
              <div className={cn(conclusion.streaming && "streaming-caret")}>
                <Markdown content={conclusion.content} highlight={highlight} />
              </div>
            )}
            {showThinking && <ThinkingIndicator />}
          </div>
        )}
        {deliverables.length > 0 && <Deliverables artifacts={deliverables} />}
        {task ? (
          <TaskOutcome
            task={task}
            className={hasBody ? "mt-2" : undefined}
            leading={outcomeActions}
          />
        ) : (
          outcomeActions && <div className={cn(hasBody && "mt-2")}>{outcomeActions}</div>
        )}
        {task && !active && (task.fileChanges?.length ?? 0) > 0 && (
          <div className="mt-2 flex items-center gap-4">
            <ReviewTaskFilesButton taskId={task.id} />
            {task.fileChanges?.some((file) => file.reversible !== false) && (
              <RevertTaskFilesButton taskId={task.id} />
            )}
          </div>
        )}
      </div>
    </div>
  );
});

function ReviewTaskFilesButton({ taskId }: { taskId: string }) {
  const openDiffReview = useAppStore((state) => state.openDiffReview);
  return (
    <button
      type="button"
      onClick={() => openDiffReview(taskId)}
      className="inline-flex items-center gap-1 rounded-md text-[11.5px] text-faint transition hover:text-ink"
    >
      <FileDiff className="size-3" strokeWidth={1.8} />
      查看修改
    </button>
  );
}

function RevertTaskFilesButton({ taskId }: { taskId: string }) {
  const revertTaskFiles = useAppStore((state) => state.revertTaskFiles);
  const [busy, setBusy] = useState(false);
  return (
    <button
      type="button"
      disabled={busy}
      onClick={async () => {
        setBusy(true);
        try {
          await revertTaskFiles(taskId);
        } finally {
          setBusy(false);
        }
      }}
      className="inline-flex items-center gap-1 rounded-md text-[11.5px] text-faint transition hover:text-ink disabled:opacity-60"
    >
      <RotateCcw className="size-3" strokeWidth={1.8} />
      {busy ? "正在撤销…" : "撤销本次文件修改"}
    </button>
  );
}

function FailedTaskCard({ task }: { task: Task }) {
  const resumeTask = useAppStore((state) => state.resumeTask);
  const sessionId = useAppStore((state) => state.activeSessionId);
  const regenerateMessage = useAppStore((state) => state.regenerateMessage);
  const [resuming, setResuming] = useState(false);
  const [retrying, setRetrying] = useState(false);
  const error = task.error ?? "任务执行被中断";
  const configHint = /模型|HTTP|连接|API|响应|超时/i.test(error);
  return (
    <div className="flex animate-fade-up items-start gap-3 rounded-2xl border border-danger/15 bg-danger-soft/70 px-4 py-3.5">
      <AlertCircle className="mt-0.5 size-4 shrink-0 text-danger" strokeWidth={2} />
      <div className="min-w-0">
        <div className="text-[13px] font-semibold text-danger">
          {task.status === "interrupted" ? "上次任务被中断" : "这次任务没有完成"}
        </div>
        <div className="mt-1 whitespace-pre-wrap break-words text-[12.5px] leading-[1.7] text-danger">
          {error}
        </div>
        {configHint && (
          <div className="mt-1.5 text-[11.5px] leading-[1.6] text-danger/75">
            可以在左下角设置里检查模型配置，然后重新发送。
          </div>
        )}
        <div className="mt-2.5 flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={resuming}
            onClick={async () => {
              setResuming(true);
              try {
                await resumeTask(task.id);
              } finally {
                setResuming(false);
              }
            }}
            className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[11.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-60"
          >
            <RotateCcw className="size-3" strokeWidth={1.8} />
            {resuming ? "正在继续…" : "继续运行"}
          </button>
          <button
            type="button"
            disabled={retrying || !sessionId}
            onClick={async () => {
              if (!sessionId) return;
              setRetrying(true);
              try {
                await regenerateMessage(sessionId);
              } finally {
                setRetrying(false);
              }
            }}
            className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[11.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-60"
          >
            <RefreshCw className="size-3" strokeWidth={1.8} />
            {retrying ? "正在重试…" : "重新生成"}
          </button>
        </div>
      </div>
    </div>
  );
}

interface MessageListProps {
  activeSessionId: string | null;
  messages: Message[];
  tasks: Task[];
  streaming?: StreamingInfo;
  latestTask: Task | null;
  loading: boolean;
  flight?: SendFlight | null;
  onFlightDone?: (id: number) => void;
}

export function MessageList({
  activeSessionId,
  messages,
  tasks,
  streaming,
  latestTask,
  loading,
  flight,
  onFlightDone,
}: MessageListProps) {
  const { scrollRef, fadeRef } = useScrollFade<HTMLDivElement>();
  const stickToBottom = useRef(true);
  const messageHighlight = useAppStore((state) => state.messageHighlight);
  const [ghost, setGhost] = useState<{ flight: SendFlight; target: FlightTarget } | null>(null);
  const [landedFlightId, setLandedFlightId] = useState<number | null>(null);
  const [landedUserTurns, setLandedUserTurns] = useState<{
    sessionId: string | null;
    contents: Set<string>;
  } | null>(null);
  const startedFlightRef = useRef<number | null>(null);
  const flightDoneRef = useRef(onFlightDone);
  flightDoneRef.current = onFlightDone;

  const baseTurns = useMemo(() => buildTurns(messages, tasks), [messages, tasks]);
  const activeTask = latestTask && isTaskActive(latestTask) ? latestTask : null;
  const turns = useMemo(() => {
    const streamingVisible =
      !!streaming && !messages.some((message) => message.id === streaming.messageId);
    const liveTaskId = streamingVisible && streaming ? streaming.taskId : (activeTask?.id ?? null);
    if (!liveTaskId) {
      return { list: baseTurns, liveKey: null as string | null };
    }
    const last = baseTurns[baseTurns.length - 1];
    if (last?.kind === "assistant" && last.taskId === liveTaskId) {
      return { list: baseTurns, liveKey: last.key };
    }
    const liveTurn: AssistantTurn = {
      kind: "assistant",
      key: `turn-${liveTaskId}`,
      taskId: liveTaskId,
      createdAt: activeTask?.id === liveTaskId ? activeTask.createdAt : "",
      messages: [],
    };
    return { list: [...baseTurns, liveTurn], liveKey: liveTurn.key };
  }, [baseTurns, messages, streaming, activeTask]);
  const failedTask =
    latestTask &&
    (latestTask.status === "failed" || latestTask.status === "interrupted")
      ? latestTask
      : null;
  const failedError = failedTask ? (failedTask.error ?? "任务未完成") : null;
  const showEmpty = !loading && turns.list.length === 0 && !failedError;
  const taskById = useMemo(() => new Map(tasks.map((task) => [task.id, task])), [tasks]);
  const turnMarks = useMemo<TurnMark[]>(
    () =>
      turns.list
        .filter((turn): turn is Extract<Turn, { kind: "user" }> => turn.kind === "user")
        .map((turn) => ({ key: turn.key, content: turn.message.content })),
    [turns.list],
  );
  const totalContentLength = useMemo(
    () =>
      turns.list.reduce((sum, turn) => {
        if (turn.kind === "user") return sum + turn.message.content.length;
        return sum + turn.messages.reduce((acc, message) => acc + message.content.length, 0);
      }, 0),
    [turns.list],
  );
  const showTurnRail =
    !loading && turnMarks.length > 0 && (turnMarks.length > 3 || totalContentLength > 1000);
  const jumpToTurn = (key: string) => {
    const container = scrollRef.current;
    if (!container) return;
    const target = container.querySelector<HTMLElement>(
      `[data-turn-key="${CSS.escape(key)}"]`,
    );
    if (!target) return;
    stickToBottom.current = false;
    target.scrollIntoView({ behavior: "smooth", block: "center" });
  };

  const flightSessionMatches =
    !!flight && (flight.sessionId === null || flight.sessionId === activeSessionId);
  const flightTargetTurn = useMemo(() => {
    if (!flight || !flightSessionMatches) return null;
    for (let index = turns.list.length - 1; index >= 0; index -= 1) {
      const turn = turns.list[index];
      if (turn.kind === "user" && turn.message.content === flight.matchContent) return turn;
    }
    return null;
  }, [flight, flightSessionMatches, turns.list]);
  const flightTargetKey = flightTargetTurn?.key ?? null;
  const flightTargetHidden = Boolean(flight && flightTargetKey && landedFlightId !== flight.id);
  const handleFlightReveal = (done: SendFlight) => {
    setLandedFlightId(done.id);
    setLandedUserTurns((prev) => {
      const contents = new Set(prev?.contents);
      contents.add(done.matchContent);
      return { sessionId: activeSessionId, contents };
    });
  };

  useEffect(() => {
    stickToBottom.current = true;
    const element = scrollRef.current;
    if (element) element.scrollTop = element.scrollHeight;
  }, [activeSessionId]);

  useEffect(() => {
    const element = scrollRef.current;
    if (!element || !stickToBottom.current) return;
    element.scrollTop = element.scrollHeight;
  }, [
    turns.list,
    tasks,
    streaming?.content,
    streaming?.reasoning,
    streaming?.messageId,
    failedError,
    loading,
    activeSessionId,
  ]);

  useEffect(() => {
    if (!messageHighlight || loading) return;
    const container = scrollRef.current;
    if (!container) return;
    const frame = window.requestAnimationFrame(() => {
      const mark = container.querySelector("mark");
      if (!mark) return;
      stickToBottom.current = false;
      mark.scrollIntoView({ block: "center" });
    });
    return () => window.cancelAnimationFrame(frame);
  }, [messageHighlight, loading, messages, scrollRef]);

  useEffect(() => {
    setLandedFlightId(null);
    setLandedUserTurns(null);
  }, [activeSessionId]);

  useEffect(() => {
    if (!flight) {
      startedFlightRef.current = null;
      setGhost((prev) => (prev ? null : prev));
      return;
    }
    if (startedFlightRef.current === flight.id || !flightTargetKey) return;
    setGhost((prev) => (prev && prev.flight.id !== flight.id ? null : prev));
    let cancelled = false;
    let frame = 0;
    let tries = 0;
    const measure = () => {
      if (cancelled) return;
      const container = scrollRef.current;
      const turnEl = container?.querySelector<HTMLElement>(
        `[data-turn-key="${CSS.escape(flightTargetKey)}"]`,
      );
      const bubble = turnEl?.querySelector<HTMLElement>("[data-user-bubble]");
      const contentEl = turnEl?.querySelector<HTMLElement>("[data-user-bubble-content]");
      if (!container || !bubble || !contentEl) {
        if (tries < 12) {
          tries += 1;
          frame = window.requestAnimationFrame(measure);
        } else {
          flightDoneRef.current?.(flight.id);
        }
        return;
      }
      if (stickToBottom.current) container.scrollTop = container.scrollHeight;
      const containerRect = container.getBoundingClientRect();
      const bubbleRect = bubble.getBoundingClientRect();
      const contentRect = contentEl.getBoundingClientRect();
      const inView =
        bubbleRect.bottom > containerRect.top + 4 && bubbleRect.top < containerRect.bottom - 4;
      if (
        !inView ||
        bubbleRect.width <= 0 ||
        bubbleRect.height <= 0 ||
        contentRect.width <= 0 ||
        contentRect.height <= 0
      ) {
        flightDoneRef.current?.(flight.id);
        return;
      }
      const style = window.getComputedStyle(contentEl);
      startedFlightRef.current = flight.id;
      setGhost({
        flight,
        target: {
          bubble: {
            left: bubbleRect.left,
            top: bubbleRect.top,
            width: bubbleRect.width,
            height: bubbleRect.height,
          },
          content: {
            left: contentRect.left,
            top: contentRect.top,
            width: contentRect.width,
            height: contentRect.height,
          },
          fontSize: Number.parseFloat(style.fontSize) || 14,
          lineHeight: Number.parseFloat(style.lineHeight) || 23.8,
          color: style.color || "currentColor",
        },
      });
    };
    frame = window.requestAnimationFrame(measure);
    return () => {
      cancelled = true;
      window.cancelAnimationFrame(frame);
    };
  }, [flight, flightTargetKey, scrollRef]);

  return (
    <div ref={fadeRef} className="relative flex min-h-0 flex-1 flex-col">
      <div
        ref={scrollRef}
        onScroll={() => {
          const element = scrollRef.current;
          if (!element) return;
          stickToBottom.current =
            element.scrollHeight - element.scrollTop - element.clientHeight < 110;
        }}
        className="scroll-thin min-h-0 flex-1 overflow-y-auto"
      >
        {loading ? (
          <div className="flex h-full items-center justify-center gap-2.5 text-[12.5px] text-muted">
            <Loader2 className="size-4 animate-spin" strokeWidth={2} />
            正在载入任务…
          </div>
        ) : showEmpty ? null : (
          <div className="mx-auto w-full max-w-[800px] space-y-7 px-7 pb-8 pt-7">
            {turns.list.map((turn, index) => {
              if (turn.kind === "user") {
                const isTarget = flightTargetKey === turn.key;
                const suppressEnter =
                  isTarget ||
                  (landedUserTurns !== null &&
                    landedUserTurns.contents.has(turn.message.content) &&
                    (landedUserTurns.sessionId === null ||
                      activeSessionId === null ||
                      landedUserTurns.sessionId === activeSessionId));
                return (
                  <div key={turn.key} data-turn-key={turn.key}>
                    <UserMessage
                      message={turn.message}
                      highlight={messageHighlight}
                      hasLater={index < turns.list.length - 1}
                      busy={loading || Boolean(activeTask)}
                      hidden={isTarget && flightTargetHidden}
                      suppressEnter={suppressEnter}
                    />
                  </div>
                );
              }
              const live = turns.liveKey === turn.key;
              return (
                <AssistantMessage
                  key={turn.key}
                  turn={turn}
                  task={turn.taskId ? (taskById.get(turn.taskId) ?? null) : null}
                  live={live}
                  streamingContent={live ? (streaming?.content ?? "") : ""}
                  streamingReasoning={live ? (streaming?.reasoning ?? "") : ""}
                  highlight={messageHighlight}
                  busy={loading || Boolean(activeTask)}
                  isLatest={index === turns.list.length - 1}
                  branchMessageId={turn.messages[turn.messages.length - 1]?.id ?? null}
                />
              );
            })}
            {failedTask && <FailedTaskCard task={failedTask} />}
          </div>
        )}
      </div>
      <div aria-hidden="true" className="scroll-fade-top scroll-fade-surface" />
      <div aria-hidden="true" className="scroll-fade-bottom scroll-fade-surface" />
      {showTurnRail && <TurnRail marks={turnMarks} onJump={jumpToTurn} />}
      {flight && ghost && (
        <FlightGhost
          key={ghost.flight.id}
          flight={ghost.flight}
          target={ghost.target}
          onReveal={() => handleFlightReveal(ghost.flight)}
          onDone={() => flightDoneRef.current?.(ghost.flight.id)}
        />
      )}
    </div>
  );
}
