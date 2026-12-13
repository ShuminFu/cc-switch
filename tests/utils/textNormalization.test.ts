import { parse as parseToml } from "smol-toml";
import { describe, expect, it } from "vitest";
import { normalizeTomlText } from "@/utils/textNormalization";
import { setCodexBaseUrl, setCodexWireApi } from "@/utils/providerConfigUtils";
import { buildCodexSettings } from "@/components/providers/forms/helpers/buildAppSettings";

const codexConfigWithCurlyQuotes = [
  'model_provider = "custom"',
  'model = "gpt-5"',
  'developer_instructions = "请用“简体中文”回答"',
  "note = 'it’s fine'",
  "",
  "[model_providers.custom]",
  'name = "custom"',
  'base_url = "https://old.example.com/v1"',
  'wire_api = "responses"',
  "",
].join("\n");

describe("normalizeTomlText", () => {
  it("leaves curly quotes inside string values untouched", () => {
    expect(normalizeTomlText(codexConfigWithCurlyQuotes)).toBe(
      codexConfigWithCurlyQuotes,
    );
    expect(normalizeTomlText('x = "a “b” c"')).toBe('x = "a “b” c"');
    expect(normalizeTomlText("note = 'it’s'")).toBe("note = 'it’s'");
  });

  it("repairs curly quotes used as string delimiters", () => {
    const repaired = normalizeTomlText("model = “gpt-5”");
    expect(repaired).toBe('model = "gpt-5"');
    expect(parseToml(repaired)).toEqual({ model: "gpt-5" });
  });

  it("returns the original text when neither version parses", () => {
    const broken = "model = “gpt-5”\n[broken";
    expect(normalizeTomlText(broken)).toBe(broken);
  });

  it("returns text without curly quotes unchanged", () => {
    expect(normalizeTomlText("a = 1")).toBe("a = 1");
    expect(normalizeTomlText("")).toBe("");
  });
});

describe("Codex setters with curly quotes inside strings", () => {
  it("setCodexBaseUrl keeps curly quotes in other values", () => {
    const updated = setCodexBaseUrl(
      codexConfigWithCurlyQuotes,
      "https://new.example.com/v1",
    );
    expect(updated).toContain('developer_instructions = "请用“简体中文”回答"');
    expect(updated).toContain("note = 'it’s fine'");
    const parsed = parseToml(updated) as any;
    expect(parsed.developer_instructions).toBe("请用“简体中文”回答");
    expect(parsed.model_providers.custom.base_url).toBe(
      "https://new.example.com/v1",
    );
  });

  it("setCodexWireApi keeps curly quotes and is a no-op when already set", () => {
    expect(setCodexWireApi(codexConfigWithCurlyQuotes, "responses")).toBe(
      codexConfigWithCurlyQuotes,
    );
    const changed = setCodexWireApi(
      codexConfigWithCurlyQuotes.replace(
        'wire_api = "responses"',
        'wire_api = "chat"',
      ),
      "responses",
    );
    expect(changed).toContain('developer_instructions = "请用“简体中文”回答"');
    expect(parseToml(changed)).toEqual(parseToml(codexConfigWithCurlyQuotes));
  });

  it("setCodexWireApi keeps blank lines inside multi-line strings", () => {
    const config = [
      'model_provider = "custom"',
      'developer_instructions = """',
      "first paragraph",
      "",
      "",
      "",
      "second paragraph",
      '"""',
      "",
      "[model_providers.custom]",
      'base_url = "https://api.example.com/v1"',
      'wire_api = "chat"',
      "",
    ].join("\n");

    const updated = setCodexWireApi(config, "responses");
    expect(updated).toBe(
      config.replace('wire_api = "chat"', 'wire_api = "responses"'),
    );
  });

  it("saving a non-official provider with wire_api responses is byte-identical", () => {
    const config = [
      'model_provider = "custom"',
      "# keep this comment",
      "developer_instructions = '''",
      "用“中文”回答",
      "",
      "",
      "it’s fine",
      "'''",
      "",
      "",
      "[model_providers.custom]",
      'base_url = "https://api.example.com/v1"',
      'wire_api = "responses" # native',
      "",
    ].join("\n");

    const result = buildCodexSettings({
      auth: "{}",
      config,
      catalogModels: [],
      category: "custom",
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(JSON.parse(result.settingsConfig).config).toBe(config);
    }
  });
});
