import fs from "node:fs";
import path from "node:path";
import { renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { AppId } from "@/lib/api";
import { useProviderCategory } from "@/components/providers/forms/hooks/useProviderCategory";
import { useSpeedTestEndpoints } from "@/components/providers/forms/hooks/useSpeedTestEndpoints";
import { useCustomEndpoints } from "@/components/providers/forms/hooks/useCustomEndpoints";
import { useApiKeyLink } from "@/components/providers/forms/hooks/useApiKeyLink";
import { useBaseUrlState } from "@/components/providers/forms/hooks/useBaseUrlState";
import {
  PROVIDER_FORM_APP_TRAITS,
  categoryForPresetId,
} from "@/components/providers/forms/adapters/appTraits";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";

const ALL_APPS: AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

describe("REF-10: provider-form hooks read per-app traits", () => {
  it("forms/hooks/ has no appId/appType === branches", () => {
    const dir = path.resolve("src/components/providers/forms/hooks");
    const offenders = fs
      .readdirSync(dir)
      .filter((f) => /\.(ts|tsx)$/.test(f))
      .flatMap((f) =>
        fs
          .readFileSync(path.join(dir, f), "utf8")
          .split("\n")
          .map((line, i) => ({ f, i: i + 1, line }))
          .filter(({ line }) => /\b(appId|appType)\s*[!=]==/.test(line)),
      )
      .map(({ f, i }) => `${f}:${i}`);
    expect(offenders).toEqual([]);
  });

  it("covers every app", () => {
    expect(Object.keys(PROVIDER_FORM_APP_TRAITS).sort()).toEqual(
      [...ALL_APPS].sort(),
    );
  });

  it("category: same lookup as the old per-app if-chain", () => {
    const officialCodex = codexProviderPresets.findIndex(
      (p) => p.isOfficial && !p.category,
    );
    if (officialCodex >= 0) {
      expect(categoryForPresetId("codex", `codex-${officialCodex}`)).toEqual({
        matched: true,
        category: "official",
      });
    }
    expect(categoryForPresetId("gemini", "gemini-1")).toEqual({
      matched: true,
      category: geminiProviderPresets[1].category || undefined,
    });
    expect(categoryForPresetId("hermes", "hermes-0").category).toBe(
      hermesProviderPresets[0].category || undefined,
    );
    // prefix must be the active app, index must exist
    expect(categoryForPresetId("claude", "codex-0").matched).toBe(false);
    expect(categoryForPresetId("claude", "claude-desktop-0").matched).toBe(
      false,
    );
    expect(
      categoryForPresetId("claude-desktop", "claude-desktop-0").matched,
    ).toBe(false);
    expect(categoryForPresetId("grokbuild", "grokbuild-0").matched).toBe(false);
    expect(categoryForPresetId("claude", "claude-99999").matched).toBe(false);

    const { result } = renderHook(() =>
      useProviderCategory({
        appId: "claude",
        selectedPresetId: "claude-0",
        isEditMode: false,
      }),
    );
    expect(result.current.category).toBe(
      providerPresets[0].category ||
        (providerPresets[0].isOfficial ? "official" : undefined),
    );
  });

  it("api key link is offered for every app except Grok Build", () => {
    for (const appId of ALL_APPS) {
      const { result } = renderHook(() =>
        useApiKeyLink({
          appId,
          category: "third_party",
          selectedPresetId: null,
          presetEntries: [],
          formWebsiteUrl: "",
        }),
      );
      expect(result.current.shouldShowApiKeyLink).toBe(appId !== "grokbuild");
    }
  });

  it("speed-test candidates: env for Claude/Gemini, TOML for Codex, none otherwise", () => {
    const run = (appId: AppId) =>
      renderHook(() =>
        useSpeedTestEndpoints({
          appId,
          selectedPresetId: null,
          presetEntries: [],
          baseUrl: "https://env.example/",
          codexBaseUrl: "https://toml.example",
        }),
      ).result.current.map((e) => e.url);
    expect(run("claude")).toEqual(["https://env.example"]);
    expect(run("gemini")).toEqual(["https://env.example"]);
    expect(run("codex")).toEqual(["https://toml.example"]);
    for (const appId of ["claude-desktop", "opencode", "hermes"] as AppId[]) {
      expect(run(appId)).toEqual([]);
    }
  });

  it("custom endpoints seed from Codex's TOML URL only for Codex", () => {
    const run = (appId: AppId) =>
      Object.keys(
        renderHook(() =>
          useCustomEndpoints({
            appId,
            selectedPresetId: null,
            presetEntries: [],
            draftCustomEndpoints: [],
            baseUrl: "https://env.example",
            codexBaseUrl: "https://toml.example",
          }),
        ).result.current ?? {},
      );
    expect(run("codex")).toEqual(["https://toml.example"]);
    expect(run("claude")).toEqual(["https://env.example"]);
    expect(run("openclaw")).toEqual(["https://env.example"]);
  });

  it("base URL mirrors the app's config field", () => {
    const run = (appType: AppId, settingsConfig: string) =>
      renderHook(() =>
        useBaseUrlState({
          appType,
          category: "third_party",
          settingsConfig,
          onSettingsConfigChange: () => {},
        }),
      ).result.current;
    const anthropic = JSON.stringify({
      env: { ANTHROPIC_BASE_URL: "https://a.example" },
    });
    expect(run("claude", anthropic).baseUrl).toBe("https://a.example");
    expect(run("claude-desktop", anthropic).baseUrl).toBe("https://a.example");
    expect(run("gemini", anthropic).baseUrl).toBe("");
    expect(
      run(
        "gemini",
        JSON.stringify({
          env: { GOOGLE_GEMINI_BASE_URL: "https://g.example" },
        }),
      ).baseUrl,
    ).toBe("https://g.example");
    // Codex's base URL lives in config.toml and is owned by
    // useCodexConfigState (backend TOML editor, REF-17).
    expect(run("codex", anthropic).baseUrl).toBe("");
    expect(run("hermes", anthropic).baseUrl).toBe("");
  });
});
