import { useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Cpu, FolderOpen, KeyRound, Loader2, SlidersHorizontal, X } from "lucide-react";
import { errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";

const INPUT_CLASS =
  "w-full rounded-xl border border-line bg-white px-3.5 py-2.5 text-[13px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8";

function SectionTitle({
  icon,
  title,
  aside,
}: {
  icon: ReactNode;
  title: string;
  aside?: ReactNode;
}) {
  return (
    <div className="mb-3 flex items-center justify-between gap-3">
      <div className="flex items-center gap-2">
        <span className="flex size-6 items-center justify-center rounded-lg bg-brand-soft text-brand">
          {icon}
        </span>
        <h3 className="text-[13px] font-semibold text-ink">{title}</h3>
      </div>
      {aside}
    </div>
  );
}

export function SettingsDialog() {
  const bootstrap = useAppStore((state) => state.bootstrap);
  const closeSettings = useAppStore((state) => state.closeSettings);
  const saveSettings = useAppStore((state) => state.saveSettings);
  const updateWorkspace = useAppStore((state) => state.updateWorkspace);
  const settings = bootstrap?.settings;

  const [baseUrl, setBaseUrl] = useState(settings?.baseUrl ?? "https://api.openai.com/v1");
  const [model, setModel] = useState(settings?.model ?? "");
  const [apiKey, setApiKey] = useState("");
  const [clearApiKey, setClearApiKey] = useState(false);
  const [maxIterations, setMaxIterations] = useState(String(settings?.maxIterations ?? 12));
  const [workspace, setWorkspace] = useState(bootstrap?.workspace ?? "");
  const [workspaceBusy, setWorkspaceBusy] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const hasSavedKey = (settings?.hasApiKey ?? false) && !clearApiKey;

  const pickWorkspace = async () => {
    setError(null);
    setWorkspaceBusy(true);
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: "选择工作区文件夹",
        defaultPath: workspace || undefined,
      });
      if (typeof selected === "string" && selected) {
        const saved = await updateWorkspace(selected);
        setWorkspace(saved);
      }
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setWorkspaceBusy(false);
    }
  };

  const handleSubmit = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError(null);
    const url = baseUrl.trim();
    const modelName = model.trim();
    if (!url) {
      setError("请填写接口地址（Base URL）");
      return;
    }
    if (!modelName) {
      setError("请填写模型名称");
      return;
    }
    const iterations = Number(maxIterations);
    if (!Number.isFinite(iterations) || iterations < 1 || iterations > 30) {
      setError("工具轮次需要是 1–30 之间的整数");
      return;
    }
    setSaving(true);
    try {
      await saveSettings({
        baseUrl: url,
        model: modelName,
        apiKey: apiKey.trim() ? apiKey.trim() : undefined,
        clearApiKey,
        maxIterations: Math.floor(iterations),
      });
    } catch (caught) {
      setError(errorMessage(caught));
      setSaving(false);
    }
  };

  return (
    <Modal onClose={closeSettings} dismissable={!saving} className="max-w-[640px]">
      <form
        onSubmit={(event) => void handleSubmit(event)}
        className="flex max-h-[calc(100vh-48px)] flex-col overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_32px_90px_-36px_rgba(20,18,14,0.6)]"
      >
        <div className="flex shrink-0 items-start justify-between gap-4 border-b border-line px-6 py-5">
          <div>
            <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-ink">设置</h2>
            <p className="mt-1 text-[12px] leading-[1.6] text-muted">
              配置模型接口、工作区与运行参数。所有内容仅保存在这台电脑上。
            </p>
          </div>
          <button
            type="button"
            onClick={closeSettings}
            disabled={saving}
            aria-label="关闭设置"
            className="flex size-8 shrink-0 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-50"
          >
            <X className="size-4" strokeWidth={1.9} />
          </button>
        </div>

        <div className="scroll-thin min-h-0 flex-1 space-y-6 overflow-y-auto px-6 py-5">
          <section>
            <SectionTitle
              icon={<Cpu className="size-3.5" strokeWidth={1.9} />}
              title="模型服务"
              aside={
                <span className="rounded-full bg-canvas px-2 py-0.5 text-[10.5px] font-medium text-muted">
                  OpenAI 兼容接口
                </span>
              }
            />
            <div className="space-y-4">
              <label className="block">
                <span className="mb-1.5 block text-[12.5px] font-medium text-ink-soft">
                  接口地址（Base URL）
                </span>
                <input
                  value={baseUrl}
                  onChange={(event) => setBaseUrl(event.target.value)}
                  placeholder="https://api.openai.com/v1"
                  spellCheck={false}
                  autoCapitalize="off"
                  className={`${INPUT_CLASS} font-mono text-[12.5px]`}
                />
                <p className="mt-1.5 text-[11.5px] leading-[1.6] text-muted">
                  支持 OpenAI、DeepSeek、通义千问、Ollama、vLLM 等提供 /chat/completions
                  的兼容服务。
                </p>
              </label>

              <div className="grid grid-cols-[1.1fr_1fr] gap-3.5">
                <label className="block">
                  <span className="mb-1.5 block text-[12.5px] font-medium text-ink-soft">
                    模型名称
                  </span>
                  <input
                    value={model}
                    onChange={(event) => setModel(event.target.value)}
                    placeholder="例如 gpt-4o-mini / deepseek-chat"
                    spellCheck={false}
                    autoCapitalize="off"
                    className={`${INPUT_CLASS} font-mono text-[12.5px]`}
                  />
                </label>

                <label className="block">
                  <span className="mb-1.5 flex items-center justify-between gap-2 text-[12.5px] font-medium text-ink-soft">
                    API Key
                    {hasSavedKey ? (
                      <button
                        type="button"
                        onClick={() => {
                          setClearApiKey(true);
                          setApiKey("");
                        }}
                        className="text-[11px] font-medium text-muted underline underline-offset-2 transition hover:text-danger"
                      >
                        移除已保存的 Key
                      </button>
                    ) : (
                      <span className="text-[10.5px] font-normal text-faint">可选</span>
                    )}
                  </span>
                  <div className="relative">
                    <KeyRound className="pointer-events-none absolute left-3 top-1/2 size-3.5 -translate-y-1/2 text-faint" />
                    <input
                      type="password"
                      value={apiKey}
                      onChange={(event) => {
                        setApiKey(event.target.value);
                        if (event.target.value) setClearApiKey(false);
                      }}
                      autoComplete="off"
                      spellCheck={false}
                      placeholder={
                        clearApiKey
                          ? "保存后移除已保存的 Key"
                          : hasSavedKey
                            ? `已保存 ${settings?.apiKeyHint ?? ""}，留空不改`
                            : "sk-…（本地模型可留空）"
                      }
                      className={`${INPUT_CLASS} pl-9 font-mono text-[12.5px] placeholder:font-sans`}
                    />
                  </div>
                </label>
              </div>
              <p className="-mt-1.5 text-[11.5px] leading-[1.6] text-muted">
                API Key 仅以明文保存在本机应用数据库，不会上传到其他服务；模型请求会直接发往上面的接口地址。
              </p>
            </div>
          </section>

          <section className="border-t border-line/80 pt-5">
            <SectionTitle
              icon={<FolderOpen className="size-3.5" strokeWidth={1.9} />}
              title="工作区"
            />
            <div className="flex items-start gap-2.5 rounded-xl border border-line bg-panel/70 p-3">
              <FolderOpen className="mt-0.5 size-4 shrink-0 text-brand" strokeWidth={1.8} />
              <div className="min-w-0 flex-1">
                <div className="break-all font-mono text-[11.5px] leading-[1.6] text-ink-soft">
                  {workspace || "未选择"}
                </div>
                <p className="mt-1 text-[11px] leading-[1.55] text-muted">
                  Agent 的文件读写被限制在这个目录内；终端命令也默认在这里执行。选择后立即生效。
                </p>
              </div>
              <button
                type="button"
                onClick={() => void pickWorkspace()}
                disabled={workspaceBusy}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-line bg-white px-2.5 py-1.5 text-[11.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-60"
              >
                {workspaceBusy ? (
                  <Loader2 className="size-3 animate-spin" strokeWidth={2} />
                ) : (
                  <FolderOpen className="size-3" strokeWidth={1.9} />
                )}
                选择文件夹…
              </button>
            </div>
          </section>

          <section className="border-t border-line/80 pt-5">
            <SectionTitle
              icon={<SlidersHorizontal className="size-3.5" strokeWidth={1.9} />}
              title="运行与内置工具"
              aside={
                <span className="text-[10.5px] text-faint">
                  {bootstrap?.tools.length ?? 0} 个工具 · 进程内 MCP
                </span>
              }
            />
            <label className="flex items-center justify-between gap-4 rounded-xl border border-line bg-white px-3.5 py-3">
              <span>
                <span className="block text-[12.5px] font-medium text-ink-soft">
                  单次任务最多工具轮次
                </span>
                <span className="mt-0.5 block text-[11px] leading-[1.55] text-muted">
                  达到上限后任务会暂停，发送「继续」即可接着完成。
                </span>
              </span>
              <input
                type="number"
                min={1}
                max={30}
                value={maxIterations}
                onChange={(event) => setMaxIterations(event.target.value)}
                className="w-20 shrink-0 rounded-lg border border-line bg-white px-2.5 py-1.5 text-center text-[12.5px] text-ink outline-none focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
              />
            </label>

            <div className="scroll-thin mt-2.5 max-h-[176px] space-y-2 overflow-y-auto pr-1">
              {(bootstrap?.tools ?? []).map((tool) => (
                <div
                  key={tool.name}
                  className="flex items-start gap-2.5 rounded-xl border border-line/70 bg-panel/70 px-3 py-2.5"
                >
                  <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-brand/70" />
                  <div className="min-w-0">
                    <div className="font-mono text-[11.5px] font-semibold text-ink">
                      {tool.name}
                    </div>
                    <div className="mt-0.5 text-[11px] leading-[1.6] text-muted">
                      {tool.description}
                    </div>
                  </div>
                </div>
              ))}
            </div>
          </section>
        </div>

        <div className="flex shrink-0 items-center justify-between gap-3 border-t border-line bg-panel/60 px-6 py-4">
          <div className="min-w-0 flex-1 text-[12px] leading-[1.5] text-danger">{error ?? ""}</div>
          <div className="flex shrink-0 gap-2">
            <button
              type="button"
              onClick={closeSettings}
              disabled={saving}
              className="rounded-xl border border-line bg-white px-4 py-2 text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-60"
            >
              取消
            </button>
            <button
              type="submit"
              disabled={saving}
              className="inline-flex items-center gap-1.5 rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white shadow-[0_8px_20px_-10px_rgba(27,92,75,0.8)] transition hover:bg-brand-strong disabled:opacity-60"
            >
              {saving && <Loader2 className="size-3.5 animate-spin" strokeWidth={2.2} />}
              保存设置
            </button>
          </div>
        </div>
      </form>
    </Modal>
  );
}
