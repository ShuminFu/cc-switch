import type { AppId } from "@/lib/api";
import { geminiFormAdapter } from "./gemini";
import { grokBuildFormAdapter } from "./grokbuild";
import type { AppFormAdapter } from "./types";

export type { AppFormAdapter } from "./types";
export {
  geminiFormAdapter,
  parseEnvString,
  type GeminiFormState,
} from "./gemini";
export { grokBuildFormAdapter, type GrokBuildFormState } from "./grokbuild";

/**
 * Registry of apps already moved behind the adapter interface. Lookups stay
 * precisely typed (`formAdapters.gemini` is an AppFormAdapter<GeminiFormState>).
 */
export const formAdapters = {
  gemini: geminiFormAdapter,
  grokbuild: grokBuildFormAdapter,
} satisfies Partial<Record<AppId, AppFormAdapter<never>>>;
