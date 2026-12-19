# OpenWork Desktop

本地优先的 AI 办公 Agent 工作台桌面端（Tauri 2 + React 19 + Rust）。

功能进度、验证记录与后续待办见根目录 [`PROGRESS.md`](../../PROGRESS.md)。

## 开发

```bash
pnpm install
pnpm --filter openwork-desktop tauri dev
```

首次启动后点击左下角「设置」，填写 OpenAI 兼容接口地址、模型名称（以及可选的 API Key），即可开始对话。默认工作区为 `~/Library/Application Support/com.openwork.desktop/workspace`，可在设置中切换。

## 测试与构建

```bash
cargo test --manifest-path src-tauri/Cargo.toml
pnpm build
pnpm tauri build --bundles app
```
