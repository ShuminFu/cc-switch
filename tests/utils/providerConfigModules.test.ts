/** CCS-615: table tests for the split provider config helpers. */
import { describe, expect, it } from "vitest";
import {
  hasCommonConfigSnippet,
  updateCommonConfigSnippet,
  validateJsonConfig,
} from "@/utils/providerConfig/json/commonConfig";
import {
  applyTemplateValues,
  getApiKeyFromConfig,
  hasApiKeyField,
  setApiKeyInConfig,
} from "@/utils/providerConfig/json/apiKey";
import { hasTomlCommonConfigSnippet } from "@/utils/providerConfig/toml/commonConfig";
import {
  escapeTomlBasicString,
  finalizeTomlText,
  getTomlSectionRange,
  getTopLevelEndIndex,
  unescapeTomlBasicString,
} from "@/utils/providerConfig/toml/lines";
import {
  codexApiFormatFromWireApi,
  extractCodexWireApi,
  setCodexWireApi,
} from "@/utils/providerConfig/codex/wireApi";
import {
  extractCodexBaseUrl,
  setCodexBaseUrl,
} from "@/utils/providerConfig/codex/baseUrl";
import {
  extractCodexTopLevelInt,
  removeCodexTopLevelField,
  setCodexTopLevelInt,
} from "@/utils/providerConfig/codex/model";
import * as barrel from "@/utils/providerConfigUtils";

describe("json/commonConfig", () => {
  it.each([
    ["", ""],
    ["{}", ""],
    ['{"a":1}', ""],
    ["[]", "providerForm.validation.fieldMustBeObject"],
    ["null", "providerForm.validation.fieldMustBeObject"],
    ["{", "providerForm.validation.fieldJsonInvalid"],
  ])("validateJsonConfig(%j) -> %j", (value, expected) => {
    expect(validateJsonConfig(value, "x")).toBe(expected);
  });

  it.each([
    // [config, snippet, enabled, expected config]
    [
      '{"env":{"A":"1"}}',
      '{"env":{"B":"2"}}',
      true,
      { env: { A: "1", B: "2" } },
    ],
    [
      '{"env":{"A":"1","B":"2"}}',
      '{"env":{"B":"2"}}',
      false,
      { env: { A: "1" } },
    ],
    ['{"env":{"A":"1"}}', "  ", true, { env: { A: "1" } }],
    ["", '{"x":true}', true, { x: true }],
  ])(
    "updateCommonConfigSnippet(%s, %s, %s)",
    (config, snippet, enabled, expected) => {
      const result = updateCommonConfigSnippet(config, snippet, enabled);
      expect(result.error).toBeUndefined();
      expect(JSON.parse(result.updatedConfig)).toEqual(expected);
    },
  );

  it("reports unparsable configs and snippets", () => {
    expect(updateCommonConfigSnippet("{", "{}", true)).toEqual({
      updatedConfig: "{",
      error: "providerForm.validation.configParseFailedForCommon",
    });
    expect(updateCommonConfigSnippet("{}", "[1]", true).error).toBe(
      "providerForm.validation.fieldMustBeObject",
    );
  });

  it.each([
    ['{"env":{"A":"1","B":"2"}}', '{"env":{"B":"2"}}', true],
    ['{"env":{"A":"1"}}', '{"env":{"B":"2"}}', false],
    ['{"env":{"A":"1"}}', "", false],
    ['{"env":{"A":"1"}}', "[]", false],
    ["{", '{"a":1}', false],
  ])("hasCommonConfigSnippet(%s, %s) -> %s", (config, snippet, expected) => {
    expect(hasCommonConfigSnippet(config, snippet)).toBe(expected);
  });
});

describe("json/apiKey", () => {
  it.each([
    [
      '{"env":{"ANTHROPIC_AUTH_TOKEN":"t","ANTHROPIC_API_KEY":"k"}}',
      undefined,
      "t",
    ],
    ['{"env":{"ANTHROPIC_API_KEY":"k"}}', "claude", "k"],
    ['{"env":{"GEMINI_API_KEY":"g"}}', "gemini", "g"],
    ['{"env":{"CODEX_API_KEY":"c"}}', "codex", "c"],
    ['{"apiKey":"top","env":{}}', "claude", "top"],
    ['{"apiKey":"${KEY}","env":{"ANTHROPIC_API_KEY":"k"}}', "claude", "k"],
    ["{", "claude", ""],
  ])("getApiKeyFromConfig(%s, %s) -> %s", (config, app, expected) => {
    expect(getApiKeyFromConfig(config, app)).toBe(expected);
  });

  it.each([
    ['{"env":{"ANTHROPIC_API_KEY":""}}', "claude", true],
    ['{"env":{}}', "claude", false],
    ['{"env":{"GEMINI_API_KEY":""}}', "gemini", true],
    ['{"apiKey":""}', "codex", true],
    ["nope", "claude", false],
  ])("hasApiKeyField(%s, %s) -> %s", (config, app, expected) => {
    expect(hasApiKeyField(config, app)).toBe(expected);
  });

  it.each([
    // [config, options, expected env (null: unchanged text)]
    ['{"env":{"ANTHROPIC_API_KEY":"old"}}', {}, { ANTHROPIC_API_KEY: "new" }],
    ['{"env":{}}', {}, null],
    ['{"env":{}}', { createIfMissing: true }, { ANTHROPIC_AUTH_TOKEN: "new" }],
    [
      "{}",
      { createIfMissing: true, apiKeyField: "ANTHROPIC_API_KEY" },
      { ANTHROPIC_API_KEY: "new" },
    ],
    [
      '{"env":{}}',
      { createIfMissing: true, appType: "gemini" },
      { GEMINI_API_KEY: "new" },
    ],
    [
      '{"env":{"CODEX_API_KEY":"o"}}',
      { appType: "codex" },
      { CODEX_API_KEY: "new" },
    ],
  ])("setApiKeyInConfig(%s, %j)", (config, options, expectedEnv) => {
    const result = setApiKeyInConfig(config, "new", options);
    if (expectedEnv === null) {
      expect(result).toBe(config);
    } else {
      expect(JSON.parse(result).env).toEqual(expectedEnv);
    }
  });

  it("replaces template placeholders everywhere", () => {
    expect(
      applyTemplateValues(
        { url: "https://${HOST}/v1", list: ["${HOST}", 1], n: null },
        {
          HOST: {
            label: "Host",
            placeholder: "",
            defaultValue: "unused",
            editorValue: "a.example",
          },
        },
      ),
    ).toEqual({ url: "https://a.example/v1", list: ["a.example", 1], n: null });
  });
});

describe("toml helpers", () => {
  it.each([
    ["a = 1\n[x]\nb = 2", "[x]\nb = 3", false],
    ["a = 1\n[x]\nb = 2", "[x]\nb = 2", true],
    ["a = 1", "", false],
  ])(
    "hasTomlCommonConfigSnippet(%j, %j) -> %s",
    (config, snippet, expected) => {
      expect(hasTomlCommonConfigSnippet(config, snippet)).toBe(expected);
    },
  );

  it("finds section ranges and the top-level end", () => {
    const lines = ["a = 1", "[x]", "b = 2", "", "[y]", "c = 3"];
    expect(getTopLevelEndIndex(lines)).toBe(1);
    expect(getTomlSectionRange(lines, "x")).toEqual({
      headerLineIndex: 1,
      bodyStartIndex: 2,
      bodyEndIndex: 4,
    });
    expect(getTomlSectionRange(lines, "y")).toEqual({
      headerLineIndex: 4,
      bodyStartIndex: 5,
      bodyEndIndex: 6,
    });
    expect(getTomlSectionRange(lines, "z")).toBeUndefined();
    expect(finalizeTomlText(["", "", "a", "", "", "", "b"])).toBe("a\n\nb");
  });

  it.each(["plain", 'quote " and \\ back', "tab\tnew\nline", "\u0001"])(
    "basic strings round-trip %j",
    (value) => {
      expect(unescapeTomlBasicString(escapeTomlBasicString(value))).toBe(value);
    },
  );
});

describe("codex helpers", () => {
  it.each([
    ['wire_api = "chat"', "chat", "openai_chat"],
    ["wire_api = 'responses'", "responses", "openai_responses"],
    ['model = "x"', undefined, undefined],
  ])("wire_api of %j", (config, wireApi, format) => {
    expect(extractCodexWireApi(config)).toBe(wireApi);
    if (wireApi) expect(codexApiFormatFromWireApi(wireApi)).toBe(format);
  });

  it("writes wire_api and base_url into the active provider section", () => {
    const config = [
      'model_provider = "relay"',
      "",
      "[model_providers.relay]",
      'name = "relay"',
      'base_url = "https://old.example.com/v1"',
      'wire_api = "responses"',
    ].join("\n");
    const withUrl = setCodexBaseUrl(config, "https://new.example.com/v1");
    expect(extractCodexBaseUrl(withUrl)).toBe("https://new.example.com/v1");
    const withWire = setCodexWireApi(withUrl, "chat");
    expect(extractCodexWireApi(withWire)).toBe("chat");
    expect(withWire).toContain("[model_providers.relay]");
  });

  it.each([
    ["model_context_window = 1000\n[x]\nmodel_context_window = 5", 1000],
    ["[x]\nmodel_context_window = 5", undefined],
  ])("top-level ints in %j", (config, expected) => {
    expect(extractCodexTopLevelInt(config, "model_context_window")).toBe(
      expected,
    );
  });

  it("sets and removes top-level ints", () => {
    const set = setCodexTopLevelInt("[x]\na = 1", "model_context_window", 42);
    expect(extractCodexTopLevelInt(set, "model_context_window")).toBe(42);
    expect(
      extractCodexTopLevelInt(
        removeCodexTopLevelField(set, "model_context_window"),
        "model_context_window",
      ),
    ).toBeUndefined();
  });

  it("the barrel keeps the original public API", () => {
    expect(Object.keys(barrel).sort()).toEqual(
      [
        "applyTemplateValues",
        "codexApiFormatFromWireApi",
        "extractCodexBaseUrl",
        "extractCodexExperimentalBearerToken",
        "extractCodexModelName",
        "extractCodexTopLevelInt",
        "extractCodexWireApi",
        "getApiKeyFromConfig",
        "getCodexBaseUrl",
        "hasApiKeyField",
        "hasCommonConfigSnippet",
        "hasTomlCommonConfigSnippet",
        "isCodexAnthropicWireApi",
        "isCodexChatWireApi",
        "isCodexGoalModeEnabled",
        "isCodexRemoteCompactionEnabled",
        "removeCodexTopLevelField",
        "setApiKeyInConfig",
        "setCodexBaseUrl",
        "setCodexGoalMode",
        "setCodexModelName",
        "setCodexRemoteCompaction",
        "setCodexTopLevelInt",
        "setCodexWireApi",
        "updateCodexExperimentalBearerToken",
        "updateCommonConfigSnippet",
        "validateJsonConfig",
      ].sort(),
    );
  });
});
