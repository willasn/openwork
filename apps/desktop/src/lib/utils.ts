import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

function pad(value: number) {
  return value.toString().padStart(2, "0");
}

export function formatClock(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return `${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function formatRelativeTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const now = new Date();
  const diffMs = now.getTime() - date.getTime();
  const diffMin = Math.floor(diffMs / 60000);
  if (diffMin < 1) return "刚刚";
  if (diffMin < 60) return `${diffMin} 分钟前`;

  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfYesterday = startOfToday - 86400000;
  const time = date.getTime();
  if (time >= startOfToday) return `今天 ${formatClock(iso)}`;
  if (time >= startOfYesterday) return `昨天 ${formatClock(iso)}`;
  if (date.getFullYear() === now.getFullYear()) {
    return `${date.getMonth() + 1}月${date.getDate()}日`;
  }
  return `${date.getFullYear()}/${date.getMonth() + 1}/${date.getDate()}`;
}

export function formatDateTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return `${date.getMonth() + 1}月${date.getDate()}日 ${formatClock(iso)}`;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(bytes < 10240 ? 1 : 0)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatDuration(ms: number | null | undefined): string {
  if (ms === null || ms === undefined) return "";
  if (ms < 1000) return `${ms} ms`;
  return `${(ms / 1000).toFixed(1)} s`;
}

export function fileExtension(name: string): string {
  const index = name.lastIndexOf(".");
  if (index <= 0 || index === name.length - 1) return "";
  return name.slice(index + 1).toLowerCase();
}

export function baseName(path: string): string {
  const parts = path.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

export function parentPath(path: string): string {
  const normalized = path.replace(/\\/g, "/").replace(/\/+$/, "");
  const index = normalized.lastIndexOf("/");
  if (index <= 0) return normalized;
  return normalized.slice(0, index);
}

export const TOOL_META: Record<
  string,
  { label: string; description: string; needsApproval?: boolean }
> = {
  file_list: { label: "查看目录", description: "列出工作区文件" },
  file_read: { label: "读取文件", description: "读取文本内容" },
  file_write: { label: "写入文件", description: "生成或更新文件" },
  terminal_run: {
    label: "终端命令",
    description: "运行脚本与命令（需审批）",
    needsApproval: true,
  },
};

export function toolLabel(name: string): string {
  return TOOL_META[name]?.label ?? name;
}

export function taskStatusMeta(status: string): {
  label: string;
  tone: "brand" | "amber" | "muted" | "danger";
} {
  switch (status) {
    case "running":
      return { label: "进行中", tone: "brand" };
    case "waiting_approval":
      return { label: "等待审批", tone: "amber" };
    case "completed":
      return { label: "已完成", tone: "brand" };
    case "failed":
      return { label: "未完成", tone: "danger" };
    case "cancelled":
      return { label: "已取消", tone: "muted" };
    default:
      return { label: status, tone: "muted" };
  }
}

export function stepStatusLabel(status: string): string {
  switch (status) {
    case "running":
      return "执行中";
    case "waiting_approval":
      return "等待你确认";
    case "completed":
      return "完成";
    case "failed":
      return "失败";
    case "denied":
      return "已拒绝";
    default:
      return status;
  }
}

export function isTaskActive(task: { status: string } | null | undefined): boolean {
  return task?.status === "running" || task?.status === "waiting_approval";
}

export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  if (error && typeof error === "object" && "message" in error) {
    return String((error as { message: unknown }).message);
  }
  return "操作失败，请稍后重试";
}
