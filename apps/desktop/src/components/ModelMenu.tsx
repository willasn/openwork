import { useEffect, useMemo, useRef, useState, type MouseEvent as ReactMouseEvent } from "react";
import { Check, HelpCircle, Settings, Zap } from "lucide-react";
import { THINKING_EFFORT_OPTIONS, modelDisplayName, resolveModelConfig } from "../lib/modelConfig";
import type { Bot, Session, ThinkingEffort } from "../lib/types";
import { cn } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

const API_TYPE_LABELS: Record<string, string> = {
  chat_completions: "OpenAI Compatible",
  responses: "OpenAI Responses",
  anthropic_messages: "Anthropic Messages",
};

interface ModelMenuProps {
  modelName: string;
  onOpenSettings: () => void;
  session?: Session | null;
  bot?: Bot | null;
}

export function ModelMenu({ modelName, onOpenSettings, session, bot }: ModelMenuProps) {
  const modelProviders = useAppStore((state) => state.modelProviders);
  const loadModelProviders = useAppStore((state) => state.loadModelProviders);
  const setActiveModel = useAppStore((state) => state.setActiveModel);
  const setSessionModel = useAppStore((state) => state.setSessionModel);
  const setModelThinkingEffort = useAppStore((state) => state.setModelThinkingEffort);
  const settings = useAppStore((state) => state.bootstrap?.settings);
  const botMode = Boolean(bot && session?.botId);

  const [open, setOpen] = useState(false);
  const [hoveredKey, setHoveredKey] = useState<string | null>(null);
  const [detailTop, setDetailTop] = useState(0);
  const rootRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const rowRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  const hoverTimer = useRef<number | null>(null);

  const entries = useMemo(() => {
    if (botMode && bot) {
      return bot.models.flatMap((ref) => {
        const provider = modelProviders.find((item) => item.id === ref.providerId);
        if (!provider || !provider.modelIds.includes(ref.modelId)) return [];
        const config = resolveModelConfig(provider.modelConfigs[ref.modelId], provider.baseUrl);
        if (config.kind !== "chat") return [];
        return [
          {
            key: `${provider.id}:${ref.modelId}`,
            provider,
            modelId: ref.modelId,
            displayName: modelDisplayName(provider, ref.modelId),
            config,
          },
        ];
      });
    }
    return modelProviders.flatMap((provider) =>
      provider.modelIds
        .map((modelId) => ({
          key: `${provider.id}:${modelId}`,
          provider,
          modelId,
          displayName: modelDisplayName(provider, modelId),
          config: resolveModelConfig(provider.modelConfigs[modelId], provider.baseUrl),
        }))
        .filter((entry) => entry.config.kind === "chat"),
    );
  }, [botMode, bot, modelProviders]);

  const sessionRef =
    session?.modelProviderId && session?.modelId
      ? { providerId: session.modelProviderId, modelId: session.modelId }
      : null;
  const boundSessionRef =
    sessionRef &&
    bot?.models.some(
      (model) =>
        model.providerId === sessionRef.providerId && model.modelId === sessionRef.modelId,
    )
      ? sessionRef
      : null;
  const selectedRef = botMode ? (boundSessionRef ?? bot?.defaultModel ?? null) : null;

  const isActive = (providerId: string, modelId: string) =>
    botMode
      ? selectedRef?.providerId === providerId && selectedRef?.modelId === modelId
      : settings?.activeProviderId === providerId && settings?.model === modelId;

  useEffect(() => {
    if (!open) return;
    void loadModelProviders();
    const handlePointerDown = (event: globalThis.MouseEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
      if (hoverTimer.current) window.clearTimeout(hoverTimer.current);
      setHoveredKey(null);
    };
  }, [open, loadModelProviders]);

  const cancelHoverClose = () => {
    if (hoverTimer.current) {
      window.clearTimeout(hoverTimer.current);
      hoverTimer.current = null;
    }
  };

  const scheduleHoverClose = () => {
    cancelHoverClose();
    hoverTimer.current = window.setTimeout(() => setHoveredKey(null), 140);
  };

  const positionDetail = (row: HTMLElement) => {
    const list = listRef.current;
    if (!list) return;
    const rowRect = row.getBoundingClientRect();
    const listRect = list.getBoundingClientRect();
    const maxTop = Math.max(0, listRect.height - 190);
    setDetailTop(Math.min(Math.max(rowRect.top - listRect.top - 6, 0), maxTop));
  };

  const hoverRow = (key: string, event: ReactMouseEvent<HTMLButtonElement>) => {
    cancelHoverClose();
    setHoveredKey(key);
    positionDetail(event.currentTarget);
  };

  const hoveredEntry = entries.find((entry) => entry.key === hoveredKey) ?? null;

  const selectModel = (providerId: string, modelId: string) => {
    setOpen(false);
    if (botMode && session) {
      if (!isActive(providerId, modelId)) {
        void setSessionModel(session.id, providerId, modelId);
      }
      return;
    }
    const active =
      settings?.activeProviderId === providerId && settings?.model === modelId;
    if (!active) void setActiveModel(providerId, modelId);
  };

  const selectEffort = (providerId: string, modelId: string, effort: ThinkingEffort) => {
    void setModelThinkingEffort(providerId, modelId, effort);
  };

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={`选择模型：${modelName || "未配置"}`}
        title="选择模型"
        onClick={() => setOpen((value) => !value)}
        className={cn(
          "inline-flex h-[26px] min-w-0 max-w-[240px] items-center gap-1.5 rounded-lg px-2 text-[12px] transition",
          open ? "bg-rail text-ink" : "bg-canvas text-muted hover:text-ink",
        )}
      >
        <Zap className="size-3.5 shrink-0" strokeWidth={1.8} />
        <span className="truncate">{modelName || "未配置"}</span>
      </button>

      {open && (
        <div className="absolute bottom-full right-0 z-30 mb-2">
          <div className="relative" onMouseLeave={scheduleHoverClose}>
            <div className="w-[268px] overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_22px_60px_-24px_rgba(15,23,42,0.55)]">
              <div
                ref={listRef}
                role="listbox"
                aria-label="选择模型"
                onScroll={() => {
                  if (!hoveredKey) return;
                  const row = rowRefs.current[hoveredKey];
                  if (row) positionDetail(row);
                }}
                className="scroll-thin max-h-[300px] overflow-y-auto p-1.5"
              >
                {entries.length === 0 ? (
                  <div className="px-2.5 py-3 text-[12px] text-faint">
                    {botMode ? "机器人未绑定模型" : "还没有可用的模型"}
                  </div>
                ) : (
                  entries.map((entry) => {
                    const active = isActive(entry.provider.id, entry.modelId);
                    const hovered = hoveredKey === entry.key;
                    return (
                      <button
                        key={entry.key}
                        ref={(node) => {
                          rowRefs.current[entry.key] = node;
                        }}
                        type="button"
                        role="option"
                        aria-selected={active}
                        onMouseEnter={(event) => hoverRow(entry.key, event)}
                        onClick={() => selectModel(entry.provider.id, entry.modelId)}
                        className={cn(
                          "flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left text-[13px] transition",
                          hovered
                            ? "bg-canvas text-ink"
                            : active
                              ? "bg-canvas/70 text-ink"
                              : "text-ink-soft hover:bg-canvas/70",
                        )}
                      >
                        <Zap className="size-3.5 shrink-0 text-faint" strokeWidth={1.8} />
                        <span className="min-w-0 flex-1 truncate">{entry.displayName}</span>
                        {active && (
                          <Check className="size-3.5 shrink-0 text-brand" strokeWidth={2.1} />
                        )}
                      </button>
                    );
                  })
                )}
              </div>
              {!botMode && (
                <div className="border-t border-line/70 p-1.5">
                  <button
                    type="button"
                    onClick={() => {
                      setOpen(false);
                      onOpenSettings();
                    }}
                    className="flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left text-[12.5px] text-muted transition hover:bg-canvas hover:text-ink"
                  >
                    <Settings className="size-3.5 shrink-0" strokeWidth={1.8} />
                    模型管理
                  </button>
                </div>
              )}
            </div>

            {hoveredEntry && (
              <div
                role="region"
                aria-label={`${hoveredEntry.displayName} 模型设置`}
                onMouseEnter={cancelHoverClose}
                style={{ top: detailTop }}
                className="absolute right-full mr-2 w-[300px] rounded-2xl border border-line bg-surface p-3.5 shadow-[0_22px_60px_-24px_rgba(15,23,42,0.55)]"
              >
                <div className="min-w-0">
                  <div className="truncate text-[13.5px] font-semibold text-ink">
                    {hoveredEntry.displayName}
                  </div>
                  {hoveredEntry.displayName !== hoveredEntry.modelId && (
                    <div className="mt-0.5 truncate font-mono text-[11px] text-muted">
                      {hoveredEntry.modelId}
                    </div>
                  )}
                  <div className="mt-1.5 truncate text-[11.5px] text-muted">
                    {API_TYPE_LABELS[hoveredEntry.provider.apiType] ??
                      hoveredEntry.provider.apiType}
                  </div>
                </div>

                <div className="my-3 h-px bg-line/80" />

                {hoveredEntry.config.capabilities.includes("thinking") &&
                hoveredEntry.config.thinkingEfforts.length > 0 ? (
                  <div>
                    <div className="flex items-center gap-1 text-[11.5px] text-muted">
                      思考强度
                      <span title="思考强度越高，模型推理越深入，耗时也更长">
                        <HelpCircle className="size-3 text-faint" strokeWidth={1.8} />
                      </span>
                    </div>
                    <div className="mt-1.5 flex items-center justify-between">
                      {hoveredEntry.config.thinkingEfforts.map((effort) => {
                        const option = THINKING_EFFORT_OPTIONS.find(
                          (item) => item.value === effort,
                        );
                        if (!option) return null;
                        const selected = hoveredEntry.config.thinkingEffort === effort;
                        return (
                          <button
                            key={effort}
                            type="button"
                            aria-pressed={selected}
                            aria-label={`${hoveredEntry.displayName} 思考强度 ${option.label}`}
                            onClick={() =>
                              selectEffort(hoveredEntry.provider.id, hoveredEntry.modelId, effort)
                            }
                            className="flex min-w-[30px] flex-col items-center rounded-lg px-1 py-1 transition hover:bg-canvas"
                          >
                            <span
                              className={cn(
                                "text-[12.5px] leading-none transition",
                                selected
                                  ? "font-semibold text-ink"
                                  : "text-muted hover:text-ink",
                              )}
                            >
                              {option.label}
                            </span>
                            <span
                              className={cn(
                                "mt-1.5 size-1 rounded-full",
                                selected ? "bg-ink" : "bg-transparent",
                              )}
                            />
                          </button>
                        );
                      })}
                    </div>
                  </div>
                ) : (
                  <div className="text-[11.5px] text-faint">未启用思考模式</div>
                )}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
