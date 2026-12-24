import { useEffect, useState } from "react";
import { Eye, EyeOff, Loader2, Plus, X } from "lucide-react";
import {
  PROTOCOL_DEFAULT_BASE_URL,
  PROTOCOL_OPTIONS,
  protocolLabel,
} from "../lib/modelConfig";
import type { GenerationProtocol, MediaProvider } from "../lib/types";
import { cn, errorMessage } from "../lib/utils";
import { api } from "../lib/api";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";
import { Select } from "./Select";

type MediaKind = "image" | "video";

const INPUT_CLASS =
  "h-11 w-full rounded-xl border border-line bg-surface text-[13.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8";

function isValidHttpUrl(value: string): boolean {
  try {
    const parsed = new URL(value);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

export function MediaModelDialog({
  kind: initialKind = "image",
  provider,
  onClose,
}: {
  kind?: MediaKind;
  provider?: MediaProvider | null;
  onClose: () => void;
}) {
  const saveMediaProvider = useAppStore((state) => state.saveMediaProvider);
  const isEdit = Boolean(provider);
  const initialProtocol: GenerationProtocol =
    provider?.protocol ?? PROTOCOL_OPTIONS[initialKind][0].value;
  const [kind, setKind] = useState<MediaKind>(provider?.kind ?? initialKind);
  const [protocol, setProtocol] = useState<GenerationProtocol>(initialProtocol);
  const [name, setName] = useState(provider?.name ?? "");
  const [baseUrl, setBaseUrl] = useState(
    provider?.baseUrl ?? PROTOCOL_DEFAULT_BASE_URL[initialProtocol],
  );
  const [apiKey, setApiKey] = useState("");
  const [showKey, setShowKey] = useState(false);
  const [modelIds, setModelIds] = useState<string[]>(provider?.modelIds ?? []);
  const [modelNames] = useState<Record<string, string>>(provider?.modelNames ?? {});
  const [modelInput, setModelInput] = useState("");
  const [formError, setFormError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const kindLabel = kind === "image" ? "生图" : "生视频";
  const modelLabel = `${kindLabel}模型`;

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !saving) onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose, saving]);

  const syncBaseUrl = (previousProtocol: GenerationProtocol, nextProtocol: GenerationProtocol) => {
    setBaseUrl((current) => {
      const trimmed = current.trim();
      if (trimmed === "" || trimmed === PROTOCOL_DEFAULT_BASE_URL[previousProtocol]) {
        return PROTOCOL_DEFAULT_BASE_URL[nextProtocol];
      }
      return current;
    });
  };

  const syncName = (previousLabel: string, nextLabel: string) => {
    setName((current) => {
      const trimmed = current.trim();
      if (trimmed === "" || trimmed === previousLabel) return nextLabel;
      return current;
    });
  };

  const changeProtocol = (next: GenerationProtocol) => {
    if (next === protocol) return;
    setFormError(null);
    syncBaseUrl(protocol, next);
    syncName(protocolLabel(protocol), protocolLabel(next));
    setProtocol(next);
  };

  const changeKind = (next: MediaKind) => {
    if (next === kind) return;
    setFormError(null);
    const options = PROTOCOL_OPTIONS[next];
    const nextProtocol = options.some((item) => item.value === protocol)
      ? protocol
      : options[0].value;
    if (nextProtocol !== protocol) {
      syncBaseUrl(protocol, nextProtocol);
      syncName(protocolLabel(protocol), protocolLabel(nextProtocol));
    }
    setKind(next);
    setProtocol(nextProtocol);
  };

  const addModels = () => {
    const additions = modelInput
      .split(/[\s,，]+/)
      .map((item) => item.trim())
      .filter(Boolean);
    if (additions.length === 0) return;
    setFormError(null);
    setModelIds((prev) => {
      const next = [...prev];
      for (const id of additions) {
        if (!next.includes(id)) next.push(id);
      }
      return next;
    });
    setModelInput("");
  };

  const removeModel = (modelId: string) => {
    setModelIds((prev) => prev.filter((item) => item !== modelId));
  };

  const save = async () => {
    const url = baseUrl.trim();
    if (!url) {
      setFormError("请填写接口地址（Base URL）");
      return;
    }
    if (!isValidHttpUrl(url)) {
      setFormError("Base URL 需要以 http:// 或 https:// 开头");
      return;
    }
    if (modelIds.length === 0) {
      setFormError("请至少添加一个 Model ID");
      return;
    }
    const keptNames: Record<string, string> = {};
    for (const modelId of modelIds) {
      const alias = modelNames[modelId]?.trim();
      if (alias) keptNames[modelId] = alias;
    }
    const finalName = name.trim() || protocolLabel(protocol) || "自定义模型";
    setFormError(null);
    setSaving(true);
    try {
      await api.verifyMediaProvider({
        kind,
        protocol,
        baseUrl: url,
        apiKey: apiKey.trim() || undefined,
        providerId: provider?.id,
      });
      await saveMediaProvider({
        id: provider?.id,
        name: finalName,
        kind,
        protocol,
        baseUrl: url,
        apiKey: apiKey.trim() || undefined,
        modelIds,
        modelNames: keptNames,
      });
      onClose();
    } catch (caught) {
      setFormError(errorMessage(caught));
      setSaving(false);
    }
  };

  return (
    <Modal
      onClose={() => {
        if (!saving) onClose();
      }}
      className="max-w-[560px]"
    >
      <div className="flex max-h-[min(760px,calc(100vh_-_48px))] flex-col overflow-hidden rounded-[24px] border border-line bg-canvas shadow-[0_32px_90px_-36px_rgba(15,23,42,0.6)]">
        <header className="flex shrink-0 items-center justify-between px-5 pb-3 pt-4">
          <h2 className="text-[16px] font-semibold tracking-[-0.01em] text-ink">
            {isEdit ? "编辑生成模型" : "新建生成模型"}
          </h2>
          <button
            type="button"
            onClick={() => {
              if (!saving) onClose();
            }}
            disabled={saving}
            aria-label={isEdit ? "关闭编辑生成模型" : "关闭新建生成模型"}
            className="flex size-8 items-center justify-center rounded-lg text-muted transition hover:bg-surface/70 hover:text-ink disabled:opacity-50"
          >
            <X className="size-4" strokeWidth={1.9} />
          </button>
        </header>

        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-4 pb-4">
          <div className="rounded-[18px] bg-surface p-5 shadow-[0_1px_2px_rgba(15,23,42,0.04)] ring-1 ring-black/[0.04]">
            <div className="space-y-4">
              <div>
                <span className="mb-2 block text-[13px] font-semibold text-ink">生成类型</span>
                <div className="grid grid-cols-2 gap-1.5">
                  {(["image", "video"] as const).map((option) => {
                    const active = kind === option;
                    const label = option === "image" ? "生图" : "生视频";
                    return (
                      <button
                        key={option}
                        type="button"
                        aria-pressed={active}
                        onClick={() => changeKind(option)}
                        className={cn(
                          "h-9 rounded-lg border text-[12.5px] transition",
                          active
                            ? "border-brand/30 bg-brand-soft font-medium text-brand"
                            : "border-line bg-surface text-muted hover:border-line-strong hover:text-ink-soft",
                        )}
                      >
                        {label}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div>
                <span className="mb-2 block text-[13px] font-semibold text-ink">接口协议</span>
                <Select
                  value={protocol}
                  options={PROTOCOL_OPTIONS[kind]}
                  onChange={(value) => changeProtocol(value as GenerationProtocol)}
                  ariaLabel={`${modelLabel}接口协议`}
                />
              </div>

              <div>
                <label
                  htmlFor="media-model-base-url"
                  className="mb-2 block text-[13px] font-semibold text-ink"
                >
                  接口地址（Base URL）
                </label>
                <input
                  id="media-model-base-url"
                  value={baseUrl}
                  onChange={(event) => setBaseUrl(event.target.value)}
                  placeholder={PROTOCOL_DEFAULT_BASE_URL[protocol]}
                  spellCheck={false}
                  autoCapitalize="off"
                  className={`${INPUT_CLASS} px-3.5 font-mono text-[12.5px]`}
                />
              </div>

              <div>
                <label
                  htmlFor="media-model-name"
                  className="mb-2 block text-[13px] font-semibold text-ink"
                >
                  名称
                </label>
                <input
                  id="media-model-name"
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  placeholder={protocolLabel(protocol)}
                  spellCheck={false}
                  className={`${INPUT_CLASS} px-3.5 text-[13px]`}
                />
              </div>

              <div>
                <label
                  htmlFor="media-model-api-key"
                  className="mb-2 block text-[13px] font-semibold text-ink"
                >
                  API Key
                </label>
                <div className="relative">
                  <input
                    id="media-model-api-key"
                    type={showKey ? "text" : "password"}
                    value={apiKey}
                    onChange={(event) => setApiKey(event.target.value)}
                    autoComplete="off"
                    spellCheck={false}
                    placeholder={
                      isEdit && provider?.hasApiKey ? "留空则保留现有 API Key" : "请输入 API Key"
                    }
                    className={`${INPUT_CLASS} px-3.5 pr-11 font-mono text-[12.5px] placeholder:font-sans`}
                  />
                  <button
                    type="button"
                    onClick={() => setShowKey((prev) => !prev)}
                    aria-label={showKey ? "隐藏 API Key" : "显示 API Key"}
                    className="absolute right-2.5 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
                  >
                    {showKey ? (
                      <EyeOff className="size-4" strokeWidth={1.8} />
                    ) : (
                      <Eye className="size-4" strokeWidth={1.8} />
                    )}
                  </button>
                </div>
                <p className="mt-1.5 text-[11.5px] leading-[1.6] text-muted">
                  API Key 仅保存在本机；本地服务可留空。
                </p>
              </div>

              <div>
                <label
                  htmlFor="media-model-ids"
                  className="mb-2 block text-[13px] font-semibold text-ink"
                >
                  Model ID
                </label>
                <div className="flex items-center gap-1.5">
                  <input
                    id="media-model-ids"
                    value={modelInput}
                    onChange={(event) => setModelInput(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        addModels();
                      }
                    }}
                    placeholder="输入 Model ID 后回车添加"
                    spellCheck={false}
                    autoCapitalize="off"
                    className={`${INPUT_CLASS} min-w-0 flex-1 px-3.5 font-mono text-[12.5px]`}
                  />
                  <button
                    type="button"
                    onClick={addModels}
                    disabled={modelInput.trim().length === 0}
                    aria-label="添加 Model ID"
                    className="flex h-11 shrink-0 items-center gap-1 rounded-xl border border-line bg-surface px-3 text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-50"
                  >
                    <Plus className="size-3.5" strokeWidth={2} />
                    添加
                  </button>
                </div>
                {modelIds.length > 0 && (
                  <div className="mt-2 flex flex-wrap gap-1.5">
                    {modelIds.map((modelId) => (
                      <span
                        key={modelId}
                        className="inline-flex items-center gap-1 rounded-lg border border-line bg-panel px-2 py-1 font-mono text-[11.5px] text-ink-soft"
                      >
                        {modelId}
                        <button
                          type="button"
                          onClick={() => removeModel(modelId)}
                          aria-label={`移除 ${modelId}`}
                          className="rounded text-muted transition hover:text-danger"
                        >
                          <X className="size-3" strokeWidth={2} />
                        </button>
                      </span>
                    ))}
                  </div>
                )}
              </div>
            </div>

            {formError && (
              <div className="mt-3 rounded-xl border border-danger/20 bg-danger-soft/60 px-3 py-2 text-[12px] leading-[1.6] text-danger">
                {formError}
              </div>
            )}
          </div>
        </div>

        <footer className="flex shrink-0 items-center justify-end gap-2 px-5 pb-4 pt-1">
          <button
            type="button"
            onClick={() => {
              if (!saving) onClose();
            }}
            disabled={saving}
            className="h-9 rounded-xl px-3.5 text-[12.5px] font-medium text-muted transition hover:bg-surface hover:text-ink disabled:opacity-50"
          >
            取消
          </button>
          <button
            type="button"
            onClick={() => void save()}
            disabled={saving}
            className="inline-flex h-9 items-center gap-1.5 rounded-xl bg-brand px-4 text-[12.5px] font-semibold text-white transition hover:brightness-95 disabled:opacity-60"
          >
            {saving && <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />}
            保存
          </button>
        </footer>
      </div>
    </Modal>
  );
}
