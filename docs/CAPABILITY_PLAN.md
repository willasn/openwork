# OpenWork 底层能力补齐方案

> 定位：通用 Agent 工作台（办公 + 编程开发）
> 更新：2026-12-22
> 明确不做：LSP、预建索引 / 向量库 / Repo Wiki 知识库；本轮不含“密钥明文落盘”改造（后续单独接系统凭据库）
> 适用范围：`apps/desktop`（Tauri 2 + Rust 内核 + React 前端 + SQLite）

## 总览

| 方向 | 核心目标 | 主要落点 |
|---|---|---|
| 1. 文件与编辑基础 | 精细编辑、文件管理、可回滚、多格式/多模态读取 | `src-tauri/src/mcp.rs`、`agent.rs`、`db.rs` |
| 2. 执行与进程 | 长驻/交互式进程、环境运行时、资源清理 | 新增 `process.rs`、复用 `terminal.rs` |
| 3. 安全与权限治理 | 细粒度 allow/ask/deny、审批可见性、脱敏与审计 | 新增 `permissions.rs`、`agent.rs`、通知插件 |
| 4. Agent 编排与可靠性 | 通用子代理、Todo、预算、重试、断点续跑 | `agent.rs`、`llm.rs`、`db.rs` |
| 5. 办公专属底层 | Office/PDF 读写、多模态、产物校验、浏览器自动化 | `mcp.rs`、内置运行时、`browser.rs` |
| 6. 记忆与上下文 | 轻量显式记忆、规则分层、历史检索、上下文裁剪 | `agent.rs`、`db.rs`、`useAppStore.ts` |

统一原则：
- 新能力优先以**内置工具**（`BuiltinMcp`）或 `agent.rs` 的受控执行器提供，模型不感知实现细节。
- 复用现有机制：审批 `approvals`、步骤 `task_steps`、产物 `artifacts`、文件修改统计 `task_file_changes`、MCP 外部工具、技能 `skills`。
- 每个能力先做“后端可用 + 单元测试”，再做 UI；保持界面简约，不为能力堆砌说明文字。
- 所有会修改文件 / 执行命令 / 访问外部的能力都经过第 3 节的权限决策层。

---

## 1. 文件与编辑基础

### 1.1 现状

- 已有：`file_list`、`file_read`（行号 + 分页提示 + UTF-8/GBK）、`file_write`（整文件覆盖）、`grep`（模式/过滤/分页）、`glob`；文件修改 diff 统计（`file_write`）。
- 缺口：没有按片段替换的编辑工具；没有移动/复制/删除/建目录工具；没有任务快照/回滚；二进制、PDF、Office、图片不可读；工具结果只有文本（虽然模型配置支持 `vision`）。

### 1.2 精细编辑工具 `edit`

**工具签名（内置 MCP）**

```json
{
  "name": "edit",
  "parameters": {
    "path": "相对工作区路径",
    "edits": [
      { "old": "原文片段（必须唯一匹配）", "new": "替换内容" }
    ],
    "replace_all": false
  }
}
```

- 语义：逐条按精确字符串（含空白/缩进/换行，兼容 CRLF/LF 归一化比较后按原文件换行风格写回）替换；`old` 为空字符串用于在文件开头插入；找不到或不唯一时报错，返回候选行号与相似片段摘要，不自动模糊替换。
- 一次调用多条 `edits`，按顺序应用，任一失败整体不写入（先算后写，原子替换：写临时文件再 rename）。
- 返回：每个文件的 `+added -removed` 摘要和修改后的上下文（前 2 行/后 2 行），并接入现有 `TaskFileChanges`/`file_changes_updated` 机制。
- 系统提示：修改已有文件优先 `edit`，新建或整文件重写才用 `file_write`；提示 `old` 必须带足够上下文保证唯一。
- 测试：唯一匹配、多处匹配报错、replace_all、CRLF、空文件插入、文件不存在报错、diff 统计。

### 1.3 文件管理工具

新增一组轻量工具（或合并为一个 `file_op`，倾向独立工具方便权限规则按名配置）：

| 工具 | 参数 | 说明 |
|---|---|---|
| `file_move` | `from`, `to` | 重命名/移动，目标存在时默认报错（`overwrite` 可选） |
| `file_copy` | `from`, `to` | 复制文件或目录（目录递归） |
| `file_delete` | `path`, `recursive?: bool` | 删除文件/空目录；非空目录必须 `recursive=true`；禁止删除工作区根 |
| `file_mkdir` | `path` | 建目录（`file_write` 已自动建父目录，低优先级） |

- 路径全部经 `resolve_existing_in` / `resolve_for_write_in`，禁止 `..` 与越出工作区；多文件夹工作区遵守标签前缀规则。
- `file_delete` 默认走审批（见第 3 节）；审计与修改列表记录（删除文件标记 `deleted`，统计为 `-原行数`）。

### 1.4 任务级快照与回滚

- 目标：Agent 改坏了能撤销，且不要求目录是 git 仓库。
- 存储：
  - 任务内首次修改（`file_write` / `edit` / `file_delete`）前，把原文件内容（`None` 表示原本不存在）存到 `app_data/snapshots/<task_id>/<sha1(path)>`，单文件上限 2MB，超过则记 `skipped`（不可回滚）；二进制跳过。
  - 表 `task_file_changes` 增加字段：`baseline_exists INTEGER`、`snapshot_path TEXT NULL`、`deleted INTEGER DEFAULT 0`。
- 清理：保留最近 50 个任务或 7 天，启动时清理；删除任务/会话级联删除快照目录。
- 使用入口：
  - 修改文件悬停列表每行增加“还原”按钮；任务消息底部提供“撤销本次文件修改”（仅还原本任务快照覆盖的文件）。
  - 后端命令 `revert_task_files(task_id, paths?)`、`revert_file_change(task_id, path)`，还原后推送 `fileChangesUpdated` 并刷新文件面板。
- 可选（P2）：`terminal_run` 前后对工作区做轻量清单（path + size + mtime，仅文件数 < 5000 的目录），发现变化则在修改列表追加“终端修改（不可还原）”条目。

### 1.5 多格式读取与多模态结果协议

- `file_read` 按扩展名路由：
  - `.pdf` → 页级文本（支持 `page_start/page_end`，扫描件无文本时返回提示）
  - `.docx` / `.xlsx` / `.pptx` → 结构化摘要（段落、表格、sheet 名与范围、每页要点），详细实现见第 5 节
  - 图片（png/jpg/webp）→ 作为图片附件返回（需要模型 `vision` 能力）
- 工具结果多模态协议：`execute_tool` 的 `ToolOutcome` 增加 `attachments: Vec<Attachment>`（`mime` + 本地路径/字节），`llm.rs` 转换为：
  - OpenAI Chat Completions：`content: [{type:"text"}, {type:"image_url"}]`
  - Anthropic：`image` content block（base64）
  - Responses API：`input_image`
  - 模型未声明 `vision` 时不附图片，返回文字说明（提示可用 OCR / 换视觉模型）。
- 统一截断协议（P2）：所有大结果工具返回首行元信息 `已返回 x-y / 共 n（next_cursor=...）`，模型可续取；`file_read` 已有，推广到 `terminal`/`web_fetch`/`office_read`。

### 1.6 分期

- **P0**：`edit` + 文件管理工具 + 权限接入 + 测试；`edit`/删除接入文件修改统计。
- **P1**：任务快照/回滚 + 悬停列表还原入口；`Attachment` 多模态协议（先接图片）。
- **P2**：终端改动检测；统一分页/游标协议。

### 1.7 验收

- 编辑大文件只传片段，修改后 diff 统计正确、可回滚到任务前内容。
- 删除非空目录未传 `recursive` 被拒绝；越界路径全部被拒绝。
- 图片文件可由 `file_read` 返回并让视觉模型描述内容。

---

## 2. 执行与进程

### 2.1 现状

- `terminal_run`：一次性命令，`cmd /C`（Windows，已切 UTF-8 + GBK 回退）或 `sh -c`，stdin 为空，超时 120s，输出截断 12k；审批模式全局控制。
- `terminal.rs` + `TerminalPanel`：前端交互式 PTY 终端（portable-pty），Agent 无法使用。
- 缺口：不能起 dev server / watch / REPL / 数据库客户端 / 交互式命令；没有后台任务管理；窗口关闭或任务结束后子进程清理靠 `kill_on_drop`；依赖宿主环境（python/node/git/Office 库不一定存在）。

### 2.2 后台/会话式进程管理

新增模块 `src-tauri/src/process.rs` + `AppState.processes: Arc<Mutex<HashMap<String, ManagedProcess>>>`。

**内置工具（`process_*`，或将 `terminal_run` 升级为兼容并新增进程工具）**

| 工具 | 参数 | 行为 |
|---|---|---|
| `process_start` | `command`, `cwd?`, `shell?`, `label?` | 后台启动长驻进程，返回 `process_id`；立即返回不等待退出（2s 内若已退出则直接返回退出码与输出） |
| `process_output` | `process_id`, `wait_ms?`（默认 0，上限 30s）, `cursor?`, `max_chars?` | 增量返回输出（按 cursor 续读）+ 是否仍在运行 + 退出码；等待期间有新输出或进程退出即返回 |
| `process_input` | `process_id`, `data` | 写入 stdin（支持交互式命令/REPL） |
| `process_signal` | `process_id`, `signal`: `interrupt`\|`terminate` | 发送 Ctrl-C 风格中断 / 结束进程树 |
| `process_stop` | `process_id`, `force?` | 结束进程树（Windows `taskkill /T /F`，Unix 进程组 kill） |
| `process_list` | — | 当前任务/会话的进程列表（id、命令、启动时间、状态） |

**实现要点**

- 复用 `portable-pty`（与 `TerminalPanel` 同源）：交互式程序/色彩/提示符兼容性最好；每条进程维护 ring buffer（256KB 上限）+ 输出 cursor，返回前做 ANSI 控制序列清洗（保留纯文本）。
- 权限：`process_start` 视为 `terminal_run` 同类操作，走第 3 节权限决策（模式 + risky 检测 + 审批）；`process_output/input/stop` 在进程创建后默认放行（`process_input` 写入敏感内容可选提示）。
- 生命周期：进程归属 `task_id` + `session_id`；任务正常完成时默认**不自动终止**（允许 dev server 留作手动查看）？方案采用：默认在任务结束（完成/失败/取消）时终止该任务启动的进程，除非 `process_start` 带 `keep_alive: true`（审批时展示）；`recover_interrupted_tasks` 启动时清理孤儿进程记录与残留 PID（仅清理本应用创建的）。
- 审计：`audit_log` 记录 start/stop；step 输出展示增量摘要。
- 事件（可选）：`processUpdated` 推给前端，右侧栏终端 tab 或步骤中可查看 agent 进程输出；P1 再做。
- 测试：启动长驻脚本 → 增量读 → 输入 → 中断 → 退出码；启动即失败的命令；任务取消时进程被清理。

### 2.3 环境探测与随附运行时

- `env_probe`（系统提示自动生成的简短环境块 + 工具可复查）：OS、shell、默认 cwd、`node/python/git` 是否存在及版本、已安装 Office 相关 Python 库（python-docx/openpyxl/python-pptx/pymupdf）情况；结果缓存 5 分钟。
- 运行时策略（`src-tauri/src/runtime.rs`）：
  1. 优先使用宿主已安装的 python/node；
  2. 缺失时使用应用内置嵌入式 Python（目录 `app_data/runtime/python`，含常用库），启动子进程时把 `PATH`/`PYTHONPATH` 前置注入；
  3. 终端提示中告知模型当前可用的运行时（避免模型盲试 `python` 报错）。
- 打包：嵌入式 Python 体积较大，按平台可选下载/首次启动引导（P1）；先做探测与明确提示。

### 2.4 沙箱与资源约束（与第 3 节联动）

- 进程树清理、内存/CPU 软限制（P2）、环境变量白名单（剔除 API Key 等敏感变量，见 3.4）。
- 工作目录固定为工作区首目录；`cwd` 仅允许工作区内相对路径。
- 可选 P2：受限模式（只读工作区 + 禁止网络），通过环境/代理变量近似实现，不做 OS 级沙箱承诺。

### 2.5 分期

- **P0**：`process.rs` + `process_start/output/input/stop/list` + 权限/审计 + 任务结束清理 + 测试。
- **P1**：环境探测注入 + `processUpdated` 事件/简单 UI + 进程输出与右侧终端联动（可选）。
- **P2**：嵌入式 Python 运行时打包、资源限制、终端改动检测。

### 2.6 验收

- Agent 能启动一个前后端开发服务、等待端口就绪、读取日志、停止它。
- 交互式脚本能通过 `process_input` 完成对话式输入。
- 任务取消/失败后无残留子进程。

---

## 3. 安全与权限治理（不含密钥明文落盘改造）

### 3.1 现状

- 只有全局审批模式：`ask`（终端/MCP 每次审批）、`auto`（启发式 `is_risky_command`）、`full`。
- 外部 MCP 按 server 的 `approval_policy`；内置文件工具无需审批。
- 待审批时仅界面弹窗，无系统通知；审批动作只有允许/拒绝，无“本会话允许 / 始终允许”。
- 审计表 `audit_log` 已记录终端/MCP 决策；子进程环境直接继承宿主环境变量（可能包含各类密钥）。
- 密钥明文落盘改造本轮排除。

### 3.2 细粒度权限决策层 `permissions.rs`

**配置文件**：`app_data/permissions.json`（随 config 目录，带 version/迁移），结构示例：

```json
{
  "version": 1,
  "mode": "auto",
  "tools": {
    "file_write": "allow",
    "file_delete": "ask",
    "terminal_run": "ask",
    "web_search": "allow",
    "mcp:*": "ask"
  },
  "command_rules": [
    { "pattern": "git status|git diff|git log", "decision": "allow" },
    { "pattern": "rm -rf /|format|shutdown", "decision": "deny" }
  ],
  "path_rules": [
    { "scope": "workspace", "decision": "allow" },
    { "scope": "outside", "decision": "deny" }
  ]
}
```

**决策接口**：`decide(tool_name, args, mode) -> Decision { Allow | Ask { reason, summary } | Deny { reason } }`

- 优先级：硬规则 deny > 模式 `full`（除硬 deny 外全部 Allow）> 工具级规则 > 命令/路径规则 > 模式默认（ask=Ask；auto=按 `is_risky_command`，安全放行）。
- 适用点：`terminal_run`、`process_start`、`file_delete`、外部 MCP 工具、后续浏览器/剪贴板工具；只读工具（`file_read`/`grep`/`glob`/`web_search`/`web_fetch`）默认 Allow（`ask` 模式保留只读免审批以保持效率，可在设置中改为 Ask）。
- 审批记忆：审批弹窗增加选项
  - 拒绝 / 允许一次
  - **本会话允许**（内存规则，会话结束失效；按“工具”或“命令模式”）
  - **始终允许**（写回 `permissions.json` 对应工具/规则）
- `ApprovalRequest` 扩展：`kind: "terminal" | "mcp" | "file" | "tool"`，`tool_name`、`rule_source`（例如 “auto:is_risky_command” / “user:session_rule”），前端弹窗展示命令、cwd、原因、规则来源。
- 审计扩展：`audit_log` 记录 `tool`、`decision`（allow/ask/deny + 用户选择）、`rule_source`、`duration_ms`；查询 UI（P2）。

### 3.3 审批交互与通知

- 待审批时发送系统通知 + 任务栏/托盘角标：（P1，Tauri notification plugin 或托盘 API）
  - 标题：“OpenWork 需要确认操作”；正文：命令/工具摘要（≤ 80 字符）；点击聚焦窗口并定位到对应会话。
  - 可加可选提示音；仅在窗口未聚焦时通知。
- 审批弹窗信息增强（P0 即可）：命令高亮、工作目录、原因、将要修改的文件/参数摘要；长命令可展开。
- 多个待审批时队列展示（前端已有 `approvals` 数组，确认 UI 是否逐条处理并显示计数）。
- 超时：保留 600s 等待，但超时/取消时明确提示模型与用户；任务死等（之前 61s 干等）通过通知 + 顶部徽标缓解。

### 3.4 运行时隔离与脱敏

- 子进程环境变量清洗：`terminal_run` / `process_start` 默认移除明显敏感变量（`*_API_KEY`、`*_TOKEN`、`*_SECRET`、`OPENAI_API_KEY`、`ANTHROPIC_API_KEY` 等），仅保留系统必要变量 + 显式注入的运行时变量；可在设置中放行自定义变量（P1）。
- 输出脱敏：工具返回给模型前，把已知敏感值（当前模型 api_key、搜索 api_key）替换为 `***`；终端输出/Audit output_preview 同步脱敏，防止密钥泄漏进对话上下文与日志。
- 文件工具路径硬约束统一封装（已有基础）：`resolve_existing_in` / `resolve_for_write_in`；补充符号链接检查与错误信息统一。
- 危险命令硬规则：默认 deny 列表（`format`、`shutdown`、`rm -rf /`、写系统目录等）不可被批准绕过（仅用户手动修改配置可解禁）。

### 3.5 分期

- **P0**：`permissions.rs` + `permissions.json` + 执行点统一接入（terminal/process/file_delete/external MCP）+ 审批弹窗“本会话允许/始终允许”+ 审计规则来源。
- **P1**：系统通知/托盘提示 + 环境变量清洗 + 输出脱敏。
- **P2**：设置页权限管理（工具下拉 allow/ask/deny、命令规则编辑、规则测试）+ 审计查看面板。

### 3.6 验收

- 用户可把 `file_write` 设为 allow、`terminal_run` 设为 ask、`git status` 设为 allow；符合规则的操作不再弹审批。
- 点击“始终允许”后重启应用规则仍生效；deny 规则无法通过 `full` 模式绕过。
- 待审批时窗口在后台会弹系统通知；命令行输出中的 api_key 不会进入模型上下文。

---

## 4. Agent 编排与可靠性

### 4.1 现状

- 单任务单循环；`explore` 子代理只读；无 Todo/计划工具；上下文 80% 自动压缩；LLM 请求无重试/退避；应用重启后运行中任务直接标失败；`thinking_effort` 仅 Responses API 生效；无轮数/时间/token 预算。

### 4.2 通用子代理 `task`

将 `explore` 泛化为 `task`（保留 `explore` 作为别名或类型值）：

```json
{
  "name": "task",
  "parameters": {
    "description": "3-5 词任务摘要",
    "prompt": "交给子代理的完整指令与背景",
    "subagent_type": "explore | general",
    "background": false
  }
}
```

- `explore`：只读工具集（`file_list/file_read/grep/glob` + 可用时 `web_search/web_fetch`），返回结论摘要；沿用现有实现思路并抽取公共子代理循环。
- `general`：继承父级工具集（写文件/终端受同一权限决策与审批约束），用于独立子任务；嵌套深度限制 1（子代理不能再创建子代理）。
- 子代理上下文隔离：独立 `messages`，只回传总结（≤ 12k 字符）+ 可选记录简明步骤到 `task_steps`（`parent_step_id` 关联）；消耗 token 计入任务总用量。
- 同步执行默认；`background: true`（P1）返回子任务 id，主代理可继续工作并通过 `task_status`/事件获取结果；前端在步骤列表显示子任务状态与摘要。
- 限制：子代理最大轮数 8（explore）/ 12（general），超限返回阶段性结论。

### 4.3 Todo / 计划工具

- 工具 `todo_write { todos: [{ id, content, status: "pending"|"in_progress"|"completed" }] }`，全量替换当前任务的 todo 列表。
- 存储：表 `task_todos(task_id, id, content, status, position, updated_at)`；`Task` 结构或单独命令返回给前端。
- 系统提示：多步骤任务（预计 ≥3 步）先建立 todo，每完成一步更新；最终回答前确保无未完成项或说明原因。
- 前端：输入框上方或消息流中显示紧凑计划清单（可折叠），任务完成后保留展示。
- 事件：`todoUpdated { sessionId, taskId, todos }`。

### 4.4 LLM 调用容错与适配

- `llm.rs` 统一重试层：
  - 连接失败 / 超时 / 429 / 5xx：指数退避重试（1s、2s、4s，最多 3 次，429 尊重 `Retry-After`）；
  - 4xx 参数/鉴权错误不重试，返回可操作提示；
  - 空响应重试 1 次；重试期间若用户取消可立即中断；
  - 流式中断且尚未输出任何内容 → 可安全重试；已有部分输出 → 保留已收内容并按失败结束（避免重复拼接到 UI），提示“响应中断”。
- 协议适配补齐：
  - `chat_completions` 支持把 `thinking_effort` 映射为 `reasoning_effort`（按 provider 白名单/配置决定是否发送，OpenCode Go 等兼容网关）；
  - 模型能力补充 `tool_call`（默认 true）；`vision` 能力用于门控图片附件；
  - 请求超时、max_tokens（可选）进入 `modelConfigs`。
- 错误分类：可重试网络错误 / 配置错误 / 限流 / 上下文超限，前端 toast 给出下一步建议。

### 4.5 预算与收敛

- `TaskBudget`：`max_rounds`（默认任务 40、问答类 12）、`max_wall_seconds`（默认 600）、`max_total_tokens`（可配置，默认按模型上下文 4 倍）；可写在 settings。
- 每轮开头检查预算：剩余 ≤ 20% 时在系统提示追加“请尽快收敛并给出结论”；超限时优雅结束：保存已有结论/状态为 completed 或 failed（带说明），并写入任务错误提示。
- 与循环检测配合：保留重复相同工具签名 3 次停止；新增“同一文件连续重复读取且无修改”提示（在工具结果中提醒模型信息已获取）。
- 上下文自动压缩已有（80%）；配合第 6 节上下文裁剪。

### 4.6 断点续跑与任务调度

- 记录：每轮结束后已有消息落库（assistant tool_calls + tool results）；中断时缺失工具结果由 `build_llm_history` 补 synthetic。
- 恢复：
  - 启动时 `recover_interrupted_tasks` 不再直接失败，而是标记 `interrupted` 状态（或 failed + `resumable=1`）；
  - 提供命令 `resume_task(task_id)`：对最后一个 assistant tool_call 缺失结果的情况，生成 synthetic 或重试该工具（文件只读可重试，写操作需确认未执行）；然后从恢复点继续主循环。
  - 前端对可恢复任务显示“继续运行”按钮；可选一次性恢复（P1）。
- 调度（P1）：引入会话级任务队列（前端队列已做，后台再保证每会话串行、跨会话并发上限 2–4），避免多会话同时运行打满资源。

### 4.7 分期

- **P0**：LLM 重试/错误分类 + `thinking_effort` 适配；`TaskBudget`；`todo_write` 工具与事件；`task` 子代理（explore/general 同步）。
- **P1**：断点续跑（`resume_task`）+ 后台子代理 + 跨会话并发上限 + todo UI。
- **P2**：无工具调用模型的降级模式、预算可视化、子代理详细 trace 页面。

### 4.8 验收

- 模型网络抖动时自动重试成功且 UI 不重复输出；429 按 Retry-After 等待。
- 多步骤任务自动生成 todo 并持续更新，超预算时优雅收尾。
- 运行中重启应用后，可手动“继续运行”完成任务（不重复已完成的写操作）。

---

## 5. 办公专属底层

### 5.1 现状

- 已有：`web_search` / `web_fetch`、`skills`、`file_read`（文本）、`file_write`（文本）、`terminal_run` 可运行 Python 脚本生成文档、产物登记与打开。
- 缺口：无 Office/PDF 结构化读写；无图片/OCR；依赖宿主 Python 及第三方库；无产物渲染校验；浏览器仅有 UI 侧 `BrowserPanel`，Agent 无自动化工具；剪贴板只是前端命令。

### 5.2 文档解析与 Office 工具层

优先级：先做**统一只读解析**，生成/编辑先靠嵌入式 Python 收敛可靠性，再逐步工具化。

**内置工具 `doc_read`**（或扩展 `file_read` 自动路由，保留显式 `doc_read` 便于参数控制）：

| 格式 | 参数 | 返回 |
|---|---|---|
| PDF | `page_start/page_end`, `mode: text\|tables` | 每页文本（含页码分隔）；扫描件无文本时提示“可能为扫描件，需 OCR/视觉模型” |
| DOCX | `section?` | Markdown 化段落/标题/列表/表格 |
| XLSX | `sheet?`, `range?`(如 `A1:D20`) | sheet 列表 + 指定范围二维数据（CSV/JSON 风格）+ 合并单元格/公式文本 |
| PPTX | `slide?` | 每页标题 + 文本要点 + 备注 |
| CSV/JSON/MD | 复用 `file_read`（分页/行号） | 文本 |

- 解析实现：优先 Rust 生态（`calamine` 读 xlsx/xls、`zip`+`quick-xml` 读 docx/pptx、`lopdf`/`pdf-extract` 读 pdf），避免依赖外部进程；复杂格式（PDF 表格）P2 可走嵌入式 Python `pymupdf`。
- 输出全部受统一分页/截断限制（单次 ≤ 10k 字符，提示续读）。

**写/改文档**：
- P0：`runtime.rs` 嵌入式 Python（含 `python-docx`、`openpyxl`、`python-pptx`、`pymupdf`）让现有“模型写脚本生成 Office”路径稳定可靠；系统提示给出可用库清单与推荐写法；脚本仍经 `terminal_run` 或 `process_start` 并受审批。
- P1：为高频场景提供模板化工具/技能（如 `docx_create` 由 Markdown/结构化 JSON 生成、`xlsx_write` 写范围、`pdf_merge/split`），减少模型手写脚本出错。

### 5.3 多模态（图片 / 扫描件 / 图表）

- 复用第 1.5 节的 `Attachment` 协议：`file_read` 读图片返回图片块；`doc_read` 可返回 PDF 页渲染图（`render_page: true`）。
- 模型配置 `vision` 能力门控：不支持时提示用户换模型或启用 OCR。
- OCR：P2 引入 sidecar（如 tesseract 或 Windows 内置 OCR）作为可选；优先走视觉模型读图。
- 图片/PDF 大小限制与缓存：单张图片 ≤ 5MB；页渲染分辨率可配置（默认 120 DPI）。

### 5.4 产物渲染与自检

- 工具 `render_preview { path, pages? }`：生成产物预览图/摘要用于模型自检与 UI 预览。
  - PDF → 页图（`pdfium` / `mupdf` / `pymupdf`）；
  - DOCX/XLSX/PPTX → 依赖 LibreOffice 转 PDF（可选 sidecar，未安装时降级为结构摘要：页数估算、表格行列数、PPT 页数）；
  - 返回：页数/尺寸/摘要 + 可选图片附件；不生成中间文件进入工作区（存临时目录）。
- 任务完成后产物卡片可展示预览缩略图（P2）。
- 结构化校验：如生成 xlsx 后 `doc_read` 回读校验行列与关键单元格；生成 docx 后回读段落数；写入 artifacts 元信息（页数/行数/大小）。

### 5.5 浏览器自动化

- 复用 Tauri 内置 WebView 窗口（`browser.rs` / `BrowserPanel`），新增内置工具组 `browser`：
  - `browser_open { url }`、`browser_snapshot`（返回可交互元素编号 + 页面文本/标题）、`browser_click { ref }`、`browser_type { ref, text, submit? }`、`browser_press { key }`、`browser_screenshot`（返回图片附件）、`browser_extract`（正文 Markdown）。
  - 与 `web_fetch` 分工：静态页面用 `web_fetch`，需要登录态/JS 交互/点击流程用 `browser_*`。
- 权限：浏览器操作默认 `ask`（可配置 allow）；涉及输入密码/敏感字段时可提示；复用用户可见的浏览器面板，操作过程可见。
- 实现：Tauri WebView 通过注入脚本获取 DOM 可访问性/可点击元素并编号，截图走 WebviewWindow API；限制单页 snapshot 大小。
- P2 再做；P0/P1 先完善静态抓取（`web_fetch` 已支持 Markdown/HTML）、可考虑对 `web_search` 增加更多提供方配置已有。

### 5.6 系统集成工具

- 将已有 `clipboard_read` / `clipboard_write` 命令暴露为内置工具（读剪贴板可配置为 ask/allow；写默认 allow）。
- 长任务完成/失败系统通知（与 3.3 共用通知能力）。
- 文件选择/拖拽附件（P2）：聊天输入支持拖入文件作为附件（文本/图片/PDF），走 `Attachment` 协议。

### 5.7 技能与模板

- 扩充内置示例技能（周报生成、Excel 数据清洗、PPT 大纲转页面、PDF 合并拆分/提取）；技能声明所需运行时/库，调用前由 `env_probe` 检查并提示。
- 技能说明避免重复解释，依赖缺失时给出一句可执行的修复命令。

### 5.8 分期

- **P0**：`doc_read`（PDF/DOCX/XLSX/PPTX 只读解析）+ `Attachment` 多模态协议接入 `file_read` 图片 + 嵌入式 Python 运行时（或检测引导）。
- **P1**：`render_preview`（PDF 页图/结构摘要）+ 剪贴板工具 + 系统通知 + 高频模板工具/技能。
- **P2**：浏览器自动化工具组、OCR sidecar、附件拖拽、Office 写工具模板化。

### 5.9 验收

- 读取 xlsx 指定范围、pptx 每页要点、pdf 指定页、docx 表格均正确返回且不超过字符预算。
- 视觉模型能通过 `file_read` 查看截图/图片并回答内容问题。
- 模型无需手写复杂环境配置即可生成 docx/xlsx/pptx（运行时可靠）。
- 生成 PDF 后可 `render_preview` 自检页数与视觉内容。

---

## 6. 记忆与上下文

> 约束：不做预建索引、向量库、Repo Wiki 知识库；只做**小体量、显式、本地**的记忆与上下文治理。

### 6.1 现状

- 会话历史 SQLite + 80% 自动压缩摘要；`AGENTS.md` 自动注入；`@路径` 提及自动附带文件内容；`messages_fts`（FTS5 trigram）已存在，`search_messages` 仅前端搜索框使用，Agent 无工具；无跨会话记忆；无旧工具结果裁剪；无运行时读取缓存。

### 6.2 显式记忆（memory）

- 两个作用域：
  - **用户级**：`app_data/memory/USER.md`（全局偏好/习惯，≤ 8KB）
  - **项目级**：`<workspace>/.openwork/MEMORY.md`（项目事实/约定，≤ 8KB；`file_list`/`glob`/`grep` 忽略 `.openwork` 或仅隐藏）
- 内置工具 `memory`：
  - `memory_read { scope: "user"|"project" }`
  - `memory_append { scope, section?, content }`：追加一条要点（带日期），超限时提示需要整理/删除；
  - `memory_replace { scope, section, content }`：替换指定小节（用于模型整理归纳）。
- 系统提示注入策略：每轮注入 `USER.md` 与项目 `MEMORY.md` 的**摘要部分**（如 `## 摘要` 小节，≤ 1500 字符），完整内容按需 `memory_read`；避免膨胀上下文与破坏 prompt 缓存（注入内容放在系统提示固定位置、内容不变则前缀稳定）。
- 写入成本与安全：项目级写 `.openwork/MEMORY.md` 受第 3 节权限控制（默认 allow）；用户级写入自动免审批但记录审计；设置中提供查看/编辑/清空。
- 触发：默认由模型在用户明确说“记住…”或任务结束发现稳定约定时主动调用；P2 可选“任务结束生成记忆建议，需用户确认”。

### 6.3 规则与上下文分层

- 规则加载顺序（低→高优先级）：用户全局 `AGENTS.md`（app_data）→ 工作区根 `AGENTS.md` → 当前启用 skills。
- 多工作区/多文件夹：每个根目录各自加载，带标签区分；单文件长度上限 6000 字符（已有），合计上限 12k。
- 系统提示结构固定化（日期、工作区、工具说明、规则、记忆摘要、摘要），减少无关变化以提升 provider prompt cache 命中。
- `@` 提及增强：支持目录 `@dir/` → 展开该目录文件清单（最多 50 条，标注类型/大小）而不是报错；多文件上限保持 3–5；提及解析失败时保留原文不阻塞发送。

### 6.4 会话历史检索（FTS，非预建索引）

- 复用现有 `messages_fts` 触发器；新增内置工具 `session_search { query, scope: "current_workspace"|"all", limit? }`：
  - 查询当前工作区（或全部）历史会话消息，返回会话标题、时间、匹配片段（带 session_id）；
  - 结果仅作线索，模型需要细节时可指导用户或读取对应会话（可选提供 `session_read` 摘要）。
  - 隐私：仅本地 SQLite；设置中可关闭跨会话搜索；默认只搜当前工作区。
- 不做向量化、不建额外索引表。

### 6.5 上下文治理与运行期缓存

- **工具结果裁剪**（P1）：保留最近 N=6 轮完整工具结果；更早的工具结果替换为头尾摘要（前 500 + 后 300 字符 + 原始长度/行数标记），显著降低长任务 token；原始内容仍在 DB，需要时可重新读取。
- **压缩策略改进**：`render_context_transcript` 当前按时间顺序截断尾部；改为保留最近 2 轮完整 + 更早内容摘要（按消息/工具结果压缩），让摘要包含最新状态；手动压缩入口已有，增加压缩后摘要可查看/编辑（P2）。
- **运行期读取缓存**（P0，内存级、非持久索引）：同一任务/会话内 `file_read`/`grep` 结果按 `(path, mtime, size, range)` 缓存，重复调用直接复用并在结果注明“（缓存）”；文件被写操作/终端命令修改后对应路径缓存失效（或任务内写操作后清空该文件条目）。减少重复模型轮次与 I/O。
- **重复探索抑制**：同一文件重复 full read 时提示已读；“已读文件清单”作为轻量会话状态注入下一轮提示（可选）。

### 6.6 隐私与边界

- 所有记忆、历史、压缩摘要仅存本地；明示哪些内容会注入系统提示。
- 记忆文件不进入 git 跟踪建议（`.openwork/` 默认加入忽略提示但不强制改用户仓库）。
- 明确不做：代码库语义索引、自动向量检索、自动把整个仓库总结成知识库。

### 6.7 分期

- **P0**：运行期读取缓存 + `memory` 工具（user/project 文件 + 摘要注入）+ 目录 `@` 提及 + `session_search`。
- **P1**：旧工具结果裁剪 + 摘要压缩算法改进 + 设置页记忆查看/编辑/清空。
- **P2**：记忆自动建议（用户确认后写入）、摘要编辑、历史会话读取工具。

### 6.8 验收

- 用户说“记住以后回答都用中文要点列表”，新会话自动遵循（USER.md 摘要注入）。
- 跨会话可查到“上周讨论的部署方案”对应消息片段（无向量索引）。
- 长任务（> 20 轮）上下文占用明显下降且模型仍能正确继续工作；重复读取同一文件命中缓存。

---

## 实施顺序与里程碑

| 阶段 | 内容 | 估算 |
|---|---|---|
| M1（开发闭环） | 1.2 `edit`、1.3 文件管理、3.2 权限层与审批记忆、2.2 进程管理、4.4 LLM 重试、4.5 预算、6.5 读取缓存 | ~2–3 周 |
| M2（办公闭环） | 1.4 快照回滚、1.5/5.2 多格式与多模态、5.2 嵌入式运行时就绪、5.4 产物预览、3.3 通知与脱敏 | ~2–3 周 |
| M3（编排升级） | 4.2/4.3 通用子代理与 Todo、4.6 断点续跑与调度、5.5 浏览器自动化、6.2/6.4 记忆与历史检索、6.3 上下文裁剪 | ~3–4 周 |

跨阶段依赖：
- 多模态协议（1.5 / 5.3）是图片读取、扫描件、产物自检的共同前置。
- 权限层（3.2）应早于文件删除、进程启动、浏览器自动化等高风险工具落地。
- 嵌入式运行时（2.3 / 5.2）同时服务开发（node/python 脚本）与办公（Office 生成）。
- 快照与修改统计（1.4）复用已实现的 `task_file_changes` 与前端修改文件面板。

## 风险与对策

| 风险 | 对策 |
|---|---|
| 跨平台进程管理差异（Windows 进程树/PTY） | 复用已验证的 portable-pty；停止时按平台清理进程树；充分单测 |
| 嵌入式 Python 体积与更新 | 先探测宿主运行时；内置作为可选/按需下载；锁定依赖版本 |
| 权限规则过严影响体验 / 过松有风险 | 默认只读 allow、危险 deny、写/终端 ask/auto；审批记忆提供一次性放行；规则配置文件可手工编辑 |
| 上下文注入（记忆/规则）过大 | 硬性字符上限 + 摘要注入 + 按需读取 |
| 工具数量膨胀导致模型选错 | 工具描述简明区分场景（glob vs grep、read vs doc_read、web_fetch vs browser），系统提示按任务类型推荐工具路径 |
| 快照/缓存占用磁盘与内存 | 快照保留策略（50 任务/7 天，单文件 2MB）；缓存仅内存且任务级失效 |

