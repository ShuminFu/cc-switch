import { describe, expect, it } from "vitest";
import type { AppId } from "@/lib/api";
import {
  resolveSubmitProviderKey,
  selectSettingsConfig,
} from "@/components/providers/forms/adapters/submitPayload";

const sources = {
  fallback: '  {"env":{"A":"1"}}  ',
  codex: {
    auth: '{"OPENAI_API_KEY":"k"}',
    config: 'model = "gpt"\n',
    catalogModels: [],
  },
  gemini: {
    env: "GEMINI_API_KEY=x",
    config: "",
    parseEnv: (env: string) =>
      Object.fromEntries(env.split("\n").map((l) => l.split("="))),
  },
  omo: {
    agents: { a: { model: "m" } },
    categories: {},
    otherFieldsStr: "",
  },
};

describe("selectSettingsConfig (REF-19)", () => {
  it("uses the trimmed JSON editor text for apps without field editors", () => {
    for (const app of [
      "claude",
      "claude-desktop",
      "grokbuild",
      "openclaw",
      "hermes",
    ] as AppId[]) {
      expect(selectSettingsConfig(app, undefined, sources)).toBe(
        '{"env":{"A":"1"}}',
      );
    }
    expect(selectSettingsConfig("opencode", "custom", sources)).toBe(
      '{"env":{"A":"1"}}',
    );
  });

  it("assembles Codex auth + config", () => {
    const out = JSON.parse(selectSettingsConfig("codex", "custom", sources));
    expect(out.auth).toEqual({ OPENAI_API_KEY: "k" });
    expect(typeof out.config).toBe("string");
  });

  it("assembles Gemini env", () => {
    const out = JSON.parse(selectSettingsConfig("gemini", undefined, sources));
    expect(out.env).toEqual({ GEMINI_API_KEY: "x" });
  });

  it("assembles OMO drafts only for the OMO categories", () => {
    const omo = JSON.parse(selectSettingsConfig("opencode", "omo", sources));
    expect(omo.agents).toEqual({ a: { model: "m" } });
    const slim = JSON.parse(
      selectSettingsConfig("opencode", "omo-slim", sources),
    );
    expect(slim.agents).toEqual({ a: { model: "m" } });
  });
});

describe("resolveSubmitProviderKey (REF-19)", () => {
  const keys = { opencode: "oc-key", openclaw: "claw-key", hermes: "h-key" };
  const randomId = () => "abcdef1234567890";

  it("picks each additive app's own key and leaves other apps unset", () => {
    const base = { category: undefined, isEditMode: false, keys, randomId };
    expect(resolveSubmitProviderKey("opencode", base)).toBe("oc-key");
    expect(resolveSubmitProviderKey("openclaw", base)).toBe("claw-key");
    expect(resolveSubmitProviderKey("hermes", base)).toBe("h-key");
    expect(resolveSubmitProviderKey("claude", base)).toBeUndefined();
    expect(resolveSubmitProviderKey("codex", base)).toBeUndefined();
  });

  it("generates OMO keys on create and keeps the existing key on edit", () => {
    expect(
      resolveSubmitProviderKey("opencode", {
        category: "omo",
        isEditMode: false,
        keys,
        randomId,
      }),
    ).toBe("omo-abcdef12");
    expect(
      resolveSubmitProviderKey("opencode", {
        category: "omo-slim",
        isEditMode: false,
        keys,
        randomId,
      }),
    ).toBe("omo-slim-abcdef12");
    expect(
      resolveSubmitProviderKey("opencode", {
        category: "omo",
        isEditMode: true,
        keys,
        randomId,
      }),
    ).toBeUndefined();
  });
});
