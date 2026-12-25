import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";
import type { WebSearchProviderId } from "./types";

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

export function formatFullDateTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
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

export function formatRunDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return "";
  const seconds = ms / 1000;
  if (seconds < 60) {
    const value = Math.round(seconds * 10) / 10;
    return `${Math.max(value, 0.1)} 秒`;
  }
  const total = Math.round(seconds);
  const minutes = Math.floor(total / 60);
  const rest = total % 60;
  return rest > 0 ? `${minutes} 分 ${rest} 秒` : `${minutes} 分钟`;
}

export function formatRunClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  return hours > 0
    ? `${pad(hours)}:${pad(minutes)}:${pad(seconds)}`
    : `${pad(minutes)}:${pad(seconds)}`;
}

export function formatTokenCount(count: number | null | undefined): string {
  if (!count || count <= 0) return "0";
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1)}M`;
  if (count >= 1000) return `${(count / 1000).toFixed(1)}K`;
  return `${Math.round(count)}`;
}

export function formatTokenSpeed(tokensPerSecond: number): string {
  if (!Number.isFinite(tokensPerSecond) || tokensPerSecond <= 0) return "";
  const value =
    tokensPerSecond >= 100
      ? Math.round(tokensPerSecond)
      : Math.round(tokensPerSecond * 10) / 10;
  return `${value} tok/s`;
}

export function estimateTextTokens(text: string): number {
  if (!text) return 0;
  let ascii = 0;
  let other = 0;
  for (const ch of text) {
    if (ch.charCodeAt(0) < 128) ascii += 1;
    else other += 1;
  }
  return Math.ceil(ascii / 4 + other);
}

export function fileExtension(name: string): string {
  const index = name.lastIndexOf(".");
  if (index <= 0 || index === name.length - 1) return "";
  return name.slice(index + 1).toLowerCase();
}

const IMAGE_EXTENSIONS = new Set(["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico"]);

export function isImageMime(mime: string | null | undefined): boolean {
  return (mime ?? "").trim().toLowerCase().startsWith("image/");
}

export function isImageFileName(name: string): boolean {
  return IMAGE_EXTENSIONS.has(fileExtension(name));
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
  edit: { label: "编辑文件", description: "按片段精确替换文件内容" },
  file_move: { label: "移动文件", description: "移动或重命名文件/目录" },
  file_copy: { label: "复制文件", description: "复制文件或目录" },
  file_delete: {
    label: "删除文件",
    description: "删除文件或目录（需审批）",
    needsApproval: true,
  },
  file_mkdir: { label: "创建目录", description: "在工作区创建目录" },
  grep: { label: "搜索内容", description: "按正则搜索文本内容" },
  glob: { label: "查找文件", description: "按通配符查找文件路径" },
  explore: { label: "探索调查", description: "子代理只读调查并返回结论" },
  task: { label: "子代理任务", description: "交给子代理独立完成并返回摘要" },
  task_status: { label: "子任务状态", description: "查询后台子任务进度与结果" },
  todo_write: { label: "更新计划", description: "维护当前任务的待办清单" },
  process_start: {
    label: "启动进程",
    description: "后台启动长驻进程（需审批）",
    needsApproval: true,
  },
  process_output: { label: "读取进程输出", description: "增量读取后台进程输出" },
  process_input: { label: "写入进程输入", description: "向后台进程输入数据" },
  process_signal: { label: "进程信号", description: "中断或结束后台进程" },
  process_stop: { label: "结束进程", description: "结束后台进程" },
  process_list: { label: "进程列表", description: "查看当前任务的后台进程" },
  terminal_run: {
    label: "终端命令",
    description: "运行脚本与命令（需审批）",
    needsApproval: true,
  },
  web_search: { label: "搜索网页", description: "联网搜索并返回结果摘要" },
  web_fetch: { label: "读取网页", description: "抓取网页正文并转为 Markdown" },
  mcp_list: { label: "查看按需工具", description: "列出内置按需工具与外部 MCP 工具" },
  mcp_get: { label: "读取工具说明", description: "获取按需工具的参数格式" },
  mcp_call: { label: "调用按需工具", description: "调用内置按需工具或外部 MCP 工具" },
};

export const WEB_SEARCH_PROVIDERS: {
  id: WebSearchProviderId;
  name: string;
  requiresKey?: boolean;
}[] = [
  { id: "exa", name: "Exa" },
  { id: "tavily", name: "Tavily" },
  { id: "parallel", name: "Parallel" },
  { id: "firecrawl", name: "Firecrawl" },
  { id: "perplexity", name: "Perplexity", requiresKey: true },
  { id: "tinyfish", name: "TinyFish" },
];

export function webSearchProviderMeta(id: WebSearchProviderId) {
  return WEB_SEARCH_PROVIDERS.find((provider) => provider.id === id) ?? WEB_SEARCH_PROVIDERS[0];
}

export function toolLabel(name: string): string {
  return TOOL_META[name]?.label ?? name;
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
    case "cancelled":
      return "已中断";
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
