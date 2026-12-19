# 技术栈

AI 办公 Agent 工作台（类 WorkBuddy，非编程 IDE）。约束：多端、占用小、速度极快、轻量；全程 agent 开发；本地优先 + 云中继。
目标：安装包 8–20MB、空闲常驻 30–60MB、冷启动 <200ms、桌面单 Rust 进程。

## 选型

| 层 | 选型 |
|---|---|
| 壳 | Tauri 2（系统 WebView：WKWebView / WebView2 / WebKitGTK）；官方插件管托盘/通知/单实例/自动更新；release 开 LTO/strip |
| 前端 | React 19 + TypeScript + Vite（本地 SPA）+ Tailwind + shadcn/ui；Zustand + Tauri invoke/event；streamdown/react-markdown + Shiki、TanStack Virtual、lucide-react、CodeMirror 6 |
| 内核 | Rust，编进 Tauri 主进程：tokio + rmcp(MCP) + reqwest 流式 OpenAI-compatible 客户端；无 sidecar、无 Chromium、无 Node/Python 进程 |
| 工具 | MCP，内置仅文件读写 / 终端(代码执行) / 浏览器；终端默认审批、限工作区与临时目录、留审计 |
| Office | 不内置：模型写脚本走终端执行，或用户自装外部 MCP |
| 本地存储 | SQLite（rusqlite bundled + FTS5，后续 sqlite-vec）；大文件放文件系统，SQLite 只存路径/元数据；单写连接 + 短事务 |
| 云中继 | Rust axum + tokio 单二进制 + PostgreSQL（sqlx）；单节点不引 Redis |
| 移动端 | PWA + Web Push（遥控/查看/审批）；需要原生再用 Tauri 2 mobile |
| 分发 | 同一份 UI 出桌面 / Web / 手机 PWA |

## 不做

Electron、TS/Python sidecar、Svelte、内置 Office 库、Next.js、Monaco、Redis、redb/sled/LMDB/RocksDB/DuckDB。

## 验收 / 风险

- Phase 0 三端冒烟，重点 Linux WebKitGTK、旧版 Windows WebView2。
- 实测安装包、常驻内存、冷启动、进程数是否达标。

## 落地顺序

1. Phase 0：Tauri + React + Rust 竖切；1 个模型 Provider + 1 个 MCP 文件工具；三端冒烟与性能基线。
2. Phase 1：会话/任务/产物 UI + 文件/终端/审批 + SQLite。
3. Phase 2：云中继 + 手机扫码配对 + 推送。
4. Phase 3：外部 MCP / 定时任务 / Skill。

## 骨架

pnpm workspace：`apps/desktop`、`apps/web`、`services/relay`、`packages/shared`（Rust 内核在 `apps/desktop/src-tauri` 的 workspace crate 中）。
