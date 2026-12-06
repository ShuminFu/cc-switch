import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import type { AppId } from "@/lib/api";
import { createTestQueryClient } from "../utils/testQueryClient";
import { server } from "../msw/server";
import { setSettings } from "../msw/state";

const TAURI_ENDPOINT = "http://tauri.local";

const toastErrorMock = vi.hoisted(() => vi.fn());

vi.mock("sonner", () => ({
  toast: {
    error: toastErrorMock,
    success: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));

vi.mock("@/components/providers/forms/CodexConfigEditor", () => ({
  default: ({
    authValue,
    configValue,
    onAuthChange,
    onConfigChange,
  }: {
    authValue: string;
    configValue: string;
    onAuthChange: (value: string) => void;
    onConfigChange: (value: string) => void;
  }) => (
    <div>
      <textarea
        aria-label="codex-auth"
        value={authValue}
        onChange={(event) => onAuthChange(event.target.value)}
      />
      <textarea
        aria-label="codex-config"
        value={configValue}
        onChange={(event) => onConfigChange(event.target.value)}
      />
    </div>
  ),
}));

vi.mock("@/components/providers/forms/GeminiConfigEditor", () => ({
  default: ({
    envValue,
    configValue,
    onEnvChange,
    onConfigChange,
  }: {
    envValue: string;
    configValue: string;
    onEnvChange: (value: string) => void;
    onConfigChange: (value: string) => void;
  }) => (
    <div>
      <textarea
        aria-label="gemini-env"
        value={envValue}
        onChange={(event) => onEnvChange(event.target.value)}
      />
      <textarea
        aria-label="gemini-config"
        value={configValue}
        onChange={(event) => onConfigChange(event.target.value)}
      />
    </div>
  ),
}));

const CODEX_TOML = `model_provider = "relay"
model = "gpt-5"

[model_providers.relay]
name = "relay"
base_url = "https://relay.example.com/v1"
wire_api = "responses"
`;

function renderForm(appId: AppId, settingsConfig: Record<string, unknown>) {
  const onSubmit = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId={appId}
        providerId="relay"
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        initialData={{
          name: "Relay",
          websiteUrl: "https://relay.example.com",
          category: "third_party",
          settingsConfig,
          meta: { commonConfigEnabled: false },
        }}
      />
    </QueryClientProvider>,
  );
  return { onSubmit };
}

const setEditor = async (label: string, value: string) => {
  const editor = await screen.findByLabelText(label);
  fireEvent.change(editor, { target: { value } });
};

const clickSave = () =>
  fireEvent.click(screen.getByRole("button", { name: "save" }));

describe("ProviderForm codex/gemini submit validation", () => {
  beforeEach(() => {
    // Skip the one-time common-config notice dialog
    setSettings({ commonConfigConfirmed: true });
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_common_config_snippet`, () =>
        HttpResponse.json(null),
      ),
      http.post(`${TAURI_ENDPOINT}/auth_get_status`, () =>
        HttpResponse.json({
          provider: "github_copilot",
          authenticated: false,
          default_account_id: null,
          accounts: [],
        }),
      ),
    );
  });

  it.each([
    ["non-JSON", '{ "OPENAI_API_KEY": ', "providerForm.authJsonError"],
    ["array", '["sk"]', "providerForm.authJsonRequired"],
    ["null", "null", "providerForm.authJsonRequired"],
  ])(
    "codex: %s auth blocks submit with an error toast",
    async (_label, auth, expectedToast) => {
      const { onSubmit } = renderForm("codex", {
        auth: { OPENAI_API_KEY: "sk-old" },
        config: CODEX_TOML,
      });

      await setEditor("codex-config", CODEX_TOML.replace("gpt-5", "edited"));
      await setEditor("codex-auth", auth);
      clickSave();

      await waitFor(() =>
        expect(toastErrorMock).toHaveBeenCalledWith(expectedToast),
      );
      expect(onSubmit).not.toHaveBeenCalled();
    },
  );

  it("codex: empty auth saves auth {} plus the edited TOML", async () => {
    const { onSubmit } = renderForm("codex", {
      auth: { OPENAI_API_KEY: "sk-old" },
      config: CODEX_TOML,
    });

    await setEditor("codex-config", CODEX_TOML.replace("gpt-5", "edited"));
    await setEditor("codex-auth", "");
    clickSave();

    // Empty API key is a soft issue: confirm "save anyway"
    fireEvent.click(await screen.findByRole("button", { name: "仍要保存" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const saved = JSON.parse(onSubmit.mock.calls[0][0].settingsConfig);
    expect(saved.auth).toEqual({});
    expect(saved.config).toContain('model = "edited"');
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it.each([
    ["invalid", '{ "general": '],
    ["array", "[1, 2]"],
  ])("gemini: %s config blocks submit", async (_label, config) => {
    const { onSubmit } = renderForm("gemini", {
      env: {
        GEMINI_API_KEY: "k",
        GOOGLE_GEMINI_BASE_URL: "https://g.example.com",
      },
      config: {},
    });

    await setEditor("gemini-config", config);
    clickSave();

    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith(
        "providerForm.geminiConfigInvalid",
      ),
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("gemini: valid config edits are saved", async () => {
    const { onSubmit } = renderForm("gemini", {
      env: {
        GEMINI_API_KEY: "k",
        GOOGLE_GEMINI_BASE_URL: "https://g.example.com",
      },
      config: {},
    });

    await setEditor("gemini-config", '{ "general": { "x": true } }');
    clickSave();

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const saved = JSON.parse(onSubmit.mock.calls[0][0].settingsConfig);
    expect(saved.config).toEqual({ general: { x: true } });
    expect(saved.env.GEMINI_API_KEY).toBe("k");
  });
});
