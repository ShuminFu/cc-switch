import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import type { ProviderFormValues } from "@/components/providers/forms/ProviderForm";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

// Full ProviderForm renders are slow under a loaded test run.
vi.setConfig({ testTimeout: 30_000 });

/**
 * CCS-098: characterization tests for the submit pipeline. They pin the
 * payload (settingsConfig + meta + provider key) each app's editor produces
 * for representative presets and edits, so splitting ProviderForm into
 * per-app editors cannot silently change what gets saved.
 */

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      data-testid="json-editor"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

vi.mock("@/lib/query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/query")>();
  return {
    ...actual,
    useSettingsQuery: () => ({ data: { commonConfigConfirmed: true } }),
  };
});

type FormProps = Parameters<typeof ProviderForm>[0];

function renderForm(props: Partial<FormProps> & Pick<FormProps, "appId">) {
  const onSubmit = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        {...props}
      />
    </QueryClientProvider>,
  );
  return { onSubmit };
}

const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });

async function selectPreset(name: string | RegExp) {
  fireEvent.click(await screen.findByRole("button", { name }));
  await settle();
}

function setProviderKey(value: string) {
  const input = document.querySelector<HTMLInputElement>('input[id$="-key"]');
  fireEvent.change(input!, { target: { value } });
}

/** Submit, accepting the soft-validation dialog if one appears. */
async function submit(onSubmit: ReturnType<typeof vi.fn>) {
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "save" }));
  await waitFor(() => {
    if (onSubmit.mock.calls.length > 0) return;
    const saveAnyway = screen.queryByRole("button", {
      name: /仍要保存|saveAnyway/,
    });
    if (saveAnyway) fireEvent.click(saveAnyway);
    expect(onSubmit).toHaveBeenCalledTimes(1);
  });
  return normalize(onSubmit.mock.calls[0][0] as ProviderFormValues);
}

/** Parse settingsConfig and drop volatile values so snapshots are stable. */
function normalize(values: ProviderFormValues) {
  let settings: unknown = values.settingsConfig;
  try {
    settings = JSON.parse(values.settingsConfig);
  } catch {
    // keep the raw string
  }
  const meta = values.meta ? { ...values.meta } : undefined;
  if (meta?.custom_endpoints) {
    meta.custom_endpoints = Object.fromEntries(
      Object.entries(meta.custom_endpoints).map(([url, endpoint]) => [
        url,
        { ...endpoint, addedAt: 0 },
      ]),
    );
  }
  // Preset ids are list indexes; keep only the app prefix so adding a preset
  // elsewhere in the list does not churn these snapshots.
  const presetId = values.presetId?.replace(/-\d+$/, "-N");
  return { ...values, presetId, settingsConfig: settings, meta };
}

function mockManagedAuthLoggedIn() {
  server.use(
    http.post("http://tauri.local/auth_get_status", async ({ request }) => {
      const { authProvider } = (await request.json()) as {
        authProvider: string;
      };
      return HttpResponse.json({
        provider: authProvider,
        authenticated: true,
        default_account_id: "acc-1",
        accounts: [{ id: "acc-1", login: "octo", avatar_url: null }],
      });
    }),
  );
}

const sharedMeta = {
  costMultiplier: "1.5",
  pricingModelSource: "response",
  endpointAutoSelect: false,
  customUserAgent: " my-agent/1.0 ",
  localProxyRequestOverrides: {
    headers: { "x-extra": "1" },
    body: { temperature: 0.2 },
  },
} as const;

describe("ProviderForm submit payload snapshots (CCS-098)", () => {
  describe("claude", () => {
    it("new custom provider", async () => {
      const { onSubmit } = renderForm({ appId: "claude" });
      await screen.findByRole("button", { name: "save" });
      fireEvent.change(document.querySelector('input[name="name"]')!, {
        target: { value: "My provider" },
      });
      fireEvent.change(document.getElementById("apiKey")!, {
        target: { value: "sk-test" },
      });
      fireEvent.change(document.getElementById("baseUrl")!, {
        target: { value: "https://anthropic-compatible.example.com" },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("partner preset with ANTHROPIC_API_KEY field", async () => {
      const { onSubmit } = renderForm({ appId: "claude" });
      await selectPreset(/AiHubMix/);
      fireEvent.change(document.getElementById("apiKey")!, {
        target: { value: "sk-test" },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("openai_chat preset", async () => {
      const { onSubmit } = renderForm({ appId: "claude" });
      await selectPreset(/Nvidia/);
      fireEvent.change(document.getElementById("apiKey")!, {
        target: { value: "sk-test" },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("edit with stored meta", async () => {
      const { onSubmit } = renderForm({
        appId: "claude",
        providerId: "p1",
        initialData: {
          name: "Existing",
          websiteUrl: " https://example.com ",
          category: "third_party",
          settingsConfig: {
            env: {
              ANTHROPIC_BASE_URL: "https://api.example.com",
              ANTHROPIC_API_KEY: "sk-old",
            },
          },
          meta: {
            ...sharedMeta,
            apiFormat: "openai_chat",
            isFullUrl: true,
            commonConfigEnabled: false,
            isPartner: true,
            partnerPromotionKey: "kept",
          },
        },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("edit GitHub Copilot provider (managed account binding)", async () => {
      mockManagedAuthLoggedIn();
      const { onSubmit } = renderForm({
        appId: "claude",
        providerId: "copilot",
        initialData: {
          name: "Copilot",
          category: "third_party",
          settingsConfig: {
            env: { ANTHROPIC_BASE_URL: "https://api.githubcopilot.com" },
          },
          meta: { providerType: "github_copilot", githubAccountId: "acc-1" },
        },
      });
      await screen.findByRole("button", { name: "save" });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });
  });

  describe("codex", () => {
    it("new custom provider", async () => {
      const { onSubmit } = renderForm({ appId: "codex" });
      await screen.findByRole("button", { name: "save" });
      fireEvent.change(document.querySelector('input[name="name"]')!, {
        target: { value: "My codex" },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("preset", async () => {
      const { onSubmit } = renderForm({ appId: "codex" });
      await selectPreset(/Shengsuanyun/);
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("edit anthropic upstream with stored options", async () => {
      const { onSubmit } = renderForm({
        appId: "codex",
        providerId: "c1",
        initialData: {
          name: "Codex Anthropic",
          category: "third_party",
          settingsConfig: {
            auth: { OPENAI_API_KEY: "sk-codex" },
            config:
              'model_provider = "custom"\nmodel = "claude-sonnet"\n\n[model_providers.custom]\nname = "custom"\nbase_url = "https://codex.example.com/v1"\nwire_api = "responses"\n',
          },
          meta: {
            ...sharedMeta,
            apiFormat: "anthropic",
            apiKeyField: "ANTHROPIC_API_KEY",
            impersonateClaudeCode: true,
            maxOutputTokens: 4096,
            isFullUrl: true,
            commonConfigEnabled: false,
          },
        },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("edit openai_chat upstream with reasoning and cache routing", async () => {
      const { onSubmit } = renderForm({
        appId: "codex",
        providerId: "c2",
        initialData: {
          name: "Codex Chat",
          category: "aggregator",
          settingsConfig: {
            auth: { OPENAI_API_KEY: "sk-codex" },
            config:
              'model_provider = "custom"\nmodel = "gpt-x"\n\n[model_providers.custom]\nname = "custom"\nbase_url = "https://chat.example.com/v1"\nwire_api = "responses"\n',
          },
          meta: {
            apiFormat: "openai_chat",
            codexChatReasoning: { supportsEffort: true },
            promptCacheRouting: "disabled",
            apiKeyField: "ANTHROPIC_API_KEY",
          },
        },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("edit Codex OAuth provider with fast mode", async () => {
      mockManagedAuthLoggedIn();
      const { onSubmit } = renderForm({
        appId: "codex",
        providerId: "codex-oauth",
        initialData: {
          name: "ChatGPT",
          category: "third_party",
          settingsConfig: {
            auth: {},
            config:
              'model_provider = "custom"\nmodel = "gpt-5"\n\n[model_providers.custom]\nname = "custom"\nbase_url = "https://chatgpt.example.com/v1"\nwire_api = "responses"\n',
          },
          meta: {
            providerType: "codex_oauth",
            codexFastMode: true,
            authBinding: {
              source: "managed_account",
              authProvider: "codex_oauth",
              accountId: "acc-1",
            },
          },
        },
      });
      await screen.findByRole("button", { name: "save" });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });
  });

  describe("gemini", () => {
    it("official preset", async () => {
      const { onSubmit } = renderForm({ appId: "gemini" });
      await selectPreset(/Google Official/);
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("third-party preset", async () => {
      const { onSubmit } = renderForm({ appId: "gemini" });
      await selectPreset(/Shengsuanyun/);
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("edit with stored meta", async () => {
      const { onSubmit } = renderForm({
        appId: "gemini",
        providerId: "g1",
        initialData: {
          name: "Gemini Proxy",
          category: "third_party",
          settingsConfig: {
            env: {
              GEMINI_API_KEY: "g-key",
              GOOGLE_GEMINI_BASE_URL: "https://gemini.example.com",
              GEMINI_MODEL: "gemini-pro",
            },
            config: { theme: "dark" },
          },
          meta: { ...sharedMeta, apiFormat: "openai_chat" },
        },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });
  });

  describe("opencode", () => {
    it("preset", async () => {
      const { onSubmit } = renderForm({ appId: "opencode" });
      await selectPreset(/Shengsuanyun/);
      setProviderKey("ssy");
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("edit", async () => {
      const { onSubmit } = renderForm({
        appId: "opencode",
        providerId: "oc1",
        initialData: {
          name: "OpenCode Provider",
          category: "custom",
          settingsConfig: {
            npm: "@ai-sdk/openai-compatible",
            options: { baseURL: "https://oc.example.com", apiKey: "k" },
            models: { "m-1": { name: "M 1" } },
          },
          meta: { ...sharedMeta },
        },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("edit OMO provider", async () => {
      const { onSubmit } = renderForm({
        appId: "opencode",
        providerId: "omo-1",
        initialData: {
          name: "OMO",
          category: "omo",
          settingsConfig: {
            agents: { sisyphus: { model: "a/b" } },
            categories: { quick: { model: "c/d" } },
            otherFields: { foo: 1 },
          },
          meta: {},
        },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });
  });

  describe("openclaw", () => {
    it("preset with suggested defaults", async () => {
      const { onSubmit } = renderForm({ appId: "openclaw" });
      await selectPreset(/Shengsuanyun/);
      setProviderKey("ssy");
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("edit", async () => {
      const { onSubmit } = renderForm({
        appId: "openclaw",
        providerId: "claw1",
        initialData: {
          name: "Claw",
          category: "custom",
          settingsConfig: {
            baseUrl: "https://claw.example.com/v1",
            apiKey: "k",
            api: "openai-completions",
            models: [{ id: "m", name: "M" }],
          },
          meta: { ...sharedMeta },
        },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });
  });

  describe("hermes", () => {
    it("preset", async () => {
      const { onSubmit } = renderForm({ appId: "hermes" });
      await selectPreset(/Shengsuanyun/);
      setProviderKey("ssy");
      expect(await submit(onSubmit)).toMatchSnapshot();
    });

    it("edit", async () => {
      const { onSubmit } = renderForm({
        appId: "hermes",
        providerId: "h1",
        initialData: {
          name: "Hermes",
          category: "custom",
          settingsConfig: {
            name: "h1",
            base_url: "https://hermes.example.com/v1",
            api_key: "k",
            models: [{ id: "m" }],
          },
          meta: { ...sharedMeta },
        },
      });
      expect(await submit(onSubmit)).toMatchSnapshot();
    });
  });
});
