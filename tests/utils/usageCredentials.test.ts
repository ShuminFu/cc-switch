import { describe, expect, it } from "vitest";
import { extractCredentials } from "@/utils/usageCredentials";
import type { Provider } from "@/types";

const provider = (settingsConfig: unknown, name = "P") =>
  ({ id: "p", name, settingsConfig }) as unknown as Provider;

describe("extractCredentials (REF-23)", () => {
  it("reads Claude env with backend-compatible fallbacks and trims the slash", () => {
    expect(
      extractCredentials(
        provider({
          env: {
            ANTHROPIC_API_KEY: "k2",
            ANTHROPIC_BASE_URL: "https://a.test/",
          },
        }),
        "claude",
      ),
    ).toEqual({ apiKey: "k2", baseUrl: "https://a.test" });
  });

  it("reads Codex auth and falls back to the TOML bearer token", () => {
    const toml = [
      'model_provider = "x"',
      "[model_providers.x]",
      'base_url = "https://c.test/v1"',
      'experimental_bearer_token = "tok"',
    ].join("\n");
    const creds = extractCredentials(
      provider({ auth: {}, config: toml }),
      "codex",
    );
    expect(creds.apiKey).toBe("tok");
    expect(creds.baseUrl).toBe("https://c.test/v1");
  });

  it("handles the flat Hermes / OpenClaw / OpenCode shapes", () => {
    expect(
      extractCredentials(
        provider({ api_key: "h", base_url: "https://h" }),
        "hermes",
      ),
    ).toEqual({ apiKey: "h", baseUrl: "https://h" });
    expect(
      extractCredentials(
        provider({ apiKey: "o", baseUrl: "https://o//" }),
        "openclaw",
      ),
    ).toEqual({ apiKey: "o", baseUrl: "https://o" });
    expect(
      extractCredentials(
        provider({ options: { apiKey: "c", baseURL: "https://oc" } }),
        "opencode",
      ),
    ).toEqual({ apiKey: "c", baseUrl: "https://oc" });
  });

  it("tolerates missing or malformed configs", () => {
    expect(extractCredentials(provider(null), "claude")).toEqual({
      apiKey: undefined,
      baseUrl: undefined,
    });
    expect(extractCredentials(provider({ env: "nope" }), "gemini")).toEqual({
      apiKey: undefined,
      baseUrl: undefined,
    });
  });
});
