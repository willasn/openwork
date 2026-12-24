import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ChevronDown,
  Folder,
  FolderPlus,
  Loader2,
  Monitor,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { RULE_PROVIDERS } from "../lib/ruleProviders";
import { baseName, cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";
import {
  DEFAULT_WORKSPACE_COLOR,
  DEFAULT_WORKSPACE_ICON,
  WORKSPACE_COLORS,
  WORKSPACE_ICONS,
} from "./WorkspaceIcon";

export function CreateWorkspaceDialog() {
  const closeWorkspaceDialog = useAppStore((state) => state.closeWorkspaceDialog);
  const createWorkspace = useAppStore((state) => state.createWorkspace);
  const updateWorkspace = useAppStore((state) => state.updateWorkspace);
  const editingWorkspace = useAppStore((state) =>
    state.editingWorkspaceId
      ? (state.bootstrap?.workspaces.find((item) => item.id === state.editingWorkspaceId) ?? null)
      : null,
  );
  const isEditing = Boolean(editingWorkspace);

  const [folders, setFolders] = useState<string[]>(() => editingWorkspace?.folders ?? []);
  const [name, setName] = useState(() => editingWorkspace?.name ?? "");
  const [nameEdited, setNameEdited] = useState(isEditing);
  const [icon, setIcon] = useState(() => editingWorkspace?.icon ?? DEFAULT_WORKSPACE_ICON);
  const [color, setColor] = useState(() => editingWorkspace?.color ?? DEFAULT_WORKSPACE_COLOR);
  const [ruleProviders, setRuleProviders] = useState(
    () => editingWorkspace?.ruleProviders ?? ["openwork"],
  );
  const [includeAgents, setIncludeAgents] = useState(
    () => editingWorkspace?.includeAgents ?? true,
  );
  const [providers, setProviders] = useState(RULE_PROVIDERS);
  const [agentsAvailable, setAgentsAvailable] = useState(false);
  const [picking, setPicking] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    api
      .listRuleProviders()
      .then((list) => {
        if (!cancelled && list.length > 0) setProviders(list);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (folders.length === 0) {
      setAgentsAvailable(false);
      return;
    }
    let cancelled = false;
    api
      .hasAgentsRule(folders)
      .then((exists) => {
        if (!cancelled) setAgentsAvailable(exists);
      })
      .catch(() => {
        if (!cancelled) setAgentsAvailable(false);
      });
    return () => {
      cancelled = true;
    };
  }, [folders]);

  const toggleProvider = (id: string) => {
    setRuleProviders((prev) =>
      prev.includes(id) ? prev.filter((item) => item !== id) : [...prev, id],
    );
  };

  const pickFolders = async () => {
    setError(null);
    setPicking(true);
    try {
      const selected = await open({
        directory: true,
        multiple: true,
        title: "选择工作区文件夹",
      });
      const list = Array.isArray(selected)
        ? selected
        : typeof selected === "string" && selected
          ? [selected]
          : [];
      if (list.length === 0) return;
      setFolders((prev) => {
        const next = [...prev];
        for (const folder of list) {
          if (!next.includes(folder)) next.push(folder);
        }
        return next;
      });
      if (!nameEdited && list[0]) {
        setName(baseName(list[0]));
      }
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setPicking(false);
    }
  };

  const removeFolder = (folder: string) => {
    setFolders((prev) => {
      const next = prev.filter((item) => item !== folder);
      if (!nameEdited) setName(next[0] ? baseName(next[0]) : "");
      return next;
    });
  };

  const canSubmit = folders.length > 0 && name.trim().length > 0 && !submitting;

  const submit = async () => {
    if (!canSubmit) return;
    setError(null);
    setSubmitting(true);
    try {
      if (editingWorkspace) {
        await updateWorkspace({
          id: editingWorkspace.id,
          name: name.trim(),
          folders,
          icon,
          color,
          ruleProviders,
          includeAgents,
        });
      } else {
        await createWorkspace({
          name: name.trim(),
          folders,
          icon,
          color,
          ruleProviders,
          includeAgents,
        });
      }
    } catch (caught) {
      setError(errorMessage(caught));
      setSubmitting(false);
    }
  };

  return (
    <Modal
      onClose={() => {
        if (!submitting) closeWorkspaceDialog();
      }}
      className="max-w-[780px]"
    >
      <div className="flex max-h-[min(760px,calc(100vh_-_48px))] flex-col overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_32px_90px_-36px_rgba(15,23,42,0.6)]">
        <div className="flex shrink-0 items-center justify-between px-6 pb-2 pt-5">
          <h2 className="text-[16px] font-semibold tracking-[-0.01em] text-ink">
            {isEditing ? "编辑工作区" : "新建工作区"}
          </h2>
          <button
            type="button"
            onClick={closeWorkspaceDialog}
            disabled={submitting}
            aria-label={isEditing ? "关闭编辑工作区" : "关闭新建工作区"}
            className="flex size-8 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-50"
          >
            <X className="size-4" strokeWidth={1.9} />
          </button>
        </div>

        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-6 pb-2 pt-1">
          <div className="space-y-5 rounded-xl border border-line/70 bg-panel/70 p-5">
            <div>
              <div className="mb-2 text-[13px] font-semibold text-ink">文件所在位置</div>
              <div className="flex h-11 items-center gap-2.5 rounded-xl border border-line bg-surface px-3.5 text-[13px] font-medium text-ink">
                <Monitor className="size-4 shrink-0 text-muted" strokeWidth={1.8} />
                <span>此电脑</span>
                <ChevronDown className="ml-auto size-4 shrink-0 text-faint" strokeWidth={1.9} />
              </div>
            </div>

            <div>
              <div className="mb-2 text-[13px] font-semibold text-ink">源文件夹</div>
              <div className="rounded-xl border border-dashed border-line-strong bg-surface p-2.5">
                <button
                  type="button"
                  onClick={() => void pickFolders()}
                  disabled={picking}
                  className={cn(
                    "flex w-full flex-col items-center justify-center gap-2 rounded-lg text-[13px] font-medium text-ink-soft transition hover:bg-canvas/70",
                    folders.length === 0 ? "min-h-[116px]" : "min-h-[72px]",
                  )}
                >
                  {picking ? (
                    <Loader2 className="size-4 animate-spin text-muted" strokeWidth={1.9} />
                  ) : (
                    <FolderPlus className="size-4 text-muted" strokeWidth={1.8} />
                  )}
                  {folders.length === 0 ? "点击添加可读写文件夹" : "继续添加文件夹"}
                </button>

                {folders.length > 0 && (
                  <ul className="mt-1 space-y-1.5 border-t border-line/70 pt-2.5">
                    {folders.map((folder) => (
                      <li
                        key={folder}
                        className="flex items-center gap-2 rounded-lg bg-canvas/80 px-2.5 py-1.5"
                      >
                        <Folder className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
                        <span
                          className="min-w-0 flex-1 truncate font-mono text-[11.5px] text-ink-soft"
                          title={folder}
                        >
                          {folder}
                        </span>
                        <button
                          type="button"
                          onClick={() => removeFolder(folder)}
                          aria-label={`移除 ${baseName(folder)}`}
                          className="shrink-0 rounded-md p-0.5 text-faint transition hover:bg-surface hover:text-danger"
                        >
                          <X className="size-3.5" strokeWidth={1.9} />
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
              <p className="mt-1.5 text-[11.5px] leading-[1.65] text-muted">
                可添加多个文件夹作为同一个项目的工作目录，智能体仅能读写这些文件夹。
              </p>
            </div>

            <div>
              <label htmlFor="workspace-name" className="mb-2 block text-[13px] font-semibold text-ink">
                工作区名称
              </label>
              <input
                id="workspace-name"
                value={name}
                maxLength={60}
                onChange={(event) => {
                  setName(event.target.value);
                  setNameEdited(true);
                }}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    void submit();
                  }
                }}
                placeholder="输入名称…"
                spellCheck={false}
                className="w-full rounded-xl border border-line bg-surface px-3.5 py-2.5 text-[13px] text-ink outline-none transition placeholder:text-faint focus:border-brand/40 focus:ring-4 focus:ring-brand/8"
              />
            </div>

            <div>
              <div className="mb-2 text-[13px] font-semibold text-ink">规则类型</div>
              <div className="space-y-1.5">
                <label
                  title={agentsAvailable ? undefined : "当前文件夹未检测到 AGENTS.md"}
                  className={cn(
                    "flex items-center gap-2.5 rounded-xl border border-line bg-surface px-3.5 py-2.5 text-[13px] transition",
                    agentsAvailable
                      ? includeAgents
                        ? "cursor-pointer border-brand/40 bg-brand/5"
                        : "cursor-pointer hover:bg-canvas/60"
                      : "cursor-not-allowed opacity-50",
                  )}
                >
                  <input
                    type="checkbox"
                    aria-label="AGENTS 规则"
                    checked={agentsAvailable && includeAgents}
                    disabled={!agentsAvailable}
                    onChange={(event) => setIncludeAgents(event.target.checked)}
                    className="size-3.5 accent-brand"
                  />
                  <span className="font-medium text-ink">AGENTS 规则</span>
                  <span className="ml-auto font-mono text-[11px] text-muted">AGENTS.md</span>
                </label>
                {providers.map((item) => {
                  const checked = ruleProviders.includes(item.id);
                  return (
                    <label
                      key={item.id}
                      className={cn(
                        "flex cursor-pointer items-center gap-2.5 rounded-xl border border-line bg-surface px-3.5 py-2.5 text-[13px] transition",
                        checked ? "border-brand/40 bg-brand/5" : "hover:bg-canvas/60",
                      )}
                    >
                      <input
                        type="checkbox"
                        aria-label={`规则类型 ${item.label}`}
                        checked={checked}
                        onChange={() => toggleProvider(item.id)}
                        className="size-3.5 accent-brand"
                      />
                      <span className="font-medium text-ink">{item.label}</span>
                      <span className="ml-auto font-mono text-[11px] text-muted">
                        {item.directory}
                      </span>
                    </label>
                  );
                })}
              </div>
            </div>

            <div>
              <div className="mb-2 text-[13px] font-semibold text-ink">工作区图标</div>
              <div className="flex flex-wrap gap-1.5">
                {WORKSPACE_ICONS.map((option) => {
                  const Icon = option.icon;
                  const selected = icon === option.id;
                  return (
                    <button
                      key={option.id}
                      type="button"
                      onClick={() => setIcon(option.id)}
                      aria-label={`选择图标 ${option.label}`}
                      title={option.label}
                      className={cn(
                        "flex size-9 items-center justify-center rounded-lg border transition",
                        selected
                          ? "border-brand bg-surface text-ink ring-2 ring-brand/20"
                          : "border-transparent bg-canvas text-muted hover:bg-surface hover:text-ink",
                      )}
                    >
                      <Icon className="size-4" strokeWidth={1.8} />
                    </button>
                  );
                })}
              </div>
            </div>

            <div>
              <div className="mb-2 text-[13px] font-semibold text-ink">工作区颜色</div>
              <div className="flex flex-wrap gap-1.5">
                {WORKSPACE_COLORS.map((option) => {
                  const selected = color === option.value;
                  return (
                    <button
                      key={option.value}
                      type="button"
                      onClick={() => setColor(option.value)}
                      aria-label={`选择颜色 ${option.label}`}
                      title={option.label}
                      className={cn(
                        "flex size-9 items-center justify-center rounded-lg border transition",
                        selected
                          ? "border-brand bg-surface ring-2 ring-brand/20"
                          : "border-transparent bg-canvas hover:bg-surface",
                      )}
                    >
                      <span
                        className="block size-5 rounded-full"
                        style={{ backgroundColor: option.value }}
                      />
                    </button>
                  );
                })}
              </div>
            </div>
          </div>
          {error && (
            <p className="mt-3 break-words text-[12px] leading-5 text-danger">{error}</p>
          )}
        </div>

        <div className="flex shrink-0 items-center justify-end gap-2 border-t border-line px-6 py-4">
          <button
            type="button"
            onClick={closeWorkspaceDialog}
            disabled={submitting}
            className="rounded-xl px-4 py-2 text-[13px] font-medium text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-60"
          >
            取消
          </button>
          <button
            type="button"
            onClick={() => void submit()}
            disabled={!canSubmit}
            className={cn(
              "inline-flex items-center gap-1.5 rounded-xl px-5 py-2 text-[13px] font-semibold text-white transition",
              canSubmit
                ? "bg-brand shadow-[0_8px_20px_-10px_rgba(63,109,246,0.8)] hover:bg-brand-strong"
                : "bg-line-strong",
            )}
          >
            {submitting && <Loader2 className="size-3.5 animate-spin" strokeWidth={2.2} />}
            {isEditing ? "保存" : "创建"}
          </button>
        </div>
      </div>
    </Modal>
  );
}
