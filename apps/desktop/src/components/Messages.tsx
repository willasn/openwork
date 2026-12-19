import { useEffect, useRef, type ComponentType } from "react";
import {
  AlertCircle,
  ArrowUpRight,
  FileSpreadsheet,
  FileText,
  Folder,
  FolderSearch,
  Loader2,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import type { Message, Task } from "../lib/types";
import { formatClock } from "../lib/utils";
import { LogoMark } from "./Brand";
import { Markdown } from "./Markdown";

interface Suggestion {
  icon: ComponentType<{ className?: string; strokeWidth?: number }>;
  tone: "green" | "amber" | "blue";
  title: string;
  description: string;
  prompt: string;
}

const SUGGESTIONS: Suggestion[] = [
  {
    icon: FolderSearch,
    tone: "green",
    title: "整理工作区资料",
    description: "盘点文件，输出一份摘要",
    prompt:
      "先列出当前工作区里的文件，帮我梳理每份资料的内容要点，并把摘要写入 工作区概要.md。",
  },
  {
    icon: FileText,
    tone: "amber",
    title: "写一份周报",
    description: "Markdown 交付，结构清晰",
    prompt:
      "帮我写一份本周工作周报，按「本周完成 / 进行中 / 风险与需要的支持 / 下周计划」四部分整理，保存为 周报.md。",
  },
  {
    icon: FileSpreadsheet,
    tone: "blue",
    title: "用脚本生成表格",
    description: "写 Python 生成 Excel 文件",
    prompt:
      "请写一个 Python 脚本并运行，生成一份示例销售数据表 销售数据.xlsx，包含 产品、数量、单价、金额 四列和 10 行数据，生成后告诉我文件位置。",
  },
];

const TONE_CLASS: Record<Suggestion["tone"], string> = {
  green: "bg-brand-soft text-brand",
  amber: "bg-amber-soft text-amber",
  blue: "bg-info-soft text-info",
};

function EmptyState({
  configured,
  workspace,
  onPickSuggestion,
  onOpenSettings,
}: {
  configured: boolean;
  workspace: string;
  onPickSuggestion: (text: string) => void;
  onOpenSettings: () => void;
}) {
  return (
    <div className="mx-auto flex min-h-full w-full max-w-[780px] flex-col justify-center px-8 py-12">
      <div className="animate-fade-up">
        <div className="mb-5 inline-flex items-center gap-2 rounded-full border border-line bg-white/70 px-3 py-1.5 text-[11.5px] font-medium text-muted">
          <span className="flex size-4 items-center justify-center rounded-full bg-brand-soft text-brand">
            <Sparkles className="size-2.5" strokeWidth={2.2} />
          </span>
          本地优先 · 文件留在你的工作区
        </div>
        <h1 className="text-[32px] font-semibold leading-[1.25] tracking-[-0.03em] text-ink">
          把一件事，交给它做完。
        </h1>
        <p className="mt-3.5 max-w-[580px] text-[14px] leading-[1.8] text-muted">
          整理资料、写报告、处理数据、生成文档 —— OpenWork
          直接在你的工作区里动手，产出可以马上使用的文件。
        </p>

        {!configured && (
          <div className="mt-6 flex max-w-[560px] items-center justify-between gap-4 rounded-2xl border border-amber/20 bg-amber-soft/70 px-4 py-3">
            <div className="flex items-start gap-2.5">
              <AlertCircle className="mt-0.5 size-4 shrink-0 text-amber" strokeWidth={2} />
              <div className="text-[12.5px] leading-[1.65] text-[#7a5219]">
                还没有配置模型服务。填写兼容 OpenAI 的接口地址与模型名称，就可以开始。
              </div>
            </div>
            <button
              type="button"
              onClick={onOpenSettings}
              className="shrink-0 rounded-xl bg-white px-3 py-1.5 text-[12px] font-semibold text-ink shadow-sm ring-1 ring-line transition hover:ring-amber/40"
            >
              去设置
            </button>
          </div>
        )}

        <div className="mt-8 grid grid-cols-3 gap-3">
          {SUGGESTIONS.map((suggestion) => {
            const Icon = suggestion.icon;
            return (
              <button
                key={suggestion.title}
                type="button"
                onClick={() => onPickSuggestion(suggestion.prompt)}
                className="group flex flex-col items-start rounded-2xl border border-line bg-white/80 p-4 text-left shadow-[0_1px_2px_rgba(31,30,27,0.03)] transition duration-200 hover:-translate-y-0.5 hover:border-brand/25 hover:bg-white hover:shadow-[0_16px_32px_-24px_rgba(27,92,75,0.6)]"
              >
                <div className="flex w-full items-start justify-between">
                  <span
                    className={`flex size-9 items-center justify-center rounded-xl ${TONE_CLASS[suggestion.tone]}`}
                  >
                    <Icon className="size-[18px]" strokeWidth={1.8} />
                  </span>
                  <ArrowUpRight
                    className="size-4 text-faint opacity-0 transition group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:opacity-100"
                    strokeWidth={1.9}
                  />
                </div>
                <div className="mt-3.5 text-[13px] font-semibold text-ink">{suggestion.title}</div>
                <div className="mt-1 text-[12px] leading-[1.6] text-muted">
                  {suggestion.description}
                </div>
              </button>
            );
          })}
        </div>

        <div className="mt-6 flex flex-wrap items-center gap-x-5 gap-y-2 text-[11.5px] text-faint">
          <span className="inline-flex min-w-0 items-center gap-1.5">
            <Folder className="size-3.5 shrink-0" strokeWidth={1.8} />
            工作区：
            <span className="max-w-[300px] truncate font-medium text-muted" title={workspace}>
              {workspace || "未选择"}
            </span>
          </span>
          <span className="inline-flex items-center gap-1.5">
            <ShieldCheck className="size-3.5" strokeWidth={1.8} />
            终端命令执行前需你确认
          </span>
        </div>
      </div>
    </div>
  );
}

function UserMessage({ message }: { message: Message }) {
  return (
    <div className="flex animate-fade-up justify-end">
      <div className="max-w-[82%] whitespace-pre-wrap break-words rounded-2xl rounded-br-md border border-brand/10 bg-brand-soft px-4 py-3 text-[14px] leading-[1.7] text-ink shadow-[0_1px_1px_rgba(27,92,75,0.04)]">
        {message.content}
      </div>
    </div>
  );
}

function AssistantMessage({ message }: { message: Message }) {
  return (
    <div className="flex animate-fade-up gap-3.5">
      <div className="mt-0.5">
        <LogoMark size={28} />
      </div>
      <div className="min-w-0 flex-1">
        <div className="mb-1 flex items-center gap-2 text-[12px]">
          <span className="font-semibold text-ink">OpenWork</span>
          <span className="text-faint">{formatClock(message.createdAt)}</span>
        </div>
        <Markdown content={message.content} />
      </div>
    </div>
  );
}

function StreamingMessage({ content }: { content: string }) {
  return (
    <div className="flex gap-3.5">
      <div className="mt-0.5">
        <LogoMark size={28} />
      </div>
      <div className="min-w-0 flex-1">
        <div className="mb-1 flex items-center gap-2 text-[12px]">
          <span className="font-semibold text-ink">OpenWork</span>
          <span className="text-faint">正在回复</span>
        </div>
        {content ? (
          <div className="streaming-caret">
            <Markdown content={content} />
          </div>
        ) : (
          <div className="flex items-center gap-2 py-1 text-[12.5px] text-muted">
            <span className="flex items-center gap-1">
              <span className="typing-dot" />
              <span className="typing-dot" />
              <span className="typing-dot" />
            </span>
            正在思考…
          </div>
        )}
      </div>
    </div>
  );
}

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
  streaming?: { messageId: string; content: string };
  latestTask: Task | null;
  loading: boolean;
  configured: boolean;
  workspace: string;
  onPickSuggestion: (text: string) => void;
  onOpenSettings: () => void;
}

export function MessageList({
  activeSessionId,
  messages,
  streaming,
  latestTask,
  loading,
  configured,
  workspace,
  onPickSuggestion,
  onOpenSettings,
}: MessageListProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const stickToBottom = useRef(true);

  const visible = messages.filter(
    (message) =>
      message.role === "user" ||
      (message.role === "assistant" && message.content.trim().length > 0),
  );
  const streamingVisible =
    !!streaming && !messages.some((message) => message.id === streaming.messageId);
  const failedError =
    latestTask?.status === "failed" && latestTask.error ? latestTask.error : null;
  const showEmpty = !loading && visible.length === 0 && !streamingVisible && !failedError;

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
    visible.length,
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
      ) : showEmpty ? (
        <EmptyState
          configured={configured}
          workspace={workspace}
          onPickSuggestion={onPickSuggestion}
          onOpenSettings={onOpenSettings}
        />
      ) : (
        <div className="mx-auto w-full max-w-[800px] space-y-7 px-7 pb-8 pt-7">
          {visible.map((message) =>
            message.role === "user" ? (
              <UserMessage key={message.id} message={message} />
            ) : (
              <AssistantMessage key={message.id} message={message} />
            ),
          )}
          {streamingVisible && streaming && <StreamingMessage content={streaming.content} />}
          {failedError && latestTask?.status === "failed" && <FailedTaskCard error={failedError} />}
        </div>
      )}
    </div>
  );
}
