export type MessageMode = "goal" | "plan";

export interface MessageModeInfo {
  id: MessageMode;
  label: string;
  description: string;
  marker: string;
}

export const MESSAGE_MODES: MessageModeInfo[] = [
  { id: "goal", label: "目标", description: "锁定目标，持续执行直到达成", marker: "[mode:goal]" },
  { id: "plan", label: "计划", description: "先拆解成计划，再按计划推进", marker: "[mode:plan]" },
];

export function messageModeInfo(mode: MessageMode): MessageModeInfo {
  return MESSAGE_MODES.find((item) => item.id === mode) ?? MESSAGE_MODES[0];
}

export function appendMessageMode(content: string, mode: MessageMode | null): string {
  if (!mode) return content;
  const trimmed = content.trimEnd();
  return trimmed ? `${trimmed}\n\n${messageModeInfo(mode).marker}` : messageModeInfo(mode).marker;
}

export function splitMessageMode(content: string): { content: string; mode: MessageMode | null } {
  const trimmed = content.trimEnd();
  for (const item of MESSAGE_MODES) {
    if (trimmed.endsWith(item.marker)) {
      return { content: trimmed.slice(0, -item.marker.length).trimEnd(), mode: item.id };
    }
  }
  return { content, mode: null };
}
