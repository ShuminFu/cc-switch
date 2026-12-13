import { describe, expect, it } from "vitest";
import {
  buildCodexSettings,
  buildGeminiSettings,
  parseJsonObjectEditor,
} from "@/components/providers/forms/helpers/buildAppSettings";

describe("buildAppSettings", () => {
  it("treats empty JSON editor text as {}", () => {
    expect(parseJsonObjectEditor("  ")).toEqual({ ok: true, value: {} });
  });

  it("reports invalid JSON with the parser detail", () => {
    const result = parseJsonObjectEditor("{ bad");
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.error.code).toBe("invalidJson");
      expect(result.error.detail).toBeTruthy();
    }
  });

  it("rejects non-object JSON", () => {
    expect(parseJsonObjectEditor("[]")).toEqual({
      ok: false,
      error: { code: "notObject" },
    });
  });

  it("builds Codex settings and fails on broken auth or TOML", () => {
    const ok = buildCodexSettings({
      auth: "",
      config: 'model = "m"\n',
      catalogModels: [],
      category: "official",
    });
    expect(ok).toEqual({
      ok: true,
      settingsConfig: JSON.stringify({ auth: {}, config: 'model = "m"\n' }),
    });

    const badAuth = buildCodexSettings({
      auth: "{",
      config: "",
      catalogModels: [],
    });
    expect(badAuth.ok === false && badAuth.field).toBe("auth");

    const badToml = buildCodexSettings({
      auth: "{}",
      config: "a = = b",
      catalogModels: [],
    });
    expect(badToml.ok === false && badToml.field).toBe("config");
    expect(badToml.ok === false && badToml.error.code).toBe("invalidToml");
  });

  it("builds Gemini settings and fails on broken config JSON", () => {
    expect(buildGeminiSettings({ A: "1" }, "")).toEqual({
      ok: true,
      settingsConfig: JSON.stringify({ env: { A: "1" }, config: {} }),
    });
    const bad = buildGeminiSettings({}, "{ x");
    expect(bad.ok === false && bad.field).toBe("config");
  });
});
