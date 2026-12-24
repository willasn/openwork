import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Loader2, RefreshCw, Wallet } from "lucide-react";
import type { ModelProvider, ProviderBalance } from "../lib/types";
import { cn } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

const BALANCE_VENDORS = [
  { domain: "deepseek.com", label: "DeepSeek" },
  { domain: "moonshot.cn", label: "Kimi" },
  { domain: "moonshot.ai", label: "Kimi" },
  { domain: "siliconflow.cn", label: "硅基流动" },
  { domain: "siliconflow.com", label: "硅基流动" },
  { domain: "stepfun.com", label: "阶跃星辰" },
  { domain: "stepfun.ai", label: "阶跃星辰" },
  { domain: "openrouter.ai", label: "OpenRouter" },
];

function vendorLabel(baseUrl: string): string | null {
  try {
    const url = new URL(baseUrl);
    const host = url.hostname.toLowerCase();
    if (
      (host === "opencode.ai" || host.endsWith(".opencode.ai")) &&
      url.pathname.toLowerCase().includes("/inference/go")
    ) {
      return "OpenCode Go";
    }
    return (
      BALANCE_VENDORS.find(
        (vendor) => host === vendor.domain || host.endsWith(`.${vendor.domain}`),
      )?.label ?? null
    );
  } catch {
    return null;
  }
}

function hostLabel(baseUrl: string): string {
  try {
    return new URL(baseUrl).hostname;
  } catch {
    return "模型服务";
  }
}

function labelFor(provider: ModelProvider | null, result?: ProviderBalance): string {
  if (result?.label) return result.label;
  if (!provider) return "";
  const vendor = vendorLabel(provider.baseUrl);
  if (vendor) return vendor;
  const name = provider.name.trim();
  if (!name || name === "自定义模型") return hostLabel(provider.baseUrl);
  return name;
}

function formatAmount(amount: number, currency?: string | null): string {
  const code = (currency ?? "").trim().toUpperCase();
  if (code === "%") return `${Math.round(amount)}%`;
  const value = amount.toLocaleString("zh-CN", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  if (code === "USD") return `$${value}`;
  if (code === "CNY") return `¥${value}`;
  if (code === "") return value;
  return `${(currency ?? "").trim()}${value}`;
}

function detailTitle(label: string, result?: ProviderBalance): string {
  if (!result) return label;
  if (result.status === "ok") {
    if (result.unlimited) {
      return [label, "不限额度", result.detail].filter(Boolean).join(" · ");
    }
    const amount =
      result.balance != null ? formatAmount(result.balance, result.currency) : "";
    return [label, amount, result.detail].filter(Boolean).join(" · ");
  }
  if (result.status === "missing_key") return `${label} · 未配置 API Key`;
  if (result.status === "unsupported") return `${label} · 暂不支持余额查询`;
  return `${label} · ${result.error ?? "余额查询失败"}`;
}

function activeAmount(
  provider: ModelProvider | null,
  result: ProviderBalance | undefined,
  loading: boolean,
  loaded: boolean,
): { node: ReactNode; tone: string; numeric: boolean } {
  if (!provider) return { node: "—", tone: "text-faint", numeric: false };
  if (result?.status === "ok") {
    if (result.unlimited) {
      return { node: "不限", tone: "text-ink", numeric: false };
    }
    if (result.balance != null) {
      return {
        node: formatAmount(result.balance, result.currency),
        tone: "text-ink",
        numeric: result.currency !== "%",
      };
    }
    return { node: "—", tone: "text-faint", numeric: false };
  }
  if (result?.status === "missing_key") {
    return { node: "未设 Key", tone: "text-faint", numeric: false };
  }
  if (result?.status === "error") {
    return { node: "查询失败", tone: "text-muted", numeric: false };
  }
  if (result?.status === "unsupported" || (loaded && !loading)) {
    return { node: "—", tone: "text-faint", numeric: false };
  }
  return {
    node: <Loader2 className="size-3.5 animate-spin text-faint" strokeWidth={2} />,
    tone: "text-faint",
    numeric: false,
  };
}

export function BalanceWidget({ collapsed }: { collapsed: boolean }) {
  const modelProviders = useAppStore((state) => state.modelProviders);
  const settings = useAppStore((state) => state.bootstrap?.settings);
  const balances = useAppStore((state) => state.providerBalances);
  const loading = useAppStore((state) => state.providerBalancesLoading);
  const loaded = useAppStore((state) => state.providerBalancesLoaded);
  const refreshProviderBalances = useAppStore((state) => state.refreshProviderBalances);

  const [open, setOpen] = useState(false);
  const [position, setPosition] = useState<{ left: number; bottom: number } | null>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);

  const activeProviderId = useMemo(() => {
    if (settings?.activeProviderId) return settings.activeProviderId;
    const model = settings?.model ?? "";
    return modelProviders.find((provider) => provider.modelIds.includes(model))?.id ??
      modelProviders[0]?.id ??
      null;
  }, [modelProviders, settings?.activeProviderId, settings?.model]);

  const activeProvider =
    modelProviders.find((provider) => provider.id === activeProviderId) ?? null;
  const activeResult = activeProviderId ? balances[activeProviderId] : undefined;
  const activeLabel = labelFor(activeProvider, activeResult);
  const activeTitle = activeProvider
    ? activeResult
      ? detailTitle(activeLabel, activeResult)
      : loaded && !loading
        ? `${activeLabel} · 暂不支持余额查询`
        : `${activeLabel} · 正在查询余额`
    : "";
  const amount = activeAmount(activeProvider, activeResult, loading, loaded);

  useEffect(() => {
    if (modelProviders.length > 0 && !loaded && !loading) {
      void refreshProviderBalances();
    }
  }, [modelProviders.length, loaded, loading, refreshProviderBalances]);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node;
      if (buttonRef.current?.contains(target) || panelRef.current?.contains(target)) return;
      setOpen(false);
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    const close = () => setOpen(false);
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    window.addEventListener("resize", close);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
      window.removeEventListener("resize", close);
    };
  }, [open]);

  if (modelProviders.length === 0) return null;

  const toggle = () => {
    if (open) {
      setOpen(false);
      return;
    }
    const rect = buttonRef.current?.getBoundingClientRect();
    if (!rect) return;
    const width = 252;
    const nextLeft = collapsed ? rect.right + 8 : rect.left;
    const nextBottom = collapsed
      ? window.innerHeight - rect.bottom
      : window.innerHeight - rect.top + 6;
    setPosition({
      left: Math.min(Math.max(8, nextLeft), Math.max(8, window.innerWidth - width - 8)),
      bottom: Math.max(8, nextBottom),
    });
    setOpen(true);
  };

  return (
    <>
      {collapsed ? (
        <button
          ref={buttonRef}
          type="button"
          onClick={toggle}
          aria-label="查看模型余额"
          aria-haspopup="dialog"
          aria-expanded={open}
          title={activeTitle || "模型余额"}
          className={cn(
            "flex size-9 items-center justify-center rounded-xl text-muted transition hover:bg-canvas hover:text-ink",
            open && "bg-canvas text-ink",
          )}
        >
          <Wallet className="size-[18px]" strokeWidth={1.8} />
        </button>
      ) : (
        <button
          ref={buttonRef}
          type="button"
          onClick={toggle}
          aria-label={`模型余额：${activeLabel}`}
          aria-haspopup="dialog"
          aria-expanded={open}
          title={activeTitle}
          className={cn(
            "flex h-7 min-w-0 max-w-full items-center gap-1.5 rounded-lg px-1.5 text-left transition hover:bg-surface/60",
            open && "bg-surface/60",
          )}
        >
          <Wallet className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
          <span className="min-w-0 truncate text-[11.5px] font-medium text-muted">
            {activeLabel}
          </span>
          <span
            className={cn(
              "shrink-0 text-[11.5px] font-semibold tabular-nums",
              amount.numeric && "font-mono",
              amount.tone,
            )}
          >
            {amount.node}
          </span>
        </button>
      )}

      {open && position && (
        <div
          ref={panelRef}
          role="dialog"
          aria-label="模型余额"
          style={{ left: position.left, bottom: position.bottom }}
          className="scroll-thin fixed z-50 max-h-[min(420px,calc(100vh-110px))] w-[252px] overflow-y-auto rounded-2xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(15,23,42,0.55)]"
        >
          <div className="flex items-center justify-between px-2 pb-1 pt-1.5">
            <span className="text-[11px] font-semibold tracking-wide text-faint">
              模型余额
            </span>
            <button
              type="button"
              onClick={() => void refreshProviderBalances()}
              disabled={loading}
              aria-label="刷新余额"
              title="刷新"
              className="flex size-6 items-center justify-center rounded-lg text-faint transition hover:bg-canvas hover:text-ink disabled:opacity-50"
            >
              <RefreshCw
                className={cn("size-3.5", loading && "animate-spin")}
                strokeWidth={1.9}
              />
            </button>
          </div>
          <div className="space-y-0.5">
            {modelProviders.map((provider) => {
              const result = balances[provider.id];
              const label = labelFor(provider, result);
              const active = provider.id === activeProviderId;
              let right: ReactNode;
              let rightTone = "text-muted";
              if (result?.status === "unsupported") {
                right = "—";
                rightTone = "text-faint";
              } else if (result?.status === "ok") {
                if (result.unlimited) {
                  right = "不限";
                  rightTone = "text-ink";
                } else if (result.balance != null) {
                  right = formatAmount(result.balance, result.currency);
                  rightTone = "text-ink";
                } else {
                  right = "—";
                  rightTone = "text-faint";
                }
              } else if (result?.status === "missing_key") {
                right = "未设 Key";
                rightTone = "text-faint";
              } else if (result?.status === "error") {
                right = "查询失败";
                rightTone = "text-danger";
              } else if (loaded && !loading) {
                right = "—";
                rightTone = "text-faint";
              } else {
                right = <Loader2 className="size-3.5 animate-spin text-faint" strokeWidth={2} />;
                rightTone = "text-faint";
              }
              return (
                <div
                  key={provider.id}
                  title={detailTitle(label, result)}
                  className={cn(
                    "flex items-center gap-2 rounded-xl px-2 py-2 text-[12.5px]",
                    active ? "bg-canvas/80 font-semibold text-ink" : "text-ink-soft",
                  )}
                >
                  <span
                    className={cn(
                      "size-1.5 shrink-0 rounded-full",
                      active ? "bg-brand" : "bg-transparent",
                    )}
                  />
                  <span className="min-w-0 flex-1 truncate">{label}</span>
                  <span
                    className={cn(
                      "shrink-0 text-[11.5px] font-medium tabular-nums",
                      rightTone,
                    )}
                  >
                    {right}
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </>
  );
}
