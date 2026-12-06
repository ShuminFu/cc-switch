import { act, renderHook } from "@testing-library/react";
import i18n from "i18next";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import { useCodexConfigState } from "@/components/providers/forms/hooks/useCodexConfigState";
import { useGeminiConfigState } from "@/components/providers/forms/hooks/useGeminiConfigState";

// tests/setupTests.ts initialises i18next with empty resources; load the real
// bundles so the hooks' messages can be compared with the locale files.
beforeAll(async () => {
  i18n.addResourceBundle("en", "translation", en, true, true);
  i18n.addResourceBundle("zh", "translation", zh, true, true);
  await i18n.changeLanguage("en");
});

afterAll(async () => {
  await i18n.changeLanguage("zh");
});

describe("useCodexConfigState auth validation", () => {
  it.each([
    ["{bad", en.providerForm.validation.invalidJsonFormat],
    ["[1]", en.providerForm.validation.authMustBeObject],
    ["null", en.providerForm.validation.authMustBeObject],
    ["", ""],
    ['{"OPENAI_API_KEY":"sk"}', ""],
  ])("auth %j -> %j", (auth, expected) => {
    const { result } = renderHook(() => useCodexConfigState({}));

    act(() => {
      result.current.setCodexAuth(auth);
    });

    expect(result.current.codexAuthError).toBe(expected);
  });

  it("uses the current UI language", async () => {
    await act(() => i18n.changeLanguage("zh"));
    const { result } = renderHook(() => useCodexConfigState({}));

    act(() => {
      result.current.setCodexAuth("{bad");
    });

    expect(result.current.codexAuthError).toBe(
      zh.providerForm.validation.invalidJsonFormat,
    );
    await act(() => i18n.changeLanguage("en"));
  });
});

describe("useGeminiConfigState config validation", () => {
  it.each([
    ["{bad", en.providerForm.validation.invalidJsonFormat],
    ["[1]", en.providerForm.validation.configMustBeObject],
    ["", ""],
    ['{"timeout":1}', ""],
  ])("config %j -> %j", (config, expected) => {
    const { result } = renderHook(() => useGeminiConfigState({}));

    act(() => {
      result.current.handleGeminiConfigChange(config);
    });

    expect(result.current.configError).toBe(expected);
  });
});
