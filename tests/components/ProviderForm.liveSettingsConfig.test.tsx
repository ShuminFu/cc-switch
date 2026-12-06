import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { createTestQueryClient } from "../utils/testQueryClient";
import { server } from "../msw/server";
import { setSettings } from "../msw/state";

const TAURI_ENDPOINT = "http://tauri.local";

vi.mock("@/components/providers/forms/CommonConfigEditor", () => ({
  CommonConfigEditor: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="claude-json"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

vi.mock("@/components/providers/forms/ClaudeFormFields", () => ({
  ClaudeFormFields: ({
    apiKey,
    onApiKeyChange,
    baseUrl,
    onBaseUrlChange,
    claudeModel,
    onModelChange,
  }: {
    apiKey: string;
    onApiKeyChange: (value: string) => void;
    baseUrl: string;
    onBaseUrlChange: (value: string) => void;
    claudeModel: string;
    onModelChange: (field: string, value: string) => void;
  }) => (
    <div>
      <input
        aria-label="api-key"
        value={apiKey}
        onChange={(event) => onApiKeyChange(event.target.value)}
      />
      <input
        aria-label="base-url"
        value={baseUrl}
        onChange={(event) => onBaseUrlChange(event.target.value)}
      />
      <input
        aria-label="main-model"
        value={claudeModel}
        onChange={(event) =>
          onModelChange("ANTHROPIC_MODEL", event.target.value)
        }
      />
    </div>
  ),
}));

const initialData = {
  name: "Relay",
  websiteUrl: "https://relay.example.com",
  category: "third_party" as const,
  settingsConfig: {
    env: {
      ANTHROPIC_AUTH_TOKEN: "sk-old",
      ANTHROPIC_BASE_URL: "https://relay.example.com",
      ANTHROPIC_MODEL: "model-a",
    },
  },
  meta: { commonConfigEnabled: false },
};

function renderForm() {
  const onSubmit = vi.fn();
  const client = createTestQueryClient();
  render(
    <QueryClientProvider client={client}>
      <ProviderForm
        appId="claude"
        providerId="relay"
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        initialData={initialData}
      />
    </QueryClientProvider>,
  );
  return { onSubmit };
}

const editJson = (mutate: (config: any) => void) => {
  const editor = screen.getByLabelText("claude-json") as HTMLTextAreaElement;
  const config = JSON.parse(editor.value);
  mutate(config);
  fireEvent.change(editor, {
    target: { value: JSON.stringify(config, null, 2) },
  });
};

const submittedEnv = async (onSubmit: ReturnType<typeof vi.fn>) => {
  fireEvent.click(screen.getByRole("button", { name: "save" }));
  await waitFor(() => expect(onSubmit).toHaveBeenCalled());
  return JSON.parse(onSubmit.mock.calls.at(-1)?.[0].settingsConfig).env;
};

describe("ProviderForm (claude) live settingsConfig", () => {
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

  it("keeps a JSON-editor edit when the API key changes afterwards", async () => {
    const { onSubmit } = renderForm();
    editJson((config) => {
      config.env.MANUAL_FLAG = "1";
    });
    fireEvent.change(screen.getByLabelText("api-key"), {
      target: { value: "sk-new" },
    });

    const env = await submittedEnv(onSubmit);
    expect(env.MANUAL_FLAG).toBe("1");
    expect(env.ANTHROPIC_AUTH_TOKEN).toBe("sk-new");
  });

  it("keeps a JSON-editor edit when a model field changes afterwards", async () => {
    const { onSubmit } = renderForm();
    editJson((config) => {
      config.env.MANUAL_FLAG = "1";
    });
    fireEvent.change(screen.getByLabelText("main-model"), {
      target: { value: "model-b" },
    });

    const env = await submittedEnv(onSubmit);
    expect(env.MANUAL_FLAG).toBe("1");
    expect(env.ANTHROPIC_MODEL).toBe("model-b");
  });

  it("reflects a JSON-editor base URL edit in the Base URL input", async () => {
    const { onSubmit } = renderForm();
    editJson((config) => {
      config.env.ANTHROPIC_BASE_URL = "https://edited.example.com";
      config.env.ANTHROPIC_MODEL = "model-from-json";
    });

    expect((screen.getByLabelText("base-url") as HTMLInputElement).value).toBe(
      "https://edited.example.com",
    );
    expect(
      (screen.getByLabelText("main-model") as HTMLInputElement).value,
    ).toBe("model-from-json");

    fireEvent.change(screen.getByLabelText("base-url"), {
      target: { value: "https://typed.example.com" },
    });
    const env = await submittedEnv(onSubmit);
    expect(env.ANTHROPIC_BASE_URL).toBe("https://typed.example.com");
    expect(env.ANTHROPIC_MODEL).toBe("model-from-json");
  });

  it("feeds settingsConfig changes back into the editor value prop", () => {
    renderForm();
    const editor = screen.getByLabelText("claude-json") as HTMLTextAreaElement;

    // The mocked editor is controlled: the edit only sticks if the parent
    // re-renders it with the new value (CommonConfigEditor relies on this).
    fireEvent.change(editor, { target: { value: '{"env":{"X":"1"}}' } });
    expect(editor.value).toBe('{"env":{"X":"1"}}');

    fireEvent.change(screen.getByLabelText("api-key"), {
      target: { value: "sk-new" },
    });
    expect(JSON.parse(editor.value).env.ANTHROPIC_AUTH_TOKEN).toBe("sk-new");
  });

  it("does not clear the model input while the JSON is transiently invalid", () => {
    renderForm();
    const editor = screen.getByLabelText("claude-json");
    fireEvent.change(editor, { target: { value: '{ "env": { "ANTHR' } });

    expect(
      (screen.getByLabelText("main-model") as HTMLInputElement).value,
    ).toBe("model-a");
    expect((screen.getByLabelText("api-key") as HTMLInputElement).value).toBe(
      "sk-old",
    );
  });
});
