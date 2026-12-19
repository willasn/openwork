# OpenWork 功能进度

> 更新：2026-12-19 · 当前范围：**桌面端 MVP（macOS 优先）** · 云中继 / 移动端按约定暂缓  
> 图例：`[x]` 已实现并验证 · `[~]` 部分实现 / 有已知缺口 · `[ ]` 未开始

## 现状一句话

桌面端已能从空配置跑通完整闭环：**配置模型 → 新建任务 → 流式对话 → 内置 MCP 文件工具读写 → 产物登记与打开 → 终端命令审批（允许/拒绝）→ 审计留痕 → SQLite 持久化**。云中继、移动端、外部 MCP 尚未开工。

## 已完成

### 1. 工程与桌面壳
- [x] pnpm workspace + `apps/desktop`；Tauri 2.13 + React 19 + TypeScript 6 + Vite 8 + Tailwind 4 + Zustand 5。
- [x] Rust 内核直接编进 Tauri 主进程，无 Node/Python sidecar、无额外进程（rmcp 走 `tokio::io::duplex` 进程内管道）。
- [x] 单实例插件（重复启动聚焦已有窗口）、原生文件夹选择（dialog 插件）、自定义应用图标（icns / ico / png）。
- [x] 生产前端构建体积：`dist` **1.7 MB / 21 个文件**（Shiki 仅按需打包 14 种语言，按代码块懒加载）。
- [x] 窗口 1320×840、最小 1040×680；release 配置 `lto = true`、`opt-level = "s"`、`panic = "abort"`、`strip = true`。

### 2. 本地存储（SQLite）
- [x] 单 `Mutex<Connection>` + 短事务；`WAL`、`foreign_keys = ON`、`busy_timeout 5s`。
- [x] 表：`settings` / `sessions` / `messages` / `tasks` / `task_steps` / `artifacts` / `audit_log`，DB 位于 `~/Library/Application Support/com.openwork.desktop/openwork.sqlite3`。
- [x] FTS5（`messages_fts`，trigram 分词 + 触发器同步；短查询自动降级 LIKE）；侧栏支持会话标题过滤 + 消息全文搜索。
- [x] 启动恢复：上次运行中遗留的 `running` / `waiting_approval` 任务自动标记为失败，步骤标记中断。
- [x] 会话/消息/任务/步骤/产物/审计全量持久化；产物只存路径与元数据（大小、MIME、相对路径）。

### 3. 内置 MCP 工具（rmcp 3.16，进程内 server + client）
- [x] `file_list`：递归列目录（深度 1–3，跳过 `.git` / `node_modules`，最多 200 条）。
- [x] `file_read`：UTF-8 文本读取，支持起止行号，上限 2 MB，输出截断保护。
- [x] `file_write`：创建/覆盖文本文件、自动建子目录，上限 2 MB；成功后自动登记为产物。
- [x] `terminal_run`：MCP 层拒绝直接执行，只能由宿主在用户审批后运行（默认审批制）。
- [x] 路径安全：限制在工作区内，拒绝 `..`、工作区外绝对路径与符号链接逃逸（已有单测）。
- [~] 终端边界：已做到「默认 cwd = 工作区 + 逐条弹窗审批 + 120s 超时终止 + 输出截断」，但**尚未加 OS 级沙箱**（获批命令以当前用户权限运行，未强制限制只能写工作区/临时目录）。
- [~] 终端创建的文件不会自动登记为产物（产物页有说明；仅 `file_write` 自动登记）。

### 4. 模型接入与 Agent 编排
- [x] OpenAI 兼容 `/chat/completions` 流式请求（reqwest + rustls，Bearer 可选），支持 SSE 增量、工具调用参数分片拼接、`[DONE]`、非流式 JSON 回退、HTTP 错误详情与 401/404 提示。
- [x] 设置项：Base URL、模型名、API Key（本地 SQLite 保存、界面只显示掩码，可清除）、单任务最多工具轮次（1–30，默认 12）、工作区目录。
- [~] API Key 目前**明文存于本机 SQLite**（尚未接系统钥匙串）；界面与进度已注明。
- [x] Agent 多轮循环：流式回复 → 解析 tool_calls → 顺序执行工具 → 回填 tool 消息 → 继续直到最终回复或轮次上限。
- [x] 任务状态机：`running → waiting_approval → running → completed / failed`；单会话同时只允许一个运行中任务；失败原因落库并在对话中展示。
- [x] 历史消息清洗：中断遗留的 tool_calls 自动补合成 tool 结果，孤儿 tool 消息忽略，避免污染后续请求。
- [x] 终端审批链路：`approval_requested` 事件 → 前端不可关闭弹窗 → 允许/拒绝 → oneshot 回传；10 分钟未决自动按拒绝处理；允许后写审计（decision/exitCode/duration/output preview）。
- [~] 尚无「停止/取消任务」按钮、无 token/上下文长度管理、无自动标题生成（标题取首条用户消息前 40 字）、无温度等生成参数。

### 5. 桌面工作台界面
- [x] 三栏布局：侧栏（品牌、新建任务、搜索、会话列表、工作区/设置入口）+ 主对话区 + 右侧过程侧栏（任务 / 产物 / 记录）。
- [x] 空态：三个可点击建议卡片（整理工作区资料 / 写周报 / 用脚本生成表格）、未配置模型提示与「去设置」。
- [x] 对话：Markdown（GFM）、代码块 Shiki 高亮 + 复制、外链走系统浏览器、流式光标、自动滚动、失败错误卡、用户/助手消息样式。
- [x] 输入区：自动增高、`Enter` 发送 / `Shift+Enter` 换行、运行与等待审批状态、未配置提示、工具数量提示。
- [x] 右侧栏「任务」：任务列表、状态徽标、工具步骤（参数、命令、目的、输出折叠、拒绝/失败/等待态）。
- [x] 右侧栏「产物」：文件类型图标、大小、相对路径、打开、在文件夹中显示（由系统默认程序打开）。
- [x] 右侧栏「记录」：终端审计（命令、允许/拒绝、退出码、耗时、输出预览、工作目录、时间）。
- [x] 弹窗：设置（模型/工作区/工具列表/轮次）、终端审批（命令、目的、工作目录、风险提示、允许/拒绝、多请求排队）、Toast。
- [x] 快捷键：`⌘N` 新建任务、`⌘,` 打开设置；顶栏点击标题可重命名，侧栏删除需二次确认；会话/消息搜索。
- [~] 未做：附件上传、消息重新生成/编辑、托盘、系统通知、自动更新、浅色/深色主题切换。

### 6. 验证与测试
- [x] `cargo test`：**13 项全部通过**，覆盖 DB 读写/搜索/级联/中断恢复、MCP 文件往返与越界拒绝、SSE 解析与 Mock 服务、历史清洗，以及 3 条 Agent 端到端用例（file_write 多轮工具调用、终端审批允许并落审计、终端审批拒绝不执行）。
- [x] `pnpm build`：TypeScript 严格检查 + Vite 构建通过。
- [x] 真实桌面窗口冒烟（Mock OpenAI 服务，非真实模型）：设置保存 → 发送 → 流式回复 → 写文件 → 产物展示 → 终端审批弹窗 → 允许执行生成文件 → 拒绝流程 → 审计记录 → 新建会话，均人工截图核对；release 包重启后验证了会话/任务/产物持久化与 Markdown 表格/代码高亮渲染。
- [x] Release 打包与性能基线（macOS 27.2 / Apple Silicon 单次实测，仅作基线）：
  - `pnpm tauri build --bundles app` 通过；`OpenWork.app` **7.58 MiB**（主可执行文件 7.1 MB），体量在 8–20 MB 目标内。
  - 进程：仅 1 个 `openwork-desktop` 主进程，重复启动由单实例插件聚焦已有窗口；macOS WebKit 另起 WebContent / GPU XPC 辅助进程（系统 WebView 架构自带，不计入 Rust 进程数）。
  - 冷启动（外部探针：NSWorkspace 发起 → 窗口上屏）：首次 **1078 ms**（launch 请求 635 ms）；再次启动 **268 ms**（launch 请求 95 ms）→ 严格 `<200 ms` 目标**尚未达成**。
  - 内存（空闲、已渲染 Markdown/Shiki）：主进程 `phys_footprint` **32 MB**（RSS 111 MB），在 30–60 MB 目标内；WebKit 辅助进程另占 WebContent ~96 MB + GPU ~61 MB，系统口径合计约 **189 MB**，若目标包含 WebView 辅助进程则**不达标**。
- [ ] 真实第三方模型 / 真实 Office 脚本（python-docx / openpyxl 等）验证。
- [ ] Windows（WebView2）与 Linux（WebKitGTK）冒烟；DMG / MSI / AppImage 安装包实测。

## 未开始（桌面端下一步，按优先级）

1. [ ] 终端 OS 级沙箱（限制在工作区 + 临时目录）与可选的命令白名单 / 记住本次允许。
2. [ ] 内置浏览器 MCP 工具（当前只有文件 + 终端，共 4 个工具）。
3. [ ] 停止/取消运行中任务、失败重试、「继续」按钮化。
4. [ ] 终端生成产物的自动收录（命令前后工作区变更扫描）。
5. [ ] API Key 迁移到系统钥匙串；Tauri CSP 收紧（当前 `csp: null`，依赖本地前端与系统 WebView 隔离）。
6. [ ] 性能达标：冷启动优化（当前再次启动 268 ms / 首次 1078 ms，目标 <200 ms）；若按系统口径计入 WebKit 辅助进程，优化内存占用或校准 30–60 MB 口径；补安装包体量实测。
7. [ ] Windows / Linux 构建与冒烟。
8. [ ] 外部 MCP 连接器、定时任务、Skill（Phase 3）。

## 明确暂缓

- 云中继（axum + PostgreSQL + WSS）、账号体系、手机扫码配对、Web Push。
- 移动端 PWA / Tauri mobile；`apps/web`、`packages/shared`、`services/relay` 骨架尚未创建。
- 内置 Office 文档能力：按既定选型不内置，走「模型写脚本 → 终端审批执行」。

## 开发与验证命令

```bash
# 安装依赖
pnpm install

# 桌面端开发（Vite + Tauri 窗口）
pnpm desktop:dev

# 前端类型检查与构建
pnpm desktop:check

# Rust 单元 / 端到端测试（13 项）
pnpm desktop:test

# 打包 macOS .app（release）
pnpm --filter openwork-desktop tauri build --bundles app
```

## 关键路径

- `apps/desktop/src`：React 工作台（`store/useAppStore.ts`、`components/*`、`lib/api.ts`）。
- `apps/desktop/src-tauri/src`：`lib.rs`（启动/状态）、`commands.rs`（Tauri 命令）、`agent.rs`（Agent 循环与审批）、`mcp.rs`（内置 MCP 工具）、`llm.rs`（流式客户端）、`db.rs`（SQLite）、`models.rs`、`state.rs`。
- `TECH_STACK.md`：定版技术栈与约束。
