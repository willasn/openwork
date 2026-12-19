import { useEffect, useRef, useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  Loader2,
  PanelRight,
  Pencil,
  ShieldAlert,
} from "lucide-react";
import type { Session } from "../lib/types";
import { cn, isTaskActive, taskStatusMeta } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Composer } from "./Composer";
import { MessageList } from "./Messages";

const STATUS_TONE: Record<string, string> = {
  brand: "bg-brand-soft text-brand",
  amber: "bg-amber-soft text-amber",
  danger: "bg-danger-soft text-danger",
  muted: "bg-canvas text-muted",
};

function TitleEditor({ session }: { session: Session | null }) {
  const renameSession = useAppStore((state) => state.renameSession);
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState("");

  useEffect(() => {
    setEditing(false);
    setValue(session?.title ?? "");
  }, [session?.id, session?.title]);

  if (!session) {
    return <span className="truncate text-[14px] font-semibold text-ink">新任务</span>;
  }

  const commit = () => {
    if (!editing) return;
    setEditing(false);
    const next = value.trim();
    if (next && next !== session.title) {
      void renameSession(session.id, next);
    } else {
      setValue(session.title);
    }
  };

  if (editing) {
    return (
      <input
        autoFocus
        value={value}
        maxLength={80}
        aria-label="任务标题"
        onChange={(event) => setValue(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            event.currentTarget.blur();
          } else if (event.key === "Escape") {
            setValue(session.title);
            setEditing(false);
          }
        }}
        className="w-full max-w-[380px] rounded-lg border border-brand/35 bg-white px-2 py-1 text-[14px] font-semibold text-ink outline-none ring-4 ring-brand/8"
      />
    );
  }

  return (
    <button
      type="button"
      title="点击重命名"
      onClick={() => {
        setValue(session.title);
        setEditing(true);
      }}
      className="group -ml-1.5 flex min-w-0 items-center gap-1.5 rounded-lg px-1.5 py-1 text-left transition hover:bg-white"
    >
      <span className="truncate text-[14px] font-semibold text-ink">
        {session.title || "新对话"}
      </span>
      <Pencil
        className="size-3 shrink-0 text-faint opacity-0 transition group-hover:opacity-100"
        strokeWidth={1.8}
      />
    </button>
  );
}

export function ChatView() {
  const bootstrap = useAppStore((state) => state.bootstrap);
  const sessions = useAppStore((state) => state.sessions);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const messages = useAppStore((state) => state.messages);
  const tasks = useAppStore((state) => state.tasks);
  const streamingMap = useAppStore((state) => state.streaming);
  const approvals = useAppStore((state) => state.approvals);
  const loadingSession = useAppStore((state) => state.loadingSession);
  const sending = useAppStore((state) => state.sending);
  const inspectorOpen = useAppStore((state) => state.inspectorOpen);
  const setInspectorOpen = useAppStore((state) => state.setInspectorOpen);
  const sendMessage = useAppStore((state) => state.sendMessage);
  const openSettings = useAppStore((state) => state.openSettings);
  const showToast = useAppStore((state) => state.showToast);

  const [input, setInput] = useState("");
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  const activeSession = sessions.find((session) => session.id === activeSessionId) ?? null;
  const storedStreaming = activeSessionId ? streamingMap[activeSessionId] : undefined;
  const latestTask = tasks.length > 0 ? tasks[tasks.length - 1] : null;
  const running = tasks.some((task) => isTaskActive(task));
  const waitingApproval = latestTask?.status === "waiting_approval";
  const configured = bootstrap?.settings.configured ?? false;

  useEffect(() => {
    setInput("");
    const timer = window.setTimeout(() => textareaRef.current?.focus(), 60);
    return () => window.clearTimeout(timer);
  }, [activeSessionId]);

  const handleSend = () => {
    const content = input.trim();
    if (!content || sending || running) return;
    if (!configured) {
      openSettings();
      showToast("请先在设置中填写模型名称", "info");
      return;
    }
    setInput("");
    void sendMessage(content);
  };

  const handlePickSuggestion = (text: string) => {
    setInput(text);
    window.requestAnimationFrame(() => {
      const element = textareaRef.current;
      if (!element) return;
      element.focus();
      element.setSelectionRange(text.length, text.length);
    });
  };

  const statusMeta = latestTask && activeSession ? taskStatusMeta(latestTask.status) : null;
  const pendingApprovals = approvals.length;

  return (
    <section className="flex h-full min-w-0 flex-1 flex-col bg-panel">
      <header className="flex h-[58px] shrink-0 items-center justify-between gap-4 border-b border-line/80 px-5">
        <div className="flex min-w-0 flex-1 items-center gap-3">
          <TitleEditor session={activeSession} />
          {statusMeta && latestTask && (
            <span
              className={cn(
                "inline-flex shrink-0 items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-medium",
                STATUS_TONE[statusMeta.tone],
              )}
            >
              {latestTask.status === "running" && (
                <Loader2 className="size-3 animate-spin" strokeWidth={2.2} />
              )}
              {latestTask.status === "waiting_approval" && (
                <ShieldAlert className="size-3" strokeWidth={2.1} />
              )}
              {latestTask.status === "completed" && (
                <CheckCircle2 className="size-3" strokeWidth={2.1} />
              )}
              {latestTask.status === "failed" && (
                <AlertCircle className="size-3" strokeWidth={2.1} />
              )}
              {statusMeta.label}
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          <button
            type="button"
            onClick={() => setInspectorOpen(!inspectorOpen)}
            title={inspectorOpen ? "收起过程侧栏" : "打开过程侧栏"}
            className={cn(
              "relative flex h-8 items-center gap-1.5 rounded-lg px-2.5 text-[12px] font-medium transition",
              inspectorOpen
                ? "bg-white text-ink shadow-[0_1px_2px_rgba(31,30,27,0.06)] ring-1 ring-line"
                : "text-muted hover:bg-white hover:text-ink",
            )}
          >
            <PanelRight className="size-4" strokeWidth={1.8} />
            过程
            {pendingApprovals > 0 && (
              <span className="ml-0.5 flex min-w-4 items-center justify-center rounded-full bg-amber px-1.5 py-px text-[10px] font-semibold leading-4 text-white">
                {pendingApprovals}
              </span>
            )}
          </button>
        </div>
      </header>

      <MessageList
        activeSessionId={activeSessionId}
        messages={messages}
        streaming={
          storedStreaming
            ? { messageId: storedStreaming.messageId, content: storedStreaming.content }
            : undefined
        }
        latestTask={latestTask}
        loading={loadingSession}
        configured={configured}
        workspace={bootstrap?.workspace ?? ""}
        onPickSuggestion={handlePickSuggestion}
        onOpenSettings={openSettings}
      />

      <Composer
        value={input}
        onChange={setInput}
        onSend={handleSend}
        sending={sending}
        running={running}
        waitingApproval={waitingApproval}
        configured={configured}
        hasBootstrap={!!bootstrap}
        toolCount={bootstrap?.tools.length ?? 0}
        onOpenSettings={openSettings}
        textareaRef={textareaRef}
      />
    </section>
  );
}
