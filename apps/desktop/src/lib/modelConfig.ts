import type { ModelCapability, ModelConfig, ThinkingEffort } from "./types";

export const CONTEXT_WINDOW_OPTIONS = ["200K", "400K", "600K", "800K", "1M"] as const;
export const DEFAULT_CONTEXT_WINDOW = "200K";

export const CAPABILITY_OPTIONS: { value: ModelCapability; label: string }[] = [
  { value: "vision", label: "视觉" },
  { value: "thinking", label: "思考模式" },
];

export const THINKING_EFFORT_OPTIONS: { value: ThinkingEffort; label: string }[] = [
  { value: "minimal", label: "最小" },
  { value: "low", label: "低" },
  { value: "medium", label: "中" },
  { value: "high", label: "高" },
  { value: "xhigh", label: "极高" },
  { value: "max", label: "最大" },
];

export const DEFAULT_THINKING_EFFORT: ThinkingEffort = "medium";

export function allThinkingEfforts(): ThinkingEffort[] {
  return THINKING_EFFORT_OPTIONS.map((option) => option.value);
}

export function defaultModelConfig(): ModelConfig {
  return {
    contextWindows: [...CONTEXT_WINDOW_OPTIONS],
    defaultContextWindow: DEFAULT_CONTEXT_WINDOW,
    capabilities: [],
    thinkingEfforts: [],
    thinkingEffort: "",
  };
}

export function contextWindowTokens(label: string): number {
  const match = /^(\d+(?:\.\d+)?)\s*([KM])?$/i.exec(label.trim());
  if (!match) return 200_000;
  const value = Number(match[1]);
  const unit = match[2]?.toUpperCase();
  if (unit === "M") return Math.round(value * 1_000_000);
  if (unit === "K") return Math.round(value * 1_000);
  return Math.round(value);
}

export function resolveModelConfig(config?: Partial<ModelConfig>): ModelConfig {
  if (!config) return defaultModelConfig();
  const contextWindows = CONTEXT_WINDOW_OPTIONS.filter((option) =>
    config.contextWindows?.includes(option),
  );
  const windows = contextWindows.length > 0 ? [...contextWindows] : [...CONTEXT_WINDOW_OPTIONS];
  const defaultContextWindow = windows.find((option) => option === config.defaultContextWindow) ?? windows[0];
  const capabilities = CAPABILITY_OPTIONS.map((option) => option.value).filter((value) =>
    config.capabilities?.includes(value),
  );
  const thinkingEnabled = capabilities.includes("thinking");
  let thinkingEfforts: ThinkingEffort[] = [];
  let thinkingEffort: ThinkingEffort | "" = "";
  if (thinkingEnabled) {
    const selected = allThinkingEfforts().filter((value) =>
      config.thinkingEfforts?.includes(value),
    );
    thinkingEfforts = selected.length > 0 ? selected : allThinkingEfforts();
    thinkingEffort =
      thinkingEfforts.find((value) => value === config.thinkingEffort) ??
      thinkingEfforts.find((value) => value === DEFAULT_THINKING_EFFORT) ??
      thinkingEfforts[0];
  }
  return { contextWindows: windows, defaultContextWindow, capabilities, thinkingEfforts, thinkingEffort };
}
