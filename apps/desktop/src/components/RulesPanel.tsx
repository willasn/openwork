import { useCallback, useEffect, useMemo, useState } from "react";
import {
  BookOpen,
  Brain,
  FilePlus2,
  FolderOpen,
  Loader2,
  Pencil,
  RefreshCw,
  Trash2,
} from "lucide-react";
import { api } from "../lib/api";
import type { MemoryView, RuleView, RulesState } from "../lib/types";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";

const TRIGGER_LABELS: Record<string, string> = {
  always: "始终生效",
  glob: "文件匹配",
  model_decision: "模型决策",
  manual: "手动",
};

const TRIGGER_OPTIONS = [
  { value: "always", label: "始终生效" },
  { value: "glob", label: "指定文件生效" },
  { value: "model_decision", label: "模型决策" },
  { value: "manual", label: "手动引入" },
];

function defaultRuleTemplate(provider: string, trigger: string): string {
  if (provider === "trae" || provider === "codebuddy") {
    switch (trigger) {
      case "glob":
        return "---\nglobs:\n  - src/**\n---\n\n";
      case "model_decision":
        return "---\ndescription: 描述这条规则适用的场景\n---\n\n";
      case "manual":
        return "---\nalwaysApply: false\n---\n\n";
      default:
        return "---\nalwaysApply: true\n---\n\n";
    }
  }
  switch (trigger) {
    case "glob":
      return "---\ntrigger: glob\nglob:\n  - src/**\n---\n\n";
    case "model_decision":
      return "---\ntrigger: model_decision\ndescription: 描述这条规则适用的场景\n---\n\n";
    case "manual":
      return "---\ntrigger: manual\n---\n\n";
    default:
      return "---\ntrigger: always_on\n---\n\n";
  }
}

interface RuleEditorState {
  mode: "create" | "edit";
  ruleId?: string;
  name: string;
  trigger: string;
  content: string;
}

interface MemoryEditorState {
  memory: MemoryView;
  content: string;
}

function Toggle({
  checked,
  label,
  onChange,
}: {
  checked: boolean;
  label: string;
  onChange: () => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={onChange}
      className={cn(
        "relative mt-0.5 h-5 w-9 shrink-0 rounded-full transition",
        checked ? "bg-brand" : "bg-line-strong",
      )}
    >
      <span
        className={cn(
          "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(20,18,14,0.25)] transition",
          checked ? "left-[18px]" : "left-0.5",
        )}
      />
    </button>
  );
}

export function RulesPanel() {
  const bootstrap = useAppStore((state) => state.bootstrap);
  const setManualRules = useAppStore((state) => state.setManualRules);
  const showToast = useAppStore((state) => state.showToast);
  const workspaceId = bootstrap?.activeWorkspaceId ?? null;
  const workspace = bootstrap?.workspaces.find((item) => item.id === workspaceId) ?? null;

  const [rulesState, setRulesState] = useState<RulesState | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [editor, setEditor] = useState<RuleEditorState | null>(null);
  const [memoryEditor, setMemoryEditor] = useState<MemoryEditorState | null>(null);
  const [saving, setSaving] = useState(false);
  const [deletingId, setDeletingId] = useState<string | null>(null);

  const applyState = useCallback(
    (next: RulesState) => {
      setRulesState(next);
      setManualRules(next.manualRules);
      setError(null);
    },
    [setManualRules],
  );

  const load = useCallback(async () => {
    setLoading(true);
    try {
      applyState(await api.getRulesState(workspaceId));
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setLoading(false);
    }
  }, [applyState, workspaceId]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (!editor && !memoryEditor) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      if (saving) return;
      if (editor) setEditor(null);
      if (memoryEditor) setMemoryEditor(null);
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [editor, memoryEditor, saving]);

  const provider = rulesState?.provider ?? "openwork";
  const providerInfo = useMemo(
    () => rulesState?.providers.find((item) => item.id === provider) ?? null,
    [rulesState, provider],
  );
  const detectedLabels = useMemo(() => {
    if (!rulesState) return [];
    return rulesState.providers
      .filter((item) => rulesState.detected.includes(item.id))
      .map((item) => item.label);
  }, [rulesState]);

  const changeProvider = async (next: string) => {
    if (!workspaceId || next === provider) return;
    setLoading(true);
    try {
      applyState(await api.setRuleProvider(workspaceId, next));
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setLoading(false);
    }
  };

  const toggleRule = async (rule: RuleView, enabled: boolean) => {
    try {
      applyState(await api.setRuleEnabled(workspaceId, rule.id, enabled));
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    }
  };

  const removeRule = async (rule: RuleView) => {
    setSaving(true);
    try {
      applyState(await api.deleteRule(workspaceId, rule.id));
      setDeletingId(null);
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setSaving(false);
    }
  };

  const openCreate = () => {
    setEditor({
      mode: "create",
      name: "",
      trigger: "always",
      content: defaultRuleTemplate(provider, "always"),
    });
  };

  const openEdit = (rule: RuleView) => {
    setEditor({
      mode: "edit",
      ruleId: rule.id,
      name: rule.name,
      trigger: rule.trigger,
      content: rule.raw,
    });
  };

  const saveEditor = async () => {
    if (!editor) return;
    if (editor.mode === "create" && !editor.name.trim()) {
      showToast("请输入规则名称", "error");
      return;
    }
    setSaving(true);
    try {
      const next =
        editor.mode === "create"
          ? await api.saveRule(workspaceId, {
              name: editor.name.trim(),
              content: editor.content,
            })
          : await api.saveRule(workspaceId, {
              id: editor.ruleId ?? null,
              content: editor.content,
            });
      applyState(next);
      setEditor(null);
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setSaving(false);
    }
  };

  const toggleMemory = async (memory: MemoryView, enabled: boolean) => {
    try {
      applyState(
        await api.saveMemory(workspaceId, {
          scope: memory.scope === "user" ? "user" : "project",
          rootLabel: memory.rootLabel ?? null,
          enabled,
        }),
      );
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    }
  };

  const saveMemoryEditor = async () => {
    if (!memoryEditor) return;
    setSaving(true);
    try {
      const { memory, content } = memoryEditor;
      applyState(
        await api.saveMemory(workspaceId, {
          scope: memory.scope === "user" ? "user" : "project",
          rootLabel: memory.rootLabel ?? null,
          content,
        }),
      );
      setMemoryEditor(null);
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setSaving(false);
    }
  };

  return (
    <section className="mt-7">
      <div className="mb-2.5 flex items-center justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2">
          <h3 className="text-[13px] font-semibold text-ink">规则与记忆</h3>
          {workspace && (
            <span className="truncate text-[11.5px] text-muted">{workspace.name}</span>
          )}
        </div>
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => void load()}
            aria-label="刷新规则"
            title="刷新"
            className="rounded-lg border border-line bg-surface p-1.5 text-ink-soft transition hover:bg-canvas"
          >
            <RefreshCw
              className={`size-3.5 ${loading ? "animate-spin" : ""}`}
              strokeWidth={1.9}
            />
          </button>
          <button
            type="button"
            onClick={openCreate}
            disabled={!workspaceId}
            className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas disabled:cursor-default disabled:opacity-50"
          >
            <FilePlus2 className="size-3.5" strokeWidth={1.9} />
            新建规则
          </button>
          <button
            type="button"
            onClick={() => {
              api
                .openRulesDir(workspaceId)
                .catch((caught) => showToast(errorMessage(caught), "error"));
            }}
            disabled={!workspaceId}
            className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas disabled:cursor-default disabled:opacity-50"
          >
            <FolderOpen className="size-3.5" strokeWidth={1.8} />
            打开目录
          </button>
        </div>
      </div>

      {error && (
        <div className="mb-2.5 rounded-xl border border-red-200 bg-red-50 px-3 py-2 text-[12px] text-red-600">
          {error}
        </div>
      )}

      <div className="mb-3 rounded-2xl border border-line bg-surface px-4 py-3.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="min-w-0">
            <div className="text-[12.5px] font-medium text-ink">规则类型</div>
            <div className="mt-0.5 font-mono text-[11px] text-muted">
              {providerInfo?.directory ?? ".openwork/rules"}
            </div>
          </div>
          <select
            aria-label="规则类型"
            value={provider}
            disabled={!workspaceId || loading}
            onChange={(event) => void changeProvider(event.target.value)}
            className="h-9 min-w-[168px] rounded-lg border border-line bg-surface px-2.5 text-[12.5px] text-ink outline-none transition focus:border-brand/40 focus:ring-4 focus:ring-brand/8 disabled:cursor-default disabled:opacity-55"
          >
            {(rulesState?.providers ?? []).map((item) => (
              <option key={item.id} value={item.id}>
                {item.label}
              </option>
            ))}
          </select>
        </div>
        {detectedLabels.length > 0 && (
          <div className="mt-2 text-[11.5px] text-muted">
            检测到：{detectedLabels.join(" / ")}
          </div>
        )}
      </div>

      {rulesState && rulesState.rules.length === 0 ? (
        <div className="overflow-hidden rounded-2xl border border-line bg-surface">
          <div className="flex items-center gap-3 px-4 py-4">
            <span className="flex size-7 shrink-0 items-center justify-center rounded-lg bg-canvas text-muted">
              <BookOpen className="size-3.5" strokeWidth={1.8} />
            </span>
            <div className="min-w-0">
              <div className="text-[12.5px] font-medium text-ink">还没有规则</div>
              <div className="mt-0.5 text-[11.5px] text-muted">
                新建规则，或把规则文件放入 {providerInfo?.directory ?? ".openwork/rules"}。
              </div>
            </div>
          </div>
        </div>
      ) : (
        <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
          {(rulesState?.rules ?? []).map((rule) => (
            <div key={rule.id} className="px-4 py-3.5">
              <div className="flex items-start justify-between gap-3">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="font-mono text-[12.5px] font-semibold text-ink">
                      {rule.name}
                    </span>
                    <span className="rounded-full bg-canvas px-2 py-0.5 text-[10.5px] font-medium text-muted">
                      {rule.label}
                    </span>
                    <span className="rounded-full bg-brand/10 px-2 py-0.5 text-[10.5px] font-medium text-brand">
                      {TRIGGER_LABELS[rule.trigger] ?? rule.trigger}
                    </span>
                    {rule.truncated && (
                      <span className="rounded-full bg-amber-100 px-2 py-0.5 text-[10.5px] font-medium text-amber-700">
                        已截断
                      </span>
                    )}
                  </div>
                  {rule.description && (
                    <div className="mt-1 text-[11.5px] leading-[1.6] text-muted">
                      {rule.description}
                    </div>
                  )}
                  <div className="mt-1 truncate font-mono text-[11px] text-faint" title={rule.path}>
                    {rule.scope === "global" ? "用户级" : rule.rootLabel}
                    {rule.scope === "global" ? " · " : " / "}
                    {rule.relPath}
                    {rule.globs.length > 0 ? ` · ${rule.globs.join(", ")}` : ""}
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-1">
                  <button
                    type="button"
                    onClick={() => openEdit(rule)}
                    aria-label={`编辑规则 ${rule.name}`}
                    title="编辑"
                    className="rounded-lg p-1.5 text-muted transition hover:bg-canvas hover:text-ink"
                  >
                    <Pencil className="size-3.5" strokeWidth={1.8} />
                  </button>
                  {rule.source !== "agents" &&
                    (deletingId === rule.id ? (
                      <>
                        <button
                          type="button"
                          disabled={saving}
                          onClick={() => void removeRule(rule)}
                          className="rounded-lg bg-red-500 px-2 py-1 text-[11px] font-medium text-white transition hover:bg-red-600 disabled:opacity-50"
                        >
                          删除
                        </button>
                        <button
                          type="button"
                          onClick={() => setDeletingId(null)}
                          className="rounded-lg px-1.5 py-1 text-[11px] text-muted transition hover:bg-canvas hover:text-ink"
                        >
                          取消
                        </button>
                      </>
                    ) : (
                      <button
                        type="button"
                        onClick={() => setDeletingId(rule.id)}
                        aria-label={`删除规则 ${rule.name}`}
                        title="删除"
                        className="rounded-lg p-1.5 text-muted transition hover:bg-canvas hover:text-red-500"
                      >
                        <Trash2 className="size-3.5" strokeWidth={1.8} />
                      </button>
                    ))}
                  <Toggle
                    checked={rule.enabled}
                    label={`启用规则 ${rule.name}`}
                    onChange={() => void toggleRule(rule, !rule.enabled)}
                  />
                </div>
              </div>
            </div>
          ))}
        </div>
      )}

      <div className="mb-2.5 mt-6 flex items-center justify-between gap-3">
        <h3 className="flex items-center gap-1.5 text-[13px] font-semibold text-ink">
          <Brain className="size-3.5 text-muted" strokeWidth={1.8} />
          记忆
        </h3>
      </div>
      {rulesState && rulesState.memory.length > 0 ? (
        <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
          {rulesState.memory.map((memory) => (
            <div
              key={`${memory.scope}:${memory.rootLabel ?? ""}`}
              className="flex items-start justify-between gap-3 px-4 py-3.5"
            >
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-[12.5px] font-semibold text-ink">
                    {memory.scope === "user" ? "用户记忆" : `项目记忆（${memory.rootLabel}）`}
                  </span>
                  <span className="text-[11px] text-faint">
                    {memory.content.length}/{8192}
                  </span>
                </div>
                <div className="mt-1 line-clamp-2 whitespace-pre-wrap text-[11.5px] leading-[1.6] text-muted">
                  {memory.content.trim() || "暂无记忆"}
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  onClick={() => setMemoryEditor({ memory, content: memory.content })}
                  aria-label={`编辑${memory.scope === "user" ? "用户记忆" : "项目记忆"}`}
                  title="编辑"
                  className="rounded-lg p-1.5 text-muted transition hover:bg-canvas hover:text-ink"
                >
                  <Pencil className="size-3.5" strokeWidth={1.8} />
                </button>
                <Toggle
                  checked={memory.enabled}
                  label={`启用${memory.scope === "user" ? "用户记忆" : "项目记忆"}`}
                  onChange={() => void toggleMemory(memory, !memory.enabled)}
                />
              </div>
            </div>
          ))}
        </div>
      ) : (
        <div className="overflow-hidden rounded-2xl border border-line bg-surface">
          <div className="px-4 py-3.5 text-[11.5px] text-muted">暂无记忆</div>
        </div>
      )}

      {editor && (
        <Modal onClose={() => !saving && setEditor(null)}>
          <div className="mx-auto w-full max-w-[620px] overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_28px_80px_-30px_rgba(20,18,14,0.55)]">
            <div className="flex items-center justify-between border-b border-line px-4 py-3">
              <div className="text-[13px] font-semibold text-ink">
                {editor.mode === "create" ? "新建规则" : `编辑规则 ${editor.name}`}
              </div>
              <span className="font-mono text-[11px] text-faint">
                {providerInfo?.label ?? provider}
              </span>
            </div>
            <div className="space-y-3 px-4 py-3.5">
              {editor.mode === "create" && (
                <div className="flex flex-wrap gap-2">
                  <input
                    value={editor.name}
                    autoFocus
                    placeholder="规则名称，例如 project_rules"
                    onChange={(event) =>
                      setEditor({ ...editor, name: event.target.value })
                    }
                    className="min-w-0 flex-1 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                  />
                  <select
                    aria-label="触发方式"
                    value={editor.trigger}
                    onChange={(event) => {
                      const trigger = event.target.value;
                      setEditor({
                        ...editor,
                        trigger,
                        content: defaultRuleTemplate(provider, trigger),
                      });
                    }}
                    className="rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] text-ink outline-none transition focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
                  >
                    {TRIGGER_OPTIONS.map((option) => (
                      <option key={option.value} value={option.value}>
                        {option.label}
                      </option>
                    ))}
                  </select>
                </div>
              )}
              <textarea
                value={editor.content}
                rows={12}
                spellCheck={false}
                aria-label="规则内容"
                onChange={(event) => setEditor({ ...editor, content: event.target.value })}
                className="scroll-thin block max-h-[52vh] min-h-[220px] w-full resize-y rounded-xl border border-line bg-surface px-3 py-2.5 font-mono text-[12px] leading-[1.65] text-ink outline-none transition focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
              />
              {editor.mode === "create" && (
                <div className="font-mono text-[11px] text-faint">
                  {providerInfo?.directory ?? ".openwork/rules"}/{editor.name.trim() || "name"}
                  {provider === "codebuddy" ? ".mdc" : ".md"}
                </div>
              )}
            </div>
            <div className="flex items-center justify-end gap-2 border-t border-line px-4 py-3">
              <button
                type="button"
                disabled={saving}
                onClick={() => setEditor(null)}
                className="rounded-lg px-3 py-1.5 text-[12px] font-medium text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-50"
              >
                取消
              </button>
              <button
                type="button"
                disabled={saving}
                onClick={() => void saveEditor()}
                className="inline-flex items-center gap-1.5 rounded-lg bg-brand px-3 py-1.5 text-[12px] font-medium text-white transition hover:bg-brand-strong disabled:opacity-50"
              >
                {saving && <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />}
                保存
              </button>
            </div>
          </div>
        </Modal>
      )}

      {memoryEditor && (
        <Modal onClose={() => !saving && setMemoryEditor(null)}>
          <div className="mx-auto w-full max-w-[560px] overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_28px_80px_-30px_rgba(20,18,14,0.55)]">
            <div className="flex items-center justify-between border-b border-line px-4 py-3">
              <div className="text-[13px] font-semibold text-ink">
                {memoryEditor.memory.scope === "user"
                  ? "用户记忆"
                  : `项目记忆（${memoryEditor.memory.rootLabel}）`}
              </div>
              <span className="font-mono text-[11px] text-faint">
                {memoryEditor.content.length}/{8192}
              </span>
            </div>
            <div className="px-4 py-3.5">
              <textarea
                value={memoryEditor.content}
                rows={10}
                autoFocus
                spellCheck={false}
                aria-label="记忆内容"
                placeholder="记录长期偏好与项目事实，例如：&#10;## 摘要&#10;回答保持简洁，默认中文要点列表"
                onChange={(event) =>
                  setMemoryEditor({ ...memoryEditor, content: event.target.value })
                }
                className="scroll-thin block max-h-[50vh] min-h-[180px] w-full resize-y rounded-xl border border-line bg-surface px-3 py-2.5 text-[12.5px] leading-[1.65] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
              />
            </div>
            <div className="flex items-center justify-end gap-2 border-t border-line px-4 py-3">
              <button
                type="button"
                disabled={saving}
                onClick={() => setMemoryEditor(null)}
                className="rounded-lg px-3 py-1.5 text-[12px] font-medium text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-50"
              >
                取消
              </button>
              <button
                type="button"
                disabled={saving}
                onClick={() => void saveMemoryEditor()}
                className="inline-flex items-center gap-1.5 rounded-lg bg-brand px-3 py-1.5 text-[12px] font-medium text-white transition hover:bg-brand-strong disabled:opacity-50"
              >
                {saving && <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />}
                保存
              </button>
            </div>
          </div>
        </Modal>
      )}
    </section>
  );
}
