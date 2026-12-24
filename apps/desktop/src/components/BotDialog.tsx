import { useEffect, useMemo, useState } from "react";
import { Plus, Trash2, X } from "lucide-react";
import { api } from "../lib/api";
import {
  ABILITY_ICONS,
  ABILITY_LABELS,
  ABILITY_ORDER,
  BOT_TEMPLATES,
  abilityCount,
  abilityEnabled,
  emptyRoutineInput,
  modelRefKey,
  modelRefLabel,
  sameModelRef,
  SCHEDULE_KIND_OPTIONS,
  type BotAbilityId,
} from "../lib/bots";
import { modelDisplayName, resolveModelConfig } from "../lib/modelConfig";
import type {
  BotAbilities,
  BotInput,
  BotRoutineInput,
  BotView,
  McpServerView,
  ModelProvider,
  ModelRef,
  ScheduleKind,
} from "../lib/types";
import { EMPTY_BOT_ABILITIES } from "../lib/types";
import { cn, errorMessage } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";
import { resolveWorkspaceIcon } from "./WorkspaceIcon";

const AVATAR_PRESETS = [
  { icon: "palette", color: "#d9589a" },
  { icon: "camera", color: "#f08a3c" },
  { icon: "book", color: "#3b82f6" },
  { icon: "briefcase", color: "#e6a23c" },
  { icon: "flask", color: "#5865f2" },
  { icon: "bird", color: "#2fb8a6" },
  { icon: "bug", color: "#8b8f98" },
  { icon: "rocket", color: "#a78bfa" },
];

interface RoutineForm extends BotRoutineInput {
  key: string;
}

interface FormState {
  name: string;
  title: string;
  icon: string;
  color: string;
  persona: string;
  workspaceId: string | null;
  abilities: BotAbilities;
  models: ModelRef[];
  defaultModel: ModelRef | null;
  imageModel: ModelRef | null;
  videoModel: ModelRef | null;
  enabled: boolean;
  routines: RoutineForm[];
}

function defaultModelPreset(
  settings: { activeProviderId?: string | null; model?: string } | undefined,
  providers: ModelProvider[],
): ModelRef | null {
  const providerId = settings?.activeProviderId;
  const modelId = settings?.model;
  if (
    providerId &&
    modelId &&
    providers.some((provider) => provider.id === providerId && provider.modelIds.includes(modelId))
  ) {
    return { providerId, modelId };
  }
  for (const provider of providers) {
    const found = provider.modelIds.find(
      (id) => resolveModelConfig(provider.modelConfigs[id], provider.baseUrl).kind === "chat",
    );
    if (found) return { providerId: provider.id, modelId: found };
  }
  return null;
}

let routineKeySeed = 0;
function nextRoutineKey(): string {
  routineKeySeed += 1;
  return `routine-${Date.now()}-${routineKeySeed}`;
}

function toRoutineForm(routine: BotRoutineInput & { id?: string }): RoutineForm {
  return {
    key: routine.id ?? nextRoutineKey(),
    id: routine.id,
    name: routine.name,
    prompt: routine.prompt,
    scheduleKind: routine.scheduleKind,
    scheduleValue: routine.scheduleValue,
    timezone: routine.timezone,
    expiresAt: routine.expiresAt,
    enabled: routine.enabled,
  };
}

function initialForm(
  view: BotView | null,
  addRoutine: boolean,
  preset: ModelRef | null,
): FormState {
  if (view) {
    const routines = view.routines.map((routine) => toRoutineForm({ ...routine }));
    if (addRoutine) routines.push(toRoutineForm(emptyRoutineInput()));
    const models = view.bot.models ?? [];
    const defaultModel =
      view.bot.defaultModel ?? models[0] ?? (models.length === 0 ? preset : null);
    return {
      name: view.bot.name,
      title: view.bot.title,
      icon: view.bot.icon || "bot",
      color: view.bot.color || "#3b82f6",
      persona: view.bot.persona,
      workspaceId: view.bot.workspaceId,
      abilities: {
        ...EMPTY_BOT_ABILITIES,
        ...view.bot.abilities,
        skills: [...view.bot.abilities.skills],
        connectors: [...view.bot.abilities.connectors],
      },
      models: models.length > 0 ? models : preset ? [preset] : [],
      defaultModel,
      imageModel: view.bot.imageModel ?? null,
      videoModel: view.bot.videoModel ?? null,
      enabled: view.bot.enabled,
      routines,
    };
  }
  return {
    name: "",
    title: "",
    icon: "bot",
    color: "#3b82f6",
    persona: "",
    workspaceId: null,
    abilities: { ...EMPTY_BOT_ABILITIES, skills: [], connectors: [] },
    models: preset ? [preset] : [],
    defaultModel: preset,
    imageModel: null,
    videoModel: null,
    enabled: true,
    routines: [],
  };
}

function modelRefFromKey(key: string): ModelRef | null {
  if (!key) return null;
  const separator = key.indexOf(":");
  if (separator <= 0) return null;
  return { providerId: key.slice(0, separator), modelId: key.slice(separator + 1) };
}

function AbilitySwitch({ on }: { on: boolean }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        "relative inline-block h-[18px] w-8 shrink-0 rounded-full transition-colors",
        on ? "bg-brand" : "bg-line-strong",
      )}
    >
      <span
        className={cn(
          "absolute top-[2px] size-3.5 rounded-full bg-white shadow-sm transition-all",
          on ? "left-[16px]" : "left-[2px]",
        )}
      />
    </span>
  );
}

export function BotDialog({
  view,
  addRoutine = false,
  onClose,
  onSaved,
}: {
  view: BotView | null;
  addRoutine?: boolean;
  onClose: () => void;
  onSaved: (view: BotView) => void;
}) {
  const bootstrap = useAppStore((state) => state.bootstrap);
  const workspaces = bootstrap?.workspaces ?? [];
  const skills = bootstrap?.skills ?? [];
  const modelProviders = useAppStore((state) => state.modelProviders);
  const loadModelProviders = useAppStore((state) => state.loadModelProviders);
  const mediaProviders = useAppStore((state) => state.mediaProviders);
  const loadMediaProviders = useAppStore((state) => state.loadMediaProviders);
  const showToast = useAppStore((state) => state.showToast);
  const [form, setForm] = useState<FormState>(() =>
    initialForm(view, addRoutine, defaultModelPreset(bootstrap?.settings, modelProviders)),
  );
  const [templateId, setTemplateId] = useState<string>(view ? "custom" : "blank");
  const [servers, setServers] = useState<McpServerView[]>([]);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    void loadModelProviders();
    void loadMediaProviders();
  }, [loadModelProviders, loadMediaProviders]);

  useEffect(() => {
    let cancelled = false;
    api
      .listMcpServers()
      .then((items) => {
        if (!cancelled) setServers(items.filter((server) => server.enabled));
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  const chatModels = useMemo(
    () =>
      modelProviders.flatMap((provider) =>
        provider.modelIds
          .filter(
            (modelId) =>
              resolveModelConfig(provider.modelConfigs[modelId], provider.baseUrl).kind === "chat",
          )
          .map((modelId) => ({
            key: `${provider.id}:${modelId}`,
            providerId: provider.id,
            providerName: provider.name,
            modelId,
            label: modelDisplayName(provider, modelId),
          })),
      ),
    [modelProviders],
  );

  const mediaModels = useMemo(() => {
    const entries = mediaProviders.flatMap((provider) =>
      provider.modelIds.map((modelId) => ({
        kind: provider.kind,
        key: `${provider.id}:${modelId}`,
        providerId: provider.id,
        modelId,
        label: modelDisplayName(provider, modelId),
      })),
    );
    return {
      image: entries.filter((item) => item.kind === "image"),
      video: entries.filter((item) => item.kind === "video"),
    };
  }, [mediaProviders]);

  const availableSkills = skills.filter((skill) => skill.enabled);
  const availableServers = servers;

  const update = <K extends keyof FormState>(key: K, value: FormState[K]) =>
    setForm((current) => ({ ...current, [key]: value }));

  const updateAbilities = (patch: Partial<BotAbilities>) =>
    setForm((current) => ({ ...current, abilities: { ...current.abilities, ...patch } }));

  const toggleAbility = (id: BotAbilityId) => {
    if (id === "skills") {
      if (form.abilities.skills.length > 0) {
        updateAbilities({ skills: [] });
        return;
      }
      if (availableSkills.length === 0) {
        showToast("请先在「设置 → 技能」中启用技能", "info");
        return;
      }
      updateAbilities({ skills: availableSkills.map((skill) => skill.id) });
      return;
    }
    if (id === "connectors") {
      if (form.abilities.connectors.length > 0) {
        updateAbilities({ connectors: [] });
        return;
      }
      if (availableServers.length === 0) {
        showToast("请先在「设置 → MCP 服务」中添加并启用连接器", "info");
        return;
      }
      updateAbilities({ connectors: availableServers.map((server) => server.id) });
      return;
    }
    updateAbilities({ [id]: !form.abilities[id] } as Partial<BotAbilities>);
  };

  const toggleSelection = (id: "skills" | "connectors", itemId: string) => {
    const current = form.abilities[id];
    const next = current.includes(itemId)
      ? current.filter((value) => value !== itemId)
      : [...current, itemId];
    updateAbilities({ [id]: next } as Partial<BotAbilities>);
  };

  const toggleModel = (providerId: string, modelId: string) => {
    const ref: ModelRef = { providerId, modelId };
    setForm((current) => {
      if (current.models.some((model) => sameModelRef(model, ref))) {
        const models = current.models.filter((model) => !sameModelRef(model, ref));
        const defaultModel = sameModelRef(current.defaultModel, ref)
          ? (models[0] ?? null)
          : current.defaultModel;
        return { ...current, models, defaultModel };
      }
      const models = [...current.models, ref];
      return { ...current, models, defaultModel: current.defaultModel ?? ref };
    });
  };

  const applyTemplate = (id: string) => {
    setTemplateId(id);
    if (id === "blank") {
      setForm((current) => ({
        ...initialForm(null, false, current.defaultModel),
        workspaceId: current.workspaceId,
        models: current.models,
        defaultModel: current.defaultModel,
      }));
      return;
    }
    const template = BOT_TEMPLATES.find((item) => item.id === id);
    if (!template) return;
    setForm((current) => ({
      name: template.name,
      title: template.title,
      icon: template.icon,
      color: template.color,
      persona: template.persona,
      workspaceId: current.workspaceId,
      abilities: {
        image: Boolean(template.abilities.image),
        video: Boolean(template.abilities.video),
        web: Boolean(template.abilities.web),
        browser: Boolean(template.abilities.browser),
        computer: Boolean(template.abilities.computer),
        skills: [],
        connectors: [],
      },
      models: current.models,
      defaultModel: current.defaultModel,
      imageModel: current.imageModel,
      videoModel: current.videoModel,
      enabled: true,
      routines: template.routine
        ? [
            toRoutineForm({
              ...emptyRoutineInput(),
              ...template.routine,
            }),
          ]
        : [],
    }));
  };

  const updateRoutine = <K extends keyof RoutineForm>(key: string, field: K, value: RoutineForm[K]) =>
    setForm((current) => ({
      ...current,
      routines: current.routines.map((routine) =>
        routine.key === key ? { ...routine, [field]: value } : routine,
      ),
    }));

  const addRoutineRow = () =>
    setForm((current) => ({
      ...current,
      routines: [...current.routines, toRoutineForm(emptyRoutineInput())],
    }));

  const removeRoutineRow = (key: string) =>
    setForm((current) => ({
      ...current,
      routines: current.routines.filter((routine) => routine.key !== key),
    }));

  const save = async () => {
    const name = form.name.trim();
    if (!name) {
      setError("请填写机器人名称");
      return;
    }
    if (form.routines.some((routine) => !routine.name.trim() || !routine.prompt.trim())) {
      setError("请填写每条日程的名称和任务说明");
      return;
    }
    if (!form.defaultModel) {
      setError("请选择默认模型");
      return;
    }
    if (!form.models.some((model) => sameModelRef(model, form.defaultModel))) {
      setError("默认模型必须在已绑定的模型中");
      return;
    }
    setSaving(true);
    setError("");
    try {
      const input: BotInput = {
        id: view?.bot.id,
        name,
        title: form.title.trim(),
        icon: form.icon,
        color: form.color,
        persona: form.persona,
        workspaceId: form.workspaceId,
        abilities: form.abilities,
        models: form.models,
        defaultModel: form.defaultModel,
        imageModel:
          form.abilities.image && mediaModels.image.some((item) => sameModelRef(form.imageModel, item))
            ? form.imageModel
            : null,
        videoModel:
          form.abilities.video && mediaModels.video.some((item) => sameModelRef(form.videoModel, item))
            ? form.videoModel
            : null,
        enabled: form.enabled,
        routines: form.routines.map((routine) => ({
          id: routine.id,
          name: routine.name.trim(),
          prompt: routine.prompt.trim(),
          scheduleKind: routine.scheduleKind,
          scheduleValue: routine.scheduleValue,
          timezone: routine.timezone,
          expiresAt: routine.expiresAt,
          enabled: routine.enabled,
        })),
      };
      const saved = await api.saveBot(input);
      onSaved(saved);
      onClose();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setSaving(false);
    }
  };

  const AvatarIcon = resolveWorkspaceIcon(form.icon);
  const skillsOn = abilityEnabled(form.abilities, "skills");
  const connectorsOn = abilityEnabled(form.abilities, "connectors");

  return (
    <Modal onClose={onClose} className="max-w-[920px]">
      <div className="overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_28px_80px_-35px_rgba(15,23,42,0.5)]">
        <header className="flex items-start justify-between px-6 pb-4 pt-5">
          <div>
            <h2 className="text-[17px] font-semibold leading-6">
              {view ? "编辑机器人" : "新建机器人"}
            </h2>
            <p className="mt-1 text-[12px] text-muted">设定身份、能力与日程，交给它长期负责。</p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="关闭"
            className="rounded-lg p-1.5 text-muted hover:bg-canvas"
          >
            <X className="size-4" />
          </button>
        </header>
        <div className="grid max-h-[min(70vh,640px)] grid-cols-2 overflow-y-auto border-y border-line">
          <div className="relative min-h-[478px] border-r border-line p-5 pb-16">
            {!view && (
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="mr-1 text-[11px] text-faint">模板</span>
                {[{ id: "blank", name: "空白" }, ...BOT_TEMPLATES.map((item) => ({ id: item.id, name: item.title }))].map(
                  (item) => (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => applyTemplate(item.id)}
                      className={cn(
                        "rounded-lg border px-2 py-1 text-[11px] font-medium transition",
                        templateId === item.id
                          ? "border-brand/30 bg-brand-soft text-brand-strong"
                          : "border-line text-muted hover:bg-canvas hover:text-ink",
                      )}
                    >
                      {item.name}
                    </button>
                  ),
                )}
              </div>
            )}
            <div className={cn("flex items-center gap-3", !view && "mt-5")}>
              <span
                className="flex size-11 shrink-0 items-center justify-center rounded-2xl"
                style={{ backgroundColor: `${form.color}1f`, color: form.color }}
              >
                <AvatarIcon className="size-[21px]" strokeWidth={1.8} />
              </span>
              <div className="min-w-0 flex-1">
                <input
                  value={form.name}
                  maxLength={24}
                  onChange={(event) => update("name", event.target.value)}
                  placeholder="机器人名称"
                  aria-label="机器人名称"
                  className="w-full border-b border-line bg-transparent pb-2 text-[15px] font-semibold outline-none placeholder:text-faint"
                />
                <input
                  value={form.title}
                  maxLength={24}
                  onChange={(event) => update("title", event.target.value)}
                  placeholder="职位，如 视觉设计师"
                  aria-label="职位"
                  className="mt-2.5 w-full bg-transparent text-[12px] text-muted outline-none placeholder:text-faint"
                />
              </div>
            </div>
            <div className="mt-4 flex items-center gap-1.5">
              {AVATAR_PRESETS.map((preset) => {
                const Icon = resolveWorkspaceIcon(preset.icon);
                const selected = form.icon === preset.icon;
                return (
                  <button
                    key={preset.icon}
                    type="button"
                    aria-label={`选择头像 ${preset.icon}`}
                    onClick={() => {
                      update("icon", preset.icon);
                      update("color", preset.color);
                    }}
                    className={cn(
                      "flex size-7 items-center justify-center rounded-lg transition",
                      selected && "ring-2 ring-brand/45 ring-offset-2 ring-offset-surface",
                    )}
                    style={{ backgroundColor: `${preset.color}1f`, color: preset.color }}
                  >
                    <Icon className="size-3.5" strokeWidth={1.9} />
                  </button>
                );
              })}
            </div>
            <textarea
              value={form.persona}
              onChange={(event) => update("persona", event.target.value)}
              placeholder={"# 角色\n你是谁、负责什么\n\n# 工作方式\n做事方法与交付标准"}
              aria-label="角色设定"
              className="mt-4 min-h-[228px] w-full resize-none bg-transparent text-[13px] leading-7 outline-none placeholder:text-faint"
            />
            <label className="absolute inset-x-0 bottom-0 flex items-center gap-2 border-t border-dashed border-line px-5 py-3 text-[12px] text-muted">
              默认工作区
              <select
                value={form.workspaceId ?? ""}
                onChange={(event) => update("workspaceId", event.target.value || null)}
                aria-label="默认工作区"
                className="min-w-0 flex-1 bg-transparent font-medium text-ink outline-none"
              >
                <option value="">不指定</option>
                {workspaces.map((workspace) => (
                  <option key={workspace.id} value={workspace.id}>
                    {workspace.name}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <div className="space-y-5 p-5 text-[12.5px]">
            <section>
              <h3 className="mb-2 font-semibold">模型</h3>
              {chatModels.length === 0 ? (
                <p className="text-[11.5px] leading-5 text-faint">
                  尚未配置模型，请先在设置中添加对话模型。
                </p>
              ) : (
                <>
                  <div className="flex flex-wrap gap-1.5">
                    {chatModels.map((option) => {
                      const checked = form.models.some((model) =>
                        sameModelRef(model, { providerId: option.providerId, modelId: option.modelId }),
                      );
                      return (
                        <button
                          key={option.key}
                          type="button"
                          aria-pressed={checked}
                          title={`${option.providerName} · ${option.modelId}`}
                          onClick={() => toggleModel(option.providerId, option.modelId)}
                          className={cn(
                            "rounded-lg border px-2 py-1 text-[11px] transition",
                            checked
                              ? "border-brand/30 bg-brand-soft font-medium text-brand-strong"
                              : "border-line text-muted hover:bg-canvas",
                          )}
                        >
                          {option.label}
                        </button>
                      );
                    })}
                  </div>
                  <label className="mt-2 flex items-center gap-2 text-[11.5px] text-muted">
                    默认模型
                    <select
                      value={
                        form.defaultModel
                          ? String(
                              form.models.findIndex((model) =>
                                sameModelRef(model, form.defaultModel),
                              ),
                            )
                          : ""
                      }
                      onChange={(event) => {
                        const index = Number(event.target.value);
                        update("defaultModel", form.models[index] ?? null);
                      }}
                      aria-label="默认模型"
                      disabled={form.models.length === 0}
                      className="min-w-0 flex-1 rounded-lg border border-line bg-surface px-2 py-1 text-[11.5px] text-ink outline-none disabled:opacity-50"
                    >
                      {form.models.length === 0 && <option value="">请先选择模型</option>}
                      {form.models.map((model, index) => (
                        <option key={modelRefKey(model)} value={String(index)}>
                          {modelRefLabel(model, modelProviders)}
                        </option>
                      ))}
                    </select>
                  </label>
                </>
              )}
              {(["image", "video"] as const).map((kind) => {
                if (!form.abilities[kind]) return null;
                const entries = mediaModels[kind];
                const field = kind === "image" ? "imageModel" : "videoModel";
                const current = form[field];
                const currentKey = entries.some((item) => sameModelRef(current, item))
                  ? modelRefKey(current!)
                  : "";
                const labelText = kind === "image" ? "生图模型" : "生视频模型";
                return (
                  <label
                    key={kind}
                    className="mt-2 flex items-center gap-2 text-[11.5px] text-muted"
                  >
                    {labelText}
                    {entries.length === 0 ? (
                      <span className="min-w-0 flex-1 text-[11px] text-faint">
                        未配置，可在设置 → 图视频生成 中添加
                      </span>
                    ) : (
                      <select
                        value={currentKey}
                        aria-label={labelText}
                        onChange={(event) =>
                          update(field, modelRefFromKey(event.target.value))
                        }
                        className="min-w-0 flex-1 rounded-lg border border-line bg-surface px-2 py-1 text-[11.5px] text-ink outline-none"
                      >
                        <option value="">跟随全局默认</option>
                        {entries.map((item) => (
                          <option key={item.key} value={item.key}>
                            {item.label}
                          </option>
                        ))}
                      </select>
                    )}
                  </label>
                );
              })}
            </section>

            <section>
              <h3 className="mb-2 font-semibold">特殊能力</h3>
              <div className="grid grid-cols-2 gap-1.5">
                {ABILITY_ORDER.map((id) => {
                  const Icon = ABILITY_ICONS[id];
                  const on = abilityEnabled(form.abilities, id);
                  const count = abilityCount(form.abilities, id);
                  return (
                    <button
                      key={id}
                      type="button"
                      role="switch"
                      aria-checked={on}
                      aria-label={`${ABILITY_LABELS[id].label}能力`}
                      onClick={() => toggleAbility(id)}
                      className={cn(
                        "flex items-center justify-between gap-2 rounded-xl border px-2.5 py-2 text-left transition",
                        on ? "border-brand/25 bg-brand-soft/40" : "border-line hover:bg-canvas",
                        id === "connectors" && "col-span-2",
                      )}
                    >
                      <span
                        className={cn(
                          "flex min-w-0 items-center gap-1.5 text-[12px]",
                          on ? "font-medium text-ink" : "text-muted",
                        )}
                      >
                        <Icon
                          className={cn("size-3.5 shrink-0", on ? "text-brand" : "text-faint")}
                          strokeWidth={1.9}
                        />
                        <span className="truncate">{ABILITY_LABELS[id].label}</span>
                        {count && <span className="shrink-0 text-[10.5px] text-faint">{count}</span>}
                      </span>
                      <AbilitySwitch on={on} />
                    </button>
                  );
                })}
              </div>
              {skillsOn && (
                <div className="mt-2 rounded-xl border border-line p-2.5">
                  <div className="mb-1.5 text-[11px] font-medium text-faint">已选技能</div>
                  <div className="flex flex-wrap gap-1.5">
                    {availableSkills.map((skill) => {
                      const checked = form.abilities.skills.includes(skill.id);
                      return (
                        <button
                          key={skill.id}
                          type="button"
                          aria-pressed={checked}
                          onClick={() => toggleSelection("skills", skill.id)}
                          className={cn(
                            "rounded-lg border px-2 py-1 text-[11px] transition",
                            checked
                              ? "border-brand/30 bg-brand-soft font-medium text-brand-strong"
                              : "border-line text-muted hover:bg-canvas",
                          )}
                        >
                          {skill.name}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
              {connectorsOn && (
                <div className="mt-2 rounded-xl border border-line p-2.5">
                  <div className="mb-1.5 text-[11px] font-medium text-faint">已选连接器</div>
                  <div className="flex flex-wrap gap-1.5">
                    {availableServers.map((server) => {
                      const checked = form.abilities.connectors.includes(server.id);
                      return (
                        <button
                          key={server.id}
                          type="button"
                          aria-pressed={checked}
                          onClick={() => toggleSelection("connectors", server.id)}
                          className={cn(
                            "rounded-lg border px-2 py-1 text-[11px] transition",
                            checked
                              ? "border-brand/30 bg-brand-soft font-medium text-brand-strong"
                              : "border-line text-muted hover:bg-canvas",
                          )}
                        >
                          {server.name}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
              <p className="mt-2 text-[11px] leading-5 text-faint">
                开启的能力在自动运行时自动放行，其余操作仍按权限规则处理。
              </p>
            </section>

            <section>
              <h3 className="mb-2 font-semibold">自动日程</h3>
              <div className="space-y-2">
                {form.routines.map((routine) => (
                  <div key={routine.key} className="rounded-xl border border-line p-3">
                    <div className="flex items-center gap-2">
                      <input
                        value={routine.name}
                        maxLength={40}
                        onChange={(event) => updateRoutine(routine.key, "name", event.target.value)}
                        placeholder="日程名称，如 每日海报"
                        aria-label="日程名称"
                        className="min-w-0 flex-1 bg-transparent text-[12.5px] font-medium outline-none placeholder:text-faint"
                      />
                      <AbilitySwitch on={routine.enabled} />
                      <button
                        type="button"
                        aria-label="删除日程"
                        onClick={() => removeRoutineRow(routine.key)}
                        className="rounded-lg p-1 text-faint transition hover:bg-danger-soft hover:text-danger"
                      >
                        <Trash2 className="size-3.5" strokeWidth={1.8} />
                      </button>
                    </div>
                    <textarea
                      value={routine.prompt}
                      onChange={(event) => updateRoutine(routine.key, "prompt", event.target.value)}
                      placeholder="希望它完成什么？交付什么？"
                      aria-label="日程任务说明"
                      className="mt-1.5 min-h-[52px] w-full resize-none bg-transparent text-[12px] leading-5 text-ink-soft outline-none placeholder:text-faint"
                    />
                    <div className="mt-1.5 flex items-center gap-2 border-t border-line pt-2.5">
                      <select
                        value={routine.scheduleKind}
                        aria-label="执行周期"
                        onChange={(event) =>
                          updateRoutine(
                            routine.key,
                            "scheduleKind",
                            event.target.value as ScheduleKind,
                          )
                        }
                        className="rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] text-ink outline-none"
                      >
                        {SCHEDULE_KIND_OPTIONS.map((option) => (
                          <option key={option.value} value={option.value}>
                            {option.label}
                          </option>
                        ))}
                      </select>
                      {routine.scheduleKind === "interval" ? (
                        <input
                          type="number"
                          min={60}
                          value={routine.scheduleValue}
                          onChange={(event) =>
                            updateRoutine(routine.key, "scheduleValue", event.target.value)
                          }
                          aria-label="间隔秒数"
                          placeholder="秒"
                          className="w-24 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] tabular-nums outline-none"
                        />
                      ) : (
                        <input
                          type={
                            routine.scheduleKind === "once" ? "datetime-local" : "time"
                          }
                          value={routine.scheduleValue}
                          onChange={(event) =>
                            updateRoutine(routine.key, "scheduleValue", event.target.value)
                          }
                          aria-label="执行时间"
                          className="min-w-0 flex-1 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-[12px] tabular-nums outline-none"
                        />
                      )}
                    </div>
                    <div className="mt-2 flex items-center gap-2 text-[11px] text-faint">
                      <span>时区</span>
                      <input
                        value={routine.timezone}
                        onChange={(event) =>
                          updateRoutine(routine.key, "timezone", event.target.value)
                        }
                        aria-label="时区"
                        placeholder="Asia/Shanghai"
                        className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-faint"
                      />
                      <span>到期</span>
                      <input
                        type="date"
                        value={routine.expiresAt ?? ""}
                        onChange={(event) =>
                          updateRoutine(routine.key, "expiresAt", event.target.value || null)
                        }
                        aria-label="到期日期"
                        className="rounded-lg border border-line bg-surface px-1.5 py-0.5 text-[11px] text-ink outline-none"
                      />
                    </div>
                  </div>
                ))}
              </div>
              <button
                type="button"
                onClick={addRoutineRow}
                className="mt-2 flex w-full items-center justify-center gap-1.5 rounded-xl border border-dashed border-line-strong py-2 text-[11.5px] font-medium text-muted transition hover:bg-canvas hover:text-ink"
              >
                <Plus className="size-3.5" strokeWidth={2} />
                添加日程
              </button>
            </section>
          </div>
        </div>
        {error && <p className="px-6 pt-3 text-[12px] text-danger">{error}</p>}
        <footer className="flex justify-end gap-2 px-6 py-4">
          <button
            type="button"
            onClick={onClose}
            className="rounded-xl px-4 py-2 text-[12.5px] font-medium text-muted hover:bg-canvas"
          >
            取消
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={() => void save()}
            className="rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white hover:bg-brand-strong disabled:opacity-50"
          >
            {saving ? "保存中…" : view ? "保存" : "创建"}
          </button>
        </footer>
      </div>
    </Modal>
  );
}
