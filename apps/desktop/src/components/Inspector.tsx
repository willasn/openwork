import { useState, type ComponentType } from "react";
import {
  Ban,
  CheckCircle2,
  ChevronDown,
  ExternalLink,
  File,
  FileCode2,
  FilePlus,
  FileSpreadsheet,
  FileText,
  Folder,
  FolderOpen,
  FolderSearch,
  Loader2,
  PackageOpen,
  Presentation,
  ScrollText,
  ShieldAlert,
  Terminal,
  Wrench,
  X,
  XCircle,
} from "lucide-react";
import { api } from "../lib/api";
import type { Artifact, AuditEntry, Task, TaskStep } from "../lib/types";
import {
  baseName,
  cn,
  errorMessage,
  fileExtension,
  formatBytes,
  formatDateTime,
  formatDuration,
  formatRelativeTime,
  taskStatusMeta,
  toolLabel,
} from "../lib/utils";
import { useAppStore, type InspectorTab } from "../store/useAppStore";

type IconType = ComponentType<{ className?: string; strokeWidth?: number }>;

function InspectorEmpty({
  icon: Icon,
  title,
  description,
}: {
  icon: IconType;
  title: string;
  description: string;
}) {
  return (
    <div className="flex h-full flex-col items-center justify-center px-7 py-14 text-center">
      <div className="flex size-11 items-center justify-center rounded-2xl border border-line bg-white text-muted">
        <Icon className="size-5" strokeWidth={1.6} />
      </div>
      <div className="mt-3 text-[12.5px] font-semibold text-ink-soft">{title}</div>
      <p className="mt-1 max-w-[235px] text-[11.5px] leading-[1.65] text-faint">{description}</p>
    </div>
  );
}

const STATUS_TONE: Record<string, string> = {
  brand: "bg-brand-soft text-brand",
  amber: "bg-amber-soft text-amber",
  danger: "bg-danger-soft text-danger",
  muted: "bg-canvas text-muted",
};

function TaskStatusBadge({ status }: { status: string }) {
  const meta = taskStatusMeta(status);
  return (
    <span
      className={cn(
        "inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[10.5px] font-medium",
        STATUS_TONE[meta.tone],
      )}
    >
      {status === "running" && <Loader2 className="size-2.5 animate-spin" strokeWidth={2.2} />}
      {meta.label}
    </span>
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
    default:
      return Wrench;
  }
}

function stepStatusIcon(status: string) {
  switch (status) {
    case "running":
      return <Loader2 className="size-2.5 animate-spin text-brand" strokeWidth={2.2} />;
    case "waiting_approval":
      return <ShieldAlert className="size-2.5 text-amber" strokeWidth={2.1} />;
    case "completed":
      return <CheckCircle2 className="size-2.5 text-brand" strokeWidth={2.1} />;
    case "denied":
      return <Ban className="size-2.5 text-muted" strokeWidth={2} />;
    default:
      return <XCircle className="size-2.5 text-danger" strokeWidth={2.1} />;
  }
}

function stepStatusText(status: string): { label: string; className: string } {
  switch (status) {
    case "running":
      return { label: "执行中", className: "text-brand" };
    case "waiting_approval":
      return { label: "等待你确认", className: "text-amber" };
    case "completed":
      return { label: "完成", className: "text-muted" };
    case "denied":
      return { label: "已拒绝", className: "text-muted" };
    default:
      return { label: "失败", className: "text-danger" };
  }
}

function StepRow({ step }: { step: TaskStep }) {
  const Icon = stepIcon(step.name);
  const status = stepStatusText(step.status);
  const detail = step.detail ?? {};
  const command = typeof detail.command === "string" ? detail.command : "";
  const reason = typeof detail.reason === "string" ? detail.reason : "";
  const path = typeof detail.path === "string" ? detail.path : "";
  const output = step.output?.trim() ?? "";
  const longOutput = output.length > 120 || output.includes("\n");
  const [showOutput, setShowOutput] = useState(step.status === "failed");

  return (
    <li className="py-2.5 first:pt-2.5 last:pb-0">
      <div className="flex gap-2.5">
        <div className="mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg border border-line bg-canvas text-muted">
          <Icon className="size-3.5" strokeWidth={1.8} />
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-center justify-between gap-2">
            <span className="truncate text-[12px] font-medium text-ink">
              {toolLabel(step.name)}
            </span>
            <span className={cn("inline-flex shrink-0 items-center gap-1 text-[10.5px]", status.className)}>
              {stepStatusIcon(step.status)}
              {status.label}
            </span>
          </div>

          {step.name === "terminal_run" && command && (
            <code className="mt-1.5 block break-all rounded-lg border border-line/70 bg-[#f4f1eb] px-2.5 py-1.5 font-mono text-[10.5px] leading-[1.6] text-ink-soft">
              {command}
            </code>
          )}
          {step.name === "terminal_run" && reason && (
            <div className="mt-1 text-[11px] leading-[1.55] text-muted">目的：{reason}</div>
          )}
          {step.name !== "terminal_run" && path && (
            <code className="mt-1.5 block truncate rounded-lg border border-line/70 bg-[#f4f1eb] px-2.5 py-1 font-mono text-[10.5px] text-ink-soft">
              {path}
            </code>
          )}

          {output && !longOutput && (
            <div className="mt-1 break-words text-[11px] leading-[1.6] text-muted">{output}</div>
          )}
          {output && longOutput && (
            <div className="mt-1.5">
              <button
                type="button"
                onClick={() => setShowOutput((value) => !value)}
                className="inline-flex items-center gap-1 text-[11px] font-medium text-muted transition hover:text-ink"
              >
                <ChevronDown
                  className={cn("size-3 transition-transform", showOutput && "rotate-180")}
                  strokeWidth={2}
                />
                {showOutput ? "收起输出" : "查看输出"}
              </button>
              {showOutput && (
                <pre className="scroll-thin mt-1.5 max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-lg border border-line bg-[#f7f5f0] p-2.5 font-mono text-[10.5px] leading-[1.6] text-ink-soft">
                  {output}
                </pre>
              )}
            </div>
          )}
        </div>
      </div>
    </li>
  );
}

function TaskCard({ task }: { task: Task }) {
  return (
    <div className="rounded-2xl border border-line bg-white/80 p-3.5 shadow-[0_1px_2px_rgba(31,30,27,0.025)]">
      <div className="flex items-start justify-between gap-2.5">
        <div className="min-w-0 flex-1">
          <div className="line-clamp-1 text-[12.5px] font-semibold leading-5 text-ink">
            {task.title}
          </div>
          <div className="mt-0.5 text-[10.5px] text-faint">
            {formatRelativeTime(task.createdAt)}
          </div>
        </div>
        <TaskStatusBadge status={task.status} />
      </div>

      {task.steps.length > 0 ? (
        <ol className="mt-3 divide-y divide-line/70 border-t border-line/70">
          {task.steps.map((step) => (
            <StepRow key={step.id} step={step} />
          ))}
        </ol>
      ) : task.status === "running" ? (
        <div className="mt-3 flex items-center gap-2 rounded-xl bg-canvas/70 px-2.5 py-2 text-[11.5px] text-muted">
          <Loader2 className="size-3.5 animate-spin text-brand" strokeWidth={2} />
          正在思考并规划步骤…
        </div>
      ) : task.status === "completed" ? (
        <div className="mt-3 text-[11px] text-faint">直接回复，未调用内置工具。</div>
      ) : null}

      {task.error && (
        <div className="mt-3 whitespace-pre-wrap break-words rounded-xl bg-danger-soft/70 px-3 py-2 text-[11.5px] leading-[1.6] text-[#7f3a28]">
          {task.error}
        </div>
      )}
    </div>
  );
}

function TasksPanel({ tasks, hasSession }: { tasks: Task[]; hasSession: boolean }) {
  if (!hasSession || tasks.length === 0) {
    return (
      <InspectorEmpty
        icon={ScrollText}
        title="还没有任务过程"
        description="开始对话后，这里会实时显示每一步工具调用、文件操作和审批进度。"
      />
    );
  }
  return (
    <div className="space-y-3 p-3.5">
      {[...tasks].reverse().map((task) => (
        <TaskCard key={task.id} task={task} />
      ))}
    </div>
  );
}

function artifactVisual(artifact: Artifact): { icon: IconType; className: string } {
  const ext = fileExtension(artifact.name);
  if (["xlsx", "xls", "csv", "numbers"].includes(ext)) {
    return { icon: FileSpreadsheet, className: "bg-amber-soft text-amber" };
  }
  if (["pptx", "ppt", "key"].includes(ext)) {
    return { icon: Presentation, className: "bg-info-soft text-info" };
  }
  if (["json", "py", "js", "ts", "tsx", "html", "css", "sh", "yml", "yaml", "xml"].includes(ext)) {
    return { icon: FileCode2, className: "bg-info-soft text-info" };
  }
  if (["md", "markdown", "txt", "docx", "doc", "pdf", "rtf"].includes(ext) || !ext) {
    return { icon: FileText, className: "bg-brand-soft text-brand" };
  }
  return { icon: File, className: "bg-canvas text-muted" };
}

function ArtifactsPanel({ artifacts, hasSession }: { artifacts: Artifact[]; hasSession: boolean }) {
  const showToast = useAppStore((state) => state.showToast);

  const handleOpen = async (artifactId: string) => {
    try {
      await api.openArtifact(artifactId);
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  };
  const handleReveal = async (artifactId: string) => {
    try {
      await api.revealArtifact(artifactId);
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  };

  if (!hasSession || artifacts.length === 0) {
    return (
      <InspectorEmpty
        icon={PackageOpen}
        title="还没有产物"
        description="Agent 写入工作区的文件会出现在这里，可一键打开或在文件夹中显示。"
      />
    );
  }

  return (
    <div className="p-3.5">
      <div className="space-y-2.5">
        {artifacts.map((artifact) => {
          const visual = artifactVisual(artifact);
          const Icon = visual.icon;
          return (
            <div
              key={artifact.id}
              className="rounded-2xl border border-line bg-white/80 p-3 transition hover:border-brand/25 hover:bg-white hover:shadow-[0_10px_24px_-20px_rgba(27,92,75,0.55)]"
            >
              <div className="flex items-start gap-3">
                <div
                  className={cn(
                    "flex size-9 shrink-0 items-center justify-center rounded-xl",
                    visual.className,
                  )}
                >
                  <Icon className="size-[17px]" strokeWidth={1.8} />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-[12.5px] font-semibold text-ink" title={artifact.name}>
                    {artifact.name}
                  </div>
                  <div
                    className="mt-0.5 truncate text-[11px] text-muted"
                    title={artifact.path}
                  >
                    {artifact.relativePath}
                  </div>
                  <div className="mt-0.5 text-[10.5px] text-faint">
                    {formatBytes(artifact.size)} · {formatRelativeTime(artifact.createdAt)}
                  </div>
                </div>
              </div>
              <div className="mt-2.5 flex items-center gap-1.5 pl-12">
                <button
                  type="button"
                  onClick={() => void handleOpen(artifact.id)}
                  className="inline-flex items-center gap-1 rounded-lg bg-brand px-2.5 py-1 text-[11px] font-medium text-white transition hover:bg-brand-strong"
                >
                  <ExternalLink className="size-3" strokeWidth={2} />
                  打开
                </button>
                <button
                  type="button"
                  onClick={() => void handleReveal(artifact.id)}
                  className="inline-flex items-center gap-1 rounded-lg border border-line bg-white px-2.5 py-1 text-[11px] font-medium text-ink-soft transition hover:bg-canvas"
                >
                  <FolderOpen className="size-3" strokeWidth={1.9} />
                  在文件夹中显示
                </button>
              </div>
            </div>
          );
        })}
      </div>
      <p className="mt-3 px-1 text-[10.5px] leading-[1.6] text-faint">
        由模型写入的文件会自动登记为产物；终端命令生成的文件暂不会自动收录，可在工作区文件夹中查看。
      </p>
    </div>
  );
}

function AuditRow({ entry }: { entry: AuditEntry }) {
  const allowed = entry.decision === "allowed";
  return (
    <div className="rounded-2xl border border-line bg-white/80 p-3">
      <div className="flex items-center justify-between gap-2">
        <span className="inline-flex items-center gap-1.5 text-[10.5px] text-faint">
          <Terminal className="size-3" strokeWidth={1.9} />
          {formatDateTime(entry.createdAt)}
        </span>
        <span
          className={cn(
            "rounded-full px-2 py-0.5 text-[10.5px] font-medium",
            allowed ? "bg-brand-soft text-brand" : "bg-danger-soft text-danger",
          )}
        >
          {allowed ? "已允许" : "已拒绝"}
        </span>
      </div>
      <pre className="scroll-thin mt-2 max-h-28 overflow-auto whitespace-pre-wrap break-all rounded-lg border border-line/70 bg-[#f4f1eb] px-2.5 py-2 font-mono text-[10.5px] leading-[1.6] text-ink-soft">
        {entry.command}
      </pre>
      <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-[10.5px] text-faint">
        <span className="inline-flex max-w-full items-center gap-1">
          <Folder className="size-3 shrink-0" strokeWidth={1.8} />
          <span className="max-w-[210px] truncate" title={entry.cwd}>
            {baseName(entry.cwd) || entry.cwd}
          </span>
        </span>
        {entry.exitCode !== null && entry.exitCode !== undefined && (
          <span>退出码 {entry.exitCode}</span>
        )}
        {typeof entry.durationMs === "number" && <span>{formatDuration(entry.durationMs)}</span>}
      </div>
      {entry.outputPreview && (
        <div className="mt-2 line-clamp-3 whitespace-pre-wrap break-words text-[11px] leading-[1.6] text-muted">
          {entry.outputPreview}
        </div>
      )}
    </div>
  );
}

function AuditPanel({ audit, hasSession }: { audit: AuditEntry[]; hasSession: boolean }) {
  if (!hasSession || audit.length === 0) {
    return (
      <InspectorEmpty
        icon={ShieldAlert}
        title="还没有执行记录"
        description="终端命令的审批与执行结果会保留在这里，方便随时回溯。"
      />
    );
  }
  return (
    <div className="p-3.5">
      <div className="space-y-2.5">
        {audit.map((entry) => (
          <AuditRow key={entry.id} entry={entry} />
        ))}
      </div>
      <p className="mt-3 px-1 text-[10.5px] leading-[1.6] text-faint">
        审批决定、命令、退出码与耗时只保存在本机 SQLite 数据库中。
      </p>
    </div>
  );
}

const TABS: { id: InspectorTab; label: string }[] = [
  { id: "tasks", label: "任务" },
  { id: "artifacts", label: "产物" },
  { id: "audit", label: "记录" },
];

export function Inspector() {
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const tasks = useAppStore((state) => state.tasks);
  const artifacts = useAppStore((state) => state.artifacts);
  const audit = useAppStore((state) => state.audit);
  const tab = useAppStore((state) => state.inspectorTab);
  const setTab = useAppStore((state) => state.setInspectorTab);
  const setOpen = useAppStore((state) => state.setInspectorOpen);

  const counts: Record<InspectorTab, number> = {
    tasks: tasks.length,
    artifacts: artifacts.length,
    audit: audit.length,
  };
  const hasSession = activeSessionId !== null;

  return (
    <aside className="flex h-full w-[332px] shrink-0 flex-col border-l border-line/80 bg-panel">
      <div className="flex h-[58px] shrink-0 items-center justify-between gap-2 border-b border-line/80 px-3.5">
        <div className="flex rounded-xl bg-canvas p-0.5">
          {TABS.map((item) => {
            const active = tab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setTab(item.id)}
                className={cn(
                  "flex items-center gap-1.5 rounded-[10px] px-2.5 py-1.5 text-[12px] font-medium transition",
                  active
                    ? "bg-white text-ink shadow-[0_1px_2px_rgba(31,30,27,0.08)]"
                    : "text-muted hover:text-ink",
                )}
              >
                {item.label}
                <span
                  className={cn(
                    "min-w-4 rounded-full px-1.5 py-px text-center text-[10px] leading-4",
                    active ? "bg-brand-soft text-brand" : "text-faint",
                  )}
                >
                  {counts[item.id]}
                </span>
              </button>
            );
          })}
        </div>
        <button
          type="button"
          aria-label="收起侧栏"
          title="收起侧栏"
          onClick={() => setOpen(false)}
          className="flex size-7 items-center justify-center rounded-lg text-faint transition hover:bg-white hover:text-ink"
        >
          <X className="size-4" strokeWidth={1.9} />
        </button>
      </div>

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
        {tab === "tasks" && <TasksPanel tasks={tasks} hasSession={hasSession} />}
        {tab === "artifacts" && <ArtifactsPanel artifacts={artifacts} hasSession={hasSession} />}
        {tab === "audit" && <AuditPanel audit={audit} hasSession={hasSession} />}
      </div>
    </aside>
  );
}
