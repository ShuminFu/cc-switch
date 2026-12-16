import type { ReactNode } from "react";
import { act, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import {
  ProviderForm,
  type ProviderFormProps,
} from "@/components/providers/forms/ProviderForm";
import type { AppId } from "@/lib/api";

/**
 * CCS-091 (F1-14): every label in the rendered provider forms points at a
 * control. A FormLabel outside a FormItem used to render
 * for="undefined-form-item", which names nothing.
 */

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
      data-testid={id ? `json-editor-${id}` : "json-editor"}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

vi.mock("sonner", () => ({
  toast: {
    error: vi.fn(),
    success: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));

vi.setConfig({ testTimeout: 30000 });

function renderWithClient(node: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{node}</QueryClientProvider>,
  );
}

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 50));
  });
}

const EDIT_CASES: Array<{
  appId: AppId;
  providerId: string;
  initialData: NonNullable<ProviderFormProps["initialData"]>;
}> = [
  {
    appId: "claude",
    providerId: "claude-1",
    initialData: {
      name: "Claude Relay",
      websiteUrl: "https://relay.example.com",
      category: "third_party",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://relay.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk-claude",
          ANTHROPIC_MODEL: "claude-x",
        },
      },
      meta: { apiFormat: "anthropic", costMultiplier: "1.5" },
    },
  },
  {
    appId: "codex",
    providerId: "codex-1",
    initialData: {
      name: "Codex Relay",
      category: "third_party",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "sk-codex" },
        config:
          'model_provider = "relay"\nmodel = "gpt-5"\n\n[model_providers.relay]\nname = "relay"\nbase_url = "https://codex.example.com/v1"\nwire_api = "responses"\n',
      },
    },
  },
  {
    appId: "gemini",
    providerId: "gemini-1",
    initialData: {
      name: "Gemini Relay",
      category: "third_party",
      settingsConfig: {
        env: {
          GEMINI_API_KEY: "g-key",
          GOOGLE_GEMINI_BASE_URL: "https://gemini.example.com",
          GEMINI_MODEL: "gemini-x",
        },
        config: { general: { previewFeatures: true } },
      },
    },
  },
  {
    appId: "opencode",
    providerId: "my-opencode",
    initialData: {
      name: "OpenCode Relay",
      category: "third_party",
      settingsConfig: {
        npm: "@ai-sdk/openai-compatible",
        options: {
          baseURL: "https://opencode.example.com/v1",
          apiKey: "sk-oc",
        },
        models: { "model-a": { name: "Model A" } },
      },
    },
  },
  {
    appId: "opencode",
    providerId: "omo-abc",
    initialData: {
      name: "OMO",
      category: "omo",
      settingsConfig: {
        agents: { sisyphus: { model: "relay/model-a" } },
        otherFields: { foo: 1 },
      },
    },
  },
  {
    appId: "openclaw",
    providerId: "my-openclaw",
    initialData: {
      name: "OpenClaw Relay",
      category: "third_party",
      settingsConfig: {
        baseUrl: "https://openclaw.example.com/v1",
        apiKey: "sk-ocl",
        api: "openai-completions",
        models: [{ id: "m1", name: "M1" }],
      },
    },
  },
  {
    appId: "hermes",
    providerId: "my-hermes",
    initialData: {
      name: "Hermes Relay",
      category: "third_party",
      settingsConfig: {
        name: "my-hermes",
        base_url: "https://hermes.example.com/v1",
        api_key: "sk-h",
        models: [{ id: "h1" }],
      },
    },
  },
];

const LABEL_APPS = new Set([
  "claude",
  "codex",
  "opencode",
  "openclaw",
  "hermes",
]);

describe("provider form labels (CCS-091)", () => {
  for (const testCase of EDIT_CASES.filter(
    (c) => LABEL_APPS.has(c.appId) && c.initialData.category !== "omo",
  )) {
    it(`${testCase.appId}: every label names an existing control`, async () => {
      renderWithClient(
        <ProviderForm
          appId={testCase.appId}
          providerId={testCase.providerId}
          submitLabel="save"
          onSubmit={vi.fn()}
          onCancel={() => {}}
          initialData={testCase.initialData}
        />,
      );
      await screen.findByDisplayValue(testCase.initialData.name!);
      await settle();
      expect(
        Array.from(
          document.querySelectorAll('label[for="undefined-form-item"]'),
        ).map((label) => label.textContent),
      ).toEqual([]);
      const dangling = Array.from(
        document.querySelectorAll<HTMLLabelElement>("label[for]"),
      )
        .filter((label) => !document.getElementById(label.htmlFor))
        .map((label) => `${label.htmlFor}: ${label.textContent}`);
      expect(dangling).toEqual([]);
    });
  }
});

describe("Claude form control names (CCS-091, F1-14)", () => {
  it("names the auth field, model mapping inputs and override textareas", async () => {
    const claude = EDIT_CASES[0];
    renderWithClient(
      <ProviderForm
        appId="claude"
        providerId={claude.providerId}
        submitLabel="save"
        onSubmit={vi.fn()}
        onCancel={() => {}}
        initialData={claude.initialData}
      />,
    );
    await screen.findByDisplayValue(claude.initialData.name!);
    await settle();
    // Some of these sit in collapsed sections; query the hidden tree too.
    const hidden = { hidden: true };
    expect(
      screen.getByRole("combobox", { name: "Auth Field", ...hidden }),
    ).toBeTruthy();
    expect(
      screen.getAllByRole("textbox", { name: /· Requested model$/, ...hidden })
        .length,
    ).toBeGreaterThanOrEqual(3);
    expect(
      screen.getAllByRole("textbox", { name: /· Display name$/, ...hidden })
        .length,
    ).toBeGreaterThan(0);
    expect(
      screen.getByRole("textbox", { name: "Header overrides", ...hidden }),
    ).toBeTruthy();
    expect(
      screen.getByRole("textbox", { name: "Body overrides", ...hidden }),
    ).toBeTruthy();
  });
});
