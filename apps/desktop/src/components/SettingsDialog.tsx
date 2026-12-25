import { lazy, Suspense, useEffect, useMemo, useState, type ComponentType } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowLeft,
  BookOpen,
  CloudUpload,
  Copy,
  Cpu,
  FileJson,
  FolderKanban,
  FolderOpen,
  GitBranch,
  Globe,
  History,
  Image as ImageIcon,
  Loader2,
  Minus,
  Monitor,
  Moon,
  MousePointer2,
  Settings,
  Pencil,
  Plug,
  Plus,
  RefreshCw,
  Save,
  Search,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Sun,
  Trash2,
  Undo2,
  Upload,
} from "lucide-react";
import { AddModelDialog } from "./AddModelDialog";
import { McpImportDialog } from "./McpImportDialog";
import { MediaModelDialog } from "./MediaModelDialog";
import { McpServerDialog } from "./McpServerDialog";
import { RulesPanel } from "./RulesPanel";
import { api } from "../lib/api";
import {
  THINKING_EFFORT_OPTIONS,
  modelDisplayName,
  protocolLabel,
  providerModelLabel,
  resolveModelConfig,
} from "../lib/modelConfig";
import type {
  ConfigFileName,
  ConfigFilesView,
  GitSyncConfigView,
  HistoryStats,
  McpServerInput,
  McpServerView,
  MediaProvider,
  ModelConfig,
  ModelProvider,
  PermissionAction,
  PermissionConfig,
  RuntimeEnvironment,
  ThemeMode,
  ThinkingEffort,
  WebSearchProviderId,
} from "../lib/types";
import {
  cn,
  errorMessage,
  formatBytes,
  WEB_SEARCH_PROVIDERS,
  webSearchProviderMeta,
} from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

const API_TYPE_LABELS: Record<string, string> = {
  chat_completions: "Chat Completions API",
  responses: "Responses API",
  anthropic_messages: "Anthropic Messages API",
};

const CodeEditor = lazy(() =>
  import("./CodeEditor").then((module) => ({ default: module.CodeEditor })),
);

const CONFIG_FILES: { name: ConfigFileName; file: string; label: string }[] = [
  { name: "models", file: "models.json", label: "模型" },
  { name: "mcp", file: "mcp.json", label: "MCP" },
  { name: "skills", file: "skills.json", label: "技能" },
];

const SECTION_GROUPS = [
  {
    title: "基础设置",
    items: [
      {
        id: "general",
        label: "常规",
        keywords:
          "general 主题 外观 浅色 深色 暗色 亮色 夜间 跟随系统 theme dark light appearance 工作区 项目 会话 显示条数 侧边栏 展开 折叠 session limit sidebar 本地历史缓存 清理历史 history cache 会话 消息 删除",
        icon: Settings,
      },
    ],
  },
  {
    title: "智能体",
    items: [
      { id: "model", label: "模型", keywords: "模型服务 模型参数 接口 base url api key 上下文窗口 思考强度 会话标题 标题模型", icon: Cpu },
      {
        id: "media",
        label: "图视频生成",
        keywords:
          "图视频生成 内容生成 生图 生视频 图像生成 视频生成 图片 视频 生成模型 默认生图模型 默认生视频模型 seedream seedance qwen-image 万相 火山方舟 豆包 阿里云百炼 openai google",
        icon: ImageIcon,
      },
      {
        id: "rules",
        label: "规则与记忆",
        keywords: "规则 记忆 rule rules memory agents trae qoder opencode codebuddy claude 约束",
        icon: BookOpen,
      },
    ],
  },
  {
    title: "工具与扩展",
    items: [
      {
        id: "tools",
        label: "内置工具",
        keywords: "联网搜索 web exa tavily parallel firecrawl perplexity tinyfish 电脑控制 截屏 屏幕 鼠标 键盘 桌面 computer",
        icon: SlidersHorizontal,
      },
      { id: "mcp", label: "MCP连接器", keywords: "MCP 服务 连接器 外部服务 工具 server stdio http", icon: Plug },
      { id: "skills", label: "SKILL技能", keywords: "skill skills 技能库 模板", icon: Sparkles },
    ],
  },
  {
    title: "同步与备份",
    items: [
      {
        id: "git",
        label: "Git 同步",
        keywords: "git 同步 sync 备份 仓库 分支 私有 token 令牌 gitlab gitea gitee github",
        icon: GitBranch,
      },
      {
        id: "config",
        label: "配置文件",
        keywords: "配置文件 原始 json models mcp skills 编辑 查看 模型 服务 技能",
        icon: FileJson,
      },
    ],
  },
  {
    title: "安全与系统",
    items: [
      {
        id: "permissions",
        label: "权限",
        keywords: "工具权限 审批 allow ask deny 命令规则 permissions 文件操作 终端与进程 网络访问 电脑控制 外部工具",
        icon: ShieldCheck,
      },
      {
        id: "runtime",
        label: "运行环境",
        keywords: "本地运行环境 系统信息 运行时 依赖检测 诊断 python node git shell office",
        icon: Monitor,
      },
    ],
  },
] as const;

type SectionItem = (typeof SECTION_GROUPS)[number]["items"][number];
const SECTIONS: SectionItem[] = SECTION_GROUPS.flatMap<SectionItem>((group) => group.items);

const THEME_OPTIONS: {
  id: ThemeMode;
  label: string;
  icon: ComponentType<{ className?: string; strokeWidth?: number }>;
}[] = [
  { id: "light", label: "浅色", icon: Sun },
  { id: "dark", label: "深色", icon: Moon },
  { id: "system", label: "跟随系统", icon: Monitor },
];

const PERMISSION_GROUPS = [
  {
    title: "文件操作",
    rows: [
      { key: "file_write", label: "写入文件" },
      { key: "edit", label: "编辑文件" },
      { key: "file_move", label: "移动 / 重命名" },
      { key: "file_copy", label: "复制文件" },
      { key: "file_mkdir", label: "创建目录" },
      { key: "file_delete", label: "删除文件" },
    ],
  },
  {
    title: "终端与进程",
    rows: [
      { key: "terminal_run", label: "终端命令" },
      { key: "process_start", label: "后台进程" },
    ],
  },
  {
    title: "网络访问",
    rows: [
      { key: "web_search", label: "联网搜索" },
      { key: "web_fetch", label: "网页读取" },
    ],
  },
  {
    title: "浏览器",
    rows: [
      { key: "browser_snapshot", label: "页面快照" },
      { key: "browser_extract", label: "提取正文" },
      { key: "browser_*", label: "浏览器交互（通配）" },
    ],
  },
  {
    title: "电脑控制",
    rows: [
      { key: "screen_capture", label: "截屏" },
      { key: "mouse_*", label: "鼠标操作（通配）" },
      { key: "window_focus", label: "激活窗口" },
      { key: "key_press", label: "键盘按键" },
      { key: "type_text", label: "输入文本" },
    ],
  },
  {
    title: "内容生成",
    rows: [
      { key: "generate_image", label: "生成图片" },
      { key: "generate_video", label: "生成视频" },
    ],
  },
  { title: "外部工具", rows: [{ key: "mcp:*", label: "外部 MCP 工具（通配）" }] },
];

const PERMISSION_OPTIONS = [
  { value: "default", label: "跟随审批模式" },
  { value: "allow", label: "允许 allow" },
  { value: "ask", label: "询问 ask" },
  { value: "deny", label: "禁止 deny" },
];

const OS_LABELS: Record<string, string> = {
  windows: "Windows",
  macos: "macOS",
  linux: "Linux",
};

function osLabel(os: string) {
  return OS_LABELS[os] ?? os;
}

function environmentText(env: RuntimeEnvironment): string {
  const lines = [
    `系统：${osLabel(env.os)} (${env.arch})`,
    `Shell：${env.shell}`,
    `Node：${env.node ?? "未安装"}`,
    `Python：${env.python ? `${env.python.version}（${env.python.program}）` : "未安装"}`,
  ];
  if (env.python) {
    const parts = [];
    if (env.python.libraries.length > 0) {
      parts.push(`已安装：${env.python.libraries.join("、")}`);
    }
    if (env.python.missingLibraries.length > 0) {
      parts.push(`未安装：${env.python.missingLibraries.join("、")}`);
    }
    if (parts.length > 0) lines.push(`Office 库：${parts.join("；")}`);
  }
  lines.push(`Git：${env.git ?? "未安装"}`);
  return lines.join("\n");
}

function MissingTag() {
  return (
    <span className="rounded-full bg-amber-soft px-2 py-0.5 text-[10.5px] font-medium text-amber">
      未安装
    </span>
  );
}

function EnvRow({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex items-start gap-4 px-4 py-3">
      <span className="w-14 shrink-0 text-[12.5px] font-medium text-ink">{label}</span>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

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
  const mediaProviders = useAppStore((state) => state.mediaProviders);
  const loadModelProviders = useAppStore((state) => state.loadModelProviders);
  const deleteModelProvider = useAppStore((state) => state.deleteModelProvider);
  const saveModelProvider = useAppStore((state) => state.saveModelProvider);
  const deleteMediaProvider = useAppStore((state) => state.deleteMediaProvider);
  const setActiveMediaModel = useAppStore((state) => state.setActiveMediaModel);
  const setTitleModel = useAppStore((state) => state.setTitleModel);
  const closeSettings = useAppStore((state) => state.closeSettings);
  const clearHistory = useAppStore((state) => state.clearHistory);
  const saveSettings = useAppStore((state) => state.saveSettings);
  const setTheme = useAppStore((state) => state.setTheme);
  const setSkills = useAppStore((state) => state.setSkills);
  const showToast = useAppStore((state) => state.showToast);
  const settings = bootstrap?.settings;
  const theme = settings?.theme ?? "light";
  const mediaModelEntries = mediaProviders.flatMap((provider) =>
    provider.modelIds.map((modelId) => ({
      key: `${provider.id}:${modelId}`,
      providerId: provider.id,
      modelId,
      kind: provider.kind,
      label: modelDisplayName(provider, modelId),
    })),
  );
  const imageModelEntries = mediaModelEntries.filter((item) => item.kind === "image");
  const videoModelEntries = mediaModelEntries.filter((item) => item.kind === "video");
  const activeImageKey =
    settings?.activeImageProviderId && settings?.activeImageModelId
      ? `${settings.activeImageProviderId}:${settings.activeImageModelId}`
      : "";
  const activeVideoKey =
    settings?.activeVideoProviderId && settings?.activeVideoModelId
      ? `${settings.activeVideoProviderId}:${settings.activeVideoModelId}`
      : "";
  const titleModelEntries = modelProviders.flatMap((provider) =>
    provider.modelIds
      .filter(
        (modelId) =>
          resolveModelConfig(provider.modelConfigs[modelId], provider.baseUrl).kind === "chat",
      )
      .map((modelId) => ({
        key: `${provider.id}:${modelId}`,
        label: modelDisplayName(provider, modelId),
      })),
  );
  const activeTitleKey =
    settings?.titleProviderId && settings?.titleModelId
      ? `${settings.titleProviderId}:${settings.titleModelId}`
      : "";

  const [webSearchEnabled, setWebSearchEnabled] = useState(settings?.webSearchEnabled ?? false);
  const [computerControlEnabled, setComputerControlEnabled] = useState(
    settings?.computerControlEnabled ?? false,
  );
  const [sessionLimit, setSessionLimit] = useState(settings?.workspaceSessionLimit ?? 2);
  const [sessionLimitSaving, setSessionLimitSaving] = useState(false);
  const [webSearchProvider, setWebSearchProvider] = useState<WebSearchProviderId>(
    settings?.webSearchProvider ?? "exa",
  );
  const [webSearchKey, setWebSearchKey] = useState("");
  const [clearWebSearchKey, setClearWebSearchKey] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const initialSection = useAppStore((state) => state.initialSettingsSection);
  const [section, setSection] = useState<SectionItem["id"]>(initialSection);
  const [query, setQuery] = useState("");
  const visibleGroups = useMemo(() => {
    const q = query.trim().toLowerCase();
    return SECTION_GROUPS.map(({ title, items }) => ({
      title,
      items: items.filter((item) =>
        `${title} ${item.label} ${item.keywords}`.toLowerCase().includes(q),
      ),
    })).filter((group) => group.items.length > 0);
  }, [query]);
  const activeSection = visibleGroups.some(({ items }) => items.some((item) => item.id === section))
    ? section
    : (visibleGroups[0]?.items[0]?.id ?? section);
  const [addOpen, setAddOpen] = useState(false);
  const [editingProvider, setEditingProvider] = useState<ModelProvider | null>(null);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [mediaDialog, setMediaDialog] = useState<{
    kind: "image" | "video";
    provider: MediaProvider | null;
  } | null>(null);
  const [deletingMediaId, setDeletingMediaId] = useState<string | null>(null);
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
  const [permissions, setPermissions] = useState<PermissionConfig | null>(null);
  const [permissionsLoading, setPermissionsLoading] = useState(false);
  const [permissionsSaving, setPermissionsSaving] = useState(false);
  const [permissionsError, setPermissionsError] = useState<string | null>(null);
  const [runtimeEnv, setRuntimeEnv] = useState<RuntimeEnvironment | null>(null);
  const [runtimeEnvLoading, setRuntimeEnvLoading] = useState(false);
  const [runtimeEnvRefreshing, setRuntimeEnvRefreshing] = useState(false);
  const [runtimeEnvError, setRuntimeEnvError] = useState<string | null>(null);
  const [runtimeInstallBusy, setRuntimeInstallBusy] = useState(false);
  const [historyStats, setHistoryStats] = useState<HistoryStats | null>(null);
  const [historyLoading, setHistoryLoading] = useState(false);
  const [historyClearing, setHistoryClearing] = useState(false);
  const [confirmClearHistory, setConfirmClearHistory] = useState(false);
  const [gitConfig, setGitConfig] = useState<GitSyncConfigView | null>(null);
  const [gitLoading, setGitLoading] = useState(false);
  const [gitUsername, setGitUsername] = useState("");
  const [gitPassword, setGitPassword] = useState("");
  const [gitSyncKey, setGitSyncKey] = useState("");
  const [gitEmail, setGitEmail] = useState("");
  const [gitRepo, setGitRepo] = useState("");
  const [gitBranch, setGitBranch] = useState("main");
  const [gitTested, setGitTested] = useState(false);
  const [gitTesting, setGitTesting] = useState(false);
  const [gitSyncing, setGitSyncing] = useState(false);
  const [gitAutoSaving, setGitAutoSaving] = useState(false);
  const [gitMessage, setGitMessage] = useState<{
    tone: "ok" | "error";
    text: string;
  } | null>(null);
  const [configFiles, setConfigFiles] = useState<ConfigFilesView | null>(null);
  const [configName, setConfigName] = useState<ConfigFileName>("models");
  const [configDrafts, setConfigDrafts] = useState<Partial<Record<ConfigFileName, string>>>({});
  const [configLoading, setConfigLoading] = useState(false);
  const [configSaving, setConfigSaving] = useState(false);
  const [configMessage, setConfigMessage] = useState<{
    tone: "ok" | "error";
    text: string;
  } | null>(null);

  useEffect(() => {
    void loadModelProviders();
  }, [loadModelProviders]);

  useEffect(() => {
    if (activeSection !== "permissions" || permissions) return;
    let cancelled = false;
    setPermissionsLoading(true);
    api
      .getPermissions()
      .then((config) => {
        if (!cancelled) {
          setPermissions(config);
          setPermissionsError(null);
        }
      })
      .catch((caught) => {
        if (!cancelled) setPermissionsError(errorMessage(caught));
      })
      .finally(() => {
        if (!cancelled) setPermissionsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeSection, permissions]);

  const refreshRuntimeEnv = async () => {
    setRuntimeEnvRefreshing(true);
    setRuntimeEnvError(null);
    try {
      setRuntimeEnv(await api.getRuntimeEnvironment(true));
    } catch (caught) {
      setRuntimeEnvError(errorMessage(caught));
    } finally {
      setRuntimeEnvRefreshing(false);
    }
  };

  const installOfficeLibraries = async () => {
    if (runtimeInstallBusy) return;
    setRuntimeInstallBusy(true);
    setRuntimeEnvError(null);
    try {
      setRuntimeEnv(await api.installOfficeLibraries());
      showToast("Office 库已安装", "info");
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setRuntimeInstallBusy(false);
    }
  };

  const copyRuntimeEnv = async () => {
    if (!runtimeEnv) return;
    try {
      await api.writeClipboard(environmentText(runtimeEnv));
      showToast("环境信息已复制", "info");
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    }
  };

  const savePermissions = async () => {
    if (!permissions) return;
    setPermissionsSaving(true);
    setPermissionsError(null);
    try {
      const saved = await api.savePermissions(permissions);
      setPermissions(saved);
      showToast("权限规则已保存", "info");
    } catch (caught) {
      setPermissionsError(errorMessage(caught));
    } finally {
      setPermissionsSaving(false);
    }
  };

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
      .listSkills(useAppStore.getState().bootstrap?.activeWorkspaceId ?? null)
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

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    api
      .listenGitConfigUpdated(() => {
        api
          .listMcpServers()
          .then((servers) => {
            if (!cancelled) {
              setMcpServers(servers);
              setMcpError(null);
            }
          })
          .catch(() => {});
      })
      .then((stop) => {
        if (cancelled) stop();
        else unlisten = stop;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (activeSection !== "git" || gitConfig) return;
    let cancelled = false;
    setGitLoading(true);
    api
      .getGitSyncConfig()
      .then((view) => {
        if (cancelled) return;
        setGitConfig(view);
        setGitUsername(view.username);
        setGitEmail(view.email);
        setGitRepo(view.repo);
        setGitBranch(view.branch || "main");
        setGitSyncKey("");
        setGitMessage(null);
      })
      .catch((caught) => {
        if (!cancelled) setGitMessage({ tone: "error", text: errorMessage(caught) });
      })
      .finally(() => {
        if (!cancelled) setGitLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeSection, gitConfig]);

  const loadConfigFiles = async () => {
    setConfigLoading(true);
    try {
      setConfigFiles(await api.getConfigFiles());
      setConfigMessage(null);
    } catch (caught) {
      setConfigMessage({ tone: "error", text: errorMessage(caught) });
    } finally {
      setConfigLoading(false);
    }
  };

  useEffect(() => {
    if (activeSection !== "config" || configFiles) return;
    void loadConfigFiles();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeSection, configFiles]);

  const resetGitTest = () => {
    setGitTested(false);
    setGitMessage(null);
  };

  const gitCanTest =
    gitUsername.trim() !== "" &&
    gitEmail.trim() !== "" &&
    gitRepo.trim() !== "" &&
    (gitPassword.trim() !== "" || Boolean(gitConfig?.hasPassword));

  const runGitTest = async () => {
    if (!gitCanTest || gitTesting || gitSyncing) return;
    setGitTesting(true);
    setGitMessage(null);
    try {
      const result = await api.testGitSync({
        username: gitUsername.trim(),
        password: gitPassword.trim() || undefined,
        syncKey: gitSyncKey.trim() || undefined,
        email: gitEmail.trim(),
        repo: gitRepo.trim(),
        branch: gitBranch.trim(),
      });
      setGitConfig(result.config);
      setGitUsername(result.config.username);
      setGitEmail(result.config.email);
      setGitRepo(result.config.repo);
      setGitBranch(result.config.branch);
      setGitPassword("");
      setGitSyncKey("");
      setGitTested(true);
      setGitMessage({
        tone: "ok",
        text: `测试通过：${result.fullName}，目标分支 ${result.branch}`,
      });
    } catch (caught) {
      setGitTested(false);
      setGitMessage({ tone: "error", text: errorMessage(caught) });
    } finally {
      setGitTesting(false);
    }
  };

  const runGitSync = async () => {
    if (!gitTested || gitTesting || gitSyncing) return;
    setGitSyncing(true);
    setGitMessage({ tone: "ok", text: "同步中" });
    try {
      await api.syncGitConfig();
      setGitMessage({ tone: "ok", text: "已完成" });
    } catch (caught) {
      setGitMessage({ tone: "error", text: errorMessage(caught) });
    } finally {
      setGitSyncing(false);
    }
  };

  const toggleGitAutoSync = async (enabled: boolean) => {
    if (!gitConfig || gitAutoSaving) return;
    setGitAutoSaving(true);
    try {
      const view = await api.setGitAutoSync(enabled);
      setGitConfig(view);
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setGitAutoSaving(false);
    }
  };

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
      setSkills(await api.listSkills(useAppStore.getState().bootstrap?.activeWorkspaceId ?? null));
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setSkillsLoading(false);
    }
  };

  const configMeta = CONFIG_FILES.find((item) => item.name === configName) ?? CONFIG_FILES[0];
  const configText = configFiles ? (configDrafts[configName] ?? configFiles[configName]) : "";
  const configDirty = Boolean(
    configFiles &&
      configDrafts[configName] !== undefined &&
      configDrafts[configName] !== configFiles[configName],
  );
  const configSyntaxError = useMemo(() => {
    if (!configFiles) return null;
    try {
      JSON.parse(configText);
      return null;
    } catch (caught) {
      return errorMessage(caught);
    }
  }, [configFiles, configText]);

  const undoConfigDraft = () => {
    setConfigDrafts((prev) => {
      const next = { ...prev };
      delete next[configName];
      return next;
    });
    setConfigMessage(null);
  };

  const openConfigDir = async () => {
    try {
      await api.openConfigDir();
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    }
  };

  const formatConfigFile = () => {
    try {
      const formatted = `${JSON.stringify(JSON.parse(configText), null, 2)}\n`;
      setConfigDrafts((prev) => ({ ...prev, [configName]: formatted }));
      setConfigMessage(null);
    } catch (caught) {
      setConfigMessage({ tone: "error", text: `JSON 语法错误：${errorMessage(caught)}` });
    }
  };

  const saveConfigFile = async () => {
    if (!configFiles || configSaving || !configDirty) return;
    const text = configText;
    try {
      JSON.parse(text);
    } catch (caught) {
      setConfigMessage({ tone: "error", text: `JSON 语法错误：${errorMessage(caught)}` });
      return;
    }
    setConfigSaving(true);
    setConfigMessage(null);
    const name = configName;
    try {
      const settings = await api.saveConfigFile(name, text);
      const bootstrap = useAppStore.getState().bootstrap;
      if (bootstrap) {
        useAppStore.setState({ bootstrap: { ...bootstrap, settings } });
      }
      const stored = `${text.trimEnd()}\n`;
      setConfigFiles((prev) => (prev ? { ...prev, [name]: stored } : prev));
      setConfigDrafts((prev) => {
        const next = { ...prev };
        delete next[name];
        return next;
      });
      if (name === "models") {
        await loadModelProviders();
        void useAppStore.getState().refreshProviderBalances();
      } else {
        if (name === "mcp") {
          setMcpServers(await api.listMcpServers());
        }
        await refreshSkills();
      }
      setConfigMessage({
        tone: "ok",
        text: `${CONFIG_FILES.find((item) => item.name === name)?.file} 已保存`,
      });
    } catch (caught) {
      setConfigMessage({ tone: "error", text: errorMessage(caught) });
    } finally {
      setConfigSaving(false);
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
        !mediaDialog &&
        !mcpDialogOpen &&
        !mcpImportOpen &&
        !editingMcp
      ) {
        closeSettings();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [closeSettings, saving, addOpen, editingProvider, mediaDialog, mcpDialogOpen, mcpImportOpen, editingMcp]);

  useEffect(() => {
    if (activeSection !== "general") return;
    let cancelled = false;
    setConfirmClearHistory(false);
    setHistoryLoading(true);
    api
      .getHistoryStats()
      .then((stats) => {
        if (!cancelled) setHistoryStats(stats);
      })
      .catch((caught) => {
        if (!cancelled) showToast(errorMessage(caught), "error");
      })
      .finally(() => {
        if (!cancelled) setHistoryLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeSection, showToast]);

  const handleClearHistory = async () => {
    setHistoryClearing(true);
    try {
      await clearHistory();
      setHistoryStats({ count: 0, bytes: 0 });
      setConfirmClearHistory(false);
      showToast("本地历史已清理", "info");
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setHistoryClearing(false);
    }
  };

  useEffect(() => {
    if (activeSection !== "runtime" || runtimeEnv) return;
    let cancelled = false;
    setRuntimeEnvLoading(true);
    api
      .getRuntimeEnvironment()
      .then((env) => {
        if (cancelled) return;
        setRuntimeEnv(env);
        setRuntimeEnvError(null);
        setRuntimeEnvLoading(false);
      })
      .catch((caught) => {
        if (cancelled) return;
        setRuntimeEnvError(errorMessage(caught));
        setRuntimeEnvLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeSection, runtimeEnv]);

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
      modelConfigs[id] = resolveModelConfig(latest.modelConfigs[id], latest.baseUrl);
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
      modelConfigs[id] = resolveModelConfig(latest.modelConfigs[id], latest.baseUrl);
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

  const changeSessionLimit = async (next: number) => {
    const clamped = Math.max(1, Math.min(50, next));
    if (clamped === sessionLimit || sessionLimitSaving) return;
    const previous = sessionLimit;
    setSessionLimit(clamped);
    setSessionLimitSaving(true);
    try {
      await saveSettings({ workspaceSessionLimit: clamped });
    } catch (caught) {
      setSessionLimit(previous);
      showToast(errorMessage(caught), "error");
    } finally {
      setSessionLimitSaving(false);
    }
  };

  const providerMeta = webSearchProviderMeta(webSearchProvider);
  const providerKeyHint = settings?.webSearchApiKeyHints?.[webSearchProvider] ?? null;

  const handleSubmit = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (activeSection !== "tools") return;
    setError(null);
    setSaving(true);
    try {
      await saveSettings({
        webSearchEnabled,
        webSearchProvider,
        webSearchApiKey: webSearchKey.trim() || undefined,
        clearWebSearchApiKey: clearWebSearchKey,
        computerControlEnabled,
      });
      setWebSearchKey("");
      setClearWebSearchKey(false);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  };

  return (
    <>
      <div
        role="dialog"
        aria-label="设置"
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
              className="inline-flex items-center gap-1.5 rounded-lg px-2 py-1.5 text-[12.5px] font-medium text-ink-soft transition hover:bg-surface/70 hover:text-ink disabled:opacity-60"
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
                className="w-full rounded-xl border border-transparent bg-surface/55 py-2 pl-8 pr-3 text-[12.5px] text-ink outline-none transition placeholder:text-faint focus:border-line-strong/70 focus:bg-surface"
              />
            </div>
          </div>

          <nav aria-label="设置导航" className="scroll-thin min-h-0 flex-1 space-y-3 overflow-y-auto px-3 pb-4">
            {visibleGroups.map(({ title, items }) => (
              <div key={title} role="group" aria-label={title} className="space-y-0.5">
                <div className="px-2 pb-1.5 pt-1 text-[10.5px] font-semibold uppercase tracking-[0.12em] text-faint">
                  {title}
                </div>
                {items.map(({ id, icon: Icon, label }) => {
                  const active = id === activeSection;
                  return (
                    <button
                      key={id}
                      type="button"
                      aria-current={active ? "page" : undefined}
                      onClick={() => setSection(id)}
                      className={cn(
                        "flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left text-[13px] transition",
                        active
                          ? "bg-rail-strong font-semibold text-ink"
                          : "font-medium text-ink-soft hover:bg-surface/55",
                      )}
                    >
                      <Icon
                        className={cn("size-3.5 shrink-0", active ? "text-ink" : "text-muted")}
                        strokeWidth={1.8}
                      />
                      {label}
                    </button>
                  );
                })}
              </div>
            ))}
            {visibleGroups.length === 0 && (
              <div className="px-2 py-4 text-[12px] text-faint">没有匹配的设置项</div>
            )}
          </nav>
        </aside>

        <form
          onSubmit={(event) => void handleSubmit(event)}
          className="flex h-full min-w-0 flex-1 flex-col bg-panel"
        >
          <div key={activeSection} className="scroll-thin min-h-0 flex-1 overflow-y-auto">
            <div className="mx-auto w-full max-w-[860px] px-10 pb-8 pt-9">
              <h2 className="text-[22px] font-semibold tracking-[-0.02em] text-ink">
                {SECTIONS.find((item) => item.id === activeSection)?.label}
              </h2>

              {activeSection === "model" && (
                <section className="mt-7">
                  <div className="mb-2.5 flex items-center justify-between gap-3">
                    <h3 className="text-[13px] font-semibold text-ink">模型服务</h3>
                    <button
                      type="button"
                      onClick={() => setAddOpen(true)}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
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
                                <span className="inline-block rounded-full bg-canvas px-2 py-0.5 text-[10.5px] font-medium text-muted">
                                  {API_TYPE_LABELS[provider.apiType] ?? provider.apiType}
                                </span>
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
                                    aria-label={`编辑 ${providerModelLabel(provider)}`}
                                    title="编辑"
                                    className="rounded-lg p-1.5 text-faint transition hover:bg-canvas hover:text-ink"
                                  >
                                    <Pencil className="size-3.5" strokeWidth={1.8} />
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => setDeletingId(provider.id)}
                                    aria-label={`删除 ${providerModelLabel(provider)}`}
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
                                const displayName = modelDisplayName(provider, modelId);
                                const baseConfig = resolveModelConfig(
                                  provider.modelConfigs[modelId],
                                  provider.baseUrl,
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
                                    <div className="flex items-start justify-between gap-3">
                                      <div className="min-w-0">
                                        <div className="truncate text-[13px] font-semibold text-ink">
                                          {displayName}
                                        </div>
                                        {displayName !== modelId && (
                                          <div className="mt-0.5 truncate font-mono text-[11px] text-muted">
                                            {modelId}
                                          </div>
                                        )}
                                      </div>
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
                                                      : "border-line bg-surface text-muted hover:border-line-strong hover:text-ink-soft",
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

                  {titleModelEntries.length > 0 && (
                    <div className="mt-2.5 flex items-center justify-between gap-4 overflow-hidden rounded-2xl border border-line bg-surface px-4 py-3">
                      <div className="text-[12.5px] font-medium text-ink">会话标题模型</div>
                      <select
                        aria-label="会话标题模型"
                        value={activeTitleKey}
                        onChange={(event) => {
                          const value = event.target.value;
                          if (!value) {
                            void setTitleModel(null, null);
                            return;
                          }
                          const separator = value.indexOf(":");
                          if (separator <= 0) return;
                          void setTitleModel(
                            value.slice(0, separator),
                            value.slice(separator + 1),
                          );
                        }}
                        className="min-w-0 max-w-[320px] shrink rounded-lg border border-line bg-surface px-2 py-1.5 text-[12px] text-ink outline-none transition focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                      >
                        <option value="">跟随当前会话模型</option>
                        {titleModelEntries.map((entry) => (
                          <option key={entry.key} value={entry.key}>
                            {entry.label}
                          </option>
                        ))}
                      </select>
                    </div>
                  )}
                </section>
              )}

              {activeSection === "media" && (
                <section className="mt-7">
                  <div className="mb-2.5 flex items-center justify-between gap-3">
                    <h3 className="text-[13px] font-semibold text-ink">服务</h3>
                    <button
                      type="button"
                      onClick={() => setMediaDialog({ kind: "image", provider: null })}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                    >
                      <Plus className="size-3.5" strokeWidth={2} />
                      新建
                    </button>
                  </div>

                  {mediaProviders.length === 0 ? (
                    <div className="overflow-hidden rounded-2xl border border-line bg-surface">
                      <SettingRow
                        icon={ImageIcon}
                        title="还没有配置生成模型"
                        description="点击右上角「新建」配置接口协议与 Model ID。"
                      />
                    </div>
                  ) : (
                    <div className="space-y-2.5">
                      {mediaProviders.map((provider) => {
                        const deleting = deletingMediaId === provider.id;
                        const kindLabel = provider.kind === "image" ? "生图" : "生视频";
                        const protocol = protocolLabel(provider.protocol);
                        return (
                          <div
                            key={provider.id}
                            className="overflow-hidden rounded-2xl border border-line bg-surface"
                          >
                            <div className="flex items-start justify-between gap-3 px-4 py-3.5">
                              <div className="min-w-0">
                                <span className="inline-block rounded-full bg-canvas px-2 py-0.5 text-[10.5px] font-medium text-muted">
                                  {protocol ? `${kindLabel} · ${protocol}` : kindLabel}
                                </span>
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
                                    onClick={() => setDeletingMediaId(null)}
                                    className="rounded-lg px-2 py-1 text-[11.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink"
                                  >
                                    取消
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setDeletingMediaId(null);
                                      void deleteMediaProvider(provider.id);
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
                                    onClick={() =>
                                      setMediaDialog({ kind: provider.kind, provider })
                                    }
                                    aria-label={`编辑 ${providerModelLabel(provider)}`}
                                    title="编辑"
                                    className="rounded-lg p-1.5 text-faint transition hover:bg-canvas hover:text-ink"
                                  >
                                    <Pencil className="size-3.5" strokeWidth={1.8} />
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => setDeletingMediaId(provider.id)}
                                    aria-label={`删除 ${providerModelLabel(provider)}`}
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
                                const displayName = modelDisplayName(provider, modelId);
                                return (
                                  <div key={modelId} className="px-4 py-2.5">
                                    <div className="truncate text-[13px] font-semibold text-ink">
                                      {displayName}
                                    </div>
                                    {displayName !== modelId && (
                                      <div className="mt-0.5 truncate font-mono text-[11px] text-muted">
                                        {modelId}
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

                  {imageModelEntries.length + videoModelEntries.length > 0 && (
                    <div className="mt-2.5 divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
                      {[
                        {
                          kind: "image" as const,
                          entries: imageModelEntries,
                          activeKey: activeImageKey,
                          selectLabel: "默认生图模型",
                        },
                        {
                          kind: "video" as const,
                          entries: videoModelEntries,
                          activeKey: activeVideoKey,
                          selectLabel: "默认生视频模型",
                        },
                      ]
                        .filter((item) => item.entries.length > 0)
                        .map((item) => (
                          <div
                            key={item.kind}
                            className="flex items-center justify-between gap-4 px-4 py-3"
                          >
                            <div className="text-[12.5px] font-medium text-ink">
                              {item.selectLabel}
                            </div>
                            <select
                              aria-label={item.selectLabel}
                              value={item.activeKey}
                              onChange={(event) => {
                                const [providerId, modelId] = event.target.value.split(":");
                                if (providerId && modelId) {
                                  void setActiveMediaModel(item.kind, providerId, modelId);
                                }
                              }}
                              className="min-w-0 max-w-[320px] shrink rounded-lg border border-line bg-surface px-2 py-1.5 text-[12px] text-ink outline-none transition focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                            >
                              {item.entries.map((entry) => (
                                <option key={entry.key} value={entry.key}>
                                  {entry.label}
                                </option>
                              ))}
                            </select>
                          </div>
                        ))}
                    </div>
                  )}
                </section>
              )}

              {activeSection === "mcp" && (
                <section className="mt-7">
                  <div className="mb-2.5 flex items-center justify-between gap-3">
                    <h3 className="text-[13px] font-semibold text-ink">外部服务</h3>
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
                        className="rounded-lg border border-line bg-surface p-1.5 text-ink-soft transition hover:bg-canvas"
                      >
                        <RefreshCw
                          className={`size-3.5 ${mcpLoading ? "animate-spin" : ""}`}
                          strokeWidth={1.9}
                        />
                      </button>
                      <button
                        type="button"
                        onClick={() => setMcpImportOpen(true)}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                      >
                        <FileJson className="size-3.5" strokeWidth={1.9} />
                        导入 JSON
                      </button>
                      <button
                        type="button"
                        onClick={() => setMcpDialogOpen(true)}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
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
                                          "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(15,23,42,0.25)] transition",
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
                                              "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(15,23,42,0.25)] transition",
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
                    <h3 className="text-[13px] font-semibold text-ink">技能管理</h3>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => void refreshSkills()}
                        aria-label="刷新技能"
                        title="刷新"
                        className="rounded-lg border border-line bg-surface p-1.5 text-ink-soft transition hover:bg-canvas"
                      >
                        <RefreshCw
                          className={`size-3.5 ${skillsLoading ? "animate-spin" : ""}`}
                          strokeWidth={1.9}
                        />
                      </button>
                      <button
                        type="button"
                        onClick={() => void handleImportSkills()}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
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
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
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
                                  "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(15,23,42,0.25)] transition",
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

              {activeSection === "git" && (
                <section className="mt-7">
                  <div className="mb-2.5 flex items-center justify-between gap-3">
                    <h3 className="text-[13px] font-semibold text-ink">仓库与凭据</h3>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => void runGitTest()}
                        disabled={!gitCanTest || gitTesting || gitSyncing}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas disabled:cursor-default disabled:opacity-50"
                      >
                        {gitTesting ? (
                          <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
                        ) : (
                          <ShieldCheck className="size-3.5" strokeWidth={1.9} />
                        )}
                        测试
                      </button>
                      <button
                        type="button"
                        onClick={() => void runGitSync()}
                        disabled={!gitTested || gitTesting || gitSyncing}
                        title={gitTested ? undefined : "请先完成测试"}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-brand px-2.5 py-1.5 text-[12px] font-semibold text-white shadow-[0_8px_20px_-10px_rgba(63,109,246,0.8)] transition hover:bg-brand-strong disabled:cursor-default disabled:opacity-45 disabled:shadow-none"
                      >
                        {gitSyncing ? (
                          <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
                        ) : (
                          <CloudUpload className="size-3.5" strokeWidth={1.9} />
                        )}
                        一键同步
                      </button>
                    </div>
                  </div>

                  {gitLoading && !gitConfig ? (
                    <div className="flex items-center gap-2 rounded-2xl border border-line bg-surface px-4 py-5 text-[12.5px] text-muted">
                      <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
                      正在载入…
                    </div>
                  ) : (
                    <div className="grid grid-cols-2 gap-3 rounded-2xl border border-line bg-surface p-4">
                      <label className="flex min-w-0 flex-col gap-1.5">
                        <span className="text-[11.5px] font-medium text-muted">用户名</span>
                        <input
                          value={gitUsername}
                          autoComplete="username"
                          placeholder="用户名或账号"
                          aria-label="Git 用户名"
                          onChange={(event) => {
                            setGitUsername(event.target.value);
                            resetGitTest();
                          }}
                          className="w-full rounded-lg border border-line bg-panel px-2.5 py-1.5 text-[12px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                        />
                      </label>
                      <label className="flex min-w-0 flex-col gap-1.5">
                        <span className="text-[11.5px] font-medium text-muted">邮箱</span>
                        <input
                          value={gitEmail}
                          type="email"
                          autoComplete="email"
                          placeholder="you@example.com"
                          aria-label="Git 邮箱"
                          onChange={(event) => {
                            setGitEmail(event.target.value);
                            resetGitTest();
                          }}
                          className="w-full rounded-lg border border-line bg-panel px-2.5 py-1.5 text-[12px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                        />
                      </label>
                      <label className="flex min-w-0 flex-col gap-1.5">
                        <span className="text-[11.5px] font-medium text-muted">仓库</span>
                        <input
                          value={gitRepo}
                          placeholder="https://github.com/owner/repo.git"
                          aria-label="Git 仓库"
                          onChange={(event) => {
                            setGitRepo(event.target.value);
                            resetGitTest();
                          }}
                          className="w-full rounded-lg border border-line bg-panel px-2.5 py-1.5 text-[12px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                        />
                      </label>
                      <label className="flex min-w-0 flex-col gap-1.5">
                        <span className="text-[11.5px] font-medium text-muted">分支</span>
                        <input
                          value={gitBranch}
                          placeholder="main"
                          aria-label="Git 分支"
                          onChange={(event) => {
                            setGitBranch(event.target.value);
                            resetGitTest();
                          }}
                          className="w-full rounded-lg border border-line bg-panel px-2.5 py-1.5 text-[12px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                        />
                      </label>
                      <label className="col-span-2 flex min-w-0 flex-col gap-1.5">
                        <span className="text-[11.5px] font-medium text-muted">密码</span>
                        <input
                          value={gitPassword}
                          type="password"
                          autoComplete="off"
                          placeholder={
                            gitConfig?.hasPassword
                              ? `已保存 ${gitConfig.passwordHint ?? ""}，留空保持不变`
                              : "访问令牌或密码"
                          }
                          aria-label="Git 密码"
                          onChange={(event) => {
                            setGitPassword(event.target.value);
                            resetGitTest();
                          }}
                          className="w-full rounded-lg border border-line bg-panel px-2.5 py-1.5 text-[12px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                        />
                        <span className="text-[10.5px] leading-[1.5] text-faint">
                          使用访问令牌（Token）或密码访问仓库，仅保存于本机。
                        </span>
                      </label>
                      <label className="col-span-2 flex min-w-0 flex-col gap-1.5">
                        <span className="text-[11.5px] font-medium text-muted">加解密密钥</span>
                        <input
                          value={gitSyncKey}
                          type="password"
                          autoComplete="off"
                          placeholder={
                            gitConfig?.hasSyncKey
                              ? `已保存 ${gitConfig.syncKeyHint ?? ""}，留空保持不变`
                              : "用于加密和解密仓库中的 API Key"
                          }
                          aria-label="加解密密钥"
                          onChange={(event) => {
                            setGitSyncKey(event.target.value);
                            resetGitTest();
                          }}
                          className="w-full rounded-lg border border-line bg-panel px-2.5 py-1.5 text-[12px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                        />
                        <span className="text-[10.5px] leading-[1.5] text-faint">
                          仅保存在本机，不会同步到仓库；各设备填写同一密钥即可解密模型与 MCP 密钥。
                        </span>
                      </label>
                      <div className="col-span-2 flex items-center justify-between gap-3 border-t border-line/70 pt-3">
                        <span className="text-[12px] font-medium text-ink">自动同步</span>
                        <button
                          type="button"
                          role="switch"
                          aria-checked={Boolean(gitConfig?.autoSync)}
                          aria-label="自动同步"
                          disabled={gitAutoSaving}
                          onClick={() => void toggleGitAutoSync(!gitConfig?.autoSync)}
                          className={cn(
                            "relative h-5 w-9 shrink-0 rounded-full transition disabled:cursor-default disabled:opacity-60",
                            gitConfig?.autoSync ? "bg-brand" : "bg-line-strong",
                          )}
                        >
                          <span
                            className={cn(
                              "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(15,23,42,0.25)] transition",
                              gitConfig?.autoSync ? "left-[18px]" : "left-0.5",
                            )}
                          />
                        </button>
                      </div>
                    </div>
                  )}

                  {gitMessage && (
                    <div
                      className={cn(
                        "mt-3 rounded-xl px-3 py-2 text-[12px] leading-[1.6]",
                        gitMessage.tone === "ok"
                          ? "bg-brand-soft text-brand"
                          : "bg-danger-soft text-danger",
                      )}
                    >
                      {gitMessage.text}
                    </div>
                  )}

                  <p className="mt-2 px-1 text-[11.5px] leading-[1.65] text-muted">
                    同步内容：模型与图视频生成、MCP、技能、规则、留言板、机器人配置及对应文件，必须使用私有仓库。
                  </p>
                </section>
              )}

              {activeSection === "config" && (
                <section className="mt-7">
                  <div className="mb-2.5 flex flex-wrap items-center justify-between gap-3">
                    <div className="flex items-center gap-1 rounded-lg border border-line bg-surface p-0.5">
                      {CONFIG_FILES.map((item) => (
                        <button
                          key={item.name}
                          type="button"
                          onClick={() => {
                            setConfigName(item.name);
                            setConfigMessage(null);
                          }}
                          aria-pressed={configName === item.name}
                          className={cn(
                            "rounded-md px-2.5 py-1 text-[12px] font-medium transition",
                            configName === item.name
                              ? "bg-brand text-white"
                              : "text-muted hover:text-ink",
                          )}
                        >
                          {item.label}
                        </button>
                      ))}
                    </div>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => void openConfigDir()}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                      >
                        <FolderOpen className="size-3.5" strokeWidth={1.8} />
                        打开目录
                      </button>
                      <button
                        type="button"
                        onClick={undoConfigDraft}
                        disabled={!configDirty}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas disabled:cursor-default disabled:opacity-50"
                      >
                        <Undo2 className="size-3.5" strokeWidth={1.9} />
                        撤销
                      </button>
                      <button
                        type="button"
                        onClick={formatConfigFile}
                        disabled={!configFiles}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas disabled:cursor-default disabled:opacity-50"
                      >
                        格式化
                      </button>
                      <button
                        type="button"
                        onClick={() => void saveConfigFile()}
                        disabled={!configDirty || configSaving}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-brand px-2.5 py-1.5 text-[12px] font-semibold text-white shadow-[0_8px_20px_-10px_rgba(63,109,246,0.8)] transition hover:bg-brand-strong disabled:cursor-default disabled:opacity-45 disabled:shadow-none"
                      >
                        {configSaving ? (
                          <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
                        ) : (
                          <Save className="size-3.5" strokeWidth={1.9} />
                        )}
                        保存
                      </button>
                    </div>
                  </div>

                  {!configFiles ? (
                    <div className="flex items-center gap-2 rounded-2xl border border-line bg-surface px-4 py-5 text-[12.5px] text-muted">
                      {configLoading ? (
                        <>
                          <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
                          正在载入…
                        </>
                      ) : (
                        <>
                          <span className="flex-1">未能读取配置文件</span>
                          <button
                            type="button"
                            onClick={() => void loadConfigFiles()}
                            className="rounded-lg border border-line bg-surface px-2.5 py-1 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
                          >
                            重试
                          </button>
                        </>
                      )}
                    </div>
                  ) : (
                    <div className="overflow-hidden rounded-2xl border border-line bg-surface">
                      <div className="flex items-center justify-between gap-3 border-b border-line px-4 py-2">
                        <span className="font-mono text-[12px] font-semibold text-ink">
                          {configMeta.file}
                        </span>
                        <span
                          className={cn(
                            "text-[11px]",
                            configSyntaxError ? "text-danger" : "text-muted",
                          )}
                        >
                          {configSyntaxError ? "语法错误" : configDirty ? "未保存" : "已保存"}
                        </span>
                      </div>
                      <div className="flex h-[380px] min-h-0 flex-col">
                        <Suspense
                          fallback={
                            <div className="flex flex-1 items-center justify-center gap-2 text-[12px] text-muted">
                              <Loader2 className="size-4 animate-spin" />
                              正在加载编辑器…
                            </div>
                          }
                        >
                          <CodeEditor
                            key={configName}
                            path={configMeta.file}
                            value={configText}
                            ariaLabel={`编辑 ${configMeta.file}`}
                            onChange={(next) => {
                              setConfigDrafts((prev) => ({ ...prev, [configName]: next }));
                              if (configMessage?.tone === "error") setConfigMessage(null);
                            }}
                          />
                        </Suspense>
                      </div>
                    </div>
                  )}

                  {configSyntaxError ? (
                    <div className="mt-3 rounded-xl bg-danger-soft px-3 py-2 text-[12px] leading-[1.6] text-danger">
                      JSON 语法错误：{configSyntaxError}
                    </div>
                  ) : (
                    configMessage && (
                      <div
                        className={cn(
                          "mt-3 rounded-xl px-3 py-2 text-[12px] leading-[1.6]",
                          configMessage.tone === "ok"
                            ? "bg-brand-soft text-brand"
                            : "bg-danger-soft text-danger",
                        )}
                      >
                        {configMessage.text}
                      </div>
                    )
                  )}

                  <p className="mt-2 px-1 text-[11.5px] leading-[1.65] text-muted">
                    保存后立即生效；模型与 MCP 中的密钥加密存储。
                  </p>
                </section>
              )}

              {activeSection === "rules" && <RulesPanel />}

              {activeSection === "tools" && (
                <section className="mt-7">
                  <h3 className="mb-2.5 text-[13px] font-semibold text-ink">工具开关</h3>
                  <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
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
                                className="w-full rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] text-ink outline-none transition focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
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
                                  className="min-w-0 flex-1 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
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
                            "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(15,23,42,0.25)] transition",
                            webSearchEnabled ? "left-[18px]" : "left-0.5",
                          )}
                        />
                      </button>
                    </div>

                    <div className="flex items-start justify-between gap-4 px-4 py-3.5">
                      <div className="flex min-w-0 items-start gap-3">
                        <span className="mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg bg-canvas text-muted">
                          <MousePointer2 className="size-3.5" strokeWidth={1.8} />
                        </span>
                        <div className="min-w-0 flex-1">
                          <div className="text-[13px] font-medium text-ink">电脑控制</div>
                          <div className="mt-1 text-[11.5px] leading-[1.65] text-muted">
                            允许 Agent 截屏、切换窗口并模拟鼠标键盘操作本机；点击与输入等操作按审批模式确认。
                          </div>
                        </div>
                      </div>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={computerControlEnabled}
                        aria-label="电脑控制"
                        onClick={() => setComputerControlEnabled((value) => !value)}
                        className={cn(
                          "relative mt-0.5 h-5 w-9 shrink-0 rounded-full transition",
                          computerControlEnabled ? "bg-brand" : "bg-line-strong",
                        )}
                      >
                        <span
                          className={cn(
                            "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(15,23,42,0.25)] transition",
                            computerControlEnabled ? "left-[18px]" : "left-0.5",
                          )}
                        />
                      </button>
                    </div>
                  </div>

                  <div className="mb-2.5 mt-7 flex items-center justify-between gap-3">
                    <h3 className="text-[13px] font-semibold text-ink">工具列表</h3>
                    <span className="text-[10.5px] text-faint">
                      {bootstrap?.tools.length ?? 0} 个工具 · 进程内 MCP
                    </span>
                  </div>
                  <div className="overflow-hidden rounded-2xl border border-line bg-surface">
                    <div className="px-4 py-3.5">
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

              {activeSection === "runtime" && (
                <section className="mt-7">
                  <div className="mb-2.5 flex items-center justify-between gap-3">
                    <h3 className="text-[13px] font-semibold text-ink">系统信息</h3>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => void copyRuntimeEnv()}
                        disabled={!runtimeEnv}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-50"
                      >
                        <Copy className="size-3.5" strokeWidth={1.9} />
                        复制诊断信息
                      </button>
                      <button
                        type="button"
                        onClick={() => void refreshRuntimeEnv()}
                        disabled={runtimeEnvRefreshing || runtimeEnvLoading}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-50"
                      >
                        <RefreshCw
                          className={cn(
                            "size-3.5",
                            (runtimeEnvRefreshing || runtimeEnvLoading) && "animate-spin",
                          )}
                          strokeWidth={1.9}
                        />
                        重新检测
                      </button>
                    </div>
                  </div>
                  {runtimeEnvLoading && !runtimeEnv && (
                    <div className="flex items-center gap-2 rounded-2xl border border-line bg-surface px-4 py-5 text-[12.5px] text-muted">
                      <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
                      正在检测…
                    </div>
                  )}
                  {runtimeEnv && (
                    <>
                      <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
                          <EnvRow label="系统">
                            <span className="font-mono text-[11.5px] text-ink-soft">
                              {osLabel(runtimeEnv.os)} · {runtimeEnv.arch}
                            </span>
                          </EnvRow>
                          <EnvRow label="Shell">
                            <span className="break-all font-mono text-[11.5px] text-ink-soft">
                              {runtimeEnv.shell}
                            </span>
                          </EnvRow>
                      </div>
                      <h3 className="mb-2.5 mt-7 text-[13px] font-semibold text-ink">运行时</h3>
                      <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
                          <EnvRow label="Node">
                            {runtimeEnv.node ? (
                              <span className="font-mono text-[11.5px] text-ink-soft">
                                {runtimeEnv.node}
                              </span>
                            ) : (
                              <MissingTag />
                            )}
                          </EnvRow>
                          <EnvRow label="Python">
                            {runtimeEnv.python ? (
                              <div className="flex flex-wrap items-center gap-2">
                                <span className="font-mono text-[11.5px] text-ink-soft">
                                  {runtimeEnv.python.version}
                                </span>
                                <span className="font-mono text-[10.5px] text-faint">
                                  {runtimeEnv.python.program}
                                </span>
                              </div>
                            ) : (
                              <MissingTag />
                            )}
                          </EnvRow>
                      </div>
                      <h3 className="mb-2.5 mt-7 text-[13px] font-semibold text-ink">依赖检测</h3>
                      <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
                          {runtimeEnv.python && (runtimeEnv.python.libraries.length > 0 ||
                            runtimeEnv.python.missingLibraries.length > 0) && (
                            <EnvRow label="Office 库">
                              <div className="flex flex-wrap items-center gap-1.5">
                                    {runtimeEnv.python.libraries.map((lib) => (
                                      <span
                                        key={lib}
                                        className="rounded-md bg-brand-soft px-1.5 py-0.5 text-[10.5px] font-medium text-brand"
                                      >
                                        {lib}
                                      </span>
                                    ))}
                                    {runtimeEnv.python.missingLibraries.map((lib) => (
                                      <span
                                        key={lib}
                                        className="rounded-md border border-dashed border-line px-1.5 py-0.5 text-[10.5px] text-faint"
                                      >
                                        {lib} 未安装
                                      </span>
                                    ))}
                                    {runtimeEnv.python.missingLibraries.length > 0 && (
                                      <button
                                        type="button"
                                        disabled={runtimeInstallBusy}
                                        onClick={() => void installOfficeLibraries()}
                                        className="inline-flex items-center gap-1 rounded-lg border border-line bg-surface px-2 py-1 text-[11px] font-medium text-ink-soft transition hover:border-brand/40 hover:text-brand disabled:cursor-default disabled:opacity-60"
                                      >
                                        {runtimeInstallBusy && (
                                          <Loader2 className="size-3 animate-spin" strokeWidth={2.2} />
                                        )}
                                        一键安装
                                      </button>
                                    )}
                              </div>
                            </EnvRow>
                          )}
                          <EnvRow label="Git">
                            {runtimeEnv.git ? (
                              <span className="font-mono text-[11.5px] text-ink-soft">
                                {runtimeEnv.git}
                              </span>
                            ) : (
                              <MissingTag />
                            )}
                          </EnvRow>
                      </div>
                    </>
                  )}
                  {runtimeEnvError && (
                    <div className="px-4 py-5 text-[12px] text-danger">{runtimeEnvError}</div>
                  )}
                </section>
              )}

              {activeSection === "general" && (
                <section className="mt-7">
                  <h3 className="mb-2.5 text-[13px] font-semibold text-ink">主题</h3>
                  <div className="grid max-w-[460px] grid-cols-3 gap-2.5">
                    {THEME_OPTIONS.map((option) => {
                      const Icon = option.icon;
                      const active = theme === option.id;
                      return (
                        <button
                          key={option.id}
                          type="button"
                          aria-pressed={active}
                          onClick={() => void setTheme(option.id)}
                          className={cn(
                            "flex flex-col items-center gap-2 rounded-xl border px-3 py-4 text-[12.5px] font-medium transition",
                            active
                              ? "border-brand bg-brand-soft text-brand"
                              : "border-line bg-surface text-ink-soft hover:border-line-strong hover:text-ink",
                          )}
                        >
                          <Icon className="size-4.5" strokeWidth={1.8} />
                          {option.label}
                        </button>
                      );
                    })}
                  </div>

                  <div className="mt-7 flex items-center gap-3 rounded-2xl border border-line bg-surface px-4 py-3.5">
                    <span className="flex size-7 shrink-0 items-center justify-center rounded-lg bg-canvas text-muted">
                      <FolderKanban className="size-3.5" strokeWidth={1.8} />
                    </span>
                    <div className="min-w-0 flex-1">
                      <h3 className="text-[13px] font-semibold text-ink">工作区会话</h3>
                      <div className="mt-0.5 text-[11.5px] text-muted">
                        每个工作区只显示最新的几条会话
                      </div>
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      <button
                        type="button"
                        aria-label="减少会话显示条数"
                        disabled={sessionLimitSaving || sessionLimit <= 1}
                        onClick={() => void changeSessionLimit(sessionLimit - 1)}
                        className="flex size-7 items-center justify-center rounded-lg border border-line bg-white text-ink-soft transition hover:bg-canvas disabled:cursor-default disabled:opacity-40"
                      >
                        <Minus className="size-3.5" strokeWidth={2} />
                      </button>
                      <span
                        aria-live="polite"
                        className="w-11 text-center text-[12.5px] font-semibold tabular-nums text-ink"
                      >
                        {sessionLimit} 条
                      </span>
                      <button
                        type="button"
                        aria-label="增加会话显示条数"
                        disabled={sessionLimitSaving || sessionLimit >= 50}
                        onClick={() => void changeSessionLimit(sessionLimit + 1)}
                        className="flex size-7 items-center justify-center rounded-lg border border-line bg-white text-ink-soft transition hover:bg-canvas disabled:cursor-default disabled:opacity-40"
                      >
                        <Plus className="size-3.5" strokeWidth={2} />
                      </button>
                    </div>
                  </div>

                  <div className="mt-7 flex items-center gap-3 rounded-2xl border border-line bg-surface px-4 py-3.5">
                    <span className="flex size-7 shrink-0 items-center justify-center rounded-lg bg-canvas text-muted">
                      <History className="size-3.5" strokeWidth={1.8} />
                    </span>
                    <h3 className="shrink-0 text-[13px] font-semibold text-ink">本地历史</h3>
                    <div className="flex min-w-0 flex-1 items-center justify-between gap-3">
                      <span className="text-[11.5px] text-muted" aria-live="polite">
                        {confirmClearHistory
                          ? "将删除本机全部会话与消息"
                          : historyStats
                            ? `${historyStats.count} 条，约 ${formatBytes(historyStats.bytes)}`
                            : historyLoading
                              ? "正在统计…"
                              : "—"}
                      </span>
                      {confirmClearHistory ? (
                        <div className="flex shrink-0 items-center gap-1">
                          <button
                            type="button"
                            disabled={historyClearing}
                            onClick={() => setConfirmClearHistory(false)}
                            className="rounded-lg px-2 py-1 text-[11.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-60"
                          >
                            取消
                          </button>
                          <button
                            type="button"
                            disabled={historyClearing}
                            onClick={() => void handleClearHistory()}
                            className="inline-flex items-center gap-1 rounded-lg bg-danger px-2 py-1 text-[11.5px] font-medium text-white transition hover:brightness-95 disabled:opacity-60"
                          >
                            {historyClearing && (
                              <Loader2 className="size-3 animate-spin" strokeWidth={2.2} />
                            )}
                            确认清理
                          </button>
                        </div>
                      ) : (
                        <button
                          type="button"
                          disabled={historyClearing || !historyStats || historyStats.count === 0}
                          onClick={() => setConfirmClearHistory(true)}
                          className="shrink-0 rounded-lg border border-line bg-white px-2.5 py-1.5 text-[11.5px] font-medium text-ink-soft transition hover:border-danger/30 hover:bg-danger-soft hover:text-danger disabled:cursor-default disabled:opacity-50 disabled:hover:border-line disabled:hover:bg-white disabled:hover:text-ink-soft"
                        >
                          清理历史
                        </button>
                      )}
                    </div>
                  </div>
                </section>
              )}

              {activeSection === "permissions" && (
                <section className="mt-7 space-y-5">
                  {permissionsLoading && (
                    <div className="flex items-center gap-2 rounded-2xl border border-line bg-surface px-4 py-5 text-[12.5px] text-muted">
                      <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
                      正在载入权限规则…
                    </div>
                  )}
                  {permissions && PERMISSION_GROUPS.map(({ title, rows }) => (
                    <div key={title}>
                      <h3 className="mb-2.5 text-[13px] font-semibold text-ink">{title}</h3>
                      <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
                        {rows.map((row) => (
                          <div
                            key={row.key}
                            className="flex items-center justify-between gap-4 px-4 py-3"
                          >
                            <div className="min-w-0">
                              <div className="text-[12.5px] font-medium text-ink">{row.label}</div>
                              <div className="mt-0.5 font-mono text-[10.5px] text-faint">
                                {row.key}
                              </div>
                            </div>
                            <select
                              aria-label={`${row.key} 权限`}
                              value={permissions.tools[row.key] ?? "default"}
                              onChange={(event) => {
                                const value = event.target.value;
                                setPermissions((prev) => {
                                  if (!prev) return prev;
                                  const tools = { ...prev.tools };
                                  if (value === "default") delete tools[row.key];
                                  else tools[row.key] = value as PermissionAction;
                                  return { ...prev, tools };
                                });
                              }}
                              className="shrink-0 rounded-lg border border-line bg-surface px-2 py-1.5 text-[12px] text-ink outline-none transition focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                            >
                              {PERMISSION_OPTIONS.map((option) => (
                                <option key={option.value} value={option.value}>
                                  {option.label}
                                </option>
                              ))}
                            </select>
                          </div>
                        ))}
                      </div>
                    </div>
                  ))}

                  {permissions && (
                    <div>
                      <div className="mb-2.5 flex items-center justify-between gap-3">
                        <h3 className="text-[13px] font-semibold text-ink">命令规则</h3>
                        <button
                          type="button"
                          onClick={() =>
                            setPermissions((prev) =>
                              prev
                                ? {
                                    ...prev,
                                    commandRules: [
                                      ...prev.commandRules,
                                      { pattern: "", decision: "ask" },
                                    ],
                                  }
                                : prev,
                            )
                          }
                          className="inline-flex items-center gap-1 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[11.5px] font-medium text-ink-soft transition hover:bg-canvas"
                        >
                          <Plus className="size-3.5" strokeWidth={2} />
                          添加规则
                        </button>
                      </div>
                      <p className="mb-2 text-[11.5px] leading-[1.6] text-muted">
                        按正则匹配完整命令；禁止规则不可被“完全访问”模式绕过。
                      </p>
                      {permissions.commandRules.length === 0 ? (
                        <div className="rounded-xl border border-dashed border-line bg-panel/50 px-4 py-4 text-center text-[12px] text-faint">
                          还没有命令规则
                        </div>
                      ) : (
                        <div className="space-y-2">
                          {permissions.commandRules.map((rule, index) => (
                            <div
                              key={index}
                              className="flex items-center gap-2 rounded-xl border border-line bg-surface px-3 py-2"
                            >
                              <input
                                value={rule.pattern}
                                placeholder="例如 ^git (status|diff|log)"
                                aria-label="命令规则正则"
                                onChange={(event) =>
                                  setPermissions((prev) => {
                                    if (!prev) return prev;
                                    const commandRules = prev.commandRules.map((item, i) =>
                                      i === index ? { ...item, pattern: event.target.value } : item,
                                    );
                                    return { ...prev, commandRules };
                                  })
                                }
                                className="min-w-0 flex-1 rounded-lg border border-line bg-surface px-2.5 py-1.5 font-mono text-[11.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                              />
                              <select
                                aria-label="规则决策"
                                value={rule.decision}
                                onChange={(event) =>
                                  setPermissions((prev) => {
                                    if (!prev) return prev;
                                    const commandRules = prev.commandRules.map((item, i) =>
                                      i === index
                                        ? { ...item, decision: event.target.value as PermissionAction }
                                        : item,
                                    );
                                    return { ...prev, commandRules };
                                  })
                                }
                                className="shrink-0 rounded-lg border border-line bg-surface px-2 py-1.5 text-[12px] text-ink outline-none transition focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                              >
                                <option value="allow">允许</option>
                                <option value="ask">询问</option>
                                <option value="deny">禁止</option>
                              </select>
                              <button
                                type="button"
                                title="删除规则"
                                aria-label="删除规则"
                                onClick={() =>
                                  setPermissions((prev) =>
                                    prev
                                      ? {
                                          ...prev,
                                          commandRules: prev.commandRules.filter(
                                            (_, i) => i !== index,
                                          ),
                                        }
                                      : prev,
                                  )
                                }
                                className="flex size-7 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-danger-soft hover:text-danger"
                              >
                                <Trash2 className="size-3.5" strokeWidth={1.8} />
                              </button>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}

                  {permissionsError && (
                    <div className="text-[12px] leading-[1.6] text-danger">{permissionsError}</div>
                  )}

                  <div className="flex items-center justify-between gap-4">
                    <div className="min-w-0 text-[11.5px] leading-[1.6] text-faint">
                      保存到应用数据目录的 permissions.json；审批弹窗里的“始终允许”也会写入这里。
                    </div>
                    <button
                      type="button"
                      onClick={() => void savePermissions()}
                      disabled={!permissions || permissionsSaving}
                      className="inline-flex shrink-0 items-center gap-1.5 rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white shadow-[0_8px_20px_-10px_rgba(63,109,246,0.8)] transition hover:bg-brand-strong disabled:opacity-60"
                    >
                      {permissionsSaving && (
                        <Loader2 className="size-3.5 animate-spin" strokeWidth={2.2} />
                      )}
                      保存权限规则
                    </button>
                  </div>
                </section>
              )}
            </div>
          </div>

          {activeSection === "tools" && (
            <div className="flex shrink-0 items-center justify-between gap-3 border-t border-line bg-panel/80 px-10 py-3.5">
              <div className="min-w-0 flex-1 text-[12px] leading-[1.5] text-danger">
                {error ?? ""}
              </div>
              <div className="flex shrink-0 gap-2">
                <button
                  type="button"
                  onClick={closeSettings}
                  disabled={saving}
                  className="rounded-xl border border-line bg-surface px-4 py-2 text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-60"
                >
                  取消
                </button>
                <button
                  type="submit"
                  disabled={saving}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white shadow-[0_8px_20px_-10px_rgba(63,109,246,0.8)] transition hover:bg-brand-strong disabled:opacity-60"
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
      {mediaDialog && (
        <MediaModelDialog
          kind={mediaDialog.kind}
          provider={mediaDialog.provider}
          onClose={() => setMediaDialog(null)}
        />
      )}
    </>
  );
}
