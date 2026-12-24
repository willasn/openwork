import type {
  GenerationProtocol,
  ModelCapability,
  ModelConfig,
  ModelKind,
  ModelProvider,
  ThinkingEffort,
} from "./types";

export const CONTEXT_WINDOW_OPTIONS = ["200K", "400K", "600K", "800K", "1M"] as const;
export const DEFAULT_CONTEXT_WINDOW = "200K";

export const CAPABILITY_OPTIONS: { value: ModelCapability; label: string }[] = [
  { value: "vision", label: "视觉" },
  { value: "thinking", label: "思考模式" },
];

export const PROTOCOL_OPTIONS: Record<
  "image" | "video",
  { value: GenerationProtocol; label: string }[]
> = {
  image: [
    { value: "openai_images", label: "OpenAI Images" },
    { value: "google_images", label: "Google Gemini" },
    { value: "ark_images", label: "火山方舟 Seedream" },
    { value: "dashscope_images", label: "阿里云百炼 Qwen-Image" },
  ],
  video: [
    { value: "ark_videos", label: "火山方舟 Seedance" },
    { value: "dashscope_videos", label: "阿里云百炼 万相" },
  ],
};

export const PROTOCOL_DEFAULT_BASE_URL: Record<GenerationProtocol, string> = {
  openai_images: "https://api.openai.com/v1",
  google_images: "https://generativelanguage.googleapis.com/v1beta",
  ark_images: "https://ark.cn-beijing.volces.com/api/v3",
  dashscope_images: "https://dashscope.aliyuncs.com/compatible-mode/v1",
  ark_videos: "https://ark.cn-beijing.volces.com/api/v3",
  dashscope_videos: "https://dashscope.aliyuncs.com/compatible-mode/v1",
};

export function protocolLabel(protocol: GenerationProtocol | ""): string {
  for (const options of Object.values(PROTOCOL_OPTIONS)) {
    const matched = options.find((item) => item.value === protocol);
    if (matched) return matched.label;
  }
  return "";
}

export function defaultProtocolForBaseUrl(
  baseUrl: string,
  kind: "image" | "video",
): GenerationProtocol {
  const lower = baseUrl.trim().toLowerCase();
  if (kind === "image") {
    if (lower.includes("googleapis.com")) return "google_images";
    if (lower.includes("volces.com") || lower.includes("volcengine") || lower.includes("ark.")) {
      return "ark_images";
    }
    if (lower.includes("dashscope") || lower.includes("aliyuncs.com") || lower.includes("maas.")) {
      return "dashscope_images";
    }
    return "openai_images";
  }
  if (lower.includes("volces.com") || lower.includes("volcengine") || lower.includes("ark.")) {
    return "ark_videos";
  }
  if (lower.includes("dashscope") || lower.includes("aliyuncs.com") || lower.includes("maas.")) {
    return "dashscope_videos";
  }
  return "ark_videos";
}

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
    kind: "chat",
    protocol: "",
  };
}

export function modelDisplayName(
  provider: Pick<ModelProvider, "name" | "modelIds" | "modelNames">,
  modelId: string,
): string {
  const explicit = provider.modelNames[modelId]?.trim();
  if (explicit) return explicit;
  const providerName = provider.name.trim();
  if (
    provider.modelIds.length === 1 &&
    providerName &&
    providerName !== "自定义模型"
  ) {
    return providerName;
  }
  return modelId;
}

export function providerModelLabel(
  provider: Pick<ModelProvider, "name" | "modelIds" | "modelNames">,
): string {
  const names = provider.modelIds.map((id) => modelDisplayName(provider, id));
  if (names.length <= 1) return names[0] ?? "";
  return `${names[0]} 等 ${names.length} 个模型`;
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

export function resolveModelConfig(config?: Partial<ModelConfig>, baseUrl?: string): ModelConfig {
  if (!config) return defaultModelConfig();
  const kind: ModelKind =
    config.kind === "image" || config.kind === "video" ? config.kind : "chat";
  const contextWindows = CONTEXT_WINDOW_OPTIONS.filter((option) =>
    config.contextWindows?.includes(option),
  );
  const windows = contextWindows.length > 0 ? [...contextWindows] : [...CONTEXT_WINDOW_OPTIONS];
  const defaultContextWindow = windows.find((option) => option === config.defaultContextWindow) ?? windows[0];
  let protocol: GenerationProtocol | "" = "";
  let capabilities: ModelCapability[] = [];
  let thinkingEfforts: ThinkingEffort[] = [];
  let thinkingEffort: ThinkingEffort | "" = "";
  if (kind === "chat") {
    capabilities = CAPABILITY_OPTIONS.map((option) => option.value).filter((value) =>
      config.capabilities?.includes(value),
    );
    const thinkingEnabled = capabilities.includes("thinking");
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
  } else {
    const options = PROTOCOL_OPTIONS[kind];
    const matched = options.find((option) => option.value === config.protocol);
    protocol = matched ? matched.value : defaultProtocolForBaseUrl(baseUrl ?? "", kind);
  }
  return {
    contextWindows: windows,
    defaultContextWindow,
    capabilities,
    thinkingEfforts,
    thinkingEffort,
    kind,
    protocol,
  };
}
