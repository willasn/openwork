import { useEffect, useRef, useState, type ComponentType } from "react";
import {
  ArrowLeft,
  Bot,
  Brain,
  ChevronRight,
  Clock3,
  Ellipsis,
  FileText,
  FolderKanban,
  Image as ImageIcon,
  MessageSquare,
  Pause,
  Pencil,
  Play,
  Plus,
  Trash2,
} from "lucide-react";
import { api } from "../lib/api";
import {
  ABILITY_ICONS,
  ABILITY_LABELS,
  ABILITY_ORDER,
  abilityCount,
  abilityEnabled,
  formatDuration,
  formatNextRun,
  formatRelativeTime,
  modelRefLabel,
  scheduleText,
} from "../lib/bots";
import type { Artifact, BotDetail, BotRun, BotRoutine, BotView } from "../lib/types";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { BotDialog } from "./BotDialog";
import { Modal } from "./Modal";
import { WorkspaceIcon } from "./WorkspaceIcon";

type IconType = ComponentType<{ className?: string; strokeWidth?: number }>;

function BotAvatar({
  icon,
  color,
  size = 40,
  iconClass = "size-[19px]",
}: {
  icon: string;
  color: string;
  size?: number;
  iconClass?: string;
}) {
  return (
    <span
      className="flex shrink-0 items-center justify-center rounded-2xl"
      style={{
        width: size,
        height: size,
        backgroundColor: `${color || "#3b82f6"}1f`,
        color: color || "#3b82f6",
      }}
    >
      <WorkspaceIcon icon={icon} color={color} className={iconClass} strokeWidth={1.8} />
    </span>
  );
}

function RunningDots() {
  return (
    <span className="grid grid-cols-3 gap-[2px] text-brand" aria-hidden="true">
      {Array.from({ length: 9 }, (_, index) => {
        const row = Math.floor(index / 3);
        const col = index % 3;
        return (
          <span
            key={index}
            className="running-grid-dot size-[2.5px] rounded-full bg-current"
            style={{ animationDelay: `${-((row + col) * 0.14)}s` }}
          />
        );
      })}
    </span>
  );
}

type PillKind = "running" | "active" | "rest" | "done" | "failed" | "cancelled" | "pending";

function StatusPill({ kind, label }: { kind: PillKind; label?: string }) {
  const styles: Record<PillKind, string> = {
    running: "bg-brand-soft text-brand",
    active: "bg-canvas text-ink-soft",
    rest: "bg-canvas text-faint",
    done: "bg-canvas text-muted",
    failed: "bg-danger-soft text-danger",
    cancelled: "bg-canvas text-faint",
    pending: "bg-canvas text-muted",
  };
  const labels: Record<PillKind, string> = {
    running: "运行中",
    active: "在岗",
    rest: "休假",
    done: "已完成",
    failed: "失败",
    cancelled: "已取消",
    pending: "待执行",
  };
  return (
    <span
      className={cn(
        "inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-2 py-1 text-[10.5px] font-medium leading-none",
        styles[kind],
      )}
    >
      {kind === "running" && <RunningDots />}
      {kind === "active" && <span className="size-1.5 rounded-full bg-emerald-500" />}
      {kind === "rest" && <span className="size-1.5 rounded-full bg-faint/60" />}
      {label ?? labels[kind]}
    </span>
  );
}

function botStatus(view: BotView): PillKind {
  if (view.running) return "running";
  return view.bot.enabled ? "active" : "rest";
}

function runPillKind(status: string): PillKind {
  if (status === "running" || status === "waiting_approval") return "running";
  if (status === "failed" || status === "interrupted") return "failed";
  if (status === "cancelled") return "cancelled";
  if (status === "completed") return "done";
  return "pending";
}

function Switch({
  on,
  label,
  onClick,
}: {
  on: boolean;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      onClick={onClick}
      className={cn(
        "relative h-[18px] w-8 shrink-0 rounded-full transition-colors",
        on ? "bg-brand" : "bg-line-strong",
      )}
    >
      <span
        className={cn(
          "absolute top-[2px] size-3.5 rounded-full bg-white shadow-sm transition-all",
          on ? "left-[16px]" : "left-[2px]",
        )}
      />
    </button>
  );
}

function BotMenu({
  view,
  onEdit,
  onToggleEnabled,
  onDelete,
}: {
  view: BotView;
  onEdit: () => void;
  onToggleEnabled: () => void;
  onDelete: () => void;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const onDown = (event: MouseEvent) => {
      if (!ref.current?.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);
  const itemClass =
    "flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12px] font-medium transition";
  return (
    <div ref={ref} className="relative">
      <button
        type="button"
        aria-label="更多操作"
        title="更多操作"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
        className={cn(
          "rounded-lg p-1.5 text-faint transition hover:bg-canvas hover:text-ink",
          open && "bg-canvas text-ink",
        )}
      >
        <Ellipsis className="size-3.5" strokeWidth={1.8} />
      </button>
      {open && (
        <div
          role="menu"
          aria-label="更多操作"
          className="absolute right-0 top-full z-30 mt-1 w-[128px] rounded-xl border border-line bg-surface p-1 shadow-[0_18px_40px_-20px_rgba(15,23,42,0.5)]"
        >
          <button
            type="button"
            role="menuitem"
            className={cn(itemClass, "text-ink-soft hover:bg-canvas hover:text-ink")}
            onClick={() => {
              setOpen(false);
              onEdit();
            }}
          >
            <Pencil className="size-3.5 shrink-0" strokeWidth={1.8} />
            编辑
          </button>
          <button
            type="button"
            role="menuitem"
            className={cn(itemClass, "text-ink-soft hover:bg-canvas hover:text-ink")}
            onClick={() => {
              setOpen(false);
              onToggleEnabled();
            }}
          >
            {view.bot.enabled ? (
              <Pause className="size-3.5 shrink-0" strokeWidth={1.8} />
            ) : (
              <Play className="size-3.5 shrink-0" strokeWidth={1.8} />
            )}
            {view.bot.enabled ? "休假" : "上岗"}
          </button>
          <button
            type="button"
            role="menuitem"
            className={cn(itemClass, "text-danger hover:bg-danger-soft")}
            onClick={() => {
              setOpen(false);
              onDelete();
            }}
          >
            <Trash2 className="size-3.5 shrink-0" strokeWidth={1.8} />
            删除
          </button>
        </div>
      )}
    </div>
  );
}

function AbilityChip({ id, view }: { id: (typeof ABILITY_ORDER)[number]; view: BotView }) {
  const Icon = ABILITY_ICONS[id];
  const { chip } = ABILITY_LABELS[id];
  const abilities = view.bot.abilities;
  let suffix = "";
  if (id === "skills") suffix = ` ${abilities.skills.length}`;
  if (id === "connectors" && abilities.connectors.length > 1) {
    suffix = ` ${abilities.connectors.length}`;
  }
  return (
    <span className="inline-flex items-center gap-1 rounded-md bg-canvas px-1.5 py-1 text-[10.5px] font-medium leading-none text-muted">
      <Icon className="size-3 shrink-0" strokeWidth={1.9} />
      <span>
        {chip}
        {suffix}
      </span>
    </span>
  );
}

function scheduleSummary(view: BotView): string {
  const routine = view.routines.find((item) => item.enabled) ?? view.routines[0];
  if (!routine) return "暂无日程";
  return `${scheduleText(routine.scheduleKind, routine.scheduleValue)} · ${routine.name}`;
}

function BotCard({
  view,
  onOpen,
  onEdit,
  onRun,
  onChat,
  onToggleEnabled,
  onDelete,
}: {
  view: BotView;
  onOpen: () => void;
  onEdit: () => void;
  onRun: () => void;
  onChat: () => void;
  onToggleEnabled: () => void;
  onDelete: () => void;
}) {
  const { bot, running, routines } = view;
  const enabledAbilities = ABILITY_ORDER.filter((id) => abilityEnabled(bot.abilities, id));
  return (
    <article
      className={cn(
        "flex flex-col rounded-2xl border bg-surface p-4 transition",
        running
          ? "border-brand/35 shadow-[0_14px_34px_-26px_rgba(63,109,246,0.6)]"
          : "border-line hover:border-line-strong",
        !bot.enabled && "opacity-80",
      )}
    >
      <button type="button" onClick={onOpen} className="flex min-w-0 flex-1 flex-col text-left">
        <span className="flex items-center gap-3">
          <BotAvatar icon={bot.icon} color={bot.color} size={40} />
          <span className="flex min-w-0 flex-1 items-start justify-between gap-2">
            <span className="min-w-0">
              <span className="block truncate text-[13.5px] font-semibold leading-5 text-ink">
                {bot.name}
              </span>
              <span className="mt-0.5 block truncate text-[11.5px] text-muted">
                {bot.title || "数字员工"}
              </span>
            </span>
            <StatusPill kind={botStatus(view)} />
          </span>
        </span>
        <span className="mt-3 line-clamp-2 min-h-10 text-[11.5px] leading-5 text-muted">
          {bot.persona.trim().replace(/^#.*$/gm, "").replace(/\n{2,}/g, "\n").trim() || "还没有角色设定"}
        </span>
        <span className="mb-3.5 mt-3 flex min-h-[22px] flex-wrap items-center gap-1.5">
          {enabledAbilities.map((id) => (
            <AbilityChip key={id} id={id} view={view} />
          ))}
        </span>
      </button>
      <div className="mt-auto flex items-center justify-between gap-2 border-t border-line pt-2.5 text-[10.5px] text-faint">
        <span className="flex min-w-0 items-center gap-1.5">
          <Clock3 className="size-3 shrink-0" strokeWidth={1.9} />
          <span className="truncate">{scheduleSummary(view)}</span>
        </span>
        <div className="-mr-1 flex shrink-0 items-center gap-0.5 text-faint">
          <button
            type="button"
            title="对话"
            aria-label={`与${bot.name}对话`}
            onClick={onChat}
            className="rounded-lg p-1.5 transition hover:bg-canvas hover:text-ink"
          >
            <MessageSquare className="size-3.5" strokeWidth={1.8} />
          </button>
          <button
            type="button"
            title="立即执行"
            aria-label={`立即执行${bot.name}`}
            disabled={running || routines.length === 0}
            onClick={onRun}
            className="rounded-lg p-1.5 transition hover:bg-canvas hover:text-ink disabled:opacity-40 disabled:hover:bg-transparent"
          >
            <Play className="size-3.5" strokeWidth={1.8} />
          </button>
          <BotMenu
            view={view}
            onEdit={onEdit}
            onToggleEnabled={onToggleEnabled}
            onDelete={onDelete}
          />
        </div>
      </div>
    </article>
  );
}

function ArtifactThumb({ artifact }: { artifact: Artifact }) {
  const isImage = artifact.mime.toLowerCase().startsWith("image/");
  const src = isImage ? api.mediaUrl(artifact.id) : "";
  if (isImage && src) {
    return (
      <img
        src={src}
        alt={artifact.name}
        title={artifact.name}
        className="h-[88px] w-[66px] shrink-0 rounded-xl border border-line/80 object-cover"
      />
    );
  }
  const Icon: IconType = isImage ? ImageIcon : FileText;
  return (
    <span
      title={artifact.name}
      className="inline-flex max-w-full items-center gap-1 rounded-lg bg-canvas px-2 py-1 text-[10.5px] text-muted"
    >
      <Icon className="size-3 shrink-0" strokeWidth={1.8} />
      <span className="truncate">{artifact.name}</span>
    </span>
  );
}

function RunCard({
  run,
  onOpenSession,
}: {
  run: BotRun;
  onOpenSession: (sessionId: string) => void;
}) {
  const running = run.status === "running" || run.status === "waiting_approval";
  const failed = run.status === "failed" || run.status === "interrupted";
  const cancelled = run.status === "cancelled";
  const images = run.artifacts.filter((artifact) =>
    artifact.mime.toLowerCase().startsWith("image/"),
  );
  const files = run.artifacts.filter(
    (artifact) => !artifact.mime.toLowerCase().startsWith("image/"),
  );
  const text = running
    ? run.summary || "正在执行…"
    : failed
      ? run.error || run.summary || "任务未正常结束"
      : cancelled
        ? run.summary || "已取消"
        : run.summary || "已完成";
  const meta = [
    running ? "进行中" : run.durationMs != null ? `用时 ${formatDuration(run.durationMs)}` : "",
    run.artifacts.length > 0 ? `产物 ${run.artifacts.length}` : "",
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <article
      className={cn(
        "rounded-2xl border p-3",
        running ? "border-brand/25 bg-brand-soft/40" : "border-line",
      )}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2 text-[11.5px]">
          <span className="flex min-w-0 items-center gap-1.5 font-semibold text-ink">
            {run.kind === "chat" && (
              <MessageSquare className="size-3 shrink-0 text-faint" strokeWidth={1.9} />
            )}
            <span className="truncate">{run.title}</span>
          </span>
          <span className="shrink-0 text-faint">{formatRelativeTime(run.createdAt)}</span>
        </div>
        <StatusPill kind={runPillKind(run.status)} />
      </div>
      <p
        className={cn(
          "mt-2 whitespace-pre-wrap text-[12.5px] leading-[22px]",
          running || failed ? "text-ink-soft" : cancelled ? "text-faint" : "text-ink-soft",
        )}
      >
        {text}
      </p>
      {(images.length > 0 || files.length > 0) && (
        <div className="mt-2 flex flex-wrap items-center gap-2">
          {images.map((artifact) => {
            const src = api.mediaUrl(artifact.id);
            return src ? (
              <ArtifactThumb key={artifact.id} artifact={artifact} />
            ) : (
              <span
                key={artifact.id}
                title={artifact.name}
                className="inline-flex max-w-full items-center gap-1 rounded-lg bg-canvas px-2 py-1 text-[10.5px] text-muted"
              >
                <ImageIcon className="size-3 shrink-0" strokeWidth={1.8} />
                <span className="truncate">{artifact.name}</span>
              </span>
            );
          })}
          {files.map((artifact) => (
            <ArtifactThumb key={artifact.id} artifact={artifact} />
          ))}
        </div>
      )}
      <div className="mt-2 flex items-center justify-between gap-2 border-t border-line pt-2 text-[11px] text-faint">
        <span className="truncate">{meta}</span>
        <button
          type="button"
          onClick={() => onOpenSession(run.sessionId)}
          className="flex shrink-0 items-center gap-0.5 font-medium text-muted transition hover:text-ink"
        >
          查看会话
          <ChevronRight className="size-3" strokeWidth={2} />
        </button>
      </div>
    </article>
  );
}

function AbilityRow({ id, detail }: { id: (typeof ABILITY_ORDER)[number]; detail: BotDetail }) {
  const Icon = ABILITY_ICONS[id];
  const { label } = ABILITY_LABELS[id];
  const on = abilityEnabled(detail.bot.abilities, id);
  const count = abilityCount(detail.bot.abilities, id);
  return (
    <span
      className={cn(
        "flex items-center gap-1.5 text-[11.5px]",
        on ? "text-ink-soft" : "text-faint",
      )}
    >
      <Icon
        className={cn("size-3.5 shrink-0", on ? "text-brand" : "text-faint")}
        strokeWidth={1.9}
      />
      <span>{label}</span>
      {count && <span className="text-[10.5px] text-faint">{count}</span>}
    </span>
  );
}

export function BotLegionView() {
  const bots = useAppStore((state) => state.bots);
  const botsRevision = useAppStore((state) => state.botsRevision);
  const focusId = useAppStore((state) => state.botsFocusId);
  const refreshBots = useAppStore((state) => state.refreshBots);
  const setBotsFocus = useAppStore((state) => state.setBotsFocus);
  const openBotChat = useAppStore((state) => state.openBotChat);
  const openSession = useAppStore((state) => state.openSession);
  const startDraft = useAppStore((state) => state.startDraft);
  const showToast = useAppStore((state) => state.showToast);
  const workspaces = useAppStore((state) => state.bootstrap?.workspaces ?? []);
  const modelProviders = useAppStore((state) => state.modelProviders);

  const [dialog, setDialog] = useState<
    { mode: "create" } | { mode: "edit"; view: BotView; addRoutine?: boolean } | null
  >(null);
  const [deleteTarget, setDeleteTarget] = useState<BotView | null>(null);
  const [detail, setDetail] = useState<BotDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);

  useEffect(() => {
    void refreshBots();
  }, [refreshBots]);

  useEffect(() => {
    if (!focusId) {
      setDetail(null);
      return;
    }
    let cancelled = false;
    setDetailLoading(true);
    api
      .getBotDetail(focusId)
      .then((data) => {
        if (!cancelled) setDetail(data);
      })
      .catch((error) => {
        if (cancelled) return;
        setDetail(null);
        showToast(errorMessage(error), "error");
        setBotsFocus(null);
      })
      .finally(() => {
        if (!cancelled) setDetailLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [focusId, botsRevision, setBotsFocus, showToast]);

  const runBot = async (botId: string, routineId?: string | null) => {
    try {
      await api.runBotNow(botId, routineId ?? null);
      await refreshBots();
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  };

  const toggleBotEnabled = async (view: BotView) => {
    try {
      await api.setBotEnabled(view.bot.id, !view.bot.enabled);
      await refreshBots();
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  };

  const toggleRoutine = async (routine: BotRoutine) => {
    try {
      await api.setBotRoutineEnabled(routine.id, !routine.enabled);
      await refreshBots();
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  };

  const confirmDelete = async () => {
    if (!deleteTarget) return;
    const target = deleteTarget;
    try {
      await api.deleteBot(target.bot.id);
      setDeleteTarget(null);
      if (focusId === target.bot.id) setBotsFocus(null);
      await refreshBots();
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  };

  const workspaceName = (id: string | null | undefined) =>
    id ? (workspaces.find((workspace) => workspace.id === id)?.name ?? "工作区") : "未绑定工作区";

  const openCreate = () => setDialog({ mode: "create" });
  const openEdit = (view: BotView, addRoutine = false) =>
    setDialog({ mode: "edit", view, addRoutine });

  const shellClass =
    "flex h-full min-w-0 flex-1 flex-col overflow-hidden rounded-[22px] border border-line bg-surface";

  const overlay = (
    <>
      {dialog && (
        <BotDialog
          view={dialog.mode === "edit" ? dialog.view : null}
          addRoutine={dialog.mode === "edit" && Boolean(dialog.addRoutine)}
          onClose={() => setDialog(null)}
          onSaved={(saved) => {
            void refreshBots();
            if (dialog.mode === "create") setBotsFocus(saved.bot.id);
          }}
        />
      )}
      {deleteTarget && (
        <Modal onClose={() => setDeleteTarget(null)} className="max-w-[360px]">
          <div className="rounded-2xl border border-line bg-surface p-5 shadow-xl">
            <h2 className="font-semibold">删除机器人「{deleteTarget.bot.name}」？</h2>
            <p className="mt-2 text-[12px] leading-5 text-muted">
              工作记录、对话与工作记忆会一并删除，工作区文件保留。
            </p>
            <div className="mt-5 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setDeleteTarget(null)}
                className="rounded-lg px-3 py-2 text-[12px] text-muted hover:bg-canvas"
              >
                取消
              </button>
              <button
                type="button"
                onClick={() => void confirmDelete()}
                className="rounded-lg bg-danger px-3 py-2 text-[12px] font-semibold text-white"
              >
                删除
              </button>
            </div>
          </div>
        </Modal>
      )}
    </>
  );

  if (focusId) {
    if (!detail && detailLoading) {
      return (
        <section className={shellClass}>
          <div className="flex h-full items-center justify-center text-[12px] text-muted">
            加载中…
          </div>
        </section>
      );
    }
    if (!detail) {
      return (
        <section className={shellClass}>
          <header className="flex items-center gap-3 border-b border-line px-7 py-4">
            <button
              type="button"
              onClick={() => setBotsFocus(null)}
              aria-label="返回机器人军团"
              className="flex size-8 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
            >
              <ArrowLeft className="size-4" strokeWidth={1.9} />
            </button>
            <h1 className="text-[17px] font-semibold">机器人</h1>
          </header>
          <div className="flex flex-1 items-center justify-center text-[12px] text-faint">
            机器人不存在或已被删除
          </div>
        </section>
      );
    }

    const bot = detail.bot;
    const status = detail.running
      ? "running"
      : bot.enabled
        ? "active"
        : "rest";
    const firstRoutine = detail.routines.find((routine) => routine.enabled) ?? detail.routines[0];
    return (
      <>
      <section className={shellClass}>
        <header className="flex items-center justify-between gap-3 border-b border-line px-7 py-3.5">
          <div className="flex min-w-0 items-center gap-3">
            <button
              type="button"
              onClick={() => setBotsFocus(null)}
              aria-label="返回机器人军团"
              title="返回机器人军团"
              className="flex size-8 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
            >
              <ArrowLeft className="size-4" strokeWidth={1.9} />
            </button>
            <BotAvatar icon={bot.icon} color={bot.color} size={42} iconClass="size-[20px]" />
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <h1 className="truncate text-[17px] font-semibold leading-6">{bot.name}</h1>
                <StatusPill kind={status} />
              </div>
              <p className="mt-0.5 flex items-center gap-1.5 truncate text-[11.5px] text-muted">
                <span className="truncate">{bot.title || "数字员工"}</span>
                <span className="text-faint">·</span>
                <span className="flex items-center gap-1">
                  <FolderKanban className="size-3 text-faint" strokeWidth={1.9} />
                  {workspaceName(bot.workspaceId)}
                </span>
              </p>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              onClick={() => openEdit(detail)}
              className="flex items-center gap-1.5 rounded-xl border border-line px-3 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
            >
              <Pencil className="size-3.5" strokeWidth={1.8} />
              编辑
            </button>
            <button
              type="button"
              title="立即执行"
              aria-label="立即执行"
              disabled={detail.running || !firstRoutine}
              onClick={() => void runBot(bot.id, firstRoutine?.id ?? null)}
              className="flex size-8 items-center justify-center rounded-xl border border-line text-ink-soft transition hover:bg-canvas disabled:opacity-40 disabled:hover:bg-transparent"
            >
              <Play className="size-3.5" strokeWidth={1.8} />
            </button>
            <span className="flex size-8 items-center justify-center rounded-xl border border-line text-muted">
              <BotMenu
                view={detail}
                onEdit={() => openEdit(detail)}
                onToggleEnabled={() => void toggleBotEnabled(detail)}
                onDelete={() => setDeleteTarget(detail)}
              />
            </span>
            <button
              type="button"
              onClick={() => void openBotChat(bot.id)}
              className="ml-1 flex items-center gap-1.5 rounded-xl bg-brand px-3.5 py-2 text-[12px] font-semibold text-white transition hover:bg-brand-strong"
            >
              <MessageSquare className="size-3.5" strokeWidth={2} />
              对话
            </button>
          </div>
        </header>

        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-4">
          <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_300px]">
            <div>
              <div className="flex items-center justify-between pb-1.5">
                <h2 className="text-[13px] font-semibold">工作记录</h2>
                {detail.runs.length > 0 && (
                  <span className="text-[11px] text-faint">{detail.runs.length} 条记录</span>
                )}
              </div>
              {detail.runs.length === 0 ? (
                <div className="flex min-h-64 flex-col items-center justify-center rounded-2xl border border-dashed border-line-strong px-6 py-10 text-center">
                  <span className="flex size-11 items-center justify-center rounded-2xl bg-brand-soft text-brand">
                    <Bot className="size-5" strokeWidth={1.8} />
                  </span>
                  <h3 className="mt-3 text-[13.5px] font-semibold">还没有工作记录</h3>
                  <p className="mt-1 text-[12px] text-muted">和它对话，或为它添加日程。</p>
                  <div className="mt-4 flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => void openBotChat(bot.id)}
                      className="rounded-xl border border-line px-3 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                    >
                      对话
                    </button>
                    <button
                      type="button"
                      onClick={() => openEdit(detail, true)}
                      className="rounded-xl border border-line px-3 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                    >
                      添加日程
                    </button>
                  </div>
                </div>
              ) : (
                <div className="space-y-1.5">
                  {detail.runs.map((run) => (
                    <RunCard
                      key={run.sessionId}
                      run={run}
                      onOpenSession={(sessionId) => void openSession(sessionId)}
                    />
                  ))}
                </div>
              )}
            </div>

            <aside className="space-y-3">
              <section className="rounded-2xl border border-line p-4">
                <div className="flex items-center justify-between">
                  <h2 className="text-[12.5px] font-semibold">日程</h2>
                  {detail.routines.length > 0 && (
                    <span className="text-[10.5px] text-faint">{detail.routines.length} 条</span>
                  )}
                </div>
                {detail.routines.length > 0 && (
                  <div className="mt-1.5 space-y-0.5">
                    {detail.routines.map((routine) => {
                      const busy = detail.running && routine.lastStatus === "运行中";
                      return (
                        <div
                          key={routine.id}
                          className="-mx-1.5 flex items-center gap-2 rounded-xl px-1.5 py-2"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="truncate text-[12px] font-medium text-ink">
                              {routine.name}
                            </div>
                            <div className="mt-0.5 truncate text-[10.5px] text-faint">
                              {scheduleText(routine.scheduleKind, routine.scheduleValue)} ·{" "}
                              {routine.enabled
                                ? `下次 ${formatNextRun(routine.nextRunAt)}`
                                : "已暂停"}
                            </div>
                          </div>
                          <button
                            type="button"
                            title="立即运行"
                            aria-label={`立即运行日程 ${routine.name}`}
                            disabled={busy}
                            onClick={() => void runBot(bot.id, routine.id)}
                            className="rounded-lg p-1 text-faint transition hover:bg-canvas hover:text-ink disabled:opacity-40"
                          >
                            <Play className="size-3" strokeWidth={1.9} />
                          </button>
                          <Switch
                            on={routine.enabled}
                            label={routine.enabled ? `暂停日程 ${routine.name}` : `启用日程 ${routine.name}`}
                            onClick={() => void toggleRoutine(routine)}
                          />
                        </div>
                      );
                    })}
                  </div>
                )}
                <button
                  type="button"
                  onClick={() => openEdit(detail, true)}
                  className="mt-1.5 flex w-full items-center justify-center gap-1.5 rounded-xl border border-dashed border-line-strong py-1.5 text-[11.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink"
                >
                  <Plus className="size-3.5" strokeWidth={2} />
                  添加日程
                </button>
              </section>

              <section className="rounded-2xl border border-line p-4">
                <h2 className="text-[12.5px] font-semibold">能力</h2>
                <div className="mt-2.5 grid grid-cols-2 gap-x-3 gap-y-2">
                  {ABILITY_ORDER.map((id) => (
                    <AbilityRow key={id} id={id} detail={detail} />
                  ))}
                </div>
              </section>

              <section className="rounded-2xl border border-line p-4">
                <h2 className="text-[12.5px] font-semibold">角色与记忆</h2>
                <p className="mt-2 whitespace-pre-wrap text-[11.5px] leading-5 text-muted line-clamp-4">
                  {bot.persona.trim() || "还没有角色设定"}
                </p>
                <div className="mt-3 rounded-xl bg-canvas px-3 py-2.5">
                  <div className="flex items-center gap-1.5 text-[10.5px] font-semibold text-faint">
                    <Brain className="size-3" strokeWidth={1.9} />
                    工作记忆 · 自动积累
                  </div>
                  {detail.memory.trim() ? (
                    <p className="mt-1.5 whitespace-pre-wrap text-[11px] leading-[18px] text-ink-soft line-clamp-6">
                      {detail.memory.trim()}
                    </p>
                  ) : (
                    <p className="mt-1.5 text-[11px] leading-[18px] text-faint">
                      还没有工作记忆，工作中会自动积累。
                    </p>
                  )}
                </div>
                <div className="mt-3 flex items-center justify-between border-t border-line pt-2.5 text-[11px] text-muted">
                  <span className="flex items-center gap-1.5">
                    <FolderKanban className="size-3 text-faint" strokeWidth={1.9} />
                    {workspaceName(bot.workspaceId)}
                  </span>
                  <span className="truncate text-faint">
                    模型 · {modelRefLabel(bot.defaultModel, modelProviders)}
                  </span>
                </div>
              </section>
            </aside>
          </div>
        </div>
      </section>
      {overlay}
      </>
    );
  }

  return (
    <>
    <section className={shellClass}>
      <header className="flex items-center justify-between gap-4 border-b border-line px-7 py-5">
        <div className="flex items-center gap-3">
          <button
            type="button"
            onClick={startDraft}
            aria-label="返回主页"
            title="返回主页"
            className="flex size-8 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
          >
            <ArrowLeft className="size-4" strokeWidth={1.9} />
          </button>
          <div>
            <h1 className="text-[17px] font-semibold leading-6">机器人军团</h1>
            <p className="mt-1 text-[12px] text-muted">硅基牛马持续在岗，按日程自动完成工作</p>
          </div>
        </div>
        <button
          type="button"
          onClick={openCreate}
          className="flex items-center gap-2 rounded-xl bg-brand px-3.5 py-2 text-[12px] font-semibold text-white transition hover:bg-brand-strong"
        >
          <Plus className="size-3.5" strokeWidth={2.2} />
          新建机器人
        </button>
      </header>
      <div className="scroll-thin flex-1 overflow-y-auto p-5">
        {bots.length === 0 ? (
          <div className="flex h-full min-h-64 flex-col items-center justify-center text-center">
            <span className="flex size-11 items-center justify-center rounded-2xl bg-brand-soft text-brand">
              <Bot className="size-5" strokeWidth={1.8} />
            </span>
            <h2 className="mt-3 text-[14px] font-semibold">还没有机器人</h2>
            <p className="mt-1 text-[12px] text-muted">创建一个数字员工，让它按日程持续工作。</p>
            <button
              type="button"
              onClick={openCreate}
              className="mt-4 rounded-xl border border-line px-3 py-2 text-[12px] font-medium transition hover:bg-canvas"
            >
              新建机器人
            </button>
          </div>
        ) : (
          <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
            {bots.map((view) => (
              <BotCard
                key={view.bot.id}
                view={view}
                onOpen={() => setBotsFocus(view.bot.id)}
                onEdit={() => openEdit(view)}
                onRun={() => void runBot(view.bot.id)}
                onChat={() => void openBotChat(view.bot.id)}
                onToggleEnabled={() => void toggleBotEnabled(view)}
                onDelete={() => setDeleteTarget(view)}
              />
            ))}
          </div>
        )}
      </div>
    </section>
    {overlay}
    </>
  );
}
