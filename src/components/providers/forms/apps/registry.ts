import type { AppId } from "@/lib/api";
import { claudeStrategy } from "./claude";
import { claudeDesktopStrategy } from "./claude-desktop";
import { codexStrategy } from "./codex";
import { geminiStrategy } from "./gemini";
import { grokbuildStrategy } from "./grokbuild";
import { hermesStrategy } from "./hermes";
import { openclawStrategy } from "./openclaw";
import { opencodeStrategy } from "./opencode";
import type { RegisteredProviderFormStrategy } from "./types";

/** Provider form strategy per app (FE-01). */
export const providerFormStrategies: Record<
  AppId,
  RegisteredProviderFormStrategy
> = {
  claude: claudeStrategy,
  "claude-desktop": claudeDesktopStrategy,
  codex: codexStrategy,
  gemini: geminiStrategy,
  grokbuild: grokbuildStrategy,
  opencode: opencodeStrategy,
  openclaw: openclawStrategy,
  hermes: hermesStrategy,
};

export function getProviderFormStrategy(
  appId: AppId,
): RegisteredProviderFormStrategy {
  return providerFormStrategies[appId];
}
