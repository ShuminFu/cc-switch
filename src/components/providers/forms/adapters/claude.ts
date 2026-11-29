import { providerPresets } from "@/config/claudeProviderPresets";
import type {
  ClaudeApiFormat,
  ClaudeApiKeyField,
  ProviderCategory,
  ProviderMeta,
} from "@/types";
import { CLAUDE_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import type { AppFormAdapter } from "./types";

export interface ClaudeFormState {
  baseUrl: string;
  apiKey: string;
  /** GitHub Copilot providers authenticate with OAuth, not an API key. */
  isCopilot: boolean;
  /** ChatGPT (Codex OAuth) providers need neither base URL nor API key. */
  isCodexOauth: boolean;
}

export interface ClaudeMetaState {
  category: ProviderCategory | undefined;
  apiFormat: ClaudeApiFormat;
  apiKeyField: ClaudeApiKeyField;
}

export const claudeFormAdapter = {
  appId: "claude" as const,
  defaultConfig: CLAUDE_DEFAULT_CONFIG,
  /** Hidden presets stay out of the picker; ids use the visible index. */
  presetEntries: () =>
    providerPresets
      .filter((preset) => !preset.hidden)
      .map((preset, index) => ({ id: `claude-${index}`, preset })),
  validate: (state: ClaudeFormState) => {
    const issues: string[] = [];
    if (!state.isCodexOauth && !state.baseUrl.trim()) {
      issues.push("providerForm.endpointRequired");
    }
    if (!state.isCopilot && !state.isCodexOauth && !state.apiKey.trim()) {
      issues.push("providerForm.apiKeyRequired");
    }
    return issues;
  },
  /** Claude-specific provider meta (undefined fields are not persisted). */
  metaFields: (state: ClaudeMetaState): Partial<ProviderMeta> => {
    const custom = state.category !== "official";
    return {
      apiFormat: custom ? state.apiFormat : undefined,
      apiKeyField:
        custom && state.apiKeyField !== "ANTHROPIC_AUTH_TOKEN"
          ? state.apiKeyField
          : undefined,
    };
  },
} satisfies AppFormAdapter;
