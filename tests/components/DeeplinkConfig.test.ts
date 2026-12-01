import { describe, expect, it } from "vitest";
import {
  b64ToUtf8,
  isMcpImportResult,
  maskApiKey,
  maskValue,
  parseDeeplinkConfig,
} from "@/components/deeplink/deeplinkConfig";

/** CCS-1211: the config helpers split out of DeepLinkImportDialog. */
const b64 = (value: unknown) =>
  btoa(
    String.fromCodePoint(...new TextEncoder().encode(JSON.stringify(value))),
  );

describe("deeplinkConfig", () => {
  it("decodes UTF-8 base64", () => {
    expect(b64ToUtf8(b64("Grüße"))).toBe('"Grüße"');
  });

  it("parses the per-app config shapes", () => {
    expect(
      parseDeeplinkConfig(b64({ env: { A: "1" } }), "claude"),
    ).toMatchObject({ type: "claude", env: { A: "1" } });
    expect(
      parseDeeplinkConfig(b64({ auth: { K: "v" }, config: "x = 1" }), "codex"),
    ).toMatchObject({ type: "codex", auth: { K: "v" }, tomlConfig: "x = 1" });
    expect(parseDeeplinkConfig(b64({ G: "1" }), "gemini")).toMatchObject({
      type: "gemini",
      env: { G: "1" },
    });
    expect(parseDeeplinkConfig(b64({}), "opencode")).toBeNull();
    expect(parseDeeplinkConfig(undefined, "claude")).toBeNull();
    expect(parseDeeplinkConfig(btoa("{not json"), "claude")).toBeNull();
  });

  it("masks secret-looking values only", () => {
    expect(maskValue("API_KEY", "sk-1234567890")).toBe(
      `sk-12345${"*".repeat(12)}`,
    );
    expect(maskValue("API_KEY", "short")).toBe("short");
    expect(maskValue("BASE_URL", "https://example.com/long")).toBe(
      "https://example.com/long",
    );
  });

  it("masks API keys to their first four characters", () => {
    expect(maskApiKey("sk-abcdef", 3)).toBe("sk-a***");
    expect(maskApiKey("abc", 3)).toBe("****");
    expect(maskApiKey(undefined, 3)).toBe("****");
  });

  it("recognises an MCP summary without a type field", () => {
    expect(
      isMcpImportResult({ importedCount: 1, importedIds: ["a"], failed: [] }),
    ).toBe(true);
    expect(isMcpImportResult("provider-id")).toBe(false);
    expect(isMcpImportResult({ importedCount: 1 })).toBe(false);
  });
});
