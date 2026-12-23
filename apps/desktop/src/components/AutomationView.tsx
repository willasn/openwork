import { useEffect, useState } from "react";
import { Clock3, Pencil, Play, Plus, Trash2, X } from "lucide-react";
import type { Automation, AutomationInput } from "../lib/types";
import { api } from "../lib/api";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";

const emptyInput = (): AutomationInput => ({
  name: "",
  prompt: "",
  workspaceId: null,
  scheduleKind: "daily",
  scheduleValue: "09:00",
  timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
  expiresAt: null,
  enabled: true,
});

function AutomationDialog({
  automation,
  onClose,
  onSaved,
}: {
  automation: Automation | null;
  onClose: () => void;
  onSaved: () => void;
}) {
  const workspaces = useAppStore((state) => state.bootstrap?.workspaces ?? []);
  const [form, setForm] = useState<AutomationInput>(() => automation ? { ...automation } : emptyInput());
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const update = <K extends keyof AutomationInput>(key: K, value: AutomationInput[K]) => setForm((current) => ({ ...current, [key]: value }));
  const save = async () => {
    setSaving(true);
    setError("");
    try {
      await api.saveAutomation(form);
      onSaved();
      onClose();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setSaving(false);
    }
  };
  return (
    <Modal onClose={onClose} className="max-w-[920px]">
      <div className="overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_28px_80px_-35px_rgba(15,23,42,0.5)]">
        <header className="flex items-start justify-between px-6 pb-4 pt-5">
          <div><h2 className="text-[17px] font-semibold">{automation ? "编辑自动化" : "新建自动化"}</h2><p className="mt-1 text-[12px] text-muted">设置执行时间、工作内容和任务组织方式。</p></div>
          <button type="button" onClick={onClose} aria-label="关闭" className="rounded-lg p-1.5 text-muted hover:bg-canvas"><X className="size-4" /></button>
        </header>
        <div className="grid max-h-[min(68vh,680px)] grid-cols-2 overflow-y-auto border-y border-line">
          <div className="relative min-h-[470px] border-r border-line p-5 pb-16">
            <input value={form.name} onChange={(event) => update("name", event.target.value)} placeholder="自动化任务名称" className="w-full border-b border-line bg-transparent pb-3 text-[15px] font-semibold outline-none placeholder:text-faint" />
            <textarea value={form.prompt} onChange={(event) => update("prompt", event.target.value)} placeholder={"#目标\n你希望 Agent 定期完成什么？\n#上下文\n这项工作面向谁？有哪些约束？\n#步骤\n1. …\n2. …"} className="mt-4 min-h-[340px] w-full resize-none bg-transparent text-[13px] leading-7 outline-none placeholder:text-faint" />
            <label className="absolute inset-x-0 bottom-0 flex items-center gap-2 border-t border-dashed border-line px-5 py-3 text-[12px] text-muted">工作区<select value={form.workspaceId ?? ""} onChange={(event) => update("workspaceId", event.target.value || null)} className="min-w-0 flex-1 bg-transparent font-medium text-ink outline-none"><option value="">不指定工作区</option>{workspaces.map((workspace) => <option key={workspace.id} value={workspace.id}>{workspace.name}</option>)}</select></label>
          </div>
          <div className="space-y-5 p-5 text-[12.5px]">
            <section><h3 className="mb-2 font-semibold">执行位置</h3><label className="flex items-center gap-2"><input type="radio" checked readOnly />本地运行</label><label className="mt-2 flex items-center gap-2 text-faint"><input type="radio" disabled />云端运行（暂不可用）</label></section>
            <section><h3 className="mb-2 font-semibold">计划时间</h3><div className="flex gap-2"><select value={form.scheduleKind} onChange={(event) => update("scheduleKind", event.target.value as AutomationInput["scheduleKind"])} className="min-w-0 flex-1 rounded-lg border border-line px-3 py-2"><option value="once">一次</option><option value="daily">每天</option><option value="weekly">每周</option><option value="interval">间隔</option></select>{form.scheduleKind === "interval" ? <input type="number" min={60} value={form.scheduleValue} onChange={(event) => update("scheduleValue", event.target.value)} className="w-28 rounded-lg border border-line px-3 py-2" placeholder="秒" /> : <input type={form.scheduleKind === "once" ? "datetime-local" : "time"} value={form.scheduleValue} onChange={(event) => update("scheduleValue", event.target.value)} className="min-w-0 flex-1 rounded-lg border border-line px-3 py-2" />}</div><input value={form.timezone} onChange={(event) => update("timezone", event.target.value)} className="mt-2 w-full rounded-lg border border-line px-3 py-2" aria-label="时区" placeholder="Asia/Shanghai" /></section>
            <section><label className="flex items-center justify-between font-semibold">设置到期日期<input type="date" value={form.expiresAt ?? ""} onChange={(event) => update("expiresAt", event.target.value || null)} className="rounded-lg border border-line px-2 py-1 font-normal" /></label><p className="mt-1 text-[11px] text-faint">到期后自动暂停这条自动化。</p></section>
            <section><h3 className="mb-2 font-semibold">任务输出</h3><p className="text-muted">运行结果保存在自动化会话中</p></section>
            <section><h3 className="font-semibold">执行授权</h3><p className="mt-1 leading-5 text-faint">运行时仅自动放行权限中设为 allow 的规则，需要审批的操作会直接终止本次运行。</p></section>
          </div>
        </div>
        {error && <p className="px-6 pt-3 text-[12px] text-danger">{error}</p>}
        <footer className="flex justify-end gap-2 px-6 py-4"><button type="button" onClick={onClose} className="rounded-xl px-4 py-2 text-[12.5px] font-medium text-muted hover:bg-canvas">取消</button><button type="button" disabled={saving} onClick={() => void save()} className="rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white hover:bg-brand-strong disabled:opacity-50">{saving ? "保存中…" : automation ? "保存" : "创建"}</button></footer>
      </div>
    </Modal>
  );
}

export function AutomationView() {
  const [items, setItems] = useState<Automation[]>([]);
  const [editing, setEditing] = useState<Automation | null>(null);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);
  const [error, setError] = useState("");
  const refresh = async () => {
    try { setItems(await api.listAutomations()); setError(""); } catch (cause) { setError(errorMessage(cause)); }
  };
  useEffect(() => {
    void refresh();
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    api.listenAutomationUpdated(() => void refresh())
      .then((stop) => { if (cancelled) stop(); else unlisten = stop; })
      .catch(() => {});
    return () => { cancelled = true; unlisten?.(); };
  }, []);
  const toggle = async (item: Automation) => {
    try {
      await api.setAutomationEnabled(item.id, !item.enabled);
      await refresh();
    } catch (cause) {
      setError(errorMessage(cause));
    }
  };
  const runNow = async (item: Automation) => {
    try {
      await api.runAutomationNow(item.id);
      await refresh();
    } catch (cause) {
      setError(errorMessage(cause));
    }
  };
  return (
    <section className="flex h-full min-w-0 flex-1 flex-col overflow-hidden rounded-[22px] border border-line bg-surface">
      <header className="flex items-center justify-between border-b border-line px-7 py-5">
        <div><h1 className="text-[17px] font-semibold">自动化</h1><p className="mt-1 text-[12px] text-muted">按计划自动执行 Agent 任务</p></div>
        <button type="button" onClick={() => { setEditing(null); setDialogOpen(true); }} className="flex items-center gap-2 rounded-xl bg-brand px-3.5 py-2 text-[12px] font-semibold text-white hover:bg-brand-strong"><Plus className="size-3.5" />新建自动化</button>
      </header>
      <div className="scroll-thin flex-1 overflow-y-auto p-5">
        {error && <p className="mb-3 text-[12px] text-danger">{error}</p>}
        {items.length === 0 ? (
          <div className="flex h-full min-h-64 flex-col items-center justify-center text-center">
            <span className="flex size-11 items-center justify-center rounded-2xl bg-brand-soft text-brand"><Clock3 className="size-5" /></span>
            <h2 className="mt-3 text-[14px] font-semibold">还没有自动化</h2>
            <p className="mt-1 text-[12px] text-muted">创建计划，让 Agent 定期完成任务。</p>
            <button type="button" onClick={() => { setEditing(null); setDialogOpen(true); }} className="mt-4 rounded-xl border border-line px-3 py-2 text-[12px] font-medium hover:bg-canvas">新建自动化</button>
          </div>
        ) : (
          <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
            {items.map((item) => {
              const status = item.lastStatus;
              const running = status === "运行中";
              const failed = status?.startsWith("失败");
              return (
                <article key={item.id} className={cn("group rounded-2xl border border-line bg-surface p-4 transition hover:border-line-strong", !item.enabled && "opacity-70")}>
                  <div className="flex items-start justify-between gap-2">
                    <button type="button" onClick={() => { setEditing(item); setDialogOpen(true); }} className="min-w-0 flex-1 text-left">
                      <h2 className="truncate text-[13px] font-semibold">{item.name}</h2>
                      <p className="mt-2 line-clamp-3 whitespace-pre-wrap text-[11.5px] leading-5 text-muted">{item.prompt}</p>
                    </button>
                    <div className="flex shrink-0 gap-1">
                      <button aria-label="立即运行" title="立即运行" disabled={running} onClick={() => void runNow(item)} className="rounded-lg p-1.5 text-faint hover:bg-canvas hover:text-ink disabled:opacity-40"><Play className="size-3.5" /></button>
                      <button aria-label="编辑自动化" onClick={() => { setEditing(item); setDialogOpen(true); }} className="rounded-lg p-1.5 text-faint hover:bg-canvas hover:text-ink"><Pencil className="size-3.5" /></button>
                      <button aria-label="删除自动化" onClick={() => setConfirmDelete(item.id)} className="rounded-lg p-1.5 text-faint hover:bg-danger-soft hover:text-danger"><Trash2 className="size-3.5" /></button>
                    </div>
                  </div>
                  <div className="mt-4 flex items-center justify-between gap-2 border-t border-line pt-3 text-[10.5px] text-faint">
                    <span className="truncate">{item.scheduleKind === "daily" ? `每天 ${item.scheduleValue}` : item.scheduleKind === "weekly" ? `每周 ${item.scheduleValue}` : item.scheduleKind === "interval" ? `每 ${item.scheduleValue} 秒` : `一次 ${item.scheduleValue}`}</span>
                    <div className="flex shrink-0 items-center gap-2">
                      <span className={cn("max-w-[150px] truncate rounded-full px-2 py-1", running ? "bg-brand-soft text-brand" : failed ? "bg-danger-soft text-danger" : "bg-canvas text-muted")}>{status ?? "待执行"}</span>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={item.enabled}
                        aria-label={item.enabled ? "暂停自动化" : "启用自动化"}
                        onClick={() => void toggle(item)}
                        className={cn("relative h-[18px] w-8 shrink-0 rounded-full transition-colors", item.enabled ? "bg-brand" : "bg-line-strong")}
                      >
                        <span className={cn("absolute top-[2px] size-3.5 rounded-full bg-white shadow-sm transition-all", item.enabled ? "left-[16px]" : "left-[2px]")} />
                      </button>
                    </div>
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </div>
      {confirmDelete && (
        <Modal onClose={() => setConfirmDelete(null)} className="max-w-[360px]">
          <div className="rounded-2xl border border-line bg-surface p-5 shadow-xl">
            <h2 className="font-semibold">删除这条自动化？</h2>
            <p className="mt-2 text-[12px] text-muted">已计划的后续执行将停止。</p>
            <div className="mt-5 flex justify-end gap-2">
              <button onClick={() => setConfirmDelete(null)} className="rounded-lg px-3 py-2 text-[12px] text-muted hover:bg-canvas">取消</button>
              <button onClick={() => void api.deleteAutomation(confirmDelete).then(() => { setConfirmDelete(null); return refresh(); })} className="rounded-lg bg-danger px-3 py-2 text-[12px] font-semibold text-white">删除</button>
            </div>
          </div>
        </Modal>
      )}
      {dialogOpen && <AutomationDialog automation={editing} onClose={() => setDialogOpen(false)} onSaved={() => void refresh()} />}
    </section>
  );
}
