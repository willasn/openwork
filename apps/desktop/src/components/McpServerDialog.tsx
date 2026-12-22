import { useState } from "react";
import { Loader2, Plug, X } from "lucide-react";
import { api } from "../lib/api";
import type { McpServerInput, McpServerView } from "../lib/types";
import { errorMessage } from "../lib/utils";
import { Modal } from "./Modal";

const INPUT_CLASS =
  "w-full rounded-xl border border-line bg-surface px-3 py-2.5 text-[12.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8";

function parseLines(text: string): string[] {
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
}

function parseMap(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const index = trimmed.indexOf("=");
    if (index <= 0) continue;
    out[trimmed.slice(0, index).trim()] = trimmed.slice(index + 1).trim();
  }
  return out;
}

function formatMap(map: Record<string, string>): string {
  return Object.entries(map)
    .map(([key, value]) => `${key}=${value}`)
    .join("\n");
}

export function McpServerDialog({
  server,
  onClose,
  onSaved,
}: {
  server?: McpServerView;
  onClose: () => void;
  onSaved: (view: McpServerView) => void;
}) {
  const isEdit = Boolean(server);
  const [name, setName] = useState(server?.name ?? "");
  const [transport, setTransport] = useState(server?.transport === "http" ? "http" : "stdio");
  const [command, setCommand] = useState(server?.command ?? "");
  const [argsText, setArgsText] = useState((server?.args ?? []).join("\n"));
  const [envText, setEnvText] = useState(server ? formatMap(server.env ?? {}) : "");
  const [url, setUrl] = useState(server?.url ?? "");
  const [headersText, setHeadersText] = useState(
    server ? formatMap(server.headers ?? {}) : "",
  );
  const [approvalPolicy, setApprovalPolicy] = useState(
    server?.approvalPolicy === "auto" ? "auto" : "ask",
  );
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<{ ok: boolean; text: string } | null>(null);
  const [error, setError] = useState<string | null>(null);

  const buildInput = (): McpServerInput => ({
    id: server?.id,
    name: name.trim(),
    transport,
    command: command.trim(),
    args: parseLines(argsText),
    env: parseMap(envText),
    url: url.trim(),
    headers: parseMap(headersText),
    enabled: server?.enabled ?? true,
    approvalPolicy,
    disabledTools: server?.disabledTools ?? [],
  });

  const handleTest = async () => {
    setError(null);
    setTestResult(null);
    setTesting(true);
    try {
      const tools = await api.testMcpServer(buildInput());
      setTestResult({
        ok: true,
        text: tools.length > 0 ? `连接成功，发现 ${tools.length} 个工具` : "连接成功，但没有可用工具",
      });
    } catch (caught) {
      setTestResult({ ok: false, text: errorMessage(caught) });
    } finally {
      setTesting(false);
    }
  };

  const handleSave = async () => {
    setError(null);
    setSaving(true);
    try {
      const view = await api.saveMcpServer(buildInput());
      onSaved(view);
    } catch (caught) {
      setError(errorMessage(caught));
      setSaving(false);
    }
  };

  return (
    <Modal
      onClose={() => {
        if (!saving && !testing) onClose();
      }}
      className="max-w-[560px]"
    >
      <div className="flex max-h-[min(760px,calc(100vh_-_48px))] flex-col overflow-hidden rounded-[24px] border border-line bg-canvas shadow-[0_32px_90px_-36px_rgba(15,23,42,0.6)]">
        <header className="flex shrink-0 items-center justify-between px-5 pb-3 pt-4">
          <div className="flex items-center gap-2">
            <Plug className="size-4 text-brand" strokeWidth={1.9} />
            <h2 className="text-[16px] font-semibold tracking-[-0.01em] text-ink">
              {isEdit ? "编辑 MCP 服务" : "添加 MCP 服务"}
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            disabled={saving}
            aria-label="关闭"
            className="rounded-lg p-1.5 text-faint transition hover:bg-surface/70 hover:text-ink disabled:opacity-60"
          >
            <X className="size-4" strokeWidth={1.9} />
          </button>
        </header>

        <div className="scroll-thin min-h-0 flex-1 space-y-3.5 overflow-y-auto px-5 pb-3">
          <label className="block">
            <span className="mb-1.5 block text-[11.5px] font-medium text-ink-soft">名称</span>
            <input
              value={name}
              onChange={(event) => setName(event.target.value)}
              placeholder="例如 文件系统"
              className={INPUT_CLASS}
            />
          </label>

          <div className="grid grid-cols-2 gap-3">
            <label className="block">
              <span className="mb-1.5 block text-[11.5px] font-medium text-ink-soft">传输方式</span>
              <select
                value={transport}
                onChange={(event) => setTransport(event.target.value)}
                className={INPUT_CLASS}
              >
                <option value="stdio">本地进程（stdio）</option>
                <option value="http">远程地址（Streamable HTTP）</option>
              </select>
            </label>
            <label className="block">
              <span className="mb-1.5 block text-[11.5px] font-medium text-ink-soft">调用审批</span>
              <select
                value={approvalPolicy}
                onChange={(event) => setApprovalPolicy(event.target.value)}
                className={INPUT_CLASS}
              >
                <option value="ask">每次调用前询问</option>
                <option value="auto">自动允许</option>
              </select>
            </label>
          </div>

          {transport === "stdio" ? (
            <>
              <label className="block">
                <span className="mb-1.5 block text-[11.5px] font-medium text-ink-soft">启动命令</span>
                <input
                  value={command}
                  onChange={(event) => setCommand(event.target.value)}
                  placeholder="npx"
                  className={INPUT_CLASS}
                />
              </label>
              <label className="block">
                <span className="mb-1.5 block text-[11.5px] font-medium text-ink-soft">
                  参数（每行一个）
                </span>
                <textarea
                  value={argsText}
                  onChange={(event) => setArgsText(event.target.value)}
                  rows={3}
                  placeholder={"-y\n@modelcontextprotocol/server-filesystem\n/Users/you/Documents"}
                  className={`${INPUT_CLASS} scroll-thin resize-y font-mono text-[11.5px] leading-[1.6]`}
                />
              </label>
              <label className="block">
                <span className="mb-1.5 block text-[11.5px] font-medium text-ink-soft">
                  环境变量（KEY=VALUE，每行一个，可选）
                </span>
                <textarea
                  value={envText}
                  onChange={(event) => setEnvText(event.target.value)}
                  rows={2}
                  placeholder="API_TOKEN=..."
                  className={`${INPUT_CLASS} scroll-thin resize-y font-mono text-[11.5px] leading-[1.6]`}
                />
              </label>
            </>
          ) : (
            <>
              <label className="block">
                <span className="mb-1.5 block text-[11.5px] font-medium text-ink-soft">服务地址</span>
                <input
                  value={url}
                  onChange={(event) => setUrl(event.target.value)}
                  placeholder="https://example.com/mcp"
                  className={INPUT_CLASS}
                />
              </label>
              <label className="block">
                <span className="mb-1.5 block text-[11.5px] font-medium text-ink-soft">
                  请求头（KEY=VALUE，每行一个，可选）
                </span>
                <textarea
                  value={headersText}
                  onChange={(event) => setHeadersText(event.target.value)}
                  rows={2}
                  placeholder="Authorization=Bearer ..."
                  className={`${INPUT_CLASS} scroll-thin resize-y font-mono text-[11.5px] leading-[1.6]`}
                />
              </label>
            </>
          )}

          <p className="text-[11px] leading-[1.6] text-faint">
            命令、环境变量与请求头保存在本机数据库中；外部 MCP 服务由你自己配置并信任。
          </p>

          {testResult && (
            <div
              className={
                testResult.ok
                  ? "rounded-xl bg-brand-soft/60 px-3 py-2 text-[12px] leading-[1.6] text-brand"
                  : "rounded-xl bg-danger-soft px-3 py-2 text-[12px] leading-[1.6] text-danger"
              }
            >
              {testResult.text}
            </div>
          )}
          {error && (
            <div className="rounded-xl bg-danger-soft px-3 py-2 text-[12px] leading-[1.6] text-danger">
              {error}
            </div>
          )}
        </div>

        <footer className="flex shrink-0 items-center justify-between gap-3 border-t border-line px-5 py-3.5">
          <button
            type="button"
            disabled={testing || saving}
            onClick={() => void handleTest()}
            className="inline-flex items-center gap-1.5 rounded-xl border border-line bg-surface px-3.5 py-2 text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-60"
          >
            {testing && <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />}
            测试连接
          </button>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={onClose}
              disabled={saving || testing}
              className="rounded-xl border border-line bg-surface px-4 py-2 text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-60"
            >
              取消
            </button>
            <button
              type="button"
              onClick={() => void handleSave()}
              disabled={saving || testing}
              className="inline-flex items-center gap-1.5 rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white shadow-[0_8px_20px_-10px_rgba(63,109,246,0.8)] transition hover:bg-brand-strong disabled:opacity-60"
            >
              {saving && <Loader2 className="size-3.5 animate-spin" strokeWidth={2.2} />}
              保存
            </button>
          </div>
        </footer>
      </div>
    </Modal>
  );
}
