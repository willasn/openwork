import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Brain,
  ChevronDown,
  Eye,
  EyeOff,
  Loader2,
  MessageCircleQuestion,
  Plus,
  RefreshCw,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import {
  CAPABILITY_OPTIONS,
  CONTEXT_WINDOW_OPTIONS,
  DEFAULT_THINKING_EFFORT,
  THINKING_EFFORT_OPTIONS,
  allThinkingEfforts,
  contextWindowTokens,
  defaultModelConfig,
  resolveModelConfig,
} from "../lib/modelConfig";
import type {
  ApiType,
  CatalogModel,
  CatalogProvider,
  ModelCapability,
  ModelConfig,
  ModelProvider,
  ThinkingEffort,
} from "../lib/types";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";
import { Select } from "./Select";

const API_TYPES: { value: ApiType; label: string; placeholder: string; hint: string }[] = [
  {
    value: "chat_completions",
    label: "Chat Completions API",
    placeholder: "https://api.example.com/v1",
    hint: "兼容 OpenAI /chat/completions 的服务",
  },
  {
    value: "responses",
    label: "Responses API",
    placeholder: "https://api.openai.com/v1",
    hint: "OpenAI Responses API（/responses）",
  },
  {
    value: "anthropic_messages",
    label: "Anthropic Messages API",
    placeholder: "https://api.anthropic.com",
    hint: "Claude Messages API（/v1/messages）",
  },
];

const CUSTOM_PROVIDER_ID = "custom";
const CUSTOM_PROVIDER_LABEL = "自定义模型";
const FETCH_DEBOUNCE_MS = 500;

// Google 的原生接口不在 models.dev 的兼容协议目录里，单独保留一个入口。
const EXTRA_PROVIDERS: CatalogProvider[] = [
  {
    id: "google-gemini",
    name: "Google Gemini",
    apiType: "chat_completions",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta",
    models: [],
  },
];

const PROVIDER_ALIASES: Record<string, string> = {
  openai: "chatgpt gpt",
  anthropic: "claude",
  xai: "grok",
  "google-gemini": "谷歌 gemini",
  openrouter: "模型路由",
  deepseek: "深度求索",
  moonshotai: "kimi 月之暗面",
  "moonshotai-cn": "kimi 月之暗面",
  "kimi-code-plan-cn": "kimi 会员 月之暗面",
  "kimi-code-plan-global": "kimi 会员 月之暗面",
  zhipuai: "智谱 glm",
  "zhipuai-coding-plan": "智谱 glm",
  zai: "智谱 glm",
  "zai-coding-plan": "智谱 glm",
  minimax: "海螺",
  "minimax-cn": "海螺",
  "minimax-coding-plan": "海螺",
  "minimax-cn-coding-plan": "海螺",
  volcengine: "火山方舟 豆包 字节",
  "volcengine-coding-plan": "火山方舟 豆包 字节",
  "alibaba-cn": "阿里云百炼 通义千问",
  alibaba: "阿里云百炼 通义千问",
  "alibaba-coding-plan-cn": "阿里云百炼 通义千问",
  "alibaba-token-plan-cn": "阿里云百炼 通义千问",
  "alibaba-coding-plan": "阿里云百炼 通义千问",
  "alibaba-token-plan": "阿里云百炼 通义千问",
  "tencent-coding-plan": "腾讯云",
  "tencent-token-plan": "腾讯云",
  "tencent-token-plan-intl": "腾讯云",
  siliconflow: "硅基流动",
  "siliconflow-cn": "硅基流动",
  stepfun: "阶跃星辰",
  "stepfun-step-plan": "阶跃星辰",
  xiaomi: "小米 mimo",
  "xiaomi-token-plan-cn": "小米 mimo",
  opencode: "opencode",
  "opencode-go": "opencode go",
};

function normalizeUrl(value?: string): string {
  return (value ?? "").trim().replace(/\/+$/, "");
}

function catalogModelConfig(model: CatalogModel): ModelConfig {
  const config = defaultModelConfig();
  if (model.vision) config.capabilities.push("vision");
  if (model.reasoning) {
    config.capabilities.push("thinking");
    const efforts = THINKING_EFFORT_OPTIONS.map((option) => option.value).filter((value) =>
      model.efforts.includes(value),
    );
    config.thinkingEfforts = efforts.length > 0 ? efforts : allThinkingEfforts();
    config.thinkingEffort = config.thinkingEfforts.includes(DEFAULT_THINKING_EFFORT)
      ? DEFAULT_THINKING_EFFORT
      : config.thinkingEfforts.includes("high")
        ? "high"
        : config.thinkingEfforts[0];
  }
  const windows = CONTEXT_WINDOW_OPTIONS.filter(
    (option) => contextWindowTokens(option) <= model.context,
  );
  if (windows.length > 0) {
    config.contextWindows = [...windows];
    config.defaultContextWindow = windows[0];
  }
  return config;
}

const INPUT_CLASS =
  "h-11 w-full rounded-xl border border-line bg-surface text-[13.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8";

function isValidHttpUrl(value: string): boolean {
  try {
    const parsed = new URL(value);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

export function AddModelDialog({
  onClose,
  provider,
}: {
  onClose: () => void;
  provider?: ModelProvider;
}) {
  const saveModelProvider = useAppStore((state) => state.saveModelProvider);
  const isEdit = Boolean(provider);
  const initialModels = provider?.modelIds ?? [];

  const [catalog, setCatalog] = useState<CatalogProvider[]>([]);
  const [catalogLoaded, setCatalogLoaded] = useState(false);
  const [providerId, setProviderId] = useState(CUSTOM_PROVIDER_ID);
  const [providerPickerOpen, setProviderPickerOpen] = useState(false);
  const [providerFilter, setProviderFilter] = useState("");
  const [apiType, setApiType] = useState<ApiType>(provider?.apiType ?? "chat_completions");
  const [baseUrl, setBaseUrl] = useState(provider?.baseUrl ?? "");
  const [apiKey, setApiKey] = useState("");
  const [showKey, setShowKey] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);

  const [fetchStatus, setFetchStatus] = useState<"idle" | "loading" | "done" | "error">("idle");
  const [fetched, setFetched] = useState<string[]>([]);
  const [fetchError, setFetchError] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [pickerOpen, setPickerOpen] = useState(false);
  const [selected, setSelected] = useState<string[]>(() => [...initialModels]);
  const [manualIds, setManualIds] = useState<string[]>(() => [...initialModels]);
  const [manualInput, setManualInput] = useState("");
  const [displayNames, setDisplayNames] = useState<Record<string, string>>(() => {
    const names: Record<string, string> = {};
    for (const modelId of initialModels) {
      names[modelId] = provider?.modelNames[modelId]?.trim() || modelId;
    }
    return names;
  });
  const [modelConfigs, setModelConfigs] = useState<Record<string, ModelConfig>>(() => {
    const configs: Record<string, ModelConfig> = {};
    for (const modelId of initialModels) {
      configs[modelId] = resolveModelConfig(provider?.modelConfigs[modelId], provider?.baseUrl);
    }
    return configs;
  });
  const [saving, setSaving] = useState(false);
  const manualRef = useRef<HTMLInputElement>(null);
  const pickerRef = useRef<HTMLDivElement>(null);
  const pickerPanelRef = useRef<HTMLDivElement>(null);
  const manualIdsRef = useRef<string[]>([...initialModels]);
  const requestRef = useRef(0);
  const providerPickerRef = useRef<HTMLDivElement>(null);
  const initialMatchRef = useRef(false);

  const catalogProvider = useMemo(
    () => catalog.find((item) => item.id === providerId),
    [catalog, providerId],
  );
  const usingCatalog =
    Boolean(catalogProvider) &&
    normalizeUrl(baseUrl) === normalizeUrl(catalogProvider?.baseUrl) &&
    apiType === catalogProvider?.apiType;

  const apiMeta = API_TYPES.find((item) => item.value === apiType) ?? API_TYPES[0];

  useEffect(() => {
    let cancelled = false;
    api
      .getModelCatalog()
      .then((list) => {
        if (!cancelled) {
          setCatalog(
            [...list, ...EXTRA_PROVIDERS].sort((a, b) => a.name.localeCompare(b.name, "en")),
          );
        }
      })
      .catch(() => {
        // Catalog is optional; the dialog still works as a custom endpoint.
      })
      .finally(() => {
        if (!cancelled) setCatalogLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!catalogLoaded || initialMatchRef.current) return;
    initialMatchRef.current = true;
    const target = normalizeUrl(provider?.baseUrl);
    if (!target) return;
    const matched = catalog.find((item) => normalizeUrl(item.baseUrl) === target);
    if (!matched) return;
    setProviderId(matched.id);
    const catalogIds = new Set(matched.models.map((model) => model.id));
    const manual = initialModels.filter((modelId) => !catalogIds.has(modelId));
    manualIdsRef.current = manual;
    setManualIds(manual);
  }, [catalogLoaded, catalog, provider?.baseUrl, initialModels]);

  const loadModels = useCallback(
    async (url: string, type: ApiType, key: string) => {
      const requestId = ++requestRef.current;
      setFetchStatus("loading");
      setFetchError(null);
      try {
        const list = await api.fetchProviderModels({
          apiType: type,
          baseUrl: url,
          apiKey: key || undefined,
          providerId: provider?.id,
        });
        if (requestRef.current !== requestId) return;
        setFetched(list);
        setSelected((prev) => {
          const next = prev.filter(
            (id) => manualIdsRef.current.includes(id) || list.includes(id),
          );
          return next.length === prev.length ? prev : next;
        });
        setFetchStatus("done");
      } catch (caught) {
        if (requestRef.current !== requestId) return;
        setFetched([]);
        setFetchError(errorMessage(caught));
        setFetchStatus("error");
      }
    },
    [provider?.id],
  );

  useEffect(() => {
    const url = baseUrl.trim();
    requestRef.current += 1;
    setPickerOpen(false);
    if (!catalogLoaded) return;
    if (usingCatalog) {
      setFetched([]);
      setFetchError(null);
      setFetchStatus("idle");
      return;
    }
    if (!isValidHttpUrl(url)) {
      setFetched([]);
      setFetchError(null);
      setFetchStatus("idle");
      return;
    }
    setFetchStatus("loading");
    setFetchError(null);
    const timer = window.setTimeout(() => {
      void loadModels(url, apiType, apiKey.trim());
    }, FETCH_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [baseUrl, apiType, apiKey, usingCatalog, catalogLoaded, loadModels]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (providerPickerOpen) {
        setProviderPickerOpen(false);
        return;
      }
      if (pickerOpen) {
        setPickerOpen(false);
        return;
      }
      if (!saving) onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose, saving, pickerOpen, providerPickerOpen]);

  useEffect(() => {
    if (!pickerOpen) return;
    pickerPanelRef.current?.scrollIntoView({ block: "nearest" });
    const onMouseDown = (event: MouseEvent) => {
      if (!pickerRef.current?.contains(event.target as Node)) setPickerOpen(false);
    };
    document.addEventListener("mousedown", onMouseDown);
    return () => document.removeEventListener("mousedown", onMouseDown);
  }, [pickerOpen]);

  useEffect(() => {
    if (!providerPickerOpen) return;
    const onMouseDown = (event: MouseEvent) => {
      if (!providerPickerRef.current?.contains(event.target as Node)) {
        setProviderPickerOpen(false);
      }
    };
    document.addEventListener("mousedown", onMouseDown);
    return () => document.removeEventListener("mousedown", onMouseDown);
  }, [providerPickerOpen]);

  const visibleProviders = useMemo(() => {
    const q = providerFilter.trim().toLowerCase();
    if (!q) return catalog;
    return catalog.filter(
      (item) =>
        item.name.toLowerCase().includes(q) ||
        item.id.toLowerCase().includes(q) ||
        item.baseUrl.toLowerCase().includes(q) ||
        (PROVIDER_ALIASES[item.id] ?? "").includes(q),
    );
  }, [catalog, providerFilter]);
  const showCustomOption =
    !providerFilter.trim() || CUSTOM_PROVIDER_LABEL.includes(providerFilter.trim());

  const availableModels = useMemo(() => {
    if (usingCatalog && catalogProvider) {
      return catalogProvider.models.map((model) => ({ id: model.id, name: model.name }));
    }
    return fetched.map((id) => ({ id, name: id }));
  }, [usingCatalog, catalogProvider, fetched]);

  const modelStatus = usingCatalog
    ? availableModels.length > 0
      ? "done"
      : "empty"
    : fetchStatus;

  const visibleModels = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return availableModels;
    return availableModels.filter(
      (model) =>
        model.id.toLowerCase().includes(q) || model.name.toLowerCase().includes(q),
    );
  }, [availableModels, filter]);

  const selectedAvailable = useMemo(
    () => availableModels.filter((model) => selected.includes(model.id)),
    [availableModels, selected],
  );

  const pickerLabel =
    selectedAvailable.length === 0
      ? "选择 Model ID"
      : selectedAvailable.length === 1
        ? selectedAvailable[0].id
        : `${selectedAvailable[0].id} 等 ${selectedAvailable.length} 个`;

  const selectedProviderLabel = catalogProvider?.name ?? CUSTOM_PROVIDER_LABEL;

  const changeProvider = (nextId: string) => {
    if (nextId === providerId) return;
    setProviderId(nextId);
    setProviderPickerOpen(false);
    setProviderFilter("");
    setFormError(null);
    setFilter("");
    setPickerOpen(false);
    setFetched([]);
    setFetchError(null);
    setFetchStatus("idle");
    setSelected([]);
    setManualInput("");
    manualIdsRef.current = [];
    setManualIds([]);
    setDisplayNames({});
    setModelConfigs({});
    const next = catalog.find((item) => item.id === nextId);
    if (next) {
      setApiType(next.apiType);
      setBaseUrl(next.baseUrl);
    } else {
      setBaseUrl("");
    }
  };

  const modelConfigFor = (modelId: string): ModelConfig => {
    const model =
      usingCatalog && catalogProvider
        ? catalogProvider.models.find((item) => item.id === modelId)
        : undefined;
    return model ? catalogModelConfig(model) : defaultModelConfig();
  };

  const modelDisplayNameFor = (modelId: string): string => {
    const model =
      usingCatalog && catalogProvider
        ? catalogProvider.models.find((item) => item.id === modelId)
        : undefined;
    return model?.name ?? modelId;
  };

  const toggleModel = (modelId: string) => {
    setFormError(null);
    setSelected((prev) =>
      prev.includes(modelId) ? prev.filter((item) => item !== modelId) : [...prev, modelId],
    );
    if (!selected.includes(modelId)) {
      setDisplayNames((prev) => ({
        ...prev,
        [modelId]: prev[modelId] ?? modelDisplayNameFor(modelId),
      }));
      setModelConfigs((prev) =>
        prev[modelId] ? prev : { ...prev, [modelId]: modelConfigFor(modelId) },
      );
    }
  };

  const addManualModel = () => {
    const value = manualInput.trim();
    if (!value) return;
    setFormError(null);
    if (!manualIdsRef.current.includes(value)) {
      const next = [...manualIdsRef.current, value];
      manualIdsRef.current = next;
      setManualIds(next);
    }
    setSelected((prev) => (prev.includes(value) ? prev : [...prev, value]));
    setDisplayNames((prev) => ({ ...prev, [value]: prev[value] ?? value }));
    setModelConfigs((prev) =>
      prev[value] ? prev : { ...prev, [value]: modelConfigFor(value) },
    );
    setManualInput("");
    manualRef.current?.focus();
  };

  const removeManualModel = (modelId: string) => {
    const next = manualIdsRef.current.filter((item) => item !== modelId);
    manualIdsRef.current = next;
    setManualIds(next);
    setSelected((prev) => prev.filter((item) => item !== modelId));
  };

  const setDisplayName = (modelId: string, name: string) => {
    setFormError(null);
    setDisplayNames((prev) => ({ ...prev, [modelId]: name }));
  };

  const toggleContextWindow = (modelId: string, option: string) => {
    setModelConfigs((prev) => {
      const current = resolveModelConfig(prev[modelId]);
      const windows: string[] = CONTEXT_WINDOW_OPTIONS.filter((item) =>
        item === option
          ? !current.contextWindows.includes(item)
          : current.contextWindows.includes(item),
      );
      if (windows.length === 0) return prev;
      const defaultContextWindow = windows.includes(current.defaultContextWindow)
        ? current.defaultContextWindow
        : windows[0];
      return {
        ...prev,
        [modelId]: { ...current, contextWindows: windows, defaultContextWindow },
      };
    });
  };

  const setDefaultContextWindow = (modelId: string, option: string) => {
    setModelConfigs((prev) => {
      const current = resolveModelConfig(prev[modelId]);
      if (!current.contextWindows.includes(option)) return prev;
      return { ...prev, [modelId]: { ...current, defaultContextWindow: option } };
    });
  };

  const toggleCapability = (modelId: string, capability: ModelCapability) => {
    setModelConfigs((prev) => {
      const current = resolveModelConfig(prev[modelId]);
      const active = current.capabilities.includes(capability);
      const capabilities = active
        ? current.capabilities.filter((item) => item !== capability)
        : [...current.capabilities, capability];
      if (capability !== "thinking") {
        return { ...prev, [modelId]: { ...current, capabilities } };
      }
      if (active) {
        return {
          ...prev,
          [modelId]: { ...current, capabilities, thinkingEfforts: [], thinkingEffort: "" },
        };
      }
      const thinkingEfforts = allThinkingEfforts();
      return {
        ...prev,
        [modelId]: {
          ...current,
          capabilities,
          thinkingEfforts,
          thinkingEffort: thinkingEfforts.includes(DEFAULT_THINKING_EFFORT)
            ? DEFAULT_THINKING_EFFORT
            : thinkingEfforts[0],
        },
      };
    });
  };

  const toggleThinkingEffort = (modelId: string, effort: ThinkingEffort) => {
    setModelConfigs((prev) => {
      const current = resolveModelConfig(prev[modelId]);
      if (!current.capabilities.includes("thinking")) return prev;
      const efforts = THINKING_EFFORT_OPTIONS.map((option) => option.value).filter((value) =>
        value === effort
          ? !current.thinkingEfforts.includes(value)
          : current.thinkingEfforts.includes(value),
      );
      if (efforts.length === 0) return prev;
      const keep =
        current.thinkingEffort !== "" && efforts.includes(current.thinkingEffort);
      const thinkingEffort: ThinkingEffort = keep
        ? (current.thinkingEffort as ThinkingEffort)
        : efforts.includes(DEFAULT_THINKING_EFFORT)
          ? DEFAULT_THINKING_EFFORT
          : efforts[0];
      return { ...prev, [modelId]: { ...current, thinkingEfforts: efforts, thinkingEffort } };
    });
  };

  const save = async () => {
    const url = baseUrl.trim();
    if (!url) {
      setFormError("请填写接口地址（Base URL）");
      return;
    }
    if (!isValidHttpUrl(url)) {
      setFormError("Base URL 需要以 http:// 或 https:// 开头");
      return;
    }
    const modelIds = [...selected];
    if (selectedAvailable.length === 0) {
      const pending = manualInput.trim();
      if (pending && !modelIds.includes(pending)) modelIds.push(pending);
    }
    if (modelIds.length === 0) {
      setFormError("请至少选择一个 Model ID");
      return;
    }
    const modelNames: Record<string, string> = {};
    const modelConfigsForSave: Record<string, ModelConfig> = {};
    for (const modelId of modelIds) {
      const name = (displayNames[modelId] ?? modelId).trim();
      if (name && name !== modelId) modelNames[modelId] = name;
      modelConfigsForSave[modelId] = resolveModelConfig(modelConfigs[modelId], url);
    }
    const keepExistingName =
      isEdit && provider && url === normalizeUrl(provider.baseUrl);
    const name = keepExistingName
      ? provider.name
      : (catalogProvider?.name ?? CUSTOM_PROVIDER_LABEL);
    setFormError(null);
    setSaving(true);
    try {
      await api.verifyModelProvider({
        apiType,
        baseUrl: url,
        apiKey: apiKey.trim() || undefined,
        modelIds,
        providerId: provider?.id,
        modelConfigs: modelConfigsForSave,
      });
      await saveModelProvider({
        id: provider?.id,
        name,
        apiType,
        baseUrl: url,
        apiKey: apiKey.trim() || undefined,
        modelIds,
        modelNames,
        modelConfigs: modelConfigsForSave,
      });
      onClose();
    } catch (caught) {
      setFormError(errorMessage(caught));
      setSaving(false);
    }
  };

  return (
    <Modal
      onClose={() => {
        if (!saving) onClose();
      }}
      className="max-w-[600px]"
    >
      <div className="flex max-h-[min(760px,calc(100vh_-_48px))] flex-col overflow-hidden rounded-[24px] border border-line bg-canvas shadow-[0_32px_90px_-36px_rgba(15,23,42,0.6)]">
        <header className="flex shrink-0 items-center justify-between px-5 pb-3 pt-4">
          <h2 className="text-[16px] font-semibold tracking-[-0.01em] text-ink">
            {isEdit ? "编辑模型" : "添加模型"}
          </h2>
          <div className="flex items-center gap-1">
            <button
              type="button"
              title="填写接口信息后自动获取该服务支持的 Model ID 列表"
              aria-label="添加模型说明"
              className="flex size-8 items-center justify-center rounded-lg text-muted transition hover:bg-surface/70 hover:text-ink"
            >
              <MessageCircleQuestion className="size-4" strokeWidth={1.8} />
            </button>
            <button
              type="button"
              onClick={() => {
                if (!saving) onClose();
              }}
              disabled={saving}
              aria-label={isEdit ? "关闭编辑模型" : "关闭添加模型"}
              className="flex size-8 items-center justify-center rounded-lg text-muted transition hover:bg-surface/70 hover:text-ink disabled:opacity-50"
            >
              <X className="size-4" strokeWidth={1.9} />
            </button>
          </div>
        </header>

        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-4 pb-4">
          <div className="rounded-[18px] bg-surface p-5 shadow-[0_1px_2px_rgba(15,23,42,0.04)] ring-1 ring-black/[0.04]">
            <div className="space-y-4">
              <div>
                <label
                  htmlFor="add-model-provider"
                  className="mb-2 block text-[13px] font-semibold text-ink"
                >
                  供应商
                </label>
                <div ref={providerPickerRef} className="relative">
                  <button
                    id="add-model-provider"
                    type="button"
                    role="combobox"
                    aria-label="供应商"
                    aria-haspopup="listbox"
                    aria-expanded={providerPickerOpen}
                    onClick={() => setProviderPickerOpen((prev) => !prev)}
                    className={cn(
                      "flex h-11 w-full cursor-pointer items-center justify-between gap-2 rounded-xl border border-line bg-surface px-3.5 text-left outline-none transition focus-visible:border-brand/40 focus-visible:ring-4 focus-visible:ring-brand/8",
                      providerPickerOpen && "border-brand/40 ring-4 ring-brand/8",
                    )}
                  >
                    <span className="min-w-0 truncate text-[13px] text-ink">
                      {selectedProviderLabel}
                    </span>
                    <ChevronDown
                      className={cn(
                        "size-4 shrink-0 text-muted transition-transform duration-150",
                        providerPickerOpen && "rotate-180",
                      )}
                      strokeWidth={1.9}
                    />
                  </button>

                  {providerPickerOpen && (
                    <div className="mt-2 rounded-xl border border-line/80 bg-surface p-1.5">
                      <div className="relative mb-1.5">
                        <Search className="pointer-events-none absolute left-3 top-1/2 size-3.5 -translate-y-1/2 text-faint" />
                        <input
                          autoFocus
                          value={providerFilter}
                          onChange={(event) => setProviderFilter(event.target.value)}
                          placeholder="搜索供应商…"
                          aria-label="搜索供应商"
                          className="h-9 w-full rounded-xl border border-line bg-panel/50 pl-8 pr-3 text-[12.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:bg-surface focus:ring-4 focus:ring-brand/8"
                        />
                      </div>
                      <div
                        role="listbox"
                        aria-label="供应商列表"
                        className="scroll-thin max-h-[240px] space-y-0.5 overflow-y-auto p-0.5"
                      >
                        {showCustomOption && (
                          <button
                            type="button"
                            role="option"
                            aria-selected={providerId === CUSTOM_PROVIDER_ID}
                            onClick={() => changeProvider(CUSTOM_PROVIDER_ID)}
                            className={cn(
                              "flex w-full items-center rounded-lg px-2.5 py-2 text-left text-[13px] transition",
                              providerId === CUSTOM_PROVIDER_ID
                                ? "bg-brand-soft/70 font-medium text-brand"
                                : "text-ink hover:bg-canvas/80",
                            )}
                          >
                            {CUSTOM_PROVIDER_LABEL}
                          </button>
                        )}
                        {visibleProviders.map((item) => (
                          <button
                            key={item.id}
                            type="button"
                            role="option"
                            aria-selected={providerId === item.id}
                            onClick={() => changeProvider(item.id)}
                            className={cn(
                              "flex w-full items-center rounded-lg px-2.5 py-2 text-left text-[13px] transition",
                              providerId === item.id
                                ? "bg-brand-soft/70 font-medium text-brand"
                                : "text-ink hover:bg-canvas/80",
                            )}
                          >
                            <span className="min-w-0 truncate">{item.name}</span>
                          </button>
                        ))}
                        {!showCustomOption && visibleProviders.length === 0 && (
                          <div className="px-2 py-3 text-center text-[12px] text-faint">
                            没有匹配的供应商
                          </div>
                        )}
                      </div>
                    </div>
                  )}
                </div>
              </div>

              <div>
                <label
                  htmlFor="add-model-api-type"
                  className="mb-2 block text-[13px] font-semibold text-ink"
                >
                  API 类型
                </label>
                <Select
                  id="add-model-api-type"
                  value={apiType}
                  options={API_TYPES.map((item) => ({ value: item.value, label: item.label }))}
                  onChange={setApiType}
                />
              </div>

              <div>
                <label
                  htmlFor="add-model-base-url"
                  className="mb-2 block text-[13px] font-semibold text-ink"
                >
                  接口地址（Base URL）
                </label>
                <input
                  id="add-model-base-url"
                  value={baseUrl}
                  onChange={(event) => setBaseUrl(event.target.value)}
                  placeholder={apiMeta.placeholder}
                  spellCheck={false}
                  autoCapitalize="off"
                  className={`${INPUT_CLASS} px-3.5 font-mono text-[12.5px]`}
                />
                <p className="mt-1.5 text-[11.5px] leading-[1.6] text-muted">
                  {apiMeta.hint}
                </p>
              </div>

              <div>
                <label
                  htmlFor="add-model-api-key"
                  className="mb-2 block text-[13px] font-semibold text-ink"
                >
                  API Key
                </label>
                <div className="relative">
                  <input
                    id="add-model-api-key"
                    type={showKey ? "text" : "password"}
                    value={apiKey}
                    onChange={(event) => setApiKey(event.target.value)}
                    autoComplete="off"
                    spellCheck={false}
                    placeholder={
                      isEdit && provider?.hasApiKey
                        ? "留空则保留现有 API Key"
                        : "请输入 API Key"
                    }
                    className={`${INPUT_CLASS} px-3.5 pr-11 font-mono text-[12.5px] placeholder:font-sans`}
                  />
                  <button
                    type="button"
                    onClick={() => setShowKey((prev) => !prev)}
                    aria-label={showKey ? "隐藏 API Key" : "显示 API Key"}
                    className="absolute right-2.5 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
                  >
                    {showKey ? (
                      <EyeOff className="size-4" strokeWidth={1.8} />
                    ) : (
                      <Eye className="size-4" strokeWidth={1.8} />
                    )}
                  </button>
                </div>
                <p className="mt-1.5 text-[11.5px] leading-[1.6] text-muted">
                  API Key 仅保存在本机数据库；本地模型可留空。
                </p>
              </div>

              <div>
                <div className="mb-2 flex items-center justify-between gap-2">
                  <span className="text-[13px] font-semibold text-ink">可用 Model ID</span>
                </div>

                {modelStatus === "idle" ? (
                  <div className="rounded-xl border border-line/80 bg-panel/60 px-3.5 py-3 text-[12px] text-muted">
                    填写接口地址后自动获取可用模型
                  </div>
                ) : modelStatus === "loading" ? (
                  <div className="flex items-center gap-2 rounded-xl border border-line/80 bg-panel/60 px-3.5 py-3 text-[12.5px] text-muted">
                    <Loader2 className="size-4 animate-spin" strokeWidth={2} />
                    正在获取模型列表…
                  </div>
                ) : modelStatus === "error" && fetchError ? (
                  <div className="rounded-xl border border-amber/20 bg-amber-soft/60 px-3.5 py-3">
                    <div className="text-[12px] leading-[1.6] text-ink-soft">
                      无法自动获取模型列表：{fetchError}
                    </div>
                    <div className="mt-2 flex items-center gap-2">
                      <button
                        type="button"
                        onClick={() => void loadModels(baseUrl.trim(), apiType, apiKey.trim())}
                        className="inline-flex items-center gap-1 rounded-lg border border-line bg-surface px-2.5 py-1 text-[11.5px] font-medium text-ink-soft transition hover:bg-canvas"
                      >
                        <RefreshCw className="size-3" strokeWidth={2} />
                        重试
                      </button>
                      <span className="text-[11px] text-muted">也可以手动填写下方 Model ID</span>
                    </div>
                  </div>
                ) : availableModels.length === 0 ? (
                  <div className="rounded-xl border border-line/80 bg-panel/60 px-3.5 py-3 text-[12px] text-muted">
                    暂无可用模型，请在下方手动添加 Model ID。
                  </div>
                ) : (
                  <div ref={pickerRef}>
                    <button
                      type="button"
                      aria-haspopup="listbox"
                      aria-expanded={pickerOpen}
                      onClick={() => setPickerOpen((prev) => !prev)}
                      className={cn(
                        "flex h-11 w-full cursor-pointer items-center justify-between gap-2 rounded-xl border border-line bg-surface px-3.5 text-left outline-none transition focus-visible:border-brand/40 focus-visible:ring-4 focus-visible:ring-brand/8",
                        pickerOpen && "border-brand/40 ring-4 ring-brand/8",
                      )}
                    >
                      <span
                        className={cn(
                          "min-w-0 truncate",
                          selectedAvailable.length === 0
                            ? "text-[13px] text-muted"
                            : "font-mono text-[12.5px] text-ink",
                        )}
                      >
                        {pickerLabel}
                      </span>
                      <ChevronDown
                        className={cn(
                          "size-4 shrink-0 text-muted transition-transform duration-150",
                          pickerOpen && "rotate-180",
                        )}
                        strokeWidth={1.9}
                      />
                    </button>

                    {pickerOpen && (
                      <div
                        ref={pickerPanelRef}
                        className="mt-2 rounded-xl border border-line/80 bg-surface p-1.5"
                      >
                        {availableModels.length > 6 && (
                          <div className="relative mb-1.5">
                            <Search className="pointer-events-none absolute left-3 top-1/2 size-3.5 -translate-y-1/2 text-faint" />
                            <input
                              value={filter}
                              onChange={(event) => setFilter(event.target.value)}
                              placeholder="搜索 Model ID…"
                              aria-label="搜索 Model ID"
                              className="h-9 w-full rounded-xl border border-line bg-panel/50 pl-8 pr-3 text-[12.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:bg-surface focus:ring-4 focus:ring-brand/8"
                            />
                          </div>
                        )}
                        <div className="scroll-thin max-h-[200px] space-y-1 overflow-y-auto p-0.5">
                          {visibleModels.length === 0 ? (
                            <div className="px-2 py-3 text-center text-[12px] text-faint">
                              没有匹配的 Model ID
                            </div>
                          ) : (
                            visibleModels.map((model) => {
                              const checked = selected.includes(model.id);
                              return (
                                <label
                                  key={model.id}
                                  className={cn(
                                    "flex cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-2 transition",
                                    checked ? "bg-brand-soft/70" : "hover:bg-canvas/80",
                                  )}
                                >
                                  <input
                                    type="checkbox"
                                    checked={checked}
                                    onChange={() => toggleModel(model.id)}
                                    className="size-3.5 shrink-0 accent-brand"
                                  />
                                  <span className="min-w-0 flex-1 truncate font-mono text-[12.5px] text-ink">
                                    {model.id}
                                  </span>
                                  {model.name !== model.id && (
                                    <span className="max-w-[45%] shrink-0 truncate text-[11.5px] text-muted">
                                      {model.name}
                                    </span>
                                  )}
                                </label>
                              );
                            })
                          )}
                        </div>
                        <div className="mt-1.5 flex justify-end border-t border-line/70 px-1 pt-1.5">
                          <button
                            type="button"
                            onClick={() => setPickerOpen(false)}
                            className="rounded-lg bg-canvas px-2.5 py-1 text-[11.5px] font-medium text-ink-soft transition hover:bg-rail-strong hover:text-ink"
                          >
                            完成
                          </button>
                        </div>
                      </div>
                    )}
                  </div>
                )}
              </div>

              {selectedAvailable.length === 0 && (
                <div>
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <label
                      htmlFor="add-model-manual-id"
                      className="text-[13px] font-semibold text-ink"
                    >
                      Model ID
                    </label>
                    <button
                      type="button"
                      onClick={() => manualRef.current?.focus()}
                      className="inline-flex items-center gap-1 text-[12px] font-medium text-ink-soft transition hover:text-ink"
                    >
                      <Plus className="size-3.5" strokeWidth={2} />
                      添加 Model ID
                    </button>
                  </div>
                  <div className="flex items-center gap-2">
                    <input
                      id="add-model-manual-id"
                      ref={manualRef}
                      value={manualInput}
                      onChange={(event) => setManualInput(event.target.value)}
                      onKeyDown={(event) => {
                        if (event.key === "Enter") {
                          event.preventDefault();
                          addManualModel();
                        }
                      }}
                      spellCheck={false}
                      autoCapitalize="off"
                      placeholder="例如 qwen3.8-max"
                      className={`${INPUT_CLASS} min-w-0 flex-1 px-3.5 font-mono text-[12.5px]`}
                    />
                    <button
                      type="button"
                      onClick={addManualModel}
                      disabled={!manualInput.trim()}
                      className="h-11 shrink-0 rounded-xl border border-line bg-surface px-3.5 text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-45"
                    >
                      添加
                    </button>
                  </div>
                </div>
              )}

              {selected.length > 0 && (
                <div>
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <span className="text-[13px] font-semibold text-ink">模型显示名称</span>
                    <span className="text-[11.5px] text-faint">留空则显示 Model ID</span>
                  </div>
                  <div className="space-y-2">
                    {selected.map((modelId) => {
                      const config = resolveModelConfig(modelConfigs[modelId], baseUrl);
                      const thinkingEnabled = config.capabilities.includes("thinking");
                      return (
                        <div
                          key={modelId}
                          className="rounded-xl border border-line/80 bg-panel/50 px-3 py-2.5"
                        >
                          <div className="mb-1.5 flex items-center justify-between gap-2">
                            <span className="min-w-0 truncate font-mono text-[11.5px] text-muted">
                              {modelId}
                            </span>
                            {manualIds.includes(modelId) && (
                              <button
                                type="button"
                                onClick={() => removeManualModel(modelId)}
                                aria-label={`移除 ${modelId}`}
                                className="shrink-0 rounded-md p-1 text-faint transition hover:bg-danger-soft hover:text-danger"
                              >
                                <Trash2 className="size-3.5" strokeWidth={1.8} />
                              </button>
                            )}
                          </div>
                          <input
                            value={displayNames[modelId] ?? modelId}
                            onChange={(event) => setDisplayName(modelId, event.target.value)}
                            aria-label={`${modelId} 的显示名称`}
                            placeholder="显示名称（可选）"
                            spellCheck={false}
                            autoCapitalize="off"
                            className={`${INPUT_CLASS} px-3.5 text-[13px]`}
                          />
                          <div className="mt-2.5 space-y-1.5 border-t border-line/60 pt-2.5">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <span className="mr-1 text-[11px] text-muted">支持的上下文窗口</span>
                              {CONTEXT_WINDOW_OPTIONS.map((option) => {
                                const active = config.contextWindows.includes(option);
                                return (
                                  <button
                                    key={option}
                                    type="button"
                                    aria-pressed={active}
                                    aria-label={`${modelId} 支持 ${option}`}
                                    onClick={() => toggleContextWindow(modelId, option)}
                                    className={cn(
                                      "h-6 rounded-lg border px-2 font-mono text-[11px] transition",
                                      active
                                        ? "border-brand/30 bg-brand-soft font-medium text-brand"
                                        : "border-line bg-surface text-muted hover:border-line-strong hover:text-ink-soft",
                                    )}
                                  >
                                    {option}
                                  </button>
                                );
                              })}
                            </div>
                            <div className="flex flex-wrap items-center gap-1.5">
                              <span className="mr-1 text-[11px] text-muted">默认上下文窗口</span>
                              {config.contextWindows.map((option) => {
                                const active = config.defaultContextWindow === option;
                                return (
                                  <button
                                    key={option}
                                    type="button"
                                    aria-pressed={active}
                                    aria-label={`${modelId} 默认 ${option}`}
                                    onClick={() => setDefaultContextWindow(modelId, option)}
                                    className={cn(
                                      "h-6 rounded-lg border px-2 font-mono text-[11px] transition",
                                      active
                                        ? "border-brand bg-brand font-medium text-white"
                                        : "border-line bg-surface text-muted hover:border-line-strong hover:text-ink-soft",
                                    )}
                                  >
                                    {option}
                                  </button>
                                );
                              })}
                            </div>
                          </div>
                          <div className="mt-2.5 border-t border-line/60 pt-2.5">
                            <span className="mb-1.5 block text-[11px] text-muted">能力</span>
                            <div className="grid grid-cols-2 gap-2">
                              {CAPABILITY_OPTIONS.map((option) => {
                                const active = config.capabilities.includes(option.value);
                                const Icon = option.value === "vision" ? Eye : Brain;
                                return (
                                  <button
                                    key={option.value}
                                    type="button"
                                    aria-pressed={active}
                                    aria-label={`${modelId} 能力 ${option.label}`}
                                    onClick={() => toggleCapability(modelId, option.value)}
                                    className={cn(
                                      "flex h-8 items-center justify-center gap-1.5 rounded-lg border text-[12px] transition",
                                      active
                                        ? "border-brand/30 bg-brand-soft font-medium text-brand"
                                        : "border-line bg-surface text-muted hover:border-line-strong hover:text-ink-soft",
                                    )}
                                  >
                                    <Icon className="size-3.5" strokeWidth={1.8} />
                                    {option.label}
                                  </button>
                                );
                              })}
                            </div>
                          </div>
                          <div className="mt-2.5">
                            <span className="mb-1.5 flex items-center gap-1 text-[11px] text-muted">
                              思考强度
                              {!thinkingEnabled && <span className="text-faint">· 关</span>}
                            </span>
                            <div className="grid grid-cols-6 gap-1.5">
                              {THINKING_EFFORT_OPTIONS.map((option) => {
                                const active =
                                  thinkingEnabled &&
                                  config.thinkingEfforts.includes(option.value);
                                return (
                                  <button
                                    key={option.value}
                                    type="button"
                                    disabled={!thinkingEnabled}
                                    aria-pressed={active}
                                    aria-label={`${modelId} 思考强度 ${option.label}`}
                                    onClick={() => toggleThinkingEffort(modelId, option.value)}
                                    className={cn(
                                      "h-7 rounded-lg border text-[11.5px] transition",
                                      !thinkingEnabled
                                        ? "cursor-not-allowed border-line/60 bg-surface/60 text-faint opacity-55"
                                        : active
                                          ? "border-brand/30 bg-brand-soft font-medium text-brand"
                                          : "border-line bg-surface text-muted hover:border-line-strong hover:text-ink-soft",
                                    )}
                                  >
                                    {option.label}
                                  </button>
                                );
                              })}
                            </div>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>
          </div>
        </div>

        <footer className="flex shrink-0 items-center justify-end gap-2 px-5 pb-4 pt-1">
          {formError && (
            <span className="mr-auto min-w-0 flex-1 text-[12px] leading-[1.5] text-danger">
              {formError}
            </span>
          )}
          <button
            type="button"
            onClick={() => {
              if (!saving) onClose();
            }}
            disabled={saving}
            className="rounded-xl px-3.5 py-2.5 text-[13px] font-medium text-ink-soft transition hover:bg-surface/70 disabled:opacity-50"
          >
            取消
          </button>
          <button
            type="button"
            onClick={() => void save()}
            disabled={saving}
            className="inline-flex items-center gap-1.5 rounded-xl bg-brand px-5 py-2.5 text-[13px] font-semibold text-white shadow-[0_10px_24px_-14px_rgba(63,109,246,0.85)] transition hover:bg-brand-strong active:scale-[0.99] disabled:opacity-60"
          >
            {saving && <Loader2 className="size-3.5 animate-spin" strokeWidth={2.2} />}
            保存
          </button>
        </footer>
      </div>
    </Modal>
  );
}
