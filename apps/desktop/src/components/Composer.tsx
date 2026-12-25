import {
  useEffect,
  useState,
  type ClipboardEvent as ReactClipboardEvent,
  type ComponentType,
  type DragEvent as ReactDragEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";
import {
  ArrowUp,
  BookOpen,
  Check,
  CornerDownRight,
  FileDiff,
  ListChecks,
  Loader2,
  Monitor,
  Paperclip,
  Plug,
  Sparkles,
  Square,
  Target,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import {
  MESSAGE_MODES,
  messageModeInfo,
  splitMessageMode,
  type MessageMode,
} from "../lib/messageMode";
import type { ApprovalMode, Bot, FileChange, McpServerView, PendingAttachment, QueuedMessage, Session, Workspace } from "../lib/types";
import { useAppStore } from "../store/useAppStore";
import { cn, isImageFileName, isImageMime } from "../lib/utils";
import { ApprovalModeMenu } from "./ApprovalModeMenu";
import { AttachmentPreviewModal, openAttachmentWithSystem } from "./AttachmentPreview";
import { BranchMenu } from "./BranchMenu";
import { ContextUsage, type ContextUsageProps } from "./ContextUsage";
import { ModelMenu } from "./ModelMenu";
import { WorkspaceIcon } from "./WorkspaceIcon";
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
  session: Session | null;
  bot?: Bot | null;
  workspace: Workspace | null;
  workspaces: Workspace[];
  workspaceSelectable: boolean;
  onSelectWorkspace: (workspaceId: string | null) => void;
  onCreateWorkspace: () => void;
  approvalMode: ApprovalMode;
  mode: MessageMode | null;
  onModeChange: (mode: MessageMode | null) => void;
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
  onReviewChangedFile: (path: string | null) => void;
  onRevertChangedFile: (path: string) => void;
  attachments: PendingAttachment[];
  attaching: boolean;
  draggingFiles: boolean;
  visionEnabled: boolean;
  onAttachFiles: (files: File[]) => void;
  onRemoveAttachment: (path: string) => void;
  hero?: boolean;
}

const MAX_ATTACHMENTS = 8;
const MAX_ATTACHMENT_BYTES = 20 * 1024 * 1024;

type SlashCategory = "mode" | "skill" | "connector";

const SLASH_CATEGORIES: { id: SlashCategory; label: string }[] = [
  { id: "mode", label: "模式" },
  { id: "skill", label: "技能" },
  { id: "connector", label: "连接器" },
];

interface SlashItem {
  id: string;
  name: string;
  description: string;
  keywords?: string;
  icon: ComponentType<{ className?: string; strokeWidth?: number }>;
  current?: boolean;
  insert?: string;
  run?: () => void;
}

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
  session,
  bot,
  workspace,
  workspaces,
  workspaceSelectable,
  onSelectWorkspace,
  onCreateWorkspace,
  approvalMode,
  mode,
  onModeChange,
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
  onReviewChangedFile,
  onRevertChangedFile,
  attachments,
  attaching,
  draggingFiles,
  visionEnabled,
  onAttachFiles,
  onRemoveAttachment,
  hero = false,
}: ComposerProps) {
  const canSend = (value.trim().length > 0 || attachments.length > 0) && !sending;
  const [previewing, setPreviewing] = useState<PendingAttachment | null>(null);
  const [localDragActive, setLocalDragActive] = useState(false);
  const dragActive = localDragActive || draggingFiles;
  const skills = useAppStore((state) => state.bootstrap?.skills ?? []);
  const manualRules = useAppStore((state) => state.bootstrap?.manualRules ?? []);
  const bots = useAppStore((state) => state.bots);
  const refreshBots = useAppStore((state) => state.refreshBots);
  const refreshManualRules = useAppStore((state) => state.refreshManualRules);

  useEffect(() => {
    void refreshManualRules();
  }, [workspace?.id, refreshManualRules]);
  const skillQuery =
    value.startsWith("/") && !value.includes(" ") && !value.includes("\n")
      ? value.slice(1).toLowerCase()
      : null;
  const slashOpen = skillQuery !== null;
  const [mcpServers, setMcpServers] = useState<McpServerView[]>([]);
  useEffect(() => {
    if (!slashOpen) return;
    let cancelled = false;
    api
      .listMcpServers()
      .then((servers) => {
        if (!cancelled) setMcpServers(servers);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [slashOpen]);
  const slashItems: Record<SlashCategory, SlashItem[]> = {
    mode: MESSAGE_MODES.map((item) => ({
      id: `mode:${item.id}`,
      name: item.label,
      description: item.description,
      keywords: item.id,
      icon: item.id === "goal" ? Target : ListChecks,
      current: mode === item.id,
      run: () => onModeChange(item.id),
    })),
    skill: running
      ? []
      : skills
          .filter((skill) => skill.enabled)
          .map((skill) => ({
            id: `skill:${skill.id}`,
            name: skill.name,
            description: skill.description,
            icon: Sparkles,
            insert: `/${skill.name} `,
          })),
    connector: mcpServers
      .filter((server) => server.enabled)
      .map((server) => {
        const toolNames = server.tools
          .filter((tool) => !tool.disabled)
          .map((tool) => tool.name);
        const description =
          toolNames.length > 0
            ? `${toolNames.length} 个工具 · ${toolNames.slice(0, 3).join(" / ")}${toolNames.length > 3 ? " …" : ""}`
            : server.transport === "http"
              ? server.url
              : server.command;
        return {
          id: `connector:${server.id}`,
          name: server.name,
          description,
          keywords: `${server.transport} ${server.url} ${server.command} ${toolNames.join(" ")}`,
          icon: Plug,
          insert: `@${server.name} `,
        };
      }),
  };
  const slashQuery = skillQuery ?? "";
  const filterSlashItems = (items: SlashItem[]) =>
    !slashQuery
      ? items
      : items.filter(
          (item) =>
            item.name.toLowerCase().includes(slashQuery) ||
            item.description.toLowerCase().includes(slashQuery) ||
            (item.keywords ?? "").toLowerCase().includes(slashQuery),
        );
  const slashGroups: Record<SlashCategory, SlashItem[]> = {
    mode: filterSlashItems(slashItems.mode),
    skill: filterSlashItems(slashItems.skill),
    connector: filterSlashItems(slashItems.connector),
  };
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
  const botMatch =
    skillQuery === null ? /(?:^|[^A-Za-z0-9_@])@([^\s@]*)$/.exec(value) : null;
  const botQuery = botMatch ? botMatch[1].toLowerCase() : null;
  const [botMentionActive, setBotMentionActive] = useState(0);
  const [botMentionDismissed, setBotMentionDismissed] = useState(false);
  useEffect(() => {
    if (botQuery === null) {
      setBotMentionDismissed(false);
      return;
    }
    void refreshBots();
  }, [botQuery === null, refreshBots]);
  useEffect(() => {
    setBotMentionActive(0);
    setBotMentionDismissed(false);
  }, [value]);
  const botSuggestions =
    botQuery === null || botMentionDismissed
      ? []
      : bots
          .filter(({ bot }) => {
            if (botQuery === "") return true;
            return (
              bot.name.toLowerCase().includes(botQuery) ||
              bot.title.toLowerCase().includes(botQuery)
            );
          })
          .slice(0, 6);
  const botMentionIndex = Math.min(
    botMentionActive,
    Math.max(botSuggestions.length - 1, 0),
  );
  const applyBotSuggestion = (name: string) => {
    if (botQuery === null) return;
    const start = value.length - botQuery.length - 1;
    const next = `${value.slice(0, start)}@${name} `;
    onChange(next);
    window.requestAnimationFrame(() => {
      textareaRef.current?.focus();
      textareaRef.current?.setSelectionRange(next.length, next.length);
    });
  };
  const [slashCategory, setSlashCategory] = useState<SlashCategory>("mode");
  const [slashActive, setSlashActive] = useState(0);
  const [slashDismissed, setSlashDismissed] = useState(false);
  useEffect(() => {
    setSlashActive(0);
    setSlashDismissed(false);
    if (skillQuery === null) setSlashCategory("mode");
  }, [value]);
  useEffect(() => {
    if (skillQuery === null || !skillQuery) return;
    if (slashGroups[slashCategory].length > 0) return;
    const fallback = SLASH_CATEGORIES.find((category) => slashGroups[category.id].length > 0);
    if (fallback) setSlashCategory(fallback.id);
  }, [skillQuery, slashCategory, mcpServers]);
  const slashMenuOpen = slashOpen && !slashDismissed;
  const activeSlashItems = slashGroups[slashCategory];
  const activeSlashIndex = Math.min(slashActive, Math.max(activeSlashItems.length - 1, 0));
  const slashEmptyText = slashQuery
    ? "没有匹配项"
    : slashCategory === "skill"
      ? "暂无可用技能"
      : slashCategory === "connector"
        ? "暂无可用连接器"
        : "暂无可用项";

  const insertSlashText = (text: string) => {
    onChange(text);
    window.requestAnimationFrame(() => {
      textareaRef.current?.focus();
      textareaRef.current?.setSelectionRange(text.length, text.length);
    });
  };
  const executeSlashItem = (item: SlashItem) => {
    if (item.insert !== undefined) {
      insertSlashText(item.insert);
      return;
    }
    onChange("");
    item.run?.();
    window.requestAnimationFrame(() => textareaRef.current?.focus());
  };
  const switchSlashCategory = (direction: 1 | -1) => {
    const index = SLASH_CATEGORIES.findIndex((category) => category.id === slashCategory);
    const next =
      SLASH_CATEGORIES[(index + direction + SLASH_CATEGORIES.length) % SLASH_CATEGORIES.length];
    setSlashCategory(next.id);
    setSlashActive(0);
  };

  const renderSlashItem = (item: SlashItem, index: number) => {
    const Icon = item.icon;
    const active = index === activeSlashIndex;
    return (
      <button
        key={item.id}
        type="button"
        role="option"
        aria-selected={active}
        onMouseDown={(event) => event.preventDefault()}
        onMouseEnter={() => setSlashActive(index)}
        onClick={() => executeSlashItem(item)}
        className={cn(
          "flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left transition",
          active ? "bg-canvas" : "",
        )}
      >
        <Icon
          className={cn("size-4 shrink-0", active ? "text-brand" : "text-muted")}
          strokeWidth={1.8}
        />
        <span className="shrink-0 text-[12.5px] font-medium text-ink">{item.name}</span>
        {item.description && (
          <span className="min-w-0 flex-1 truncate text-[11.5px] text-muted">
            {item.description}
          </span>
        )}
        {item.current && (
          <Check className="ml-auto size-3.5 shrink-0 text-brand" strokeWidth={2} />
        )}
      </button>
    );
  };

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (slashMenuOpen) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        if (activeSlashItems.length > 0) {
          setSlashActive((index) => (index + 1) % activeSlashItems.length);
        }
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        if (activeSlashItems.length > 0) {
          setSlashActive(
            (index) => (index - 1 + activeSlashItems.length) % activeSlashItems.length,
          );
        }
        return;
      }
      if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault();
        switchSlashCategory(event.key === "ArrowRight" ? 1 : -1);
        return;
      }
      if (event.key === "Tab" || (event.key === "Enter" && !event.shiftKey)) {
        event.preventDefault();
        const item = activeSlashItems[activeSlashIndex];
        if (item) executeSlashItem(item);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setSlashDismissed(true);
        return;
      }
    }
    if (botSuggestions.length > 0) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setBotMentionActive((index) => (index + 1) % botSuggestions.length);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setBotMentionActive(
          (index) => (index - 1 + botSuggestions.length) % botSuggestions.length,
        );
        return;
      }
      if (event.key === "Tab" || (event.key === "Enter" && !event.shiftKey)) {
        event.preventDefault();
        const suggestion = botSuggestions[botMentionIndex];
        if (suggestion) applyBotSuggestion(suggestion.bot.name);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setBotMentionDismissed(true);
        return;
      }
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      if (canSend) onSend();
    }
  };

  const pickFiles = (files: File[]) => {
    const sized = files.filter((file) => file.size <= MAX_ATTACHMENT_BYTES);
    if (sized.length < files.length) {
      useAppStore.getState().showToast("单个附件不能超过 20 MB", "info");
    }
    let usable = sized;
    if (!visionEnabled) {
      const images = sized.filter(
        (file) => isImageMime(file.type) || isImageFileName(file.name),
      );
      if (images.length > 0) {
        useAppStore
          .getState()
          .showToast("当前模型未开启视觉，无法添加图片；可在模型设置中开启“视觉”", "info");
      }
      usable = sized.filter(
        (file) => !isImageMime(file.type) && !isImageFileName(file.name),
      );
    }
    if (usable.length === 0) return;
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

  const handlePaste = (event: ReactClipboardEvent<HTMLDivElement>) => {
    const clipboard = event.clipboardData;
    if (!clipboard || clipboard.getData("text/plain").trim()) return;
    const files: File[] = [];
    for (const item of Array.from(clipboard.items)) {
      if (item.kind !== "file") continue;
      const file = item.getAsFile();
      if (file) files.push(file);
    }
    if (files.length === 0) files.push(...Array.from(clipboard.files));
    if (files.length === 0) return;
    event.preventDefault();
    pickFiles(files);
  };

  const openAttachment = (item: PendingAttachment) => {
    if (isImageMime(item.mime) && item.previewUrl) {
      setPreviewing(item);
      return;
    }
    openAttachmentWithSystem(item.path);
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

  const showComposerHint = !value && attachments.length === 0 && !running && !mode;
  const totalAdded = fileChanges.reduce((sum, file) => sum + file.added, 0);
  const totalRemoved = fileChanges.reduce((sum, file) => sum + file.removed, 0);

  return (
    <div className={hero ? "shrink-0" : "shrink-0 px-6 pb-4 pt-2"}>
      <div className={hero ? "mx-auto w-full" : "mx-auto w-full max-w-[800px]"}>
        {fileChanges.length > 0 && (
          <div className="mb-2 flex justify-center">
            <div className="group relative">
              <button
                type="button"
                title="审阅修改"
                onClick={() => onReviewChangedFile(null)}
                className="inline-flex cursor-pointer items-center gap-2 rounded-lg border border-line bg-surface px-2.5 py-1 text-[12px] font-medium text-ink-soft shadow-[0_6px_18px_-12px_rgba(15,23,42,0.5)] transition hover:border-line-strong hover:text-ink"
              >
                <FileDiff className="size-3.5 text-muted" strokeWidth={1.8} />
                <span>{fileChanges.length} 个文件已修改</span>
                <span className="text-emerald-600">+{totalAdded}</span>
                <span className="text-red-500">-{totalRemoved}</span>
              </button>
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
                          onClick={() => onReviewChangedFile(file.path)}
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
            {queued.map((item) => {
              const parsed = splitMessageMode(item.content);
              return (
              <div
                key={item.id}
                className="flex items-center gap-2 rounded-xl border border-line bg-surface px-3 py-1.5 text-[12.5px] text-ink-soft"
              >
                <CornerDownRight className="size-3.5 shrink-0 text-faint" strokeWidth={1.8} />
                <span className="min-w-0 flex-1 truncate">
                  {parsed.mode ? `${messageModeInfo(parsed.mode).label} · ` : ""}
                  {parsed.content || "附件"}
                  {item.attachments?.length ? ` · ${item.attachments.length} 个附件` : ""}
                </span>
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
              );
            })}
          </div>
        )}
        <div
          onDragOver={handleDragOver}
          onDragLeave={handleDragLeave}
          onDrop={handleDrop}
          onPaste={handlePaste}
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
          {slashMenuOpen && (
            <div className="absolute bottom-full left-0 right-0 z-20 mb-2 overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_18px_45px_-24px_rgba(15,23,42,0.55)]">
              <div
                role="tablist"
                aria-label="分类"
                className="flex items-center gap-4 border-b border-line px-3 pt-2"
              >
                {SLASH_CATEGORIES.map((category) => {
                  const active = category.id === slashCategory;
                  return (
                    <button
                      key={category.id}
                      type="button"
                      role="tab"
                      aria-selected={active}
                      onMouseDown={(event) => event.preventDefault()}
                      onClick={() => {
                        setSlashCategory(category.id);
                        setSlashActive(0);
                      }}
                      className={cn(
                        "relative pb-1.5 text-[12px] transition",
                        active
                          ? "font-semibold text-ink"
                          : "text-muted hover:text-ink",
                      )}
                    >
                      {category.label}
                      {active && (
                        <span className="absolute bottom-0 left-1/2 size-1 -translate-x-1/2 rounded-full bg-ink" />
                      )}
                    </button>
                  );
                })}
              </div>
              <div
                role="listbox"
                aria-label="斜杠菜单"
                className="scroll-thin max-h-[280px] min-h-[96px] overflow-y-auto p-1.5"
              >
                {activeSlashItems.length > 0 ? (
                  activeSlashItems.map((item, index) => renderSlashItem(item, index))
                ) : (
                  <div className="flex h-[80px] items-center justify-center text-[12px] text-faint">
                    {slashEmptyText}
                  </div>
                )}
              </div>
              <div className="flex items-center gap-3 border-t border-line px-3 py-2 text-[11px] text-muted">
                <span className="inline-flex items-center gap-1.5">
                  <kbd className="inline-flex h-[18px] items-center rounded-md bg-canvas px-1.5 text-[10.5px] text-ink-soft">
                    ↑↓
                  </kbd>
                  选择
                </span>
                <span className="inline-flex items-center gap-1.5">
                  <kbd className="inline-flex h-[18px] items-center rounded-md bg-canvas px-1.5 text-[10.5px] text-ink-soft">
                    ←→
                  </kbd>
                  切换类别
                </span>
                <span className="inline-flex items-center gap-1.5">
                  <kbd className="inline-flex h-[18px] items-center rounded-md bg-canvas px-1.5 text-[10.5px] text-ink-soft">
                    Enter
                  </kbd>
                  <span>/</span>
                  <kbd className="inline-flex h-[18px] items-center rounded-md bg-canvas px-1.5 text-[10.5px] text-ink-soft">
                    Tab
                  </kbd>
                  添加
                </span>
                <span className="ml-auto inline-flex items-center gap-1.5">
                  <kbd className="inline-flex h-[18px] items-center rounded-md bg-canvas px-1.5 text-[10.5px] text-ink-soft">
                    Esc
                  </kbd>
                  关闭
                </span>
              </div>
            </div>
          )}
          {botSuggestions.length > 0 && (
            <div className="absolute bottom-full left-0 right-0 z-20 mb-2 overflow-hidden rounded-xl border border-line bg-surface shadow-[0_18px_45px_-24px_rgba(15,23,42,0.55)]">
              <div
                role="listbox"
                aria-label="机器人提及"
                className="scroll-thin max-h-[260px] overflow-y-auto p-1.5"
              >
                {botSuggestions.map((view, index) => {
                  const active = index === botMentionIndex;
                  const color = view.bot.color || "#3b82f6";
                  return (
                    <button
                      key={view.bot.id}
                      type="button"
                      role="option"
                      aria-selected={active}
                      onMouseDown={(event) => event.preventDefault()}
                      onMouseEnter={() => setBotMentionActive(index)}
                      onClick={() => applyBotSuggestion(view.bot.name)}
                      className={cn(
                        "flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left transition",
                        active ? "bg-canvas" : "",
                      )}
                    >
                      <span
                        className="flex size-6 shrink-0 items-center justify-center rounded-lg"
                        style={{ backgroundColor: `${color}1f`, color }}
                      >
                        <WorkspaceIcon
                          icon={view.bot.icon}
                          color={color}
                          className="size-3.5"
                          strokeWidth={1.8}
                        />
                      </span>
                      <span className="min-w-0 flex-1 truncate text-[12.5px] font-medium text-ink">
                        {view.bot.name}
                      </span>
                      {view.bot.title && (
                        <span className="max-w-[45%] shrink-0 truncate text-[11px] text-muted">
                          {view.bot.title}
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>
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
          {(mode || attachments.length > 0) && (
            <div className="scroll-thin flex flex-wrap items-center gap-2 px-4 pt-3">
              {mode && (() => {
                const info = messageModeInfo(mode);
                const Icon = mode === "goal" ? Target : ListChecks;
                return (
                  <span className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-brand/20 bg-brand-soft pl-2 pr-1 text-[12px] font-medium text-brand">
                    <Icon className="size-3.5 shrink-0" strokeWidth={1.9} />
                    {info.label}
                    <button
                      type="button"
                      aria-label="取消模式"
                      onClick={() => onModeChange(null)}
                      className="flex size-5 items-center justify-center rounded-md transition hover:bg-brand/10"
                    >
                      <X className="size-3" strokeWidth={2} />
                    </button>
                  </span>
                );
              })()}
              {attachments.map((item) => {
                const name = attachmentFileName(item.path);
                const isImage = isImageMime(item.mime);
                return (
                  <div key={item.path} className="group relative">
                    <button
                      type="button"
                      onClick={() => openAttachment(item)}
                      title={name}
                      aria-label={`查看附件 ${name}`}
                      className="block cursor-pointer rounded-lg transition hover:ring-2 hover:ring-brand/30 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/40"
                    >
                      {isImage ? (
                        item.previewUrl ? (
                          <img
                            src={item.previewUrl}
                            alt={name}
                            className="size-16 rounded-lg border border-line object-cover"
                          />
                        ) : (
                          <span className="flex size-16 items-center justify-center rounded-lg border border-line bg-canvas text-faint">
                            <Paperclip className="size-4" />
                          </span>
                        )
                      ) : (
                        <span className="flex h-16 max-w-[180px] items-center gap-1.5 rounded-lg border border-line bg-canvas px-2.5 text-[11.5px] text-ink-soft">
                          <Paperclip className="size-3.5 shrink-0 text-muted" />
                          <span className="truncate">{name}</span>
                        </span>
                      )}
                    </button>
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
          {showComposerHint && (
            <div
              aria-hidden="true"
              className={cn(
                "pointer-events-none absolute inset-x-0 top-0 flex items-baseline whitespace-nowrap pr-4",
                hero ? "gap-2.5 px-5 pt-4" : "gap-2 px-4 pt-3.5",
              )}
            >
              <span
                className={cn(
                  "w-fit bg-gradient-to-r from-brand to-[#7c6cf6] bg-clip-text font-semibold tracking-wide text-transparent",
                  hero ? "text-[15px] leading-[1.7]" : "text-[14px] leading-[1.65]",
                )}
              >
                与鼠鼠我一起创造
              </span>
              <span className="text-[12px] leading-5 text-faint">
                <span className="font-medium text-muted">/</span> 技能与模式
                <span className="mx-1.5 text-line-strong">·</span>
                <span className="font-medium text-muted">@</span> 文件与机器人
              </span>
            </div>
          )}
          <textarea
            ref={textareaRef}
            value={value}
            rows={1}
            style={{ height }}
            onChange={(event) => onChange(event.target.value)}
            onKeyDown={handleKeyDown}
            placeholder={showComposerHint ? "" : placeholder}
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
              {workspace && <BranchMenu workspace={workspace} session={session} />}
              <ApprovalModeMenu mode={approvalMode} disabled={running} />
            </div>
            <div className="flex shrink-0 items-center gap-1.5">
              <ModelMenu
                modelName={modelName}
                onOpenSettings={onOpenSettings}
                session={session}
                bot={bot}
              />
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
      {previewing?.previewUrl && (
        <AttachmentPreviewModal
          name={attachmentFileName(previewing.path)}
          src={previewing.previewUrl}
          path={previewing.path}
          onClose={() => setPreviewing(null)}
        />
      )}
    </div>
  );
}
