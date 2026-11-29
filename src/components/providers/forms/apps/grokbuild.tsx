import { extractGrokBuildBaseUrl } from "@/utils/grokBuildConfig";
import { GrokBuildProviderForm } from "../GrokBuildProviderForm";
import type { StandaloneProviderFormStrategy } from "./types";

/** Grok Build has its own TOML-based form. */
export const grokbuildStrategy: StandaloneProviderFormStrategy = {
  kind: "standalone",
  appId: "grokbuild",
  Form: GrokBuildProviderForm,
  configEndpoints: (settingsConfig) => {
    const config = settingsConfig.config;
    return typeof config === "string" && config
      ? [extractGrokBuildBaseUrl(config)]
      : [];
  },
};
