import {
  memo,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentType,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import {
  AlertCircle,
  Ban,
  CheckCircle2,
  ChevronDown,
  Coins,
  FilePlus,
  FileText,
  FolderSearch,
  Globe,
  Loader2,
  ShieldAlert,
  Terminal,
  Wrench,
  XCircle,
} from "lucide-react";
import type { Message, Task, TaskStep } from "../lib/types";
import {
  cn,
  formatClock,
  formatRunDuration,
  formatTokenCount,
  toolLabel,
} from "../lib/utils";
import { LogoMark } from "./Brand";
import { Markdown } from "./Markdown";

type IconType = ComponentType<{ className?: string; strokeWidth?: number }>;

interface StreamingInfo {
  taskId: string;
  messageId: string;
  content: string;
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
  | { kind: "step"; key: string; step: TaskStep };

function UserMessage({ message }: { message: Message }) {
  return (
    <div className="flex animate-fade-up justify-end">
      <div className="max-w-[82%] whitespace-pre-wrap break-words rounded-2xl rounded-br-md border border-brand/10 bg-brand-soft px-4 py-3 text-[14px] leading-[1.7] text-ink shadow-[0_1px_1px_rgba(27,92,75,0.04)]">
        {message.content}
      </div>
    </div>
  );
}

function stepIcon(name: string): IconType {
  switch (name) {
    case "file_list":
      return FolderSearch;
    case "file_read":
      return FileText;
    case "file_write":
      return FilePlus;
    case "terminal_run":
      return Terminal;
    case "web_search":
      return Globe;
    case "web_fetch":
      return FileText;
    default:
      return Wrench;
  }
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
  const Icon = stepIcon(step.name);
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

  return (
    <div
      className={cn(
        "overflow-hidden rounded-xl border transition",
        step.status === "failed"
          ? "border-danger/20 bg-danger-soft/25"
          : step.status === "waiting_approval"
            ? "border-amber/25 bg-amber-soft/30"
            : "border-line/70 bg-panel/70",
        open && "bg-white/80",
      )}
    >
      <div className="flex items-center gap-2 px-2.5 py-1.5">
        <span className="flex size-5 shrink-0 items-center justify-center rounded-md bg-white text-muted ring-1 ring-line/80">
          <Icon className="size-3" strokeWidth={1.8} />
        </span>
        <span className="shrink-0 text-[12px] font-medium text-ink-soft">
          {toolLabel(step.name)}
        </span>
        {target ? (
          <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-muted" title={target}>
            {target}
          </span>
        ) : (
          <span className="flex-1" />
        )}
        <span className={cn("inline-flex shrink-0 items-center gap-1 text-[11px]", status.tone)}>
          {status.icon}
          {status.label}
        </span>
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
        <div className="space-y-1.5 border-t border-line/60 px-2.5 py-2">
          {step.name === "terminal_run" && command && (
            <code className="block break-all rounded-lg border border-line/70 bg-[#f4f1eb] px-2.5 py-1.5 font-mono text-[10.5px] leading-[1.6] text-ink-soft">
              {command}
            </code>
          )}
          {reason && (
            <div className="text-[11px] leading-[1.55] text-muted">目的：{reason}</div>
          )}
          {output && (
            <pre className="scroll-thin max-h-56 overflow-auto whitespace-pre-wrap break-words font-mono text-[10.5px] leading-[1.6] text-muted">
              {output}
            </pre>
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
): TimelineSegment[] {
  const segments: TimelineSegment[] = [];
  const pending = [...steps];
  const takeStep = (name: string): TaskStep | undefined => {
    const index = pending.findIndex((step) => step.name === name);
    if (index === -1) return undefined;
    return pending.splice(index, 1)[0];
  };

  for (const message of turn.messages) {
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
            className="fixed z-50 w-[220px] rounded-2xl border border-line bg-surface p-3.5 text-left shadow-[0_22px_60px_-24px_rgba(20,18,14,0.55)]"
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

function TaskOutcome({ task, className }: { task: Task; className?: string }) {
  if (task.status !== "completed" && task.status !== "cancelled") return null;
  const durationMs = task.finishedAt
    ? Date.parse(task.finishedAt) - Date.parse(task.createdAt)
    : NaN;
  const duration = formatRunDuration(durationMs);
  const toolCount = task.steps.length;
  const model = task.model?.trim() ?? "";
  const hasTokens = (task.inputTokens ?? 0) + (task.outputTokens ?? 0) > 0;
  return (
    <div
      className={cn(
        "flex flex-wrap items-center gap-x-1.5 gap-y-1 text-[11.5px] leading-5 text-faint",
        className,
      )}
    >
      {task.status === "completed" ? (
        <span className="inline-flex items-center gap-1 text-muted">
          <CheckCircle2 className="size-3 text-brand" strokeWidth={2.1} />
          已完成
        </span>
      ) : (
        <span className="inline-flex items-center gap-1">
          <Ban className="size-3" strokeWidth={2} />
          已中断
        </span>
      )}
      {duration && (
        <>
          <span aria-hidden="true">·</span>
          <span>用时 {duration}</span>
        </>
      )}
      {toolCount > 0 && (
        <>
          <span aria-hidden="true">·</span>
          <span>工具调用 {toolCount} 次</span>
        </>
      )}
      {model && (
        <>
          <span aria-hidden="true">·</span>
          <span className="max-w-[240px] truncate" title={model}>
            {model}
          </span>
        </>
      )}
      {hasTokens && (
        <>
          <span aria-hidden="true">·</span>
          <TokenStats task={task} />
        </>
      )}
    </div>
  );
}

interface AssistantMessageProps {
  turn: AssistantTurn;
  task: Task | null;
  live: boolean;
  streamingContent: string;
}

const AssistantMessage = memo(function AssistantMessage({
  turn,
  task,
  live,
  streamingContent,
}: AssistantMessageProps) {
  const steps = task?.steps ?? EMPTY_STEPS;
  const segments = useMemo(
    () => buildTimeline(turn, steps, live, streamingContent),
    [turn, steps, live, streamingContent],
  );
  const createdAt = turn.createdAt || task?.createdAt || "";
  const showThinking =
    live && !segments.some((segment) => segment.kind === "text" && segment.streaming);
  const hasBody = segments.length > 0 || showThinking;

  return (
    <div className="flex animate-fade-up gap-3.5">
      <div className="mt-0.5 shrink-0">
        <LogoMark size={28} />
      </div>
      <div className="min-w-0 flex-1">
        {(live || hasBody) && (
          <div className="mb-2 flex items-center gap-2 text-[12px]">
            <span className="font-semibold text-ink">OpenWork</span>
            {createdAt && <span className="text-faint">{formatClock(createdAt)}</span>}
            {live && <span className="text-faint">正在回复</span>}
          </div>
        )}
        {hasBody && (
          <div className="space-y-3">
            {segments.map((segment) =>
              segment.kind === "text" ? (
                <div key={segment.key} className={cn(segment.streaming && "streaming-caret")}>
                  <Markdown content={segment.content} />
                </div>
              ) : (
                <ProcessStep key={segment.key} step={segment.step} />
              ),
            )}
            {showThinking && <ThinkingIndicator />}
          </div>
        )}
        {task && <TaskOutcome task={task} className={hasBody ? "mt-3" : undefined} />}
      </div>
    </div>
  );
});

function FailedTaskCard({ error }: { error: string }) {
  const configHint = /模型|HTTP|连接|API|响应|超时/i.test(error);
  return (
    <div className="flex animate-fade-up items-start gap-3 rounded-2xl border border-danger/15 bg-danger-soft/70 px-4 py-3.5">
      <AlertCircle className="mt-0.5 size-4 shrink-0 text-danger" strokeWidth={2} />
      <div className="min-w-0">
        <div className="text-[13px] font-semibold text-danger">这次任务没有完成</div>
        <div className="mt-1 whitespace-pre-wrap break-words text-[12.5px] leading-[1.7] text-[#7f3a28]">
          {error}
        </div>
        {configHint && (
          <div className="mt-1.5 text-[11.5px] leading-[1.6] text-[#95604f]">
            可以在左下角设置里检查模型配置，然后重新发送。
          </div>
        )}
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
}

export function MessageList({
  activeSessionId,
  messages,
  tasks,
  streaming,
  latestTask,
  loading,
}: MessageListProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const stickToBottom = useRef(true);

  const baseTurns = useMemo(() => buildTurns(messages, tasks), [messages, tasks]);
  const turns = useMemo(() => {
    const streamingVisible =
      !!streaming && !messages.some((message) => message.id === streaming.messageId);
    if (!streamingVisible || !streaming) {
      return { list: baseTurns, liveKey: null as string | null };
    }
    const last = baseTurns[baseTurns.length - 1];
    if (last?.kind === "assistant" && last.taskId === streaming.taskId) {
      return { list: baseTurns, liveKey: last.key };
    }
    const liveTurn: AssistantTurn = {
      kind: "assistant",
      key: `turn-${streaming.taskId}`,
      taskId: streaming.taskId,
      createdAt: "",
      messages: [],
    };
    return { list: [...baseTurns, liveTurn], liveKey: liveTurn.key };
  }, [baseTurns, messages, streaming]);
  const failedError =
    latestTask?.status === "failed" && latestTask.error ? latestTask.error : null;
  const showEmpty = !loading && turns.list.length === 0 && !failedError;
  const taskById = useMemo(() => new Map(tasks.map((task) => [task.id, task])), [tasks]);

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
    streaming?.messageId,
    failedError,
    loading,
    activeSessionId,
  ]);

  return (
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
          {turns.list.map((turn) => {
            if (turn.kind === "user") {
              return <UserMessage key={turn.key} message={turn.message} />;
            }
            const live = turns.liveKey === turn.key;
            return (
              <AssistantMessage
                key={turn.key}
                turn={turn}
                task={turn.taskId ? (taskById.get(turn.taskId) ?? null) : null}
                live={live}
                streamingContent={live ? (streaming?.content ?? "") : ""}
              />
            );
          })}
          {failedError && latestTask?.status === "failed" && <FailedTaskCard error={failedError} />}
        </div>
      )}
    </div>
  );
}
