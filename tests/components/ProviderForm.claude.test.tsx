import { fireEvent, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { server } from "../msw/server";
import { useRealZhLocale } from "../utils/realLocale";
import {
  clickSave,
  renderProviderForm,
  submitAndGetPayload,
} from "./providerFormTestUtils";
import { PROVIDER_PAYLOAD_KEYS } from "@/components/providers/forms/adapters/payload";

const toastErrorMock = vi.hoisted(() => vi.fn());
vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastErrorMock(...args),
    success: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

useRealZhLocale();

beforeEach(() => {
  toastErrorMock.mockReset();
});

function mockManagedAuth(authenticated: Record<string, boolean>) {
  server.use(
    http.post("http://tauri.local/auth_get_status", async ({ request }) => {
      const { authProvider } = (await request.json()) as {
        authProvider: string;
      };
      const ok = authenticated[authProvider] === true;
      return HttpResponse.json({
        provider: authProvider,
        authenticated: ok,
        default_account_id: ok ? "acc-1" : null,
        accounts: ok
          ? [
              {
                id: "acc-1",
                provider: authProvider,
                login: "octo",
                avatar_url: null,
                authenticated_at: 0,
                is_default: true,
              },
            ]
          : [],
      });
    }),
  );
}

describe("ProviderForm (Claude)", () => {
  it("submits the edited env and keeps the Claude-owned meta fields", async () => {
    const { onSubmit } = renderProviderForm("claude", {
      name: "Relay",
      websiteUrl: " https://relay.example.com ",
      category: "custom",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://relay.example.com",
          ANTHROPIC_API_KEY: "sk-old",
        },
      },
      meta: {
        commonConfigEnabled: false,
        apiFormat: "openai_chat",
        apiKeyField: "ANTHROPIC_API_KEY",
        isFullUrl: true,
        endpointAutoSelect: false,
        customUserAgent: " my-agent/1.0 ",
        localProxyRequestOverrides: { headers: { "x-test": "1" } },
        costMultiplier: "1.5",
        codexFastMode: true,
      },
    });

    const apiKeyInput = await screen.findByDisplayValue("sk-old");
    fireEvent.change(apiKeyInput, { target: { value: " sk-new " } });

    const values = await submitAndGetPayload(onSubmit);
    expect(values.name).toBe("Relay");
    expect(values.websiteUrl).toBe("https://relay.example.com");
    expect(JSON.parse(values.settingsConfig)).toEqual({
      env: {
        ANTHROPIC_BASE_URL: "https://relay.example.com",
        ANTHROPIC_API_KEY: "sk-new",
      },
    });
    expect(values.providerKey).toBeUndefined();
    expect(values.meta).toEqual({
      commonConfigEnabled: false,
      endpointAutoSelect: false,
      apiFormat: "openai_chat",
      apiKeyField: "ANTHROPIC_API_KEY",
      isFullUrl: true,
      customUserAgent: "my-agent/1.0",
      localProxyRequestOverrides: { headers: { "x-test": "1" } },
      costMultiplier: "1.5",
    });
    // codexFastMode is only kept for Codex OAuth providers.
    expect(values.meta && "codexFastMode" in values.meta).toBe(false);
  });

  it("only mounts the Claude adapter's hooks", async () => {
    const snippetApps: string[] = [];
    server.use(
      http.post(
        "http://tauri.local/get_common_config_snippet",
        async ({ request }) => {
          const { appType } = (await request.json()) as { appType: string };
          snippetApps.push(appType);
          return HttpResponse.json(null);
        },
      ),
    );
    renderProviderForm("claude");

    await screen.findByRole("button", { name: "保存" });
    await waitFor(() => expect(snippetApps).toContain("claude"));
    await new Promise((r) => setTimeout(r, 50));
    expect(new Set(snippetApps)).toEqual(new Set(["claude"]));
  });

  it("drops proxy-only meta for official providers", async () => {
    const { onSubmit } = renderProviderForm("claude", {
      name: "Claude Official",
      category: "official",
      settingsConfig: { env: {} },
      meta: {
        apiFormat: "openai_chat",
        isFullUrl: true,
        customUserAgent: "ua",
        localProxyRequestOverrides: { headers: { "x-test": "1" } },
      },
    });

    const values = await submitAndGetPayload(onSubmit);
    expect(values.meta?.apiFormat).toBeUndefined();
    expect(values.meta?.isFullUrl).toBeUndefined();
    expect(values.meta?.customUserAgent).toBeUndefined();
    expect(values.meta?.localProxyRequestOverrides).toBeUndefined();
  });

  it("applies a preset's api key field and category on create", async () => {
    const { onSubmit } = renderProviderForm("claude");

    fireEvent.click(await screen.findByRole("button", { name: /PatewayAI/ }));
    await waitFor(() =>
      expect(screen.getByDisplayValue("PatewayAI")).toBeInTheDocument(),
    );
    const apiKeyInput = document.getElementById("apiKey") as HTMLInputElement;
    fireEvent.change(apiKeyInput, { target: { value: "sk-pw" } });

    const values = await submitAndGetPayload(onSubmit);
    expect(values.presetId).toMatch(/^claude-\d+$/);
    expect(values.presetCategory).toBe("third_party");
    const env = JSON.parse(values.settingsConfig).env;
    expect(env.ANTHROPIC_API_KEY).toBe("sk-pw");
    expect(env.ANTHROPIC_BASE_URL).toBe("https://api.pateway.ai");
    expect(values.meta?.apiKeyField).toBe("ANTHROPIC_API_KEY");
    expect(values.meta?.apiFormat).toBe("anthropic");
  });

  it("asks for confirmation when a custom provider has no name, endpoint or key", async () => {
    const { onSubmit } = renderProviderForm("claude");

    clickSave();

    expect(await screen.findByText(/请填写供应商名称/)).toBeInTheDocument();
    expect(screen.getByText(/非官方供应商请填写 API 端点/)).toBeInTheDocument();
    expect(screen.getByText(/非官方供应商请填写 API Key/)).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "仍要保存" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0][0].presetCategory).toBeUndefined();
  });

  it("rejects invalid local proxy request overrides", async () => {
    const { onSubmit } = renderProviderForm("claude", {
      name: "Relay",
      category: "custom",
      settingsConfig: {
        env: { ANTHROPIC_BASE_URL: "https://x", ANTHROPIC_AUTH_TOKEN: "k" },
      },
      meta: { localProxyRequestOverrides: { headers: { a: "1" } } },
    });

    const headersEditor = await screen.findByDisplayValue(/"a": "1"/);
    fireEvent.change(headersEditor, { target: { value: "{ not json" } });
    clickSave();

    await new Promise((r) => setTimeout(r, 50));
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("requires a GitHub Copilot login for the Copilot preset", async () => {
    mockManagedAuth({});
    const { onSubmit } = renderProviderForm("claude");

    fireEvent.click(
      await screen.findByRole("button", { name: /GitHub Copilot/ }),
    );
    await waitFor(() =>
      expect(screen.getByDisplayValue("GitHub Copilot")).toBeInTheDocument(),
    );
    clickSave();

    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith("请先登录 GitHub Copilot"),
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("binds the Codex OAuth account and keeps fast mode", async () => {
    mockManagedAuth({ codex_oauth: true });
    const { onSubmit } = renderProviderForm("claude", {
      name: "Codex",
      category: "third_party",
      settingsConfig: {
        env: { ANTHROPIC_BASE_URL: "https://chatgpt.com/backend-api/codex" },
      },
      meta: {
        providerType: "codex_oauth",
        codexFastMode: true,
        apiFormat: "openai_responses",
        authBinding: {
          source: "managed_account",
          authProvider: "codex_oauth",
          accountId: "acc-1",
        },
      },
    });

    await screen.findByRole("button", { name: "保存" });
    // Wait for the managed-auth status query to resolve.
    await new Promise((r) => setTimeout(r, 50));
    const values = await submitAndGetPayload(onSubmit);
    expect(values.meta?.providerType).toBe("codex_oauth");
    expect(values.meta?.codexFastMode).toBe(true);
    expect(values.meta?.authBinding).toEqual({
      source: "managed_account",
      authProvider: "codex_oauth",
      accountId: "acc-1",
    });
    expect(values.meta?.githubAccountId).toBeUndefined();
  });

  it("REF-11: only named payload keys reach onSubmit (no form-only state)", async () => {
    const { onSubmit } = renderProviderForm("claude", {
      name: "Relay",
      category: "custom",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://relay.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk",
        },
      },
      meta: { apiFormat: "openai_chat", isFullUrl: true },
    });
    await screen.findByDisplayValue("Relay");
    const values = await submitAndGetPayload(onSubmit);
    for (const key of Object.keys(values)) {
      expect(PROVIDER_PAYLOAD_KEYS).toContain(key);
    }
    expect(values).not.toHaveProperty("formMeta");
    expect(values.meta).not.toHaveProperty("claude");
    expect(values.meta).not.toHaveProperty("proxy");
    expect(values.meta).not.toHaveProperty("pricing");
  });

  it("REF-11: rejects an invalid cost multiplier through the form schema", async () => {
    const { onSubmit } = renderProviderForm("claude", {
      name: "Relay",
      category: "custom",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://relay.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk",
        },
      },
      meta: { costMultiplier: "abc" },
    });
    await screen.findByDisplayValue("Relay");
    clickSave();
    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith("默认倍率格式不正确"),
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });
});
