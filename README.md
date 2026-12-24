# OpenWork

本地优先的 AI 办公 Agent 工作台（类 WorkBuddy，非编程 IDE）。目标：多端、占用小、速度极快、轻量；当前已落地**桌面端 MVP（macOS 优先）**，云中继与移动端按约定暂缓。

## 技术栈

- **桌面壳**：Tauri 2（系统 WebView），release 开启 LTO / `opt-level = "s"` / strip / panic abort
- **前端**：React 19 + TypeScript + Vite + Tailwind CSS 4 + Zustand；Markdown + Shiki 按需代码高亮
- **内核**：Rust 单进程（Tokio + rmcp + reqwest + rusqlite bundled），无 sidecar、无额外运行时
- **工具**：进程内 MCP server/client；内置文件读写 + 终端（逐条审批 + 审计），Office 能力不内置
- **存储**：本地 SQLite（WAL + FTS5），产物只记录路径与元数据

详见 [TECH_STACK.md](./TECH_STACK.md)。

## 当前能力（桌面端 MVP）

- OpenAI 兼容接口流式对话，多轮工具调用 Agent 循环
- 文件清单 / 读取 / 写入（限制在工作区内），写入文件自动登记为产物
- 工作区文件面板：点击侧栏「当前工作区」浏览文件树、打开文本文件编辑并保存（⌘S）、新建文本文件
- 终端命令与外部 MCP 工具调用审批弹窗（允许 / 拒绝）、超时终止、审计记录（退出码、耗时、输出预览）
- 外部 MCP 服务（stdio / Streamable HTTP）：设置中添加或粘贴 JSON 导入、测试连接、启停、工具级开关
- 电脑控制（设置 → 运行与工具中开关）：截屏、窗口列表与激活、鼠标与键盘模拟，输入类操作按审批模式确认
- 技能（`SKILL.md`）：全局与工作区目录、导入技能文件夹、设置中启停、输入框 `/` 调用
- 会话 / 消息 / 任务 / 步骤 / 产物 / 审计 SQLite 持久化，消息全文搜索与中断任务恢复
- 产物面板：内置预览 Markdown / 文本 / CSV 表格 / 图片 / HTML / PDF / Word / Excel / PPT，支持系统程序打开、定位与还原到生成前
- 会话导出：导出 Markdown、HTML（可打印为 PDF）或复制为 Markdown
- 独立 Git 工作树：单文件夹 Git 仓库工作区可让会话在独立工作树与分支中运行，工作树菜单支持打开目录、打开终端与移除；文件面板、终端与修改还原自动跟随当前会话工作树
- 模型服务余额：侧栏左下角显示当前模型服务额度，随当前使用的服务商自动切换；支持 DeepSeek / Kimi / 硅基流动 / 阶跃星辰 / OpenRouter / OpenCode Go 及 New API / Sub2API 等兼容中转站，点击可查看全部已配置服务并刷新
- 三栏工作台：会话侧栏、Markdown 对话区、任务 / 产物 / 记录侧栏、设置与审批弹窗

完整功能清单、验证记录、已知缺口与下一步见 [PROGRESS.md](./PROGRESS.md)。

## 运行

环境：Node 24 / pnpm 12、Rust 1.98+、macOS（Tauri 2 所需系统依赖）。

```bash
pnpm install
pnpm desktop:dev
```

首次启动点击左下角「设置」，填写 OpenAI 兼容接口地址与模型名称（API Key 可选，本地模型可留空），保存后即可开始对话。默认工作区为 `~/Library/Application Support/com.openwork.desktop/workspace`，可在设置中切换。

## 测试与构建

```bash
pnpm desktop:test      # Rust 单元 + Agent 端到端测试（145 项，另有 1 项需真实 MCP 的忽略用例）
pnpm desktop:check     # TypeScript 检查 + Vite 构建
pnpm desktop:build     # Tauri release 打包（macOS 生成 OpenWork.app）
```

## 目录

- `apps/desktop`：桌面端前端（React）
- `apps/desktop/src-tauri`：Rust 内核与 Tauri 配置
- `apps/web`、`services/relay`、`packages/shared`：规划中，尚未创建
