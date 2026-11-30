import type { TemplateValueConfig } from "./claudeProviderPresets";

/**
 * The common "API Key" template variable (REF-18). A factory, not a shared
 * constant: `editorValue` holds live editor input, so every preset needs its own
 * object.
 */
export const apiKeyTemplate = (
  placeholder = "",
  label = "API Key",
): Record<string, TemplateValueConfig> => ({
  apiKey: { label, placeholder, editorValue: "" },
});
