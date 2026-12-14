import { describe, expect, it } from "vitest";
import type { Provider, UsageScript } from "@/types";
import {
  buildSavePayload,
  inferInitialTemplate,
  initialScript,
  isOfficialSubscriptionProvider,
  scriptForTemplate,
  TEMPLATE_ORDER,
  TEMPLATES,
  visibleTemplates,
} from "@/components/usageScript/templates";

const t = (key: string) => key;

const provider = (
  usageScript?: Partial<UsageScript>,
  extra: Partial<Provider> = {},
): Provider => ({
  id: "p",
  name: "P",
  settingsConfig: { env: { ANTHROPIC_BASE_URL: "https://x.example.com" } },
  ...extra,
  meta: {
    ...extra.meta,
    ...(usageScript
      ? {
          usage_script: {
            enabled: true,
            language: "javascript",
            code: "",
            ...usageScript,
          } as UsageScript,
        }
      : {}),
  },
});

const fullScript: UsageScript = {
  enabled: true,
  language: "javascript",
  code: "old",
  apiKey: "k",
  baseUrl: "u",
  accessToken: "tok",
  userId: "1",
  accessKeyId: "ak",
  secretAccessKey: "sk",
  teamOrganizationId: "org",
  teamProjectId: "proj",
  codingPlanProvider: "volcengine",
};

describe("usage script template registry (CCS-198)", () => {
  it("infers the template from saved type, legacy fields and base URL", () => {
    expect(
      inferInitialTemplate(provider({ templateType: "custom" }), {}, false),
    ).toBe("custom");
    expect(
      inferInitialTemplate(provider({ accessToken: "t" }), {}, false),
    ).toBe("newapi");
    expect(inferInitialTemplate(provider({ apiKey: "k" }), {}, false)).toBe(
      "general",
    );
    expect(
      inferInitialTemplate(
        provider(),
        { baseUrl: "https://ark.cn-beijing.volces.com/api/coding/v3" },
        false,
      ),
    ).toBe("token_plan");
    expect(
      inferInitialTemplate(
        provider(),
        { baseUrl: "https://api.deepseek.com" },
        false,
      ),
    ).toBe("balance");
    expect(inferInitialTemplate(provider(), {}, false)).toBe("general");
    expect(
      inferInitialTemplate(provider({ templateType: "general" }), {}, true),
    ).toBe("official_subscription");
    expect(
      inferInitialTemplate(
        provider(undefined, { meta: { providerType: "github_copilot" } }),
        {},
        false,
      ),
    ).toBe("github_copilot");
  });

  it("detects the coding plan provider for a token plan saved without one", () => {
    const script = initialScript(
      provider({ templateType: "token_plan" }),
      { baseUrl: "https://ark.cn-beijing.volces.com/api/coding" },
      false,
      t,
    );
    expect(script.codingPlanProvider).toBe("volcengine");
  });

  it("keeps only the target template's fields on every switch", () => {
    for (const template of TEMPLATE_ORDER) {
      const next = scriptForTemplate(fullScript, template, {}, t);
      const allowed = new Set<string>(TEMPLATES[template].fields(next));
      for (const field of [
        "apiKey",
        "baseUrl",
        "accessToken",
        "userId",
        "accessKeyId",
        "secretAccessKey",
        "teamOrganizationId",
        "teamProjectId",
        "codingPlanProvider",
      ] as const) {
        if (!allowed.has(field))
          expect(next, `${template}.${field}`).not.toHaveProperty(field);
      }
      expect(next.code).toBe(TEMPLATES[template].code(t));
    }
  });

  it("token plan keeps the volcengine AK/SK but not other templates' fields", () => {
    const next = scriptForTemplate(fullScript, "token_plan", {}, t);
    expect(next).toMatchObject({ accessKeyId: "ak", secretAccessKey: "sk" });
    expect(next).not.toHaveProperty("teamOrganizationId");
    expect(next).not.toHaveProperty("accessToken");
    expect(next).not.toHaveProperty("apiKey");
  });

  it("save payload carries the template type and only its fields", () => {
    expect(buildSavePayload(fullScript, "balance")).toEqual({
      enabled: true,
      language: "javascript",
      code: "old",
      templateType: "balance",
    });
  });

  it("offers official/copilot templates only to matching providers", () => {
    const official = provider(undefined, { category: "official" });
    expect(isOfficialSubscriptionProvider(official, "claude")).toBe(true);
    expect(isOfficialSubscriptionProvider(provider(), "claude")).toBe(false);
    expect(isOfficialSubscriptionProvider(official, "opencode")).toBe(false);
    expect(visibleTemplates(official, true)).toEqual(["official_subscription"]);
    const general = visibleTemplates(provider(), false);
    expect(general).not.toContain("official_subscription");
    expect(general).not.toContain("github_copilot");
  });
});
