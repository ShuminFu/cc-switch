/**
 * Vendor registry (REF-18): one entry per vendor, from which every app's preset
 * is projected (`./projections.ts`). The data lives in `registry.json` — plain
 * JSON, the same shape the signed remote preset feed (FEAT-05) ships in its
 * `vendors` section, so a feed can add a vendor to every app at once.
 *
 * An entry holds
 * - shared metadata (`websiteUrl`, `apiKeyUrl`, `icon`, …);
 * - `endpoints` per wire protocol (Anthropic Messages, OpenAI Chat Completions,
 *   OpenAI Responses, Gemini) — the apps a vendor can appear in follow from them;
 * - `models`: the vendor's model specs (id, name, context window, cost, …);
 * - `defaults` per app: the protocol, default model and model selection each
 *   app's preset uses (all optional: absent means "derive from endpoints and
 *   models");
 * - `overrides` per app: a typed JSON patch applied to the projected preset for
 *   genuine per-app exceptions (an object merges, a value replaces, `null`
 *   removes a field);
 * - `apps`: only when the vendor is published to fewer apps than its endpoints
 *   allow.
 */
import type { ProviderCategory } from "../../types";
import registry from "./registry.json";

export interface VendorMeta {
  websiteUrl: string;
  apiKeyUrl?: string;
  icon?: string;
  iconColor?: string;
  isPartner?: boolean;
  primePartner?: boolean;
  partnerPromotionKey?: string;
  category?: ProviderCategory;
  nameKey?: string;
}

/** Wire protocols a vendor endpoint can speak. */
export const VENDOR_PROTOCOLS = [
  "anthropic",
  "openaiChat",
  "openaiResponses",
  "gemini",
] as const;
export type VendorProtocol = (typeof VENDOR_PROTOCOLS)[number];

export interface EndpointSpec {
  baseUrl: string;
  /** Alternative URLs offered for latency testing (the app that reads them). */
  endpointCandidates?: string[];
}

export interface ModelCost {
  input: number;
  output: number;
  cacheRead?: number;
  cacheWrite?: number;
}

export interface ModelSpec {
  id: string;
  name?: string;
  contextWindow?: number;
  maxTokens?: number;
  reasoning?: boolean;
  /** Input modalities, e.g. `["text", "image"]` */
  input?: string[];
  /** USD per million tokens */
  cost?: ModelCost;
  /** Short alias shown in model pickers (OpenClaw `agents.defaults.models`) */
  alias?: string;
  /** Provider-compatibility flags passed through to OpenClaw */
  compat?: Record<string, unknown>;
}

/**
 * A model as one app uses it: a registry model id, or an object naming the id
 * plus per-app differences (`null` drops a spec field; any other key that is
 * not a spec field is copied into the app's model entry as-is).
 */
export type ModelRef =
  | string
  | ({ id: string } & {
      [K in Exclude<keyof ModelSpec, "id">]?: ModelSpec[K] | null;
    } & Record<string, unknown>);

export interface ClaudeDefaults {
  /** Endpoint the preset uses (default `anthropic`); others set `apiFormat` */
  protocol?: VendorProtocol;
  /** `ANTHROPIC_MODEL`; absent: the preset sets no model variables */
  model?: string;
  haiku?: string;
  sonnet?: string;
  opus?: string;
}

export interface ClaudeDesktopDefaults {
  /** Force the route shape; default derives from the three role models */
  routes?: "passthrough" | "mapped" | "branded";
  mode?: "direct" | "proxy";
  supports1m?: boolean;
}

export interface CodexDefaults {
  protocol?: "openaiResponses" | "openaiChat";
  /** `model` in config.toml; default: the first registry model or gpt-5.5 */
  model?: string;
  /** Model catalog for the local route (default: every model, Chat only) */
  catalog?: ModelRef[];
}

export interface GeminiDefaults {
  model?: string;
}

export interface OpenClawDefaults {
  protocol?: "openaiChat" | "openaiResponses" | "anthropic";
  models?: ModelRef[];
  /** Primary model id (default: the first model) */
  primary?: string;
  /** Fallback model ids (default: every other model) */
  fallbacks?: string[];
  /** OpenClaw provider key (default: `providerId` with `-` for `_`) */
  providerKey?: string;
}

export interface OpenCodeDefaults {
  /** AI SDK package when it does not follow from the OpenClaw protocol */
  npm?: string;
  /** `options.baseURL` when it differs from the OpenClaw base URL */
  baseURL?: string;
  /** `false`: no `options.setCacheKey` */
  setCacheKey?: false;
  /** `false`: no `settingsConfig.name` */
  name?: false;
}

export interface HermesDefaults {
  protocol?: "openaiChat" | "openaiResponses" | "anthropic";
  models?: ModelRef[];
  /** `model.default` (default: the first model) */
  default?: string;
}

/** Apps a registry vendor can be projected into. */
export const VENDOR_APPS = [
  "claude",
  "claudeDesktop",
  "codex",
  "gemini",
  "openclaw",
  "opencode",
  "hermes",
] as const;
export type VendorApp = (typeof VENDOR_APPS)[number];

export interface VendorDefaults {
  claude?: ClaudeDefaults;
  claudeDesktop?: ClaudeDesktopDefaults;
  codex?: CodexDefaults;
  gemini?: GeminiDefaults;
  openclaw?: OpenClawDefaults;
  opencode?: OpenCodeDefaults;
  hermes?: HermesDefaults;
}

/** JSON patch: objects merge recursively, other values replace, `null` removes. */
export type JsonPatch = { [key: string]: JsonPatchValue };
export type JsonPatchValue =
  | string
  | number
  | boolean
  | null
  | JsonPatchValue[]
  | JsonPatch;

export interface VendorEntry extends VendorMeta {
  /** Provider id written into app configs (Codex `name`, Hermes provider, …) */
  providerId?: string;
  endpoints?: Partial<Record<VendorProtocol, EndpointSpec>>;
  models?: ModelSpec[];
  defaults?: VendorDefaults;
  overrides?: Partial<Record<VendorApp, JsonPatch>>;
  /** Apps this vendor is published to, when fewer than its endpoints allow */
  apps?: VendorApp[];
}

export type VendorName = keyof typeof registry;

/** Metadata field names shared by every app's preset (also feed-overridable). */
export const VENDOR_META_KEYS = [
  "websiteUrl",
  "apiKeyUrl",
  "icon",
  "iconColor",
  "isPartner",
  "primePartner",
  "partnerPromotionKey",
  "category",
  "nameKey",
] as const satisfies readonly (keyof VendorMeta)[];

/**
 * Every field a registry entry may carry (mirrored by `VENDOR_KEYS` in
 * `src-tauri/src/services/preset_feed.rs`).
 */
export const VENDOR_ENTRY_KEYS = [
  ...VENDOR_META_KEYS,
  "providerId",
  "endpoints",
  "models",
  "defaults",
  "overrides",
  "apps",
] as const satisfies readonly (keyof VendorEntry)[];

export const VENDORS = registry as unknown as Record<VendorName, VendorEntry>;

/** Shared metadata of a vendor (only the `VENDOR_META_KEYS` fields). */
export const vendorMeta = (name: VendorName): VendorMeta => {
  const entry = VENDORS[name];
  const meta: Record<string, unknown> = {};
  for (const key of VENDOR_META_KEYS) {
    if (entry[key] !== undefined) meta[key] = entry[key];
  }
  return meta as unknown as VendorMeta;
};
