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
 * CCS-244: editing a provider saved with commonConfigEnabled: false whose
 * config happens to contain the common snippet, then saving unchanged, must
 * keep commonConfigEnabled: false.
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

const SNIPPETS: Record<string, string> = {
  claude: '{\n  "includeCoAuthoredBy": false\n}',
  codex: "[tui]\nnotifications = true\n",
  gemini: '{"HTTPS_PROXY": "http://127.0.0.1:7890"}',
};

type FormProps = Parameters<typeof ProviderForm>[0];

function renderForm(props: Pick<FormProps, "appId" | "initialData">) {
  server.use(
    http.post(
      "http://tauri.local/get_common_config_snippet",
      async ({ request }) => {
        const { appType } = (await request.json()) as { appType: string };
        return HttpResponse.json(SNIPPETS[appType] ?? null);
      },
    ),
  );
  const onSubmit = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        providerId="p1"
        {...props}
      />
    </QueryClientProvider>,
  );
  return { onSubmit };
}

const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 50));
  });

/** Submit, accepting the soft-validation dialog if one appears. */
async function submit(onSubmit: ReturnType<typeof vi.fn>) {
  await screen.findByRole("button", { name: "save" });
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
  return onSubmit.mock.calls[0][0] as ProviderFormValues;
}

describe("saving unchanged keeps commonConfigEnabled: false (CCS-244)", () => {
  it("Claude", async () => {
    const { onSubmit } = renderForm({
      appId: "claude",
      initialData: {
        name: "Claude relay",
        category: "third_party",
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.example.com",
            ANTHROPIC_AUTH_TOKEN: "sk-1",
          },
          includeCoAuthoredBy: false,
        },
        meta: { commonConfigEnabled: false },
      },
    });

    const values = await submit(onSubmit);
    expect(values.meta?.commonConfigEnabled).toBe(false);
    expect(JSON.parse(values.settingsConfig)).toMatchObject({
      includeCoAuthoredBy: false,
    });
  });

  it("Codex", async () => {
    const { onSubmit } = renderForm({
      appId: "codex",
      initialData: {
        name: "Codex relay",
        category: "third_party",
        settingsConfig: {
          auth: { OPENAI_API_KEY: "sk-codex" },
          config:
            'model_provider = "custom"\nmodel = "gpt-5"\n\n[model_providers.custom]\nname = "custom"\nbase_url = "https://codex.example.com/v1"\nwire_api = "responses"\n\n[tui]\nnotifications = true\n',
        },
        meta: { commonConfigEnabled: false },
      },
    });

    const values = await submit(onSubmit);
    expect(values.meta?.commonConfigEnabled).toBe(false);
  });

  it("Gemini", async () => {
    const { onSubmit } = renderForm({
      appId: "gemini",
      initialData: {
        name: "Gemini relay",
        category: "third_party",
        settingsConfig: {
          env: {
            GEMINI_API_KEY: "g-key",
            GOOGLE_GEMINI_BASE_URL: "https://gemini.example.com",
            HTTPS_PROXY: "http://127.0.0.1:7890",
          },
          config: {},
        },
        meta: { commonConfigEnabled: false },
      },
    });

    const values = await submit(onSubmit);
    expect(values.meta?.commonConfigEnabled).toBe(false);
  });
});
