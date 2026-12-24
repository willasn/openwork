# OpenWork 功能进度

> 更新：2026-12-19 · 当前范围：**桌面端 MVP（macOS 优先）** · 云中继 / 移动端按约定暂缓  
> 图例：`[x]` 已实现并验证 · `[~]` 部分实现 / 有已知缺口 · `[ ]` 未开始

## 现状一句话

桌面端已能从空配置跑通完整闭环：**配置模型 → 新建任务 → 流式对话 → 内置 MCP 文件工具读写 → 外部 MCP / 技能扩展 → 产物登记与打开 → 终端命令与 MCP 调用审批（允许/拒绝）→ 审计留痕 → SQLite 持久化**。云中继、移动端尚未开工。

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
- [x] 产物自检 `render_preview`：回读工作区 PDF/DOCX/XLSX/PPTX/图片/文本产物返回结构与文本摘要；PDF（及已安装 LibreOffice 时的 Office 文档）用 pymupdf 渲染前几页为视觉附件供核对版式与分页，中间文件只写应用数据目录。
- [x] Office 运行环境引导：设置 → 运行环境显示已/未安装 Office 库，可「一键安装」python-docx/openpyxl/python-pptx/pymupdf（清华源），并自动挂载嵌入式 Python 的 site-packages；系统提示同步提示缺失项与安装入口。
- [x] 内置浏览器自动化：`browser_open`、`browser_snapshot`（页面标题/网址/正文 + 可交互元素编号）、`browser_click`、`browser_type`（可提交）、`browser_press`、`browser_extract`，复用右侧浏览器面板并保持用户可见；交互操作默认需审批、可在权限页按工具/通配调整。
- [x] 电脑控制（默认关闭，设置 → 运行与工具开关）：`screen_capture`（截屏并作为视觉附件返回，含显示器/缩放/焦点窗口/鼠标位置说明）、`window_list`、`window_focus`、`mouse_move`、`mouse_click`、`mouse_drag`、`mouse_scroll`、`key_press`、`type_text`；基于 xcap + enigo，单 Rust 进程内实现；截图坐标由工具自动换算；Ask 模式逐条审批，Auto 模式自动允许，权限页可按工具/通配覆盖；仅主 Agent 可用（子代理结果不带截图）。
- [~] 电脑控制平台差异：Windows 已内置窗口置前与跨屏移动；macOS 需授予屏幕录制与辅助功能权限（窗口置前走 osascript）；Linux 窗口激活依赖 xdotool；模型需开启「视觉」能力才能读取截图。

### 4. 模型接入与 Agent 编排
- [x] OpenAI 兼容 `/chat/completions` 流式请求（reqwest + rustls，Bearer 可选），支持 SSE 增量、工具调用参数分片拼接、`[DONE]`、非流式 JSON 回退、HTTP 错误详情与 401/404 提示。
- [x] 设置项：完整多模型管理（供应商下拉支持自定义模型 / DeepSeek / OpenCodeGo，API 类型、Base URL、API Key、多个 Model ID，可切换当前模型与删除配置）；单页「添加模型」弹窗（接口信息与 Model ID 列表同页，自动拉取勾选或手动添加）；工作区目录；SQLite `model_providers` 表（旧单模型设置启动时自动迁移）。
- [x] DeepSeek 接入：预设 Base URL `https://api.deepseek.com`；按模型「思考模式」发送 `thinking` 开关与 `reasoning_effort`（低/高/最大），带工具请求自动回传历史 `reasoning_content`；解析 `prompt_cache_hit_tokens` 缓存用量。
- [x] 三种协议：OpenAI Chat Completions、OpenAI Responses、Anthropic Messages（均支持流式 SSE、非流式 JSON 回退与工具调用）。
- [x] 凭据加密存储：模型 API Key、联网搜索 Key、MCP env/headers 与 Git 同步密码写入前用系统凭据能力加密（Windows DPAPI / macOS 钥匙串），配置读取与脱敏时自动解密；界面与填写处已提示仅保存在本机。
- [x] Agent 多轮循环：流式回复 → 解析 tool_calls → 顺序执行工具 → 回填 tool 消息 → 持续执行直到最终回复或用户中止（无固定轮次上限）；上下文接近模型窗口（80%）时自动压缩并继续；连续多轮完全相同工具调用时自动停止，防止死循环。
- [x] 任务状态机：`running → waiting_approval → running → completed / failed`；单会话同时只允许一个运行中任务；失败原因落库并在对话中展示。
- [x] 历史消息清洗：中断遗留的 tool_calls 自动补合成 tool 结果，孤儿 tool 消息忽略，避免污染后续请求。
- [x] 终端审批链路：`approval_requested` 事件 → 前端不可关闭弹窗 → 允许/拒绝 → oneshot 回传；10 分钟未决自动按拒绝处理；允许后写审计（decision/exitCode/duration/output preview）。
- [~] 尚无「停止/取消任务」按钮、无自动标题生成（标题取首条用户消息前 40 字）、无温度等生成参数。

### 5. 桌面工作台界面
- [x] 三栏布局：侧栏（品牌、新建任务、搜索、会话列表、工作区/设置入口）+ 主对话区 + 右侧过程侧栏（任务 / 产物 / 记录）。
- [x] 空态：三个可点击建议卡片（整理工作区资料 / 写周报 / 用脚本生成表格）、未配置模型提示与「去设置」。
- [x] 对话：Markdown（GFM）、代码块 Shiki 高亮 + 复制、外链走系统浏览器、流式光标、自动滚动、失败错误卡、用户/助手消息样式。
- [x] 输入区：自动增高、`Enter` 发送 / `Shift+Enter` 换行、运行与等待审批状态、未配置提示、工具数量提示；`/` 呼出分类菜单（模式 / 技能 / 连接器页签，↑↓ 选择、←→ 切换类别、Enter/Tab 添加、Esc 关闭，支持过滤）；模式含「目标」「计划」，选中后以模式标签随消息提示 Agent 持续执行或先拆解计划，`#规则名` 自动补全。
- [x] 右侧栏「任务」：任务列表、状态徽标、工具步骤（参数、命令、目的、输出折叠、拒绝/失败/等待态）。
- [x] 右侧栏「产物」：文件类型图标、大小、相对路径、打开、在文件夹中显示（由系统默认程序打开）。
- [x] 右侧栏「记录」：终端审计（命令、允许/拒绝、退出码、耗时、输出预览、工作目录、时间）。
- [x] 弹窗：设置（模型/工作区/MCP 服务/技能/权限/运行与工具/主题）、终端审批（命令、目的、工作目录、风险提示、允许/拒绝、多请求排队）、Toast。
- [x] 快捷键：`⌘N` 新建任务、`⌘,` 打开设置；顶栏点击标题可重命名，侧栏删除需二次确认；会话/消息搜索。
- [x] 工作区文件面板（人工侧）：点击侧栏「当前工作区」打开弹窗，懒加载文件树（跳过 `.git` / `node_modules` / 符号链接）、文本文件编辑器（行号、Tab 缩进、⌘S 保存、未保存切换/关闭确认）、新建文本文件、二进制/超限文件提示并用系统程序打开；路径同样限制在工作区内。
- [x] 变更审阅：点击输入框上方「N 个文件已修改」或任务下方「查看修改」打开审阅弹窗，左侧文件列表、右侧逐行 diff（行号与增删高亮），支持按 hunk「回退」或整文件「还原」，新建与删除文件同样适用。
- [x] 后台驻留：关闭主窗口改为隐藏窗口，应用与定时任务继续运行；macOS 仅保留 Dock 图标（点 Dock 恢复窗口，不显示顶部菜单栏图标），Windows/Linux 保留系统托盘（左键或菜单「显示主窗口」恢复，菜单「退出 OpenWork」真正退出）。
- [x] 模型服务余额：侧栏左下角设置图标旁显示当前模型服务额度，随当前使用的服务商自动切换；支持 DeepSeek、Kimi、硅基流动、阶跃星辰、OpenRouter、OpenCode Go 订阅额度（已用百分比），以及 New API / Sub2API / OpenAI Billing 兼容中转站，不限额度显示「不限」；弹层列出全部已配置服务并支持手动刷新，任务完成后自动刷新；不支持的服务商显示占位。
- [~] 未做：自动更新。

### 6. 验证与测试
- [x] `cargo test`：**150 项全部通过**（另有 1 项需真实 MCP 服务的忽略用例），覆盖 DB 读写/搜索/级联/中断恢复、内置 MCP 文件往返与越界拒绝、内置 MCP Skills 协议、外部 MCP stdio 与 Streamable HTTP 往返调用、技能加载/禁用/命名空间/越界拒绝/文件夹导入、SSE 解析与 Mock 服务（Chat Completions / Responses / Anthropic）、模型列表解析、历史清洗，以及 Agent 端到端（file_write 多轮工具调用、终端审批允许并落审计、终端审批拒绝不执行、技能注入与 skill_read 读取）、快照 diff/hunk 回退与工作树用例。
- [x] `pnpm build`：TypeScript 严格检查 + Vite 构建通过。
- [x] 真实桌面窗口冒烟（Mock OpenAI 服务，非真实模型）：设置保存 → 发送 → 流式回复 → 写文件 → 产物展示 → 终端审批弹窗 → 允许执行生成文件 → 拒绝流程 → 审计记录 → 新建会话，均人工截图核对；release 包重启后验证了会话/任务/产物持久化与 Markdown 表格/代码高亮渲染。
- [x] Release 打包与性能基线（macOS 27.2 / Apple Silicon 单次实测，仅作基线）：
  - `pnpm tauri build --bundles app` 通过；`OpenWork.app` **7.58 MiB**（主可执行文件 7.1 MB），体量在 8–20 MB 目标内。
  - 进程：仅 1 个 `openwork-desktop` 主进程，重复启动由单实例插件聚焦已有窗口；macOS WebKit 另起 WebContent / GPU XPC 辅助进程（系统 WebView 架构自带，不计入 Rust 进程数）。
  - 冷启动（外部探针：NSWorkspace 发起 → 窗口上屏）：首次 **1078 ms**（launch 请求 635 ms）；再次启动 **268 ms**（launch 请求 95 ms）→ 严格 `<200 ms` 目标**尚未达成**。
  - 内存（空闲、已渲染 Markdown/Shiki）：主进程 `phys_footprint` **32 MB**（RSS 111 MB），在 30–60 MB 目标内；WebKit 辅助进程另占 WebContent ~96 MB + GPU ~61 MB，系统口径合计约 **189 MB**，若目标包含 WebView 辅助进程则**不达标**。
- [ ] 真实第三方模型 / 真实 Office 脚本（python-docx / openpyxl 等）验证。
- [ ] Windows（WebView2）与 Linux（WebKitGTK）冒烟；DMG / MSI / AppImage 安装包实测。

### 7. 外部 MCP 与技能（自定义扩展）
- [x] 外部 MCP 传输：本地进程（stdio，process-wrap 管理进程组并在退出/停用时清理）+ 远程 Streamable HTTP（自定义请求头）。
- [x] SQLite `mcp_servers` 表；设置新增「MCP 服务」分区：添加/编辑/删除、启用开关、重连、测试连接（展示发现的工具数）、按工具单独禁用；env 与 headers 加密存储（Windows DPAPI / macOS 钥匙串），填写处已提示。
- [x] 工具接入：`mcp__<服务slug>__<工具>` 命名空间（≤64 字符、冲突截断加哈希），description 截断与 inputSchema 清洗；单服务最多 100 个工具、单任务最多 120 个外部工具。
- [x] 外部工具审批与审计：每个服务可选「每次调用前询问（默认）/ 自动允许」；审批弹窗显示服务、工具与参数 JSON；允许/拒绝与调用结果写入 `audit_log`。
- [x] 技能：`<技能目录>/<名称>/SKILL.md`（frontmatter 含 name/description，可带附带文件）；目录为应用数据 `skills/`（全局）与工作区 `<文件夹>/.openwork/skills`（随任务加载）。
- [x] 复用 rmcp MCP Skills 扩展（SEP-2640）：内置 MCP 声明 skills 能力并提供 `skills/list`、`skills/get`、`resources/read`、`resources/directory/read`；外部 MCP 声明该扩展时其技能自动纳入列表。
- [x] 渐进披露：系统提示只注入已启用技能的「名称 + 描述」；host 工具 `skill_read`（读 SKILL.md 或附带文件）与 `skill_list_files`；技能正文按需读取并截断。
- [x] 技能管理：设置新增「技能」分区（列表、来源徽标、启停开关、打开技能目录、刷新）；输入框输入 `/` 弹出已启用技能候选；禁用列表存 `settings.disabled_skills`。
- [x] 外部 MCP 配置 JSON 一键导入：支持标准 `mcpServers` 格式（stdio / Streamable HTTP）及单服务对象，解析预览后批量导入。
- [x] 技能文件夹导入：系统文件夹选择器 → 校验 `SKILL.md`（frontmatter 与文件夹名一致）→ 复制到全局技能目录；重名、缺少 SKILL.md、无效技能均拒绝并提示。
- [x] HTTP 传输自动化测试：本地 Mock Streamable HTTP MCP 服务验证握手（discover 回退 initialize）、自定义 Authorization 请求头、`tools/list` 与 `tools/call`，错误凭据返回连接失败。
- [x] 真实第三方 MCP 冒烟（pterm，`http://127.0.0.1:39218/mcp`）：连接与工具发现（5 个工具）通过；按约束仅对「跑道25M」调用 `connect`，返回 `CONNECT_TIMEOUT`（需先在 pterm 界面完成认证/信任主机指纹），因此未继续 `exec`，未使用其他连接。
- [x] Release 打包复测：新增依赖后 `OpenWork.app` **10.81 MiB**（仍在 8–20 MB 目标内）；冷启动未复测。

### 8. 规则与记忆
- [x] 每个工作区可多选规则类型（默认 OpenWork，可同时加载多种方言，互不重复加载同一文件）；切换类型不改动磁盘文件，规则类型与 AGENTS 开关在工作区新建/编辑弹窗中设置，AGENTS.md 默认启用并在不存在时置灰。
- [x] 兼容适配器：OpenWork `.openwork/rules`、Trae `.trae/rules`（`alwaysApply`/`globs`/`description`）、Qoder `.qoder/rules`（`trigger: always_on/glob/model_decision/manual`、`glob`/`paths`、`alwaysApply`）、OpenCode `.opencode/rules` + `AGENTS.md` + `opencode.json(c).instructions` 本地路径、CodeBuddy `.codebuddy/rules/project-rules/*.mdc`、Claude Code（`.claude/rules` / `CLAUDE.md`）、DSH `.dsh/rules`；根目录 `AGENTS.md` 保持通用基线。
- [x] 四种触发方式：始终生效注入固定前缀；glob 规则在任务触及匹配文件（工具读写/@提及）后动态追加且每条只注入一次；模型决策规则在提示中列索引并由 `rule_read` 按需读取；手动规则通过输入框 `#规则名`（带自动补全）触发。单文件截断 6k、始终生效合计 12k。
- [x] 记忆：用户级 `app_data/memory/USER.md` 与项目级 `<root>/.openwork/MEMORY.md`（上限 8KB），`memory` 工具支持 read/append/replace（写入落审计），`## 摘要`（或前 1500 字）注入系统提示，完整内容按需读取。
- [x] 设置新增「规则与记忆」分区：规则仅管理全局规则（应用数据目录，无条件对所有项目生效，先于项目规则加载且不替换项目规则；启停、编辑、新建、删除、打开目录），项目规则由各项目文件夹自行维护；用户/项目记忆卡片（编辑、启停）。
- [x] 测试：规则解析/触发映射/glob/方言隔离/OpenCode instructions/激活与禁用、记忆读写与上限、Agent 端到端（仅加载所选方言、记忆工具与摘要注入、glob 与手动规则激活）；Rust 测试 104 项全部通过。

### 9. 独立 Git 工作树

- [x] 单文件夹 Git 仓库工作区支持会话级独立工作树：草稿或未运行任务的会话可启用，分支名 `openwork/<会话短 id>`，工作树存放在应用数据目录 `worktrees/<session_id>`，自动带入已保存的聊天附件。
- [x] 工作树会话的文件工具、终端、审批与审计路径、产物、快照还原、工作区文件面板与内置终端均以工作树为根；规则、技能与项目记忆仍读取原工作区。
- [x] 工作树菜单：打开目录、在系统终端打开、移除工作树；移除前检查未提交修改（含未跟踪文件），已提交改动保留分支，无新提交自动清理分支；删除会话/清理历史同步清理工作树，工作区修改文件夹/删除在有工作树会话时受保护。
- [x] 测试：工作树创建/移除、脏工作树保护、已提交分支保留、多文件夹拒绝、会话工作树根映射与上下文根隔离；Rust 测试 150 项通过（另 1 项忽略）。

## 未开始（桌面端下一步，按优先级）

1. [ ] 终端 OS 级沙箱（限制在工作区 + 临时目录）与可选的命令白名单 / 记住本次允许。
2. [x] 内置浏览器 MCP 工具（浏览器自动化工具组已接入 Agent，复用右侧面板）。
3. [ ] 停止/取消运行中任务、失败重试、「继续」按钮化。
4. [ ] 终端生成产物的自动收录（命令前后工作区变更扫描）。
5. [x] 凭据加密存储（Windows DPAPI / macOS 钥匙串）；Tauri CSP 收紧并区分开发/生产策略。
6. [ ] 性能达标：冷启动优化（当前再次启动 268 ms / 首次 1078 ms，目标 <200 ms）；若按系统口径计入 WebKit 辅助进程，优化内存占用或校准 30–60 MB 口径；补安装包体量实测。
7. [ ] Windows / Linux 构建与冒烟。
8. [ ] 定时任务（自动化）、MCP 配置导入与技能市场等扩展体验。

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

# Rust 单元 / 端到端测试（150 项，另有 1 项需真实 MCP 的忽略用例）
pnpm desktop:test

# 打包 macOS .app（release）
pnpm --filter openwork-desktop tauri build --bundles app
```

## 关键路径

- `apps/desktop/src`：React 工作台（`store/useAppStore.ts`、`components/*`、`lib/api.ts`）。
- `apps/desktop/src-tauri/src`：`lib.rs`（启动/状态）、`commands.rs`（Tauri 命令）、`agent.rs`（Agent 循环与审批）、`mcp.rs`（内置 MCP 工具）、`llm.rs`（流式客户端）、`db.rs`（SQLite）、`models.rs`、`state.rs`。
- `TECH_STACK.md`：定版技术栈与约束。
