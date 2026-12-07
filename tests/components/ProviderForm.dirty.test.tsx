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

vi.mock("@/components/providers/forms/ProviderPresetSelector", () => ({
  ProviderPresetSelector: ({
    presetEntries,
    onPresetChange,
  }: {
    presetEntries: { id: string; preset: { name: string } }[];
    onPresetChange: (id: string) => void;
  }) => (
    <div>
      {presetEntries.slice(0, 2).map((entry) => (
        <button
          type="button"
          key={entry.id}
          onClick={() => onPresetChange(entry.id)}
        >
          {`preset:${entry.id}`}
        </button>
      ))}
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

const SETTINGS: Partial<Record<AppId, Record<string, unknown>>> = {
  claude: {
    env: {
      ANTHROPIC_AUTH_TOKEN: "sk-old",
      ANTHROPIC_BASE_URL: "https://relay.example.com",
    },
  },
  codex: { auth: { OPENAI_API_KEY: "sk-old" }, config: CODEX_TOML },
  gemini: {
    env: {
      GEMINI_API_KEY: "sk-old",
      GOOGLE_GEMINI_BASE_URL: "https://relay.example.com",
    },
    config: {},
  },
};

function renderForm(
  appId: AppId,
  { edit = true, commonConfigEnabled = false } = {},
) {
  const onDirtyChange = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId={appId}
        providerId={edit ? "relay" : undefined}
        submitLabel="save"
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
        onDirtyChange={onDirtyChange}
        initialData={
          edit
            ? {
                name: "Relay",
                websiteUrl: "https://relay.example.com",
                category: "third_party",
                settingsConfig: SETTINGS[appId],
                meta: { commonConfigEnabled },
              }
            : undefined
        }
      />
    </QueryClientProvider>,
  );
  return { onDirtyChange };
}

/** A user edit: a keydown (interaction) inside the form, then the change. */
const typeInto = (element: HTMLElement, value: string) => {
  fireEvent.keyDown(element, { key: "a" });
  fireEvent.change(element, { target: { value } });
};

const reportedDirty = (spy: ReturnType<typeof vi.fn>) =>
  spy.mock.calls.length > 0 && spy.mock.calls.at(-1)?.[0] === true;

describe("ProviderForm unsaved-changes reporting", () => {
  let claudeSnippet: string | null = null;
  let codexSnippet: string | null = null;

  beforeEach(() => {
    claudeSnippet = null;
    codexSnippet = null;
    setSettings({ commonConfigConfirmed: true });
    server.use(
      http.post(
        `${TAURI_ENDPOINT}/get_common_config_snippet`,
        async ({ request }) => {
          const { appType } = (await request.json()) as { appType: string };
          return HttpResponse.json(
            appType === "claude"
              ? claudeSnippet
              : appType === "codex"
                ? codexSnippet
                : null,
          );
        },
      ),
      http.post(
        `${TAURI_ENDPOINT}/update_toml_common_config_snippet`,
        async ({ request }) => {
          const { configToml, snippetToml } = (await request.json()) as {
            configToml: string;
            snippetToml: string;
          };
          return HttpResponse.json(`${snippetToml}\n${configToml}`);
        },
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

  it("reports dirty after editing the name", async () => {
    const { onDirtyChange } = renderForm("claude");
    const name = (await screen.findByLabelText(
      "provider.name",
    )) as HTMLInputElement;
    await screen.findByLabelText("claude-json");

    typeInto(name, "Relay 2");
    await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(true));

    // Reverting the edit reports clean
    typeInto(name, "Relay");
    await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(false));
  });

  it("editing the JSON config marks dirty", async () => {
    const { onDirtyChange } = renderForm("claude");
    const editor = (await screen.findByLabelText(
      "claude-json",
    )) as HTMLTextAreaElement;
    const config = JSON.parse(editor.value);
    config.env.EXTRA = "1";
    typeInto(editor, JSON.stringify(config, null, 2));
    await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(true));
  });

  it("editing the codex config marks dirty", async () => {
    const { onDirtyChange } = renderForm("codex");
    const editor = (await screen.findByLabelText(
      "codex-config",
    )) as HTMLTextAreaElement;
    await waitFor(() => expect(editor.value).toContain("gpt-5"));

    const original = editor.value;
    typeInto(editor, original.replace("gpt-5", "gpt-5-mini"));
    await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(true));

    typeInto(editor, original);
    await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(false));
  });

  it("editing the gemini env marks dirty", async () => {
    const { onDirtyChange } = renderForm("gemini");
    const env = (await screen.findByLabelText(
      "gemini-env",
    )) as HTMLTextAreaElement;
    await waitFor(() => expect(env.value).toContain("GEMINI_API_KEY"));

    typeInto(env, `${env.value}\nGEMINI_MODEL=gemini-2.5-pro`);
    await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(true));
  });

  it("init adjustments before interaction are not dirty", async () => {
    claudeSnippet = JSON.stringify({ includeCoAuthoredBy: false });
    const { onDirtyChange } = renderForm("claude", {
      commonConfigEnabled: true,
    });
    const editor = (await screen.findByLabelText(
      "claude-json",
    )) as HTMLTextAreaElement;
    // The edit-mode common-config init merges the snippet into the config
    await waitFor(() => expect(editor.value).toContain("includeCoAuthoredBy"));

    // An interaction without a change keeps the form clean
    fireEvent.pointerDown(editor);
    fireEvent.keyDown(editor, { key: "Shift" });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(reportedDirty(onDirtyChange)).toBe(false);
    expect(onDirtyChange).not.toHaveBeenCalledWith(true);
  });

  it("codex snippet applied on open is not dirty", async () => {
    codexSnippet = 'approval_policy = "never"';
    const { onDirtyChange } = renderForm("codex", {
      commonConfigEnabled: true,
    });
    const editor = (await screen.findByLabelText(
      "codex-config",
    )) as HTMLTextAreaElement;
    await waitFor(() => expect(editor.value).toContain("approval_policy"));

    fireEvent.pointerDown(editor);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(onDirtyChange).not.toHaveBeenCalledWith(true);
  });

  it("preset selection re-baselines in add mode", async () => {
    const { onDirtyChange } = renderForm("claude", { edit: false });
    const preset = await screen.findByRole("button", {
      name: "preset:claude-1",
    });

    // A real click: pointerdown (interaction) then click (applies the preset)
    fireEvent.pointerDown(preset);
    fireEvent.click(preset);
    const name = screen.getByLabelText("provider.name") as HTMLInputElement;
    await waitFor(() => expect(name.value).not.toBe(""));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(onDirtyChange).not.toHaveBeenCalledWith(true);

    const presetName = name.value;
    typeInto(name, `${presetName} (mine)`);
    await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(true));

    // Picking another preset discards the edit and is clean again
    const other = screen.getByRole("button", { name: "preset:claude-0" });
    fireEvent.pointerDown(other);
    fireEvent.click(other);
    await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(false));
  });

  it("typing a provider key marks an additive form dirty", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_hermes_live_provider_ids`, () =>
        HttpResponse.json([]),
      ),
    );
    const { onDirtyChange } = renderForm("hermes", { edit: false });
    const key = await screen.findByLabelText(/Provider Key/);
    typeInto(key, "my-key");
    await waitFor(() => expect(onDirtyChange).toHaveBeenLastCalledWith(true));
  });
});
