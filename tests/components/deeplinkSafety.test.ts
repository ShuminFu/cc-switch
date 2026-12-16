import { describe, expect, it } from "vitest";
import {
  decodeBase64Lenient,
  deepLinkPayloadError,
  formatCommandLine,
  getEndpointHost,
  isRiskyCommand,
  isSecretKey,
  maskIfSecret,
  maskSecret,
} from "@/components/deeplink/safety";

// CCS-088 / F4-22: the deep-link safety helpers had no direct tests.

const b64 = (text: string) =>
  btoa(String.fromCharCode(...new TextEncoder().encode(text)));

describe("deep-link safety helpers", () => {
  it("recognises secret-looking names", () => {
    for (const key of ["API_KEY", "x-auth-token", "DB_PASSWORD", "Cookie"]) {
      expect(isSecretKey(key)).toBe(true);
    }
    for (const key of ["BASE_URL", "MODEL", "region"]) {
      expect(isSecretKey(key)).toBe(false);
    }
  });

  it("masks values and keeps a prefix only for long ones", () => {
    expect(maskSecret("abc")).toBe("****");
    expect(maskSecret("abcdefgh")).toBe("*".repeat(12));
    expect(maskSecret("sk-1234567890abcdef")).toBe(`sk-1${"*".repeat(12)}`);
    expect(maskIfSecret("API_KEY", "sk-1234567890abcdef")).toBe(
      `sk-1${"*".repeat(12)}`,
    );
    expect(maskIfSecret("BASE_URL", "https://x")).toBe("https://x");
    expect(maskIfSecret("PORT", 8080)).toBe("8080");
  });

  it("shows the endpoint host with port, or the raw input", () => {
    expect(getEndpointHost(" https://api.example.com:8443/v1 ")).toBe(
      "api.example.com:8443",
    );
    expect(getEndpointHost("not a url")).toBe("not a url");
  });

  it("renders an unambiguous command line", () => {
    expect(formatCommandLine("npx", ["-y", "pkg", "a b", "", "$(x)"])).toBe(
      'npx -y pkg "a b" "" "$(x)"',
    );
    expect(formatCommandLine("node", "not-an-array")).toBe("node");
    expect(formatCommandLine(undefined, [1, { a: 1 }])).toBe(
      ' 1 "{\\"a\\":1}"',
    );
  });

  it("flags shells, downloaders, interpreter one-liners and metacharacters", () => {
    expect(isRiskyCommand("C:\\Windows\\System32\\cmd.exe", ["/c", "x"])).toBe(
      true,
    );
    expect(isRiskyCommand("/usr/bin/curl", [])).toBe(true);
    expect(isRiskyCommand("python3", ["-c", "print(1)"])).toBe(true);
    expect(isRiskyCommand("node", ["--eval=1"])).toBe(true);
    expect(isRiskyCommand("npx", ["pkg", "&&", "rm"])).toBe(true);
    expect(isRiskyCommand("npx", ["pkg; wget x"])).toBe(true);
    expect(isRiskyCommand("npx", ["-y", "@scope/mcp-server"])).toBe(false);
    expect(isRiskyCommand("node", ["server.js"])).toBe(false);
    expect(isRiskyCommand(42, ["-c"])).toBe(false);
  });

  it("decodes UTF-8 Base64 leniently and rejects garbage", () => {
    expect(decodeBase64Lenient(b64("héllo 你好"))).toBe("héllo 你好");
    expect(decodeBase64Lenient("%%%")).toBeNull();
  });

  it("reports payloads the dialog cannot show", () => {
    const mcp = (config: string) =>
      deepLinkPayloadError({ resource: "mcp", app: "claude", config });
    expect(mcp(b64('{"mcpServers":{"a":{"command":"x"}}}'))).toBe(false);
    expect(mcp(b64('{"mcpServers":[]}'))).toBe(true);
    expect(mcp(b64("{not json"))).toBe(true);
    expect(mcp("%%%")).toBe(true);
    expect(
      deepLinkPayloadError({
        resource: "prompt",
        app: "claude",
        content: b64("# prompt"),
      }),
    ).toBe(false);
    expect(
      deepLinkPayloadError({
        resource: "provider",
        app: "claude",
        usageScript: "%%%",
      }),
    ).toBe(true);
    expect(deepLinkPayloadError({ resource: "skill", app: "claude" })).toBe(
      false,
    );
  });
});
