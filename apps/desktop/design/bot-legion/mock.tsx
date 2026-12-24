import { createRoot } from "react-dom/client";
import type { ComponentType } from "react";
import {
  AppWindow,
  ArrowLeft,
  BookOpen,
  Bot,
  Brain,
  Briefcase,
  Bug,
  Camera,
  ChevronDown,
  ChevronRight,
  Clapperboard,
  Clock3,
  Ellipsis,
  FlaskConical,
  FolderKanban,
  Globe,
  History,
  House,
  Image as ImageIcon,
  ImagePlus,
  MessageSquare,
  Monitor,
  Palette,
  Pencil,
  Play,
  Plug,
  Plus,
  Search,
  Settings,
  Trash2,
  Wallet,
  WandSparkles,
  X,
} from "lucide-react";
import { PanelIcon } from "../../src/components/PanelIcon";
import { WorkspaceIcon } from "../../src/components/WorkspaceIcon";
import { cn } from "../../src/lib/utils";
import "./mock.css";

type IconType = ComponentType<{ className?: string; strokeWidth?: number }>;
type AbilityId = "image" | "video" | "web" | "browser" | "computer" | "skills" | "connectors";

const ABILITY: Record<AbilityId, { chip: string; label: string; icon: IconType }> = {
  image: { chip: "生图", label: "生图", icon: ImagePlus },
  video: { chip: "生视频", label: "生视频", icon: Clapperboard },
  web: { chip: "联网", label: "联网搜索", icon: Globe },
  browser: { chip: "浏览器", label: "浏览器", icon: AppWindow },
  computer: { chip: "电脑控制", label: "电脑控制", icon: Monitor },
  skills: { chip: "技能", label: "技能", icon: WandSparkles },
  connectors: { chip: "连接器", label: "连接器", icon: Plug },
};

function Avatar({
  icon: Icon,
  color,
  size = 40,
  iconClass = "size-[18px]",
  className,
}: {
  icon: IconType;
  color: string;
  size?: number;
  iconClass?: string;
  className?: string;
}) {
  return (
    <span
      className={cn("flex shrink-0 items-center justify-center rounded-2xl", className)}
      style={{ width: size, height: size, backgroundColor: `${color}1f`, color }}
    >
      <Icon className={iconClass} strokeWidth={1.8} />
    </span>
  );
}

function RunningDots({ className }: { className?: string }) {
  return (
    <span className={cn("grid grid-cols-3 gap-[2px] text-brand", className)} aria-hidden="true">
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

function StatusPill({
  kind,
  className,
}: {
  kind: "running" | "active" | "rest" | "done" | "failed";
  className?: string;
}) {
  const styles: Record<string, string> = {
    running: "bg-brand-soft text-brand",
    active: "bg-canvas text-ink-soft",
    rest: "bg-canvas text-faint",
    done: "bg-canvas text-muted",
    failed: "bg-danger-soft text-danger",
  };
  const labels: Record<string, string> = {
    running: "运行中",
    active: "在岗",
    rest: "休假",
    done: "已完成",
    failed: "失败",
  };
  return (
    <span
      className={cn(
        "inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-2 py-1 text-[10.5px] font-medium leading-none",
        styles[kind],
        className,
      )}
    >
      {kind === "running" && <RunningDots />}
      {kind === "active" && <span className="size-1.5 rounded-full bg-emerald-500" />}
      {kind === "rest" && <span className="size-1.5 rounded-full bg-faint/60" />}
      {labels[kind]}
    </span>
  );
}

function Switch({ on }: { on: boolean }) {
  return (
    <span
      role="switch"
      aria-checked={on}
      className={cn(
        "relative inline-block h-[18px] w-8 shrink-0 rounded-full",
        on ? "bg-brand" : "bg-line-strong",
      )}
    >
      <span
        className={cn(
          "absolute top-[2px] size-3.5 rounded-full bg-white shadow-sm",
          on ? "left-[16px]" : "left-[2px]",
        )}
      />
    </span>
  );
}

function AbilityChip({ id, count }: { id: AbilityId; count?: number }) {
  const { chip, icon: Icon } = ABILITY[id];
  return (
    <span className="inline-flex items-center gap-1 rounded-md bg-canvas px-1.5 py-1 text-[10.5px] font-medium leading-none text-muted">
      <Icon className="size-3 shrink-0" strokeWidth={1.9} />
      <span>
        {chip}
        {count ? ` ${count}` : ""}
      </span>
    </span>
  );
}

/* ---------- SVG poster thumbnails (mock artifacts) ---------- */

function PosterFrame({ children }: { children: React.ReactNode }) {
  return (
    <div className="h-[88px] w-[66px] shrink-0 overflow-hidden rounded-xl border border-line/80">
      <svg viewBox="0 0 78 104" className="h-full w-full">
        {children}
      </svg>
    </div>
  );
}

function PosterSun() {
  return (
    <PosterFrame>
      <rect width="78" height="104" fill="#f5e9d6" />
      <circle cx="39" cy="36" r="18" fill="#e8824c" />
      <path d="M0 74 Q18 62 38 72 T78 68 V104 H0 Z" fill="#b54a33" />
      <path d="M0 86 Q22 78 44 84 T78 82 V104 H0 Z" fill="#7f2f24" />
      <path d="M56 12 C60 18 65 19 70 16" stroke="#6b5138" strokeWidth="1.3" fill="none" />
      <circle cx="63" cy="17" r="2.6" fill="#e8824c" />
      <circle cx="69" cy="23" r="2" fill="#d76b3b" />
      <circle cx="14" cy="18" r="1.2" fill="#d9c6ad" />
      <circle cx="22" cy="30" r="0.9" fill="#d9c6ad" />
    </PosterFrame>
  );
}

function PosterPersimmon() {
  return (
    <PosterFrame>
      <rect width="78" height="104" fill="#f2e6d2" />
      <path d="M8 10 C24 22 38 30 64 34" stroke="#5d4a36" strokeWidth="1.6" fill="none" />
      <path d="M30 20 C34 26 36 30 40 34" stroke="#5d4a36" strokeWidth="1.2" fill="none" />
      <circle cx="46" cy="42" r="9" fill="#e0783f" />
      <circle cx="34" cy="36" r="6.5" fill="#d9683a" />
      <circle cx="59" cy="52" r="5" fill="#e89256" />
      <rect x="0" y="78" width="78" height="26" fill="#8c3a2a" />
      <path d="M0 78 Q39 70 78 78 V80 H0 Z" fill="#a34832" />
      <circle cx="12" cy="90" r="1" fill="#f2e6d2" />
      <circle cx="24" cy="94" r="0.8" fill="#f2e6d2" />
    </PosterFrame>
  );
}

function PosterMoon() {
  return (
    <PosterFrame>
      <rect width="78" height="104" fill="#7d2c24" />
      <circle cx="39" cy="38" r="17" fill="#f4e4cb" />
      <circle cx="47" cy="32" r="15" fill="#7d2c24" />
      <path d="M0 80 Q20 68 40 78 T78 74 V104 H0 Z" fill="#5c1f1a" />
      <circle cx="14" cy="22" r="1" fill="#f4e4cb" opacity="0.8" />
      <circle cx="62" cy="58" r="1.2" fill="#f4e4cb" opacity="0.7" />
      <circle cx="22" cy="62" r="0.9" fill="#f4e4cb" opacity="0.7" />
      <circle cx="66" cy="16" r="0.9" fill="#f4e4cb" opacity="0.6" />
    </PosterFrame>
  );
}

/* ---------- App shell ---------- */

function SessionRow({ title }: { title: string }) {
  return (
    <div className="group relative flex items-center rounded-lg transition-colors hover:bg-rail">
      <button type="button" className="min-w-0 flex-1 px-2 py-1.5 text-left">
        <div className="flex items-center gap-2">
          <span className="size-1.5 shrink-0 rounded-full bg-brand opacity-0" />
          <span className="truncate text-[13px] font-medium leading-5 text-ink-soft group-hover:text-ink">
            {title}
          </span>
        </div>
      </button>
    </div>
  );
}

function MockSidebar() {
  const iconBtn = "flex size-7 items-center justify-center rounded-lg text-faint";
  return (
    <aside className="relative flex h-full w-[268px] shrink-0 flex-col overflow-hidden">
      <div className="relative h-10 shrink-0">
        <span className="absolute right-9 top-1 flex size-8 items-center justify-center rounded-lg text-muted">
          <House className="size-4" strokeWidth={1.8} />
        </span>
        <span className="absolute right-1.5 top-1 flex size-8 items-center justify-center rounded-lg text-muted">
          <PanelIcon side="left" />
        </span>
      </div>

      <div className="mt-1.5 flex items-center justify-between px-4 pb-1.5">
        <div className="flex items-center gap-1">
          <span className={iconBtn}>
            <FolderKanban className="size-3.5" strokeWidth={1.9} />
          </span>
          <span className={iconBtn}>
            <History className="size-3.5" strokeWidth={1.9} />
          </span>
          <span className={iconBtn}>
            <Search className="size-3.5" strokeWidth={1.9} />
          </span>
          <span className="flex size-7 items-center justify-center rounded-lg bg-rail text-ink">
            <Bot className="size-3.5" strokeWidth={1.9} />
          </span>
        </div>
        <span className="flex size-7 shrink-0 items-center justify-center rounded-lg text-faint">
          <Plus className="size-3.5" strokeWidth={2} />
        </span>
      </div>

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-3 pb-3 pt-1">
        <div className="space-y-0.5">
          <div className="group relative flex h-8 items-center rounded-lg pl-0.5 pr-1">
            <span className="flex size-4 shrink-0 items-center justify-center text-faint">
              <ChevronDown className="size-3.5" strokeWidth={1.9} />
            </span>
            <div className="flex min-w-0 flex-1 items-center gap-2 py-1.5 pl-1.5">
              <WorkspaceIcon icon="folder" color="#3b82f6" className="size-4 shrink-0" />
              <span className="truncate text-[13px] font-semibold text-ink">演示工作区</span>
            </div>
          </div>
          <div className="mb-1 mt-0.5 space-y-0.5 pl-[22px]">
            <SessionRow title="整理工作区资料" />
            <SessionRow title="写一份周报" />
          </div>
        </div>
      </div>

      <div className="flex items-center gap-1 p-2">
        <span className="flex size-8 shrink-0 items-center justify-center rounded-lg text-muted">
          <Settings className="size-4" strokeWidth={1.8} />
        </span>
        <span className="flex h-7 min-w-0 flex-1 items-center gap-1.5 rounded-lg px-1.5">
          <Wallet className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
          <span className="min-w-0 truncate text-[11.5px] font-medium text-muted">DeepSeek</span>
          <span className="shrink-0 font-mono text-[11.5px] font-semibold tabular-nums text-ink">
            ¥36.20
          </span>
        </span>
      </div>
    </aside>
  );
}

function Shell({ children }: { children: React.ReactNode }) {
  return (
    <div className="flex h-screen w-screen overflow-hidden bg-canvas text-ink">
      <MockSidebar />
      <div className="flex min-w-0 flex-1 px-[10px] pb-[10px]">{children}</div>
    </div>
  );
}

/* ---------- Roster ---------- */

interface BotSummary {
  name: string;
  role: string;
  icon: IconType;
  color: string;
  status: "running" | "active" | "rest";
  persona: string;
  abilities: { id: AbilityId; count?: number }[];
  schedule: string;
}

const BOTS: BotSummary[] = [
  {
    name: "小图",
    role: "视觉设计师",
    icon: Palette,
    color: "#d9589a",
    status: "running",
    persona: "把想法和文案变成海报、封面与配图，先定基调，再出候选并自检版式。",
    abilities: [{ id: "image" }, { id: "video" }, { id: "web" }, { id: "skills", count: 2 }],
    schedule: "每天 09:00 · 每日海报",
  },
  {
    name: "知更",
    role: "资讯研究员",
    icon: BookOpen,
    color: "#3b82f6",
    status: "active",
    persona: "跟踪行业动态与竞品更新，每天整理一份带来源的简报。",
    abilities: [{ id: "web" }, { id: "browser" }, { id: "skills", count: 1 }],
    schedule: "每天 08:30 · 行业晨报",
  },
  {
    name: "周周",
    role: "周报助理",
    icon: Briefcase,
    color: "#e6a23c",
    status: "active",
    persona: "汇总工作区里的任务与记录，每周输出进展、问题与下周计划。",
    abilities: [{ id: "web" }, { id: "skills", count: 2 }],
    schedule: "每周五 17:30 · 本周周报",
  },
  {
    name: "数数",
    role: "数据助理",
    icon: FlaskConical,
    color: "#5865f2",
    status: "active",
    persona: "连接数据工具，按需拉取数据并生成图表与汇总表格。",
    abilities: [{ id: "connectors" }, { id: "skills", count: 1 }],
    schedule: "每天 18:00 · 日报数据",
  },
  {
    name: "巡检",
    role: "测试巡检员",
    icon: Bug,
    color: "#2fb8a6",
    status: "rest",
    persona: "按清单巡检站点与桌面应用，记录异常并输出截图与报告。",
    abilities: [{ id: "browser" }, { id: "computer" }],
    schedule: "每周一 10:00 · 站点巡检",
  },
];

function BotCard({ bot }: { bot: BotSummary }) {
  const running = bot.status === "running";
  return (
    <article
      className={cn(
        "group flex flex-col rounded-2xl border bg-surface p-4 transition",
        running
          ? "border-brand/35 shadow-[0_14px_34px_-26px_rgba(63,109,246,0.6)]"
          : "border-line hover:border-line-strong",
      )}
    >
      <div className="flex items-center gap-3">
        <Avatar icon={bot.icon} color={bot.color} size={40} iconClass="size-[19px]" />
        <div className="flex min-w-0 flex-1 items-start justify-between gap-2">
          <div className="min-w-0">
            <h2 className="truncate text-[13.5px] font-semibold leading-5 text-ink">{bot.name}</h2>
            <p className="mt-0.5 truncate text-[11.5px] text-muted">{bot.role}</p>
          </div>
          <StatusPill kind={bot.status} />
        </div>
      </div>

      <p className="mt-3 line-clamp-2 min-h-10 text-[11.5px] leading-5 text-muted">{bot.persona}</p>

      <div className="mb-3.5 mt-3 flex flex-wrap items-center gap-1.5">
        {bot.abilities.map((ability) => (
          <AbilityChip key={ability.id} id={ability.id} count={ability.count} />
        ))}
      </div>

      <div className="mt-auto flex items-center justify-between gap-2 border-t border-line pt-2.5 text-[10.5px] text-faint">
        <span className="flex min-w-0 items-center gap-1.5">
          <Clock3 className="size-3 shrink-0" strokeWidth={1.9} />
          <span className="truncate">{bot.schedule}</span>
        </span>
        <div className="-mr-1 flex shrink-0 items-center gap-0.5 text-faint">
          <span title="对话" className="rounded-lg p-1.5">
            <MessageSquare className="size-3.5" strokeWidth={1.8} />
          </span>
          <span title="立即执行" className="rounded-lg p-1.5">
            <Play className="size-3.5" strokeWidth={1.8} />
          </span>
          <span title="更多" className="rounded-lg p-1.5">
            <Ellipsis className="size-3.5" strokeWidth={1.8} />
          </span>
        </div>
      </div>
    </article>
  );
}

function RosterView() {
  return (
    <section className="flex h-full min-w-0 flex-1 flex-col overflow-hidden rounded-[22px] border border-line bg-surface">
      <header className="flex items-center justify-between gap-4 border-b border-line px-7 py-5">
        <div className="flex items-center gap-3">
          <span className="flex size-8 shrink-0 items-center justify-center rounded-lg text-muted">
            <ArrowLeft className="size-4" strokeWidth={1.9} />
          </span>
          <div>
            <h1 className="text-[17px] font-semibold leading-6">机器人军团</h1>
            <p className="mt-1 text-[12px] text-muted">硅基牛马持续在岗，按日程自动完成工作</p>
          </div>
        </div>
        <span className="flex items-center gap-2 rounded-xl bg-brand px-3.5 py-2 text-[12px] font-semibold text-white">
          <Plus className="size-3.5" strokeWidth={2.2} />
          新建机器人
        </span>
      </header>
      <div className="scroll-thin flex-1 overflow-y-auto p-5">
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
          {BOTS.map((bot) => (
            <BotCard key={bot.name} bot={bot} />
          ))}
        </div>
      </div>
    </section>
  );
}

/* ---------- Detail ---------- */

function RoutineRow({
  name,
  meta,
  on = true,
}: {
  name: string;
  meta: string;
  on?: boolean;
}) {
  return (
    <div className="-mx-1.5 flex items-center gap-2 rounded-xl px-1.5 py-2">
      <div className="min-w-0 flex-1">
        <div className="truncate text-[12px] font-medium text-ink">{name}</div>
        <div className="mt-0.5 truncate text-[10.5px] text-faint">{meta}</div>
      </div>
      <span className="rounded-lg p-1 text-faint">
        <Play className="size-3" strokeWidth={1.9} />
      </span>
      <Switch on={on} />
    </div>
  );
}

function AbilityRow({ id, on, hint }: { id: AbilityId; on: boolean; hint?: string }) {
  const { label, icon: Icon } = ABILITY[id];
  return (
    <span
      className={cn(
        "flex items-center gap-1.5 text-[11.5px]",
        on ? "text-ink-soft" : "text-faint",
      )}
    >
      <Icon className={cn("size-3.5 shrink-0", on ? "text-brand" : "text-faint")} strokeWidth={1.9} />
      <span>{label}</span>
      {hint && <span className="text-[10.5px] text-faint">{hint}</span>}
    </span>
  );
}

function BotDetailView() {
  return (
    <section className="flex h-full min-w-0 flex-1 flex-col overflow-hidden rounded-[22px] border border-line bg-surface">
      <header className="flex items-center justify-between gap-3 border-b border-line px-7 py-3.5">
        <div className="flex min-w-0 items-center gap-3">
          <span className="flex size-8 shrink-0 items-center justify-center rounded-lg text-muted">
            <ArrowLeft className="size-4" strokeWidth={1.9} />
          </span>
          <Avatar icon={Palette} color="#d9589a" size={42} iconClass="size-[20px]" />
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <h1 className="truncate text-[17px] font-semibold leading-6">小图</h1>
              <StatusPill kind="running" />
            </div>
            <p className="mt-0.5 flex items-center gap-1.5 text-[11.5px] text-muted">
              <span>视觉设计师</span>
              <span className="text-faint">·</span>
              <span className="flex items-center gap-1">
                <FolderKanban className="size-3 text-faint" strokeWidth={1.9} />
                演示工作区
              </span>
            </p>
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <span className="flex items-center gap-1.5 rounded-xl border border-line px-3 py-1.5 text-[12px] font-medium text-ink-soft">
            <Pencil className="size-3.5" strokeWidth={1.8} />
            编辑
          </span>
          <span title="立即执行" className="flex size-8 items-center justify-center rounded-xl border border-line text-ink-soft">
            <Play className="size-3.5" strokeWidth={1.8} />
          </span>
          <span title="更多" className="flex size-8 items-center justify-center rounded-xl border border-line text-muted">
            <Ellipsis className="size-3.5" strokeWidth={1.8} />
          </span>
          <span className="ml-1 flex items-center gap-1.5 rounded-xl bg-brand px-3.5 py-2 text-[12px] font-semibold text-white">
            <MessageSquare className="size-3.5" strokeWidth={2} />
            对话
          </span>
        </div>
      </header>

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-4">
        <div className="grid grid-cols-[minmax(0,1fr)_300px] items-start gap-5">
          <div>
            <div className="flex items-center justify-between pb-1.5">
              <h2 className="text-[13px] font-semibold">工作记录</h2>
              <span className="text-[11px] text-faint">近 7 天 12 次</span>
            </div>

            <div className="space-y-1.5">
              <article className="rounded-2xl border border-brand/25 bg-brand-soft/40 p-3">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-[11.5px]">
                    <span className="font-semibold text-ink">每日海报</span>
                    <span className="text-faint">今天 14:32</span>
                  </div>
                  <StatusPill kind="running" />
                </div>
                <p className="mt-2 text-[12.5px] leading-[22px] text-ink-soft">
                  正在生成「冬至」海报：已画出 3 张候选，正在自检版式…
                </p>
                <div className="mt-2 flex gap-2">
                  {[0, 1, 2].map((index) => (
                    <div
                      key={index}
                      className="flex h-[88px] w-[66px] items-center justify-center rounded-xl border border-brand/15"
                      style={{ background: "linear-gradient(135deg, #ffffffcc, #dfe7ff)" }}
                    >
                      <ImagePlus className="size-4 text-brand/35" strokeWidth={1.8} />
                    </div>
                  ))}
                </div>
                <div className="mt-3 flex items-center justify-between border-t border-brand/10 pt-2 text-[11px] text-faint">
                  <span>已进行 1 分 12 秒</span>
                  <span className="flex items-center gap-0.5 font-medium text-brand">
                    查看进度
                    <ChevronRight className="size-3" strokeWidth={2} />
                  </span>
                </div>
              </article>

              <article className="rounded-2xl border border-line p-3">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-[11.5px]">
                    <span className="font-semibold text-ink">每日海报</span>
                    <span className="text-faint">今天 09:02</span>
                  </div>
                  <StatusPill kind="done" />
                </div>
                <p className="mt-2 text-[12.5px] leading-[22px] text-ink-soft">
                  生成了 3 张「冬至」节气海报，已存入 视觉素材/冬至/，并附上主标题与配文。整体延续暖色手绘调性。
                </p>
                <div className="mt-2 flex gap-2">
                  <PosterSun />
                  <PosterPersimmon />
                  <PosterMoon />
                </div>
                <div className="mt-2 flex items-center justify-between border-t border-line pt-2 text-[11px] text-faint">
                  <span>用时 3 分 20 秒 · 产物 3</span>
                  <span className="flex items-center gap-0.5 font-medium text-muted">
                    查看会话
                    <ChevronRight className="size-3" strokeWidth={2} />
                  </span>
                </div>
              </article>

              <article className="rounded-2xl border border-line p-3">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-[11.5px]">
                    <span className="flex items-center gap-1.5 font-semibold text-ink">
                      <MessageSquare className="size-3 text-faint" strokeWidth={1.9} />
                      对话
                    </span>
                    <span className="text-faint">昨天 16:10</span>
                  </div>
                  <StatusPill kind="done" />
                </div>
                <p className="mt-2 text-[12.5px] leading-[22px] text-ink-soft">
                  把「新年礼盒」主图改成竖版 3:4，并补了一版深绿背景的礼盒视觉。
                </p>
                <div className="mt-2.5 flex flex-wrap gap-1.5">
                  <span className="inline-flex items-center gap-1 rounded-lg bg-canvas px-2 py-1 text-[10.5px] text-muted">
                    <ImageIcon className="size-3" strokeWidth={1.8} />
                    新年礼盒-竖版.png
                  </span>
                  <span className="inline-flex items-center gap-1 rounded-lg bg-canvas px-2 py-1 text-[10.5px] text-muted">
                    <ImageIcon className="size-3" strokeWidth={1.8} />
                    新年礼盒-深绿.png
                  </span>
                </div>
                <div className="mt-2 flex items-center justify-between border-t border-line pt-2 text-[11px] text-faint">
                  <span>用时 48 秒 · 产物 2</span>
                  <span className="flex items-center gap-0.5 font-medium text-muted">
                    查看会话
                    <ChevronRight className="size-3" strokeWidth={2} />
                  </span>
                </div>
              </article>

              <article className="rounded-2xl border border-line p-3">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-[11.5px]">
                    <span className="font-semibold text-ink">每日海报</span>
                    <span className="text-faint">昨天 09:00</span>
                  </div>
                  <StatusPill kind="failed" />
                </div>
                <p className="mt-2 text-[12.5px] leading-[22px] text-muted">
                  生图接口连续超时，已停止本次运行。下次计划：明天 09:00。
                </p>
                <div className="mt-3 flex items-center justify-end border-t border-line pt-2.5 text-[11px] text-faint">
                  <span className="flex items-center gap-0.5 font-medium text-muted">
                    查看会话
                    <ChevronRight className="size-3" strokeWidth={2} />
                  </span>
                </div>
              </article>
            </div>
          </div>

          <aside className="space-y-3">
            <section className="rounded-2xl border border-line p-3">
              <div className="flex items-center justify-between">
                <h2 className="text-[12.5px] font-semibold">日程</h2>
                <span className="text-[10.5px] text-faint">2 条</span>
              </div>
              <div className="mt-1.5 space-y-0.5">
                <RoutineRow name="每日海报" meta="每天 09:00 · 下次 明天 09:00" />
                <RoutineRow name="灵感板" meta="每周一 10:00 · 下次 周一 10:00" />
              </div>
              <span className="mt-1.5 flex w-full items-center justify-center gap-1.5 rounded-xl border border-dashed border-line-strong py-1.5 text-[11.5px] font-medium text-muted">
                <Plus className="size-3.5" strokeWidth={2} />
                添加日程
              </span>
            </section>

            <section className="rounded-2xl border border-line p-3">
              <h2 className="text-[12.5px] font-semibold">能力</h2>
              <div className="mt-2.5 grid grid-cols-2 gap-x-3 gap-y-2">
                <AbilityRow id="image" on />
                <AbilityRow id="video" on />
                <AbilityRow id="web" on />
                <AbilityRow id="skills" on hint="2 项" />
                <AbilityRow id="browser" on={false} />
                <AbilityRow id="computer" on={false} />
                <AbilityRow id="connectors" on={false} />
              </div>
            </section>

            <section className="rounded-2xl border border-line p-3">
              <h2 className="text-[12.5px] font-semibold">角色与记忆</h2>
              <p className="mt-2 text-[11.5px] leading-5 text-muted">
                把想法和文案变成海报、封面与配图；先定风格基调，一次出 3 张候选，自检版式后交付。
              </p>
              <div className="mt-3 rounded-xl bg-canvas px-3 py-2.5">
                <div className="flex items-center gap-1.5 text-[10.5px] font-semibold text-faint">
                  <Brain className="size-3" strokeWidth={1.9} />
                  工作记忆 · 自动积累
                </div>
                <ul className="mt-1.5 space-y-1 text-[11px] leading-[18px] text-ink-soft">
                  <li>· 品牌主色墨绿 #1b5c4b，偏好暖色手绘风</li>
                  <li>· 海报默认竖版 3:4，标题用衬线体</li>
                  <li>· 交付时附 2 个备选标题</li>
                </ul>
              </div>
              <div className="mt-3 flex items-center justify-between border-t border-line pt-2.5 text-[11px] text-muted">
                <span className="flex items-center gap-1.5">
                  <FolderKanban className="size-3 text-faint" strokeWidth={1.9} />
                  演示工作区
                </span>
                <span className="text-faint">模型跟随当前</span>
              </div>
            </section>
          </aside>
        </div>
      </div>
    </section>
  );
}

/* ---------- Create dialog ---------- */

const TEMPLATES = ["空白", "视觉设计师", "资讯研究员", "周报助理", "数据助理"];

const AVATAR_PRESETS: { icon: IconType; color: string; selected?: boolean }[] = [
  { icon: Palette, color: "#d9589a", selected: true },
  { icon: Camera, color: "#f08a3c" },
  { icon: BookOpen, color: "#3b82f6" },
  { icon: Briefcase, color: "#e6a23c" },
  { icon: FlaskConical, color: "#5865f2" },
  { icon: Globe, color: "#2fb8a6" },
  { icon: Bug, color: "#8b8f98" },
];

function AbilityToggle({
  id,
  on,
  hint,
  span,
}: {
  id: AbilityId;
  on: boolean;
  hint?: string;
  span?: boolean;
}) {
  const { label, icon: Icon } = ABILITY[id];
  return (
    <div
      className={cn(
        "flex items-center justify-between gap-2 rounded-xl border px-2.5 py-2",
        span && "col-span-2",
        on ? "border-brand/25 bg-brand-soft/40" : "border-line",
      )}
    >
      <span
        className={cn(
          "flex min-w-0 items-center gap-1.5 text-[12px]",
          on ? "font-medium text-ink" : "text-muted",
        )}
      >
        <Icon
          className={cn("size-3.5 shrink-0", on ? "text-brand" : "text-faint")}
          strokeWidth={1.9}
        />
        <span className="truncate">{label}</span>
        {hint && <span className="shrink-0 text-[10.5px] text-faint">{hint}</span>}
      </span>
      <Switch on={on} />
    </div>
  );
}

function CreateDialog() {
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center p-5">
      <div className="absolute inset-0 bg-black/35 backdrop-blur-[3px]" />
      <div className="relative w-full max-w-[920px] animate-scale-in">
        <div className="overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_28px_80px_-35px_rgba(15,23,42,0.5)]">
          <header className="flex items-start justify-between px-6 pb-4 pt-5">
            <div>
              <h2 className="text-[17px] font-semibold leading-6">新建机器人</h2>
              <p className="mt-1 text-[12px] text-muted">设定身份、能力与日程，交给它长期负责。</p>
            </div>
            <span className="rounded-lg p-1.5 text-muted">
              <X className="size-4" strokeWidth={1.9} />
            </span>
          </header>

          <div className="grid max-h-[min(70vh,640px)] grid-cols-2 overflow-y-auto border-y border-line">
            <div className="relative min-h-[478px] border-r border-line p-5 pb-16">
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="mr-1 text-[11px] text-faint">模板</span>
                {TEMPLATES.map((template) => (
                  <span
                    key={template}
                    className={cn(
                      "rounded-lg border px-2 py-1 text-[11px] font-medium",
                      template === "视觉设计师"
                        ? "border-brand/30 bg-brand-soft text-brand-strong"
                        : "border-line text-muted",
                    )}
                  >
                    {template}
                  </span>
                ))}
              </div>

              <div className="mt-5 flex items-center gap-3">
                <Avatar icon={Palette} color="#d9589a" size={44} iconClass="size-[21px]" />
                <div className="min-w-0 flex-1">
                  <div className="border-b border-line pb-2 text-[15px] font-semibold text-ink">
                    小图
                  </div>
                  <div className="mt-2.5 text-[12px] text-muted">视觉设计师</div>
                </div>
              </div>

              <div className="mt-4 flex items-center gap-1.5">
                {AVATAR_PRESETS.map(({ icon, color, selected }) => (
                  <span
                    key={color}
                    className={cn(
                      "flex size-7 items-center justify-center rounded-lg",
                      selected && "ring-2 ring-brand/45 ring-offset-2 ring-offset-surface",
                    )}
                    style={{ backgroundColor: `${color}1f`, color }}
                  >
                    {(() => {
                      const Icon = icon;
                      return <Icon className="size-3.5" strokeWidth={1.9} />;
                    })()}
                  </span>
                ))}
              </div>

              <div className="mt-4 space-y-0.5 text-[13px] leading-7">
                <p className="font-semibold text-ink">#角色</p>
                <p className="text-ink-soft">把想法和文案变成海报、封面与配图。</p>
                <p className="pt-1 font-semibold text-ink">#工作方式</p>
                <p className="text-ink-soft">先定风格基调，一次出 3 张候选，自检版式后交付。</p>
              </div>

              <div className="absolute inset-x-0 bottom-0 flex items-center gap-2 border-t border-dashed border-line px-5 py-3 text-[12px] text-muted">
                <span>工作区</span>
                <span className="flex min-w-0 flex-1 items-center gap-1.5 font-medium text-ink">
                  <FolderKanban className="size-3.5 text-faint" strokeWidth={1.9} />
                  演示工作区
                </span>
                <ChevronDown className="size-3.5 text-faint" />
              </div>
            </div>

            <div className="space-y-5 p-5 text-[12.5px]">
              <section>
                <h3 className="mb-2 font-semibold">特殊能力</h3>
                <div className="grid grid-cols-2 gap-1.5">
                  <AbilityToggle id="image" on />
                  <AbilityToggle id="video" on />
                  <AbilityToggle id="web" on />
                  <AbilityToggle id="browser" on={false} />
                  <AbilityToggle id="computer" on={false} />
                  <AbilityToggle id="skills" on hint="2 项" />
                  <AbilityToggle id="connectors" on={false} span />
                </div>
                <p className="mt-2 text-[11px] leading-5 text-faint">
                  开启的能力在自动运行时自动放行，其余操作仍按权限规则处理。
                </p>
              </section>

              <section>
                <h3 className="mb-2 font-semibold">自动日程</h3>
                <div className="rounded-xl border border-line p-3">
                  <div className="flex items-center justify-between gap-2">
                    <span className="min-w-0 flex-1 truncate text-[12.5px] font-medium text-ink">
                      每日海报
                    </span>
                    <span className="rounded-lg p-1 text-faint">
                      <Trash2 className="size-3.5" strokeWidth={1.8} />
                    </span>
                  </div>
                  <p className="mt-1.5 text-[12px] leading-5 text-muted">
                    结合近期节日与品牌调性，生成 3 张当日海报并附主标题。
                  </p>
                  <div className="mt-2.5 flex items-center gap-2 border-t border-line pt-2.5">
                    <span className="flex items-center gap-1 rounded-lg border border-line px-2.5 py-1.5 text-[12px] text-ink">
                      每天
                      <ChevronDown className="size-3 text-faint" />
                    </span>
                    <span className="rounded-lg border border-line px-2.5 py-1.5 text-[12px] tabular-nums text-ink">
                      09:00
                    </span>
                    <span className="ml-auto text-[10.5px] text-faint">明天 09:00 首次运行</span>
                  </div>
                </div>
                <span className="mt-2 flex w-full items-center justify-center gap-1.5 rounded-xl border border-dashed border-line-strong py-2 text-[11.5px] font-medium text-muted">
                  <Plus className="size-3.5" strokeWidth={2} />
                  添加日程
                </span>
              </section>
            </div>
          </div>

          <footer className="flex justify-end gap-2 px-6 py-4">
            <span className="rounded-xl px-4 py-2 text-[12.5px] font-medium text-muted">取消</span>
            <span className="rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white">
              创建
            </span>
          </footer>
        </div>
      </div>
    </div>
  );
}

/* ---------- Entry ---------- */

const scene = new URLSearchParams(window.location.search).get("scene") ?? "roster";

createRoot(document.getElementById("root")!).render(
  scene === "detail" ? (
    <Shell>
      <BotDetailView />
    </Shell>
  ) : scene === "create" ? (
    <Shell>
      <RosterView />
      <CreateDialog />
    </Shell>
  ) : (
    <Shell>
      <RosterView />
    </Shell>
  ),
);
