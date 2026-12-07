import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { OPENCLAW_DEFAULT_USER_AGENT } from "@/components/providers/forms/hooks/useOpenclawFormState";
import {
  byId,
  changeValue,
  clickSubmit,
  failOnUnhandledRequests,
  getSubmittedPayload,
  nameInput,
  renderProviderForm,
} from "./helpers/renderProviderForm";

vi.mock("@/components/JsonEditor", () => import("./helpers/jsonEditorMock"));

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

failOnUnhandledRequests();

const jsonEditor = (marker: RegExp) => screen.getByPlaceholderText(marker);

const editJson = (marker: RegExp, config: Record<string, unknown>) =>
  changeValue(jsonEditor(marker), JSON.stringify(config, null, 2));

describe("ProviderForm settingsConfig sync (additive apps)", () => {
  it("openclaw: fields follow JSON edits and keep JSON-added models and headers", async () => {
    const { container, user, onSubmit, waitForReady } = renderProviderForm({
      appId: "openclaw",
    });
    await waitForReady();
    changeValue(byId(container, "openclaw-key"), "claw-relay");
    changeValue(nameInput(container), "Claw Relay");

    editJson(/"api": "openai-completions"/, {
      baseUrl: "https://json.example.com/v1",
      apiKey: "sk-json",
      api: "openai-completions",
      models: [{ id: "json-model", name: "JSON Model" }],
      headers: { "X-Foo": "1" },
    });

    await waitFor(() => {
      expect(byId(container, "openclaw-baseurl")).toHaveValue(
        "https://json.example.com/v1",
      );
    });
    await user.click(screen.getByRole("button", { name: /添加模型/ }));
    await user.click(screen.getByRole("switch"));
    await clickSubmit(user);

    const { settings } = await getSubmittedPayload(onSubmit);
    expect(settings.models.map((m: { id: string }) => m.id)).toEqual([
      "json-model",
      "",
    ]);
    expect(settings.headers).toEqual({
      "X-Foo": "1",
      "User-Agent": OPENCLAW_DEFAULT_USER_AGENT,
    });
  });

  it("opencode: adding a model keeps a model added in the JSON", async () => {
    const { container, user, onSubmit, waitForReady } = renderProviderForm({
      appId: "opencode",
    });
    await waitForReady();
    changeValue(byId(container, "opencode-key"), "oc-relay");
    changeValue(nameInput(container), "OC Relay");

    editJson(/"npm": "@ai-sdk\/openai-compatible"/, {
      npm: "@ai-sdk/openai-compatible",
      options: { baseURL: "https://json.example.com/v1", apiKey: "sk-json" },
      models: { "json-model": { name: "JSON Model" } },
    });

    await waitFor(() => {
      expect(byId(container, "opencode-baseurl")).toHaveValue(
        "https://json.example.com/v1",
      );
    });
    // The Models header holds the fetch and add buttons.
    const modelsToolbar = screen.getByRole("button", {
      name: "providerForm.fetchModels",
    }).parentElement!;
    await user.click(
      within(modelsToolbar).getByRole("button", { name: "Add" }),
    );
    await clickSubmit(user);

    const { settings } = await getSubmittedPayload(onSubmit);
    const modelIds = Object.keys(settings.models);
    expect(modelIds).toHaveLength(2);
    expect(settings.models["json-model"]).toEqual({ name: "JSON Model" });
  });
});

describe("ProviderForm settingsConfig sync with unusable model entries", () => {
  const OPENCLAW_EDITOR = /"api": "openai-completions"/;
  const HERMES_EDITOR = /"base_url": "https:\/\/api\.example\.com\/v1"/;
  const OPENCODE_EDITOR = /"npm": "@ai-sdk\/openai-compatible"/;
  const BASE_URL = "https://json.example.com/v1";

  it.each([
    {
      name: "openclaw models: [null]",
      appId: "openclaw" as const,
      editor: OPENCLAW_EDITOR,
      baseUrlField: "openclaw-baseurl",
      config: {
        baseUrl: BASE_URL,
        apiKey: "sk-json",
        api: "openai-completions",
        models: [null],
      },
    },
    {
      name: "openclaw input: {}",
      appId: "openclaw" as const,
      editor: OPENCLAW_EDITOR,
      baseUrlField: "openclaw-baseurl",
      config: {
        baseUrl: BASE_URL,
        apiKey: "sk-json",
        api: "openai-completions",
        models: [{ id: "m", input: {} }],
      },
    },
    {
      name: "hermes models: [null]",
      appId: "hermes" as const,
      editor: HERMES_EDITOR,
      baseUrlField: "hermes-baseurl",
      config: {
        name: "hermes-relay",
        base_url: BASE_URL,
        api_key: "sk-json",
        models: [null],
      },
    },
    {
      name: "opencode models: { m: null }",
      appId: "opencode" as const,
      editor: OPENCODE_EDITOR,
      baseUrlField: "opencode-baseurl",
      config: {
        npm: "@ai-sdk/openai-compatible",
        options: { baseURL: BASE_URL, apiKey: "sk-json" },
        models: { m: null },
      },
    },
  ])(
    "$name keeps the form mounted",
    async ({ appId, editor, baseUrlField, config }) => {
      const { container, waitForReady } = renderProviderForm({ appId });
      await waitForReady();

      editJson(editor, config);

      await waitFor(() => {
        expect(byId(container, baseUrlField)).toHaveValue(BASE_URL);
      });
      expect(container.querySelector("form")).toBeInTheDocument();
    },
  );
});
