import { useEffect, useMemo, useState, type ComponentType } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowLeft,
  Cpu,
  FileJson,
  FolderOpen,
  Globe,
  Loader2,
  Pencil,
  Plug,
  Plus,
  RefreshCw,
  Search,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  Upload,
} from "lucide-react";
import { AddModelDialog } from "./AddModelDialog";
import { McpImportDialog } from "./McpImportDialog";
import { McpServerDialog } from "./McpServerDialog";
import { api } from "../lib/api";
import { THINKING_EFFORT_OPTIONS, resolveModelConfig } from "../lib/modelConfig";
import type {
  McpServerInput,
  McpServerView,
  ModelConfig,
  ModelProvider,
  ThinkingEffort,
  WebSearchProviderId,
} from "../lib/types";
import {
  cn,
  errorMessage,
  WEB_SEARCH_PROVIDERS,
  webSearchProviderMeta,
} from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { WorkspaceIcon } from "./WorkspaceIcon";

const API_TYPE_LABELS: Record<string, string> = {
  chat_completions: "Chat Completions API",
  responses: "Responses API",
  anthropic_messages: "Anthropic Messages API",
};

type SectionId = "model" | "workspace" | "mcp" | "skills" | "runtime";

interface SectionItem {
  id: SectionId;
  label: string;
  keywords: string;
  icon: ComponentType<{ className?: string; strokeWidth?: number }>;
}

const SECTIONS: SectionItem[] = [
  { id: "model", label: "模型", keywords: "模型 接口 base url api key key", icon: Cpu },
  { id: "workspace", label: "工作区", keywords: "工作区 文件夹 目录 workspace", icon: FolderOpen },
  {
    id: "mcp",
    label: "MCP 服务",
    keywords: "mcp 服务 外部 工具 server stdio http 扩展",
    icon: Plug,
  },
  {
    id: "skills",
    label: "技能",
    keywords: "技能 skill skills 技能库 模板",
    icon: Sparkles,
  },
  {
    id: "runtime",
    label: "运行与工具",
    keywords:
      "运行 工具 轮次 内置工具 mcp 联网 搜索 web exa tavily parallel firecrawl perplexity tinyfish",
    icon: SlidersHorizontal,
  },
];

function ContextWindowSlider({
  modelLabel,
  config,
  onChange,
}: {
  modelLabel: string;
  config: ModelConfig;
  onChange: (value: string) => void;
}) {
  const index = Math.max(config.contextWindows.indexOf(config.defaultContextWindow), 0);
  return (
    <div className="mt-2 flex items-center gap-3">
      <span className="shrink-0 text-[11px] text-muted">上下文窗口</span>
      <div className="min-w-0 flex-1">
        <input
          type="range"
          min={0}
          max={config.contextWindows.length - 1}
          step={1}
          value={index}
          disabled={config.contextWindows.length <= 1}
          aria-label={`${modelLabel} 上下文窗口`}
          onChange={(event) => {
            const next = config.contextWindows[Number(event.target.value)];
            if (next && next !== config.defaultContextWindow) onChange(next);
          }}
          className="context-range block w-full cursor-pointer disabled:cursor-default"
        />
        <div className="-mt-0.5 flex justify-between font-mono text-[10.5px] text-faint">
          {config.contextWindows.map((win) => (
            <span
              key={win}
              className={cn(win === config.defaultContextWindow && "font-semibold text-brand")}
            >
              {win}
            </span>
          ))}
        </div>
      </div>
      <span className="w-9 shrink-0 text-right font-mono text-[11.5px] font-medium text-ink-soft">
        {config.defaultContextWindow}
      </span>
    </div>
  );
}

function SettingRow({
  icon: Icon,
  title,
  description,
  children,
}: {
  icon: ComponentType<{ className?: string; strokeWidth?: number }>;
  title: string;
  description: string;
  children?: React.ReactNode;
}) {
  return (
    <div className="flex items-start gap-3 px-4 py-3.5">
      <span className="mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg bg-canvas text-muted">
        <Icon className="size-3.5" strokeWidth={1.8} />
      </span>
      <div className="min-w-0 flex-1">
        <div className="text-[13px] font-medium text-ink">{title}</div>
        <div className="mt-1 text-[11.5px] leading-[1.65] text-muted">{description}</div>
        {children}
      </div>
    </div>
  );
}

export function SettingsDialog() {
  const bootstrap = useAppStore((state) => state.bootstrap);
  const modelProviders = useAppStore((state) => state.modelProviders);
  const loadModelProviders = useAppStore((state) => state.loadModelProviders);
  const deleteModelProvider = useAppStore((state) => state.deleteModelProvider);
  const saveModelProvider = useAppStore((state) => state.saveModelProvider);
  const closeSettings = useAppStore((state) => state.closeSettings);
  const saveSettings = useAppStore((state) => state.saveSettings);
  const setSkills = useAppStore((state) => state.setSkills);
  const showToast = useAppStore((state) => state.showToast);
  const openWorkspaceDialog = useAppStore((state) => state.openWorkspaceDialog);
  const settings = bootstrap?.settings;
  const workspaces = bootstrap?.workspaces ?? [];
  const activeWorkspaceId = bootstrap?.activeWorkspaceId ?? null;

  const [maxIterations, setMaxIterations] = useState(String(settings?.maxIterations ?? 12));
  const [webSearchEnabled, setWebSearchEnabled] = useState(settings?.webSearchEnabled ?? false);
  const [webSearchProvider, setWebSearchProvider] = useState<WebSearchProviderId>(
    settings?.webSearchProvider ?? "exa",
  );
  const [webSearchKey, setWebSearchKey] = useState("");
  const [clearWebSearchKey, setClearWebSearchKey] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [section, setSection] = useState<SectionId>("model");
  const [query, setQuery] = useState("");
  const [addOpen, setAddOpen] = useState(false);
  const [editingProvider, setEditingProvider] = useState<ModelProvider | null>(null);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [contextDrafts, setContextDrafts] = useState<Record<string, string>>({});
  const [thinkingDrafts, setThinkingDrafts] = useState<Record<string, string>>({});
  const [mcpServers, setMcpServers] = useState<McpServerView[]>([]);
  const [mcpLoading, setMcpLoading] = useState(false);
  const [mcpError, setMcpError] = useState<string | null>(null);
  const [mcpDialogOpen, setMcpDialogOpen] = useState(false);
  const [mcpImportOpen, setMcpImportOpen] = useState(false);
  const [editingMcp, setEditingMcp] = useState<McpServerView | null>(null);
  const [deletingMcpId, setDeletingMcpId] = useState<string | null>(null);
  const [expandedMcpId, setExpandedMcpId] = useState<string | null>(null);
  const [skillsLoading, setSkillsLoading] = useState(false);
  const skills = bootstrap?.skills ?? [];

  useEffect(() => {
    void loadModelProviders();
  }, [loadModelProviders]);

  useEffect(() => {
    let cancelled = false;
    setMcpLoading(true);
    api
      .listMcpServers()
      .then((servers) => {
        if (!cancelled) {
          setMcpServers(servers);
          setMcpError(null);
        }
      })
      .catch((caught) => {
        if (!cancelled) setMcpError(errorMessage(caught));
      })
      .finally(() => {
        if (!cancelled) setMcpLoading(false);
      });
    setSkillsLoading(true);
    api
      .listSkills()
      .then((list) => {
        if (!cancelled) setSkills(list);
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) setSkillsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [setSkills]);

  const replaceMcpServer = (view: McpServerView) => {
    setMcpServers((prev) => {
      const index = prev.findIndex((item) => item.id === view.id);
      if (index === -1) return [...prev, view];
      const next = [...prev];
      next[index] = view;
      return next;
    });
  };

  const toMcpInput = (
    view: McpServerView,
    overrides: Partial<McpServerInput> = {},
  ): McpServerInput => ({
    id: view.id,
    name: view.name,
    transport: view.transport,
    command: view.command,
    args: view.args,
    env: view.env,
    url: view.url,
    headers: view.headers,
    enabled: view.enabled,
    approvalPolicy: view.approvalPolicy,
    disabledTools: view.disabledTools,
    ...overrides,
  });

  const saveMcpInput = async (input: McpServerInput) => {
    try {
      const view = await api.saveMcpServer(input);
      replaceMcpServer(view);
      setMcpError(null);
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    }
  };

  const reconnectMcp = async (id: string) => {
    try {
      replaceMcpServer(await api.reconnectMcpServer(id));
      setMcpError(null);
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    }
  };

  const refreshSkills = async () => {
    setSkillsLoading(true);
    try {
      setSkills(await api.listSkills());
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setSkillsLoading(false);
    }
  };

  const toggleSkill = async (skillId: string, enabled: boolean) => {
    try {
      setSkills(await api.setSkillEnabled(skillId, enabled));
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    }
  };

  const handleImportSkills = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: true,
        title: "选择技能文件夹",
      });
      if (!selected) return;
      const paths = Array.isArray(selected) ? selected : [selected];
      if (paths.length === 0) return;
      const result = await api.importSkills(paths);
      await refreshSkills();
      if (result.errors.length > 0) {
        showToast(result.errors.join("；"), "error");
      } else if (result.imported.length > 0) {
        showToast(`已导入 ${result.imported.length} 个技能`, "info");
      } else if (result.skipped.length > 0) {
        showToast("技能已在技能目录中", "info");
      }
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    }
  };

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        event.key === "Escape" &&
        !saving &&
        !addOpen &&
        !editingProvider &&
        !mcpDialogOpen &&
        !mcpImportOpen &&
        !editingMcp
      ) {
        closeSettings();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [closeSettings, saving, addOpen, editingProvider, mcpDialogOpen, mcpImportOpen, editingMcp]);

  const visibleSections = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return SECTIONS;
    return SECTIONS.filter(
      (item) => item.label.toLowerCase().includes(q) || item.keywords.toLowerCase().includes(q),
    );
  }, [query]);

  const activeSection = visibleSections.some((item) => item.id === section)
    ? section
    : (visibleSections[0]?.id ?? section);

  const changeContextWindow = async (
    provider: ModelProvider,
    modelId: string,
    value: string,
  ) => {
    const key = `${provider.id}:${modelId}`;
    setContextDrafts((prev) => ({ ...prev, [key]: value }));
    const latest =
      useAppStore.getState().modelProviders.find((item) => item.id === provider.id) ?? provider;
    const modelConfigs: Record<string, ModelConfig> = {};
    for (const id of latest.modelIds) {
      modelConfigs[id] = resolveModelConfig(latest.modelConfigs[id]);
    }
    modelConfigs[modelId] = { ...modelConfigs[modelId], defaultContextWindow: value };
    try {
      await saveModelProvider(
        {
          id: latest.id,
          name: latest.name,
          apiType: latest.apiType,
          baseUrl: latest.baseUrl,
          modelIds: latest.modelIds,
          modelNames: latest.modelNames,
          modelConfigs,
        },
        { silent: true },
      );
    } catch (caught) {
      useAppStore.getState().showToast(errorMessage(caught), "error");
    } finally {
      setContextDrafts((prev) => {
        if (prev[key] !== value) return prev;
        const next = { ...prev };
        delete next[key];
        return next;
      });
    }
  };

  const changeThinkingEffort = async (
    provider: ModelProvider,
    modelId: string,
    value: ThinkingEffort,
  ) => {
    const key = `${provider.id}:${modelId}`;
    setThinkingDrafts((prev) => ({ ...prev, [key]: value }));
    const latest =
      useAppStore.getState().modelProviders.find((item) => item.id === provider.id) ?? provider;
    const modelConfigs: Record<string, ModelConfig> = {};
    for (const id of latest.modelIds) {
      modelConfigs[id] = resolveModelConfig(latest.modelConfigs[id]);
    }
    const config = modelConfigs[modelId];
    if (!config.capabilities.includes("thinking") || !config.thinkingEfforts.includes(value)) {
      setThinkingDrafts((prev) => {
        if (prev[key] !== value) return prev;
        const next = { ...prev };
        delete next[key];
        return next;
      });
      return;
    }
    modelConfigs[modelId] = { ...config, thinkingEffort: value };
    try {
      await saveModelProvider(
        {
          id: latest.id,
          name: latest.name,
          apiType: latest.apiType,
          baseUrl: latest.baseUrl,
          modelIds: latest.modelIds,
          modelNames: latest.modelNames,
          modelConfigs,
        },
        { silent: true },
      );
    } catch (caught) {
      useAppStore.getState().showToast(errorMessage(caught), "error");
    } finally {
      setThinkingDrafts((prev) => {
        if (prev[key] !== value) return prev;
        const next = { ...prev };
        delete next[key];
        return next;
      });
    }
  };

  const providerMeta = webSearchProviderMeta(webSearchProvider);
  const providerKeyHint = settings?.webSearchApiKeyHints?.[webSearchProvider] ?? null;

  const handleSubmit = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (activeSection !== "runtime") return;
    setError(null);
    const iterations = Number(maxIterations);
    if (!Number.isFinite(iterations) || iterations < 1 || iterations > 30) {
      setError("工具轮次需要是 1–30 之间的整数");
      return;
    }
    setSaving(true);
    try {
      await saveSettings({
        maxIterations: Math.floor(iterations),
        webSearchEnabled,
        webSearchProvider,
        webSearchApiKey: webSearchKey.trim() || undefined,
        clearWebSearchApiKey: clearWebSearchKey,
      });
    } catch (caught) {
      setError(errorMessage(caught));
      setSaving(false);
    }
  };

  return (
    <>
      <div
        role="dialog"
        aria-modal="true"
        className="fixed inset-0 z-40 flex animate-fade-in overflow-hidden bg-canvas text-ink"
      >
        <aside className="flex h-full w-[252px] shrink-0 flex-col border-r border-line/80 bg-rail">
          <div data-tauri-drag-region className="h-[34px] shrink-0" />
          <div className="flex items-center gap-1 px-3 pb-2">
            <button
              type="button"
              onClick={closeSettings}
              disabled={saving}
              className="inline-flex items-center gap-1.5 rounded-lg px-2 py-1.5 text-[12.5px] font-medium text-ink-soft transition hover:bg-white/70 hover:text-ink disabled:opacity-60"
            >
              <ArrowLeft className="size-3.5" strokeWidth={1.9} />
              返回应用
            </button>
          </div>

          <div className="px-3 pb-3">
            <div className="relative">
              <Search className="pointer-events-none absolute left-3 top-1/2 size-3.5 -translate-y-1/2 text-faint" />
              <input
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="搜索设置…"
                aria-label="搜索设置"
                className="w-full rounded-xl border border-transparent bg-white/55 py-2 pl-8 pr-3 text-[12.5px] text-ink outline-none transition placeholder:text-faint focus:border-line-strong/70 focus:bg-white"
              />
            </div>
          </div>

          <nav className="scroll-thin min-h-0 flex-1 space-y-0.5 overflow-y-auto px-3 pb-4">
            <div className="px-2 pb-1.5 pt-1 text-[10.5px] font-semibold uppercase tracking-[0.12em] text-faint">
              管理
            </div>
            {visibleSections.map((item) => {
              const Icon = item.icon;
              const active = item.id === activeSection;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setSection(item.id)}
                  className={cn(
                    "flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left text-[13px] transition",
                    active
                      ? "bg-[#e2e0d9] font-semibold text-ink"
                      : "font-medium text-ink-soft hover:bg-white/55",
                  )}
                >
                  <Icon
                    className={cn("size-3.5 shrink-0", active ? "text-ink" : "text-muted")}
                    strokeWidth={1.8}
                  />
                  {item.label}
                </button>
              );
            })}
            {visibleSections.length === 0 && (
              <div className="px-2 py-4 text-[12px] text-faint">没有匹配的设置项</div>
            )}
          </nav>
        </aside>

        <form
          onSubmit={(event) => void handleSubmit(event)}
          className="flex h-full min-w-0 flex-1 flex-col bg-panel"
        >
          <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
            <div className="mx-auto w-full max-w-[860px] px-10 pb-8 pt-9">
              <h2 className="text-[22px] font-semibold tracking-[-0.02em] text-ink">设置</h2>
              <p className="mt-1.5 text-[12.5px] leading-[1.6] text-muted">
                配置模型接口、工作区与运行参数。所有内容仅保存在这台电脑上。
              </p>

              {activeSection === "model" && (
                <section className="mt-7">
                  <div className="mb-2.5 flex items-center justify-between gap-3">
                    <h3 className="text-[13px] font-semibold text-ink">模型服务</h3>
                    <button
                      type="button"
                      onClick={() => setAddOpen(true)}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-white px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                    >
                      <Plus className="size-3.5" strokeWidth={2} />
                      添加模型
                    </button>
                  </div>

                  {modelProviders.length === 0 ? (
                    <div className="overflow-hidden rounded-2xl border border-line bg-surface">
                      <SettingRow
                        icon={Cpu}
                        title="还没有添加模型"
                        description="点击右上角「添加模型」配置接口与 Model ID。"
                      />
                    </div>
                  ) : (
                    <div className="space-y-2.5">
                      {modelProviders.map((provider) => {
                        const deleting = deletingId === provider.id;
                        return (
                          <div
                            key={provider.id}
                            className="overflow-hidden rounded-2xl border border-line bg-surface"
                          >
                            <div className="flex items-start justify-between gap-3 px-4 py-3.5">
                              <div className="min-w-0">
                                <div className="flex flex-wrap items-center gap-2">
                                  <span className="text-[13px] font-semibold text-ink">
                                    {provider.name}
                                  </span>
                                  <span className="rounded-full bg-canvas px-2 py-0.5 text-[10.5px] font-medium text-muted">
                                    {API_TYPE_LABELS[provider.apiType] ?? provider.apiType}
                                  </span>
                                </div>
                                <div
                                  className="mt-1 break-all font-mono text-[11.5px] leading-[1.6] text-muted"
                                  title={provider.baseUrl}
                                >
                                  {provider.baseUrl}
                                </div>
                                <div className="mt-1 text-[11px] text-faint">
                                  {provider.hasApiKey
                                    ? `API Key ${provider.apiKeyHint ?? "已保存"}`
                                    : "未设置 API Key"}
                                </div>
                              </div>
                              {deleting ? (
                                <div className="flex shrink-0 items-center gap-1">
                                  <button
                                    type="button"
                                    onClick={() => setDeletingId(null)}
                                    className="rounded-lg px-2 py-1 text-[11.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink"
                                  >
                                    取消
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setDeletingId(null);
                                      void deleteModelProvider(provider.id);
                                    }}
                                    className="rounded-lg bg-danger px-2 py-1 text-[11.5px] font-medium text-white transition hover:brightness-95"
                                  >
                                    删除
                                  </button>
                                </div>
                              ) : (
                                <div className="flex shrink-0 items-center gap-0.5">
                                  <button
                                    type="button"
                                    onClick={() => setEditingProvider(provider)}
                                    aria-label={`编辑 ${provider.name}`}
                                    title="编辑"
                                    className="rounded-lg p-1.5 text-faint transition hover:bg-canvas hover:text-ink"
                                  >
                                    <Pencil className="size-3.5" strokeWidth={1.8} />
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => setDeletingId(provider.id)}
                                    aria-label={`删除 ${provider.name}`}
                                    title="删除"
                                    className="rounded-lg p-1.5 text-faint transition hover:bg-danger-soft hover:text-danger"
                                  >
                                    <Trash2 className="size-3.5" strokeWidth={1.8} />
                                  </button>
                                </div>
                              )}
                            </div>
                            <div className="divide-y divide-line/60 border-t border-line/70">
                              {provider.modelIds.map((modelId) => {
                                const displayName =
                                  provider.modelNames[modelId]?.trim() || modelId;
                                const baseConfig = resolveModelConfig(
                                  provider.modelConfigs[modelId],
                                );
                                const contextKey = `${provider.id}:${modelId}`;
                                const contextConfig = {
                                  ...baseConfig,
                                  defaultContextWindow:
                                    contextDrafts[contextKey] ?? baseConfig.defaultContextWindow,
                                  thinkingEffort:
                                    (thinkingDrafts[contextKey] as ThinkingEffort | undefined) ??
                                    baseConfig.thinkingEffort,
                                };
                                return (
                                  <div key={modelId} className="px-4 py-2.5">
                                    <div className="min-w-0">
                                      <div className="truncate text-[12.5px] text-ink">
                                        {displayName}
                                      </div>
                                      {displayName !== modelId && (
                                        <div className="mt-0.5 truncate font-mono text-[11px] text-muted">
                                          {modelId}
                                        </div>
                                      )}
                                    </div>
                                    <ContextWindowSlider
                                      modelLabel={displayName}
                                      config={contextConfig}
                                      onChange={(value) =>
                                        void changeContextWindow(provider, modelId, value)
                                      }
                                    />
                                    {contextConfig.capabilities.includes("thinking") &&
                                      contextConfig.thinkingEfforts.length > 0 && (
                                        <div className="mt-1.5 flex items-center gap-3">
                                          <span className="shrink-0 text-[11px] text-muted">
                                            思考强度
                                          </span>
                                          <div className="flex min-w-0 flex-1 flex-wrap gap-1.5">
                                            {contextConfig.thinkingEfforts.map((effort) => {
                                              const option = THINKING_EFFORT_OPTIONS.find(
                                                (item) => item.value === effort,
                                              );
                                              if (!option) return null;
                                              const selected =
                                                contextConfig.thinkingEffort === effort;
                                              return (
                                                <button
                                                  key={effort}
                                                  type="button"
                                                  aria-pressed={selected}
                                                  aria-label={`${displayName} 思考强度 ${option.label}`}
                                                  onClick={() =>
                                                    void changeThinkingEffort(
                                                      provider,
                                                      modelId,
                                                      effort,
                                                    )
                                                  }
                                                  className={cn(
                                                    "h-6 rounded-lg border px-2 text-[11px] transition",
                                                    selected
                                                      ? "border-brand bg-brand font-medium text-white"
                                                      : "border-line bg-white text-muted hover:border-line-strong hover:text-ink-soft",
                                                  )}
                                                >
                                                  {option.label}
                                                </button>
                                              );
                                            })}
                                          </div>
                                        </div>
                                      )}
                                  </div>
                                );
                              })}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </section>
              )}

              {activeSection === "workspace" && (
                <section className="mt-7">
                  <div className="mb-2.5 flex items-center justify-between gap-3">
                    <h3 className="text-[13px] font-semibold text-ink">工作区</h3>
                    <button
                      type="button"
                      onClick={openWorkspaceDialog}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-white px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                    >
                      <Plus className="size-3.5" strokeWidth={2} />
                      新建工作区
                    </button>
                  </div>
                  <div className="overflow-hidden rounded-2xl border border-line bg-surface">
                    {workspaces.length === 0 ? (
                      <SettingRow
                        icon={FolderOpen}
                        title="还没有工作区"
                        description="点击右上角「新建工作区」，添加一个或多个文件夹作为项目的工作目录。"
                      />
                    ) : (
                      <div className="divide-y divide-line/70">
                        {workspaces.map((workspace) => {
                          const active = workspace.id === activeWorkspaceId;
                          return (
                            <div key={workspace.id} className="flex items-start gap-3 px-4 py-3.5">
                              <span className="mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg bg-canvas">
                                <WorkspaceIcon
                                  icon={workspace.icon}
                                  color={workspace.color}
                                  className="size-3.5"
                                />
                              </span>
                              <div className="min-w-0 flex-1">
                                <div className="flex items-center gap-2">
                                  <span className="truncate text-[13px] font-medium text-ink">
                                    {workspace.name}
                                  </span>
                                  {active && (
                                    <span className="shrink-0 rounded-full bg-brand-soft px-2 py-0.5 text-[10.5px] font-medium text-brand">
                                      当前
                                    </span>
                                  )}
                                </div>
                                <div className="mt-1.5 space-y-1">
                                  {workspace.folders.map((folder) => (
                                    <div
                                      key={folder}
                                      className="break-all rounded-lg border border-line bg-white px-2.5 py-1.5 font-mono text-[11.5px] leading-[1.6] text-ink-soft"
                                    >
                                      {folder}
                                    </div>
                                  ))}
                                </div>
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>
                  <p className="mt-2 px-1 text-[11.5px] leading-[1.65] text-muted">
                    在左侧「本机工作区」切换当前工作区。Agent 的文件读写被限制在所选文件夹内；终端命令默认在第一个文件夹执行。
                  </p>
                </section>
              )}

              {activeSection === "mcp" && (
                <section className="mt-7">
                  <div className="mb-2.5 flex items-center justify-between gap-3">
                    <h3 className="text-[13px] font-semibold text-ink">MCP 服务</h3>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => {
                          setMcpLoading(true);
                          api
                            .listMcpServers()
                            .then((servers) => {
                              setMcpServers(servers);
                              setMcpError(null);
                            })
                            .catch((caught) => setMcpError(errorMessage(caught)))
                            .finally(() => setMcpLoading(false));
                        }}
                        aria-label="刷新 MCP 服务"
                        title="刷新"
                        className="rounded-lg border border-line bg-white p-1.5 text-ink-soft transition hover:bg-canvas"
                      >
                        <RefreshCw
                          className={`size-3.5 ${mcpLoading ? "animate-spin" : ""}`}
                          strokeWidth={1.9}
                        />
                      </button>
                      <button
                        type="button"
                        onClick={() => setMcpImportOpen(true)}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-white px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                      >
                        <FileJson className="size-3.5" strokeWidth={1.9} />
                        导入 JSON
                      </button>
                      <button
                        type="button"
                        onClick={() => setMcpDialogOpen(true)}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-white px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                      >
                        <Plus className="size-3.5" strokeWidth={2} />
                        添加服务
                      </button>
                    </div>
                  </div>
                  {mcpError && (
                    <div className="mb-2.5 rounded-xl bg-danger-soft px-3 py-2 text-[12px] text-danger">
                      {mcpError}
                    </div>
                  )}
                  {mcpServers.length === 0 ? (
                    <div className="overflow-hidden rounded-2xl border border-line bg-surface">
                      <SettingRow
                        icon={Plug}
                        title="还没有外部 MCP 服务"
                        description="添加本地命令（stdio）或远程地址（Streamable HTTP），把外部工具接入 Agent。"
                      />
                    </div>
                  ) : (
                    <div className="space-y-2.5">
                      {mcpServers.map((server) => {
                        const deleting = deletingMcpId === server.id;
                        const expanded = expandedMcpId === server.id;
                        const statusLabel =
                          server.status === "connected"
                            ? "已连接"
                            : server.status === "disabled"
                              ? "已停用"
                              : server.status === "connecting"
                                ? "连接中"
                                : "连接失败";
                        const statusTone =
                          server.status === "connected"
                            ? "bg-brand"
                            : server.status === "error"
                              ? "bg-danger"
                              : "bg-line-strong";
                        return (
                          <div
                            key={server.id}
                            className="overflow-hidden rounded-2xl border border-line bg-surface"
                          >
                            <div className="flex items-start justify-between gap-3 px-4 py-3.5">
                              <div className="min-w-0 flex-1">
                                <div className="flex flex-wrap items-center gap-2">
                                  <span className="text-[13px] font-semibold text-ink">
                                    {server.name}
                                  </span>
                                  <span className="rounded-full bg-canvas px-2 py-0.5 text-[10.5px] font-medium text-muted">
                                    {server.transport === "http" ? "HTTP" : "stdio"}
                                  </span>
                                  <span className="inline-flex items-center gap-1 text-[10.5px] text-muted">
                                    <span className={`size-1.5 rounded-full ${statusTone}`} />
                                    {statusLabel}
                                  </span>
                                  {server.approvalPolicy === "auto" && (
                                    <span className="rounded-full bg-amber-soft px-2 py-0.5 text-[10.5px] font-medium text-amber">
                                      自动允许
                                    </span>
                                  )}
                                </div>
                                <div
                                  className="mt-1 break-all font-mono text-[11.5px] leading-[1.6] text-muted"
                                  title={server.transport === "http" ? server.url : server.command}
                                >
                                  {server.transport === "http"
                                    ? server.url
                                    : [server.command, ...server.args].join(" ")}
                                </div>
                                {server.lastError && !deleting && (
                                  <div className="mt-1 break-all text-[11px] leading-[1.55] text-danger">
                                    {server.lastError}
                                  </div>
                                )}
                                <button
                                  type="button"
                                  onClick={() => setExpandedMcpId(expanded ? null : server.id)}
                                  className="mt-1 text-[11px] font-medium text-muted transition hover:text-ink"
                                >
                                  {expanded ? "收起工具" : `${server.tools.length} 个工具`}
                                </button>
                              </div>
                              <div className="flex shrink-0 items-center gap-1">
                                {deleting ? (
                                  <>
                                    <button
                                      type="button"
                                      onClick={() => setDeletingMcpId(null)}
                                      className="rounded-lg px-2 py-1 text-[11.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink"
                                    >
                                      取消
                                    </button>
                                    <button
                                      type="button"
                                      onClick={() => {
                                        setDeletingMcpId(null);
                                        api
                                          .deleteMcpServer(server.id)
                                          .then(() => {
                                            setMcpServers((prev) =>
                                              prev.filter((item) => item.id !== server.id),
                                            );
                                            void refreshSkills();
                                          })
                                          .catch((caught) =>
                                            showToast(errorMessage(caught), "error"),
                                          );
                                      }}
                                      className="rounded-lg bg-danger px-2 py-1 text-[11.5px] font-medium text-white transition hover:brightness-95"
                                    >
                                      删除
                                    </button>
                                  </>
                                ) : (
                                  <>
                                    <button
                                      type="button"
                                      role="switch"
                                      aria-checked={server.enabled}
                                      aria-label={`启用 ${server.name}`}
                                      title={server.enabled ? "停用" : "启用"}
                                      onClick={() =>
                                        void saveMcpInput(
                                          toMcpInput(server, { enabled: !server.enabled }),
                                        )
                                      }
                                      className={cn(
                                        "relative mr-1 h-5 w-9 shrink-0 rounded-full transition",
                                        server.enabled ? "bg-brand" : "bg-line-strong",
                                      )}
                                    >
                                      <span
                                        className={cn(
                                          "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(20,18,14,0.25)] transition",
                                          server.enabled ? "left-[18px]" : "left-0.5",
                                        )}
                                      />
                                    </button>
                                    <button
                                      type="button"
                                      onClick={() => void reconnectMcp(server.id)}
                                      aria-label={`重连 ${server.name}`}
                                      title="重连"
                                      className="rounded-lg p-1.5 text-faint transition hover:bg-canvas hover:text-ink"
                                    >
                                      <RefreshCw className="size-3.5" strokeWidth={1.8} />
                                    </button>
                                    <button
                                      type="button"
                                      onClick={() => setEditingMcp(server)}
                                      aria-label={`编辑 ${server.name}`}
                                      title="编辑"
                                      className="rounded-lg p-1.5 text-faint transition hover:bg-canvas hover:text-ink"
                                    >
                                      <Pencil className="size-3.5" strokeWidth={1.8} />
                                    </button>
                                    <button
                                      type="button"
                                      onClick={() => setDeletingMcpId(server.id)}
                                      aria-label={`删除 ${server.name}`}
                                      title="删除"
                                      className="rounded-lg p-1.5 text-faint transition hover:bg-danger-soft hover:text-danger"
                                    >
                                      <Trash2 className="size-3.5" strokeWidth={1.8} />
                                    </button>
                                  </>
                                )}
                              </div>
                            </div>
                            {expanded && (
                              <div className="divide-y divide-line/60 border-t border-line/70">
                                {server.tools.length === 0 ? (
                                  <div className="px-4 py-3 text-[11.5px] text-faint">
                                    暂无工具列表
                                  </div>
                                ) : (
                                  server.tools.map((tool) => {
                                    const disabled = server.disabledTools.includes(tool.name);
                                    return (
                                      <div
                                        key={tool.name}
                                        className="flex items-start justify-between gap-3 px-4 py-2.5"
                                      >
                                        <div className="min-w-0">
                                          <div className="font-mono text-[11.5px] font-semibold text-ink">
                                            {tool.name}
                                          </div>
                                          {tool.description && (
                                            <div className="mt-0.5 text-[11px] leading-[1.55] text-muted">
                                              {tool.description}
                                            </div>
                                          )}
                                        </div>
                                        <button
                                          type="button"
                                          role="switch"
                                          aria-checked={!disabled}
                                          aria-label={`启用工具 ${tool.name}`}
                                          onClick={() => {
                                            const nextDisabled = disabled
                                              ? server.disabledTools.filter(
                                                  (name) => name !== tool.name,
                                                )
                                              : [...server.disabledTools, tool.name];
                                            void saveMcpInput(
                                              toMcpInput(server, { disabledTools: nextDisabled }),
                                            );
                                          }}
                                          className={cn(
                                            "relative mt-0.5 h-5 w-9 shrink-0 rounded-full transition",
                                            !disabled ? "bg-brand" : "bg-line-strong",
                                          )}
                                        >
                                          <span
                                            className={cn(
                                              "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(20,18,14,0.25)] transition",
                                              !disabled ? "left-[18px]" : "left-0.5",
                                            )}
                                          />
                                        </button>
                                      </div>
                                    );
                                  })
                                )}
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  )}
                </section>
              )}

              {activeSection === "skills" && (
                <section className="mt-7">
                  <div className="mb-2.5 flex items-center justify-between gap-3">
                    <h3 className="text-[13px] font-semibold text-ink">技能</h3>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => void refreshSkills()}
                        aria-label="刷新技能"
                        title="刷新"
                        className="rounded-lg border border-line bg-white p-1.5 text-ink-soft transition hover:bg-canvas"
                      >
                        <RefreshCw
                          className={`size-3.5 ${skillsLoading ? "animate-spin" : ""}`}
                          strokeWidth={1.9}
                        />
                      </button>
                      <button
                        type="button"
                        onClick={() => void handleImportSkills()}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-white px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                      >
                        <Upload className="size-3.5" strokeWidth={1.9} />
                        导入技能
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          api
                            .openSkillsDir()
                            .then(() => refreshSkills())
                            .catch((caught) => showToast(errorMessage(caught), "error"));
                        }}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-white px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                      >
                        <FolderOpen className="size-3.5" strokeWidth={1.8} />
                        打开技能目录
                      </button>
                    </div>
                  </div>
                  {skills.length === 0 ? (
                    <div className="overflow-hidden rounded-2xl border border-line bg-surface">
                      <SettingRow
                        icon={Sparkles}
                        title="还没有技能"
                        description="在技能目录中新建 <名称>/SKILL.md 即可安装；对话里输入 / 可选择技能。"
                      />
                    </div>
                  ) : (
                    <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
                      {skills.map((skill) => {
                        const sourceLabel =
                          skill.source === "workspace"
                            ? "工作区"
                            : skill.source === "mcp"
                              ? "MCP"
                              : "全局";
                        return (
                          <div
                            key={skill.id}
                            className="flex items-start justify-between gap-3 px-4 py-3.5"
                          >
                            <div className="min-w-0 flex-1">
                              <div className="flex flex-wrap items-center gap-2">
                                <span className="font-mono text-[12.5px] font-semibold text-ink">
                                  {skill.name}
                                </span>
                                <span className="rounded-full bg-canvas px-2 py-0.5 text-[10.5px] font-medium text-muted">
                                  {sourceLabel}
                                </span>
                              </div>
                              {skill.description && (
                                <div className="mt-1 text-[11.5px] leading-[1.6] text-muted">
                                  {skill.description}
                                </div>
                              )}
                            </div>
                            <button
                              type="button"
                              role="switch"
                              aria-checked={skill.enabled}
                              aria-label={`启用技能 ${skill.name}`}
                              onClick={() => void toggleSkill(skill.id, !skill.enabled)}
                              className={cn(
                                "relative mt-0.5 h-5 w-9 shrink-0 rounded-full transition",
                                skill.enabled ? "bg-brand" : "bg-line-strong",
                              )}
                            >
                              <span
                                className={cn(
                                  "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(20,18,14,0.25)] transition",
                                  skill.enabled ? "left-[18px]" : "left-0.5",
                                )}
                              />
                            </button>
                          </div>
                        );
                      })}
                    </div>
                  )}
                  <p className="mt-2 px-1 text-[11.5px] leading-[1.65] text-muted">
                    全局技能位于应用数据目录，工作区技能位于各文件夹的 .openwork/skills。
                  </p>
                </section>
              )}

              {activeSection === "runtime" && (
                <section className="mt-7">
                  <h3 className="mb-2.5 text-[13px] font-semibold text-ink">运行与内置工具</h3>
                  <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
                    <div className="flex items-center justify-between gap-4 px-4 py-3.5">
                      <div className="flex min-w-0 items-start gap-3">
                        <span className="mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg bg-canvas text-muted">
                          <SlidersHorizontal className="size-3.5" strokeWidth={1.8} />
                        </span>
                        <div>
                          <div className="text-[13px] font-medium text-ink">
                            单次任务最多工具轮次
                          </div>
                          <div className="mt-1 text-[11.5px] leading-[1.65] text-muted">
                            达到上限后任务会暂停，发送「继续」即可接着完成。
                          </div>
                        </div>
                      </div>
                      <input
                        type="number"
                        min={1}
                        max={30}
                        value={maxIterations}
                        onChange={(event) => setMaxIterations(event.target.value)}
                        className="w-20 shrink-0 rounded-xl border border-line bg-white px-2.5 py-2 text-center text-[12.5px] text-ink outline-none focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                      />
                    </div>

                    <div className="flex items-start justify-between gap-4 px-4 py-3.5">
                      <div className="flex min-w-0 items-start gap-3">
                        <span className="mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg bg-canvas text-muted">
                          <Globe className="size-3.5" strokeWidth={1.8} />
                        </span>
                        <div className="min-w-0 flex-1">
                          <div className="text-[13px] font-medium text-ink">联网搜索</div>
                          <div className="mt-1 text-[11.5px] leading-[1.65] text-muted">
                            允许 Agent 搜索网页并读取网页正文，查询与网址会发送给所选搜索服务；回答会附来源链接。
                          </div>
                          {webSearchEnabled && (
                            <div className="mt-2.5 space-y-2">
                              <select
                                aria-label="搜索提供商"
                                value={webSearchProvider}
                                onChange={(event) => {
                                  setWebSearchProvider(event.target.value as WebSearchProviderId);
                                  setWebSearchKey("");
                                  setClearWebSearchKey(false);
                                }}
                                className="w-full rounded-lg border border-line bg-white px-2.5 py-1.5 text-[12px] text-ink outline-none transition focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                              >
                                {WEB_SEARCH_PROVIDERS.map((provider) => (
                                  <option key={provider.id} value={provider.id}>
                                    {provider.name}
                                  </option>
                                ))}
                              </select>
                              <div className="flex items-center gap-2">
                                <input
                                  type="password"
                                  value={webSearchKey}
                                  autoComplete="off"
                                  aria-label={`${providerMeta.name} API Key`}
                                  placeholder={
                                    providerKeyHint && !clearWebSearchKey
                                      ? `已保存 ${providerKeyHint}，留空不变`
                                      : providerMeta.requiresKey
                                        ? `${providerMeta.name} API Key（必填）`
                                        : `${providerMeta.name} API Key（可选，留空使用免 Key 额度）`
                                  }
                                  onChange={(event) => setWebSearchKey(event.target.value)}
                                  className="min-w-0 flex-1 rounded-lg border border-line bg-white px-2.5 py-1.5 text-[12px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                                />
                                {providerKeyHint && !clearWebSearchKey && (
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setClearWebSearchKey(true);
                                      setWebSearchKey("");
                                    }}
                                    className="shrink-0 rounded-lg px-2 py-1 text-[11.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink"
                                  >
                                    清除
                                  </button>
                                )}
                              </div>
                            </div>
                          )}
                        </div>
                      </div>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={webSearchEnabled}
                        aria-label="联网搜索"
                        onClick={() => {
                          setWebSearchEnabled((value) => !value);
                          if (webSearchEnabled) {
                            setWebSearchKey("");
                            setClearWebSearchKey(false);
                          }
                        }}
                        className={cn(
                          "relative mt-0.5 h-5 w-9 shrink-0 rounded-full transition",
                          webSearchEnabled ? "bg-brand" : "bg-line-strong",
                        )}
                      >
                        <span
                          className={cn(
                            "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(20,18,14,0.25)] transition",
                            webSearchEnabled ? "left-[18px]" : "left-0.5",
                          )}
                        />
                      </button>
                    </div>

                    <div className="px-4 py-3.5">
                      <div className="mb-2 flex items-center justify-between gap-3">
                        <span className="text-[13px] font-medium text-ink">内置工具</span>
                        <span className="text-[10.5px] text-faint">
                          {bootstrap?.tools.length ?? 0} 个工具 · 进程内 MCP
                        </span>
                      </div>
                      <div className="scroll-thin max-h-[240px] space-y-2 overflow-y-auto pr-1">
                        {(bootstrap?.tools ?? []).map((tool) => (
                          <div
                            key={tool.name}
                            className="flex items-start gap-2.5 rounded-xl border border-line/70 bg-panel/70 px-3 py-2.5"
                          >
                            <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-brand/70" />
                            <div className="min-w-0">
                              <div className="font-mono text-[11.5px] font-semibold text-ink">
                                {tool.name}
                              </div>
                              <div className="mt-0.5 text-[11px] leading-[1.6] text-muted">
                                {tool.description}
                              </div>
                            </div>
                          </div>
                        ))}
                      </div>
                    </div>
                  </div>
                </section>
              )}
            </div>
          </div>

          {activeSection === "runtime" && (
            <div className="flex shrink-0 items-center justify-between gap-3 border-t border-line bg-panel/80 px-10 py-3.5">
              <div className="min-w-0 flex-1 text-[12px] leading-[1.5] text-danger">
                {error ?? ""}
              </div>
              <div className="flex shrink-0 gap-2">
                <button
                  type="button"
                  onClick={closeSettings}
                  disabled={saving}
                  className="rounded-xl border border-line bg-white px-4 py-2 text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-60"
                >
                  取消
                </button>
                <button
                  type="submit"
                  disabled={saving}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white shadow-[0_8px_20px_-10px_rgba(27,92,75,0.8)] transition hover:bg-brand-strong disabled:opacity-60"
                >
                  {saving && <Loader2 className="size-3.5 animate-spin" strokeWidth={2.2} />}
                  保存设置
                </button>
              </div>
            </div>
          )}
        </form>
      </div>

      {addOpen && <AddModelDialog onClose={() => setAddOpen(false)} />}
      {mcpImportOpen && (
        <McpImportDialog
          onClose={() => setMcpImportOpen(false)}
          onImported={(views) => {
            views.forEach(replaceMcpServer);
            setMcpImportOpen(false);
            void refreshSkills();
            const failed = views.filter((view) => view.status === "error").length;
            showToast(
              failed > 0 ? `已导入 ${views.length} 个服务，其中 ${failed} 个连接失败` : `已导入 ${views.length} 个 MCP 服务`,
              failed > 0 ? "error" : "info",
            );
          }}
        />
      )}
      {mcpDialogOpen && (
        <McpServerDialog
          onClose={() => setMcpDialogOpen(false)}
          onSaved={(view) => {
            replaceMcpServer(view);
            setMcpDialogOpen(false);
            void refreshSkills();
            showToast(view.status === "error" ? "已保存，但连接失败" : "MCP 服务已保存", view.status === "error" ? "error" : "info");
          }}
        />
      )}
      {editingMcp && (
        <McpServerDialog
          server={editingMcp}
          onClose={() => setEditingMcp(null)}
          onSaved={(view) => {
            replaceMcpServer(view);
            setEditingMcp(null);
            void refreshSkills();
            showToast(view.status === "error" ? "已保存，但连接失败" : "MCP 服务已更新", view.status === "error" ? "error" : "info");
          }}
        />
      )}
      {editingProvider && (
        <AddModelDialog
          provider={editingProvider}
          onClose={() => setEditingProvider(null)}
        />
      )}
    </>
  );
}
