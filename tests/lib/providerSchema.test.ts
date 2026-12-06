import i18n from "i18next";
import {
  afterAll,
  afterEach,
  beforeAll,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import { providerSchema } from "@/lib/schemas/provider";

// tests/setupTests.ts initialises the global i18next instance with empty
// resources, so load the real bundles the schema translates from.
const enValidation = en.providerForm.validation;

const fill = (template: string, values: Record<string, string | number>) =>
  template.replace(/\{\{\s*(\w+)\s*\}\}/g, (_, key: string) =>
    String(values[key]),
  );

const messagesByField = (input: Record<string, unknown>) => {
  const result = providerSchema.safeParse({ name: "x", ...input });
  const messages: Record<string, string[]> = {};
  for (const issue of result.success ? [] : result.error.issues) {
    const field = String(issue.path[0]);
    (messages[field] ??= []).push(issue.message);
  }
  return messages;
};

const settingsConfigMessage = (settingsConfig: string) =>
  messagesByField({ settingsConfig }).settingsConfig?.[0];

const throwOnNextParse = (error: Error) =>
  vi.spyOn(JSON, "parse").mockImplementationOnce(() => {
    throw error;
  });

describe("providerSchema messages", () => {
  beforeAll(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    i18n.addResourceBundle("zh", "translation", zh, true, true);
    await i18n.changeLanguage("en");
  });

  afterEach(async () => {
    vi.restoreAllMocks();
    await i18n.changeLanguage("en");
  });

  afterAll(async () => {
    await i18n.changeLanguage("zh");
  });

  it("accepts a valid provider", () => {
    expect(
      providerSchema.safeParse({
        name: "Relay",
        websiteUrl: "https://example.com",
        settingsConfig: '{"env":{}}',
      }).success,
    ).toBe(true);
    expect(
      providerSchema.safeParse({
        name: "Relay",
        websiteUrl: "",
        settingsConfig: "{}",
      }).success,
    ).toBe(true);
  });

  it("uses the en texts for an invalid URL and an empty config", () => {
    const messages = messagesByField({ websiteUrl: "x", settingsConfig: "" });

    expect(messages.websiteUrl).toEqual([enValidation.invalidUrl]);
    expect(messages.settingsConfig?.[0]).toBe(enValidation.configRequired);
  });

  it("builds the message for real invalid JSON from an en jsonInvalid* key", () => {
    // jsonInvalidAtPosition / AtLine / Detail all start with this en prefix.
    const prefix = enValidation.jsonInvalidDetail.split("{{")[0];
    expect(prefix.trim()).not.toBe("");
    expect(settingsConfigMessage("{")?.startsWith(prefix)).toBe(true);
  });

  it("reports the position from V8-style messages", () => {
    throwOnNextParse(
      new SyntaxError("Unexpected token } in JSON at position 7"),
    );

    expect(settingsConfigMessage("{}")).toBe(
      fill(enValidation.jsonInvalidAtPosition, {
        detail: "Unexpected token }",
        position: 7,
      }),
    );
  });

  it("reports line and column from Firefox-style messages", () => {
    throwOnNextParse(
      new SyntaxError(
        "JSON.parse: unexpected character at line 2 column 5 of the JSON data",
      ),
    );

    expect(settingsConfigMessage("{}")).toBe(
      fill(enValidation.jsonInvalidAtLine, { line: 2, column: 5 }),
    );
  });

  it("passes other syntax errors through without the JSON.parse prefix", () => {
    throwOnNextParse(new SyntaxError("JSON.parse: unterminated string"));

    expect(settingsConfigMessage("{}")).toBe(
      fill(enValidation.jsonInvalidDetail, { detail: "unterminated string" }),
    );
  });

  it("falls back to the generic message for non-syntax errors", () => {
    throwOnNextParse(new Error("boom"));

    expect(settingsConfigMessage("{}")).toBe(enValidation.jsonInvalid);
  });

  it("keeps the previous Chinese wording for zh", async () => {
    await i18n.changeLanguage("zh");

    const messages = messagesByField({ websiteUrl: "x", settingsConfig: "" });
    expect(messages.websiteUrl).toEqual(["请输入有效的网址"]);
    expect(messages.settingsConfig?.[0]).toBe("请填写配置内容");

    throwOnNextParse(new Error("boom"));
    expect(settingsConfigMessage("{}")).toBe("配置 JSON 格式错误");

    throwOnNextParse(
      new SyntaxError("JSON.parse: unexpected character at line 1 column 23"),
    );
    expect(settingsConfigMessage("{}")).toBe(
      "JSON 格式错误：第 1 行，第 23 列",
    );

    throwOnNextParse(
      new SyntaxError("Unexpected token } in JSON at position 7"),
    );
    expect(settingsConfigMessage("{}")).toBe(
      "JSON 格式错误：Unexpected token }（位置：7）",
    );
  });
});
