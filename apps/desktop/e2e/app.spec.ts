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
  await expect(page.getByRole("button", { name: "主页" })).toBeVisible();
});

test("启动后渲染会话、消息与右侧工作台", async ({ page }) => {
  await expect(page.getByRole("button", { name: /整理工作区资料/ }).first()).toBeVisible();
  await expect(page.getByRole("button", { name: /写一份周报/ }).first()).toBeVisible();
  await expect(page.getByText("先帮我盘点一下工作区里的文件，再写一份摘要。")).toBeVisible();
  await expect(page.getByRole("heading", { name: "工作区概览" })).toBeVisible();
  await expect(page.getByText("我先看一下工作区里的资料。")).toBeHidden();
  const processToggle = page.getByRole("button", { name: /执行工具 2 次/ });
  await expect(processToggle).toHaveAttribute("aria-expanded", "false");
  await expect(page.locator("section").getByText("OpenWork", { exact: true })).toHaveCount(1);
  await expect(page.getByRole("button", { name: "Token 用量 2.5K" })).toBeVisible();

  await processToggle.click();
  await expect(processToggle).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByText("已思考", { exact: true })).toBeVisible();
  const reasoningToggle = page.getByRole("button", { name: "展开思考过程" });
  await expect(reasoningToggle).toHaveAttribute("aria-expanded", "false");
  await expect(
    page.getByTitle("先列出工作区目录，再读取关键文件确认内容，最后给出摘要。"),
  ).toBeVisible();
  await reasoningToggle.click();
  await expect(page.getByRole("button", { name: "收起思考过程" })).toHaveAttribute(
    "aria-expanded",
    "true",
  );
  await expect(page.getByText("先列出工作区目录，再读取关键文件确认内容，最后给出摘要。")).toBeVisible();
  await expect(page.getByText("我先看一下工作区里的资料。")).toBeVisible();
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
  for (const name of ["新建任务", "搜索", "机器人军团", "工作区", "最近任务"]) {
    await expect(rail.getByRole("button", { name })).toBeVisible();
  }
  await expect(rail.getByRole("button", { name: "最近任务" })).toContainText("2");
  await expect(page.getByRole("button", { name: "设置", exact: true })).toBeVisible();

  await rail.getByRole("button", { name: "搜索" }).click();
  const searchDialog = page.getByRole("dialog", { name: "搜索" });
  await expect(searchDialog).toBeVisible();
  await expect(searchDialog.getByLabel("搜索工作区、任务或本机文件名")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(searchDialog).toBeHidden();

  await page.getByRole("button", { name: "展开侧边栏" }).click();
  await page.getByRole("button", { name: "设置", exact: true }).click();
  await expect(page.getByRole("heading", { name: "常规", exact: true })).toBeVisible();
});

test("收起侧边栏后可直接进入机器人军团与新建任务", async ({ page }) => {
  await page.getByRole("button", { name: "收起侧边栏" }).click();
  const rail = page.getByRole("navigation", { name: "快捷入口" });
  await rail.getByRole("button", { name: "机器人军团" }).click();
  await expect(
    page.getByRole("heading", { name: "机器人军团", exact: true }),
  ).toBeVisible();

  await rail.getByRole("button", { name: "新建任务" }).click();
  await expect(
    page.getByRole("heading", { name: "Create with Openwork" }),
  ).toBeVisible();
});

test("机器人军团可创建机器人、立即执行并对话", async ({ page }) => {
  await page.getByRole("button", { name: "机器人军团" }).click();
  await expect(
    page.getByRole("heading", { name: "机器人军团", exact: true }),
  ).toBeVisible();
  await expect(page.getByText("小图", { exact: true }).first()).toBeVisible();

  await page.getByRole("button", { name: "新建机器人" }).first().click();
  await expect(page.getByRole("heading", { name: "新建机器人" })).toBeVisible();
  await page.getByRole("button", { name: "资讯研究员", exact: true }).click();
  await expect(page.getByLabel("机器人名称")).toHaveValue("知更");
  await page.getByRole("button", { name: "创建", exact: true }).click();

  await expect(page.getByRole("heading", { name: "知更", exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "工作记录", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "立即执行", exact: true }).click();
  await expect(page.getByText("已完成「行业晨报」（模拟运行结果）。").first()).toBeVisible();
  await expect(page.getByText("已完成", { exact: true }).first()).toBeVisible();

  await page.getByRole("button", { name: "对话", exact: true }).first().click();
  const backToBot = page.getByRole("button", { name: "回到机器人" });
  await expect(backToBot).toBeVisible();
  await expect(page.locator("aside").getByText("知更 · 对话")).toHaveCount(0);

  await backToBot.click();
  await expect(page.getByRole("heading", { name: "知更", exact: true })).toBeVisible();
  await expect(page.getByText("已完成「行业晨报」（模拟运行结果）。").first()).toBeVisible();
});

test("新建任务并发送消息后收到流式回复", async ({ page }) => {
  await page.getByRole("button", { name: "主页" }).click();
  await expect(
    page.getByRole("heading", { name: "Create with Openwork" }),
  ).toBeVisible();

  await page.getByLabel("输入任务内容").fill("帮我整理本周的会议纪要");
  await page.getByRole("button", { name: "发送" }).click();

  await expect(page.getByText("帮我整理本周的会议纪要", { exact: true }).first()).toBeVisible();
  await expect(page.getByText(/这是本地模拟回复/)).toBeVisible({ timeout: 5000 });
  await expect(page.getByTitle("mock-model")).toBeVisible();
  await expect(page.getByText("128 tok/s")).toBeVisible();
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

test("输入框斜杠呼出分类菜单并可用键盘切换与选择", async ({ page }) => {
  await page.getByRole("button", { name: "主页" }).click();
  const input = page.getByLabel("输入任务内容");

  await input.fill("/");
  const tabs = page.getByRole("tablist", { name: "分类" });
  const options = page.getByRole("listbox", { name: "斜杠菜单" }).getByRole("option");
  await expect(tabs.getByRole("tab", { name: "模式" })).toHaveAttribute("aria-selected", "true");
  await expect(tabs.getByRole("tab", { name: "技能" })).toBeVisible();
  await expect(tabs.getByRole("tab", { name: "连接器" })).toBeVisible();
  await expect(tabs.getByRole("tab", { name: "命令" })).toHaveCount(0);
  await expect(options.first()).toContainText("目标");
  await expect(options.first()).toContainText("锁定目标，持续执行直到达成");
  await expect(options.nth(1)).toContainText("计划");
  await expect(options.nth(1)).toContainText("先拆解成计划，再按计划推进");

  await input.press("ArrowDown");
  await expect(options.nth(1)).toHaveAttribute("aria-selected", "true");
  await input.press("Enter");
  await expect(input).toHaveValue("");
  await expect(page.getByRole("button", { name: "取消模式" })).toBeVisible();
  await expect(page.getByText("与鼠鼠我一起创造")).toHaveCount(0);

  await input.fill("/");
  await input.press("ArrowRight");
  await expect(tabs.getByRole("tab", { name: "技能" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("暂无可用技能")).toBeVisible();
  await input.press("ArrowRight");
  await expect(tabs.getByRole("tab", { name: "连接器" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("暂无可用连接器")).toBeVisible();
  await input.press("ArrowRight");
  await expect(tabs.getByRole("tab", { name: "模式" })).toHaveAttribute("aria-selected", "true");
  await input.press("Escape");
  await expect(tabs).toBeHidden();
  await expect(input).toHaveValue("/");

  await input.fill("/计划");
  await expect(options).toHaveCount(1);
  await input.press("Enter");
  await expect(input).toHaveValue("");

  await input.fill("帮我拆解这个任务");
  await page.getByRole("button", { name: "发送" }).click();
  await expect(page.getByText("帮我拆解这个任务", { exact: true }).first()).toBeVisible();
  await expect(page.getByRole("button", { name: "取消模式" })).toHaveCount(0);
  const sent = await page.evaluate(() => {
    const mock = (window as MockWindow).__openworkMock.state;
    const session = mock.sessions.find((item) => item.title.includes("帮我拆解这个任务"));
    if (!session) return null;
    return mock.messages[session.id]?.find((item) => item.role === "user")?.content ?? null;
  });
  expect(sent).toContain("[mode:plan]");
});

test("对话进行中可点击停止中断", async ({ page }) => {
  await page.getByRole("button", { name: "主页" }).click();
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
  await page.getByRole("button", { name: "主页" }).click();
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

test("最近任务可从侧边栏新建临时任务", async ({ page }) => {
  await page.getByRole("button", { name: "最近任务" }).click();
  await page.getByRole("button", { name: "新建临时任务" }).click();
  await expect(
    page.getByRole("heading", { name: "Create with Openwork" }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "选择工作区", exact: true })).toBeVisible();

  await page.getByLabel("输入任务内容").fill("临时记一下灵感");
  await page.getByRole("button", { name: "发送" }).click();
  await expect(page.getByRole("button", { name: /临时记一下灵感/ }).first()).toBeVisible();

  const created = await page.evaluate(() =>
    (window as MockWindow).__openworkMock.state.sessions.find(
      (item) => item.title === "临时记一下灵感",
    ),
  );
  expect(created?.workspaceId ?? null).toBeNull();
});

test("工作区新建会话先作为草稿，发送消息后才持久化", async ({ page }) => {
  const beforeCount = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.sessions.length,
  );

  await page.getByRole("button", { name: "新建会话" }).click();
  await expect(
    page.getByRole("heading", { name: "Create with Openwork" }),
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

  await page.getByRole("button", { name: "允许一次" }).click();
  await expect(page.getByText("需要你确认这条命令")).toBeHidden();

  const auditDecision = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.audit["s-1"].at(-1)?.decision,
  );
  expect(auditDecision).toBe("allowed");
});

test("可配置图视频生成模型并选择默认生成模型", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page
    .getByRole("navigation", { name: "设置导航" })
    .getByRole("button", { name: "图视频生成" })
    .click();

  // 生图模型
  await page.getByRole("button", { name: "新建", exact: true }).click();
  await expect(page.getByRole("heading", { name: "新建生成模型" })).toBeVisible();
  await expect(page.getByRole("combobox", { name: "生图模型接口协议" })).toContainText(
    "OpenAI Images",
  );
  await page.getByRole("combobox", { name: "生图模型接口协议" }).click();
  await page.getByRole("option", { name: "火山方舟 Seedream" }).click();
  await expect(page.getByLabel("接口地址（Base URL）")).toHaveValue(
    "https://ark.cn-beijing.volces.com/api/v3",
  );
  await page.getByLabel("API Key", { exact: true }).fill("sk-media");
  await page.getByLabel("Model ID", { exact: true }).fill("doubao-seedream-4-0");
  await page.getByRole("button", { name: "添加 Model ID" }).click();
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByText("生成模型已添加")).toBeVisible();
  await expect(page.getByRole("heading", { name: "新建生成模型" })).toBeHidden();
  await expect(page.getByLabel("默认生图模型")).toBeVisible();

  // 生视频模型
  await page.getByRole("button", { name: "新建", exact: true }).click();
  await expect(page.getByRole("heading", { name: "新建生成模型" })).toBeVisible();
  await page.getByRole("button", { name: "生视频", exact: true }).click();
  await expect(page.getByRole("combobox", { name: "生视频模型接口协议" })).toContainText(
    "火山方舟 Seedance",
  );
  await page.getByLabel("API Key", { exact: true }).fill("sk-media");
  await page.getByLabel("Model ID", { exact: true }).fill("doubao-seedance-1-0");
  await page.getByRole("button", { name: "添加 Model ID" }).click();
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByRole("heading", { name: "新建生成模型" })).toBeHidden();
  await expect(page.getByLabel("默认生视频模型")).toBeVisible();
  await expect(page.getByText("doubao-seedream-4-0", { exact: true })).toBeVisible();
  await expect(page.getByText("doubao-seedance-1-0", { exact: true })).toBeVisible();

  await page.getByLabel("默认生视频模型").selectOption({ label: "火山方舟 Seedance" });
  await expect(page.getByText("默认生视频模型已更新")).toBeVisible();
});

test("设置弹窗通过添加模型弹窗保存模型配置", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("navigation", { name: "设置导航" }).getByRole("button", { name: "模型" }).click();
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
  const settingsDialog = page.getByRole("dialog", { name: "设置" });
  await expect(
    settingsDialog.getByRole("button", { name: "编辑 本地模型 等 2 个模型" }),
  ).toBeVisible();
  await expect(settingsDialog.getByText("本地模型", { exact: true }).first()).toBeVisible();
  await expect(settingsDialog.getByText("GPT-4o Mini", { exact: true }).first()).toBeVisible();
  await expect(settingsDialog.getByText("my-local-model", { exact: true })).toBeVisible();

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
      kind: "chat",
      protocol: "",
    },
    "gpt-4o-mini": {
      contextWindows: ["200K", "400K", "600K", "800K", "1M"],
      defaultContextWindow: "200K",
      capabilities: [],
      thinkingEfforts: [],
      thinkingEffort: "",
      kind: "chat",
      protocol: "",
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
  await expect(page.getByRole("button", { name: "选择模型：本地模型" })).toBeVisible();
});

test("添加模型保存前验证连通性，失败时不写入配置", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("navigation", { name: "设置导航" }).getByRole("button", { name: "模型" }).click();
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

test("添加模型弹窗支持 DeepSeek 预设并默认开启思考模式", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("navigation", { name: "设置导航" }).getByRole("button", { name: "模型" }).click();
  await page.getByRole("button", { name: "添加模型", exact: true }).click();
  await page.getByRole("combobox", { name: "供应商" }).click();
  await page.getByRole("option", { name: "DeepSeek" }).click();
  await expect(page.getByLabel("接口地址（Base URL）")).toHaveValue("https://api.deepseek.com");
  await page.getByLabel("API Key", { exact: true }).fill("sk-deepseek-1234");

  await page.getByRole("button", { name: "选择 Model ID" }).click();
  await expect(page.getByRole("checkbox", { name: "deepseek-flash" })).toBeVisible();
  await page.getByRole("checkbox", { name: "deepseek-flash" }).check();
  await page.getByRole("button", { name: "完成" }).click();
  await expect(
    page.getByRole("button", { name: "deepseek-flash 能力 思考模式" }),
  ).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByRole("heading", { name: "添加模型" })).toBeHidden();

  const saved = await page.evaluate(() => {
    const provider = (window as MockWindow).__openworkMock.state.modelProviders.find(
      (item) => item.name === "DeepSeek",
    );
    if (!provider) return null;
    return {
      apiType: provider.apiType,
      baseUrl: provider.baseUrl,
      modelIds: provider.modelIds,
      capabilities: provider.modelConfigs?.["deepseek-flash"]?.capabilities,
      thinkingEffort: provider.modelConfigs?.["deepseek-flash"]?.thinkingEffort,
    };
  });
  expect(saved).toEqual({
    apiType: "chat_completions",
    baseUrl: "https://api.deepseek.com",
    modelIds: ["deepseek-flash"],
    capabilities: ["vision", "thinking"],
    thinkingEffort: "high",
  });

  await page.getByRole("button", { name: "编辑 DeepSeek" }).click();
  await expect(page.getByRole("combobox", { name: "供应商" })).toHaveText("DeepSeek");
  await page.getByRole("button", { name: "关闭编辑模型" }).click();
});

test("添加模型弹窗支持 OpenCode Go 预设与 Anthropic 协议并可编辑模型服务", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("navigation", { name: "设置导航" }).getByRole("button", { name: "模型" }).click();
  await page.getByRole("button", { name: "添加模型", exact: true }).click();
  await page.getByRole("combobox", { name: "供应商" }).click();
  await page.getByRole("option", { name: "OpenCode Go" }).click();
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
  await expect(page.getByRole("button", { name: "编辑 OpenCode Go" })).toBeVisible();
  await expect(page.getByRole("button", { name: "设为当前" })).toHaveCount(0);

  const countBefore = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.modelProviders.length,
  );
  const openCodeId = await page.evaluate(
    () =>
      (window as MockWindow).__openworkMock.state.modelProviders.find(
        (provider) => provider.name === "OpenCode Go",
      )?.id,
  );

  await page.getByRole("button", { name: "编辑 OpenCode Go" }).click();
  await expect(page.getByRole("heading", { name: "编辑模型" })).toBeVisible();
  await expect(page.getByLabel("接口地址（Base URL）")).toHaveValue("https://api.anthropic.com");
  const displayNameInput = page.getByLabel("claude-sonnet-4-5 的显示名称");
  await expect(displayNameInput).toHaveValue("claude-sonnet-4-5");
  await displayNameInput.fill("Claude Sonnet");
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByRole("heading", { name: "编辑模型" })).toBeHidden();

  const afterEdit = await page.evaluate(() => {
    const state = (window as MockWindow).__openworkMock.state;
    const provider = state.modelProviders.find((item) => item.name === "OpenCode Go");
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

  await page.getByRole("button", { name: "编辑 mock-model 等 2 个模型" }).click();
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

test("设置中可选择会话标题模型或跟随当前会话", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page
    .getByRole("navigation", { name: "设置导航" })
    .getByRole("button", { name: "模型" })
    .click();

  const select = page.getByLabel("会话标题模型");
  await expect(select).toBeVisible();
  await expect(select).toHaveValue("");
  const options = await select.locator("option").allTextContents();
  expect(options[0]).toBe("跟随当前会话模型");
  expect(options).toContain("mock-model-mini");

  await select.selectOption({ label: "mock-model-mini" });
  await expect(page.getByText("会话标题模型已更新")).toBeVisible();
  let settings = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.settings,
  );
  expect(settings.titleProviderId).toBe("mp-1");
  expect(settings.titleModelId).toBe("mock-model-mini");

  await select.selectOption({ label: "跟随当前会话模型" });
  await expect(page.getByText("会话标题将跟随当前会话模型")).toBeVisible();
  settings = await page.evaluate(() => (window as MockWindow).__openworkMock.state.settings);
  expect(settings.titleProviderId).toBeNull();
  expect(settings.titleModelId).toBeNull();
});

test("设置中可开启联网搜索并保存 Exa API Key", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "内置工具" }).click();

  const toggle = page.getByRole("switch", { name: "联网搜索" });
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await expect(page.getByText("web_search")).toBeVisible();
  await expect(page.getByText("web_fetch")).toBeVisible();
  await page.getByLabel("Exa API Key").fill("sk-exa-demo-1234");
  await page.getByRole("button", { name: "保存设置" }).click();

  await expect(page.getByText("设置已保存")).toBeVisible();
  await expect(page.getByRole("heading", { name: "内置工具", exact: true })).toBeVisible();
  const settings = await page.evaluate(() => (window as MockWindow).__openworkMock.state.settings);
  expect(settings.webSearchEnabled).toBe(true);
  expect(settings.webSearchProvider).toBe("exa");
  expect(settings.webSearchApiKeyHints.exa).toBe("••••1234");
});

test("设置中可开启电脑控制并保存", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "内置工具" }).click();

  const toggle = page.getByRole("switch", { name: "电脑控制" });
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await page.getByRole("button", { name: "保存设置" }).click();

  await expect(page.getByText("设置已保存")).toBeVisible();
  const settings = await page.evaluate(() => (window as MockWindow).__openworkMock.state.settings);
  expect(settings.computerControlEnabled).toBe(true);
});

test("电脑操作审批弹窗区分显示操作内容", async ({ page }) => {
  await page.evaluate(() =>
    (window as MockWindow).__openworkMock.requestApproval({
      approvalId: "ap-computer-1",
      sessionId: "s-1",
      taskId: "t-1",
      stepId: "st-1",
      kind: "computer",
      command: "左键单击 (320, 240)",
      cwd: "本机桌面",
      reason: "当前审批模式为每次询问",
    }),
  );

  await expect(page.getByText("需要你确认这次电脑操作")).toBeVisible();
  await expect(page.getByText("左键单击 (320, 240)")).toBeVisible();
  await expect(page.getByText("操作范围")).toBeVisible();
  await page.getByRole("button", { name: "拒绝" }).click();
  await expect(page.getByText("需要你确认这次电脑操作")).toBeHidden();
});

test("设置中可切换搜索提供商并分别保存 API Key", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "内置工具" }).click();
  await page.getByRole("switch", { name: "联网搜索" }).click();
  await page.getByLabel("搜索提供商").selectOption("parallel");
  await page.getByLabel("Parallel API Key").fill("par-key-5678");
  await page.getByRole("button", { name: "保存设置" }).click();

  await expect(page.getByText("设置已保存")).toBeVisible();
  await expect(page.getByRole("heading", { name: "内置工具", exact: true })).toBeVisible();
  const settings = await page.evaluate(() => (window as MockWindow).__openworkMock.state.settings);
  expect(settings.webSearchProvider).toBe("parallel");
  expect(settings.webSearchApiKeyHints.parallel).toBe("••••5678");
  expect(settings.webSearchApiKeyHints.exa).toBeUndefined();
});

test("设置中可查看本地运行环境并复制诊断信息", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "运行环境" }).click();

  await expect(page.getByRole("heading", { name: "运行环境", exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { level: 3 })).toHaveText(["系统信息", "运行时", "依赖检测"]);
  await expect(page.getByRole("button", { name: "保存设置" })).toHaveCount(0);
  await expect(page.getByText("macOS · aarch64")).toBeVisible();
  await expect(page.getByText("/bin/zsh")).toBeVisible();
  await expect(page.getByText("v24.22.1")).toBeVisible();
  await expect(page.getByText("Python 3.12.4")).toBeVisible();
  await expect(page.getByText("pymupdf 未安装")).toBeVisible();

  await page.getByRole("button", { name: "重新检测" }).click();
  await page.getByRole("button", { name: "复制诊断信息" }).click();
  await expect(page.getByText("环境信息已复制")).toBeVisible();

  const calls = await page.evaluate(
    () =>
      (window as unknown as MockWindow).__openworkMock.state.calls.filter((call) =>
        ["get_runtime_environment", "clipboard_write"].includes(call.command),
      ),
  );
  expect(calls.some((call) => call.command === "get_runtime_environment" && call.args.refresh === true)).toBe(true);
  const copied = calls.find((call) => call.command === "clipboard_write");
  expect(copied?.args.text).toContain("系统：macOS (aarch64)");
  expect(copied?.args.text).toContain("Office 库：已安装：python-docx、openpyxl、python-pptx；未安装：pymupdf");
});

test("右侧文件面板可读取并保存文件", async ({ page }) => {
  await page.getByRole("button", { name: "打开右侧栏" }).click();
  const panel = page.getByRole("complementary", { name: "右侧栏" });
  await panel.getByRole("button", { name: "打开工作区文件" }).click();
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
  await page.getByRole("button", { name: "搜索", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "搜索" });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText("最近任务", { exact: true })).toBeVisible();
  await expect(dialog.getByText("2 个", { exact: true })).toBeVisible();

  await dialog.getByLabel("搜索工作区、任务或本机文件名").fill("周报");
  await expect(dialog.getByText("搜索结果", { exact: true })).toBeVisible();
  await expect(dialog.locator("mark").filter({ hasText: "周报" }).first()).toBeVisible();
  await dialog.getByRole("button", { name: /帮我写一份本周周报/ }).click();

  await expect(dialog).toBeHidden();
  await expect(page.getByTitle("点击重命名")).toContainText("写一份周报");
  await expect(page.getByText("本周完成了工作区初始化与模型接入，下周计划补充自动化测试。")).toBeVisible();
  await expect(
    page.locator("mark").filter({ hasText: "周报" }).first(),
  ).toBeVisible();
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
  await page.getByRole("button", { name: "主页" }).click();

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
  await expect(page.getByRole("button", { name: "选择模型：mock-model-mini" })).toHaveText("mock-model-mini");
  const model = await page.evaluate(
    () => (window as MockWindow).__openworkMock.state.settings.model,
  );
  expect(model).toBe("mock-model-mini");

  await page.getByRole("button", { name: "选择模型：mock-model-mini" }).click();
  await page.getByRole("button", { name: "模型管理" }).click();
  await expect(page.getByRole("heading", { name: "模型", exact: true })).toBeVisible();
});

test("点击加号新建工作区后可切换并显示空任务列表", async ({ page }) => {
  await page.getByRole("button", { name: "新建工作区" }).click();
  await expect(page.getByRole("heading", { name: "新建工作区" })).toBeVisible();
  await expect(page.getByRole("button", { name: "创建", exact: true })).toBeDisabled();

  await page.getByRole("button", { name: /点击添加可读写文件夹/ }).click();
  await expect(page.getByText("/Users/demo/project-a")).toBeVisible();
  await expect(page.getByLabel("工作区名称")).toHaveValue("project-a");

  await page.getByLabel("工作区名称").fill("项目 A");
  await expect(page.getByLabel("AGENTS 规则")).toBeChecked();
  await expect(page.getByLabel("AGENTS 规则")).toBeEnabled();
  await expect(page.getByLabel("规则类型 OpenWork")).toBeChecked();
  await page.getByLabel("规则类型 Qoder").check();
  await expect(page.getByText(".qoder/rules", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "选择图标 机器人" }).click();
  await page.getByRole("button", { name: "选择颜色 蓝色" }).click();
  await page.getByRole("button", { name: "创建", exact: true }).click();

  await expect(page.getByRole("heading", { name: "新建工作区" })).toBeHidden();
  const workspaceButton = page.getByRole("button", { name: /项目 A/ }).first();
  await expect(workspaceButton).toBeVisible();
  await expect(page.getByRole("heading", { name: "Create with Openwork" })).toBeVisible();
  await expect(page.getByRole("button", { name: /项目 A/ }).last()).toBeVisible();

  const saved = await page.evaluate(() => (window as MockWindow).__openworkMock.state.workspaces.at(-1));
  expect(saved?.name).toBe("项目 A");
  expect(saved?.folders).toEqual(["/Users/demo/project-a"]);
  expect(saved?.icon).toBe("bot");
  expect(saved?.color).toBe("#3b82f6");
  expect(saved?.ruleProviders).toEqual(["openwork", "qoder"]);
  expect(saved?.includeAgents).toBe(true);

  await page.getByRole("button", { name: "演示工作区", exact: true }).click();
  await expect(page.getByRole("button", { name: /整理工作区资料/ }).first()).toBeVisible();
});

test("新建规则类型后可在工作区弹窗中选择", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "规则与记忆" }).click();
  await expect(page.getByLabel("编辑 OpenWork")).toHaveCount(0);
  await page.getByRole("button", { name: "新建规则类型" }).click();
  await page.getByLabel("类型名称").fill("Cursor");
  await page.getByLabel("规则路径").fill(".cursor/rules");
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByLabel("类型名称")).toBeHidden();
  await page.getByRole("button", { name: "编辑 Cursor" }).click();
  await page.getByLabel("规则路径").fill(".cursor/rules2");
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByLabel("类型名称")).toBeHidden();
  const providers = await page.evaluate(
    () => (window as unknown as MockWindow).__openworkMock.state.ruleProviders,
  );
  const custom = providers.find((item) => item.label === "Cursor");
  expect(custom?.directory).toBe(".cursor/rules2");

  await page.getByRole("button", { name: "返回应用" }).click();
  await page.getByRole("button", { name: "新建工作区" }).click();
  await page.getByRole("button", { name: /点击添加可读写文件夹/ }).click();
  await page.getByLabel("规则类型 Cursor").check();
  await expect(page.getByText(".cursor/rules2", { exact: true })).toBeVisible();
  await page.getByLabel("工作区名称").fill("项目 B");
  await page.getByRole("button", { name: "创建", exact: true }).click();
  const saved = await page.evaluate(
    () => (window as unknown as MockWindow).__openworkMock.state.workspaces.at(-1),
  );
  expect(saved?.ruleProviders).toEqual(["openwork", custom?.id]);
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

test("设置按四组导航，搜索可直接加载并保存权限", async ({ page }) => {
  await page.getByRole("button", { name: "设置", exact: true }).click();
  const dialog = page.getByRole("dialog");
  const nav = dialog.getByRole("navigation", { name: "设置导航" });
  const groups = {
    基础设置: ["常规"],
    智能体: ["模型", "图视频生成", "规则与记忆"],
    工具与扩展: ["内置工具", "MCP连接器", "SKILL技能"],
    安全与系统: ["权限", "运行环境"],
  };
  await expect(dialog.getByRole("heading", { level: 2 })).toHaveText("常规");
  for (const [name, labels] of Object.entries(groups)) {
    await expect(nav.getByRole("group", { name }).getByRole("button")).toHaveText(labels);
  }
  const search = dialog.getByRole("textbox", { name: "搜索设置" });
  await search.fill("不存在的设置");
  await expect(nav.getByText("没有匹配的设置项")).toBeVisible();
  await expect(nav.getByRole("group")).toHaveCount(0);
  await search.fill("工具与扩展");
  await expect(nav.getByRole("button")).toHaveText(groups.工具与扩展);
  await search.fill("终端与进程");
  await expect(dialog.getByRole("heading", { level: 2 })).toHaveText("权限");
  await expect(dialog.getByRole("heading", { level: 3 })).toHaveText([
    "文件操作", "终端与进程", "网络访问", "浏览器", "电脑控制", "内容生成", "外部工具", "命令规则",
  ]);
  await expect(dialog.getByRole("combobox", { name: / 权限$/ })).toHaveCount(21);
  const permission = dialog.getByLabel("terminal_run 权限");
  await permission.selectOption("ask");
  await dialog.getByRole("button", { name: "保存权限规则" }).click();
  await expect(page.getByText("权限规则已保存")).toBeVisible();
  await expect(permission).toHaveValue("ask");
  await search.fill("Python");
  await expect(dialog.getByRole("heading", { name: "运行环境" })).toBeInViewport();
  await search.clear();
  await expect(nav.getByRole("group")).toHaveCount(5);
});

test("常规设置可按主题和本地历史搜索并切换主题", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  const search = page.getByRole("textbox", { name: "搜索设置" });
  for (const keyword of ["主题", "本地历史"]) {
    await search.fill(keyword);
    await expect(page.getByRole("button", { name: "常规" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "主题" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "本地历史" })).toBeVisible();
  }
  const dark = page.getByRole("button", { name: "深色" });
  await dark.click();
  await expect(dark).toHaveAttribute("aria-pressed", "true");
});

test("常规设置中可查看本地历史缓存并清理历史", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "常规" }).click();
  await expect(page.getByRole("heading", { name: "本地历史" })).toBeVisible();
  const expected = await page.evaluate(() => {
    const state = (window as unknown as MockWindow).__openworkMock.state;
    return state.sessions.reduce((sum, session) => sum + (state.messages[session.id]?.length ?? 0), 0);
  });
  await expect(page.getByText(new RegExp(`^${expected} 条，约 [\\d.]+ (?:B|KB|MB)$`))).toBeVisible();

  const clearButton = page.getByRole("button", { name: "清理历史", exact: true });
  await clearButton.click();
  await expect(page.getByText("将删除本机全部会话与消息")).toBeVisible();
  await page.getByRole("button", { name: "取消" }).click();
  await expect(clearButton).toBeVisible();

  await clearButton.click();
  await page.getByRole("button", { name: "确认清理" }).click();
  await expect(page.getByText("本地历史已清理")).toBeVisible();
  await expect(page.getByText("0 条，约 0 B")).toBeVisible();
  await expect(page.getByRole("button", { name: "清理历史", exact: true })).toBeDisabled();
  const remaining = await page.evaluate(() => {
    const state = (window as unknown as MockWindow).__openworkMock.state;
    return state.sessions.length;
  });
  expect(remaining).toBe(0);

  await page.getByRole("button", { name: "返回应用" }).click();
  await expect(page.getByRole("button", { name: /写一份周报/ })).toHaveCount(0);
});

test("设置中可编辑规则与记忆", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "规则与记忆" }).click();
  await expect(page.getByRole("heading", { name: "规则与记忆" })).toBeVisible();
  await expect(page.getByLabel("规则类型")).toHaveCount(0);

  await page.getByRole("button", { name: "新建规则", exact: true }).click();
  await page.getByPlaceholder("规则名称，例如 project_rules").fill("global_style");
  await page.getByLabel("规则内容").fill("---\ntrigger: always_on\n---\n全局规则正文");
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByLabel("规则内容")).toBeHidden();
  await expect(page.getByText("global_style", { exact: true })).toBeVisible();
  const globalRules = await page.evaluate(
    () => (window as unknown as MockWindow).__openworkMock.state.globalRules,
  );
  expect(globalRules).toHaveLength(1);
  expect(globalRules[0]?.scope).toBe("global");
  await page.getByRole("switch", { name: "启用规则 global_style" }).click();
  await expect(page.getByRole("switch", { name: "启用规则 global_style" })).toHaveAttribute(
    "aria-checked",
    "false",
  );

  await page.getByRole("button", { name: "编辑用户记忆" }).click();
  await page.getByLabel("记忆内容").fill("## 摘要\n回答保持简洁");
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByLabel("记忆内容")).toBeHidden();

  await page.getByRole("button", { name: "返回应用" }).click();
  await expect(page.getByRole("heading", { name: "规则与记忆", exact: true })).toBeHidden();
});

test("设置中可测试 Git 仓库并同步配置，测试通过前禁用同步", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "Git 同步" }).click();
  await expect(page.getByRole("heading", { name: "Git 同步", exact: true })).toBeVisible();

  const testButton = page.getByRole("button", { name: "测试", exact: true });
  const syncButton = page.getByRole("button", { name: "一键同步" });
  await expect(testButton).toBeDisabled();
  await expect(syncButton).toBeDisabled();

  await page.getByLabel("Git 用户名").fill("acme");
  await page.getByLabel("Git 邮箱").fill("acme@example.com");
  await page.getByLabel("Git 仓库").fill("https://git.example.com/acme/openwork-config.git");
  await page.getByLabel("Git 分支").fill("sync");
  await page.getByLabel("Git 密码").fill("mock_token");
  await expect(testButton).toBeEnabled();
  await expect(syncButton).toBeDisabled();

  await testButton.click();
  await expect(page.getByText("测试通过：git.example.com/acme/openwork-config，目标分支 sync")).toBeVisible();
  await expect(syncButton).toBeEnabled();

  await syncButton.click();
  await expect(page.getByText("已完成", { exact: true }).first()).toBeVisible();
  const calls = await page.evaluate(() =>
    (window as unknown as MockWindow).__openworkMock.state.calls
      .filter((call) => call.command === "test_git_sync" || call.command === "sync_git_config")
      .map((call) => call.command),
  );
  expect(calls).toEqual(["test_git_sync", "sync_git_config"]);

  const autoSyncSwitch = page.getByRole("switch", { name: "自动同步" });
  await expect(autoSyncSwitch).toHaveAttribute("aria-checked", "false");
  await autoSyncSwitch.click();
  await expect(autoSyncSwitch).toHaveAttribute("aria-checked", "true");
  const autoSyncCalls = await page.evaluate(() =>
    (window as unknown as MockWindow).__openworkMock.state.calls
      .filter((call) => call.command === "set_git_auto_sync")
      .map((call) => call.args.enabled),
  );
  expect(autoSyncCalls).toEqual([true]);

  await page.evaluate(() =>
    (window as unknown as MockWindow).__openworkMock.emitGitAutoSync({
      ok: true,
      message: "已完成",
    }),
  );
  const autoSyncNotice = page.getByRole("button", { name: "已完成", exact: true });
  await expect(autoSyncNotice).toBeVisible();
  await expect(autoSyncNotice).toBeHidden({ timeout: 3500 });

  await page.getByLabel("Git 仓库").fill("https://git.example.com/acme/other.git");
  await expect(syncButton).toBeDisabled();
});

test("变更审阅弹窗可查看逐行差异并回退单处修改", async ({ page }) => {
  await page.evaluate(() => {
    const mock = (window as MockWindow).__openworkMock;
    const files = [
      { path: "notes.txt", added: 2, removed: 1, reversible: true },
      { path: "src/app.ts", added: 1, removed: 0, reversible: true },
    ];
    const task = mock.state.tasks["s-1"]?.[0];
    if (task) task.fileChanges = files;
    return mock.emitEvent({
      type: "fileChangesUpdated",
      sessionId: "s-1",
      taskId: "t-1",
      files,
    });
  });

  const chip = page.getByRole("button", { name: /2 个文件已修改/ });
  await expect(chip).toBeVisible();
  await chip.click();

  const dialog = page.getByRole("dialog", { name: "变更审阅" });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText("notes.txt", { exact: true }).first()).toBeVisible();
  await expect(dialog.getByText("旧内容 1", { exact: true })).toBeVisible();
  await expect(dialog.getByText("新内容 1", { exact: true })).toBeVisible();
  await expect(dialog.getByText("src/app.ts", { exact: true }).first()).toBeVisible();

  await dialog.getByRole("button", { name: "回退", exact: true }).click();
  await expect(dialog.getByText("notes.txt", { exact: true })).toHaveCount(0);
  await expect(dialog.getByText("新内容 1", { exact: true })).toBeVisible();

  await dialog.getByRole("button", { name: "回退", exact: true }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByRole("button", { name: /个文件已修改/ })).toHaveCount(0);

  const remaining = await page.evaluate(() => {
    const task = (window as MockWindow).__openworkMock.state.tasks["s-1"]?.[0];
    return task?.fileChanges ?? [];
  });
  expect(remaining).toEqual([]);
});

test("设置中可查看并编辑模型、MCP 与技能配置文件", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("button", { name: "配置文件" }).click();
  await expect(page.getByRole("heading", { name: "配置文件", exact: true })).toBeVisible();
  await expect(page.getByText("models.json", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "MCP", exact: true }).click();
  await expect(page.getByText("mcp.json", { exact: true })).toBeVisible();

  const editor = page.getByLabel("编辑 mcp.json");
  const saveButton = page.getByRole("button", { name: "保存", exact: true });
  await expect(saveButton).toBeDisabled();

  await editor.click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText('{"version":1,"servers":[]}');
  await expect(saveButton).toBeEnabled();
  await saveButton.click();
  await expect(page.getByText("mcp.json 已保存")).toBeVisible();

  const calls = await page.evaluate(() =>
    (window as unknown as MockWindow).__openworkMock.state.calls
      .filter((call) => call.command === "get_config_files" || call.command === "save_config_file")
      .map((call) => call.command),
  );
  expect(calls).toEqual(["get_config_files", "save_config_file"]);

  await editor.click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("{bad");
  await saveButton.click();
  await expect(page.getByText(/JSON 语法错误/)).toBeVisible();
  await expect(page.getByText("语法错误", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "撤销" }).click();
  await expect(saveButton).toBeDisabled();
  await expect(page.getByText(/JSON 语法错误/)).toBeHidden();

  await page.getByRole("button", { name: "打开目录" }).click();
  const openDirCalls = await page.evaluate(() =>
    (window as unknown as MockWindow).__openworkMock.state.calls
      .filter((call) => call.command === "open_config_dir")
      .map((call) => call.command),
  );
  expect(openDirCalls).toEqual(["open_config_dir"]);
});

test("助手回复末尾列出交付产物并支持直接打开和在文件夹中显示", async ({ page }) => {
  await expect(page.getByText("交付产物", { exact: true })).toBeVisible();
  const revealButtons = page.getByRole("button", { name: "在文件夹中显示" });
  const openButtons = page.getByRole("button", { name: "用系统程序打开" });
  await expect(revealButtons).toHaveCount(2);
  await expect(openButtons).toHaveCount(2);

  await revealButtons.first().click();
  await openButtons.first().click();
  const calls = await page.evaluate(() => {
    const all = (window as unknown as MockWindow).__openworkMock.state.calls;
    return {
      reveal: all
        .filter((call) => call.command === "reveal_artifact")
        .map((call) => call.args),
      open: all
        .filter((call) => call.command === "open_artifact")
        .map((call) => call.args),
    };
  });
  expect(calls.reveal).toEqual([{ artifactId: "a-1" }]);
  expect(calls.open).toEqual([{ artifactId: "a-1" }]);
});

test("产物面板支持内置预览、表格查看与用系统程序打开", async ({ page }) => {
  await page.getByRole("button", { name: "打开右侧栏" }).click();
  const panel = page.getByRole("complementary", { name: "右侧栏" });
  await panel.getByRole("button", { name: "打开产物" }).click();
  await expect(panel.getByText("2 个产物")).toBeVisible();
  await expect(panel.getByRole("button", { name: /工作区概要\.md/ })).toBeVisible();

  await panel.getByRole("button", { name: /工作区概要\.md/ }).click();
  await expect(panel.getByRole("heading", { name: "工作区概要" })).toBeVisible();
  await expect(panel.getByText("项目：OpenWork 示例工作区")).toBeVisible();
  await panel.getByRole("button", { name: "用系统程序打开" }).click();
  const openCalls = await page.evaluate(() =>
    (window as unknown as MockWindow).__openworkMock.state.calls
      .filter((call) => call.command === "open_artifact")
      .map((call) => call.args),
  );
  expect(openCalls).toEqual([{ artifactId: "a-1" }]);

  await panel.getByRole("button", { name: "返回产物列表" }).click();
  await panel.getByRole("button", { name: /sales\.csv/ }).click();
  await expect(panel.getByRole("columnheader", { name: "产品" })).toBeVisible();
  await expect(panel.getByRole("cell", { name: "键盘" })).toBeVisible();
  await expect(panel.getByText("data/sales.csv")).toBeVisible();
});

test("会话可导出 Markdown、HTML 并复制 Markdown", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const exportButton = page.getByRole("button", { name: "导出会话" });

  await exportButton.click();
  await page.getByRole("menuitem", { name: "导出 Markdown" }).click();
  await expect(page.getByText("已导出 Markdown")).toBeVisible();

  await exportButton.click();
  await page.getByRole("menuitem", { name: /导出 HTML/ }).click();
  await expect(page.getByText("已导出 HTML")).toBeVisible();

  await exportButton.click();
  await page.getByRole("menuitem", { name: "复制为 Markdown" }).click();
  await expect(page.getByText("已复制 Markdown")).toBeVisible();

  const exports = await page.evaluate(
    () => (window as unknown as MockWindow).__openworkMock.state.exports,
  );
  expect(exports).toHaveLength(2);
  expect(exports[0].path).toBe("/Users/demo/Downloads/整理工作区资料.md");
  expect(exports[0].content).toContain("# 整理工作区资料");
  expect(exports[0].content).toContain("## 用户");
  expect(exports[0].content).toContain("## 助手");
  expect(exports[0].content).toContain("## 产物");
  expect(exports[0].content).toContain("工作区概要.md（工作区概要.md）");
  expect(exports[1].path).toBe("/Users/demo/Downloads/整理工作区资料.html");
  expect(exports[1].content).toContain("<!doctype html>");
  expect(exports[1].content).toContain("工作区概览");

  const copied = await page.evaluate(() => navigator.clipboard.readText());
  expect(copied).toContain("# 整理工作区资料");
  expect(copied).toContain("## 用户");
});

test("左下角显示当前模型服务余额并随模型切换", async ({ page }) => {
  await page.getByRole("button", { name: /^设置/ }).click();
  await page.getByRole("navigation", { name: "设置导航" }).getByRole("button", { name: "模型" }).click();
  await page.getByRole("button", { name: "添加模型", exact: true }).click();
  await page.getByRole("combobox", { name: "供应商" }).click();
  await page.getByRole("option", { name: "DeepSeek" }).click();
  await page.getByLabel("API Key", { exact: true }).fill("sk-deepseek-1234");
  await page.getByRole("button", { name: "选择 Model ID" }).click();
  await page.getByRole("checkbox", { name: "deepseek-flash" }).check();
  await page.getByRole("button", { name: "完成" }).click();
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(page.getByRole("heading", { name: "添加模型" })).toBeHidden();
  await page.getByRole("button", { name: "返回应用" }).click();

  const badge = page.getByRole("button", { name: "模型余额：DeepSeek" });
  await expect(badge).toBeVisible();
  await expect(badge).toContainText("¥28.60");

  await badge.click();
  const panel = page.getByRole("dialog", { name: "模型余额" });
  await expect(panel).toBeVisible();
  await expect(panel.getByText("DeepSeek", { exact: true })).toBeVisible();
  await expect(panel.getByText("¥28.60", { exact: true })).toBeVisible();
  await expect(panel.getByText("—", { exact: true }).first()).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(panel).toBeHidden();

  await page.getByRole("button", { name: /^选择模型：/ }).click();
  await page.getByRole("option", { name: "mock-model", exact: true }).click();
  const unsupportedBadge = page.getByRole("button", { name: "模型余额：演示模型服务" });
  await expect(unsupportedBadge).toBeVisible();
  await expect(unsupportedBadge).toContainText("—");

  await page.getByRole("button", { name: "收起侧边栏" }).click();
  const wallet = page.getByRole("button", { name: "查看模型余额" });
  await expect(wallet).toBeVisible();
  await wallet.click();
  await expect(page.getByRole("dialog", { name: "模型余额" })).toBeVisible();
});

test("支持视觉的模型可直接粘贴图片到输入框并发送", async ({ page }) => {
  await page.getByRole("button", { name: "主页" }).click();
  const input = page.getByLabel("输入任务内容");
  await expect(input).toBeVisible();

  await input.click();
  await page.evaluate(() => {
    const target = document.querySelector('textarea[aria-label="输入任务内容"]');
    if (!target) throw new Error("composer textarea missing");
    const data = new DataTransfer();
    data.items.add(
      new File([new Uint8Array([137, 80, 78, 71])], "clip.png", { type: "image/png" }),
    );
    target.dispatchEvent(
      new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }),
    );
  });

  await expect(page.getByTitle("clip.png")).toBeVisible();
  await expect(page.getByRole("button", { name: "添加附件" })).toHaveCount(0);
  await page.getByTitle("clip.png").click();
  const previewDialog = page.getByRole("dialog", { name: "附件预览" });
  await expect(previewDialog).toBeVisible();
  await expect(previewDialog.getByRole("img", { name: "clip.png" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(previewDialog).toBeHidden();
  const saved = await page.evaluate(() =>
    (window as MockWindow).__openworkMock.state.calls
      .filter((call) => call.command === "save_chat_attachment")
      .map((call) => call.args),
  );
  expect(saved).toHaveLength(1);
  expect(saved[0]).toMatchObject({ filename: "clip.png", mime: "image/png" });
  expect(String(saved[0].dataBase64 ?? "")).not.toBe("");

  await page.getByRole("button", { name: "发送" }).click();
  await expect(page.getByAltText("clip.png")).toBeVisible();
  await page.getByAltText("clip.png").click();
  await expect(page.getByRole("dialog", { name: "附件预览" })).toBeVisible();
  await page.getByRole("button", { name: "关闭预览" }).click();
  await expect(page.getByRole("dialog", { name: "附件预览" })).toBeHidden();
  const sent = await page.evaluate(() => {
    const mock = (window as MockWindow).__openworkMock.state;
    const session = mock.sessions.find((item) => item.id !== "s-1" && item.id !== "s-2");
    if (!session) return null;
    const message = (mock.messages[session.id] ?? []).find((item) => item.role === "user");
    return message?.attachments ?? null;
  });
  expect(sent).toEqual([
    { mime: "image/png", path: "/Users/demo/workspace-a/.openwork/attachments/clip.png" },
  ]);
});

test("文本与图片同时在剪贴板时按文本粘贴不误加附件", async ({ page }) => {
  await page.getByRole("button", { name: "主页" }).click();
  const prevented = await page.evaluate(() => {
    const target = document.querySelector('textarea[aria-label="输入任务内容"]');
    if (!target) throw new Error("composer textarea missing");
    const data = new DataTransfer();
    data.setData("text/plain", "纯文本内容");
    data.items.add(
      new File([new Uint8Array([137, 80, 78, 71])], "mixed.png", { type: "image/png" }),
    );
    const event = new ClipboardEvent("paste", {
      clipboardData: data,
      bubbles: true,
      cancelable: true,
    });
    const handled = target.dispatchEvent(event);
    return !handled && event.defaultPrevented;
  });
  expect(prevented).toBe(false);
  const calls = await page.evaluate(
    () =>
      (window as MockWindow).__openworkMock.state.calls.filter(
        (call) => call.command === "save_chat_attachment",
      ).length,
  );
  expect(calls).toBe(0);
  await expect(page.getByTitle("mixed.png")).toHaveCount(0);
});

test("非视觉模型粘贴图片被拦截，非图片附件仍可添加", async ({ page }) => {
  await page.getByRole("button", { name: "主页" }).click();
  await page.getByRole("button", { name: "选择模型：mock-model" }).click();
  await page.getByRole("option", { name: "mock-model-mini", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "选择模型：mock-model-mini" }),
  ).toBeVisible();

  await page.evaluate(() => {
    const target = document.querySelector('textarea[aria-label="输入任务内容"]');
    if (!target) throw new Error("composer textarea missing");
    const data = new DataTransfer();
    data.items.add(
      new File([new Uint8Array([137, 80, 78, 71])], "blocked.png", { type: "image/png" }),
    );
    target.dispatchEvent(
      new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }),
    );
  });
  await expect(
    page.getByText("当前模型未开启视觉，无法添加图片；可在模型设置中开启“视觉”"),
  ).toBeVisible();
  await expect(page.getByTitle("blocked.png")).toHaveCount(0);

  await page.evaluate(() => {
    const target = document.querySelector('textarea[aria-label="输入任务内容"]');
    if (!target) throw new Error("composer textarea missing");
    const data = new DataTransfer();
    data.items.add(new File(["hello"], "notes.txt", { type: "text/plain" }));
    target.dispatchEvent(
      new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }),
    );
  });
  await expect(page.getByText("notes.txt", { exact: true })).toBeVisible();
  await page.getByText("notes.txt", { exact: true }).click();
  const opened = await page.evaluate(() =>
    (window as MockWindow).__openworkMock.state.calls
      .filter((call) => call.command === "open_attachment")
      .map((call) => call.args.path),
  );
  expect(opened).toEqual(["/Users/demo/workspace-a/.openwork/attachments/notes.txt"]);
  const saved = await page.evaluate(() =>
    (window as MockWindow).__openworkMock.state.calls
      .filter((call) => call.command === "save_chat_attachment")
      .map((call) => call.args),
  );
  expect(saved).toHaveLength(1);
  expect(saved[0]).toMatchObject({ filename: "notes.txt", mime: "text/plain" });
});
