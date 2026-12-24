// Builds src-tauri/resources/model_catalog.json from models.dev.
// Usage: node scripts/build-model-catalog.mjs [path-to-api.json]
import { writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SOURCE = "https://models.dev/api.json";
const OUT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../src-tauri/resources/model_catalog.json",
);

const EFFORTS = ["minimal", "low", "medium", "high", "xhigh", "max"];
const BLOCKED = new Set(["github-copilot"]);

// Providers whose models.dev entry omits `api` because the endpoint lives in the SDK.
const DEFAULT_ENDPOINTS = {
  openai: { api: "https://api.openai.com/v1", apiType: "responses" },
  anthropic: { api: "https://api.anthropic.com", apiType: "anthropic_messages" },
  xai: { api: "https://api.x.ai/v1", apiType: "chat_completions" },
  groq: { api: "https://api.groq.com/openai/v1", apiType: "chat_completions" },
  mistral: { api: "https://api.mistral.ai/v1", apiType: "chat_completions" },
  togetherai: { api: "https://api.together.xyz/v1", apiType: "chat_completions" },
  deepinfra: { api: "https://api.deepinfra.com/v1/openai", apiType: "chat_completions" },
  cerebras: { api: "https://api.cerebras.ai/v1", apiType: "chat_completions" },
  aihubmix: { api: "https://aihubmix.com/v1", apiType: "chat_completions" },
  venice: { api: "https://api.venice.ai/api/v1", apiType: "chat_completions" },
};

function resolveEndpoint(provider) {
  const npm = String(provider.npm ?? "");
  const preset = DEFAULT_ENDPOINTS[provider.id];
  const api = provider.api || preset?.api;
  if (!api) return null;
  if (preset) return preset;
  if (npm.includes("openai-compatible")) return { api, apiType: "chat_completions" };
  if (npm.includes("anthropic")) return { api, apiType: "anthropic_messages" };
  return null;
}

function modelEfforts(model) {
  const values = new Set();
  for (const option of model.reasoning_options ?? []) {
    if (option?.type !== "effort") continue;
    for (const value of option.values ?? []) values.add(value);
  }
  return EFFORTS.filter((effort) => values.has(effort));
}

function convertModel(model) {
  if ((model.type ?? "chat") !== "chat") return null;
  if (model.status === "deprecated") return null;
  if (!model.tool_call) return null;
  return {
    id: model.id,
    name: model.name || model.id,
    vision: (model.modalities?.input ?? []).includes("image"),
    reasoning: Boolean(model.reasoning),
    context: model.limit?.context ?? 0,
    efforts: modelEfforts(model),
  };
}

function convertProvider(provider) {
  if (BLOCKED.has(provider.id)) return null;
  const endpoint = resolveEndpoint(provider);
  if (!endpoint) return null;
  const models = Object.values(provider.models ?? {})
    .map(convertModel)
    .filter(Boolean);
  if (models.length === 0) return null;
  return {
    id: provider.id,
    name: provider.name || provider.id,
    apiType: endpoint.apiType,
    baseUrl: endpoint.api,
    models,
  };
}

const input = process.argv[2];
const raw = input
  ? await (await import("node:fs/promises")).readFile(input, "utf8")
  : await (await fetch(SOURCE)).text();
const catalog = JSON.parse(raw);
const providers = Object.values(catalog)
  .map(convertProvider)
  .filter(Boolean)
  .sort((a, b) => a.name.localeCompare(b.name, "en"));

const output = {
  source: SOURCE,
  updatedAt: new Date().toISOString().slice(0, 10),
  providers,
};
const json = JSON.stringify(output);
await writeFile(OUT, json);
console.log(
  `providers: ${providers.length}, models: ${providers.reduce((sum, p) => sum + p.models.length, 0)}, bytes: ${json.length}`,
);
