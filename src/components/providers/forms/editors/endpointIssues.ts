import type { TFunction } from "i18next";
import type { ProviderCategory } from "@/types";

/**
 * Soft issues for a non-official provider without an endpoint / API key.
 * cloud_provider presets (e.g. Bedrock) authenticate through template values,
 * so they skip this check like official providers do.
 */
export function endpointIssues(
  t: TFunction,
  category: ProviderCategory | undefined,
  missing: { missingEndpoint: boolean; missingApiKey: boolean },
): string[] {
  if (category === "official" || category === "cloud_provider") return [];
  const issues: string[] = [];
  if (missing.missingEndpoint) {
    issues.push(
      t("providerForm.endpointRequired", {
        defaultValue: "非官方供应商请填写 API 端点",
      }),
    );
  }
  if (missing.missingApiKey) {
    issues.push(
      t("providerForm.apiKeyRequired", {
        defaultValue: "非官方供应商请填写 API Key",
      }),
    );
  }
  return issues;
}
