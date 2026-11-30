import { screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import { server } from "../msw/server";
import { useRealZhLocale } from "../utils/realLocale";
import {
  renderProviderForm,
  submitAndGetPayload,
  type ProviderFormInitialData,
} from "./providerFormTestUtils";

useRealZhLocale();

/**
 * REF-11: the edit dialog keeps one ProviderForm mounted and swaps its
 * initialData. Opening provider A and then provider B must show (and save)
 * only B's values, including fields the old reset effect never touched.
 */

function mockAuthenticated() {
  server.use(
    http.post("http://tauri.local/auth_get_status", async ({ request }) => {
      const { authProvider } = (await request.json()) as {
        authProvider: string;
      };
      return HttpResponse.json({
        provider: authProvider,
        authenticated: true,
        default_account_id: "acc-b",
        accounts: ["acc-a", "acc-b", "gh-a", "gh-b"].map((id) => ({
          id,
          provider: authProvider,
          login: id,
          avatar_url: null,
          authenticated_at: 0,
          is_default: id === "acc-b",
        })),
      });
    }),
  );
}

async function openAThenB(
  appId: "claude" | "codex",
  a: ProviderFormInitialData,
  b: ProviderFormInitialData,
) {
  const { onSubmit, rerender } = renderProviderForm(appId, a, {
    providerId: "provider-a",
  });
  await screen.findByDisplayValue(a?.name ?? "");
  rerender(b, "provider-b");
  await screen.findByDisplayValue(b?.name ?? "");
  if (appId === "codex") {
    // REF-17: Codex fields are read from config.toml by the backend
    // asynchronously; save is only valid once B's base URL has been read.
    await screen.findByDisplayValue("https://b/v1", undefined, {
      timeout: 3000,
    });
  }
  // Let async auth / config queries settle.
  await new Promise((r) => setTimeout(r, 50));
  return submitAndGetPayload(onSubmit);
}

describe("ProviderForm: switching the edited provider (REF-11)", () => {
  it("Claude: Codex OAuth fast mode, account id and api format follow B", async () => {
    mockAuthenticated();
    const values = await openAThenB(
      "claude",
      {
        name: "Provider A",
        category: "third_party",
        settingsConfig: { env: { ANTHROPIC_BASE_URL: "https://a" } },
        meta: {
          providerType: "codex_oauth",
          codexFastMode: true,
          apiFormat: "openai_responses",
          apiKeyField: "ANTHROPIC_API_KEY",
          authBinding: {
            source: "managed_account",
            authProvider: "codex_oauth",
            accountId: "acc-a",
          },
        },
      },
      {
        name: "Provider B",
        category: "third_party",
        settingsConfig: { env: { ANTHROPIC_BASE_URL: "https://b" } },
        meta: {
          providerType: "codex_oauth",
          codexFastMode: false,
          apiFormat: "openai_chat",
          authBinding: {
            source: "managed_account",
            authProvider: "codex_oauth",
            accountId: "acc-b",
          },
        },
      },
    );

    expect(values.name).toBe("Provider B");
    expect(values.meta?.codexFastMode).toBe(false);
    expect(values.meta?.apiFormat).toBe("openai_chat");
    expect(values.meta?.apiKeyField).toBeUndefined();
    expect(values.meta?.authBinding).toEqual({
      source: "managed_account",
      authProvider: "codex_oauth",
      accountId: "acc-b",
    });
  });

  it("Claude: the GitHub Copilot account id follows B", async () => {
    mockAuthenticated();
    const copilot = (name: string, accountId: string) => ({
      name,
      category: "third_party" as const,
      settingsConfig: {
        env: { ANTHROPIC_BASE_URL: "https://api.githubcopilot.com" },
      },
      meta: {
        providerType: "github_copilot" as const,
        githubAccountId: accountId,
      },
    });
    const values = await openAThenB(
      "claude",
      copilot("Provider A", "gh-a"),
      copilot("Provider B", "gh-b"),
    );

    expect(values.meta?.githubAccountId).toBe("gh-b");
    expect(values.meta?.authBinding?.accountId).toBe("gh-b");
  });

  it("Codex: api format, impersonation, output cap and auth field follow B", async () => {
    const toml = (url: string) =>
      `model_provider = "p"\nmodel = "m"\n\n[model_providers.p]\nname = "p"\nbase_url = "${url}"\nwire_api = "responses"`;
    const values = await openAThenB(
      "codex",
      {
        name: "Provider A",
        category: "custom",
        settingsConfig: {
          auth: { OPENAI_API_KEY: "sk-a" },
          config: toml("https://a/v1"),
        },
        meta: {
          apiFormat: "anthropic",
          impersonateClaudeCode: true,
          maxOutputTokens: 4096,
          apiKeyField: "ANTHROPIC_API_KEY",
          isFullUrl: true,
        },
      },
      {
        name: "Provider B",
        category: "custom",
        settingsConfig: {
          auth: { OPENAI_API_KEY: "sk-b" },
          config: toml("https://b/v1"),
        },
        meta: { apiFormat: "anthropic" },
      },
    );

    await waitFor(() => expect(values.name).toBe("Provider B"));
    expect(JSON.parse(values.settingsConfig).auth).toEqual({
      OPENAI_API_KEY: "sk-b",
    });
    expect(values.meta?.apiFormat).toBe("anthropic");
    expect(values.meta?.impersonateClaudeCode).toBeUndefined();
    expect(values.meta?.maxOutputTokens).toBeUndefined();
    expect(values.meta?.apiKeyField).toBeUndefined();
    expect(values.meta?.isFullUrl).toBeUndefined();
  });

  it("Claude: pricing, endpoint auto-select, user agent and overrides follow B", async () => {
    const values = await openAThenB(
      "claude",
      {
        name: "Provider A",
        category: "custom",
        settingsConfig: {
          env: { ANTHROPIC_BASE_URL: "https://a", ANTHROPIC_AUTH_TOKEN: "k" },
        },
        meta: {
          costMultiplier: "2",
          pricingModelSource: "response",
          endpointAutoSelect: false,
          customUserAgent: "agent-a",
          localProxyRequestOverrides: { headers: { "x-a": "1" } },
        },
      },
      {
        name: "Provider B",
        category: "custom",
        settingsConfig: {
          env: { ANTHROPIC_BASE_URL: "https://b", ANTHROPIC_AUTH_TOKEN: "k" },
        },
        meta: {},
      },
    );

    expect(values.name).toBe("Provider B");
    expect(values.meta?.costMultiplier).toBeUndefined();
    expect(values.meta?.pricingModelSource).toBeUndefined();
    expect(values.meta?.endpointAutoSelect).toBe(true);
    expect(values.meta?.customUserAgent).toBeUndefined();
    expect(values.meta?.localProxyRequestOverrides).toBeUndefined();
  });
});
