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
  defaultModelConfig,
  resolveModelConfig,
} from "../lib/modelConfig";
import type {
  ApiType,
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

type ProviderPreset = "custom" | "deepseek" | "opencode_go";

const PROVIDER_PRESETS: { value: ProviderPreset; label: string }[] = [
  { value: "custom", label: "自定义模型" },
  { value: "deepseek", label: "DeepSeek" },
  { value: "opencode_go", label: "OpenCodeGo" },
];

const DEEPSEEK_BASE_URL = "https://api.deepseek.com";
const OPENCODE_GO_BASE_URL = "https://opencode.ai/inference/go/openai/v1";
const FETCH_DEBOUNCE_MS = 500;

function presetForBaseUrl(value?: string): ProviderPreset {
  const url = (value ?? "").trim();
  if (url === OPENCODE_GO_BASE_URL) return "opencode_go";
  try {
    if (new URL(url).hostname === "api.deepseek.com") return "deepseek";
  } catch {
    // Not a valid URL, fall back to custom.
  }
  return "custom";
}

function presetModelConfig(preset: ProviderPreset): ModelConfig {
  const config = defaultModelConfig();
  if (preset === "deepseek") {
    return {
      ...config,
      capabilities: ["thinking"],
      thinkingEfforts: allThinkingEfforts(),
      thinkingEffort: DEFAULT_THINKING_EFFORT,
    };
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
  const initialPreset: ProviderPreset = presetForBaseUrl(provider?.baseUrl);

  const [preset, setPreset] = useState<ProviderPreset>(initialPreset);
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
      configs[modelId] = resolveModelConfig(provider?.modelConfigs[modelId]);
    }
    return configs;
  });
  const [saving, setSaving] = useState(false);
  const manualRef = useRef<HTMLInputElement>(null);
  const pickerRef = useRef<HTMLDivElement>(null);
  const pickerPanelRef = useRef<HTMLDivElement>(null);
  const manualIdsRef = useRef<string[]>([...initialModels]);
  const requestRef = useRef(0);

  const apiMeta = API_TYPES.find((item) => item.value === apiType) ?? API_TYPES[0];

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
  }, [baseUrl, apiType, apiKey, loadModels]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (pickerOpen) {
        setPickerOpen(false);
        return;
      }
      if (!saving) onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose, saving, pickerOpen]);

  useEffect(() => {
    if (!pickerOpen) return;
    pickerPanelRef.current?.scrollIntoView({ block: "nearest" });
    const onMouseDown = (event: MouseEvent) => {
      if (!pickerRef.current?.contains(event.target as Node)) setPickerOpen(false);
    };
    document.addEventListener("mousedown", onMouseDown);
    return () => document.removeEventListener("mousedown", onMouseDown);
  }, [pickerOpen]);

  const visibleFetched = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return fetched;
    return fetched.filter((id) => id.toLowerCase().includes(q));
  }, [fetched, filter]);

  const selectedFetched = useMemo(
    () => fetched.filter((id) => selected.includes(id)),
    [fetched, selected],
  );

  const pickerLabel =
    selectedFetched.length === 0
      ? "选择 Model ID"
      : selectedFetched.length === 1
        ? selectedFetched[0]
        : `${selectedFetched[0]} 等 ${selectedFetched.length} 个`;

  const changePreset = (next: ProviderPreset) => {
    if (next === preset) return;
    setPreset(next);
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
    if (next === "deepseek") {
      setApiType("chat_completions");
      setBaseUrl(DEEPSEEK_BASE_URL);
    } else if (next === "opencode_go") {
      setApiType("chat_completions");
      setBaseUrl(OPENCODE_GO_BASE_URL);
    } else {
      setBaseUrl("");
    }
  };

  const toggleModel = (modelId: string) => {
    setFormError(null);
    setSelected((prev) =>
      prev.includes(modelId) ? prev.filter((item) => item !== modelId) : [...prev, modelId],
    );
    if (!selected.includes(modelId)) {
      setDisplayNames((prev) => ({ ...prev, [modelId]: prev[modelId] ?? modelId }));
      setModelConfigs((prev) =>
        prev[modelId] ? prev : { ...prev, [modelId]: presetModelConfig(preset) },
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
      prev[value] ? prev : { ...prev, [value]: presetModelConfig(preset) },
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
    if (selectedFetched.length === 0) {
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
      modelConfigsForSave[modelId] = resolveModelConfig(modelConfigs[modelId]);
    }
    const presetLabel =
      PROVIDER_PRESETS.find((item) => item.value === preset)?.label ?? "自定义模型";
    const name = isEdit && provider && preset === initialPreset ? provider.name : presetLabel;
    setFormError(null);
    setSaving(true);
    try {
      await api.verifyModelProvider({
        apiType,
        baseUrl: url,
        apiKey: apiKey.trim() || undefined,
        modelIds,
        providerId: provider?.id,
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
                <Select
                  id="add-model-provider"
                  value={preset}
                  options={PROVIDER_PRESETS}
                  onChange={changePreset}
                />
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
                <p className="mt-1.5 text-[11.5px] leading-[1.6] text-muted">{apiMeta.hint}</p>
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

                {fetchStatus === "idle" ? (
                  <div className="rounded-xl border border-line/80 bg-panel/60 px-3.5 py-3 text-[12px] text-muted">
                    填写接口地址后自动获取可用模型
                  </div>
                ) : fetchStatus === "loading" ? (
                  <div className="flex items-center gap-2 rounded-xl border border-line/80 bg-panel/60 px-3.5 py-3 text-[12.5px] text-muted">
                    <Loader2 className="size-4 animate-spin" strokeWidth={2} />
                    正在获取模型列表…
                  </div>
                ) : fetchError ? (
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
                ) : fetched.length === 0 ? (
                  <div className="rounded-xl border border-line/80 bg-panel/60 px-3.5 py-3 text-[12px] text-muted">
                    该服务没有返回可用模型，请在下方手动添加 Model ID。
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
                          selectedFetched.length === 0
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
                        {fetched.length > 6 && (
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
                          {visibleFetched.length === 0 ? (
                            <div className="px-2 py-3 text-center text-[12px] text-faint">
                              没有匹配的 Model ID
                            </div>
                          ) : (
                            visibleFetched.map((modelId) => {
                              const checked = selected.includes(modelId);
                              return (
                                <label
                                  key={modelId}
                                  className={cn(
                                    "flex cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-2 transition",
                                    checked ? "bg-brand-soft/70" : "hover:bg-canvas/80",
                                  )}
                                >
                                  <input
                                    type="checkbox"
                                    checked={checked}
                                    onChange={() => toggleModel(modelId)}
                                    className="size-3.5 shrink-0 accent-brand"
                                  />
                                  <span className="min-w-0 flex-1 truncate font-mono text-[12.5px] text-ink">
                                    {modelId}
                                  </span>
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

              {selectedFetched.length === 0 && (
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
                      const config = resolveModelConfig(modelConfigs[modelId]);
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
