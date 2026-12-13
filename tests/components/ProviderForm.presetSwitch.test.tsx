import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type {
  ProviderForm as ProviderFormType,
  ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { createTestQueryClient } from "../utils/testQueryClient";

// Full ProviderForm renders are slow under a loaded test run.
vi.setConfig({ testTimeout: 20_000 });

/**
 * CCS-076: preset-scoped state (apiFormat, key field, full URL, draft custom
 * endpoints, Codex → Anthropic options) must not leak across preset switches.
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

// Stand-in for the speed-test modal: lets the test add a draft endpoint.
vi.mock("@/components/providers/forms/EndpointSpeedTest", () => ({
  default: ({
    onCustomEndpointsChange,
  }: {
    onCustomEndpointsChange?: (urls: string[]) => void;
  }) => (
    <button
      type="button"
      onClick={() => onCustomEndpointsChange?.(["https://custom.example.com"])}
    >
      add-draft-endpoint
    </button>
  ),
}));

// Minimal Codex fields exposing the preset-scoped controls as buttons.
vi.mock("@/components/providers/forms/CodexFormFields", () => ({
  CodexFormFields: (props: {
    onApiKeyChange: (v: string) => void;
    onBaseUrlChange: (v: string) => void;
    onFullUrlChange: (v: boolean) => void;
    onApiFormatChange: (v: string) => void;
    onAnthropicAuthFieldChange: (v: string) => void;
    onImpersonateClaudeCodeChange: (v: boolean) => void;
    onMaxOutputTokensChange: (v: string) => void;
  }) => (
    <div>
      <button
        type="button"
        onClick={() => {
          props.onApiKeyChange("sk-test");
          props.onBaseUrlChange("https://codex.example.com/v1");
        }}
      >
        codex-fill-credentials
      </button>
      <button type="button" onClick={() => props.onFullUrlChange(true)}>
        codex-full-url
      </button>
      <button
        type="button"
        onClick={() => props.onApiFormatChange("anthropic")}
      >
        codex-format-anthropic
      </button>
      <button
        type="button"
        onClick={() => {
          props.onAnthropicAuthFieldChange("ANTHROPIC_API_KEY");
          props.onImpersonateClaudeCodeChange(true);
          props.onMaxOutputTokensChange("4096");
        }}
      >
        codex-anthropic-options
      </button>
    </div>
  ),
}));

vi.mock("@/lib/query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/query")>();
  return {
    ...actual,
    useSettingsQuery: () => ({ data: { commonConfigConfirmed: true } }),
  };
});

function renderForm(appId: Parameters<typeof ProviderFormType>[0]["appId"]) {
  const onSubmit = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId={appId}
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />
    </QueryClientProvider>,
  );
  return { onSubmit };
}

const click = (name: string | RegExp) =>
  fireEvent.click(screen.getByRole("button", { name }));

async function selectPreset(name: string | RegExp) {
  fireEvent.click(await screen.findByRole("button", { name }));
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

async function submit(onSubmit: ReturnType<typeof vi.fn>) {
  click("save");
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  return onSubmit.mock.calls[0][0] as ProviderFormValues;
}

function fillClaudeRequired() {
  fireEvent.change(document.querySelector('input[name="name"]')!, {
    target: { value: "My provider" },
  });
  fireEvent.change(document.getElementById("apiKey")!, {
    target: { value: "sk-test" },
  });
  fireEvent.change(document.getElementById("baseUrl")!, {
    target: { value: "https://anthropic-compatible.example.com" },
  });
}

describe("ProviderForm preset-scoped state reset (CCS-076)", () => {
  it("switching from an openai_chat Claude preset to Custom resets apiFormat and key field", async () => {
    const { onSubmit } = renderForm("claude");
    await selectPreset(/Nvidia/);
    await selectPreset(/AiHubMix/); // apiKeyField: ANTHROPIC_API_KEY
    await selectPreset(/Nvidia/); // apiFormat: openai_chat
    await selectPreset("providerPreset.custom");

    fillClaudeRequired();
    const values = await submit(onSubmit);

    expect(values.meta?.apiFormat).toBe("anthropic");
    // ANTHROPIC_AUTH_TOKEN is the default and is stored as "unset"
    expect(values.meta?.apiKeyField).toBeUndefined();
    const config = JSON.parse(values.settingsConfig);
    expect(config.env.ANTHROPIC_AUTH_TOKEN).toBe("sk-test");
    expect(config.env.ANTHROPIC_API_KEY).toBeUndefined();
  });

  it("clears draft custom endpoints when switching between two presets", async () => {
    const { onSubmit } = renderForm("claude");
    await selectPreset(/Nvidia/);
    click(/管理和测速/); // open the speed-test modal
    click("add-draft-endpoint");
    await selectPreset(/AiHubMix/);

    fireEvent.change(document.getElementById("apiKey")!, {
      target: { value: "sk-test" },
    });
    const values = await submit(onSubmit);

    expect(values.meta?.custom_endpoints).toBeUndefined();
  });

  it("keeps a draft endpoint added after the last preset switch", async () => {
    const { onSubmit } = renderForm("claude");
    await selectPreset(/AiHubMix/);
    click(/管理和测速/); // open the speed-test modal
    click("add-draft-endpoint");

    fireEvent.change(document.getElementById("apiKey")!, {
      target: { value: "sk-test" },
    });
    const values = await submit(onSubmit);

    expect(Object.keys(values.meta?.custom_endpoints ?? {})).toEqual([
      "https://custom.example.com",
    ]);
  });

  it("a Codex preset change resets full URL and the anthropic-specific options", async () => {
    const { onSubmit } = renderForm("codex");
    await selectPreset(/Shengsuanyun/);
    click("codex-full-url");
    click("codex-format-anthropic");
    click("codex-anthropic-options");

    await selectPreset(/PatewayAI/);
    // Re-select the Anthropic format on the new preset: the options set for
    // the previous preset must not come back with it.
    click("codex-format-anthropic");
    click("codex-fill-credentials");

    const values = await submit(onSubmit);
    expect(values.meta?.isFullUrl).toBeUndefined();
    expect(values.meta?.apiFormat).toBe("anthropic");
    expect(values.meta?.apiKeyField).toBeUndefined();
    expect(values.meta?.impersonateClaudeCode).toBeUndefined();
    expect(values.meta?.maxOutputTokens).toBeUndefined();
  });
});
