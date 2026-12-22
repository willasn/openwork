import { useMemo, useState } from "react";
import { Loader2, X } from "lucide-react";
import { api } from "../lib/api";
import type { McpServerInput, McpServerView } from "../lib/types";
import { errorMessage } from "../lib/utils";
import { Modal } from "./Modal";

interface ParsedServer {
  name: string;
  input: McpServerInput;
}

function toStringMap(value: unknown): Record<string, string> {
  if (!value || typeof value !== "object" || Array.isArray(value)) return {};
  const out: Record<string, string> = {};
  for (const [key, item] of Object.entries(value as Record<string, unknown>)) {
    if (item === undefined || item === null) continue;
    out[key] = typeof item === "string" ? item : String(item);
  }
  return out;
}

function parseServer(name: string, value: unknown): ParsedServer {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("配置需要是对象");
  }
  const config = value as Record<string, unknown>;
  const trimmedName = name.trim();
  if (!trimmedName) throw new Error("缺少服务名称");
  const rawType = String(config.type ?? config.transport ?? "")
    .trim()
    .toLowerCase();
  const url = typeof config.url === "string" ? config.url.trim() : "";
  const command = typeof config.command === "string" ? config.command.trim() : "";
  let transport: "stdio" | "http";
  if (
    rawType === "http" ||
    rawType === "streamable-http" ||
    rawType === "streamablehttp" ||
    rawType === "streamable_http"
  ) {
    transport = "http";
  } else if (rawType === "sse") {
    throw new Error("暂不支持 SSE 传输，请改用 Streamable HTTP 地址");
  } else if (rawType === "stdio" || (!rawType && command)) {
    transport = "stdio";
  } else if (!rawType && url) {
    transport = "http";
  } else {
    throw new Error(rawType ? `不支持的传输类型：${rawType}` : "需要提供 command 或 url");
  }
  const args = Array.isArray(config.args) ? config.args.map((item) => String(item)) : [];
  const input: McpServerInput = {
    name: trimmedName,
    transport,
    command: transport === "stdio" ? command : "",
    args: transport === "stdio" ? args : [],
    env: transport === "stdio" ? toStringMap(config.env) : {},
    url: transport === "http" ? url : "",
    headers: transport === "http" ? toStringMap(config.headers) : {},
    enabled: true,
    approvalPolicy: "ask",
    disabledTools: [],
  };
  return { name: trimmedName, input };
}

function parseImport(raw: string): { servers: ParsedServer[]; errors: string[] } {
  if (!raw.trim()) return { servers: [], errors: [] };
  let data: unknown;
  try {
    data = JSON.parse(raw);
  } catch {
    return { servers: [], errors: ["JSON 格式不正确"] };
  }
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return { servers: [], errors: ["JSON 顶层需要是对象"] };
  }
  const root = data as Record<string, unknown>;
  const serversMap =
    root.mcpServers && typeof root.mcpServers === "object" && !Array.isArray(root.mcpServers)
      ? (root.mcpServers as Record<string, unknown>)
      : "url" in root || "command" in root
        ? {
            [typeof root.name === "string" && root.name.trim() ? root.name.trim() : "mcp"]: root,
          }
        : null;
  if (!serversMap) {
    return { servers: [], errors: ["未找到 mcpServers 配置"] };
  }
  const servers: ParsedServer[] = [];
  const errors: string[] = [];
  for (const [name, value] of Object.entries(serversMap)) {
    try {
      servers.push(parseServer(name, value));
    } catch (caught) {
      errors.push(`${name || "未命名"}：${errorMessage(caught)}`);
    }
  }
  return { servers, errors };
}

export function McpImportDialog({
  onClose,
  onImported,
}: {
  onClose: () => void;
  onImported: (views: McpServerView[]) => void;
}) {
  const [text, setText] = useState("");
  const [importing, setImporting] = useState(false);
  const [failures, setFailures] = useState<string[]>([]);
  const parsed = useMemo(() => parseImport(text), [text]);

  const handleImport = async () => {
    if (parsed.servers.length === 0) return;
    setFailures([]);
    setImporting(true);
    const views: McpServerView[] = [];
    const errors: string[] = [];
    for (const server of parsed.servers) {
      try {
        views.push(await api.saveMcpServer(server.input));
      } catch (caught) {
        errors.push(`${server.name}：${errorMessage(caught)}`);
      }
    }
    setImporting(false);
    if (errors.length > 0) {
      setFailures(errors);
      if (views.length > 0) onImported(views);
      return;
    }
    onImported(views);
  };

  const totalErrors = [...parsed.errors, ...failures];

  return (
    <Modal
      onClose={() => {
        if (!importing) onClose();
      }}
      className="max-w-[560px]"
    >
      <div className="flex max-h-[min(760px,calc(100vh_-_48px))] flex-col overflow-hidden rounded-[24px] border border-line bg-canvas shadow-[0_32px_90px_-36px_rgba(15,23,42,0.6)]">
        <header className="flex shrink-0 items-center justify-between px-5 pb-3 pt-4">
          <h2 className="text-[16px] font-semibold tracking-[-0.01em] text-ink">
            导入 MCP 配置
          </h2>
          <button
            type="button"
            onClick={onClose}
            disabled={importing}
            aria-label="关闭"
            className="rounded-lg p-1.5 text-faint transition hover:bg-surface/70 hover:text-ink disabled:opacity-60"
          >
            <X className="size-4" strokeWidth={1.9} />
          </button>
        </header>

        <div className="scroll-thin min-h-0 flex-1 space-y-3 overflow-y-auto px-5 pb-3">
          <textarea
            value={text}
            onChange={(event) => setText(event.target.value)}
            rows={9}
            aria-label="MCP 配置 JSON"
            placeholder={'{\n  "mcpServers": {\n    "filesystem": {\n      "command": "npx",\n      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path"]\n    }\n  }\n}'}
            className="scroll-thin w-full resize-y rounded-xl border border-line bg-surface px-3 py-2.5 font-mono text-[11.5px] leading-[1.6] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
          />
          {parsed.servers.length > 0 && (
            <div className="space-y-1.5">
              {parsed.servers.map((server) => (
                <div
                  key={server.name}
                  className="flex items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 py-2"
                >
                  <span className="min-w-0 truncate text-[12.5px] font-medium text-ink">
                    {server.name}
                  </span>
                  <span className="shrink-0 rounded-full bg-canvas px-2 py-0.5 text-[10.5px] font-medium text-muted">
                    {server.input.transport === "http" ? "HTTP" : "stdio"}
                  </span>
                </div>
              ))}
            </div>
          )}
          {totalErrors.length > 0 && (
            <div className="space-y-1 rounded-xl bg-danger-soft px-3 py-2 text-[12px] leading-[1.6] text-danger">
              {totalErrors.map((message) => (
                <div key={message}>{message}</div>
              ))}
            </div>
          )}
        </div>

        <footer className="flex shrink-0 items-center justify-end gap-2 border-t border-line px-5 py-3.5">
          <button
            type="button"
            onClick={onClose}
            disabled={importing}
            className="rounded-xl border border-line bg-surface px-4 py-2 text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-60"
          >
            取消
          </button>
          <button
            type="button"
            disabled={importing || parsed.servers.length === 0}
            onClick={() => void handleImport()}
            className="inline-flex items-center gap-1.5 rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white shadow-[0_8px_20px_-10px_rgba(63,109,246,0.8)] transition hover:bg-brand-strong disabled:opacity-60"
          >
            {importing && <Loader2 className="size-3.5 animate-spin" strokeWidth={2.2} />}
            {parsed.servers.length > 0 ? `导入 ${parsed.servers.length} 个服务` : "导入"}
          </button>
        </footer>
      </div>
    </Modal>
  );
}
