import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { resolveModelConfig } from "./modelConfig";
import { RULE_PROVIDERS } from "./ruleProviders";
import type {
  AgentEvent,
  Artifact,
  ArtifactPreview,
  AuditEntry,
  Bootstrap,
  BotDetail,
  BotInput,
  BotRoutine,
  BotRun,
  BotView,
  CatalogProvider,
  CreateWorkspaceInput,
  FetchModelsInput,
  FileChange,
  FileChangeDiff,
  DiffHunk,
  DiffLine,
  GitAutoSyncEvent,
  GitBranchInfo,
  GitSyncConfigView,
  GitSyncInput,
  HistoryStats,
  MediaProvider,
  MediaProviderInput,
  MemoItem,
  Message,
  MessageAttachment,
  ModelConfig,
  ModelProvider,
  ModelProviderInput,
  ProviderBalance,
  PublicSettings,
  RuleProviderInfo,
  RuleView,
  RulesState,
  SaveRuleInput,
  SaveRuleProviderInput,
  SearchHit,
  SendMessageResult,
  Session,
  SessionDetail,
  SettingsInput,
  Task,
  TaskStep,
  ToolInfo,
  UpdateWorkspaceInput,
  VerifyMediaProviderInput,
  VerifyModelProviderInput,
  WebSearchProviderId,
  Workspace,
  WorkspaceEntry,
  WorkspaceListing,
  WorkspaceFile,
  WorkspaceWriteResult,
} from "./types";

export interface MockApproval {
  approvalId: string;
  sessionId: string;
  taskId: string;
  stepId: string;
  command: string;
  cwd: string;
  reason?: string | null;
  approved?: boolean;
}

export interface MockState {
  workspaces: Workspace[];
  activeWorkspaceId: string | null;
  modelProviders: ModelProvider[];
  mediaProviders: MediaProvider[];
  settings: PublicSettings;
  sessions: Session[];
  messages: Record<string, Message[]>;
  tasks: Record<string, Task[]>;
  artifacts: Record<string, Artifact[]>;
  audit: Record<string, AuditEntry[]>;
  files: Record<string, string>;
  dirs: string[];
  approvals: MockApproval[];
  gitBranches: Record<string, { current: string; branches: string[] }>;
  exports: { path: string; content: string }[];
  calls: { command: string; args: Record<string, unknown> }[];
  fileDiffs: Record<string, DiffHunk[]>;
  bots: BotView[];
  globalRules: RuleView[];
  ruleProviders: RuleProviderInfo[];
  memoItems: MemoItem[];
}

declare global {
  interface Window {
    __openworkMock?: {
      state: MockState;
      emitEvent: (event: AgentEvent) => Promise<void>;
      emitGitAutoSync: (event: GitAutoSyncEvent) => Promise<void>;
      requestApproval: (request: Omit<MockApproval, "approved">) => Promise<void>;
    };
  }
}

const WORKSPACE_ID = "ws-demo";
const WORKSPACE = "/Users/demo/workspace";
const NOW = "2026-12-19T09:30:00.000Z";

const TOOLS: ToolInfo[] = [
  { name: "file_list", description: "列出工作区内的目录与文件" },
  { name: "file_read", description: "读取工作区内的文本文件" },
  { name: "file_write", description: "写入或创建文本文件" },
  { name: "edit", description: "按精确片段替换修改已有文本文件" },
  { name: "file_move", description: "移动或重命名文件与目录" },
  { name: "file_copy", description: "复制文件与目录" },
  { name: "file_delete", description: "删除文件或目录（需审批）" },
  { name: "file_mkdir", description: "创建目录" },
  { name: "grep", description: "按正则表达式搜索工作区文本内容" },
  { name: "glob", description: "按通配符查找工作区文件路径" },
  { name: "explore", description: "子代理只读调查并返回结论" },
  { name: "terminal_run", description: "在工作区运行终端命令（需审批）" },
  { name: "web_search", description: "联网搜索网页并返回摘要与来源链接" },
  { name: "web_fetch", description: "读取网页正文并转换为 Markdown" },
];

function offsetIso(seconds: number): string {
  return new Date(Date.parse(NOW) + seconds * 1000).toISOString();
}

const MOCK_CATALOG: CatalogProvider[] = [
  {
    id: "deepseek",
    name: "DeepSeek",
    apiType: "chat_completions",
    baseUrl: "https://api.deepseek.com",
    models: [
      {
        id: "deepseek-flash",
        name: "DeepSeek V4.1 Flash",
        vision: true,
        reasoning: true,
        context: 1048576,
        efforts: ["low", "high", "max"],
      },
      {
        id: "deepseek-v4-pro",
        name: "DeepSeek V4 Pro",
        vision: false,
        reasoning: true,
        context: 262144,
        efforts: ["low", "high", "max"],
      },
    ],
  },
  {
    id: "opencode-go",
    name: "OpenCode Go",
    apiType: "chat_completions",
    baseUrl: "https://opencode.ai/inference/go/openai/v1",
    models: [
      {
        id: "grok-4.7",
        name: "Grok 4.7",
        vision: true,
        reasoning: true,
        context: 500000,
        efforts: ["low", "medium", "high", "xhigh", "max"],
      },
    ],
  },
  {
    id: "anthropic",
    name: "Anthropic",
    apiType: "anthropic_messages",
    baseUrl: "https://api.anthropic.com",
    models: [
      {
        id: "claude-sonnet-4-5",
        name: "Claude Sonnet 4.5",
        vision: true,
        reasoning: true,
        context: 200000,
        efforts: ["low", "medium", "high", "max"],
      },
      {
        id: "claude-sonnet-4-6",
        name: "Claude Sonnet 4.6",
        vision: true,
        reasoning: true,
        context: 1000000,
        efforts: ["low", "medium", "high", "max"],
      },
    ],
  },
];

function mockRulesState(provider: string, providers: RuleProviderInfo[]): RulesState {
  return {
    provider,
    providers,
    detected: [],
    rules: [],
    memory: [
      {
        scope: "user",
        rootLabel: null,
        path: "/mock/memory/USER.md",
        content: "",
        enabled: true,
      },
      {
        scope: "project",
        rootLabel: "workspace",
        path: "/mock/workspace/.openwork/MEMORY.md",
        content: "",
        enabled: true,
      },
    ],
    manualRules: [],
  };
}

function createInitialState(): MockState {
  const session1: Session = {
    id: "s-1",
    title: "整理工作区资料",
    workspaceId: WORKSPACE_ID,
    pinned: false,
    createdAt: offsetIso(-3600),
    updatedAt: offsetIso(-300),
  };
  const session2: Session = {
    id: "s-2",
    title: "写一份周报",
    workspaceId: WORKSPACE_ID,
    pinned: false,
    createdAt: offsetIso(-86400),
    updatedAt: offsetIso(-7200),
  };

  const workspace: Workspace = {
    id: WORKSPACE_ID,
    name: "演示工作区",
    folders: [WORKSPACE],
    icon: "folder",
    color: "#3b82f6",
    pinned: false,
    createdAt: offsetIso(-90000),
    updatedAt: offsetIso(-90000),
  };

  const files: Record<string, string> = {
    "工作区概要.md": "# 工作区概要\n\n- 项目：OpenWork 示例工作区\n- 维护人：演示用户\n",
    "notes/todo.md": "# 待办\n\n- [ ] 整理周报素材\n- [ ] 归档旧文件\n",
    "data/sales.csv": "产品,数量,单价,金额\n键盘,10,199,1990\n显示器,3,1299,3897\n",
  };

  const messages: Record<string, Message[]> = {
    "s-1": [
      {
        seq: 1,
        id: "m-1",
        sessionId: "s-1",
        role: "user",
        content: "先帮我盘点一下工作区里的文件，再写一份摘要。",
        createdAt: offsetIso(-3500),
      },
      {
        seq: 2,
        id: "m-2",
        sessionId: "s-1",
        taskId: "t-1",
        role: "assistant",
        content: "我先看一下工作区里的资料。",
        reasoning: "先列出工作区目录，再读取关键文件确认内容，最后给出摘要。",
        toolCalls: [
          {
            id: "call_list",
            type: "function",
            function: { name: "file_list", arguments: '{"path":"."}' },
          },
        ],
        createdAt: offsetIso(-3490),
      },
      {
        seq: 3,
        id: "m-2b",
        sessionId: "s-1",
        taskId: "t-1",
        role: "tool",
        content: "共 3 个文件",
        toolCallId: "call_list",
        name: "file_list",
        createdAt: offsetIso(-3485),
      },
      {
        seq: 4,
        id: "m-2c",
        sessionId: "s-1",
        taskId: "t-1",
        role: "assistant",
        content: "",
        toolCalls: [
          {
            id: "call_read",
            type: "function",
            function: { name: "file_read", arguments: '{"path":"工作区概要.md"}' },
          },
        ],
        createdAt: offsetIso(-3460),
      },
      {
        seq: 5,
        id: "m-2d",
        sessionId: "s-1",
        taskId: "t-1",
        role: "tool",
        content: "# 工作区概要",
        toolCallId: "call_read",
        name: "file_read",
        createdAt: offsetIso(-3455),
      },
      {
        seq: 6,
        id: "m-2e",
        sessionId: "s-1",
        taskId: "t-1",
        role: "assistant",
        content:
          "## 工作区概览\n\n已扫描工作区，共 3 个文件：\n\n- **工作区概要.md** — 项目摘要\n- **notes/todo.md** — 待办事项\n- **data/sales.csv** — 示例销售数据",
        createdAt: offsetIso(-3420),
      },
    ],
    "s-2": [
      {
        seq: 1,
        id: "m-3",
        sessionId: "s-2",
        role: "user",
        content: "帮我写一份本周周报。",
        createdAt: offsetIso(-86000),
      },
      {
        seq: 2,
        id: "m-4",
        sessionId: "s-2",
        role: "assistant",
        content: "本周完成了工作区初始化与模型接入，下周计划补充自动化测试。",
        createdAt: offsetIso(-85900),
      },
    ],
  };

  const steps: TaskStep[] = [
    {
      seq: 1,
      id: "st-1",
      taskId: "t-1",
      sessionId: "s-1",
      kind: "tool",
      name: "file_list",
      status: "completed",
      detail: { path: "." },
      output: "共 3 个文件",
      createdAt: offsetIso(-3490),
    },
    {
      seq: 2,
      id: "st-2",
      taskId: "t-1",
      sessionId: "s-1",
      kind: "tool",
      name: "file_read",
      status: "completed",
      detail: { path: "工作区概要.md" },
      output: "# 工作区概要",
      createdAt: offsetIso(-3460),
    },
  ];

  const modelProviders: ModelProvider[] = [
    {
      id: "mp-1",
      name: "演示模型服务",
      apiType: "chat_completions",
      baseUrl: "https://api.openai.com/v1",
      hasApiKey: true,
      apiKeyHint: "••••mock",
      modelIds: ["mock-model", "mock-model-mini"],
      modelNames: {},
      modelConfigs: {
        "mock-model": {
          contextWindows: ["200K", "400K", "600K", "800K", "1M"],
          defaultContextWindow: "200K",
          capabilities: ["vision", "thinking"],
          thinkingEfforts: ["minimal", "low", "medium", "high", "xhigh", "max"],
          thinkingEffort: "high",
          kind: "chat",
          protocol: "",
        },
        "mock-model-mini": {
          contextWindows: ["200K", "400K"],
          defaultContextWindow: "200K",
          capabilities: ["thinking"],
          thinkingEfforts: ["low", "medium", "high"],
          thinkingEffort: "medium",
          kind: "chat",
          protocol: "",
        },
      },
      createdAt: offsetIso(-90000),
      updatedAt: offsetIso(-90000),
    },
  ];

  return {
    workspaces: [workspace],
    activeWorkspaceId: WORKSPACE_ID,
    modelProviders,
    globalRules: [] as RuleView[],
    ruleProviders: RULE_PROVIDERS.map((item) => ({ ...item })),
    memoItems: [] as MemoItem[],
    mediaProviders: [] as MediaProvider[],
    settings: {
      baseUrl: "https://api.openai.com/v1",
      model: "mock-model",
      modelDisplayName: "mock-model",
      activeProviderId: "mp-1",
      hasApiKey: true,
      apiKeyHint: "••••mock",
      approvalMode: "ask",
      theme: "light",
      webSearchEnabled: false,
      webSearchProvider: "exa",
      webSearchApiKeyHints: {},
      computerControlEnabled: false,
      workspaceSessionLimit: 2,
      configured: true,
      titleProviderId: null,
      titleModelId: null,
    },
    sessions: [session1, session2],
    messages,
    tasks: {
      "s-1": [
        {
          id: "t-1",
          sessionId: "s-1",
          title: "整理工作区资料",
          status: "completed",
          error: null,
          model: "mock-model",
          inputTokens: 2400,
          outputTokens: 72,
          cachedTokens: 1200,
          reasoningTokens: 0,
          generationMs: 500,
          firstTokenMs: 180,
          createdAt: offsetIso(-3500),
          finishedAt: offsetIso(-3400),
          steps,
        },
      ],
      "s-2": [],
    },
    artifacts: {
      "s-1": [
        {
          id: "a-1",
          sessionId: "s-1",
          taskId: "t-1",
          name: "工作区概要.md",
          path: `${WORKSPACE}/工作区概要.md`,
          relativePath: "工作区概要.md",
          size: 128,
          mime: "text/markdown",
          createdAt: offsetIso(-3400),
        },
        {
          id: "a-2",
          sessionId: "s-1",
          taskId: "t-1",
          name: "sales.csv",
          path: `${WORKSPACE}/data/sales.csv`,
          relativePath: "data/sales.csv",
          size: 72,
          mime: "text/csv",
          createdAt: offsetIso(-3390),
        },
      ],
      "s-2": [],
    },
    audit: {
      "s-1": [
        {
          seq: 1,
          id: "aud-1",
          sessionId: "s-1",
          taskId: "t-1",
          tool: "terminal_run",
          command: "ls -la",
          cwd: WORKSPACE,
          decision: "allowed",
          exitCode: 0,
          durationMs: 42,
          outputPreview: "total 24",
          createdAt: offsetIso(-3480),
        },
      ],
      "s-2": [],
    },
    files,
    dirs: [],
    approvals: [],
    bots: [
      {
        bot: {
          id: "bot-demo",
          name: "小图",
          title: "视觉设计师",
          icon: "palette",
          color: "#d9589a",
          persona:
            "# 角色\n把想法和文案变成海报、封面与配图。\n\n# 工作方式\n先定风格基调，一次出 3 张候选，自检版式后交付。",
          workspaceId: WORKSPACE_ID,
          abilities: {
            image: true,
            video: true,
            web: true,
            browser: false,
            computer: false,
            skills: [],
            connectors: [],
          },
          models: [
            { providerId: "mp-1", modelId: "mock-model" },
            { providerId: "mp-1", modelId: "mock-model-mini" },
          ],
          defaultModel: { providerId: "mp-1", modelId: "mock-model" },
          imageModel: null,
          videoModel: null,
          enabled: true,
          createdAt: offsetIso(-90000),
          updatedAt: offsetIso(-90000),
        },
        routines: [
          {
            id: "rt-demo",
            botId: "bot-demo",
            name: "每日海报",
            prompt: "结合近期节日与品牌调性，生成 3 张当日海报并附上主标题与配文。",
            scheduleKind: "daily",
            scheduleValue: "09:00",
            timezone: "Asia/Shanghai",
            expiresAt: null,
            enabled: true,
            nextRunAt: offsetIso(3600),
            lastRunAt: null,
            lastStatus: null,
            createdAt: offsetIso(-90000),
            updatedAt: offsetIso(-90000),
          },
        ],
        running: false,
      },
    ],
    gitBranches: {
      [WORKSPACE_ID]: { current: "master", branches: ["master", "feature/composer-ui"] },
    },
    exports: [],
    calls: [],
    fileDiffs: {},
  };
}

function buildMockHunks(change: FileChange): DiffHunk[] {
  if (change.added === 0 && change.removed === 0) return [];
  const lines: DiffLine[] = [
    { kind: "equal", oldLine: 1, newLine: 1, text: "// 示例文件内容\n" },
  ];
  let oldLine = 2;
  let newLine = 2;
  for (let index = 0; index < change.removed; index += 1) {
    lines.push({ kind: "delete", oldLine: oldLine++, newLine: null, text: `旧内容 ${index + 1}\n` });
  }
  for (let index = 0; index < change.added; index += 1) {
    lines.push({ kind: "insert", oldLine: null, newLine: newLine++, text: `新内容 ${index + 1}\n` });
  }
  lines.push({ kind: "equal", oldLine: oldLine, newLine: newLine, text: "// 结尾\n" });
  return [
    {
      id: `mock-${change.path}`,
      oldStart: 2,
      oldLines: change.removed,
      newStart: 2,
      newLines: change.added,
      lines,
    },
  ];
}

function listDirectory(
  files: Record<string, string>,
  extraDirs: string[],
  dirPath: string,
): WorkspaceListing {
  const normalized = dirPath.replace(/\/+$/, "");
  const prefix = normalized ? `${normalized}/` : "";
  const dirs = new Set<string>();
  const entries: WorkspaceEntry[] = [];
  for (const dirPathEntry of extraDirs) {
    if (!dirPathEntry.startsWith(prefix)) continue;
    const rest = dirPathEntry.slice(prefix.length);
    if (!rest) continue;
    const slash = rest.indexOf("/");
    const dirName = slash === -1 ? rest : rest.slice(0, slash);
    if (dirName && !dirs.has(dirName)) {
      dirs.add(dirName);
      entries.push({ name: dirName, path: prefix + dirName, kind: "dir", size: null });
    }
  }
  for (const [filePath, content] of Object.entries(files)) {
    if (!filePath.startsWith(prefix)) continue;
    const rest = filePath.slice(prefix.length);
    if (!rest) continue;
    const slash = rest.indexOf("/");
    if (slash === -1) {
      entries.push({ name: rest, path: prefix + rest, kind: "file", size: content.length });
    } else {
      const dirName = rest.slice(0, slash);
      if (!dirs.has(dirName)) {
        dirs.add(dirName);
        entries.push({ name: dirName, path: prefix + dirName, kind: "dir", size: null });
      }
    }
  }
  entries.sort((a, b) =>
    a.kind === b.kind ? a.name.localeCompare(b.name) : a.kind === "dir" ? -1 : 1,
  );
  return { path: dirPath, entries };
}

export function installTauriMock(): void {
  const state = createInitialState();
  let sequence = 100;
  const nextId = (prefix: string) => `${prefix}-${++sequence}`;
  const mockTerminals = new Map<string, { cwd: string; buffer: string }>();
  let gitConfig: GitSyncConfigView = {
    username: "",
    email: "",
    repo: "",
    branch: "main",
    hasPassword: false,
    passwordHint: null,
    hasSyncKey: false,
    syncKeyHint: null,
    autoSync: false,
  };
  let rawConfigFiles: Record<"models" | "mcp" | "skills", string> = {
    models: `${JSON.stringify(
      {
        version: 1,
        activeProviderId: state.settings.activeProviderId ?? null,
        activeModelId: state.settings.model || null,
        activeImageProviderId: state.settings.activeImageProviderId ?? null,
        activeImageModelId: state.settings.activeImageModelId ?? null,
        activeVideoProviderId: state.settings.activeVideoProviderId ?? null,
        activeVideoModelId: state.settings.activeVideoModelId ?? null,
        providers: state.modelProviders,
        mediaProviders: state.mediaProviders,
      },
      null,
      2,
    )}\n`,
    mcp: `${JSON.stringify({ version: 1, servers: [] }, null, 2)}\n`,
    skills: `${JSON.stringify({ version: 1, disabledSkills: [] }, null, 2)}\n`,
  };
  const emitTerminalOutput = (id: string, data: string) =>
    window.setTimeout(() => {
      if (mockTerminals.has(id)) void emit("terminal-output", { id, data });
    }, 0);

  const requireSession = (sessionId: string): Session => {
    const session = state.sessions.find((item) => item.id === sessionId);
    if (!session) throw new Error(`会话不存在：${sessionId}`);
    return session;
  };

  const saveSession = (session: Session) => {
    const index = state.sessions.findIndex((item) => item.id === session.id);
    if (index === -1) state.sessions.push(session);
    else state.sessions[index] = session;
  };

  const saveTask = (task: Task) => {
    const list = (state.tasks[task.sessionId] ??= []);
    const index = list.findIndex((item) => item.id === task.id);
    if (index === -1) list.push(task);
    else list[index] = task;
  };

  const emitAgentEvent = (event: AgentEvent) => emit("agent-event", event);
  const emitGitAutoSync = (event: GitAutoSyncEvent) => emit("git-auto-sync", event);
  const notifyGitAutoSync = () => {
    if (!gitConfig.autoSync || !gitConfig.hasPassword) return;
    window.setTimeout(() => {
      const fullName = gitConfig.repo.replace(/^https:\/\//, "").replace(/\.git$/, "");
      void emitGitAutoSync({
        ok: true,
        message: "已完成",
        fullName,
        branch: gitConfig.branch,
        files: 4,
        commit: "mock",
      });
    }, 200);
  };

  const requestApproval = (request: Omit<MockApproval, "approved">) => {
    if (!state.approvals.some((item) => item.approvalId === request.approvalId)) {
      state.approvals.push({ ...request });
    }
    return emitAgentEvent({ type: "approvalRequested", ...request });
  };

  const pendingReplies = new Map<string, number[]>();

  const scheduleReply = (
    session: Session,
    userMessage: Message,
    task: Task,
    assistantMessageId: string,
  ) => {
    const sessionId = session.id;
    const echo = userMessage.content.slice(0, 24);
    const fullReply = `好的，我来处理「${echo}」。\n\n这是本地模拟回复，用于验证流式输出、任务状态与消息落库流程。`;
    const timers: number[] = [];
    pendingReplies.set(task.id, timers);

    timers.push(
      window.setTimeout(() => {
        void emitAgentEvent({
          type: "assistantReasoningDelta",
          sessionId,
          taskId: task.id,
          messageId: assistantMessageId,
          delta: "先整理回复要点。",
        });
      }, 60),
    );

    timers.push(
      window.setTimeout(() => {
        void emitAgentEvent({
          type: "assistantDelta",
          sessionId,
          taskId: task.id,
          messageId: assistantMessageId,
          delta: "好的，我来处理",
        });
      }, 120),
    );

    timers.push(
      window.setTimeout(() => {
        void emitAgentEvent({
          type: "assistantDelta",
          sessionId,
          taskId: task.id,
          messageId: assistantMessageId,
          delta: `「${echo}」。`,
        });
      }, 240),
    );

    timers.push(
      window.setTimeout(() => {
        pendingReplies.delete(task.id);
        const now = new Date().toISOString();
        const assistantMessage: Message = {
          seq: (state.messages[sessionId]?.length ?? 0) + 1,
          id: assistantMessageId,
          sessionId,
          taskId: task.id,
          role: "assistant",
          content: fullReply,
          reasoning: "先整理回复要点。",
          createdAt: now,
        };
        (state.messages[sessionId] ??= []).push(assistantMessage);
        const finishedTask: Task = {
          ...task,
          status: "completed",
          finishedAt: now,
          inputTokens: 1200,
          outputTokens: 64,
          cachedTokens: 900,
          reasoningTokens: 0,
          generationMs: 500,
          firstTokenMs: 180,
        };
        saveTask(finishedTask);
        const updatedSession = { ...session, updatedAt: now };
        saveSession(updatedSession);

        void emitAgentEvent({ type: "messageCreated", message: assistantMessage });
        void emitAgentEvent({ type: "taskUpdated", task: finishedTask });
        void emitAgentEvent({ type: "sessionUpdated", session: updatedSession });
        void emitAgentEvent({
          type: "runFinished",
          sessionId,
          taskId: task.id,
          status: "completed",
          error: null,
        });
      }, 420),
    );
  };

  const syncMediaSettings = (settings: PublicSettings): PublicSettings => {
    const pick = (
      kind: "image" | "video",
      providerId?: string | null,
      modelId?: string | null,
    ) => {
      const providers = state.mediaProviders.filter((provider) => provider.kind === kind);
      const chosen = providers.find(
        (provider) =>
          provider.id === providerId && Boolean(modelId) && provider.modelIds.includes(modelId!),
      );
      if (chosen && modelId) return { providerId: chosen.id, modelId };
      const first = providers.find((provider) => provider.modelIds.length > 0);
      if (!first) return { providerId: null, modelId: null };
      return { providerId: first.id, modelId: first.modelIds[0] };
    };
    const image = pick(
      "image",
      settings.activeImageProviderId,
      settings.activeImageModelId,
    );
    const video = pick(
      "video",
      settings.activeVideoProviderId,
      settings.activeVideoModelId,
    );
    return {
      ...settings,
      activeImageProviderId: image.providerId,
      activeImageModelId: image.modelId,
      activeVideoProviderId: video.providerId,
      activeVideoModelId: video.modelId,
    };
  };

  const syncActiveModelSettings = (): PublicSettings => {
    const current = state.settings;
    const activeProvider =
      state.modelProviders.find(
        (provider) =>
          provider.id === current.activeProviderId && provider.modelIds.includes(current.model),
      ) ??
      state.modelProviders.find((provider) => provider.modelIds.includes(current.model)) ??
      state.modelProviders[0];
    if (!activeProvider) {
      state.settings = {
        ...current,
        activeProviderId: null,
        model: "",
        modelDisplayName: "",
        baseUrl: "",
        hasApiKey: false,
        apiKeyHint: null,
        configured: false,
      };
    } else {
      const model =
        activeProvider.id === current.activeProviderId &&
        activeProvider.modelIds.includes(current.model)
          ? current.model
          : (activeProvider.modelIds[0] ?? "");
      state.settings = {
        ...current,
        activeProviderId: activeProvider.id,
        model,
        modelDisplayName: (() => {
          const explicit = activeProvider.modelNames[model]?.trim();
          if (explicit) return explicit;
          const providerName = activeProvider.name.trim();
          if (
            activeProvider.modelIds.length === 1 &&
            providerName &&
            providerName !== "自定义模型"
          ) {
            return providerName;
          }
          return model;
        })(),
        baseUrl: activeProvider.baseUrl,
        hasApiKey: activeProvider.hasApiKey,
        apiKeyHint: activeProvider.apiKeyHint ?? null,
        configured: model.length > 0,
      };
    }
    const titleProvider = current.titleProviderId
      ? state.modelProviders.find(
          (provider) =>
            provider.id === current.titleProviderId &&
            provider.modelIds.includes(current.titleModelId ?? ""),
        )
      : undefined;
    if (current.titleProviderId && !titleProvider) {
      state.settings = { ...state.settings, titleProviderId: null, titleModelId: null };
    }
    state.settings = syncMediaSettings(state.settings);
    return { ...state.settings };
  };

  const str = (value: unknown): string => (typeof value === "string" ? value : "");

  const guessMime = (name: string): string => {
    const ext = name.split(".").pop()?.toLowerCase() ?? "";
    if (["png", "jpg", "jpeg", "gif", "webp", "bmp"].includes(ext)) {
      return ext === "jpg" ? "image/jpeg" : `image/${ext}`;
    }
    if (ext === "pdf") return "application/pdf";
    if (ext === "txt" || ext === "md") return "text/plain";
    return "application/octet-stream";
  };

  const textBytes = (value: string) => new TextEncoder().encode(value).length;
  const historyStats = (): HistoryStats => {
    let count = 0;
    let bytes = 0;
    for (const session of state.sessions) {
      if (session.contextSummary) bytes += textBytes(session.contextSummary);
      for (const message of state.messages[session.id] ?? []) {
        count += 1;
        bytes += textBytes(message.content);
        if (message.reasoning) bytes += textBytes(message.reasoning);
        if (message.toolCalls?.length) bytes += textBytes(JSON.stringify(message.toolCalls));
        if (message.attachments?.length) bytes += textBytes(JSON.stringify(message.attachments));
      }
    }
    return { count, bytes };
  };

  const handleCommand = (cmd: string, args: Record<string, unknown>): unknown => {
    switch (cmd) {
      case "get_bootstrap": {
        const bootstrap: Bootstrap = {
          appVersion: "0.1.0",
          workspaces: [...state.workspaces],
          activeWorkspaceId: state.activeWorkspaceId,
          dbPath: "/Users/demo/Library/Application Support/com.openwork.desktop/openwork.sqlite3",
          settings: { ...state.settings },
          tools: TOOLS,
          skills: [],
          manualRules: [],
        };
        return bootstrap;
      }
      case "list_bots":
        return state.bots;
      case "get_bot_detail": {
        const botId = str(args.botId);
        const view = state.bots.find((item) => item.bot.id === botId);
        if (!view) throw new Error("机器人不存在");
        const runs: BotRun[] = state.sessions
          .filter((session) => session.botId === botId)
          .sort((a, b) => b.createdAt.localeCompare(a.createdAt))
          .map((session) => {
            const tasks = state.tasks[session.id] ?? [];
            const task = tasks[tasks.length - 1];
            const messages = state.messages[session.id] ?? [];
            const lastAssistant = [...messages]
              .reverse()
              .find((message) => message.role === "assistant" && message.content.trim());
            const routine = session.routineId
              ? view.routines.find((item) => item.id === session.routineId)
              : undefined;
            return {
              sessionId: session.id,
              routineId: session.routineId ?? null,
              title: session.routineId ? (routine?.name ?? "日程") : "对话",
              kind: session.routineId ? "routine" : "chat",
              status:
                task?.status === "waiting_approval" ? "running" : (task?.status ?? "pending"),
              error: task?.error ?? null,
              summary: lastAssistant?.content ?? "",
              createdAt: session.createdAt,
              durationMs: task?.status === "completed" ? 1800 : null,
              artifacts: state.artifacts[session.id] ?? [],
            } satisfies BotRun;
          });
        const detail: BotDetail = { ...view, runs, memory: "" };
        return detail;
      }
      case "save_bot": {
        const input = (args.input ?? {}) as BotInput;
        const name = str(input.name).trim();
        if (!name) throw new Error("请填写机器人名称");
        const now = new Date().toISOString();
        const existing = input.id
          ? state.bots.find((item) => item.bot.id === input.id)
          : undefined;
        if (input.id && !existing) throw new Error("机器人不存在");
        const botId = existing?.bot.id ?? nextId("bot");
        const existingRoutines = new Map(
          (existing?.routines ?? []).map((routine) => [routine.id, routine]),
        );
        const routines: BotRoutine[] = (input.routines ?? []).map((routine) => {
          if (!str(routine.name).trim() || !str(routine.prompt).trim()) {
            throw new Error("请填写每条日程的名称和任务说明");
          }
          const prev = routine.id ? existingRoutines.get(routine.id) : undefined;
          return {
            id: prev?.id ?? routine.id ?? nextId("rt"),
            botId,
            name: str(routine.name),
            prompt: str(routine.prompt),
            scheduleKind: routine.scheduleKind,
            scheduleValue: routine.scheduleValue,
            timezone: routine.timezone || "Asia/Shanghai",
            expiresAt: routine.expiresAt ?? null,
            enabled: routine.enabled !== false,
            nextRunAt: prev?.nextRunAt ?? new Date(Date.now() + 3_600_000).toISOString(),
            lastRunAt: prev?.lastRunAt ?? null,
            lastStatus: prev?.lastStatus ?? null,
            createdAt: prev?.createdAt ?? now,
            updatedAt: now,
          };
        });
        const bot = {
          id: botId,
          name,
          title: str(input.title),
          icon: str(input.icon) || "bot",
          color: str(input.color) || "#3b82f6",
          persona: str(input.persona),
          workspaceId: input.workspaceId ?? null,
          abilities: input.abilities ?? {
            image: false,
            video: false,
            web: false,
            browser: false,
            computer: false,
            skills: [],
            connectors: [],
          },
          models: (input.models ?? []).filter(
            (model) => str(model.providerId).trim() && str(model.modelId).trim(),
          ),
          defaultModel: input.defaultModel ?? null,
          imageModel: input.imageModel ?? null,
          videoModel: input.videoModel ?? null,
          enabled: input.enabled !== false,
          createdAt: existing?.bot.createdAt ?? now,
          updatedAt: now,
        };
        const view: BotView = { bot, routines, running: existing?.running ?? false };
        if (existing) {
          state.bots = state.bots.map((item) => (item.bot.id === botId ? view : item));
        } else {
          state.bots.push(view);
        }
        void emit("bot-updated", {});
        return view;
      }
      case "set_bot_enabled": {
        const botId = str(args.botId);
        const enabled = args.enabled === true;
        const view = state.bots.find((item) => item.bot.id === botId);
        if (!view) throw new Error("机器人不存在");
        const updated: BotView = {
          ...view,
          bot: { ...view.bot, enabled, updatedAt: new Date().toISOString() },
        };
        state.bots = state.bots.map((item) => (item.bot.id === botId ? updated : item));
        void emit("bot-updated", {});
        return updated;
      }
      case "set_bot_routine_enabled": {
        const routineId = str(args.routineId);
        const enabled = args.enabled === true;
        let updated: BotRoutine | null = null;
        state.bots = state.bots.map((view) => {
          if (!view.routines.some((routine) => routine.id === routineId)) return view;
          const routines = view.routines.map((routine) => {
            if (routine.id !== routineId) return routine;
            const next: BotRoutine = {
              ...routine,
              enabled,
              updatedAt: new Date().toISOString(),
            };
            updated = next;
            return next;
          });
          return { ...view, routines };
        });
        if (!updated) throw new Error("日程不存在");
        void emit("bot-updated", {});
        return updated;
      }
      case "run_bot_now": {
        const botId = str(args.botId);
        const view = state.bots.find((item) => item.bot.id === botId);
        if (!view) throw new Error("机器人不存在");
        const routineId = str(args.routineId);
        const routine = routineId
          ? view.routines.find((item) => item.id === routineId)
          : (view.routines.find((item) => item.enabled) ?? view.routines[0]);
        if (!routine) throw new Error("请先为机器人添加日程");
        const now = new Date().toISOString();
        const sessionId = nextId("bs");
        const session: Session = {
          id: sessionId,
          title: `${view.bot.name} · ${routine.name}`,
          workspaceId: view.bot.workspaceId ?? null,
          pinned: false,
          botId: view.bot.id,
          routineId: routine.id,
          createdAt: now,
          updatedAt: now,
        };
        state.sessions.unshift(session);
        state.messages[sessionId] = [
          {
            seq: 1,
            id: nextId("m"),
            sessionId,
            role: "user",
            content: routine.prompt,
            createdAt: now,
          },
          {
            seq: 2,
            id: nextId("m"),
            sessionId,
            role: "assistant",
            content: `已完成「${routine.name}」（模拟运行结果）。`,
            createdAt: now,
          },
        ];
        state.tasks[sessionId] = [
          {
            id: nextId("t"),
            sessionId,
            title: routine.name,
            status: "completed",
            error: null,
            model: "mock-model",
            steps: [],
            createdAt: now,
            finishedAt: now,
          },
        ];
        state.artifacts[sessionId] = [];
        state.audit[sessionId] = [];
        state.bots = state.bots.map((item) =>
          item.bot.id === botId
            ? {
                ...item,
                running: false,
                routines: item.routines.map((entry) =>
                  entry.id === routine.id
                    ? { ...entry, lastRunAt: now, lastStatus: "已完成", updatedAt: now }
                    : entry,
                ),
              }
            : item,
        );
        void emit("bot-updated", {});
        return null;
      }
      case "delete_bot": {
        const botId = str(args.botId);
        if (!state.bots.some((item) => item.bot.id === botId)) throw new Error("机器人不存在");
        state.bots = state.bots.filter((item) => item.bot.id !== botId);
        for (const session of state.sessions.filter((item) => item.botId === botId)) {
          delete state.messages[session.id];
          delete state.tasks[session.id];
          delete state.artifacts[session.id];
          delete state.audit[session.id];
        }
        state.sessions = state.sessions.filter((item) => item.botId !== botId);
        void emit("bot-updated", {});
        return null;
      }
      case "open_bot_chat": {
        const botId = str(args.botId);
        const view = state.bots.find((item) => item.bot.id === botId);
        if (!view) throw new Error("机器人不存在");
        const existing = state.sessions.find(
          (session) => session.botId === botId && !session.routineId,
        );
        if (existing) return existing;
        const now = new Date().toISOString();
        const session: Session = {
          id: nextId("bs"),
          title: `${view.bot.name} · 对话`,
          workspaceId: view.bot.workspaceId ?? null,
          pinned: false,
          botId,
          routineId: null,
          createdAt: now,
          updatedAt: now,
        };
        state.sessions.unshift(session);
        state.messages[session.id] = [];
        state.tasks[session.id] = [];
        state.artifacts[session.id] = [];
        state.audit[session.id] = [];
        return session;
      }
      case "set_session_model": {
        const sessionId = str(args.sessionId);
        const providerId = str(args.providerId);
        const modelId = str(args.modelId);
        const session = requireSession(sessionId);
        if (!session.botId) throw new Error("仅机器人会话支持切换模型");
        const view = state.bots.find((item) => item.bot.id === session.botId);
        if (!view) throw new Error("机器人不存在");
        if (
          !view.bot.models.some(
            (model) => model.providerId === providerId && model.modelId === modelId,
          )
        ) {
          throw new Error("该模型未绑定到此机器人");
        }
        const isDefault =
          view.bot.defaultModel?.providerId === providerId &&
          view.bot.defaultModel?.modelId === modelId;
        const updated: Session = {
          ...session,
          modelProviderId: isDefault ? null : providerId,
          modelId: isDefault ? null : modelId,
        };
        saveSession(updated);
        return updated;
      }
      case "list_sessions":
        return [...state.sessions];
      case "create_session": {
        const workspaceId = str(args.workspaceId) || null;
        if (workspaceId && !state.workspaces.some((workspace) => workspace.id === workspaceId)) {
          throw new Error("工作区不存在");
        }
        const now = new Date().toISOString();
        const workspace = workspaceId
          ? state.workspaces.find((item) => item.id === workspaceId)
          : undefined;
        if (args.worktree && (!workspace || workspace.folders.length !== 1)) {
          throw new Error(workspace ? "仅支持单文件夹 Git 仓库工作区" : "请先选择工作区再使用独立工作树");
        }
        const id = nextId("s");
        const session: Session = {
          id,
          title: str(args.title) || "新会话",
          workspaceId,
          pinned: false,
          ...(args.worktree && workspace
            ? {
                worktreeBranch: `openwork/${id.replace(/[^a-zA-Z0-9]/g, "").slice(-6)}`,
                worktreePath: `/Users/demo/.openwork/worktrees/${id}`,
                worktreeBase: "master",
                worktreeSource: workspace.folders[0],
              }
            : {}),
          createdAt: now,
          updatedAt: now,
        };
        state.sessions.unshift(session);
        state.messages[session.id] = [];
        state.tasks[session.id] = [];
        state.artifacts[session.id] = [];
        state.audit[session.id] = [];
        return session;
      }
      case "open_session": {
        const sessionId = str(args.sessionId);
        const session = requireSession(sessionId);
        const detail: SessionDetail = {
          session,
          messages: state.messages[sessionId] ?? [],
          tasks: state.tasks[sessionId] ?? [],
          artifacts: state.artifacts[sessionId] ?? [],
          audit: state.audit[sessionId] ?? [],
          fileChanges: [],
        };
        return detail;
      }
      case "rename_session": {
        const sessionId = str(args.sessionId);
        const session = requireSession(sessionId);
        const updated: Session = {
          ...session,
          title: str(args.title),
          updatedAt: new Date().toISOString(),
        };
        saveSession(updated);
        return updated;
      }
      case "set_session_pinned": {
        const sessionId = str(args.sessionId);
        const session = requireSession(sessionId);
        const updated: Session = { ...session, pinned: args.pinned === true };
        saveSession(updated);
        return updated;
      }
      case "delete_session": {
        const sessionId = str(args.sessionId);
        state.sessions = state.sessions.filter((item) => item.id !== sessionId);
        delete state.messages[sessionId];
        delete state.tasks[sessionId];
        delete state.artifacts[sessionId];
        delete state.audit[sessionId];
        return null;
      }
      case "get_history_stats":
        return historyStats();
      case "clear_history": {
        const running = Object.values(state.tasks).some((tasks) =>
          tasks.some((task) => task.status === "running" || task.status === "waiting_approval"),
        );
        if (running) throw new Error("还有任务正在运行，请等待完成后再清理历史");
        state.sessions = [];
        state.messages = {};
        state.tasks = {};
        state.artifacts = {};
        state.audit = {};
        return historyStats();
      }
      case "revert_task_files":
      case "revert_file_change": {
        const taskId = str(args.taskId);
        const path = str(args.path);
        let remaining: FileChange[] = [];
        for (const sessionId of Object.keys(state.tasks)) {
          const task = (state.tasks[sessionId] ?? []).find((item) => item.id === taskId);
          if (!task) continue;
          const current = task.fileChanges ?? [];
          const next =
            args.path && path ? current.filter((item) => item.path !== path) : [];
          task.fileChanges = next;
          remaining = next;
        }
        return remaining;
      }
      case "get_file_change_diff": {
        const taskId = str(args.taskId);
        const path = str(args.path);
        let task: Task | undefined;
        for (const sessionId of Object.keys(state.tasks)) {
          task = (state.tasks[sessionId] ?? []).find((item) => item.id === taskId);
          if (task) break;
        }
        const change = task?.fileChanges?.find((item) => item.path === path);
        if (!task || !change) throw new Error("文件没有变更记录");
        const key = `${taskId}:${path}`;
        const hunks = state.fileDiffs[key] ?? buildMockHunks(change);
        state.fileDiffs[key] = hunks;
        return {
          path,
          added: change.added,
          removed: change.removed,
          deleted: change.deleted === true,
          reversible: change.reversible !== false,
          hunks,
        } satisfies FileChangeDiff;
      }
      case "revert_file_change_hunk": {
        const taskId = str(args.taskId);
        const path = str(args.path);
        const hunkId = str(args.hunkId);
        const key = `${taskId}:${path}`;
        const hunks = state.fileDiffs[key] ?? [];
        const target = hunks.find((hunk) => hunk.id === hunkId);
        if (!target) throw new Error("文件内容已发生变化，请刷新后重试");
        state.fileDiffs[key] = hunks.filter((hunk) => hunk.id !== hunkId);
        const removedAdded = target.lines.filter((line) => line.kind === "insert").length;
        const removedRemoved = target.lines.filter((line) => line.kind === "delete").length;
        let remaining: FileChange[] = [];
        for (const sessionId of Object.keys(state.tasks)) {
          const task = (state.tasks[sessionId] ?? []).find((item) => item.id === taskId);
          if (!task) continue;
          const next = (task.fileChanges ?? [])
            .map((item) =>
              item.path === path
                ? {
                    ...item,
                    added: Math.max(0, item.added - removedAdded),
                    removed: Math.max(0, item.removed - removedRemoved),
                  }
                : item,
            )
            .filter((item) => item.path !== path || item.added + item.removed > 0);
          task.fileChanges = next;
          remaining = next;
        }
        return remaining;
      }
      case "compress_session": {
        const sessionId = str(args.sessionId);
        const session = requireSession(sessionId);
        if (
          (state.tasks[sessionId] ?? []).some(
            (task) => task.status === "running" || task.status === "waiting_approval",
          )
        ) {
          throw new Error("当前会话还有任务正在运行，请等待完成后再压缩");
        }
        const cutoff = session.contextCutoffSeq ?? 0;
        const pending = (state.messages[sessionId] ?? []).filter((message) => message.seq > cutoff);
        if (pending.length === 0) {
          throw new Error(cutoff > 0 ? "当前上下文已是最新压缩状态" : "当前对话为空，无需压缩");
        }
        const updated: Session = {
          ...session,
          contextSummary: "此前对话的模拟压缩摘要",
          contextCutoffSeq: Math.max(...pending.map((message) => message.seq)),
          updatedAt: new Date().toISOString(),
        };
        saveSession(updated);
        return updated;
      }
      case "save_chat_attachment": {
        const filename = str(args.filename) || "附件";
        const mime = str(args.mime) || guessMime(filename);
        const safe = filename.replace(/[\\/]/g, "_");
        return {
          mime,
          path: `/Users/demo/workspace-a/.openwork/attachments/${safe}`,
        } satisfies MessageAttachment;
      }
      case "import_chat_attachments": {
        const paths = Array.isArray(args.paths) ? args.paths.map(str) : [];
        return paths.map(
          (path) => ({ mime: guessMime(path), path }) satisfies MessageAttachment,
        );
      }
      case "preview_attachment": {
        const path = str(args.path);
        return guessMime(path).startsWith("image/")
          ? "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/p9sAAAAASUVORK5CYII="
          : null;
      }
      case "open_attachment": {
        if (!str(args.path)) throw new Error("附件不存在或已被移动");
        return null;
      }
      case "send_message": {
        const sessionId = str(args.sessionId);
        const content = str(args.content);
        const attachments = Array.isArray(args.attachments)
          ? (args.attachments as MessageAttachment[])
          : [];
        const session = requireSession(sessionId);
        const now = new Date().toISOString();
        const untitled =
          session.title.trim() === "" || session.title === "新对话" || session.title === "新会话";
        const updatedSession: Session = {
          ...session,
          title: untitled ? content.trim().split(/\s+/).join(" ").slice(0, 24) || "新对话" : session.title,
          updatedAt: now,
        };
        saveSession(updatedSession);

        const messages = (state.messages[sessionId] ??= []);
        const userMessage: Message = {
          seq: messages.length + 1,
          id: nextId("m"),
          sessionId,
          role: "user",
          content,
          attachments: attachments.length > 0 ? attachments : undefined,
          createdAt: now,
        };
        messages.push(userMessage);

        const task: Task = {
          id: nextId("t"),
          sessionId,
          title: content.slice(0, 24),
          status: "running",
          error: null,
          model: state.settings.modelDisplayName || state.settings.model || null,
          inputTokens: 0,
          outputTokens: 0,
          cachedTokens: 0,
          reasoningTokens: 0,
          generationMs: 0,
          createdAt: now,
          finishedAt: null,
          steps: [],
        };
        saveTask(task);
        void emitAgentEvent({ type: "taskUpdated", task });
        scheduleReply(updatedSession, userMessage, task, nextId("m"));

        const result: SendMessageResult = { session: updatedSession, message: userMessage, task };
        return result;
      }
      case "regenerate_message": {
        const sessionId = str(args.sessionId);
        const session = requireSession(sessionId);
        const messages = (state.messages[sessionId] ??= []);
        let lastUserIndex = -1;
        for (let index = messages.length - 1; index >= 0; index -= 1) {
          if (messages[index].role === "user") {
            lastUserIndex = index;
            break;
          }
        }
        if (lastUserIndex < 0) throw new Error("没有可重新生成的消息");
        const userMessage = messages[lastUserIndex];
        messages.splice(lastUserIndex + 1);
        const now = new Date().toISOString();
        const task: Task = {
          id: nextId("t"),
          sessionId,
          title: userMessage.content.slice(0, 24),
          status: "running",
          error: null,
          model: state.settings.modelDisplayName || state.settings.model || null,
          inputTokens: 0,
          outputTokens: 0,
          cachedTokens: 0,
          reasoningTokens: 0,
          generationMs: 0,
          createdAt: now,
          finishedAt: null,
          steps: [],
        };
        saveTask(task);
        void emitAgentEvent({ type: "taskUpdated", task });
        scheduleReply(session, userMessage, task, nextId("m"));
        return task;
      }
      case "edit_message": {
        const sessionId = str(args.sessionId);
        const messageId = str(args.messageId);
        const content = str(args.content).trim();
        const session = requireSession(sessionId);
        const messages = (state.messages[sessionId] ??= []);
        const index = messages.findIndex(
          (message) => message.id === messageId && message.role === "user",
        );
        if (index < 0) throw new Error("消息不存在或已被删除");
        const target = messages[index];
        const attachments = Array.isArray(args.attachments)
          ? (args.attachments as MessageAttachment[])
          : target.attachments;
        const updated: Message = {
          ...target,
          content,
          attachments: attachments && attachments.length > 0 ? attachments : undefined,
        };
        messages.splice(index, 1, updated);
        messages.splice(index + 1);
        const now = new Date().toISOString();
        const task: Task = {
          id: nextId("t"),
          sessionId,
          title: content.slice(0, 24),
          status: "running",
          error: null,
          model: state.settings.modelDisplayName || state.settings.model || null,
          inputTokens: 0,
          outputTokens: 0,
          cachedTokens: 0,
          reasoningTokens: 0,
          generationMs: 0,
          createdAt: now,
          finishedAt: null,
          steps: [],
        };
        saveTask(task);
        void emitAgentEvent({ type: "taskUpdated", task });
        scheduleReply(session, updated, task, nextId("m"));
        return task;
      }
      case "branch_session": {
        const sessionId = str(args.sessionId);
        const messageId = str(args.messageId);
        const source = requireSession(sessionId);
        const messages = state.messages[sessionId] ?? [];
        const target = messages.find((message) => message.id === messageId);
        if (!target) throw new Error("消息不存在或已被删除");
        const now = new Date().toISOString();
        const created: Session = {
          ...source,
          id: nextId("s"),
          title: `${source.title || "新对话"} · 分支`,
          createdAt: now,
          updatedAt: now,
        };
        saveSession(created);
        state.messages[created.id] = messages
          .filter((message) => message.seq <= target.seq)
          .map((message, index) => ({
            ...message,
            seq: index + 1,
            id: nextId("m"),
            sessionId: created.id,
          }));
        void emitAgentEvent({ type: "sessionUpdated", session: created });
        return created;
      }
      case "steer_message": {
        const sessionId = str(args.sessionId);
        const content = str(args.content).trim();
        const running = (state.tasks[sessionId] ?? []).find(
          (task) => task.status === "running" || task.status === "waiting_approval",
        );
        if (!running) throw new Error("当前没有运行中的任务");
        const messages = (state.messages[sessionId] ??= []);
        const message: Message = {
          seq: messages.length + 1,
          id: nextId("m"),
          sessionId,
          role: "user",
          content,
          createdAt: new Date().toISOString(),
        };
        messages.push(message);
        void emitAgentEvent({ type: "messageCreated", message });
        return true;
      }
      case "cancel_task": {
        const taskId = str(args.taskId);
        const timers = pendingReplies.get(taskId);
        if (!timers) return false;
        for (const timer of timers) window.clearTimeout(timer);
        pendingReplies.delete(taskId);
        const sessionId =
          Object.keys(state.tasks).find((id) =>
            (state.tasks[id] ?? []).some((task) => task.id === taskId),
          ) ?? "";
        const task = (state.tasks[sessionId] ?? []).find((item) => item.id === taskId);
        if (!task) return false;
        const now = new Date().toISOString();
        const cancelledTask: Task = {
          ...task,
          status: "cancelled",
          finishedAt: now,
          steps: task.steps.map((step) =>
            step.status === "running" || step.status === "waiting_approval"
              ? { ...step, status: "cancelled" }
              : step,
          ),
        };
        saveTask(cancelledTask);
        state.approvals = state.approvals.filter((item) => item.taskId !== taskId);
        void emitAgentEvent({ type: "taskUpdated", task: cancelledTask });
        void emitAgentEvent({
          type: "runFinished",
          sessionId,
          taskId,
          status: "cancelled",
          error: null,
        });
        return true;
      }
      case "respond_approval": {
        const approvalId = str(args.approvalId);
        const allow = args.allow === true;
        const approval = state.approvals.find((item) => item.approvalId === approvalId);
        if (!approval) {
          void emitAgentEvent({
            type: "approvalResolved",
            approvalId,
            sessionId: "",
            taskId: "",
            approved: allow,
          });
          return null;
        }
        approval.approved = allow;

        const now = new Date().toISOString();
        const task = (state.tasks[approval.sessionId] ?? []).find(
          (item) => item.id === approval.taskId,
        );
        if (task) {
          const steps = task.steps.map((step) =>
            step.id === approval.stepId
              ? {
                  ...step,
                  status: allow ? "completed" : "denied",
                  output: allow ? "(模拟输出) 命令执行成功" : step.output,
                }
              : step,
          );
          const finishedTask: Task = { ...task, status: "completed", finishedAt: now, steps };
          saveTask(finishedTask);

          const auditList = (state.audit[approval.sessionId] ??= []);
          const auditEntry: AuditEntry = {
            seq: auditList.length + 1,
            id: nextId("aud"),
            sessionId: approval.sessionId,
            taskId: approval.taskId,
            tool: "terminal_run",
            command: approval.command,
            cwd: approval.cwd,
            decision: allow ? "allowed" : "denied",
            exitCode: allow ? 0 : null,
            durationMs: allow ? 18 : null,
            outputPreview: allow ? "(模拟输出) 命令执行成功" : null,
            createdAt: now,
          };
          auditList.push(auditEntry);

          void emitAgentEvent({
            type: "approvalResolved",
            approvalId,
            sessionId: approval.sessionId,
            taskId: approval.taskId,
            approved: allow,
          });
          void emitAgentEvent({ type: "taskUpdated", task: finishedTask });
          void emitAgentEvent({
            type: "runFinished",
            sessionId: approval.sessionId,
            taskId: approval.taskId,
            status: "completed",
            error: null,
          });
        } else {
          void emitAgentEvent({
            type: "approvalResolved",
            approvalId,
            sessionId: approval.sessionId,
            taskId: approval.taskId,
            approved: allow,
          });
        }
        return null;
      }
      case "save_settings": {
        const input = (args.input ?? {}) as SettingsInput;
        const webSearchApiKey = str(input.webSearchApiKey).trim();
        const provider = (input.webSearchProvider ??
          state.settings.webSearchProvider) as WebSearchProviderId;
        const hints = { ...state.settings.webSearchApiKeyHints };
        if (input.clearWebSearchApiKey) {
          delete hints[provider];
        } else if (webSearchApiKey) {
          hints[provider] = `••••${webSearchApiKey.slice(-4)}`;
        }
        state.settings = {
          ...state.settings,
          approvalMode: input.approvalMode ?? state.settings.approvalMode,
          theme: input.theme ?? state.settings.theme,
          webSearchEnabled: input.webSearchEnabled ?? state.settings.webSearchEnabled,
          webSearchProvider: provider,
          webSearchApiKeyHints: hints,
          computerControlEnabled:
            input.computerControlEnabled ?? state.settings.computerControlEnabled,
          workspaceSessionLimit:
            input.workspaceSessionLimit ?? state.settings.workspaceSessionLimit,
        };
        return { ...state.settings };
      }
      case "get_model_catalog":
        return MOCK_CATALOG;
      case "list_model_providers":
        return state.modelProviders.map((provider) => ({ ...provider }));
      case "get_provider_balances":
        return state.modelProviders.map((provider): ProviderBalance => {
          const parsed = (() => {
            try {
              return new URL(provider.baseUrl);
            } catch {
              return null;
            }
          })();
          const host = parsed?.hostname.toLowerCase() ?? "";
          const matches = (domain: string) => host === domain || host.endsWith(`.${domain}`);
          let vendor = "unsupported";
          let label = provider.name || host || "模型服务";
          let currency = "CNY";
          let balance = 0;
          let detail: string | null = null;
          if (
            (host === "opencode.ai" || host.endsWith(".opencode.ai")) &&
            (parsed?.pathname.toLowerCase().includes("/inference/go") ?? false)
          ) {
            vendor = "opencode_go";
            label = "OpenCode Go";
            currency = "%";
            balance = 70;
            detail = "5 小时已用 30% · 本周已用 70% · 本月已用 50%";
          } else if (matches("deepseek.com")) {
            vendor = "deepseek";
            label = "DeepSeek";
            balance = 28.6;
            detail = "充值 ¥20.00 · 赠送 ¥8.60";
          } else if (matches("moonshot.cn") || matches("moonshot.ai")) {
            vendor = "moonshot";
            label = "Kimi";
            balance = 49.59;
            detail = "现金 ¥3.00 · 代金券 ¥46.59";
          } else if (matches("siliconflow.cn") || matches("siliconflow.com")) {
            vendor = "siliconflow";
            label = "硅基流动";
            balance = 88.88;
            detail = "充值 ¥88.00 · 赠送 ¥0.88";
          } else if (matches("stepfun.com")) {
            vendor = "stepfun";
            label = "阶跃星辰";
            balance = 12.5;
            detail = "充值 ¥10.00 · 赠送 ¥2.50";
          } else if (matches("openrouter.ai")) {
            vendor = "openrouter";
            label = "OpenRouter";
            currency = "USD";
            balance = 74.75;
            detail = "已用 $25.75 · 总额 $100.50";
          }
          return {
            providerId: provider.id,
            providerName: provider.name,
            vendor,
            label,
            status: vendor === "unsupported" ? "unsupported" : provider.hasApiKey ? "ok" : "missing_key",
            currency: vendor === "unsupported" ? null : currency,
            balance: vendor === "unsupported" || !provider.hasApiKey ? null : balance,
            unlimited: false,
            detail: provider.hasApiKey ? detail : null,
            error: vendor === "unsupported" ? null : provider.hasApiKey ? null : "未配置 API Key",
            updatedAt: NOW,
          };
        });
      case "list_media_providers":
        return state.mediaProviders.map((provider) => ({ ...provider }));
      case "list_mcp_servers":
        return [];
      case "save_mcp_server": {
        const input = (args.input ?? {}) as Record<string, unknown>;
        const now = new Date().toISOString();
        const transport = str(input.transport) || "stdio";
        const server = {
          id: str(input.id) || nextId("mcp"),
          name: str(input.name),
          transport,
          command: str(input.command),
          args: Array.isArray(input.args) ? input.args.map(str) : [],
          env: (input.env as Record<string, string>) ?? {},
          url: str(input.url),
          headers: (input.headers as Record<string, string>) ?? {},
          enabled: input.enabled === undefined ? true : Boolean(input.enabled),
          approvalPolicy: str(input.approvalPolicy) || "ask",
          disabledTools: Array.isArray(input.disabledTools)
            ? input.disabledTools.map(str)
            : [],
          createdAt: now,
          updatedAt: now,
          status: "connected",
          lastError: null,
          tools: [],
        };
        notifyGitAutoSync();
        return server;
      }
      case "delete_mcp_server":
        notifyGitAutoSync();
        return null;
      case "reconnect_mcp_server":
        throw new Error("MCP 服务不存在或已被删除");
      case "test_mcp_server":
        return [];
      case "list_skills":
        return [];
      case "set_skill_enabled":
        notifyGitAutoSync();
        return [];
      case "open_skills_dir":
        return null;
      case "import_skills":
        return { imported: [], skipped: [], errors: [] };
      case "has_agents_rule": {
        const folders = Array.isArray(args.folders) ? args.folders.map(str).filter(Boolean) : [];
        return folders.length > 0 && !folders.some((folder) => folder.includes("no-agents"));
      }
      case "list_rule_providers":
        return state.ruleProviders;
      case "save_rule_provider": {
        const input = (args.input ?? {}) as SaveRuleProviderInput;
        const name = str(input.name).trim();
        const path = str(input.path).trim().replace(/\\/g, "/").replace(/^\.\//, "").replace(/\/+$/, "");
        if (!name) throw new Error("请输入规则类型名称");
        if (!path) throw new Error("请输入规则目录或文件路径");
        const id = input.id ? str(input.id) : "";
        if (
          state.ruleProviders.some(
            (item) => item.id !== id && item.label.toLowerCase() === name.toLowerCase(),
          )
        ) {
          throw new Error(`已存在同名规则类型：${name}`);
        }
        if (
          state.ruleProviders.some(
            (item) => item.id !== id && item.directory.toLowerCase() === path.toLowerCase(),
          )
        ) {
          throw new Error(`已存在相同路径的规则类型：${path}`);
        }
        if (id) {
          if (!state.ruleProviders.some((item) => item.id === id)) {
            throw new Error("规则类型不存在或已被删除");
          }
          state.ruleProviders = state.ruleProviders.map((item) =>
            item.id === id ? { ...item, label: name, directory: path } : item,
          );
          return state.ruleProviders;
        }
        state.ruleProviders = [
          ...state.ruleProviders,
          {
            id: `custom:${state.ruleProviders.length + 1}`,
            label: name,
            directory: path,
            custom: true,
          },
        ];
        return state.ruleProviders;
      }
      case "delete_rule_provider": {
        const id = str(args.id);
        state.ruleProviders = state.ruleProviders.filter((item) => item.id !== id);
        return state.ruleProviders;
      }
      case "list_global_rules":
        return state.globalRules;
      case "set_global_rule_enabled": {
        const ruleId = str(args.ruleId);
        const enabled = args.enabled === true;
        state.globalRules = state.globalRules.map((rule) =>
          rule.id === ruleId ? { ...rule, enabled } : rule,
        );
        return state.globalRules;
      }
      case "save_global_rule": {
        const input = (args.input ?? {}) as SaveRuleInput;
        const content = str(input.content);
        if (input.id) {
          state.globalRules = state.globalRules.map((rule) =>
            rule.id === input.id
              ? { ...rule, raw: content, enabled: rule.enabled }
              : rule,
          );
        } else {
          const name = str(input.name).trim();
          if (!name) throw new Error("请输入规则名称");
          if (state.globalRules.some((rule) => rule.name === name)) {
            throw new Error(`已存在同名规则：${name}.md`);
          }
          const raw = content || "---\ntrigger: always_on\n---\n\n";
          state.globalRules = [
            ...state.globalRules,
            {
              id: `rule:global:/mock/rules/${name}.md`,
              name,
              fileName: `${name}.md`,
              source: "openwork",
              label: "OpenWork · 全局",
              scope: "global",
              rootLabel: null,
              relPath: `${name}.md`,
              trigger: "always",
              globs: [],
              description: "",
              enabled: true,
              raw,
              truncated: false,
              path: `/mock/rules/${name}.md`,
            },
          ];
        }
        return state.globalRules;
      }
      case "delete_global_rule": {
        const ruleId = str(args.ruleId);
        state.globalRules = state.globalRules.filter((rule) => rule.id !== ruleId);
        return state.globalRules;
      }
      case "open_global_rules_dir":
        return null;
      case "get_rules_state":
      case "set_rule_enabled":
      case "save_rule":
      case "delete_rule":
      case "save_memory": {
        const workspaceId = str(args.workspaceId) || state.activeWorkspaceId;
        const workspace = state.workspaces.find((item) => item.id === workspaceId);
        return mockRulesState(workspace?.ruleProviders?.[0] || "openwork", state.ruleProviders);
      }
      case "open_rules_dir":
        return null;
      case "verify_model_provider": {
        const input = (args.input ?? {}) as VerifyModelProviderInput;
        const baseUrl = str(input.baseUrl).trim().replace(/\/+$/, "");
        if (!/^https?:\/\//.test(baseUrl)) {
          throw new Error("Base URL 需要以 http:// 或 https:// 开头");
        }
        const modelIds = (input.modelIds ?? []).map(str).filter(Boolean);
        if (modelIds.length === 0) {
          throw new Error("请至少选择一个 Model ID");
        }
        if (baseUrl.includes("invalid") || baseUrl.includes("unreachable")) {
          throw new Error(`无法连接模型服务（${baseUrl}/models）：连接失败`);
        }
        if (str(input.apiKey) === "bad-key") {
          throw new Error("连通性验证失败（HTTP 401）：API Key 无效，请检查 API Key");
        }
        return null;
      }
      case "fetch_provider_models": {
        const input = (args.input ?? {}) as FetchModelsInput;
        const baseUrl = str(input.baseUrl).trim();
        if (!/^https?:\/\//.test(baseUrl)) {
          throw new Error("Base URL 需要以 http:// 或 https:// 开头");
        }
        if (str(input.providerId) === "fail" || baseUrl.includes("invalid")) {
          throw new Error("获取模型列表失败（HTTP 404）：模型列表接口不可用");
        }
        if (baseUrl.includes("deepseek.com")) {
          return ["deepseek-flash", "deepseek-v4-pro"];
        }
        return input.apiType === "anthropic_messages"
          ? ["claude-haiku-4-5", "claude-opus-4-1", "claude-sonnet-4-5"]
          : ["deepseek-chat", "gpt-4o", "gpt-4o-mini", "qwen3.8-max"];
      }
      case "save_model_provider": {
        const input = (args.input ?? {}) as ModelProviderInput;
        const baseUrl = str(input.baseUrl)
          .trim()
          .replace(/\/+$/, "");
        if (!/^https?:\/\//.test(baseUrl)) {
          throw new Error("Base URL 需要以 http:// 或 https:// 开头");
        }
        if (
          input.apiType !== "chat_completions" &&
          input.apiType !== "responses" &&
          input.apiType !== "anthropic_messages"
        ) {
          throw new Error("不支持的 API 类型");
        }
        const modelIds = (input.modelIds ?? [])
          .map((modelId) => str(modelId).trim())
          .filter((modelId, index, list) => modelId.length > 0 && list.indexOf(modelId) === index);
        if (modelIds.length === 0) throw new Error("请至少添加一个 Model ID");
        const modelNamesInput = input.modelNames ?? {};
        const modelNames: Record<string, string> = {};
        for (const modelId of modelIds) {
          const name = str(modelNamesInput[modelId]).trim();
          if (name) modelNames[modelId] = name;
        }
        const modelConfigsInput = input.modelConfigs ?? {};
        const modelConfigs: Record<string, ModelConfig> = {};
        for (const modelId of modelIds) {
          const config = modelConfigsInput[modelId];
          if (!config) continue;
          modelConfigs[modelId] = resolveModelConfig(config);
        }
        const now = new Date().toISOString();
        const apiKey = str(input.apiKey).trim();
        const name = str(input.name).trim() || "自定义模型";
        const existingIndex = input.id
          ? state.modelProviders.findIndex((provider) => provider.id === input.id)
          : -1;
        if (existingIndex >= 0) {
          const previous = state.modelProviders[existingIndex];
          const hasApiKey = input.clearApiKey ? false : apiKey ? true : previous.hasApiKey;
          const apiKeyHint = input.clearApiKey
            ? null
            : apiKey
              ? `••••${apiKey.slice(-4)}`
              : (previous.apiKeyHint ?? null);
          state.modelProviders[existingIndex] = {
            ...previous,
            name,
            apiType: input.apiType,
            baseUrl,
            hasApiKey,
            apiKeyHint,
            modelIds,
            modelNames,
            modelConfigs,
            updatedAt: now,
          };
          const result = syncActiveModelSettings();
          notifyGitAutoSync();
          return result;
        }
        const provider: ModelProvider = {
          id: nextId("mp"),
          name,
          apiType: input.apiType,
          baseUrl,
          hasApiKey: Boolean(apiKey),
          apiKeyHint: apiKey ? `••••${apiKey.slice(-4)}` : null,
          modelIds,
          modelNames,
          modelConfigs,
          createdAt: now,
          updatedAt: now,
        };
        state.modelProviders.push(provider);
        state.settings = {
          ...state.settings,
          activeProviderId: provider.id,
          model: modelIds[0],
        };
        const result = syncActiveModelSettings();
        notifyGitAutoSync();
        return result;
      }
      case "delete_model_provider": {
        const providerId = str(args.providerId);
        state.modelProviders = state.modelProviders.filter(
          (provider) => provider.id !== providerId,
        );
        const result = syncActiveModelSettings();
        notifyGitAutoSync();
        return result;
      }
      case "set_active_model": {
        const providerId = str(args.providerId);
        const modelId = str(args.modelId);
        const provider = state.modelProviders.find((item) => item.id === providerId);
        if (!provider) throw new Error("模型配置不存在或已被删除");
        if (!provider.modelIds.includes(modelId)) throw new Error("该 Model ID 不在当前配置中");
        state.settings = { ...state.settings, activeProviderId: providerId, model: modelId };
        const result = syncActiveModelSettings();
        notifyGitAutoSync();
        return result;
      }
      case "set_title_model": {
        const providerId = str(args.providerId).trim();
        const modelId = str(args.modelId).trim();
        if (!providerId || !modelId) {
          state.settings = { ...state.settings, titleProviderId: null, titleModelId: null };
        } else {
          const provider = state.modelProviders.find((item) => item.id === providerId);
          if (!provider) throw new Error("模型配置不存在或已被删除");
          if (!provider.modelIds.includes(modelId)) throw new Error("该 Model ID 不在当前配置中");
          state.settings = { ...state.settings, titleProviderId: providerId, titleModelId: modelId };
        }
        const result = syncActiveModelSettings();
        notifyGitAutoSync();
        return result;
      }
      case "save_media_provider": {
        const input = (args.input ?? {}) as MediaProviderInput;
        const kind = str(input.kind);
        if (kind !== "image" && kind !== "video") {
          throw new Error("不支持的生成模型类型");
        }
        const protocol = str(input.protocol);
        const allowed =
          kind === "image"
            ? ["openai_images", "google_images", "ark_images", "dashscope_images"]
            : ["ark_videos", "dashscope_videos"];
        if (!allowed.includes(protocol)) {
          throw new Error(`不支持的生成协议：${protocol}`);
        }
        const baseUrl = str(input.baseUrl)
          .trim()
          .replace(/\/+$/, "");
        if (!/^https?:\/\//.test(baseUrl)) {
          throw new Error("Base URL 需要以 http:// 或 https:// 开头");
        }
        const modelIds = (input.modelIds ?? [])
          .map((modelId) => str(modelId).trim())
          .filter((modelId, index, list) => modelId.length > 0 && list.indexOf(modelId) === index);
        if (modelIds.length === 0) throw new Error("请至少添加一个 Model ID");
        const modelNamesInput = input.modelNames ?? {};
        const modelNames: Record<string, string> = {};
        for (const modelId of modelIds) {
          const name = str(modelNamesInput[modelId]).trim();
          if (name) modelNames[modelId] = name;
        }
        const apiKey = str(input.apiKey).trim();
        const name = str(input.name).trim() || "自定义模型";
        const now = new Date().toISOString();
        const existingIndex = input.id
          ? state.mediaProviders.findIndex((provider) => provider.id === input.id)
          : -1;
        if (existingIndex >= 0) {
          const previous = state.mediaProviders[existingIndex];
          const hasApiKey = input.clearApiKey ? false : apiKey ? true : previous.hasApiKey;
          const apiKeyHint = input.clearApiKey
            ? null
            : apiKey
              ? `••••${apiKey.slice(-4)}`
              : (previous.apiKeyHint ?? null);
          state.mediaProviders[existingIndex] = {
            ...previous,
            name,
            kind,
            protocol: protocol as MediaProvider["protocol"],
            baseUrl,
            hasApiKey,
            apiKeyHint,
            modelIds,
            modelNames,
            updatedAt: now,
          };
        } else {
          state.mediaProviders.push({
            id: nextId("media"),
            name,
            kind,
            protocol: protocol as MediaProvider["protocol"],
            baseUrl,
            hasApiKey: Boolean(apiKey),
            apiKeyHint: apiKey ? `••••${apiKey.slice(-4)}` : null,
            modelIds,
            modelNames,
            createdAt: now,
            updatedAt: now,
          });
        }
        const result = syncActiveModelSettings();
        notifyGitAutoSync();
        return result;
      }
      case "delete_media_provider": {
        const providerId = str(args.providerId);
        state.mediaProviders = state.mediaProviders.filter(
          (provider) => provider.id !== providerId,
        );
        const result = syncActiveModelSettings();
        notifyGitAutoSync();
        return result;
      }
      case "verify_media_provider": {
        const input = (args.input ?? {}) as VerifyMediaProviderInput;
        const baseUrl = str(input.baseUrl).trim();
        if (!/^https?:\/\//.test(baseUrl)) {
          throw new Error("Base URL 需要以 http:// 或 https:// 开头");
        }
        return null;
      }
      case "set_active_media_model": {
        const kind = str(args.kind);
        const providerId = str(args.providerId);
        const modelId = str(args.modelId);
        const provider = state.mediaProviders.find((item) => item.id === providerId);
        if (!provider || provider.kind !== kind) {
          throw new Error("所选模型与生成类型不匹配");
        }
        if (!provider.modelIds.includes(modelId)) {
          throw new Error("该 Model ID 不在当前配置中");
        }
        state.settings = {
          ...state.settings,
          ...(kind === "image"
            ? { activeImageProviderId: providerId, activeImageModelId: modelId }
            : { activeVideoProviderId: providerId, activeVideoModelId: modelId }),
        };
        notifyGitAutoSync();
        return state.settings;
      }
      case "get_memo_board":
        return [...state.memoItems];
      case "save_memo_board": {
        const items = (args.items as MemoItem[] | undefined) ?? [];
        state.memoItems = items
          .map((item) => ({ id: item.id, text: item.text.trim(), done: Boolean(item.done) }))
          .filter((item) => item.text && item.id);
        return [...state.memoItems];
      }
      case "get_config_files":
        return { ...rawConfigFiles };
      case "open_config_dir":
        return null;
      case "save_config_file": {
        const name = str(args.name);
        const content = str(args.content);
        if (name !== "models" && name !== "mcp" && name !== "skills") {
          throw new Error("未知的配置文件");
        }
        let parsed: unknown;
        try {
          parsed = JSON.parse(content);
        } catch {
          throw new Error(`${name}.json 解析失败：请检查 JSON 格式`);
        }
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          throw new Error(`${name}.json 解析失败：需要 JSON 对象`);
        }
        rawConfigFiles = { ...rawConfigFiles, [name]: `${content.trimEnd()}\n` };
        notifyGitAutoSync();
        if (name === "models") {
          const providers = (parsed as { providers?: unknown }).providers;
          if (Array.isArray(providers)) {
            const now = new Date().toISOString();
            state.modelProviders = (providers as Partial<ModelProvider>[]).map((provider) => ({
              id: str(provider.id),
              name: str(provider.name),
              apiType: (str(provider.apiType) || "chat_completions") as ModelProvider["apiType"],
              baseUrl: str(provider.baseUrl),
              hasApiKey: false,
              apiKeyHint: null,
              modelIds: Array.isArray(provider.modelIds) ? provider.modelIds : [],
              modelNames: provider.modelNames ?? {},
              modelConfigs: provider.modelConfigs ?? {},
              createdAt: str(provider.createdAt) || now,
              updatedAt: str(provider.updatedAt) || now,
            }));
          }
          const mediaProviders = (parsed as { mediaProviders?: unknown }).mediaProviders;
          if (Array.isArray(mediaProviders)) {
            const now = new Date().toISOString();
            state.mediaProviders = (mediaProviders as Partial<MediaProvider>[]).map((provider) => ({
              id: str(provider.id),
              name: str(provider.name),
              kind: provider.kind === "video" ? "video" : "image",
              protocol: (str(provider.protocol) ||
                (provider.kind === "video" ? "ark_videos" : "openai_images")) as MediaProvider["protocol"],
              baseUrl: str(provider.baseUrl),
              hasApiKey: false,
              apiKeyHint: null,
              modelIds: Array.isArray(provider.modelIds) ? provider.modelIds : [],
              modelNames: provider.modelNames ?? {},
              createdAt: str(provider.createdAt) || now,
              updatedAt: str(provider.updatedAt) || now,
            }));
          }
          return syncActiveModelSettings();
        }
        return { ...state.settings };
      }
      case "get_git_sync_config":
        return { ...gitConfig };
      case "test_git_sync": {
        const input = (args.input ?? {}) as GitSyncInput;
        const username = str(input.username).trim();
        const email = str(input.email).trim();
        const repo = str(input.repo).trim();
        const password = str(input.password).trim();
        if (!username) throw new Error("请填写用户名");
        if (!email.includes("@")) throw new Error("请填写有效的邮箱");
        if (!repo) throw new Error("请填写仓库地址");
        if (!password && !gitConfig.hasPassword) {
          throw new Error("请填写密码或访问令牌");
        }
        const remoteUrl = /^[^/\s]+\/[^/\s]+$/.test(repo)
          ? `https://github.com/${repo}`
          : repo.replace(/\/+$/, "");
        if (!remoteUrl.startsWith("https://") || remoteUrl.includes("@")) {
          throw new Error("请填写 HTTPS 仓库地址");
        }
        const branch = str(input.branch).trim() || "main";
        const syncKey = str(input.syncKey).trim();
        const tail = (password || gitConfig.passwordHint || "••••xxxx").slice(-4);
        gitConfig = {
          ...gitConfig,
          username,
          email,
          repo: remoteUrl,
          branch,
          hasPassword: true,
          passwordHint: `••••${tail}`,
          hasSyncKey: gitConfig.hasSyncKey || Boolean(syncKey),
          syncKeyHint: syncKey
            ? `••••${syncKey.slice(-4)}`
            : gitConfig.syncKeyHint,
        };
        return {
          config: { ...gitConfig },
          fullName: remoteUrl.replace(/^https:\/\//, "").replace(/\.git$/, ""),
          branch,
          defaultBranch: branch,
        };
      }
      case "set_git_auto_sync": {
        const enabled = Boolean(args.enabled);
        if (enabled && !gitConfig.hasPassword) {
          throw new Error("请先完成仓库配置并测试通过后再开启自动同步");
        }
        gitConfig = { ...gitConfig, autoSync: enabled };
        return { ...gitConfig };
      }
      case "sync_git_config": {
        if (!gitConfig.hasPassword) throw new Error("请先完成测试");
        const fullName = gitConfig.repo.replace(/^https:\/\//, "").replace(/\.git$/, "");
        return {
          fullName,
          branch: gitConfig.branch,
          files: 4,
          commit: "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2",
        };
      }
      case "set_approval_mode": {
        const mode = str(args.mode);
        if (mode !== "ask" && mode !== "auto" && mode !== "full") {
          throw new Error("未知的权限模式");
        }
        state.settings = { ...state.settings, approvalMode: mode };
        return mode;
      }
      case "create_workspace": {
        const input = (args.input ?? {}) as CreateWorkspaceInput;
        const name = str(input.name).trim();
        const folders = Array.isArray(input.folders) ? input.folders.map(str).filter(Boolean) : [];
        if (!name) throw new Error("工作区名称不能为空");
        if (folders.length === 0) throw new Error("请至少添加一个文件夹");
        const now = new Date().toISOString();
        const workspace: Workspace = {
          id: nextId("ws"),
          name,
          folders,
          icon: str(input.icon) || "folder",
          color: str(input.color) || "#3b82f6",
          pinned: false,
          ruleProviders: Array.isArray(input.ruleProviders)
            ? input.ruleProviders.map(str).filter(Boolean)
            : ["openwork"],
          includeAgents: input.includeAgents !== false,
          createdAt: now,
          updatedAt: now,
        };
        state.workspaces.push(workspace);
        state.activeWorkspaceId = workspace.id;
        return workspace;
      }
      case "update_workspace": {
        const input = (args.input ?? {}) as UpdateWorkspaceInput;
        const workspace = state.workspaces.find((item) => item.id === input.id);
        if (!workspace) throw new Error("工作区不存在");
        const name = str(input.name).trim();
        if (!name) throw new Error("工作区名称不能为空");
        const folders = Array.isArray(input.folders) ? input.folders.map(str).filter(Boolean) : [];
        if (folders.length === 0) throw new Error("请至少添加一个文件夹");
        const updated: Workspace = {
          ...workspace,
          name,
          folders,
          icon: str(input.icon) || workspace.icon,
          color: str(input.color) || workspace.color,
          ruleProviders: Array.isArray(input.ruleProviders)
            ? input.ruleProviders.map(str).filter(Boolean)
            : (workspace.ruleProviders ?? ["openwork"]),
          includeAgents:
            typeof input.includeAgents === "boolean"
              ? input.includeAgents
              : (workspace.includeAgents ?? true),
          updatedAt: new Date().toISOString(),
        };
        state.workspaces = state.workspaces.map((item) =>
          item.id === updated.id ? updated : item,
        );
        return updated;
      }
      case "set_workspace_pinned": {
        const workspaceId = str(args.workspaceId);
        const workspace = state.workspaces.find((item) => item.id === workspaceId);
        if (!workspace) throw new Error("工作区不存在");
        const updated: Workspace = { ...workspace, pinned: args.pinned === true };
        state.workspaces = state.workspaces.map((item) =>
          item.id === updated.id ? updated : item,
        );
        return updated;
      }
      case "delete_workspace": {
        const workspaceId = str(args.workspaceId);
        if (!state.workspaces.some((item) => item.id === workspaceId)) {
          throw new Error("工作区不存在");
        }
        state.workspaces = state.workspaces.filter((item) => item.id !== workspaceId);
        state.sessions = state.sessions.map((session) =>
          session.workspaceId === workspaceId ? { ...session, workspaceId: null } : session,
        );
        if (state.activeWorkspaceId === workspaceId) {
          state.activeWorkspaceId = state.workspaces[0]?.id ?? null;
        }
        return null;
      }
      case "set_active_workspace": {
        const workspaceId = str(args.workspaceId);
        const workspace = state.workspaces.find((item) => item.id === workspaceId);
        if (!workspace) throw new Error("工作区不存在");
        state.activeWorkspaceId = workspace.id;
        return workspace;
      }
      case "open_workspace_window": {
        const workspaceId = str(args.workspaceId);
        if (!state.workspaces.some((item) => item.id === workspaceId)) {
          throw new Error("工作区不存在");
        }
        return null;
      }
      case "git_repo_info": {
        const workspaceId = str(args.workspaceId);
        const workspace = state.workspaces.find((item) => item.id === workspaceId);
        if (!workspace) throw new Error("工作区不存在");
        const branches = (state.gitBranches[workspaceId] ??= {
          current: "master",
          branches: ["master"],
        });
        const info: GitBranchInfo = {
          isRepo: true,
          current: branches.current,
          branches: branches.branches,
          worktreeSupported: workspace.folders.length === 1,
        };
        return info;
      }
      case "git_checkout_branch": {
        const workspaceId = str(args.workspaceId);
        const branch = str(args.branch).trim();
        const workspace = state.workspaces.find((item) => item.id === workspaceId);
        if (!workspace) throw new Error("工作区不存在");
        const branches = (state.gitBranches[workspaceId] ??= {
          current: "master",
          branches: ["master"],
        });
        if (!branches.branches.includes(branch)) throw new Error(`本地分支不存在：${branch}`);
        branches.current = branch;
        const info: GitBranchInfo = {
          isRepo: true,
          current: branches.current,
          branches: branches.branches,
          worktreeSupported: workspace.folders.length === 1,
        };
        return info;
      }
      case "enable_session_worktree": {
        const sessionId = str(args.sessionId);
        const session = requireSession(sessionId);
        const workspace = state.workspaces.find((item) => item.id === session.workspaceId);
        if (!workspace || workspace.folders.length !== 1) throw new Error("仅支持单文件夹 Git 仓库工作区");
        if (session.worktreePath) return session;
        const branch = `openwork/${sessionId.replace(/[^a-zA-Z0-9]/g, "").slice(-6)}`;
        const updated: Session = {
          ...session,
          worktreeBranch: branch,
          worktreePath: `/Users/demo/.openwork/worktrees/${sessionId}`,
          worktreeBase: "master",
          worktreeSource: workspace.folders[0],
          updatedAt: new Date().toISOString(),
        };
        saveSession(updated);
        return updated;
      }
      case "remove_session_worktree": {
        const sessionId = str(args.sessionId);
        const session = requireSession(sessionId);
        const keptBranch = session.worktreeBranch ?? null;
        const updated: Session = {
          ...session,
          worktreeBranch: null,
          worktreePath: null,
          worktreeBase: null,
          worktreeSource: null,
          updatedAt: new Date().toISOString(),
        };
        saveSession(updated);
        return { session: updated, keptBranch };
      }
      case "open_session_worktree":
        return null;
      case "search_messages": {
        const query = str(args.query).trim().toLowerCase();
        const limit = typeof args.limit === "number" ? args.limit : 20;
        const hits: SearchHit[] = [];
        for (const session of state.sessions) {
          for (const message of state.messages[session.id] ?? []) {
            if (!query || !message.content.toLowerCase().includes(query)) continue;
            const index = message.content.toLowerCase().indexOf(query);
            hits.push({
              sessionId: session.id,
              sessionTitle: session.title,
              messageId: message.id,
              snippet: message.content.slice(Math.max(0, index - 12), index + 60),
              createdAt: message.createdAt,
            });
            if (hits.length >= limit) return hits;
          }
        }
        return hits;
      }
      case "list_artifacts":
        return state.artifacts[str(args.sessionId)] ?? [];
      case "preview_artifact": {
        const artifactId = str(args.artifactId);
        const artifact = Object.values(state.artifacts)
          .flat()
          .find((item) => item.id === artifactId);
        if (!artifact) throw new Error("产物记录不存在");
        const content = state.files[artifact.relativePath];
        const ext = artifact.name.includes(".")
          ? artifact.name.slice(artifact.name.lastIndexOf(".") + 1).toLowerCase()
          : "";
        const kind =
          ext === "md" || ext === "markdown"
            ? "markdown"
            : ext === "csv" || ext === "tsv"
              ? "csv"
              : "text";
        const preview: ArtifactPreview = {
          artifact,
          exists: content !== undefined,
          kind,
          text: content ?? null,
          dataUrl: null,
          sheets: null,
          truncated: false,
          size: content?.length ?? artifact.size,
          modifiedAt: artifact.createdAt,
          canRevert: false,
        };
        return preview;
      }
      case "write_export_file": {
        const path = str(args.path);
        const content = str(args.content);
        if (!path.trim()) throw new Error("导出路径不能为空");
        state.exports.push({ path, content });
        return path;
      }
      case "list_tasks":
        return state.tasks[str(args.sessionId)] ?? [];
      case "list_agent_processes":
        return [];
      case "stop_agent_process":
        return null;
      case "get_runtime_environment":
        return {
          os: "macos",
          arch: "aarch64",
          shell: "/bin/zsh",
          node: "v24.22.1",
          python: {
            program: "python3",
            version: "Python 3.12.4",
            libraries: ["python-docx", "openpyxl", "python-pptx"],
            missingLibraries: ["pymupdf"],
          },
          git: "git version 2.51.0",
        };
      case "install_office_libraries":
        return {
          os: "macos",
          arch: "aarch64",
          shell: "/bin/zsh",
          node: "v24.22.1",
          python: {
            program: "python3",
            version: "Python 3.12.4",
            libraries: ["python-docx", "openpyxl", "python-pptx", "pymupdf"],
            missingLibraries: [],
          },
          git: "git version 2.51.0",
        };
      case "clipboard_write":
        return null;
      case "get_permissions":
        return {
          version: 1,
          mode: "auto",
          tools: { file_delete: "ask" },
          commandRules: [],
          pathRules: [],
        };
      case "save_permissions":
        return args.config;
      case "list_audit":
        return state.audit[str(args.sessionId)] ?? [];
      case "list_workspace_dir": {
        const path = str(args.path);
        return listDirectory(state.files, state.dirs, path);
      }
      case "search_workspace_files": {
        const query = str(args.query).trim().toLowerCase();
        if (!query) return [];
        const workspaceId = str(args.workspaceId) || null;
        if (workspaceId && workspaceId !== WORKSPACE_ID) return [];
        return Object.keys(state.files)
          .filter((path) => path.toLowerCase().includes(query))
          .slice(0, 80)
          .map((path) => {
            const content = state.files[path];
            return {
              name: path.slice(path.lastIndexOf("/") + 1),
              path,
              kind: "file",
              size: content.length,
            };
          });
      }
      case "read_workspace_file": {
        const path = str(args.path);
        const content = state.files[path];
        if (content === undefined) throw new Error(`文件不存在：${path}`);
        const file: WorkspaceFile = { path, content, size: content.length };
        return file;
      }
      case "write_workspace_file": {
        const path = str(args.path);
        const content = str(args.content);
        if (state.files[path] === undefined) throw new Error(`文件不存在：${path}`);
        state.files[path] = content;
        const result: WorkspaceWriteResult = { path, size: content.length };
        return result;
      }
      case "create_workspace_file": {
        const path = str(args.path);
        if (state.files[path] !== undefined) throw new Error(`文件已存在：${path}`);
        state.files[path] = "";
        const result: WorkspaceWriteResult = { path, size: 0 };
        return result;
      }
      case "create_workspace_dir": {
        const path = str(args.path).trim().replace(/\/+$/, "");
        if (!path) throw new Error("请填写文件夹名称");
        const exists =
          state.dirs.includes(path) ||
          Object.keys(state.files).some((item) => item.startsWith(`${path}/`));
        if (exists) throw new Error(`文件夹已存在：${path}`);
        state.dirs.push(path);
        return { path, size: 0 };
      }
      case "rename_workspace_file": {
        const path = str(args.path);
        const newName = str(args.newName).trim();
        if (
          !newName ||
          newName === "." ||
          newName === ".." ||
          newName.includes("/") ||
          newName.includes("\\")
        ) {
          throw new Error("请输入有效的名称");
        }
        const nextPath = path.includes("/")
          ? `${path.slice(0, path.lastIndexOf("/"))}/${newName}`
          : newName;
        const hasDir = (target: string) =>
          state.dirs.includes(target) ||
          Object.keys(state.files).some((item) => item.startsWith(`${target}/`));
        if (state.files[path] !== undefined) {
          if (state.files[nextPath] !== undefined || hasDir(nextPath)) {
            throw new Error(`同名项目已存在：${newName}`);
          }
          const content = state.files[path];
          delete state.files[path];
          state.files[nextPath] = content;
          return { path: nextPath, size: content.length };
        }
        if (!hasDir(path)) throw new Error(`文件不存在：${path}`);
        if (state.files[nextPath] !== undefined || hasDir(nextPath)) {
          throw new Error(`同名项目已存在：${newName}`);
        }
        const prefix = `${path}/`;
        const nextPrefix = `${nextPath}/`;
        const movedFiles = Object.entries(state.files).filter(([item]) =>
          item.startsWith(prefix),
        );
        for (const [item, content] of movedFiles) {
          delete state.files[item];
          state.files[`${nextPrefix}${item.slice(prefix.length)}`] = content;
        }
        const movedDirs = state.dirs.filter(
          (item) => item === path || item.startsWith(prefix),
        );
        state.dirs = state.dirs.filter((item) => item !== path && !item.startsWith(prefix));
        for (const item of movedDirs) {
          state.dirs.push(item === path ? nextPath : `${nextPrefix}${item.slice(prefix.length)}`);
        }
        return { path: nextPath, size: 0 };
      }
      case "delete_workspace_file": {
        const path = str(args.path);
        if (state.files[path] !== undefined) {
          delete state.files[path];
          return null;
        }
        const prefix = `${path}/`;
        const hasDir =
          state.dirs.includes(path) ||
          Object.keys(state.files).some((item) => item.startsWith(prefix));
        if (!hasDir) throw new Error(`文件不存在：${path}`);
        for (const item of Object.keys(state.files)) {
          if (item.startsWith(prefix)) delete state.files[item];
        }
        state.dirs = state.dirs.filter((item) => item !== path && !item.startsWith(prefix));
        return null;
      }
      case "workspace_file_abs_path": {
        const path = str(args.path);
        const exists =
          state.files[path] !== undefined ||
          state.dirs.includes(path) ||
          Object.keys(state.files).some((item) => item.startsWith(`${path}/`));
        if (!exists) throw new Error(`文件不存在：${path}`);
        const workspace =
          state.workspaces.find((item) => item.id === state.activeWorkspaceId) ?? state.workspaces[0];
        return `${workspace?.folders[0] ?? "/Users/demo/project-a"}/${path}`;
      }
      case "open_workspace_file": {
        const path = str(args.path);
        const reveal = args.reveal === true;
        const isDir =
          state.dirs.includes(path) ||
          Object.keys(state.files).some((item) => item.startsWith(`${path}/`));
        if (state.files[path] === undefined && !(reveal && isDir)) {
          throw new Error(`文件不存在：${path}`);
        }
        return null;
      }
      case "open_workspace_in": {
        if (cmd === "open_workspace_in") {
          const workspaceId = str(args.workspaceId);
          const target = str(args.target);
          if (!state.workspaces.some((item) => item.id === workspaceId)) {
            throw new Error("工作区不存在");
          }
          if (target !== "finder" && target !== "terminal") {
            throw new Error(`不支持的打开方式：${target}`);
          }
        }
        return null;
      }
      case "open_artifact":
      case "reveal_artifact":
      case "open_external":
      case "browser_open":
      case "browser_set_bounds":
      case "browser_history":
      case "browser_close":
        return null;
      case "browser_state":
        return null;
      case "terminal_create": {
        const workspaceId = str(args.workspaceId);
        const workspace = workspaceId
          ? state.workspaces.find((item) => item.id === workspaceId)
          : undefined;
        const cwd = workspace?.folders[0] ?? "/Users/demo";
        const id = nextId("term");
        mockTerminals.set(id, { cwd, buffer: "" });
        const name = cwd.split("/").filter(Boolean).pop() ?? "home";
        window.setTimeout(() => {
          if (!mockTerminals.has(id)) return;
          void emit("terminal-output", {
            id,
            data: `\x1b[32mdemo@Mac\x1b[0m \x1b[34m${name}\x1b[0m % `,
          });
        }, 30);
        return { id, cwd, shell: "/bin/zsh" };
      }
      case "terminal_write": {
        const id = str(args.id);
        const data = str(args.data);
        const session = mockTerminals.get(id);
        if (!session) throw new Error("终端会话不存在或已关闭");
        let output = "";
        for (const char of data) {
          if (char === "\r") {
            const command = session.buffer.trim();
            session.buffer = "";
            output += "\r\n";
            if (command) output += `mock: ${command}\r\n`;
            output += "$ ";
          } else if (char === "\u007f") {
            if (session.buffer) {
              session.buffer = session.buffer.slice(0, -1);
              output += "\b \b";
            }
          } else if (char === "\u0003") {
            session.buffer = "";
            output += "^C\r\n$ ";
          } else {
            session.buffer += char;
            output += char;
          }
        }
        if (output) emitTerminalOutput(id, output);
        return null;
      }
      case "terminal_resize":
        return null;
      case "terminal_kill": {
        const id = str(args.id);
        mockTerminals.delete(id);
        void emit("terminal-exit", { id });
        return null;
      }
      case "plugin:dialog|open": {
        const options = (args.options ?? args) as { directory?: boolean; multiple?: boolean };
        if (options.directory) {
          return options.multiple ? ["/Users/demo/project-a"] : "/Users/demo/project-a";
        }
        return null;
      }
      case "plugin:dialog|save": {
        const options = (args.options ?? args) as { defaultPath?: string };
        return options.defaultPath ? `/Users/demo/Downloads/${options.defaultPath}` : "/Users/demo/Downloads/export";
      }
      case "plugin:window|is_maximized":
        return false;
      case "plugin:window|minimize":
      case "plugin:window|toggle_maximize":
      case "plugin:window|close":
      case "plugin:window|start_dragging":
      case "plugin:window|internal_toggle_maximize":
        return null;
      default:
        throw new Error(`未模拟的 Tauri 命令：${cmd}`);
    }
  };

  mockIPC(
    (cmd, payload) => {
      const args = (payload ?? {}) as Record<string, unknown>;
      state.calls.push({ command: cmd, args });
      return handleCommand(cmd, args);
    },
    { shouldMockEvents: true },
  );

  window.__openworkMock = {
    state,
    emitEvent: emitAgentEvent,
    emitGitAutoSync,
    requestApproval,
  };
}
