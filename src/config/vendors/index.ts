/**
 * Vendor registry (CCS-098, first increment).
 *
 * One record per vendor holds the facts every app's preset repeats by hand:
 * display name, links, partner promotion key, icon, and the endpoint in the
 * two forms clients use. The per-app preset files (`src/config/*Presets.ts`)
 * stay the exported arrays and the schema; a migrated vendor's entries read
 * these facts from here instead of restating them, so one edit reaches every
 * app. tests/config/vendorPresetSnapshots.test.ts pins the generated presets
 * to what the hand-written ones were.
 *
 * Migrated so far: vendors present in all nine apps, starting with
 * PackyCode, AIGoCode and Cubence. App-specific parts (models, protocol
 * fields, Pi provider keys) stay in each app's file for now.
 */
import type { ProviderCategory } from "../../types";

export interface Vendor {
  /** Stable slug; also the Codex provider name and Hermes provider key. */
  readonly id: string;
  /** Display name, also used where a client shows the provider's name. */
  readonly name: string;
  readonly websiteUrl: string;
  readonly apiKeyUrl?: string;
  readonly category: ProviderCategory;
  /** Partner presets: the promotion text's i18n key (implies isPartner). */
  readonly partnerPromotionKey?: string;
  readonly icon?: string;
  readonly iconColor?: string;
  /**
   * Endpoint without an API version path, as Anthropic-style clients take
   * it (Claude, Claude Desktop, Gemini, OpenClaw, Hermes, Pi).
   */
  readonly rootBaseUrl: string;
  /**
   * Endpoint with the version path the vendor serves, as OpenAI-style
   * clients and the AI SDK take it (Codex, Grok Build, OpenCode).
   */
  readonly versionedBaseUrl: string;
  /** Speed-test candidates in the root form (first = rootBaseUrl). */
  readonly rootEndpoints: readonly string[];
  /** Speed-test candidates in the versioned form. */
  readonly versionedEndpoints: readonly string[];
}

const withSuffix = (urls: readonly string[], suffix: string) =>
  urls.map((url) => `${url}${suffix}`);

const PACKYCODE_HOSTS = [
  "https://www.packyapi.ai",
  "https://cf.api.fan",
  "https://slb-v1.api.fan",
  "https://www.packyapi.com",
] as const;

export const PACKYCODE: Vendor = {
  id: "packycode",
  name: "PackyCode",
  websiteUrl: "https://www.packyapi.ai",
  apiKeyUrl: "https://www.packyapi.ai/register?aff=cc-switch",
  category: "third_party",
  partnerPromotionKey: "packycode",
  icon: "packycode",
  rootBaseUrl: PACKYCODE_HOSTS[0],
  versionedBaseUrl: `${PACKYCODE_HOSTS[0]}/v1`,
  rootEndpoints: PACKYCODE_HOSTS,
  versionedEndpoints: withSuffix(PACKYCODE_HOSTS, "/v1"),
};

export const AIGOCODE: Vendor = {
  id: "aigocode",
  name: "AIGoCode",
  websiteUrl: "https://aigocode.app",
  apiKeyUrl: "https://aigocode.app/invite/CC-SWITCH",
  category: "third_party",
  partnerPromotionKey: "aigocode",
  icon: "aigocode",
  iconColor: "#5B7FFF",
  // AIGoCode serves both protocols at the root.
  rootBaseUrl: "https://api.aigocode.app",
  versionedBaseUrl: "https://api.aigocode.app",
  rootEndpoints: ["https://api.aigocode.app"],
  versionedEndpoints: ["https://api.aigocode.app"],
};

const CUBENCE_HOSTS = [
  "https://api.cubence.com",
  "https://api-cf.cubence.com",
  "https://api-dmit.cubence.com",
  "https://api-bwg.cubence.com",
] as const;

export const CUBENCE: Vendor = {
  id: "cubence",
  name: "Cubence",
  websiteUrl: "https://cubence.com",
  apiKeyUrl: "https://cubence.com/signup?code=CCSWITCH&source=ccs",
  category: "third_party",
  partnerPromotionKey: "cubence",
  icon: "cubence",
  iconColor: "#000000",
  rootBaseUrl: CUBENCE_HOSTS[0],
  versionedBaseUrl: `${CUBENCE_HOSTS[0]}/v1`,
  rootEndpoints: CUBENCE_HOSTS,
  versionedEndpoints: withSuffix(CUBENCE_HOSTS, "/v1"),
};

/** Every migrated vendor, by id. */
export const VENDORS: Readonly<Record<string, Vendor>> = Object.fromEntries(
  [PACKYCODE, AIGOCODE, CUBENCE].map((vendor) => [vendor.id, vendor]),
);

/**
 * The preset fields every app shares for a vendor. Spread it first in a
 * preset; app-specific fields follow.
 */
export function vendorPresetIdentity(vendor: Vendor) {
  return {
    name: vendor.name,
    websiteUrl: vendor.websiteUrl,
    ...(vendor.apiKeyUrl !== undefined && { apiKeyUrl: vendor.apiKeyUrl }),
    category: vendor.category,
    ...(vendor.partnerPromotionKey !== undefined && {
      isPartner: true,
      partnerPromotionKey: vendor.partnerPromotionKey,
    }),
    ...(vendor.icon !== undefined && { icon: vendor.icon }),
    ...(vendor.iconColor !== undefined && { iconColor: vendor.iconColor }),
  };
}

/** A fresh, mutable copy of a vendor's endpoint list for one preset. */
export const vendorEndpoints = (urls: readonly string[]): string[] => [...urls];
