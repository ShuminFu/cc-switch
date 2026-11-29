import type { AppFormAdapter } from "./types";

export interface GrokBuildFormState {
  name: string;
  baseUrl: string;
  apiKey: string;
  /** API key env var declared in the raw config, if any. */
  envKey?: string;
  profile: string;
  contextWindow: string;
}

/**
 * Grok Build has its own form component (GrokBuildProviderForm); the
 * adapter holds its submit-time validation. Unlike other apps these issues
 * block saving.
 */
export const grokBuildFormAdapter = {
  appId: "grokbuild" as const,
  validate: (state: GrokBuildFormState) => {
    if (
      !state.name.trim() ||
      !state.baseUrl.trim() ||
      (!state.apiKey.trim() && !state.envKey?.trim()) ||
      !state.profile.trim()
    ) {
      return ["providerForm.requiredFields"];
    }
    const contextWindow = Number.parseInt(state.contextWindow, 10);
    if (!Number.isInteger(contextWindow) || contextWindow <= 0) {
      return ["grokBuild.contextWindowInvalid"];
    }
    return [];
  },
} satisfies AppFormAdapter<GrokBuildFormState>;
