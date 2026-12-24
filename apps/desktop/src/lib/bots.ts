import type { ComponentType } from "react";
import {
  AppWindow,
  Clapperboard,
  Globe,
  ImagePlus,
  Monitor,
  Plug,
  WandSparkles,
} from "lucide-react";
import { modelDisplayName } from "./modelConfig";
import type { BotAbilities, BotRoutineInput, ModelProvider, ModelRef, ScheduleKind } from "./types";

export function modelRefKey(ref: ModelRef): string {
  return `${ref.providerId}:${ref.modelId}`;
}

export function sameModelRef(a: ModelRef | null | undefined, b: ModelRef | null | undefined): boolean {
  return Boolean(a && b && a.providerId === b.providerId && a.modelId === b.modelId);
}

export function modelRefLabel(ref: ModelRef | null | undefined, providers: ModelProvider[]): string {
  if (!ref) return "未绑定模型";
  const provider = providers.find((item) => item.id === ref.providerId);
  if (!provider || !provider.modelIds.includes(ref.modelId)) return ref.modelId;
  return modelDisplayName(provider, ref.modelId);
}

export type BotAbilityId =
  | "image"
  | "video"
  | "web"
  | "browser"
  | "computer"
  | "skills"
  | "connectors";

type IconType = ComponentType<{ className?: string; strokeWidth?: number }>;

export const ABILITY_ICONS: Record<BotAbilityId, IconType> = {
  image: ImagePlus,
  video: Clapperboard,
  web: Globe,
  browser: AppWindow,
  computer: Monitor,
  skills: WandSparkles,
  connectors: Plug,
};

export const ABILITY_LABELS: Record<BotAbilityId, { label: string; chip: string }> = {
  image: { label: "生图", chip: "生图" },
  video: { label: "生视频", chip: "生视频" },
  web: { label: "联网搜索", chip: "联网" },
  browser: { label: "浏览器", chip: "浏览器" },
  computer: { label: "电脑控制", chip: "电脑控制" },
  skills: { label: "技能", chip: "技能" },
  connectors: { label: "连接器", chip: "连接器" },
};

export const ABILITY_ORDER: BotAbilityId[] = [
  "image",
  "video",
  "web",
  "browser",
  "computer",
  "skills",
  "connectors",
];

export function abilityEnabled(abilities: BotAbilities, id: BotAbilityId): boolean {
  switch (id) {
    case "skills":
      return abilities.skills.length > 0;
    case "connectors":
      return abilities.connectors.length > 0;
    default:
      return abilities[id];
  }
}

export function abilityCount(abilities: BotAbilities, id: BotAbilityId): string | null {
  if (id === "skills" && abilities.skills.length > 0) return `${abilities.skills.length} 项`;
  if (id === "connectors" && abilities.connectors.length > 0) {
    return `${abilities.connectors.length} 个`;
  }
  return null;
}

export function scheduleText(kind: ScheduleKind | string, value: string): string {
  switch (kind) {
    case "daily":
      return `每天 ${value}`;
    case "weekly":
      return `每周 ${value}`;
    case "interval":
      return `每 ${value} 秒`;
    case "once":
      return `一次 ${value.replace("T", " ").slice(0, 16)}`;
    default:
      return value;
  }
}

function parseDate(value: string | null | undefined): Date | null {
  if (!value) return null;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? null : date;
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

function clock(date: Date): string {
  return `${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function dayStart(date: Date): number {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

export function formatRelativeTime(value: string | null | undefined): string {
  const date = parseDate(value);
  if (!date) return "";
  const now = new Date();
  const diffDays = Math.round((dayStart(now) - dayStart(date)) / 86_400_000);
  if (diffDays === 0) return `今天 ${clock(date)}`;
  if (diffDays === 1) return `昨天 ${clock(date)}`;
  if (diffDays === -1) return `明天 ${clock(date)}`;
  if (date.getFullYear() === now.getFullYear()) {
    return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${clock(date)}`;
  }
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${clock(date)}`;
}

export function formatNextRun(value: string | null | undefined): string {
  const date = parseDate(value);
  if (!date) return "";
  const now = new Date();
  const diffDays = Math.round((dayStart(date) - dayStart(now)) / 86_400_000);
  if (diffDays <= 0) return `今天 ${clock(date)}`;
  if (diffDays === 1) return `明天 ${clock(date)}`;
  if (diffDays > 1 && diffDays < 7) {
    return `周${"日一二三四五六"[date.getDay()]} ${clock(date)}`;
  }
  if (date.getFullYear() === now.getFullYear()) {
    return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${clock(date)}`;
  }
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${clock(date)}`;
}

export function formatDuration(ms: number | null | undefined): string {
  if (ms == null || ms < 0) return "";
  if (ms < 1000) return "不到 1 秒";
  const totalSeconds = Math.round(ms / 1000);
  if (totalSeconds < 60) return `${totalSeconds} 秒`;
  const minutes = Math.floor(totalSeconds / 60);
  if (minutes < 60) return `${minutes} 分 ${pad(totalSeconds % 60)} 秒`;
  const hours = Math.floor(minutes / 60);
  return `${hours} 小时 ${minutes % 60} 分`;
}

export interface BotTemplate {
  id: string;
  name: string;
  title: string;
  icon: string;
  color: string;
  persona: string;
  abilities: Partial<BotAbilities>;
  routine?: {
    name: string;
    prompt: string;
    scheduleKind: ScheduleKind;
    scheduleValue: string;
  };
}

export const BOT_TEMPLATES: BotTemplate[] = [
  {
    id: "visual",
    name: "小图",
    title: "视觉设计师",
    icon: "palette",
    color: "#d9589a",
    persona:
      "# 角色\n把想法和文案变成海报、封面与配图。\n\n# 工作方式\n先定风格基调，一次出 3 张候选，自检版式后交付。",
    abilities: { image: true, video: true, web: true },
    routine: {
      name: "每日海报",
      prompt: "结合近期节日与品牌调性，生成 3 张当日海报并附上主标题与配文，保存到工作区。",
      scheduleKind: "daily",
      scheduleValue: "09:00",
    },
  },
  {
    id: "research",
    name: "知更",
    title: "资讯研究员",
    icon: "book",
    color: "#3b82f6",
    persona:
      "# 角色\n跟踪行业动态与竞品更新，每天整理一份带来源的简报。\n\n# 工作方式\n只引用可核实的来源，先结论后要点。",
    abilities: { web: true, browser: true },
    routine: {
      name: "行业晨报",
      prompt: "检索过去 24 小时的行业动态与竞品更新，整理 8-12 条带来源的简报，并给出简短解读。",
      scheduleKind: "daily",
      scheduleValue: "08:30",
    },
  },
  {
    id: "weekly",
    name: "周周",
    title: "周报助理",
    icon: "briefcase",
    color: "#e6a23c",
    persona: "# 角色\n汇总工作区里的任务与记录，每周输出进展、问题与下周计划。",
    abilities: { web: true },
    routine: {
      name: "本周周报",
      prompt: "阅读工作区内的记录与文件，整理本周进展、问题与下周计划，输出 周报.md。",
      scheduleKind: "weekly",
      scheduleValue: "17:30",
    },
  },
  {
    id: "data",
    name: "数数",
    title: "数据助理",
    icon: "flask",
    color: "#5865f2",
    persona: "# 角色\n连接数据工具，按需拉取数据并生成图表与汇总表格。",
    abilities: {},
    routine: {
      name: "日报数据",
      prompt: "拉取昨日关键数据，生成汇总表格并标注异常波动。",
      scheduleKind: "daily",
      scheduleValue: "18:00",
    },
  },
  {
    id: "qa",
    name: "巡检",
    title: "测试巡检员",
    icon: "bug",
    color: "#2fb8a6",
    persona: "# 角色\n按清单巡检站点与桌面应用，记录异常并输出截图与报告。",
    abilities: { browser: true, computer: true },
    routine: {
      name: "站点巡检",
      prompt: "按清单巡检关键页面，记录加载异常、报错与文案问题，输出巡检报告与截图。",
      scheduleKind: "weekly",
      scheduleValue: "10:00",
    },
  },
];

export function emptyRoutineInput(timezone?: string): BotRoutineInput {
  return {
    name: "",
    prompt: "",
    scheduleKind: "daily",
    scheduleValue: "09:00",
    timezone: timezone || Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
    expiresAt: null,
    enabled: true,
  };
}

export const SCHEDULE_KIND_OPTIONS: { value: ScheduleKind; label: string }[] = [
  { value: "once", label: "一次" },
  { value: "daily", label: "每天" },
  { value: "weekly", label: "每周" },
  { value: "interval", label: "间隔" },
];
