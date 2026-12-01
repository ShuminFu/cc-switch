/**
 * Registry → per-app preset projections (REF-18).
 *
 * Each `toXxxPreset(name)` builds one app's preset for a registry vendor from
 * its protocol endpoints, models and per-app defaults, then applies the entry's
 * `overrides[app]` patch. `presetList(app, order)` assembles an app's preset
 * array: the given order (registry names and the app's own hand-written
 * presets), with every other registry vendor the app can use inserted before
 * the trailing custom templates — so a new vendor reaches every compatible app
 * from its one registry entry.
 *
 * This module holds no preset arrays (only type imports from the preset files),
 * so the preset files can import it without an import cycle.
 */
import type { CodexCatalogModel } from "../../types";
import type {
  ProviderPreset,
  TemplateValueConfig,
} from "../claudeProviderPresets";
import type {
  ClaudeDesktopProviderPreset,
  ClaudeDesktopRoutePreset,
} from "../claudeDesktopProviderPresets";
import type { CodexProviderPreset } from "../codexProviderPresets";
import type { GeminiProviderPreset } from "../geminiProviderPresets";
import type { HermesProviderPreset } from "../hermesProviderPresets";
import type { OpenClawProviderPreset } from "../openclawProviderPresets";
import type { OpenCodeProviderPreset } from "../opencodeProviderPresets";
import { apiKeyTemplate } from "../presetTemplates";
import {
  VENDORS,
  VENDOR_META_KEYS,
  type ClaudeDesktopDefaults,
  type JsonPatch,
  type ModelRef,
  type ModelSpec,
  type OpenCodeDefaults,
  type VendorApp,
  type VendorEntry,
  type VendorProtocol,
} from "./registry";

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

const isPlainObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** Apply a registry patch: objects merge, other values replace, `null` removes. */
export function applyPatch<T>(target: T, patch: JsonPatch | undefined): T {
  if (!patch) return target;
  const out = target as unknown as Record<string, unknown>;
  for (const [key, value] of Object.entries(patch)) {
    if (value === null) {
      delete out[key];
    } else if (isPlainObject(value) && isPlainObject(out[key])) {
      applyPatch(out[key], value as JsonPatch);
    } else {
      out[key] = clone(value);
    }
  }
  return target;
}

/** Drop keys whose value is `undefined` (presets never carry them). */
function compact<T extends object>(value: T): T {
  for (const key of Object.keys(value) as (keyof T)[]) {
    if (value[key] === undefined) delete value[key];
  }
  return value;
}

export function vendorEntry(name: string): VendorEntry {
  const entry = (VENDORS as Record<string, VendorEntry>)[name];
  if (!entry) throw new Error(`"${name}" is not a registry vendor`);
  return entry;
}

function metaOf(entry: VendorEntry): Record<string, unknown> {
  const meta: Record<string, unknown> = {};
  for (const key of VENDOR_META_KEYS) {
    if (entry[key] !== undefined) meta[key] = clone(entry[key]);
  }
  return meta;
}

/** Codex / Hermes provider id; derived from the name when not given. */
export function providerIdOf(name: string, entry: VendorEntry): string {
  return (
    entry.providerId ??
    name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "_")
      .replace(/^_+|_+$/g, "")
  );
}

const SPEC_KEYS = [
  "name",
  "contextWindow",
  "maxTokens",
  "reasoning",
  "input",
  "cost",
  "alias",
  "compat",
] as const satisfies readonly Exclude<keyof ModelSpec, "id">[];

/** A model as an app uses it: registry spec + per-app ref, plus app extras. */
interface ResolvedModel {
  spec: ModelSpec;
  extras: Record<string, unknown>;
}

function resolveModels(
  entry: VendorEntry,
  refs: ModelRef[] | undefined,
): ResolvedModel[] {
  const specs = entry.models ?? [];
  const list = refs ?? specs.map((m) => m.id);
  return list.map((ref) => {
    const id = typeof ref === "string" ? ref : ref.id;
    const spec = clone(
      specs.find((m) => m.id === id) ?? { id },
    ) as unknown as Record<string, unknown>;
    const extras: Record<string, unknown> = {};
    if (typeof ref !== "string") {
      for (const [key, value] of Object.entries(ref)) {
        if (key === "id") continue;
        if ((SPEC_KEYS as readonly string[]).includes(key)) {
          if (value === null) delete spec[key];
          else spec[key] = clone(value);
        } else {
          extras[key] = clone(value);
        }
      }
    }
    return { spec: spec as unknown as ModelSpec, extras };
  });
}

/** Protocols each app can use, in order of preference. */
const APP_PROTOCOLS: Record<
  Exclude<VendorApp, "claudeDesktop" | "opencode">,
  VendorProtocol[]
> = {
  claude: ["anthropic"],
  codex: ["openaiResponses", "openaiChat"],
  gemini: ["gemini"],
  openclaw: ["openaiChat", "anthropic", "openaiResponses"],
  hermes: ["openaiChat", "anthropic", "openaiResponses"],
};

function pickProtocol<P extends VendorProtocol>(
  entry: VendorEntry,
  app: keyof typeof APP_PROTOCOLS,
  explicit: P | undefined,
): P {
  if (explicit) return explicit;
  const found = APP_PROTOCOLS[app].find((p) => entry.endpoints?.[p]);
  return (found ?? APP_PROTOCOLS[app][0]) as P;
}

const baseUrlOf = (entry: VendorEntry, protocol: VendorProtocol) =>
  entry.endpoints?.[protocol]?.baseUrl ?? "";

const candidatesOf = (entry: VendorEntry, protocol: VendorProtocol) => {
  const list = entry.endpoints?.[protocol]?.endpointCandidates;
  return list ? [...list] : undefined;
};

/** Apps whose protocols the vendor's endpoints cover. */
export function compatibleApps(entry: VendorEntry): VendorApp[] {
  const has = (app: keyof typeof APP_PROTOCOLS) =>
    APP_PROTOCOLS[app].some((p) => entry.endpoints?.[p]);
  const apps: VendorApp[] = [];
  if (has("claude") || entry.defaults?.claude?.protocol) {
    apps.push("claude", "claudeDesktop");
  }
  if (has("codex")) apps.push("codex");
  if (has("gemini")) apps.push("gemini");
  if (has("openclaw")) apps.push("openclaw", "opencode");
  if (has("hermes")) apps.push("hermes");
  return apps;
}

/** Apps the vendor is published to: `apps` when given, else every compatible app. */
export function vendorApps(entry: VendorEntry): VendorApp[] {
  return entry.apps ? [...entry.apps] : compatibleApps(entry);
}

// ---------------------------------------------------------------------------
// Claude Code
// ---------------------------------------------------------------------------

const CLAUDE_API_FORMAT: Record<
  VendorProtocol,
  ProviderPreset["apiFormat"] | undefined
> = {
  anthropic: undefined,
  openaiChat: "openai_chat",
  openaiResponses: "openai_responses",
  gemini: "gemini_native",
};

export function toClaudePreset(
  name: string,
  entry: VendorEntry = vendorEntry(name),
): ProviderPreset {
  const d = entry.defaults?.claude ?? {};
  const protocol = d.protocol ?? "anthropic";
  const env: Record<string, string> = {
    ANTHROPIC_BASE_URL: baseUrlOf(entry, protocol),
    ANTHROPIC_AUTH_TOKEN: "",
  };
  if (d.model) {
    env.ANTHROPIC_MODEL = d.model;
    env.ANTHROPIC_DEFAULT_HAIKU_MODEL = d.haiku ?? d.model;
    env.ANTHROPIC_DEFAULT_SONNET_MODEL = d.sonnet ?? d.model;
    env.ANTHROPIC_DEFAULT_OPUS_MODEL = d.opus ?? d.model;
  }
  const preset = compact({
    name,
    ...metaOf(entry),
    settingsConfig: { env },
    endpointCandidates: candidatesOf(entry, protocol),
    apiFormat: CLAUDE_API_FORMAT[protocol],
  }) as unknown as ProviderPreset;
  return applyPatch(preset, entry.overrides?.claude);
}

// ---------------------------------------------------------------------------
// Claude Desktop (projected from the Claude Code preset)
// ---------------------------------------------------------------------------

/**
 * Claude Desktop 3P fail-all 校验接受的角色名。Desktop 1.12603.1+ 起白名单
 * 纳入 fable（app.asar 内 ["sonnet","opus","haiku","fable","mythos"]，实测
 * 2026-06-13）；此前 1.6259.1 仅接受 sonnet/opus/haiku。mythos 官方未公开
 * 发布，暂不暴露给用户。所有预设工厂、表单角色下拉、后端
 * `next_catalog_safe_route_id` 都从此映射派生 routeId，避免散落硬编码。
 */
export const CLAUDE_DESKTOP_ROLE_ROUTE_IDS = {
  sonnet: "claude-sonnet-5",
  opus: "claude-opus-4-8",
  fable: "claude-fable-5",
  haiku: "claude-haiku-4-5",
} as const;

const passthroughRoutes = (supports1m: boolean): ClaudeDesktopRoutePreset[] =>
  [
    CLAUDE_DESKTOP_ROLE_ROUTE_IDS.sonnet,
    CLAUDE_DESKTOP_ROLE_ROUTE_IDS.opus,
    CLAUDE_DESKTOP_ROLE_ROUTE_IDS.haiku,
  ].map((routeId) => ({ routeId, upstreamModel: routeId, supports1m }));

const mappedRoutes = (
  sonnet: string,
  opus: string,
  haiku: string,
  supports1m: boolean,
): ClaudeDesktopRoutePreset[] => [
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.sonnet,
    upstreamModel: sonnet,
    supports1m,
  },
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.opus,
    upstreamModel: opus,
    supports1m,
  },
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.haiku,
    upstreamModel: haiku,
    supports1m,
  },
];

/**
 * 非 Claude 上游模型用此工厂：route ID 使用 Claude Desktop 能通过校验的
 * Sonnet/Opus/Haiku 路由，真实品牌名只写入 labelOverride 和 upstreamModel。
 */
const brandedRoutes = (
  sonnet: string,
  opus: string,
  haiku: string,
  supports1m: boolean,
): ClaudeDesktopRoutePreset[] => {
  const seenUpstream = new Set<string>();
  return mappedRoutes(sonnet, opus, haiku, supports1m)
    .map(({ routeId, upstreamModel }) => ({
      routeId,
      upstreamModel,
      labelOverride: upstreamModel,
      supports1m,
    }))
    .filter((route) => {
      if (seenUpstream.has(route.upstreamModel)) return false;
      seenUpstream.add(route.upstreamModel);
      return true;
    });
};

/**
 * Claude Code 预设 → Claude Desktop 预设。
 *
 * - 三个角色模型都为空：透传 Claude 路由（direct）
 * - 都是 `anthropic/claude-*`：映射到 Desktop 路由（direct）
 * - 其他（非 Claude 模型）：品牌路由，走本地代理（proxy）
 */
export function toClaudeDesktopPreset(
  preset: ProviderPreset,
  options: ClaudeDesktopDefaults = {},
): ClaudeDesktopProviderPreset {
  const env =
    (preset.settingsConfig as { env?: Record<string, string | undefined> })
      .env ?? {};
  const sonnet = env.ANTHROPIC_DEFAULT_SONNET_MODEL ?? "";
  const opus = env.ANTHROPIC_DEFAULT_OPUS_MODEL ?? "";
  const haiku = env.ANTHROPIC_DEFAULT_HAIKU_MODEL ?? "";
  const models = [sonnet, opus, haiku];
  const routes =
    options.routes ??
    (models.every((m) => !m)
      ? "passthrough"
      : models.every((m) => m.startsWith("anthropic/claude-"))
        ? "mapped"
        : "branded");
  const supports1m = options.supports1m ?? false;
  const modelRoutes =
    routes === "passthrough"
      ? passthroughRoutes(supports1m)
      : routes === "mapped"
        ? mappedRoutes(sonnet, opus, haiku, supports1m)
        : brandedRoutes(sonnet, opus, haiku, supports1m);

  return compact({
    name: preset.name,
    nameKey: preset.nameKey,
    websiteUrl: preset.websiteUrl,
    apiKeyUrl: preset.apiKeyUrl,
    category: preset.category,
    isPartner: preset.isPartner,
    primePartner: preset.primePartner,
    partnerPromotionKey: preset.partnerPromotionKey,
    baseUrl: env.ANTHROPIC_BASE_URL ?? "",
    apiKeyField: preset.apiKeyField,
    mode: options.mode ?? (routes === "branded" ? "proxy" : "direct"),
    apiFormat: preset.apiFormat ?? "anthropic",
    modelRoutes,
    providerType: preset.providerType,
    requiresOAuth: preset.requiresOAuth,
    endpointCandidates: preset.endpointCandidates
      ? [...preset.endpointCandidates]
      : undefined,
    theme: preset.theme ? { ...preset.theme } : undefined,
    icon: preset.icon,
    iconColor: preset.iconColor,
  } satisfies ClaudeDesktopProviderPreset);
}

export function toClaudeDesktopVendorPreset(
  name: string,
  entry: VendorEntry = vendorEntry(name),
): ClaudeDesktopProviderPreset {
  return applyPatch(
    toClaudeDesktopPreset(
      toClaudePreset(name, entry),
      entry.defaults?.claudeDesktop,
    ),
    entry.overrides?.claudeDesktop,
  );
}

// ---------------------------------------------------------------------------
// Codex
// ---------------------------------------------------------------------------

/** 生成第三方供应商的 auth.json */
export function generateThirdPartyAuth(
  apiKey: string,
): Record<string, unknown> {
  return { OPENAI_API_KEY: apiKey || "" };
}

/** 生成第三方供应商的 config.toml */
export function generateThirdPartyConfig(
  providerName: string,
  baseUrl: string,
  modelName = "gpt-5.5",
): string {
  const tomlString = (value: string) => JSON.stringify(value);

  return `model_provider = "custom"
model = ${tomlString(modelName)}
model_reasoning_effort = "high"
disable_response_storage = true

[model_providers.custom]
name = ${tomlString(providerName)}
base_url = ${tomlString(baseUrl)}
wire_api = "responses"
requires_openai_auth = true`;
}

function codexCatalogModel({ spec, extras }: ResolvedModel): CodexCatalogModel {
  return compact({
    model: spec.id,
    displayName: spec.name,
    contextWindow: spec.contextWindow,
    ...extras,
  });
}

export function toCodexPreset(
  name: string,
  entry: VendorEntry = vendorEntry(name),
): CodexProviderPreset {
  const d = entry.defaults?.codex ?? {};
  const protocol = pickProtocol(entry, "codex", d.protocol);
  const baseUrl = baseUrlOf(entry, protocol);
  const model = d.model ?? entry.models?.[0]?.id ?? "gpt-5.5";
  const catalog =
    d.catalog ??
    (protocol === "openaiChat"
      ? (entry.models ?? []).map((m) => m.id)
      : undefined);
  const preset = compact({
    name,
    ...metaOf(entry),
    auth: generateThirdPartyAuth(""),
    config: generateThirdPartyConfig(providerIdOf(name, entry), baseUrl, model),
    endpointCandidates: candidatesOf(entry, protocol),
    apiFormat: catalog
      ? protocol === "openaiChat"
        ? "openai_chat"
        : "openai_responses"
      : undefined,
    modelCatalog: catalog
      ? resolveModels(entry, catalog).map(codexCatalogModel)
      : undefined,
  }) as unknown as CodexProviderPreset;
  return applyPatch(preset, entry.overrides?.codex);
}

// ---------------------------------------------------------------------------
// Gemini CLI
// ---------------------------------------------------------------------------

export function toGeminiPreset(
  name: string,
  entry: VendorEntry = vendorEntry(name),
): GeminiProviderPreset {
  const baseUrl = baseUrlOf(entry, "gemini");
  const model =
    entry.defaults?.gemini?.model ??
    entry.models?.[0]?.id ??
    "gemini-3.5-flash";
  const preset = compact({
    name,
    ...metaOf(entry),
    settingsConfig: {
      env: { GOOGLE_GEMINI_BASE_URL: baseUrl, GEMINI_MODEL: model },
    },
    baseURL: baseUrl,
    model,
    description: name,
    endpointCandidates: candidatesOf(entry, "gemini"),
  }) as unknown as GeminiProviderPreset;
  return applyPatch(preset, entry.overrides?.gemini);
}

// ---------------------------------------------------------------------------
// OpenClaw
// ---------------------------------------------------------------------------

const OPENCLAW_API = {
  openaiChat: "openai-completions",
  openaiResponses: "openai-responses",
  anthropic: "anthropic-messages",
} as const;

export function toOpenClawPreset(
  name: string,
  entry: VendorEntry = vendorEntry(name),
): OpenClawProviderPreset {
  const d = entry.defaults?.openclaw ?? {};
  const protocol = pickProtocol(entry, "openclaw", d.protocol);
  const models = resolveModels(entry, d.models);
  const key = d.providerKey ?? providerIdOf(name, entry).replace(/_/g, "-");
  const ids = models.map((m) => m.spec.id);
  const primary = d.primary ?? ids[0];
  const fallbacks = d.fallbacks ?? ids.filter((id) => id !== primary);
  const preset = compact({
    name,
    ...metaOf(entry),
    settingsConfig: {
      baseUrl: baseUrlOf(entry, protocol),
      apiKey: "",
      api: OPENCLAW_API[protocol as keyof typeof OPENCLAW_API],
      models: models.map(({ spec, extras }) => {
        const { alias: _alias, ...fields } = spec;
        return { ...fields, ...extras };
      }),
    },
    templateValues: apiKeyTemplate(),
    suggestedDefaults: primary
      ? {
          model: compact({
            primary: `${key}/${primary}`,
            fallbacks: fallbacks.length
              ? fallbacks.map((id) => `${key}/${id}`)
              : undefined,
          }),
          modelCatalog: Object.fromEntries(
            models.map(({ spec }) => [
              `${key}/${spec.id}`,
              spec.alias ? { alias: spec.alias } : {},
            ]),
          ),
        }
      : undefined,
  }) as unknown as OpenClawProviderPreset;
  return applyPatch(preset, entry.overrides?.openclaw);
}

// ---------------------------------------------------------------------------
// OpenCode (projected from the OpenClaw preset)
// ---------------------------------------------------------------------------

const OPENCLAW_API_TO_NPM: Record<string, string> = {
  "anthropic-messages": "@ai-sdk/anthropic",
  "openai-completions": "@ai-sdk/openai-compatible",
  "openai-responses": "@ai-sdk/openai",
};

/**
 * OpenClaw preset → OpenCode preset. OpenCode and OpenClaw describe the same
 * vendor endpoint and model list in two config shapes, so the OpenCode entry is
 * derived: the AI SDK package follows from the OpenClaw `api`, the models
 * become `{ id: { name } }`, and the `baseUrl` template value is renamed to
 * `baseURL`. Template values are copied, so each preset keeps its own mutable
 * `editorValue`.
 */
export function toOpenCodePreset(
  preset: OpenClawProviderPreset,
  options: OpenCodeDefaults = {},
): OpenCodeProviderPreset {
  const {
    settingsConfig: claw,
    suggestedDefaults: _defaults,
    templateValues,
    ...meta
  } = preset;
  const opts: Record<string, unknown> = {
    baseURL: options.baseURL ?? claw.baseUrl,
    apiKey: "",
  };
  if (options.setCacheKey !== false) opts.setCacheKey = true;
  const settingsConfig = {
    npm: options.npm ?? OPENCLAW_API_TO_NPM[claw.api ?? ""],
    ...(options.name === false ? {} : { name: preset.name }),
    options: opts,
    models: Object.fromEntries(
      (claw.models ?? []).map((m) => [m.id, { name: m.name }]),
    ),
  } as OpenCodeProviderPreset["settingsConfig"];
  const projected: OpenCodeProviderPreset = { ...clone(meta), settingsConfig };
  if (templateValues) {
    const { baseUrl, ...rest } = clone(templateValues) as Record<
      string,
      TemplateValueConfig
    >;
    projected.templateValues = baseUrl ? { baseURL: baseUrl, ...rest } : rest;
  }
  return projected;
}

export function toOpenCodeVendorPreset(
  name: string,
  entry: VendorEntry = vendorEntry(name),
): OpenCodeProviderPreset {
  return applyPatch(
    toOpenCodePreset(toOpenClawPreset(name, entry), entry.defaults?.opencode),
    entry.overrides?.opencode,
  );
}

// ---------------------------------------------------------------------------
// Hermes
// ---------------------------------------------------------------------------

const HERMES_API_MODE = {
  openaiChat: "chat_completions",
  openaiResponses: "codex_responses",
  anthropic: "anthropic_messages",
} as const;

export function toHermesPreset(
  name: string,
  entry: VendorEntry = vendorEntry(name),
): HermesProviderPreset {
  const d = entry.defaults?.hermes ?? {};
  const protocol = pickProtocol(entry, "hermes", d.protocol);
  const models = resolveModels(entry, d.models);
  const providerId = providerIdOf(name, entry);
  const preset = compact({
    name,
    ...metaOf(entry),
    settingsConfig: {
      name: providerId,
      base_url: baseUrlOf(entry, protocol),
      api_key: "",
      api_mode: HERMES_API_MODE[protocol as keyof typeof HERMES_API_MODE],
      models: models.map(({ spec, extras }) =>
        compact({ id: spec.id, name: spec.name, ...extras }),
      ),
    },
    suggestedDefaults: {
      model: {
        default: d.default ?? models[0]?.spec.id ?? "",
        provider: providerId,
      },
    },
  }) as unknown as HermesProviderPreset;
  return applyPatch(preset, entry.overrides?.hermes);
}

// ---------------------------------------------------------------------------
// Preset lists
// ---------------------------------------------------------------------------

const PROJECTIONS: Record<
  VendorApp,
  (name: string, entry?: VendorEntry) => { name: string }
> = {
  claude: toClaudePreset,
  claudeDesktop: toClaudeDesktopVendorPreset,
  codex: toCodexPreset,
  gemini: toGeminiPreset,
  openclaw: toOpenClawPreset,
  opencode: toOpenCodeVendorPreset,
  hermes: toHermesPreset,
};

/** `app`'s preset for a vendor: its registry entry, or one given (the feed's). */
export function projectVendorPreset<T extends { name: string }>(
  app: VendorApp,
  name: string,
  entry: VendorEntry = vendorEntry(name),
): T {
  return PROJECTIONS[app](name, entry) as T;
}

/** Registry vendors published to `app`, in registry order. */
export function registryVendorsFor(app: VendorApp): string[] {
  return Object.entries(VENDORS as Record<string, VendorEntry>)
    .filter(([, entry]) => vendorApps(entry).includes(app))
    .map(([name]) => name);
}

const isCustomTemplate = (preset: object) => {
  const p = preset as { category?: string; isCustomTemplate?: boolean };
  return p.category === "custom" || p.isCustomTemplate === true;
};

/** Insert presets before the trailing custom templates of `list` (in place). */
export function insertBeforeCustomTemplates<T extends object>(
  list: T[],
  extra: readonly T[],
): T[] {
  let at = list.length;
  while (at > 0 && isCustomTemplate(list[at - 1])) at--;
  list.splice(at, 0, ...extra);
  return list;
}

/**
 * An app's preset array. `order` lists registry vendor names (projected) and
 * the app's own presets (used as-is), in UI order; registry vendors for the app
 * that `order` does not mention are inserted before the trailing custom
 * templates, in registry order.
 */
export function presetList<T extends { name: string }>(
  app: VendorApp,
  order: readonly (string | T)[],
): T[] {
  const published = new Set(registryVendorsFor(app));
  const list = order.map((item) => {
    if (typeof item !== "string") return item;
    if (!published.has(item)) {
      throw new Error(
        `${app} preset "${item}" is not a registry vendor for ${app}`,
      );
    }
    return projectVendorPreset<T>(app, item);
  });
  const listed = new Set(list.map((p) => p.name));
  const extra = [...published]
    .filter((name) => !listed.has(name))
    .map((name) => projectVendorPreset<T>(app, name));
  return insertBeforeCustomTemplates(list, extra);
}
