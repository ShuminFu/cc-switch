import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import type { AppId } from "@/lib/api";
import { createTestQueryClient } from "../utils/testQueryClient";
import { server } from "../msw/server";
import { setProviders, setSettings } from "../msw/state";

const TAURI_ENDPOINT = "http://tauri.local";

// Render each preset as a plain button so tests can pick presets by name.
vi.mock("@/components/providers/forms/ProviderPresetSelector", () => ({
  ProviderPresetSelector: ({
    presetEntries,
    onPresetChange,
  }: {
    presetEntries: { id: string; preset: { name: string } }[];
    onPresetChange: (id: string) => void;
  }) => (
    <div>
      <button type="button" onClick={() => onPresetChange("custom")}>
        preset:custom
      </button>
      {presetEntries.map((entry) => (
        <button
          type="button"
          key={entry.id}
          onClick={() => onPresetChange(entry.id)}
        >
          {`preset:${entry.preset.name}`}
        </button>
      ))}
    </div>
  ),
}));

// Add a custom-template Hermes preset (none ships today) to cover that rule.
vi.mock("@/config/hermesProviderPresets", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("@/config/hermesProviderPresets")>();
  return {
    ...actual,
    hermesProviderPresets: [
      ...actual.hermesProviderPresets,
      {
        name: "Template Provider",
        websiteUrl: "https://example.com",
        settingsConfig: { name: "template", base_url: "", api_key: "" },
        isCustomTemplate: true,
      },
    ],
  };
});

type AdditiveApp = Extract<AppId, "opencode" | "openclaw" | "hermes">;

const KEY_ID: Record<AdditiveApp, string> = {
  opencode: "opencode-key",
  openclaw: "openclaw-key",
  hermes: "hermes-key",
};

function renderForm(
  appId: AdditiveApp,
  edit?: { providerId: string; settingsConfig: Record<string, unknown> },
) {
  const { container } = render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId={appId}
        providerId={edit?.providerId}
        submitLabel="save"
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
        initialData={
          edit
            ? { name: "Stored", settingsConfig: edit.settingsConfig }
            : undefined
        }
      />
    </QueryClientProvider>,
  );
  const keyInput = () =>
    container.querySelector(`#${KEY_ID[appId]}`) as HTMLInputElement;
  return { keyInput };
}

const pickPreset = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name: `preset:${name}` }));

describe("ProviderForm provider-key suggestion", () => {
  beforeEach(() => {
    setSettings({ commonConfigConfirmed: true });
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_hermes_live_provider_ids`, () =>
        HttpResponse.json([]),
      ),
    );
  });

  it("opencode preset pre-fills key", async () => {
    const { keyInput } = renderForm("opencode");
    await screen.findByRole("button", { name: "preset:Kimi For Coding" });
    expect(keyInput().value).toBe("");

    pickPreset("Kimi For Coding");
    expect(keyInput().value).toBe("kimi-for-coding");
  });

  it.each([
    ["openclaw", "火山Agentplan", "agentplan"],
    // Uses the untranslated preset name, not t(nameKey)
    ["hermes", "Shengsuanyun", "shengsuanyun"],
  ] as [AdditiveApp, string, string][])(
    "%s preset pre-fills key",
    async (appId, presetName, expected) => {
      const { keyInput } = renderForm(appId);
      await screen.findByRole("button", { name: `preset:${presetName}` });
      pickPreset(presetName);
      expect(keyInput().value).toBe(expected);
    },
  );

  it("suggestion avoids keys already used by the app", async () => {
    setProviders("openclaw", {
      deepseek: { id: "deepseek", name: "DeepSeek", settingsConfig: {} },
    } as any);
    const { keyInput } = renderForm("openclaw");
    // Wait until the existing keys are known (inline duplicate message)
    fireEvent.change(keyInput(), { target: { value: "deepseek" } });
    await screen.findByText("openclaw.providerKeyDuplicate");
    fireEvent.change(keyInput(), { target: { value: "" } });

    pickPreset("DeepSeek");
    expect(keyInput().value).toBe("deepseek-2");
    expect(
      screen.queryByText("openclaw.providerKeyDuplicate"),
    ).not.toBeInTheDocument();
  });

  it("second preset replaces a suggested key", async () => {
    const { keyInput } = renderForm("opencode");
    await screen.findByRole("button", { name: "preset:Kimi For Coding" });
    pickPreset("Kimi For Coding");
    expect(keyInput().value).toBe("kimi-for-coding");

    pickPreset("DeepSeek");
    expect(keyInput().value).toBe("deepseek");
  });

  it("typed key survives a preset change", async () => {
    const { keyInput } = renderForm("opencode");
    await screen.findByRole("button", { name: "preset:Kimi For Coding" });
    pickPreset("Kimi For Coding");
    fireEvent.change(keyInput(), { target: { value: "my-key" } });

    pickPreset("DeepSeek");
    expect(keyInput().value).toBe("my-key");
    pickPreset("custom");
    expect(keyInput().value).toBe("my-key");
    pickPreset("OpenRouter");
    expect(keyInput().value).toBe("my-key");
  });

  it("typed key survives a preset change when nothing was suggested", async () => {
    const { keyInput } = renderForm("hermes");
    await screen.findByRole("button", { name: "preset:Shengsuanyun" });
    fireEvent.change(keyInput(), { target: { value: "Typed Key" } });
    expect(keyInput().value).toBe("typedkey");

    pickPreset("Shengsuanyun");
    expect(keyInput().value).toBe("typedkey");
  });

  it("custom preset clears a suggested key", async () => {
    const { keyInput } = renderForm("openclaw");
    await screen.findByRole("button", { name: "preset:DeepSeek" });
    pickPreset("DeepSeek");
    expect(keyInput().value).toBe("deepseek");

    pickPreset("custom");
    expect(keyInput().value).toBe("");

    // Nothing to protect afterwards: the next preset suggests again
    pickPreset("DeepSeek");
    expect(keyInput().value).toBe("deepseek");
  });

  it("custom template keeps the key empty", async () => {
    const { keyInput } = renderForm("hermes");
    await screen.findByRole("button", { name: "preset:Template Provider" });
    pickPreset("Template Provider");
    expect(keyInput().value).toBe("");

    pickPreset("Shengsuanyun");
    pickPreset("Template Provider");
    expect(keyInput().value).toBe("");
  });

  it("edit mode keeps the stored key", async () => {
    const { keyInput } = renderForm("opencode", {
      providerId: "stored-key",
      settingsConfig: {
        npm: "@ai-sdk/openai-compatible",
        options: { baseURL: "https://api.example.com/v1", apiKey: "sk" },
        models: { m1: { name: "m1" } },
      },
    });
    await waitFor(() => expect(keyInput().value).toBe("stored-key"));
    // The preset selector only renders in add mode
    expect(
      screen.queryByRole("button", { name: "preset:custom" }),
    ).not.toBeInTheDocument();
  });
});
