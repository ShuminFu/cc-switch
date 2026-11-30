/**
 * REF-13: builds every app's provider presets from the single vendor table
 * in `vendors.ts`.
 *
 * A preset row is `[vendorId, params?, extra?]`:
 * - the vendor's metadata (name, links, sponsor flags, icon, category) is
 *   shared by all apps;
 * - the vendor's parameters (short keys, see `VendorParams`: base URLs,
 *   models, provider key, endpoint candidates) feed the per-app builders
 *   below; `params` overrides them for one app;
 * - `extra` holds app-specific fields verbatim (`undefined` removes a vendor
 *   field for this app).
 *
 * `tests/config/presetSnapshots.test.ts` pins the generated presets.
 */
import { VENDORS, type VendorParams } from "./vendors";

export type PresetRow = [
  vendor: string,
  params?: VendorParams | null,
  extra?: Record<string, unknown>,
];

type Builder = (p: VendorParams, name: string) => Record<string, unknown>;

const PARAM_KEYS = new Set<string>([
  "au", "tk", "am", "ae", "ec", "dm", "da", "dr", "ou", "k", "om", "ce", "cu",
  "cw", "oc", "mc", "gu", "gm", "hu", "hm", "ml", "nn", "nu", "nl", "tv", "wu",
  "ca", "cl", "al", "pi",
]); // prettier-ignore

const API_KEY_TEMPLATE = {
  apiKey: { label: "API Key", placeholder: "", editorValue: "" },
};

/** `am`: one model for every tier, or [main, haiku, sonnet, opus]. */
const tiers = (am?: string | string[]) =>
  typeof am === "string" ? [am, am, am, am] : am;

const claudeModelEnv = (am?: string | string[]) => {
  const m = tiers(am);
  return m
    ? {
        ANTHROPIC_MODEL: m[0],
        ANTHROPIC_DEFAULT_HAIKU_MODEL: m[1],
        ANTHROPIC_DEFAULT_SONNET_MODEL: m[2],
        ANTHROPIC_DEFAULT_OPUS_MODEL: m[3],
      }
    : {};
};

/** [id, name, extra?] → model objects (extra fields appended). */
const models = (list: VendorParams["ml"] = []) =>
  list.map(([id, name, extra]) => ({ id, name, ...extra }));

const BUILDERS = {
  claude: (p) => ({
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: p.au,
        [p.tk ?? "ANTHROPIC_AUTH_TOKEN"]: "",
        ...claudeModelEnv(p.am),
        ...p.ae,
      },
    },
    endpointCandidates: p.ec,
  }),
  claudeDesktop: (p) => {
    // [haiku, sonnet, opus] upstream models, defaulting to the Claude ones
    const [haiku, sonnet, opus] = p.da ?? tiers(p.am)?.slice(1) ?? [];
    const route = (routeId: string, upstreamModel?: string) => ({
      routeId,
      upstreamModel,
      supports1m: false,
    });
    return {
      baseUrl: p.au,
      mode: p.dm ?? "direct",
      apiFormat: "anthropic",
      modelRoutes: p.dr ?? [
        route("claude-sonnet-5", sonnet),
        route("claude-opus-4-8", opus),
        route("claude-haiku-4-5", haiku),
      ],
      endpointCandidates: p.ec,
    };
  },
  codex: (p) => ({
    auth: { OPENAI_API_KEY: "" },
    config: `model_provider = "custom"
model = "${p.om}"
model_reasoning_effort = "${p.ce ?? "high"}"
disable_response_storage = true

[model_providers.custom]
name = "${p.k}"
base_url = "${p.cu ?? p.ou}"
wire_api = "${p.cw ?? "responses"}"
requires_openai_auth = true`,
    endpointCandidates: p.oc,
    modelCatalog: p.mc?.map(([model, displayName, contextWindow]) => ({
      model,
      displayName,
      contextWindow,
    })),
  }),
  gemini: (p, name) => ({
    settingsConfig: {
      env: { GOOGLE_GEMINI_BASE_URL: p.gu, GEMINI_MODEL: p.gm },
    },
    baseURL: p.gu,
    model: p.gm,
    description: name,
    endpointCandidates: p.ec,
  }),
  hermes: (p) => ({
    settingsConfig: {
      name: p.k,
      base_url: p.hu ?? p.ou,
      api_key: "",
      api_mode: p.hm ?? "chat_completions",
      models: models(p.ml),
    },
    suggestedDefaults: { model: { default: p.ml?.[0]?.[0], provider: p.k } },
  }),
  opencode: (p, name) => ({
    settingsConfig: {
      npm: p.nn ?? "@ai-sdk/openai-compatible",
      name,
      options: { baseURL: p.nu ?? p.ou, apiKey: "", setCacheKey: true },
      models: Object.fromEntries(
        (p.nl ?? p.ml ?? []).map(([id, name]) => [id, { name }]),
      ),
    },
    templateValues: p.tv ?? API_KEY_TEMPLATE,
  }),
  openclaw: (p) => {
    const list = (p.cl ?? []).map(([id, name, ctx, input, output]) => ({
      id,
      name,
      ...(ctx !== undefined && { contextWindow: ctx }),
      ...(input !== undefined && { cost: { input, output } }),
    }));
    const ref = (id: string) => `${p.k}/${id}`;
    // primary model first, then the others as fallbacks
    const order = list.map((_, i) => i);
    if (p.pi) order.unshift(...order.splice(p.pi, 1));
    return {
      settingsConfig: {
        baseUrl: p.wu ?? p.ou,
        apiKey: "",
        api: p.ca ?? "openai-completions",
        models: list,
      },
      templateValues: p.tv ?? API_KEY_TEMPLATE,
      suggestedDefaults: {
        model: {
          primary: ref(list[order[0]]?.id),
          ...(list.length > 1 && {
            fallbacks: order.slice(1).map((i) => ref(list[i].id)),
          }),
        },
        modelCatalog: Object.fromEntries(
          order.map((i) => [
            ref(list[i].id),
            { alias: p.al?.[i] ?? list[i].name },
          ]),
        ),
      },
    };
  },
} satisfies Record<string, Builder>;

export type PresetApp = keyof typeof BUILDERS;

export function buildPresets<T>(app: PresetApp, rows: PresetRow[]): T[] {
  return rows.map(([vendorId, params, extra]) => {
    const meta: Record<string, unknown> = {};
    const p: Record<string, unknown> = { k: vendorId };
    for (const [key, value] of Object.entries(VENDORS[vendorId])) {
      (PARAM_KEYS.has(key) ? p : meta)[key] = value;
    }
    const preset: Record<string, unknown> = {
      ...meta,
      ...BUILDERS[app](
        { ...p, ...params } as VendorParams,
        meta.name as string,
      ),
      ...extra,
    };
    for (const key of Object.keys(preset)) {
      if (preset[key] === undefined) delete preset[key];
    }
    return preset as T;
  });
}
