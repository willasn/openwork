import { useEffect, useMemo, useRef, useState } from "react";
import { Pencil } from "lucide-react";
import type { Session } from "../lib/types";
import { contextWindowTokens, resolveModelConfig } from "../lib/modelConfig";
import { cn, estimateTextTokens, isTaskActive } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Composer } from "./Composer";
import { MessageList } from "./Messages";
import { TodoList } from "./TodoList";
import { PanelIcon } from "./PanelIcon";
import { WorkspaceOpenMenu } from "./WorkspaceOpenMenu";

function greetingForHour(hour: number) {
  if (hour >= 5 && hour < 12) return "早上好";
  if (hour >= 12 && hour < 18) return "下午好";
  if (hour >= 18 && hour < 23) return "晚上好";
  return "夜深了";
}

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
        className="w-full max-w-[380px] rounded-lg border border-brand/35 bg-surface px-2 py-1 text-[14px] font-semibold text-ink outline-none ring-4 ring-brand/8"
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
      className="group -ml-1.5 flex min-w-0 items-center gap-1.5 rounded-lg px-1.5 py-1 text-left transition hover:bg-surface"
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
  const modelProviders = useAppStore((state) => state.modelProviders);
  const sessions = useAppStore((state) => state.sessions);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const draftWorkspaceId = useAppStore((state) => state.draftWorkspaceId);
  const setDraftWorkspace = useAppStore((state) => state.setDraftWorkspace);
  const messages = useAppStore((state) => state.messages);
  const tasks = useAppStore((state) => state.tasks);
  const streamingMap = useAppStore((state) => state.streaming);
  const approvals = useAppStore((state) => state.approvals);
  const loadingSession = useAppStore((state) => state.loadingSession);
  const sending = useAppStore((state) => state.sending);
  const compressingContext = useAppStore((state) => state.compressingContext);
  const rightPanelOpen = useAppStore((state) => state.rightPanelOpen);
  const setRightPanelOpen = useAppStore((state) => state.setRightPanelOpen);
  const bottomTerminalOpen = useAppStore((state) => state.bottomTerminalOpen);
  const toggleBottomTerminal = useAppStore((state) => state.toggleBottomTerminal);
  const sendMessage = useAppStore((state) => state.sendMessage);
  const stopRun = useAppStore((state) => state.stopRun);
  const compressContext = useAppStore((state) => state.compressContext);
  const openModelSettings = useAppStore((state) => state.openModelSettings);
  const openWorkspaceDialog = useAppStore((state) => state.openWorkspaceDialog);
  const showToast = useAppStore((state) => state.showToast);
  const composerInsert = useAppStore((state) => state.composerInsert);
  const fileChanges = useAppStore((state) => state.fileChanges);
  const queuedBySession = useAppStore((state) => state.queuedMessages);
  const enqueueMessage = useAppStore((state) => state.enqueueMessage);
  const removeQueuedMessage = useAppStore((state) => state.removeQueuedMessage);
  const steerQueuedMessage = useAppStore((state) => state.steerQueuedMessage);
  const requestOpenWorkspaceFile = useAppStore((state) => state.requestOpenWorkspaceFile);
  const revertTaskFiles = useAppStore((state) => state.revertTaskFiles);
  const messageHighlight = useAppStore((state) => state.messageHighlight);
  const setMessageHighlight = useAppStore((state) => state.setMessageHighlight);

  const [input, setInput] = useState("");
  const [composerHeight, setComposerHeight] = useState(140);
  const [greeting, setGreeting] = useState(() => greetingForHour(new Date().getHours()));
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    if (!messageHighlight) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || event.isComposing) return;
      if (document.querySelector('[role="dialog"]')) return;
      setMessageHighlight("");
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [messageHighlight, setMessageHighlight]);

  useEffect(() => {
    const timer = window.setInterval(() => {
      setGreeting(greetingForHour(new Date().getHours()));
    }, 60_000);
    return () => window.clearInterval(timer);
  }, []);

  const activeSession = sessions.find((session) => session.id === activeSessionId) ?? null;
  const storedStreaming = activeSessionId ? streamingMap[activeSessionId] : undefined;
  const latestTask = tasks.length > 0 ? tasks[tasks.length - 1] : null;
  const running = tasks.some((task) => isTaskActive(task));
  const waitingApproval = latestTask?.status === "waiting_approval";
  const configured = bootstrap?.settings.configured ?? false;
  const isDraft = activeSessionId === null;
  const workspaces = bootstrap?.workspaces ?? [];
  const contextWorkspaceId = isDraft ? draftWorkspaceId : (activeSession?.workspaceId ?? null);
  const contextWorkspace =
    workspaces.find((workspace) => workspace.id === contextWorkspaceId) ?? null;

  const activeModelId = bootstrap?.settings.model ?? "";
  const activeProviderId = bootstrap?.settings.activeProviderId ?? null;
  const activeProvider =
    modelProviders.find(
      (provider) => provider.id === activeProviderId && provider.modelIds.includes(activeModelId),
    ) ?? modelProviders.find((provider) => provider.modelIds.includes(activeModelId));
  const activeModelConfig = resolveModelConfig(activeProvider?.modelConfigs?.[activeModelId]);
  const contextWindowLabel = activeModelConfig.defaultContextWindow;
  const contextLimitTokens = contextWindowTokens(contextWindowLabel);
  const contextCutoffSeq = activeSession?.contextCutoffSeq ?? 0;
  const contextSummary = activeSession?.contextSummary ?? "";
  const contextTokens = useMemo(() => {
    let tokens = estimateTextTokens(contextSummary);
    for (const message of messages) {
      if (message.seq <= contextCutoffSeq) continue;
      tokens += estimateTextTokens(message.content);
      for (const call of message.toolCalls ?? []) {
        tokens += estimateTextTokens(call.function.name);
        tokens += estimateTextTokens(call.function.arguments);
      }
    }
    return tokens;
  }, [messages, contextCutoffSeq, contextSummary]);
  const canCompressContext =
    Boolean(activeSessionId) &&
    messages.some((message) => message.seq > contextCutoffSeq) &&
    !running &&
    !sending &&
    !loadingSession;
  const contextUsage = {
    usedTokens: contextTokens,
    limitTokens: contextLimitTokens,
    windowLabel: contextWindowLabel,
    compressing: compressingContext,
    canCompress: canCompressContext,
    onCompress: () => {
      if (activeSessionId) void compressContext(activeSessionId);
    },
  };

  const visibleMessages = messages.filter(
    (message) =>
      message.role === "user" ||
      (message.role === "assistant" && message.content.trim().length > 0),
  );
  const streamingVisible =
    !!storedStreaming && !messages.some((message) => message.id === storedStreaming.messageId);
  const failedError =
    latestTask?.status === "failed" || latestTask?.status === "interrupted"
      ? (latestTask.error ?? "任务未完成")
      : null;
  const showEmpty =
    !loadingSession && !sending && visibleMessages.length === 0 && !streamingVisible && !failedError;

  useEffect(() => {
    setInput("");
    const timer = window.setTimeout(() => textareaRef.current?.focus(), 60);
    return () => window.clearTimeout(timer);
  }, [activeSessionId]);

  useEffect(() => {
    if (!composerInsert) return;
    setInput((prev) => {
      const base = prev.trimEnd();
      return base ? `${base} ${composerInsert.text} ` : `${composerInsert.text} `;
    });
    textareaRef.current?.focus();
  }, [composerInsert]);

  const handleSend = () => {
    const content = input.trim();
    if (!content || sending) return;
    if (!configured) {
      openModelSettings();
      showToast("请先在设置中添加并启用一个模型", "info");
      return;
    }
    if (running) {
      enqueueMessage(content);
      setInput("");
      return;
    }
    setInput("");
    void sendMessage(content);
  };

  const queued = activeSessionId ? (queuedBySession[activeSessionId] ?? []) : [];
  const handleSteerQueued = (id: string) => {
    if (!activeSessionId) return;
    void steerQueuedMessage(activeSessionId, id);
  };
  const handleEditQueued = (id: string) => {
    if (!activeSessionId) return;
    const item = queued.find((entry) => entry.id === id);
    if (!item) return;
    removeQueuedMessage(activeSessionId, id);
    setInput(item.content);
    window.setTimeout(() => textareaRef.current?.focus(), 0);
  };
  const handleRemoveQueued = (id: string) => {
    if (!activeSessionId) return;
    removeQueuedMessage(activeSessionId, id);
  };
  const handleOpenChangedFile = (path: string) => {
    requestOpenWorkspaceFile(path);
  };
  const handleRevertChangedFile = (path: string) => {
    if (latestTask) void revertTaskFiles(latestTask.id, path);
  };
  const visibleFileChanges = activeSessionId ? fileChanges : [];

  const pendingApprovals = approvals.length;

  return (
    <section className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-[16px] bg-surface ring-1 ring-line/70">
      {showEmpty && (
        <>
          <div data-tauri-drag-region="deep" className="absolute inset-x-0 top-0 z-[2] h-10" />
          <div className="absolute right-5 top-0 z-[3] flex h-10 items-center gap-1.5">
            <WorkspaceOpenMenu workspace={contextWorkspace} />
          </div>
          <div className="empty-grid pointer-events-none absolute inset-0" />
          <div className="pointer-events-none absolute left-1/2 top-[38%] h-[380px] w-[620px] max-w-full -translate-x-1/2 -translate-y-1/2 bg-[radial-gradient(closest-side,rgba(63,109,246,0.12),transparent_72%)]" />
          <div className="pointer-events-none absolute left-[64%] top-[26%] h-[280px] w-[360px] -translate-x-1/2 -translate-y-1/2 bg-[radial-gradient(closest-side,rgba(56,189,248,0.10),transparent_100%)]" />
          <div className="relative z-[1] flex min-h-0 flex-1 items-center justify-center overflow-y-auto px-8 py-10">
            <div className="mx-auto w-full max-w-[860px] animate-fade-up">
              <div className="mb-5 flex items-center justify-center gap-3 px-1">
                <div className="flex min-w-0 items-center gap-3">
                  <span
                    aria-hidden="true"
                    className="relative flex size-2.5 shrink-0 items-center justify-center"
                  >
                    <span className="absolute inset-0 rounded-full bg-brand/30 motion-safe:animate-signal-pulse" />
                    <span className="relative size-2 rounded-full bg-brand shadow-[0_0_10px_rgba(63,109,246,0.45)]" />
                  </span>
                  <h1 className="greeting-sheen truncate text-[30px] font-semibold leading-[1.2] tracking-[-0.03em]">
                    {greeting}
                  </h1>
                </div>
                <span className="inline-flex shrink-0 items-center rounded-full border border-brand/15 bg-brand-soft/45 py-1.5 pl-3.5 pr-2 text-[13px] tracking-[0.01em] text-ink-soft shadow-[inset_0_1px_0_var(--pill-highlight),0_6px_18px_-12px_rgba(63,109,246,0.5)]">
                  想做点什么？
                </span>
              </div>
              <Composer
                hero
                value={input}
                onChange={setInput}
                onSend={handleSend}
                onStop={() => void stopRun()}
                sending={sending}
                running={running}
                waitingApproval={waitingApproval}
                modelName={
                  bootstrap?.settings.modelDisplayName || bootstrap?.settings.model || ""
                }
                workspace={contextWorkspace}
                workspaces={workspaces}
                workspaceSelectable={isDraft}
                onSelectWorkspace={setDraftWorkspace}
                onCreateWorkspace={openWorkspaceDialog}
                approvalMode={bootstrap?.settings.approvalMode ?? "ask"}
                onOpenSettings={openModelSettings}
                textareaRef={textareaRef}
                height={composerHeight}
                onHeightChange={setComposerHeight}
                contextUsage={contextUsage}
                queued={queued}
                onSteerQueued={handleSteerQueued}
                onEditQueued={handleEditQueued}
                onRemoveQueued={handleRemoveQueued}
                fileChanges={visibleFileChanges}
                onOpenChangedFile={handleOpenChangedFile}
                onRevertChangedFile={handleRevertChangedFile}
              />
            </div>
          </div>
        </>
      )}
      {!showEmpty && (
      <header
        data-tauri-drag-region="deep"
        className="relative z-20 flex h-10 shrink-0 items-center justify-between gap-4 px-5"
      >
        <div className="flex min-w-0 flex-1 items-center gap-3">
          <TitleEditor session={activeSession} />
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          <WorkspaceOpenMenu workspace={contextWorkspace} />
          <button
            type="button"
            onClick={toggleBottomTerminal}
            aria-label={bottomTerminalOpen ? "收起底部终端" : "打开底部终端"}
            title={bottomTerminalOpen ? "收起底部终端" : "打开底部终端"}
            className={cn(
              "flex size-8 items-center justify-center rounded-lg transition",
              bottomTerminalOpen
                ? "bg-surface text-ink shadow-[0_1px_2px_rgba(15,23,42,0.06)] ring-1 ring-line"
                : "text-muted hover:bg-surface hover:text-ink",
            )}
          >
            <PanelIcon side="bottom" />
          </button>
          <button
            type="button"
            onClick={() => setRightPanelOpen(!rightPanelOpen)}
            aria-label={rightPanelOpen ? "收起右侧栏" : "打开右侧栏"}
            title={rightPanelOpen ? "收起右侧栏" : "打开右侧栏"}
            className={cn(
              "relative flex size-8 items-center justify-center rounded-lg transition",
              rightPanelOpen
                ? "bg-surface text-ink shadow-[0_1px_2px_rgba(15,23,42,0.06)] ring-1 ring-line"
                : "text-muted hover:bg-surface hover:text-ink",
            )}
          >
            <PanelIcon side="right" />
            {pendingApprovals > 0 && (
              <span className="absolute -right-0.5 -top-0.5 flex min-w-4 items-center justify-center rounded-full bg-amber px-1 py-px text-[9.5px] font-semibold leading-3.5 text-canvas">
                {pendingApprovals}
              </span>
            )}
          </button>
        </div>
      </header>
      )}

      {!showEmpty && (
        <MessageList
          activeSessionId={activeSessionId}
          messages={messages}
          tasks={tasks}
          streaming={
            storedStreaming
              ? {
                  taskId: storedStreaming.taskId,
                  messageId: storedStreaming.messageId,
                  content: storedStreaming.content,
                  reasoning: storedStreaming.reasoning,
                }
              : undefined
          }
          latestTask={latestTask}
          loading={loadingSession}
        />
      )}

      {!showEmpty && latestTask?.todos && latestTask.todos.length > 0 && (
        <TodoList todos={latestTask.todos} />
      )}

      {!showEmpty && (
        <Composer
          value={input}
          onChange={setInput}
          onSend={handleSend}
          onStop={() => void stopRun()}
          sending={sending}
          running={running}
          waitingApproval={waitingApproval}
          modelName={bootstrap?.settings.modelDisplayName || bootstrap?.settings.model || ""}
          workspace={contextWorkspace}
          workspaces={workspaces}
          workspaceSelectable={isDraft}
          onSelectWorkspace={setDraftWorkspace}
          onCreateWorkspace={openWorkspaceDialog}
          approvalMode={bootstrap?.settings.approvalMode ?? "ask"}
          onOpenSettings={openModelSettings}
          textareaRef={textareaRef}
          height={composerHeight}
          onHeightChange={setComposerHeight}
          contextUsage={contextUsage}
          queued={queued}
          onSteerQueued={handleSteerQueued}
          onEditQueued={handleEditQueued}
          onRemoveQueued={handleRemoveQueued}
          fileChanges={visibleFileChanges}
          onOpenChangedFile={handleOpenChangedFile}
          onRevertChangedFile={handleRevertChangedFile}
        />
      )}
    </section>
  );
}
