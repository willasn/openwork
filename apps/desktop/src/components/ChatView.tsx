import { useEffect, useMemo, useRef, useState } from "react";
import { Pencil } from "lucide-react";
import { api } from "../lib/api";
import type { MessageAttachment, PendingAttachment, Session } from "../lib/types";
import {
  appendMessageMode,
  splitMessageMode,
  type MessageMode,
} from "../lib/messageMode";
import { contextWindowTokens, modelDisplayName, resolveModelConfig } from "../lib/modelConfig";
import { cn, errorMessage, estimateTextTokens, isTaskActive } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Composer } from "./Composer";
import { ExportMenu } from "./ExportMenu";
import { MessageList } from "./Messages";
import { TodoList } from "./TodoList";
import { PanelIcon } from "./PanelIcon";
import { WorkspaceIcon } from "./WorkspaceIcon";
import { WorkspaceOpenMenu } from "./WorkspaceOpenMenu";

const HOME_TITLE = "Create with Openwork";
const MAX_ATTACHMENTS = 8;
const MAX_ATTACHMENT_BYTES = 20 * 1024 * 1024;

function readFileBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = String(reader.result ?? "");
      const comma = result.indexOf(",");
      resolve(comma >= 0 ? result.slice(comma + 1) : result);
    };
    reader.onerror = () => reject(reader.error ?? new Error("读取文件失败"));
    reader.readAsDataURL(file);
  });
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
  const openDiffReview = useAppStore((state) => state.openDiffReview);
  const revertTaskFiles = useAppStore((state) => state.revertTaskFiles);
  const messageHighlight = useAppStore((state) => state.messageHighlight);
  const setMessageHighlight = useAppStore((state) => state.setMessageHighlight);

  const [input, setInput] = useState("");
  const [composerMode, setComposerMode] = useState<MessageMode | null>(null);
  const [attachments, setAttachments] = useState<PendingAttachment[]>([]);
  const [attaching, setAttaching] = useState(false);
  const [fileDragActive, setFileDragActive] = useState(false);
  const [composerHeight, setComposerHeight] = useState(140);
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

  const activeSession = sessions.find((session) => session.id === activeSessionId) ?? null;
  const bots = useAppStore((state) => state.bots);
  const openBotsView = useAppStore((state) => state.openBotsView);
  const activeBot = activeSession?.botId
    ? (bots.find((item) => item.bot.id === activeSession.botId)?.bot ?? null)
    : null;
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

  const sessionModelOverride =
    activeSession?.modelProviderId && activeSession?.modelId
      ? { providerId: activeSession.modelProviderId, modelId: activeSession.modelId }
      : null;
  const boundSessionModel =
    sessionModelOverride &&
    activeBot?.models.some(
      (model) =>
        model.providerId === sessionModelOverride.providerId &&
        model.modelId === sessionModelOverride.modelId,
    )
      ? sessionModelOverride
      : null;
  const boundModel = activeBot
    ? (boundSessionModel ?? activeBot.defaultModel ?? null)
    : null;
  const activeModelId = boundModel?.modelId ?? bootstrap?.settings.model ?? "";
  const activeProviderId = boundModel?.providerId ?? bootstrap?.settings.activeProviderId ?? null;
  const activeProvider = boundModel
    ? modelProviders.find(
        (provider) =>
          provider.id === boundModel.providerId && provider.modelIds.includes(boundModel.modelId),
      )
    : (modelProviders.find(
        (provider) => provider.id === activeProviderId && provider.modelIds.includes(activeModelId),
      ) ?? modelProviders.find((provider) => provider.modelIds.includes(activeModelId)));
  const activeModelName = boundModel
    ? activeProvider
      ? modelDisplayName(activeProvider, boundModel.modelId)
      : boundModel.modelId
    : bootstrap?.settings.modelDisplayName || bootstrap?.settings.model || "";
  const activeModelConfig = resolveModelConfig(
    activeProvider?.modelConfigs?.[activeModelId],
    activeProvider?.baseUrl,
  );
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
    !loadingSession &&
    !sending &&
    visibleMessages.length === 0 &&
    !streamingVisible &&
    !failedError &&
    !activeSession?.botId;

  useEffect(() => {
    setInput("");
    setComposerMode(null);
    setAttachments([]);
    setAttaching(false);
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

  const withPreviews = async (items: MessageAttachment[]): Promise<PendingAttachment[]> =>
    Promise.all(
      items.map(async (item) => ({
        ...item,
        previewUrl: item.mime.toLowerCase().startsWith("image/")
          ? await api.previewAttachment(item.path).catch(() => null)
          : null,
      })),
    );

  const attachPrepared = async (saved: MessageAttachment[]) => {
    if (saved.length === 0) return;
    const prepared = await withPreviews(saved);
    setAttachments((prev) => {
      const existing = new Set(prev.map((item) => item.path));
      return [...prev, ...prepared.filter((item) => !existing.has(item.path))].slice(0, MAX_ATTACHMENTS);
    });
  };

  const handleAttachFiles = async (files: File[]) => {
    const usable = files.filter((file) => file.size <= MAX_ATTACHMENT_BYTES);
    if (usable.length < files.length) showToast("单个附件不能超过 20 MB", "info");
    const room = MAX_ATTACHMENTS - attachments.length;
    if (room <= 0) {
      showToast(`单条消息最多 ${MAX_ATTACHMENTS} 个附件`, "info");
      return;
    }
    const accepted = usable.slice(0, room);
    if (usable.length > room) showToast(`单条消息最多 ${MAX_ATTACHMENTS} 个附件`, "info");
    if (accepted.length === 0) return;
    setAttaching(true);
    try {
      const saved: MessageAttachment[] = [];
      for (const file of accepted) {
        const data = await readFileBase64(file);
        saved.push(
          await api.saveChatAttachment(
            contextWorkspaceId,
            file.name,
            data,
            file.type || null,
            activeSessionId,
          ),
        );
      }
      await attachPrepared(saved);
    } catch (error) {
      showToast(errorMessage(error), "error");
    } finally {
      setAttaching(false);
    }
  };

  const handleAttachPaths = async (paths: string[]) => {
    const room = MAX_ATTACHMENTS - attachments.length;
    if (room <= 0) {
      showToast(`单条消息最多 ${MAX_ATTACHMENTS} 个附件`, "info");
      return;
    }
    const accepted = paths.slice(0, room);
    if (paths.length > room) showToast(`单条消息最多 ${MAX_ATTACHMENTS} 个附件`, "info");
    setAttaching(true);
    try {
      const saved = await api.importChatAttachments(contextWorkspaceId, accepted, activeSessionId);
      await attachPrepared(saved);
    } catch (error) {
      showToast(errorMessage(error), "error");
    } finally {
      setAttaching(false);
    }
  };

  const attachPathsRef = useRef(handleAttachPaths);
  attachPathsRef.current = handleAttachPaths;

  useEffect(() => {
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return;
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((event) => {
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") {
            setFileDragActive(true);
          } else if (payload.type === "leave") {
            setFileDragActive(false);
          } else if (payload.type === "drop") {
            setFileDragActive(false);
            if (payload.paths.length > 0) void attachPathsRef.current(payload.paths);
          }
        }),
      )
      .then((stop) => {
        if (cancelled) stop();
        else unlisten = stop;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const handleRemoveAttachment = (path: string) =>
    setAttachments((prev) => prev.filter((item) => item.path !== path));

  const handleSend = () => {
    const content = input.trim();
    const ready = attachments.map(({ mime, path }) => ({ mime, path }));
    if ((!content && ready.length === 0) || sending || attaching) return;
    if (!configured) {
      openModelSettings();
      showToast("请先在设置中添加并启用一个模型", "info");
      return;
    }
    const payload = appendMessageMode(content, composerMode);
    if (running) {
      enqueueMessage(payload, ready);
      setInput("");
      setComposerMode(null);
      setAttachments([]);
      return;
    }
    setInput("");
    setComposerMode(null);
    setAttachments([]);
    void sendMessage(payload, undefined, ready);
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
    const parsed = splitMessageMode(item.content);
    setInput(parsed.content);
    setComposerMode(parsed.mode);
    setAttachments([]);
    if (item.attachments?.length) {
      void withPreviews(item.attachments).then((prepared) => setAttachments(prepared));
    }
    window.setTimeout(() => textareaRef.current?.focus(), 0);
  };
  const handleRemoveQueued = (id: string) => {
    if (!activeSessionId) return;
    removeQueuedMessage(activeSessionId, id);
  };
  const handleReviewChangedFile = (path: string | null) => {
    if (latestTask) openDiffReview(latestTask.id, path);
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
                <span
                  aria-hidden="true"
                  className="relative flex size-2.5 shrink-0 items-center justify-center"
                >
                  <span className="absolute inset-0 rounded-full bg-brand/30 motion-safe:animate-signal-pulse" />
                  <span className="relative size-2 rounded-full bg-brand shadow-[0_0_10px_rgba(63,109,246,0.45)]" />
                </span>
                <h1 className="greeting-sheen home-title-fade truncate text-[30px] font-semibold leading-[1.2] tracking-[-0.03em]">
                  {HOME_TITLE}
                </h1>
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
                modelName={activeModelName}
                session={activeSession}
                bot={activeBot}
                workspace={contextWorkspace}
                workspaces={workspaces}
                workspaceSelectable={isDraft}
                onSelectWorkspace={setDraftWorkspace}
                onCreateWorkspace={openWorkspaceDialog}
                approvalMode={bootstrap?.settings.approvalMode ?? "ask"}
                mode={composerMode}
                onModeChange={setComposerMode}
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
                onReviewChangedFile={handleReviewChangedFile}
                onRevertChangedFile={handleRevertChangedFile}
                attachments={attachments}
                attaching={attaching}
                draggingFiles={fileDragActive}
                onAttachFiles={(files) => void handleAttachFiles(files)}
                onRemoveAttachment={handleRemoveAttachment}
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
          {activeBot && (
            <button
              type="button"
              onClick={() => openBotsView(activeBot.id)}
              aria-label="回到机器人"
              title="回到机器人"
              className="flex shrink-0 items-center gap-1.5 rounded-lg border border-line bg-surface px-2 py-1 text-[11.5px] font-medium text-ink-soft transition hover:bg-canvas hover:text-ink"
            >
              <WorkspaceIcon
                icon={activeBot.icon}
                color={activeBot.color}
                className="size-3.5"
                strokeWidth={1.9}
              />
              <span className="max-w-[110px] truncate">{activeBot.name}</span>
            </button>
          )}
          <TitleEditor session={activeSession} />
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          <WorkspaceOpenMenu workspace={contextWorkspace} />
          <ExportMenu />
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
          modelName={activeModelName}
          session={activeSession}
          bot={activeBot}
          workspace={contextWorkspace}
          workspaces={workspaces}
          workspaceSelectable={isDraft}
          onSelectWorkspace={setDraftWorkspace}
          onCreateWorkspace={openWorkspaceDialog}
          approvalMode={bootstrap?.settings.approvalMode ?? "ask"}
          mode={composerMode}
          onModeChange={setComposerMode}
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
          onReviewChangedFile={handleReviewChangedFile}
          onRevertChangedFile={handleRevertChangedFile}
          attachments={attachments}
          attaching={attaching}
          draggingFiles={fileDragActive}
          onAttachFiles={(files) => void handleAttachFiles(files)}
          onRemoveAttachment={handleRemoveAttachment}
        />
      )}
    </section>
  );
}
