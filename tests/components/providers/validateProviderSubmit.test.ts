import { describe, expect, it } from "vitest";
import {
  detectManagedAuth,
  validateProviderSubmit,
  type AppSubmitChecks,
  type ProviderSubmitInput,
} from "@/components/providers/forms/helpers/validateProviderSubmit";

// What each app's adapter passes as `app` (REF-19: per-app inputs, no appId).
const claudeChecks = (
  overrides: Partial<NonNullable<AppSubmitChecks["credentials"]>> = {},
  missingTemplateLabel?: string,
): AppSubmitChecks => ({
  missingTemplateLabel,
  credentials: {
    endpoint: "https://api.example.com",
    apiKey: "sk-1",
    managedAuthExempt: true,
    ...overrides,
  },
});
const fieldAppChecks = (endpoint: string, apiKey: string): AppSubmitChecks => ({
  credentials: { endpoint, apiKey, managedAuthExempt: false },
});
const keyCheck = (
  messagePrefix: string,
  overrides: Partial<NonNullable<AppSubmitChecks["providerKey"]>> = {},
): AppSubmitChecks => ({
  providerKey: {
    value: "my-key",
    messagePrefix,
    lockStateLoading: false,
    locked: false,
    existingKeys: [],
    ...overrides,
  },
});

const base: ProviderSubmitInput = {
  category: "custom",
  name: "My provider",
  pricing: { enabled: false },
  managedAuth: { isCopilot: false, isCodexOauth: false },
  copilotAuthenticated: false,
  codexOauthAuthenticated: false,
  app: claudeChecks(),
};

const keys = (input: Partial<ProviderSubmitInput>) => {
  const result = validateProviderSubmit({ ...base, ...input });
  return result.kind === "reject"
    ? `reject:${result.message.key}`
    : result.issues.map((issue) => issue.key);
};

describe("validateProviderSubmit (REF-19)", () => {
  it("passes a complete custom provider", () => {
    expect(keys({})).toEqual([]);
  });

  it("collects soft issues in order", () => {
    expect(
      keys({
        name: " ",
        app: claudeChecks({ endpoint: "", apiKey: "" }, "Region"),
      }),
    ).toEqual([
      "providerForm.fillParameter",
      "providerForm.fillSupplierName",
      "providerForm.endpointRequired",
      "providerForm.apiKeyRequired",
    ]);
  });

  it("a hard reject discards earlier soft issues", () => {
    expect(
      keys({ name: "", pricing: { enabled: true, costMultiplier: "-1" } }),
    ).toBe("reject:settings.globalProxy.defaultCostMultiplierInvalid");
    expect(
      keys({ name: "", managedAuth: { isCopilot: true, isCodexOauth: false } }),
    ).toBe("reject:copilot.loginRequired");
  });

  it("skips endpoint/key checks for official and cloud providers", () => {
    const empty = claudeChecks({ endpoint: "", apiKey: "" });
    expect(keys({ category: "official", app: empty })).toEqual([]);
    expect(keys({ category: "cloud_provider", app: empty })).toEqual([]);
  });

  it("managed-auth Claude providers do not need a key (and Codex OAuth no endpoint)", () => {
    const empty = claudeChecks({ endpoint: "", apiKey: "" });
    expect(
      keys({
        app: empty,
        managedAuth: { isCopilot: true, isCodexOauth: false },
        copilotAuthenticated: true,
      }),
    ).toEqual(["providerForm.endpointRequired"]);
    expect(
      keys({
        app: empty,
        managedAuth: { isCopilot: false, isCodexOauth: true },
        codexOauthAuthenticated: true,
      }),
    ).toEqual([]);
  });

  it("checks endpoint and key for field-editor apps, not for apps without credentials", () => {
    expect(keys({ app: fieldAppChecks("", "") })).toEqual([
      "providerForm.endpointRequired",
      "providerForm.apiKeyRequired",
    ]);
    expect(keys({ app: fieldAppChecks("https://x", "") })).toEqual([
      "providerForm.apiKeyRequired",
    ]);
    // Codex / Gemini are not exempt even when the provider uses managed auth
    expect(
      keys({
        app: fieldAppChecks("", ""),
        managedAuth: { isCopilot: false, isCodexOauth: true },
        codexOauthAuthenticated: true,
      }),
    ).toEqual(["providerForm.endpointRequired", "providerForm.apiKeyRequired"]);
    expect(keys({ app: keyCheck("hermes.form") })).toEqual([]);
  });

  it("validates additive provider keys with the app's message prefix", () => {
    expect(keys({ app: keyCheck("opencode", { value: "" }) })).toBe(
      "reject:opencode.providerKeyRequired",
    );
    expect(keys({ app: keyCheck("hermes.form", { value: "Bad Key" }) })).toBe(
      "reject:hermes.form.providerKeyInvalid",
    );
    expect(
      keys({ app: keyCheck("openclaw", { existingKeys: ["my-key"] }) }),
    ).toBe("reject:openclaw.providerKeyDuplicate");
    expect(
      keys({ app: keyCheck("openclaw", { lockStateLoading: true }) }),
    ).toBe("reject:providerForm.providerKeyStatusLoading");
    expect(keys({ app: keyCheck("opencode", { modelCount: 0 }) })).toEqual([
      "opencode.modelsRequired",
    ]);
    // Apps that don't report a model count are not checked
    expect(keys({ app: keyCheck("openclaw") })).toEqual([]);
  });

  it("validates OMO other fields JSON", () => {
    const omo = (omoOtherFieldsStr: string) => ({ app: { omoOtherFieldsStr } });
    expect(keys(omo(""))).toEqual([]);
    expect(keys(omo("{bad"))).toBe("reject:omo.invalidJson");
    expect(keys(omo("[1]"))).toBe("reject:omo.jsonMustBeObject");
    expect(keys(omo('{"a":1}'))).toEqual([]);
  });

  it("nests the field label message for the JSON-object error", () => {
    const result = validateProviderSubmit({
      ...base,
      app: { omoOtherFieldsStr: "[1]" },
    });
    expect(result).toEqual({
      kind: "reject",
      message: {
        key: "omo.jsonMustBeObject",
        options: {
          field: {
            key: "omo.otherFields",
            options: { defaultValue: "Other Config" },
          },
          defaultValue: "{{field}} must be a JSON object",
        },
      },
    });
  });
});

describe("detectManagedAuth", () => {
  it("recognises Copilot by preset, existing meta or endpoint", () => {
    expect(
      detectManagedAuth({
        presetProviderType: undefined,
        initialProviderType: undefined,
        baseUrl: "https://api.githubcopilot.com",
      }),
    ).toEqual({ isCopilot: true, isCodexOauth: false });
    expect(
      detectManagedAuth({
        presetProviderType: "codex_oauth",
        initialProviderType: undefined,
        baseUrl: "",
      }),
    ).toEqual({ isCopilot: false, isCodexOauth: true });
  });
});
