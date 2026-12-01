/**
 * REF-19 safety net for the EDIT path: render the real form with an existing
 * provider, submit it unchanged and snapshot what reaches `onSubmit` (or the
 * validation outcome when submit is refused).
 *
 * Two kinds of existing providers are covered for every app that uses the
 * full ProviderForm:
 * - one per preset, as if it had been saved from that preset (its
 *   settingsConfig, category and the preset-derived meta fields);
 * - hand-written fixtures exercising the meta fields the form round-trips
 *   (pricing, budget, full URL, overrides, routing rules, OAuth bindings,
 *   Codex chat/Anthropic modes, OMO categories, …).
 *
 * Refactoring ProviderForm into per-app adapters must leave every snapshot
 * identical.
 */
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import type {
  ProviderFormProps,
  ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import type { AppId } from "@/lib/api";
import type { ProviderCategory, ProviderMeta } from "@/types";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { http, HttpResponse } from "msw";
import { server } from "../../msw/server";
import { createTestQueryClient } from "../../utils/testQueryClient";

const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastError(...args),
    success: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    title,
    message,
    onConfirm,
  }: {
    isOpen: boolean;
    title: string;
    message: string;
    onConfirm: (checked: boolean) => void;
  }) =>
    isOpen ? (
      <button
        type="button"
        data-testid="confirm-dialog"
        data-title={title}
        data-message={message}
        onClick={() => onConfirm(false)}
      />
    ) : null,
}));

// CodeMirror needs layout APIs jsdom lacks; a textarea keeps the same value flow.
vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
    id,
  }: {
    value: string;
    onChange: (value: string) => void;
    id?: string;
  }) => (
    <textarea
      id={id}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

const SOFT_ISSUES_TITLE = "配置存在以下问题";

type InitialData = NonNullable<ProviderFormProps["initialData"]>;

interface EditCase {
  name: string;
  app: AppId;
  providerId: string;
  initialData: InitialData;
  /** Managed-auth status answered for Copilot / Codex OAuth (default: logged out) */
  authenticated?: boolean;
}

type Outcome =
  | { submitted: ProviderFormValues; softIssues?: string }
  | { rejected: unknown }
  | { notSubmitted: Array<string | null> };

async function submitExisting(c: EditCase): Promise<Outcome> {
  if (c.authenticated) {
    server.use(
      http.post("http://tauri.local/auth_get_status", () =>
        HttpResponse.json({
          provider: "github_copilot",
          authenticated: true,
          default_account_id: "acc-1",
          migration_error: null,
          accounts: [
            {
              id: "acc-1",
              provider: "github_copilot",
              login: "octo",
              avatar_url: null,
              authenticated_at: 1,
              is_default: true,
              github_domain: "github.com",
            },
          ],
        }),
      ),
    );
  }
  const onSubmit = vi.fn();
  const queryClient = createTestQueryClient();
  const view = render(
    <QueryClientProvider client={queryClient}>
      <ProviderForm
        appId={c.app}
        providerId={c.providerId}
        submitLabel="submit"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        initialData={c.initialData}
      />
    </QueryClientProvider>,
  );

  if (c.authenticated) {
    await waitFor(() => {
      for (const provider of ["github_copilot", "codex_oauth"]) {
        const status = queryClient.getQueryData<{ authenticated: boolean }>([
          "managed-auth-status",
          provider,
        ]);
        expect(status?.authenticated).toBe(true);
      }
    });
  }

  // Additive apps disable the key input until the live ids have loaded
  const keyInput = view.container.querySelector<HTMLInputElement>(
    `#${c.app}-key`,
  );
  if (keyInput) {
    await waitFor(() => expect(keyInput.disabled).toBe(false));
  }

  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "submit" }));
  });

  let softIssues: string | undefined;
  const settled = await waitFor(
    () => {
      if (onSubmit.mock.calls.length > 0 || toastError.mock.calls.length > 0)
        return;
      const dialog = screen
        .queryAllByTestId("confirm-dialog")
        .find((el) => el.getAttribute("data-title") === SOFT_ISSUES_TITLE);
      if (!dialog) throw new Error("waiting for submit outcome");
      if (softIssues === undefined) {
        softIssues = dialog.getAttribute("data-message") ?? "";
        fireEvent.click(dialog);
      }
      throw new Error("waiting for confirmed submit");
    },
    { timeout: 1500 },
  ).then(
    () => true,
    () => false,
  );
  if (!settled) {
    const messages = Array.from(
      view.container.querySelectorAll('[id$="-form-item-message"]'),
    ).map((el) => el.textContent);
    view.unmount();
    return { notSubmitted: messages };
  }

  view.unmount();
  if (onSubmit.mock.calls.length > 0) {
    const submitted = onSubmit.mock.calls[0][0] as ProviderFormValues;
    return softIssues === undefined ? { submitted } : { submitted, softIssues };
  }
  return { rejected: toastError.mock.calls[0][0] };
}

/** Meta fields a provider saved from this preset carries. */
function presetMeta(preset: Record<string, unknown>): ProviderMeta {
  const meta: Record<string, unknown> = {};
  for (const key of [
    "apiFormat",
    "apiKeyField",
    "providerType",
    "codexChatReasoning",
    "promptCacheRouting",
    "isPartner",
    "partnerPromotionKey",
  ]) {
    if (preset[key] !== undefined) meta[key] = preset[key];
  }
  return meta as ProviderMeta;
}

function presetCases(): EditCase[] {
  const cases: EditCase[] = [];
  const add = (
    app: AppId,
    presets: Array<Record<string, unknown>>,
    settingsOf: (preset: Record<string, unknown>) => Record<string, unknown>,
  ) => {
    presets.forEach((preset, index) => {
      const category = preset.category as ProviderCategory | undefined;
      // Selecting / editing OMO Slim never settles under jsdom (see presetPayloads)
      if (category === "omo-slim") return;
      cases.push({
        name: `preset ${app}-${index}`,
        app,
        providerId: `${app === "hermes" ? "hermes" : app}-p${index}`,
        initialData: {
          name: String(preset.name),
          websiteUrl: (preset.websiteUrl as string | undefined) ?? "",
          settingsConfig: settingsOf(preset),
          category,
          meta: presetMeta(preset),
          icon: preset.icon as string | undefined,
          iconColor: preset.iconColor as string | undefined,
        },
      });
    });
  };
  const settings = (preset: Record<string, unknown>) =>
    (preset.settingsConfig as Record<string, unknown>) ?? {};
  add("claude", providerPresets.filter((p) => !p.hidden) as never, settings);
  add("codex", codexProviderPresets as never, (preset) => ({
    auth: preset.auth ?? {},
    config: preset.config ?? "",
  }));
  add("gemini", geminiProviderPresets as never, settings);
  add("opencode", opencodeProviderPresets as never, settings);
  add("openclaw", openclawProviderPresets as never, settings);
  add("hermes", hermesProviderPresets as never, settings);
  return cases;
}

const RICH_META: ProviderMeta = {
  costMultiplier: "1.5",
  pricingModelSource: "response",
  limitDailyUsd: "10",
  limitMonthlyUsd: "100",
  limitPolicy: "block",
  endpointAutoSelect: false,
  customUserAgent: "my-agent/1.0",
  localProxyRequestOverrides: {
    headers: { "x-extra": "1" },
    body: { temperature: 0.2 },
  },
  modelRoutingRules: [
    {
      id: "r1",
      match: "claude-*",
      matchType: "glob",
      targetModel: "glm-4.6",
      enabled: true,
    },
  ],
  custom_endpoints: {
    "https://alt.example.com": {
      url: "https://alt.example.com",
      addedAt: 1,
    },
  },
  commonConfigEnabled: true,
  isFullUrl: true,
  usage_script: {
    enabled: true,
    language: "javascript",
    code: "return 1",
  },
};

const fixtureCases: EditCase[] = [
  {
    name: "claude custom with rich meta",
    app: "claude",
    providerId: "c1",
    initialData: {
      name: "Custom Claude",
      websiteUrl: "https://example.com",
      notes: "notes here",
      category: "custom",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://api.example.com/v1/messages",
          ANTHROPIC_API_KEY: "sk-x",
          ANTHROPIC_MODEL: "glm-4.6",
        },
      },
      meta: {
        ...RICH_META,
        apiFormat: "openai_chat",
        apiKeyField: "ANTHROPIC_API_KEY",
      },
    },
  },
  {
    name: "claude official",
    app: "claude",
    providerId: "c2",
    initialData: {
      name: "Claude Official",
      category: "official",
      settingsConfig: { env: {} },
      meta: { ...RICH_META, apiFormat: "anthropic" },
    },
  },
  {
    name: "claude copilot (not logged in)",
    app: "claude",
    providerId: "c3",
    initialData: {
      name: "Copilot",
      category: "third_party",
      settingsConfig: {
        env: { ANTHROPIC_BASE_URL: "https://api.githubcopilot.com" },
      },
      meta: {
        providerType: "github_copilot",
        githubAccountId: "acc-1",
        authBinding: {
          source: "managed_account",
          authProvider: "github_copilot",
          accountId: "acc-1",
        },
      },
    },
  },
  {
    name: "claude copilot (logged in)",
    app: "claude",
    providerId: "c3b",
    authenticated: true,
    initialData: {
      name: "Copilot",
      category: "third_party",
      settingsConfig: {
        env: { ANTHROPIC_BASE_URL: "https://api.githubcopilot.com" },
      },
      meta: { providerType: "github_copilot", githubAccountId: "acc-1" },
    },
  },
  {
    name: "claude codex oauth (logged in)",
    app: "claude",
    providerId: "c3c",
    authenticated: true,
    initialData: {
      name: "ChatGPT",
      category: "third_party",
      settingsConfig: { env: { ANTHROPIC_BASE_URL: "" } },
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
  },
  {
    name: "claude empty credentials",
    app: "claude",
    providerId: "c4",
    initialData: {
      name: "",
      category: "third_party",
      settingsConfig: { env: { ANTHROPIC_AUTH_TOKEN: "" } },
    },
  },
  {
    name: "claude without category",
    app: "claude",
    providerId: "c5",
    initialData: {
      name: "Imported",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://imported.example.com",
          ANTHROPIC_AUTH_TOKEN: "tok",
        },
        permissions: { allow: [] },
      },
      meta: { commonConfigEnabled: false, codexFastMode: true },
    },
  },
  {
    name: "codex openai_chat with reasoning",
    app: "codex",
    providerId: "x1",
    initialData: {
      name: "Codex Chat",
      category: "custom",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "sk-codex" },
        config:
          'model_provider = "custom"\nmodel = "gpt-5"\n\n[model_providers.custom]\nname = "custom"\nbase_url = "https://codex.example.com/v1"\nwire_api = "chat"\n',
      },
      meta: {
        ...RICH_META,
        apiFormat: "openai_chat",
        codexChatReasoning: { supportsThinking: true },
        promptCacheRouting: "enabled",
      },
    },
  },
  {
    name: "codex anthropic upstream",
    app: "codex",
    providerId: "x2",
    initialData: {
      name: "Codex Anthropic",
      category: "third_party",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "sk-a" },
        config:
          'model_provider = "a"\nmodel = "claude"\n\n[model_providers.a]\nname = "a"\nbase_url = "https://a.example.com"\nwire_api = "responses"\n',
        modelCatalog: [{ id: "claude-x" }],
      },
      meta: {
        apiFormat: "anthropic",
        apiKeyField: "ANTHROPIC_API_KEY",
        impersonateClaudeCode: true,
        maxOutputTokens: 16000,
      },
    },
  },
  {
    name: "codex without wire api meta",
    app: "codex",
    providerId: "x3",
    initialData: {
      name: "Codex Legacy",
      settingsConfig: { auth: {}, config: "" },
      meta: { commonConfigEnabled: true },
    },
  },
  {
    name: "codex oauth (not logged in)",
    app: "codex",
    providerId: "x4",
    initialData: {
      name: "Codex OAuth",
      category: "official",
      settingsConfig: { auth: {}, config: "" },
      meta: { providerType: "codex_oauth", codexFastMode: true },
    },
  },
  {
    name: "codex oauth provider type on codex (logged in)",
    app: "codex",
    providerId: "x5",
    authenticated: true,
    initialData: {
      name: "Codex OAuth",
      category: "third_party",
      settingsConfig: { auth: { OPENAI_API_KEY: "k" }, config: "" },
      meta: { providerType: "codex_oauth", codexFastMode: false },
    },
  },
  {
    name: "gemini custom with rich meta",
    app: "gemini",
    providerId: "g1",
    initialData: {
      name: "Gemini Custom",
      category: "custom",
      settingsConfig: {
        env: {
          GEMINI_API_KEY: "g-key",
          GOOGLE_GEMINI_BASE_URL: "https://gemini.example.com",
          GEMINI_MODEL: "gemini-2.5-pro",
        },
        config: { general: { previewFeatures: true } },
      },
      meta: RICH_META,
    },
  },
  {
    name: "gemini missing credentials",
    app: "gemini",
    providerId: "g2",
    initialData: {
      name: "Gemini Empty",
      category: "third_party",
      settingsConfig: { env: {}, config: {} },
    },
  },
  {
    name: "opencode custom",
    app: "opencode",
    providerId: "my-oc",
    initialData: {
      name: "OC",
      category: "custom",
      settingsConfig: {
        npm: "@ai-sdk/openai-compatible",
        options: { baseURL: "https://oc.example.com", apiKey: "k" },
        models: { m1: { name: "M1" } },
      },
      meta: RICH_META,
    },
  },
  {
    name: "opencode without models",
    app: "opencode",
    providerId: "oc-empty",
    initialData: {
      name: "OC Empty",
      settingsConfig: { npm: "@ai-sdk/openai-compatible", options: {} },
    },
  },
  {
    name: "opencode omo",
    app: "opencode",
    providerId: "omo-abcdef12",
    initialData: {
      name: "OMO",
      category: "omo",
      settingsConfig: {
        agents: { sisyphus: { model: "a/b" } },
        categories: { quick: { model: "a/c" } },
        theme: "dark",
      },
      meta: RICH_META,
    },
  },
  {
    name: "openclaw custom",
    app: "openclaw",
    providerId: "my-claw",
    initialData: {
      name: "Claw",
      category: "custom",
      settingsConfig: {
        baseUrl: "https://claw.example.com/v1",
        apiKey: "k",
        api: "openai-completions",
        models: [{ id: "m", name: "M" }],
      },
      meta: RICH_META,
    },
  },
  {
    name: "hermes custom",
    app: "hermes",
    providerId: "my-hermes",
    initialData: {
      name: "Hermes",
      category: "custom",
      settingsConfig: {
        name: "my-hermes",
        base_url: "https://hermes.example.com/v1",
        api_key: "k",
      },
      meta: RICH_META,
    },
  },
];

describe("ProviderForm edit payloads (REF-19 safety net)", () => {
  beforeEach(() => {
    server.use(
      http.post("http://tauri.local/get_common_config_snippet", () =>
        HttpResponse.json(null),
      ),
      http.post("http://tauri.local/auth_get_status", () =>
        HttpResponse.json({
          provider: "github_copilot",
          authenticated: false,
          default_account_id: null,
          migration_error: null,
          accounts: [],
        }),
      ),
      http.post("http://tauri.local/get_hermes_live_provider_ids", () =>
        HttpResponse.json([]),
      ),
    );
    vi.spyOn(Date, "now").mockReturnValue(1_700_000_000_000);
    vi.spyOn(crypto, "randomUUID").mockReturnValue(
      "00000000-0000-4000-8000-000000000000",
    );
    toastError.mockReset();
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  for (const c of [...fixtureCases, ...presetCases()]) {
    it(c.name, async () => {
      const outcome = await submitExisting(c);
      if ("submitted" in outcome) {
        const { settingsConfig, ...rest } = outcome.submitted;
        const submitted = JSON.parse(JSON.stringify(rest));
        expect({
          ...outcome,
          submitted: {
            ...submitted,
            settingsConfig: JSON.parse(settingsConfig),
          },
        }).toMatchSnapshot();
      } else {
        expect(outcome).toMatchSnapshot();
      }
    });
  }
});
