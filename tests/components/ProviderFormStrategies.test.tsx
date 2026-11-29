import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  ProviderForm,
  type ProviderFormProps,
  type ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import {
  getProviderFormStrategy,
  providerFormStrategies,
} from "@/components/providers/forms/apps/registry";
import { buildPresetIds } from "@/config/presetIds";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import type { AppId } from "@/lib/api";
import { server } from "../msw/server";
import { setLiveProviderIds } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";

const toastErrorMock = vi.hoisted(() => vi.fn());

vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastErrorMock(...args),
    success: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

const SUBMIT_LABEL = "submit-provider";

function renderForm(
  appId: AppId,
  props: Partial<ProviderFormProps> = {},
): { onSubmit: ReturnType<typeof vi.fn> } {
  const onSubmit = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId={appId}
        submitLabel={SUBMIT_LABEL}
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        {...props}
      />
    </QueryClientProvider>,
  );
  return { onSubmit };
}

const clickSubmit = () =>
  fireEvent.click(
    screen.getByRole("button", { name: SUBMIT_LABEL, hidden: true }),
  );

/** Edit mode locks the key input until live provider ids have loaded. */
async function waitForProviderKeyReady(label: RegExp) {
  await waitFor(() =>
    expect(screen.getByLabelText(label, { selector: "input" })).toBeEnabled(),
  );
}

/** Submit and wait until the form hands a payload to `onSubmit`. */
async function submitAndGetPayload(
  onSubmit: ReturnType<typeof vi.fn>,
): Promise<ProviderFormValues> {
  clickSubmit();
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  expect(toastErrorMock).not.toHaveBeenCalled();
  return onSubmit.mock.calls[0][0] as ProviderFormValues;
}

const parseSettings = (payload: ProviderFormValues) =>
  JSON.parse(payload.settingsConfig) as Record<string, unknown>;

beforeEach(() => {
  toastErrorMock.mockClear();
  // Hermes live ids are not part of the shared MSW handlers.
  server.use(
    http.post("http://tauri.local/get_hermes_live_provider_ids", () =>
      HttpResponse.json([]),
    ),
  );
});

describe("provider form strategy registry", () => {
  it("has a strategy for every app id", () => {
    const appIds: AppId[] = [
      "claude",
      "claude-desktop",
      "codex",
      "gemini",
      "grokbuild",
      "opencode",
      "openclaw",
      "hermes",
    ];
    for (const appId of appIds) {
      expect(getProviderFormStrategy(appId).appId).toBe(appId);
    }
    expect(Object.keys(providerFormStrategies).sort()).toEqual(
      [...appIds].sort(),
    );
    expect(getProviderFormStrategy("grokbuild").kind).toBe("standalone");
    expect(getProviderFormStrategy("claude-desktop").kind).toBe("standalone");
  });

  it("exposes endpoint helpers used by AddProviderDialog", () => {
    const codex = getProviderFormStrategy("codex");
    const withCandidates = codexProviderPresets.findIndex(
      (preset) => (preset.endpointCandidates?.length ?? 0) > 0,
    );
    if (withCandidates >= 0) {
      const id = buildPresetIds("codex", codexProviderPresets)[withCandidates];
      expect(codex.endpointCandidates?.(id)).toEqual(
        codexProviderPresets[withCandidates].endpointCandidates,
      );
    }
    expect(
      codex.configEndpoints?.({
        config: 'base_url = "https://codex.example.com/v1"\n',
      }),
    ).toEqual(["https://codex.example.com/v1"]);
    expect(
      getProviderFormStrategy("hermes").configEndpoints?.({
        base_url: "https://hermes.example.com",
      }),
    ).toEqual(["https://hermes.example.com"]);
    expect(
      getProviderFormStrategy("opencode").configEndpoints?.({
        options: { baseURL: "https://oc.example.com" },
      }),
    ).toEqual(["https://oc.example.com"]);
  });
});

describe("ProviderForm submit paths", () => {
  it("claude: submits env config and Claude meta", async () => {
    const { onSubmit } = renderForm("claude", {
      providerId: "claude-1",
      initialData: {
        name: "  My Claude  ",
        category: "custom",
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://claude.example.com",
            ANTHROPIC_API_KEY: "sk-claude",
          },
        },
        meta: { apiFormat: "openai_chat", codexChatReasoning: {} },
      },
    });

    const payload = await submitAndGetPayload(onSubmit);
    expect(payload.name).toBe("My Claude");
    expect(parseSettings(payload)).toEqual({
      env: {
        ANTHROPIC_BASE_URL: "https://claude.example.com",
        ANTHROPIC_API_KEY: "sk-claude",
      },
    });
    expect(payload.providerKey).toBeUndefined();
    expect(payload.meta?.apiFormat).toBe("openai_chat");
    // inferred from the env key
    expect(payload.meta?.apiKeyField).toBe("ANTHROPIC_API_KEY");
    expect(payload.meta?.endpointAutoSelect).toBe(true);
    // codex-only fields are cleared
    expect(payload.meta?.codexChatReasoning).toBeUndefined();
  });

  it("claude: missing endpoint and key are soft issues the user can override", async () => {
    const { onSubmit } = renderForm("claude", {
      providerId: "claude-2",
      initialData: {
        name: "Empty Claude",
        category: "custom",
        settingsConfig: { env: {} },
      },
    });

    clickSubmit();
    const saveAnyway = await screen.findByRole("button", {
      name: i18n.t("providerForm.softValidation.saveAnyway"),
    });
    expect(onSubmit).not.toHaveBeenCalled();
    expect(
      screen.getByText(new RegExp(i18n.t("providerForm.endpointRequired"))),
    ).toBeInTheDocument();

    fireEvent.click(saveAnyway);
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  });

  it("codex: submits auth + TOML config and Codex meta", async () => {
    const { onSubmit } = renderForm("codex", {
      providerId: "codex-1",
      initialData: {
        name: "My Codex",
        category: "custom",
        settingsConfig: {
          auth: { OPENAI_API_KEY: "sk-codex" },
          config: [
            'model_provider = "custom"',
            'model = "gpt-5"',
            "",
            "[model_providers.custom]",
            'name = "custom"',
            'base_url = "https://codex.example.com/v1"',
            'wire_api = "chat"',
            "",
          ].join("\n"),
        },
        meta: {
          apiFormat: "openai_chat",
          codexChatReasoning: { supportsEffort: true },
          promptCacheRouting: "auto",
        },
      },
    });

    const payload = await submitAndGetPayload(onSubmit);
    const settings = parseSettings(payload) as {
      auth: Record<string, string>;
      config: string;
      modelCatalog?: unknown;
    };
    expect(settings.auth).toEqual({ OPENAI_API_KEY: "sk-codex" });
    // wire_api is always normalized to "responses" for non-official providers
    expect(settings.config).toContain('wire_api = "responses"');
    expect(settings.config).toContain("https://codex.example.com/v1");
    expect(settings.modelCatalog).toBeUndefined();
    expect(payload.meta?.apiFormat).toBe("openai_chat");
    expect(payload.meta?.codexChatReasoning).toMatchObject({
      supportsThinking: true,
      supportsEffort: true,
      effortParam: "reasoning_effort",
    });
    expect(payload.meta?.promptCacheRouting).toBeUndefined();
    expect(payload.meta?.impersonateClaudeCode).toBeUndefined();
  });

  it("codex: an official preset resolves its category by stable id", async () => {
    const { onSubmit } = renderForm("codex");
    const officialIndex = codexProviderPresets.findIndex(
      (preset) => preset.category === "official",
    );
    const official = codexProviderPresets[officialIndex];

    fireEvent.click(
      screen.getByRole("button", { name: new RegExp(official.name) }),
    );
    await waitFor(() =>
      expect(screen.getByDisplayValue(official.name)).toBeInTheDocument(),
    );

    // Official providers skip the endpoint / API key soft checks.
    const payload = await submitAndGetPayload(onSubmit);
    expect(payload.presetId).toBe(
      buildPresetIds("codex", codexProviderPresets)[officialIndex],
    );
    expect(payload.presetCategory).toBe("official");
    expect(payload.meta?.apiFormat).toBeUndefined();
  });

  it("gemini: submits env + config objects", async () => {
    const { onSubmit } = renderForm("gemini", {
      providerId: "gemini-1",
      initialData: {
        name: "My Gemini",
        category: "custom",
        settingsConfig: {
          env: {
            GEMINI_API_KEY: "sk-gemini",
            GOOGLE_GEMINI_BASE_URL: "https://gemini.example.com",
            GEMINI_MODEL: "gemini-3-pro",
          },
          config: {},
        },
      },
    });

    const payload = await submitAndGetPayload(onSubmit);
    expect(parseSettings(payload)).toEqual({
      env: {
        GEMINI_API_KEY: "sk-gemini",
        GOOGLE_GEMINI_BASE_URL: "https://gemini.example.com",
        GEMINI_MODEL: "gemini-3-pro",
      },
      config: {},
    });
    expect(payload.providerKey).toBeUndefined();
    expect(payload.meta?.apiFormat).toBeUndefined();
    expect(payload.meta?.isFullUrl).toBeUndefined();
  });

  it("opencode: submits the provider key and raw settings", async () => {
    const settingsConfig = {
      npm: "@ai-sdk/openai-compatible",
      options: { baseURL: "https://oc.example.com/v1", apiKey: "sk-oc" },
      models: { "gpt-5": { name: "GPT-5" } },
    };
    const { onSubmit } = renderForm("opencode", {
      providerId: "my-opencode",
      initialData: { name: "OpenCode", category: "custom", settingsConfig },
    });
    await waitForProviderKeyReady(/opencode\.providerKey/);

    const payload = await submitAndGetPayload(onSubmit);
    expect(payload.providerKey).toBe("my-opencode");
    expect(parseSettings(payload)).toEqual(settingsConfig);
    expect(payload.meta?.costMultiplier).toBeUndefined();
  });

  it("opencode: OMO providers submit the draft profile", async () => {
    const { onSubmit } = renderForm("opencode", {
      providerId: "omo-1234",
      initialData: {
        name: "OMO",
        category: "omo",
        settingsConfig: {
          agents: { sisyphus: { model: "openai/gpt-5" } },
          otherFields: { foo: 1 },
        },
      },
    });

    const payload = await submitAndGetPayload(onSubmit);
    expect(parseSettings(payload)).toEqual({
      agents: { sisyphus: { model: "openai/gpt-5" } },
      otherFields: { foo: 1 },
    });
    expect(payload.presetCategory).toBe("omo");
    // edit mode keeps the existing id
    expect(payload.providerKey).toBeUndefined();
  });

  it("openclaw: submits the provider key and rebases preset defaults", async () => {
    const presetIndex = openclawProviderPresets.findIndex(
      (preset) => preset.suggestedDefaults !== undefined,
    );
    expect(presetIndex).toBeGreaterThanOrEqual(0);
    const preset = openclawProviderPresets[presetIndex];

    const { onSubmit } = renderForm("openclaw");
    fireEvent.click(
      screen.getByRole("button", { name: new RegExp(preset.name) }),
    );
    const keyInput = await screen.findByLabelText(/openclaw\.providerKey/);
    fireEvent.change(keyInput, { target: { value: "My-Claw" } });
    expect(keyInput).toHaveValue("my-claw");
    // presets ship without an API key; accept the soft issue if any
    clickSubmit();
    await waitFor(() => {
      const saveAnyway = screen.queryByRole("button", {
        name: i18n.t("providerForm.softValidation.saveAnyway"),
      });
      if (saveAnyway) fireEvent.click(saveAnyway);
      expect(onSubmit).toHaveBeenCalledTimes(1);
    });

    const payload = onSubmit.mock.calls[0][0] as ProviderFormValues;
    expect(payload.providerKey).toBe("my-claw");
    expect(payload.presetId).toBe(
      buildPresetIds("openclaw", openclawProviderPresets)[presetIndex],
    );
    const refs = JSON.stringify(payload.suggestedDefaults);
    expect(refs).toContain("my-claw/");
  });

  it("openclaw: rejects a duplicate provider key", async () => {
    setLiveProviderIds("openclaw", ["taken-key"]);
    const { onSubmit } = renderForm("openclaw");
    const keyInput = await screen.findByLabelText(/openclaw\.providerKey/);
    fireEvent.change(keyInput, { target: { value: "taken-key" } });
    fireEvent.change(screen.getByLabelText(/provider\.name|供应商名称/), {
      target: { value: "Claw" },
    });

    await waitFor(() => {
      clickSubmit();
      expect(toastErrorMock).toHaveBeenCalledWith(
        i18n.t("openclaw.providerKeyDuplicate"),
      );
    });
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("hermes: submits the provider key and settings", async () => {
    const settingsConfig = {
      name: "my-hermes",
      base_url: "https://hermes.example.com/v1",
      api_key: "sk-hermes",
    };
    const { onSubmit } = renderForm("hermes", {
      providerId: "my-hermes",
      initialData: { name: "Hermes", category: "custom", settingsConfig },
    });
    await waitForProviderKeyReady(/hermes\.form\.providerKey/);

    const payload = await submitAndGetPayload(onSubmit);
    expect(payload.providerKey).toBe("my-hermes");
    expect(parseSettings(payload)).toMatchObject(settingsConfig);
  });

  it("hermes: rejects an empty provider key", async () => {
    const { onSubmit } = renderForm("hermes");
    fireEvent.change(screen.getByLabelText(/provider\.name|供应商名称/), {
      target: { value: "Hermes" },
    });
    clickSubmit();
    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith(
        i18n.t("hermes.form.providerKeyRequired"),
      ),
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });
});
