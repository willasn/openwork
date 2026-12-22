import {
  Bird,
  BookOpen,
  Bot,
  Briefcase,
  Bug,
  Cake,
  Camera,
  Coffee,
  Cpu,
  Fish,
  FlaskConical,
  Folder,
  Music,
  Palette,
  Rocket,
  Wine,
} from "lucide-react";
import type { CSSProperties } from "react";

type IconComponent = typeof Folder;

export interface WorkspaceIconOption {
  id: string;
  label: string;
  icon: IconComponent;
}

export const WORKSPACE_ICONS: WorkspaceIconOption[] = [
  { id: "folder", label: "文件夹", icon: Folder },
  { id: "coffee", label: "咖啡", icon: Coffee },
  { id: "wine", label: "红酒杯", icon: Wine },
  { id: "cake", label: "蛋糕", icon: Cake },
  { id: "fish", label: "小鱼", icon: Fish },
  { id: "bird", label: "小鸟", icon: Bird },
  { id: "bot", label: "机器人", icon: Bot },
  { id: "cpu", label: "芯片", icon: Cpu },
  { id: "bug", label: "小虫", icon: Bug },
  { id: "flask", label: "烧瓶", icon: FlaskConical },
  { id: "palette", label: "调色盘", icon: Palette },
  { id: "book", label: "书本", icon: BookOpen },
  { id: "briefcase", label: "公文包", icon: Briefcase },
  { id: "rocket", label: "火箭", icon: Rocket },
  { id: "music", label: "音乐", icon: Music },
  { id: "camera", label: "相机", icon: Camera },
];

export const WORKSPACE_COLORS = [
  { value: "#1b5c4b", label: "墨绿" },
  { value: "#4e9b6f", label: "绿色" },
  { value: "#3b82f6", label: "蓝色" },
  { value: "#e6a23c", label: "琥珀" },
  { value: "#e05d4a", label: "红色" },
  { value: "#d9589a", label: "粉色" },
  { value: "#5865f2", label: "靛蓝" },
  { value: "#f2c94c", label: "黄色" },
  { value: "#f08a3c", label: "橙色" },
  { value: "#2fb8a6", label: "青色" },
  { value: "#2f8feb", label: "天蓝" },
  { value: "#8b8f98", label: "灰色" },
  { value: "#22252a", label: "炭黑" },
  { value: "#a78bfa", label: "淡紫" },
  { value: "#6bbf97", label: "薄荷" },
];

export const DEFAULT_WORKSPACE_ICON = "folder";
export const DEFAULT_WORKSPACE_COLOR = "#3b82f6";

export function resolveWorkspaceIcon(id: string | undefined | null): IconComponent {
  return WORKSPACE_ICONS.find((option) => option.id === id)?.icon ?? Folder;
}

export function WorkspaceIcon({
  icon,
  color,
  className,
  strokeWidth = 1.8,
}: {
  icon?: string | null;
  color?: string | null;
  className?: string;
  strokeWidth?: number;
}) {
  const Icon = resolveWorkspaceIcon(icon);
  const style: CSSProperties | undefined = color ? { color } : undefined;
  return <Icon className={className} strokeWidth={strokeWidth} style={style} />;
}
