import { describe, expect, it } from "vitest";
import {
  resolveOpencodeProviderKey,
  selectSettingsConfig,
} from "@/components/providers/forms/adapters/submitPayload";

const editor = '  {"env":{"A":"1"}}  ';
const codex = {
  kind: "codex" as const,
  auth: '{"OPENAI_API_KEY":"k"}',
  config: 'model = "gpt"\n',
  catalogModels: [],
};
const gemini = {
  kind: "gemini" as const,
  env: "GEMINI_API_KEY=x",
  config: "",
  parseEnv: (env: string) =>
    Object.fromEntries(env.split("\n").map((l) => l.split("="))),
};
const omo = {
  kind: "omo" as const,
  agents: { a: { model: "m" } },
  categories: { c: { model: "n" } },
  otherFieldsStr: "",
};

describe("selectSettingsConfig (REF-19)", () => {
  it("uses the trimmed JSON editor text for editor-sourced apps", () => {
    expect(selectSettingsConfig(editor, undefined, { kind: "editor" })).toBe(
      '{"env":{"A":"1"}}',
    );
    expect(selectSettingsConfig(editor, "custom", { kind: "editor" })).toBe(
      '{"env":{"A":"1"}}',
    );
  });

  it("assembles Codex auth + config", () => {
    const out = JSON.parse(selectSettingsConfig(editor, "custom", codex));
    expect(out.auth).toEqual({ OPENAI_API_KEY: "k" });
    expect(typeof out.config).toBe("string");
  });

  it("falls back to the editor text when Codex auth is not JSON", () => {
    expect(
      selectSettingsConfig(editor, "custom", { ...codex, auth: "{bad" }),
    ).toBe('{"env":{"A":"1"}}');
  });

  it("assembles Gemini env", () => {
    const out = JSON.parse(selectSettingsConfig(editor, undefined, gemini));
    expect(out.env).toEqual({ GEMINI_API_KEY: "x" });
  });

  it("assembles OMO drafts (categories only for full OMO)", () => {
    const full = JSON.parse(
      selectSettingsConfig(editor, "omo", { ...omo, category: "omo" }),
    );
    expect(full.agents).toEqual({ a: { model: "m" } });
    expect(full.categories).toEqual({ c: { model: "n" } });
    const slim = JSON.parse(
      selectSettingsConfig(editor, "omo-slim", {
        ...omo,
        category: "omo-slim",
      }),
    );
    expect(slim.agents).toEqual({ a: { model: "m" } });
    expect(slim.categories).toBeUndefined();
  });
});

describe("resolveOpencodeProviderKey (REF-19)", () => {
  const randomId = () => "abcdef1234567890";

  it("uses the form key for regular OpenCode providers", () => {
    for (const category of [undefined, "custom", "aggregator"] as const) {
      expect(
        resolveOpencodeProviderKey({
          key: "oc-key",
          category,
          isEditMode: false,
          randomId,
        }),
      ).toBe("oc-key");
    }
  });

  it("generates OMO keys on create and keeps the existing key on edit", () => {
    expect(
      resolveOpencodeProviderKey({
        key: "",
        category: "omo",
        isEditMode: false,
        randomId,
      }),
    ).toBe("omo-abcdef12");
    expect(
      resolveOpencodeProviderKey({
        key: "",
        category: "omo-slim",
        isEditMode: false,
        randomId,
      }),
    ).toBe("omo-slim-abcdef12");
    expect(
      resolveOpencodeProviderKey({
        key: "x",
        category: "omo",
        isEditMode: true,
        randomId,
      }),
    ).toBeUndefined();
  });
});
