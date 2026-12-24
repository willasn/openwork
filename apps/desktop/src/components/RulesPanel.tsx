import { useCallback, useEffect, useState } from "react";
import {
  BookOpen,
  Brain,
  FilePlus2,
  FolderOpen,
  Layers,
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

interface ProviderEditorState {
  id?: string | null;
  name: string;
  path: string;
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
          "absolute top-0.5 size-4 rounded-full bg-white shadow-[0_1px_3px_rgba(15,23,42,0.25)] transition",
          checked ? "left-[18px]" : "left-0.5",
        )}
      />
    </button>
  );
}

export function RulesPanel() {
  const bootstrap = useAppStore((state) => state.bootstrap);
  const configRevision = useAppStore((state) => state.configRevision);
  const setManualRules = useAppStore((state) => state.setManualRules);
  const showToast = useAppStore((state) => state.showToast);
  const workspaceId = bootstrap?.activeWorkspaceId ?? null;

  const [rulesState, setRulesState] = useState<RulesState | null>(null);
  const [globalRules, setGlobalRules] = useState<RuleView[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [editor, setEditor] = useState<RuleEditorState | null>(null);
  const [memoryEditor, setMemoryEditor] = useState<MemoryEditorState | null>(null);
  const [providerEditor, setProviderEditor] = useState<ProviderEditorState | null>(null);
  const [saving, setSaving] = useState(false);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [deletingProviderId, setDeletingProviderId] = useState<string | null>(null);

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
      const [state, rules] = await Promise.all([
        api.getRulesState(workspaceId),
        api.listGlobalRules(),
      ]);
      applyState(state);
      setGlobalRules(rules);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setLoading(false);
    }
  }, [applyState, workspaceId]);

  useEffect(() => {
    void load();
  }, [load, configRevision]);

  useEffect(() => {
    if (!editor && !memoryEditor && !providerEditor) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      if (saving) return;
      if (editor) setEditor(null);
      if (memoryEditor) setMemoryEditor(null);
      if (providerEditor) setProviderEditor(null);
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [editor, memoryEditor, providerEditor, saving]);

  const toggleRule = async (rule: RuleView, enabled: boolean) => {
    try {
      setGlobalRules(await api.setGlobalRuleEnabled(rule.id, enabled));
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    }
  };

  const removeRule = async (rule: RuleView) => {
    setSaving(true);
    try {
      setGlobalRules(await api.deleteGlobalRule(rule.id));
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
      content: defaultRuleTemplate("openwork", "always"),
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
          ? await api.saveGlobalRule({
              name: editor.name.trim(),
              content: editor.content,
            })
          : await api.saveGlobalRule({
              id: editor.ruleId ?? null,
              content: editor.content,
            });
      setGlobalRules(next);
      setEditor(null);
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setSaving(false);
    }
  };

  const saveProvider = async () => {
    if (!providerEditor) return;
    const name = providerEditor.name.trim();
    const path = providerEditor.path.trim();
    if (!name) {
      showToast("请输入规则类型名称", "error");
      return;
    }
    if (!path) {
      showToast("请输入规则目录或文件路径", "error");
      return;
    }
    setSaving(true);
    try {
      const next = await api.saveRuleProvider({
        id: providerEditor.id ?? null,
        name,
        path,
      });
      setRulesState((prev) => (prev ? { ...prev, providers: next } : prev));
      setProviderEditor(null);
    } catch (caught) {
      showToast(errorMessage(caught), "error");
    } finally {
      setSaving(false);
    }
  };

  const removeProvider = async (id: string) => {
    setSaving(true);
    try {
      const next = await api.deleteRuleProvider(id);
      setRulesState((prev) => (prev ? { ...prev, providers: next } : prev));
      setDeletingProviderId(null);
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
          <h3 className="text-[13px] font-semibold text-ink">规则</h3>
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
                .openGlobalRulesDir()
                .catch((caught) => showToast(errorMessage(caught), "error"));
            }}
            className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas disabled:cursor-default disabled:opacity-50"
          >
            <FolderOpen className="size-3.5" strokeWidth={1.8} />
            打开目录
          </button>
        </div>
      </div>

      <p className="mb-2.5 text-[11.5px] leading-[1.65] text-muted">
        全局规则无条件生效，先于项目规则加载，不替换项目规则。
      </p>

      {error && (
        <div className="mb-2.5 rounded-xl border border-red-200 bg-red-50 px-3 py-2 text-[12px] text-red-600">
          {error}
        </div>
      )}

      {rulesState && globalRules.length === 0 ? (
        <div className="overflow-hidden rounded-2xl border border-line bg-surface">
          <div className="flex items-center gap-3 px-4 py-4">
            <span className="flex size-7 shrink-0 items-center justify-center rounded-lg bg-canvas text-muted">
              <BookOpen className="size-3.5" strokeWidth={1.8} />
            </span>
            <div className="min-w-0">
              <div className="text-[12.5px] font-medium text-ink">还没有全局规则</div>
              <div className="mt-0.5 text-[11.5px] text-muted">
                新建规则，或把规则文件放入全局规则目录。
              </div>
            </div>
          </div>
        </div>
      ) : (
        <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
          {globalRules.map((rule) => (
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
                    {rule.scope === "global" ? "全局" : rule.rootLabel}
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
          <Layers className="size-3.5 text-muted" strokeWidth={1.8} />
          规则类型
        </h3>
        <button
          type="button"
          onClick={() => setProviderEditor({ name: "", path: "" })}
          className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
        >
          <FilePlus2 className="size-3.5" strokeWidth={1.9} />
          新建规则类型
        </button>
      </div>
      {rulesState && rulesState.providers.length > 0 ? (
        <div className="divide-y divide-line/70 overflow-hidden rounded-2xl border border-line bg-surface">
          {rulesState.providers.map((item) => (
            <div key={item.id} className="flex items-center gap-3 px-4 py-3">
              <div className="flex min-w-0 flex-1 items-center gap-2">
                <span className="shrink-0 text-[12.5px] font-medium text-ink">
                  {item.label}
                </span>
                <span className="shrink-0 rounded-full bg-canvas px-2 py-0.5 text-[10.5px] font-medium text-muted">
                  {item.custom ? "自建" : "预设"}
                </span>
                <span
                  className="min-w-0 flex-1 truncate text-right font-mono text-[11px] text-muted"
                  title={item.directory}
                >
                  {item.directory}
                </span>
              </div>
              {item.custom && (
                <div className="flex shrink-0 items-center gap-1">
                  <button
                    type="button"
                    onClick={() =>
                      setProviderEditor({
                        id: item.id,
                        name: item.label,
                        path: item.directory,
                      })
                    }
                    aria-label={`编辑 ${item.label}`}
                    title="编辑"
                    className="rounded-lg p-1.5 text-muted transition hover:bg-canvas hover:text-ink"
                  >
                    <Pencil className="size-3.5" strokeWidth={1.8} />
                  </button>
                  {deletingProviderId === item.id ? (
                    <>
                      <button
                        type="button"
                        disabled={saving}
                        onClick={() => void removeProvider(item.id)}
                        className="rounded-lg bg-red-500 px-2 py-1 text-[11px] font-medium text-white transition hover:bg-red-600 disabled:opacity-50"
                      >
                        删除
                      </button>
                      <button
                        type="button"
                        onClick={() => setDeletingProviderId(null)}
                        className="rounded-lg px-1.5 py-1 text-[11px] text-muted transition hover:bg-canvas hover:text-ink"
                      >
                        取消
                      </button>
                    </>
                  ) : (
                    <button
                      type="button"
                      onClick={() => setDeletingProviderId(item.id)}
                      aria-label={`删除 ${item.label}`}
                      title="删除"
                      className="rounded-lg p-1.5 text-muted transition hover:bg-canvas hover:text-red-500"
                    >
                      <Trash2 className="size-3.5" strokeWidth={1.8} />
                    </button>
                  )}
                </div>
              )}
            </div>
          ))}
        </div>
      ) : (
        <div className="overflow-hidden rounded-2xl border border-line bg-surface">
          <div className="px-4 py-3.5 text-[11.5px] text-muted">暂无规则类型</div>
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
          <div className="mx-auto w-full max-w-[620px] overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_28px_80px_-30px_rgba(15,23,42,0.55)]">
            <div className="flex items-center justify-between border-b border-line px-4 py-3">
              <div className="text-[13px] font-semibold text-ink">
                {editor.mode === "create" ? "新建规则" : `编辑规则 ${editor.name}`}
              </div>
              <span className="font-mono text-[11px] text-faint">OpenWork · 全局</span>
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
                        content: defaultRuleTemplate("openwork", trigger),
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
                  全局规则 / {editor.name.trim() || "name"}.md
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

      {providerEditor && (
        <Modal onClose={() => !saving && setProviderEditor(null)}>
          <div className="mx-auto w-full max-w-[520px] overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_28px_80px_-30px_rgba(15,23,42,0.55)]">
            <div className="flex items-center justify-between border-b border-line px-4 py-3">
              <div className="text-[13px] font-semibold text-ink">
                {providerEditor.id ? "编辑规则类型" : "新建规则类型"}
              </div>
            </div>
            <div className="space-y-3 px-4 py-3.5">
              <input
                value={providerEditor.name}
                autoFocus
                aria-label="类型名称"
                placeholder="类型名称，例如 Cursor"
                onChange={(event) =>
                  setProviderEditor({ ...providerEditor, name: event.target.value })
                }
                className="w-full rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
              />
              <input
                value={providerEditor.path}
                aria-label="规则路径"
                placeholder="规则目录或文件，例如 .cursor/rules"
                spellCheck={false}
                onChange={(event) =>
                  setProviderEditor({ ...providerEditor, path: event.target.value })
                }
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    void saveProvider();
                  }
                }}
                className="w-full rounded-lg border border-line bg-surface px-2.5 py-1.5 font-mono text-[12px] text-ink outline-none transition placeholder:font-sans placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
              />
              <p className="text-[11.5px] leading-[1.6] text-muted">
                路径相对于项目文件夹，保存后可在项目编辑和新建中选用。
              </p>
            </div>
            <div className="flex items-center justify-end gap-2 border-t border-line px-4 py-3">
              <button
                type="button"
                disabled={saving}
                onClick={() => setProviderEditor(null)}
                className="rounded-lg px-3 py-1.5 text-[12px] font-medium text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-50"
              >
                取消
              </button>
              <button
                type="button"
                disabled={saving}
                onClick={() => void saveProvider()}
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
          <div className="mx-auto w-full max-w-[560px] overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_28px_80px_-30px_rgba(15,23,42,0.55)]">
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
