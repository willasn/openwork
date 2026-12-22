import { expect, test } from "@playwright/test";
import type { MockApproval, MockState } from "../src/lib/tauriMock";

type MockWindow = Window & {
  __openworkMock: {
    state: MockState;
    requestApproval: (request: Omit<MockApproval, "approved">) => Promise<void>;
  };
};

test.beforeEach(async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("button", { name: /新建任务/ })).toBeVisible();
});

test("启动后渲染会话、消息与右侧工作台", async ({ page }) => {
  await expect(page.getByRole("button", { name: /整理工作区资料/ }).first()).toBeVisible();
  await expect(page.getByRole("button", { name: /写一份周报/ }).first()).toBeVisible();
  await expect(page.getByText("先帮我盘点一下工作区里的文件，再写一份摘要。")).toBeVisible();
  await expect(page.getByText("我先看一下工作区里的资料。")).toBeVisible();
  await expect(page.getByRole("heading", { name: "工作区概览" })).toBeVisible();
  await expect(page.getByText("OpenWork", { exact: true })).toHaveCount(1);
  await expect(page.getByRole("button", { name: "Token 用量 2.5K" })).toBeVisible();
  await expect(page.locator("section").getByText("查看目录")).toBeVisible();
  await expect(page.getByRole("button", { name: "展开步骤详情" }).first()).toBeVisible();

  await page.getByRole("button", { name: "打开右侧栏" }).click();
  const panel = page.getByRole("complementary", { name: "右侧栏" });
  await expect(panel.getByRole("button", { name: "打开内置浏览器" })).toBeVisible();
  await expect(panel.getByRole("button", { name: "打开终端" })).toBeVisible();
  await panel.getByRole("button", { name: "打开工作区文件" }).click();
  await expect(panel.getByText("演示工作区")).toBeVisible();
  await expect(panel.getByRole("button", { name: /工作区概要\.md/ })).toBeVisible();
});

test("右上角可在访达与终端间切换并打开工作区", async ({ page }) => {
  const finderButton = page.getByRole("button", { name: "在访达中打开工作区" });
  await expect(finderButton).toBeVisible();
  await expect(page.getByRole("button", { name: "打开右侧栏" })).toBeVisible();

  await page.getByRole("button", { name: "选择打开方式" }).click();
  const menu = page.getByRole("listbox", { name: "选择打开方式" });
  await expect(menu).toBeVisible();
  await expect(menu.getByRole("option", { name: "访达" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await expect(menu.getByRole("option", { name: "终端" })).toBeVisible();

  await menu.getByRole("option", { name: "终端" }).click();
  await expect(menu).toBeHidden();
  const terminalButton = page.getByRole("button", { name: "在终端中打开工作区" });
  await expect(terminalButton).toBeVisible();

  await terminalButton.click();
  const calls = await page.evaluate(() =>
    (window as unknown as MockWindow).__openworkMock.state.calls
      .filter((call) => call.command === "open_workspace_in")
      .map((call) => call.args),
  );
  expect(calls).toEqual([
    { workspaceId: "ws-demo", target: "terminal" },
    { workspaceId: "ws-demo", target: "terminal" },
  ]);

  await page.reload();
  await expect(page.getByRole("button", { name: "在终端中打开工作区" })).toBeVisible();
});

test("收起侧边栏后显示竖排快捷入口并可展开搜索与设置", async ({ page }) => {
  await page.getByRole("button", { name: "收起侧边栏" }).click();
  const rail = page.getByRole("navigation", { name: "快捷入口" });
  await expect(rail).toBeVisible();
  for (const name of ["新建任务", "搜索", "自动化", "工作区", "最近任务"]) {
    await expect(rail.getByRole("button", { name })).toBeVisible();
  }
  await expect(rail.getByRole("button", { name: "最近任务" })).toContainText("2");
  await expect(page.getByRole("button", { name: "设置", exact: true })).toBeVisible();

  await rail.getByRole("button", { name: "搜索" }).click();
  await expect(page.getByLabel("搜索会话与消息")).toBeFocused();

  await page.getByRole("button", { name: "收起侧边栏" }).click();
  await page.getByRole("button", { name: "设置", exact: true }).click();
  await expect(page.getByRole("heading", { name: "设置", exact: true })).toBeVisible();
});

test("收起侧边栏后可直接进入自动化与新建任务", async ({ page }) => {
  await page.getByRole("button", { name: "收起侧边栏" }).click();
  const rail = page.getByRole("navigation", { name: "快捷入口" });
  await rail.getByRole("button", { name: "自动化" }).click();
  await expect(page.getByRole("heading", { name: "自动化", exact: true })).toBeVisible();

  await rail.getByRole("button", { name: "新建任务" }).click();
  await expect(
    page.getByRole("heading", { name: /早上好|下午好|晚上好|夜深了/ }),
  ).toBeVisible();
});

test("新建任务并发送消息后收到流式回复", async ({ page }) => {
  await page.getByRole("button", { name: /新建任务/ }).click();
  await expect(
    page.getByRole("heading", { name: /早上好|下午好|晚上好|夜深了/ }),
  ).toBeVisible();
  await expect(page.getByText("想做点什么？")).toBeVisible();

  await page.getByLabel("输入任务内容").fill("帮我整理本周的会议纪要");
  await page.getByRole("button", { name: "发送" }).click();

  await expect(page.getByText("帮我整理本周的会议纪要", { exact: true }).first()).toBeVisible();
  await expect(page.getByText(/这是本地模拟回复/)).toBeVisible({ timeout: 5000 });
  await expect(page.getByText("已完成", { exact: true }).first()).toBeVisible();
  await expect(page.getByText("mock-model", { exact: true })).toBeVisible();
  await expect(page.getByText("tok/s")).toHaveCount(0);
  const tokens = page.getByRole("button", { name: "Token 用量 1.3K" });
  await expect(tokens).toBeVisible();
  await tokens.hover();
  const tooltip = page.getByRole("tooltip");
  await expect(tooltip).toBeVisible();
  await expect(tooltip).toContainText("Token 用量");
  await expect(tooltip).toContainText("输入");
  await expect(tooltip).toContainText("1.2K");
  await expect(tooltip).toContainText("输出");
  await expect(tooltip).toContainText("64");
  await expect(tooltip).toContainText("总消耗");
  await expect(tooltip).toContainText("1.3K");
  await expect(tooltip).not.toContainText("缓存率");
  await expect(tooltip).not.toContainText("tok/s");
  await expect(page.getByRole("button", { name: "打开右侧栏" })).toBeVisible();
});

test("对话进行中可点击停止中断", async ({ page }) => {
  await page.getByRole("button", { name: /新建任务/ }).click();
  await page.getByLabel("输入任务内容").fill("整理季度复盘");
  await page.getByRole("button", { name: "发送" }).click();

  const stop = page.getByRole("button", { name: "停止", exact: true });
  await expect(stop).toBeVisible();
  await stop.click();

  await expect(page.getByText("已中断", { exact: true }).first()).toBeVisible();
  await expect(page.getByRole("button", { name: "发送", exact: true })).toBeVisible();
  await expect(page.getByText(/这是本地模拟回复/)).toHaveCount(0);
});

test("新建任务默认不指定工作区，可在输入框选择工作区", async ({ page }) => {
  await page.getByRole("button", { name: /新建任务/ }).click();
  const picker = page.getByRole("button", { name: "选择工作区", exact: true });
  await expect(picker).toBeVisible();

  await picker.click();
  await expect(page.getByRole("listbox", { name: "选择工作区" })).toBeVisible();
  await expect(page.getByRole("option", { name: "不指定工作区" })).toHaveAttribute(
    "aria-selected",
    "true",
  );

  await page.getByRole("option", { name: "演示工作区" }).click();
  await expect(page.getByRole("listbox", { name: "选择工作区" })).toBeHidden();
  await expect(page.getByRole("button", { name: "演示工作区", exact: true }).last()).toBeVisible();

  await page.getByLabel("输入任务内容").fill("帮我看看这个工作区的文件");
  await page.getByRole("button", { name: "发送" }).click();
  await expect(page.getByText(/这是本地模拟回复/)).toBeVisible({ timeout: 5000 });

  const workspaceId = await page.evaluate(() => {
    const mock = (window as MockWindow).__openworkMock.state;
    return mock.sessions.find((item) => item.id !== "s-1" && item.id !== "s-2")?.workspaceId;
  });
  expect(workspaceId).toBe("ws-demo");
});

test("工作区新建会话先作为草稿，发送消息后才持久化", async ({ page }) => {
  const beforeCount = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.sessions.length,
  );

  await page.getByRole("button", { name: "新建会话" }).click();
  await expect(
    page.getByRole("heading", { name: /早上好|下午好|晚上好|夜深了/ }),
  ).toBeVisible();
  await expect(page.getByTitle("选择工作区")).toContainText("演示工作区");
  expect(
    await page.evaluate(() => (window as MockWindow).__openworkMock.state.sessions.length),
  ).toBe(beforeCount);

  await page.getByLabel("输入任务内容").fill("继续检查依赖配置");
  await page.getByRole("button", { name: "发送" }).click();
  await expect(page.getByRole("button", { name: /继续检查依赖配置/ }).first()).toBeVisible();

  const created = await page.evaluate(() =>
    (window as MockWindow).__openworkMock.state.sessions.find(
      (item) => item.title === "继续检查依赖配置",
    ),
  );
  expect(created?.workspaceId).toBe("ws-demo");
});

test("审批弹窗允许执行后关闭并记录审计", async ({ page }) => {
  const approvalRequest = {
    approvalId: "ap-1",
    sessionId: "s-1",
    taskId: "t-1",
    stepId: "st-1",
    command: "python3 scripts/report.py",
    cwd: "/Users/demo/workspace",
    reason: "生成周报数据",
  };
  await page.evaluate(
    (request) => (window as MockWindow).__openworkMock.requestApproval(request),
    approvalRequest,
  );

  await expect(page.getByText("需要你确认这条命令")).toBeVisible();
  await expect(page.getByText("python3 scripts/report.py")).toBeVisible();
  await expect(page.getByText("生成周报数据")).toBeVisible();

  await page.getByRole("button", { name: "允许执行" }).click();
  await expect(page.getByText("需要你确认这条命令")).toBeHidden();

  const auditDecision = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.audit["s-1"].at(-1)?.decision,
  );
  expect(auditDecision).toBe("allowed");
});

test("设置弹窗通过添加模型弹窗保存模型配置", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await expect(page.getByRole("heading", { name: "设置", exact: true })).toBeVisible();

  await page.getByRole("button", { name: "添加模型", exact: true }).click();
  await expect(page.getByRole("heading", { name: "添加模型" })).toBeVisible();

  await page.getByLabel("接口地址（Base URL）").fill("https://api.example.com/v1");
  await page.getByLabel("API Key", { exact: true }).fill("sk-demo-1234");

  await page.getByLabel("Model ID", { exact: true }).fill("my-local-model");
  await page.getByRole("button", { name: "添加", exact: true }).click();
  await expect(page.getByLabel("my-local-model 的显示名称")).toHaveValue("my-local-model");
  await page.getByLabel("my-local-model 的显示名称").fill("本地模型");
  await page.getByRole("button", { name: "my-local-model 支持 600K" }).click();
  await page.getByRole("button", { name: "my-local-model 支持 800K" }).click();
  await page.getByRole("button", { name: "my-local-model 支持 1M" }).click();
  await page.getByRole("button", { name: "my-local-model 默认 400K" }).click();
  await expect(
    page.getByRole("button", { name: "my-local-model 思考强度 高" }),
  ).toBeDisabled();
  await page.getByRole("button", { name: "my-local-model 能力 视觉" }).click();
  await page.getByRole("button", { name: "my-local-model 能力 思考模式" }).click();
  for (const label of ["最小", "低", "极高", "最大"]) {
    await page.getByRole("button", { name: `my-local-model 思考强度 ${label}` }).click();
  }

  await page.getByRole("button", { name: "选择 Model ID" }).click();
  await expect(page.getByRole("checkbox", { name: "gpt-4o-mini" })).toBeVisible();
  await page.getByRole("checkbox", { name: "gpt-4o-mini" }).check();
  await page.getByRole("button", { name: "完成" }).click();
  await expect(page.getByRole("checkbox", { name: "gpt-4o-mini" })).toBeHidden();
  await expect(page.getByRole("button", { name: "gpt-4o-mini", exact: true })).toBeVisible();
  await expect(page.getByLabel("Model ID", { exact: true })).toHaveCount(0);
  await expect(page.getByLabel("gpt-4o-mini 的显示名称")).toHaveValue("gpt-4o-mini");
  await page.getByLabel("gpt-4o-mini 的显示名称").fill("GPT-4o Mini");
  await page.getByRole("button", { name: "保存", exact: true }).click();

  await expect(page.getByText("模型已添加")).toBeVisible();
  await expect(page.getByRole("heading", { name: "添加模型" })).toBeHidden();
  await expect(page.getByText("自定义模型")).toBeVisible();
  await expect(page.getByText("本地模型", { exact: true })).toBeVisible();
  await expect(page.getByText("GPT-4o Mini", { exact: true })).toBeVisible();
  await expect(page.getByText("my-local-model", { exact: true })).toBeVisible();

  const saved = await page.evaluate(() => {
    const mock = (window as MockWindow).__openworkMock.state;
    return {
      modelIds: mock.modelProviders.at(-1)?.modelIds,
      modelNames: mock.modelProviders.at(-1)?.modelNames,
      modelConfigs: mock.modelProviders.at(-1)?.modelConfigs,
      model: mock.settings.model,
      modelDisplayName: mock.settings.modelDisplayName,
      apiKeyHint: mock.modelProviders.at(-1)?.apiKeyHint,
    };
  });
  expect(saved.modelIds).toEqual(["my-local-model", "gpt-4o-mini"]);
  expect(saved.modelNames).toEqual({
    "my-local-model": "本地模型",
    "gpt-4o-mini": "GPT-4o Mini",
  });
  expect(saved.modelConfigs).toEqual({
    "my-local-model": {
      contextWindows: ["200K", "400K"],
      defaultContextWindow: "400K",
      capabilities: ["vision", "thinking"],
      thinkingEfforts: ["medium", "high"],
      thinkingEffort: "medium",
    },
    "gpt-4o-mini": {
      contextWindows: ["200K", "400K", "600K", "800K", "1M"],
      defaultContextWindow: "200K",
      capabilities: [],
      thinkingEfforts: [],
      thinkingEffort: "",
    },
  });
  expect(saved.model).toBe("my-local-model");
  expect(saved.modelDisplayName).toBe("本地模型");
  expect(saved.apiKeyHint).toBe("••••1234");

  const slider = page.getByLabel("本地模型 上下文窗口");
  await expect(slider).toHaveValue("1");
  await slider.focus();
  await page.keyboard.press("ArrowLeft");
  await expect(slider).toHaveValue("0");
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as MockWindow).__openworkMock.state.modelProviders
            .at(-1)
            ?.modelConfigs["my-local-model"]?.defaultContextWindow,
      ),
    )
    .toBe("200K");

  await page.getByRole("button", { name: "本地模型 思考强度 高" }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as MockWindow).__openworkMock.state.modelProviders
            .at(-1)
            ?.modelConfigs["my-local-model"]?.thinkingEffort,
      ),
    )
    .toBe("high");

  await page.getByRole("button", { name: "返回应用" }).click();
  await expect(page.getByText("模型 · 本地模型")).toBeVisible();
});

test("添加模型保存前验证连通性，失败时不写入配置", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "添加模型", exact: true }).click();

  const before = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.modelProviders.length,
  );
  await page.getByLabel("接口地址（Base URL）").fill("https://invalid.example.com/v1");
  await page.getByLabel("Model ID", { exact: true }).fill("broken-model");
  await page.getByRole("button", { name: "添加", exact: true }).click();
  await page.getByRole("button", { name: "保存", exact: true }).click();

  await expect(page.getByText(/无法连接模型服务/)).toBeVisible();
  await expect(page.getByRole("heading", { name: "添加模型" })).toBeVisible();
  const afterFailure = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.modelProviders.length,
  );
  expect(afterFailure).toBe(before);

  await page.getByLabel("接口地址（Base URL）").fill("https://api.example.com/v1");
  await page.getByLabel("API Key", { exact: true }).fill("sk-demo-1234");
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByRole("heading", { name: "添加模型" })).toBeHidden();
  const afterSuccess = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.modelProviders.length,
  );
  expect(afterSuccess).toBe(before + 1);
});

test("添加模型弹窗支持 OpenCodeGo 预设与 Anthropic 协议并可编辑模型服务", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "添加模型", exact: true }).click();
  await page.getByRole("combobox", { name: "供应商" }).click();
  await page.getByRole("option", { name: "OpenCodeGo" }).click();
  await expect(page.getByLabel("接口地址（Base URL）")).toHaveValue(
    "https://opencode.ai/inference/go/openai/v1",
  );
  await page.getByRole("combobox", { name: "API 类型" }).click();
  await page.getByRole("option", { name: "Anthropic Messages API" }).click();
  await page.getByLabel("接口地址（Base URL）").fill("https://api.anthropic.com");

  await page.getByRole("button", { name: "选择 Model ID" }).click();
  await expect(page.getByRole("checkbox", { name: "claude-sonnet-4-5" })).toBeVisible();
  await page.getByRole("checkbox", { name: "claude-sonnet-4-5" }).check();
  await page.getByRole("button", { name: "完成" }).click();
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByText("OpenCodeGo")).toBeVisible();
  await expect(page.getByRole("button", { name: "设为当前" })).toHaveCount(0);

  const countBefore = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.modelProviders.length,
  );
  const openCodeId = await page.evaluate(
    () =>
      (window as MockWindow).__openworkMock.state.modelProviders.find(
        (provider) => provider.name === "OpenCodeGo",
      )?.id,
  );

  await page.getByRole("button", { name: "编辑 OpenCodeGo" }).click();
  await expect(page.getByRole("heading", { name: "编辑模型" })).toBeVisible();
  await expect(page.getByLabel("接口地址（Base URL）")).toHaveValue("https://api.anthropic.com");
  const displayNameInput = page.getByLabel("claude-sonnet-4-5 的显示名称");
  await expect(displayNameInput).toHaveValue("claude-sonnet-4-5");
  await displayNameInput.fill("Claude Sonnet");
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByRole("heading", { name: "编辑模型" })).toBeHidden();

  const afterEdit = await page.evaluate(() => {
    const state = (window as MockWindow).__openworkMock.state;
    const provider = state.modelProviders.find((item) => item.name === "OpenCodeGo");
    return {
      count: state.modelProviders.length,
      id: provider?.id,
      modelIds: provider?.modelIds,
      modelNames: provider?.modelNames,
    };
  });
  expect(afterEdit.count).toBe(countBefore);
  expect(afterEdit.id).toBe(openCodeId);
  expect(afterEdit.modelIds).toEqual(["claude-sonnet-4-5"]);
  expect(afterEdit.modelNames?.["claude-sonnet-4-5"]).toBe("Claude Sonnet");

  await page.getByRole("button", { name: "编辑 演示模型服务" }).click();
  await expect(page.getByRole("heading", { name: "编辑模型" })).toBeVisible();
  await expect(page.getByLabel("接口地址（Base URL）")).toHaveValue("https://api.openai.com/v1");
  await expect(page.getByLabel("API Key", { exact: true })).toHaveAttribute(
    "placeholder",
    "留空则保留现有 API Key",
  );
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByRole("heading", { name: "编辑模型" })).toBeHidden();
  const mockProvider = await page.evaluate(
    () =>
      (window as MockWindow).__openworkMock.state.modelProviders.find(
        (provider) => provider.id === "mp-1",
      ),
  );
  expect(mockProvider?.hasApiKey).toBe(true);
  expect(mockProvider?.apiKeyHint).toBe("••••mock");
});

test("设置中可开启联网搜索并保存 Exa API Key", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "运行与工具" }).click();

  const toggle = page.getByRole("switch", { name: "联网搜索" });
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await expect(page.getByText("web_search")).toBeVisible();
  await expect(page.getByText("web_fetch")).toBeVisible();
  await page.getByLabel("Exa API Key").fill("sk-exa-demo-1234");
  await page.getByRole("button", { name: "保存设置" }).click();

  await expect(page.getByRole("heading", { name: "设置", exact: true })).toBeHidden();
  const settings = await page.evaluate(() => (window as MockWindow).__openworkMock.state.settings);
  expect(settings.webSearchEnabled).toBe(true);
  expect(settings.webSearchProvider).toBe("exa");
  expect(settings.webSearchApiKeyHints.exa).toBe("••••1234");
});

test("设置中可切换搜索提供商并分别保存 API Key", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "运行与工具" }).click();
  await page.getByRole("switch", { name: "联网搜索" }).click();
  await page.getByLabel("搜索提供商").selectOption("parallel");
  await page.getByLabel("Parallel API Key").fill("par-key-5678");
  await page.getByRole("button", { name: "保存设置" }).click();

  await expect(page.getByRole("heading", { name: "设置", exact: true })).toBeHidden();
  const settings = await page.evaluate(() => (window as MockWindow).__openworkMock.state.settings);
  expect(settings.webSearchProvider).toBe("parallel");
  expect(settings.webSearchApiKeyHints.parallel).toBe("••••5678");
  expect(settings.webSearchApiKeyHints.exa).toBeUndefined();
});

test("右侧文件面板可读取并保存文件", async ({ page }) => {
  await page.getByTitle(/点击浏览工作区文件/).first().click();
  const panel = page.getByRole("complementary", { name: "右侧栏" });
  await expect(panel.getByRole("button", { name: "工作区文件", exact: true })).toBeVisible();

  await panel.getByRole("button", { name: /notes/ }).click();
  await expect(panel.getByRole("button", { name: /todo\.md/ })).toBeVisible();

  await panel.getByRole("button", { name: /工作区概要\.md/ }).click();
  const editor = panel.getByLabel("编辑 工作区概要.md");
  await expect(editor).toContainText("OpenWork 示例工作区");

  await editor.fill("# 工作区概要\n\n已通过模拟环境更新");
  await panel.getByRole("button", { name: "保存文件" }).click();
  await expect(panel.getByText("已保存")).toBeVisible();

  const saved = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.files["工作区概要.md"],
  );
  expect(saved).toBe("# 工作区概要\n\n已通过模拟环境更新");

  await panel.getByRole("button", { name: "关闭文件" }).click();
  await expect(panel.getByLabel("编辑 工作区概要.md")).toBeHidden();
  await panel.getByRole("button", { name: "关闭右侧栏" }).click();
  await expect(panel).toBeHidden();
});

test("搜索消息并跳转到对应会话", async ({ page }) => {
  await page.getByLabel("搜索会话与消息").fill("周报");
  await expect(page.getByText("消息匹配")).toBeVisible();
  await expect(page.getByText("帮我写一份本周周报。")).toBeVisible();

  await page.getByRole("button", { name: /帮我写一份本周周报/ }).click();
  await expect(page.getByTitle("点击重命名")).toContainText("写一份周报");
  await expect(page.getByText("本周完成了工作区初始化与模型接入，下周计划补充自动化测试。")).toBeVisible();
});

test("输入框底部显示上下文使用率并可压缩上下文", async ({ page }) => {
  const usage = page.getByRole("button", { name: /上下文使用率/ });
  await expect(usage).toBeVisible();
  await usage.hover();

  const dialog = page.getByRole("dialog", { name: "上下文使用率" });
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText("of 200K");
  const compress = dialog.getByRole("button", { name: "压缩", exact: true });
  await expect(compress).toBeEnabled();

  await compress.click();
  await expect(page.getByText("上下文已压缩")).toBeVisible();
  const cutoff = await page.evaluate(
    () =>
      (window as MockWindow).__openworkMock.state.sessions.find((session) => session.id === "s-1")
        ?.contextCutoffSeq,
  );
  expect(cutoff).toBeGreaterThan(0);
  await expect(compress).toBeDisabled();
});

test("输入框工作区右侧可切换权限模式", async ({ page }) => {
  await page.getByRole("button", { name: /新建任务/ }).click();

  const trigger = page.getByRole("button", { name: "权限模式：每次询问" });
  await expect(trigger).toBeVisible();
  await trigger.click();

  await expect(page.getByRole("option", { name: /每次询问/ })).toBeVisible();
  await expect(page.getByRole("option", { name: /自动审批/ })).toBeVisible();
  await expect(page.getByRole("option", { name: /完全访问/ })).toBeVisible();

  await page.getByRole("option", { name: /自动审批/ }).click();
  await expect(page.getByRole("button", { name: "权限模式：自动审批" })).toBeVisible();
  const mode = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.settings.approvalMode,
  );
  expect(mode).toBe("auto");

  await page.getByRole("button", { name: "权限模式：自动审批" }).click();
  await page.getByRole("option", { name: /完全访问/ }).click();
  await expect(page.getByRole("button", { name: "权限模式：完全访问" })).toBeVisible();
});

test("输入框模型按钮弹出模型列表并可级联设置思考强度", async ({ page }) => {
  const trigger = page.getByRole("button", { name: "选择模型：mock-model" });
  await expect(trigger).toBeVisible();
  await trigger.click();

  const listbox = page.getByRole("listbox", { name: "选择模型" });
  await expect(listbox).toBeVisible();
  await expect(page.getByRole("option", { name: "mock-model", exact: true })).toBeVisible();

  await page.getByRole("option", { name: "mock-model-mini", exact: true }).hover();
  const detail = page.getByRole("region", { name: "mock-model-mini 模型设置" });
  await expect(detail).toBeVisible();
  await expect(detail).toContainText("思考强度");

  await page.getByRole("button", { name: "mock-model-mini 思考强度 高" }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as MockWindow).__openworkMock.state.modelProviders[0]?.modelConfigs[
            "mock-model-mini"
          ]?.thinkingEffort,
      ),
    )
    .toBe("high");
  await expect(listbox).toBeVisible();

  await page.getByRole("option", { name: "mock-model-mini", exact: true }).click();
  await expect(listbox).toBeHidden();
  await expect(page.getByRole("button", { name: "选择模型：mock-model-mini" })).toBeVisible();
  await expect(page.getByText("模型 · mock-model-mini")).toBeVisible();
  const model = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.settings.model,
  );
  expect(model).toBe("mock-model-mini");

  await page.getByRole("button", { name: "选择模型：mock-model-mini" }).click();
  await page.getByRole("button", { name: "模型管理" }).click();
  await expect(page.getByRole("heading", { name: "设置", exact: true })).toBeVisible();
});

test("点击加号新建工作区后可切换并显示空任务列表", async ({ page }) => {
  await page.getByRole("button", { name: "新建工作区" }).click();
  await expect(page.getByRole("heading", { name: "新建工作区" })).toBeVisible();
  await expect(page.getByRole("button", { name: "创建", exact: true })).toBeDisabled();

  await page.getByRole("button", { name: /点击添加可读写文件夹/ }).click();
  await expect(page.getByText("/Users/demo/project-a")).toBeVisible();
  await expect(page.getByLabel("工作区名称")).toHaveValue("project-a");

  await page.getByLabel("工作区名称").fill("项目 A");
  await page.getByRole("button", { name: "选择图标 机器人" }).click();
  await page.getByRole("button", { name: "选择颜色 蓝色" }).click();
  await page.getByRole("button", { name: "创建", exact: true }).click();

  await expect(page.getByRole("heading", { name: "新建工作区" })).toBeHidden();
  const workspaceButton = page.getByRole("button", { name: /项目 A/ }).first();
  await expect(workspaceButton).toBeVisible();
  await expect(page.getByText("还没有任务。")).toBeVisible();
  await expect(page.getByRole("button", { name: /项目 A/ }).last()).toBeVisible();

  const saved = await page.evaluate(() => (window as MockWindow).__openworkMock.state.workspaces.at(-1));
  expect(saved?.name).toBe("项目 A");
  expect(saved?.folders).toEqual(["/Users/demo/project-a"]);
  expect(saved?.icon).toBe("bot");
  expect(saved?.color).toBe("#3b82f6");

  await page.getByRole("button", { name: "演示工作区" }).click();
  await expect(page.getByRole("button", { name: /整理工作区资料/ }).first()).toBeVisible();
});

test("工具标签可切换、收起并保护未保存的修改", async ({ page }) => {
  const panel = page.getByRole("complementary", { name: "右侧栏" });
  const mod = await page.evaluate(() => navigator.platform.startsWith("Mac") ? "Meta" : "Control");
  await page.keyboard.press(`${mod}+Alt+e`);
  await panel.getByRole("button", { name: /工作区概要\.md/ }).click();
  const editor = panel.getByLabel("编辑 工作区概要.md");
  await editor.fill("保留未保存的修改");
  await page.keyboard.press(`${mod}+t`);
  await expect(panel.getByLabel("浏览器地址")).toBeVisible();
  await panel.getByRole("button", { name: "打开工具" }).click();
  await page.keyboard.press("Escape");
  await expect(panel.getByRole("menu")).toBeHidden();
  await panel.getByRole("button", { name: "打开工具" }).click();
  await panel.getByRole("menuitem", { name: "工作区文件" }).click();
  await expect(panel.getByRole("button", { name: "工作区文件", exact: true })).toHaveCount(1);
  await panel.getByRole("button", { name: "关闭右侧栏" }).click();
  await page.getByRole("button", { name: "打开右侧栏" }).click();
  await expect(editor).toContainText("保留未保存的修改");
  await panel.getByRole("button", { name: "关闭工作区文件标签" }).click();
  await panel.getByRole("button", { name: "取消", exact: true }).click();
  await expect(editor).toContainText("保留未保存的修改");
  await panel.getByRole("button", { name: "关闭工作区文件标签" }).click();
  await panel.getByRole("button", { name: "保存并关闭" }).click();
  await expect(panel.getByLabel("浏览器地址")).toBeVisible();
  const saved = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.files["工作区概要.md"],
  );
  expect(saved).toBe("保留未保存的修改");
  await panel.getByRole("button", { name: "关闭浏览器标签" }).click();
  await expect(panel.getByRole("button", { name: "打开工作区文件" })).toBeVisible();
  await expect(panel.getByRole("button", { name: "打开工具" })).toBeHidden();
  await page.keyboard.press(`${mod}+Shift+j`);
  await expect(panel.locator(".xterm")).toBeVisible();
  await panel.getByRole("button", { name: "关闭终端标签" }).click();
  await expect(panel.getByRole("button", { name: "打开终端" })).toBeVisible();
});

test("右侧栏可在文件、浏览器与终端之间切换", async ({ page }) => {
  await expect(page.getByRole("button", { name: "打开右侧栏" })).toBeVisible();
  await page.getByRole("button", { name: "打开右侧栏" }).click();
  await expect(page.getByRole("button", { name: "收起右侧栏" })).toBeVisible();
  const panel = page.getByRole("complementary", { name: "右侧栏" });

  await panel.getByRole("button", { name: "打开工作区文件" }).click();
  await expect(panel.getByText("演示工作区")).toBeVisible();

  await panel.getByRole("button", { name: "打开工具" }).click();
  await panel.getByRole("menuitem", { name: "浏览器" }).click();
  await expect(panel.getByText("输入网址开始浏览")).toBeVisible();
  await panel.getByLabel("浏览器地址").fill("example.com");
  await panel.getByLabel("浏览器地址").press("Enter");
  await expect(panel.getByLabel("浏览器地址")).toHaveValue("https://example.com/");
  const browserCall = await page.evaluate(() => {
    const state = (window as MockWindow).__openworkMock.state;
    return state.calls.filter((call) => call.command === "browser_open").at(-1)?.args;
  });
  expect(browserCall?.url).toBe("https://example.com/");

  await panel.getByRole("button", { name: "打开工具" }).click();
  await panel.getByRole("menuitem", { name: "终端" }).click();
  await expect(page.locator(".xterm")).toBeVisible();
  await expect(panel.getByRole("tab").locator("span[title='/Users/demo/workspace']")).toBeVisible();
  await page.locator(".xterm").click();
  await page.keyboard.type("echo hi");
  await page.keyboard.press("Enter");
  await expect(page.locator(".xterm-rows")).toContainText("mock: echo hi");

  for (const name of ["左右分屏", "上下分屏", "新建终端", "切换到深色终端"]) {
    await expect(page.getByRole("button", { name })).toBeVisible();
  }
  await page.getByRole("button", { name: "左右分屏" }).click();
  await expect(page.locator(".xterm")).toHaveCount(2);
  const leftPane = await page.locator(".xterm").nth(0).boundingBox();
  const rightPane = await page.locator(".xterm").nth(1).boundingBox();
  expect(leftPane?.y).toBeCloseTo(rightPane?.y ?? 0, 0);
  expect(rightPane?.x).toBeGreaterThan(leftPane?.x ?? 0);

  await page.getByRole("button", { name: "上下分屏" }).click();
  await expect(page.locator(".xterm")).toHaveCount(3);
  const topPane = await page.locator(".xterm").nth(1).boundingBox();
  const bottomPane = await page.locator(".xterm").nth(2).boundingBox();
  expect(topPane?.x).toBeCloseTo(bottomPane?.x ?? 0, 0);
  expect(bottomPane?.y).toBeGreaterThan(topPane?.y ?? 0);
  await page.getByRole("button", { name: "关闭分屏" }).click();
  await expect(page.locator(".xterm")).toHaveCount(2);

  await page.getByRole("button", { name: "新建终端" }).click();
  await expect(page.locator(".xterm")).toHaveCount(3);
  await expect(panel.getByRole("tab")).toHaveCount(2);
  await expect(page.locator(".xterm").nth(2)).toBeVisible();
  await expect(page.locator(".xterm").nth(0)).toBeHidden();

  await panel.getByRole("tab").nth(0).click();
  await expect(page.locator(".xterm").nth(0)).toBeVisible();
  await expect(page.locator(".xterm").nth(2)).toBeHidden();
  await page.getByRole("button", { name: "关闭分屏" }).click();
  await expect(page.locator(".xterm")).toHaveCount(2);
  await panel.getByRole("button", { name: "关闭终端", exact: true }).click();
  await expect(panel.getByRole("tab")).toHaveCount(1);
  await expect(page.locator(".xterm")).toHaveCount(1);
  await page.getByRole("button", { name: "切换到深色终端" }).click();
  await expect(page.getByRole("button", { name: "切换到浅色终端" })).toBeVisible();
  await page.getByRole("button", { name: "切换到浅色终端" }).click();
  await expect(page.getByRole("button", { name: "切换到深色终端" })).toBeVisible();

  await panel.getByRole("button", { name: "关闭右侧栏" }).click();
  await expect(page.locator(".xterm")).toBeHidden();
});
