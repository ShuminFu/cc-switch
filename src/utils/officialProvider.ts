import type { AppId } from "@/lib/api/types";
import type { Provider } from "@/types";
import type { CodexTomlFields } from "@/lib/api/codexToml";
import { getAppTraits, type AppTraits } from "@/config/appTraits";
import { asRecord } from "@/utils/typeGuards";

const isBlank = (value: unknown) =>
  !value || (typeof value === "string" && value.trim() === "");

type OfficialDetector = (
  config: Record<string, unknown>,
  codexFields: CodexTomlFields | undefined,
) => boolean;

const DETECTORS: Record<
  NonNullable<AppTraits["officialDetection"]>,
  OfficialDetector
> = {
  // No ANTHROPIC_BASE_URL → direct to the official API
  anthropicEnv: (config) => isBlank(asRecord(config.env).ANTHROPIC_BASE_URL),
  // No OPENAI_API_KEY (and no bearer token) → Codex CLI's built-in OAuth
  codexAuth: (config, codexFields) =>
    !codexFields?.experimentalBearerToken &&
    isBlank(asRecord(config.auth).OPENAI_API_KEY),
  // No GEMINI_API_KEY and no GOOGLE_GEMINI_BASE_URL → Google OAuth
  geminiEnv: (config) => {
    const env = asRecord(config.env);
    return isBlank(env.GEMINI_API_KEY) && isBlank(env.GOOGLE_GEMINI_BASE_URL);
  },
};

/**
 * Whether the provider's settings look like the app's official login (no
 * custom endpoint or key). Apps without an `officialDetection` trait never
 * match. The explicit `category === "official"` is checked by the callers.
 */
export function looksLikeOfficialProvider(
  appId: AppId,
  provider: Pick<Provider, "settingsConfig">,
  codexFields?: CodexTomlFields,
): boolean {
  const detection = getAppTraits(appId).officialDetection;
  if (!detection) return false;
  return DETECTORS[detection](asRecord(provider.settingsConfig), codexFields);
}
