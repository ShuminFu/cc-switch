import { fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { useRealZhLocale } from "../utils/realLocale";
import {
  clickSave,
  renderProviderForm,
  submitAndGetPayload,
} from "./providerFormTestUtils";

useRealZhLocale();

const RELAY_TOML = `model_provider = "relay"
model = "gpt-5.5"

[model_providers.relay]
name = "relay"
base_url = "https://relay.example.com/v1"
wire_api = "responses"
requires_openai_auth = true`;

describe("ProviderForm (Codex)", () => {
  it("submits auth + TOML config and the Anthropic-upstream meta", async () => {
    const { onSubmit } = renderProviderForm("codex", {
      name: "Relay",
      category: "custom",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "sk-old" },
        config: RELAY_TOML,
      },
      meta: {
        commonConfigEnabled: false,
        apiFormat: "anthropic",
        apiKeyField: "ANTHROPIC_API_KEY",
        impersonateClaudeCode: true,
        maxOutputTokens: 4096,
        isFullUrl: true,
        customUserAgent: "ua/2",
      },
    });

    const apiKeyInput = await screen.findByDisplayValue("sk-old");
    // REF-17: TOML fields fill in once the backend has read config.toml.
    await screen.findByDisplayValue("https://relay.example.com/v1");
    fireEvent.change(apiKeyInput, { target: { value: "sk-new" } });

    const values = await submitAndGetPayload(onSubmit);
    const settings = JSON.parse(values.settingsConfig);
    expect(settings.auth).toEqual({ OPENAI_API_KEY: "sk-new" });
    expect(settings.config).toContain(
      'base_url = "https://relay.example.com/v1"',
    );
    expect(settings.config).toContain('wire_api = "responses"');
    expect(settings.modelCatalog).toBeUndefined();
    // commonConfigEnabled is owned by useCodexCommonConfig (covered elsewhere).
    const { commonConfigEnabled, ...meta } = values.meta ?? {};
    expect(typeof commonConfigEnabled).toBe("boolean");
    expect(meta).toEqual({
      endpointAutoSelect: true,
      apiFormat: "anthropic",
      apiKeyField: "ANTHROPIC_API_KEY",
      impersonateClaudeCode: true,
      maxOutputTokens: 4096,
      isFullUrl: true,
      customUserAgent: "ua/2",
    });
  });

  it("normalizes chat reasoning, prompt-cache routing and the model catalog", async () => {
    const tomlWithoutModel = RELAY_TOML.replace('model = "gpt-5.5"\n', "");
    const { onSubmit } = renderProviderForm("codex", {
      name: "Chat relay",
      category: "custom",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "sk" },
        config: tomlWithoutModel,
        modelCatalog: {
          models: [
            { model: " first-model ", displayName: " First " },
            { model: "first-model" },
            { model: "" },
          ],
        },
      },
      meta: {
        apiFormat: "openai_chat",
        codexChatReasoning: { supportsEffort: true },
        promptCacheRouting: "enabled",
        // Anthropic-only fields are dropped for the chat format.
        impersonateClaudeCode: true,
        maxOutputTokens: 1000,
        apiKeyField: "ANTHROPIC_API_KEY",
      },
    });

    await screen.findByDisplayValue("sk");
    await screen.findByDisplayValue("https://relay.example.com/v1");
    const values = await submitAndGetPayload(onSubmit);
    const settings = JSON.parse(values.settingsConfig);
    expect(settings.modelCatalog).toEqual({
      models: [{ model: "first-model", displayName: "First" }],
    });
    expect(settings.config).toContain('model = "first-model"');
    expect(values.meta?.apiFormat).toBe("openai_chat");
    expect(values.meta?.codexChatReasoning).toEqual({
      supportsThinking: true,
      supportsEffort: true,
      thinkingParam: "thinking",
      effortParam: "reasoning_effort",
      effortValueMode: "passthrough",
      outputFormat: "auto",
    });
    expect(values.meta?.promptCacheRouting).toBe("enabled");
    expect(values.meta?.impersonateClaudeCode).toBeUndefined();
    expect(values.meta?.maxOutputTokens).toBeUndefined();
    expect(values.meta?.apiKeyField).toBeUndefined();
  });

  it("applies a preset on create", async () => {
    const { onSubmit } = renderProviderForm("codex");

    fireEvent.click(await screen.findByRole("button", { name: /PatewayAI/ }));
    await waitFor(() =>
      expect(screen.getByDisplayValue("PatewayAI")).toBeInTheDocument(),
    );
    await screen.findByDisplayValue("https://api.pateway.ai/v1");
    const apiKeyInput = document.getElementById(
      "codexApiKey",
    ) as HTMLInputElement;
    fireEvent.change(apiKeyInput, { target: { value: "sk-pw" } });

    const values = await submitAndGetPayload(onSubmit);
    expect(values.presetId).toMatch(/^codex-\d+$/);
    expect(values.presetCategory).toBe("third_party");
    const settings = JSON.parse(values.settingsConfig);
    expect(settings.auth.OPENAI_API_KEY).toBe("sk-pw");
    expect(settings.config).toContain("https://api.pateway.ai/v1");
    expect(values.meta?.apiFormat).toBe("openai_responses");
  });

  it("keeps every character of a key typed quickly and submitted at once", async () => {
    const { onSubmit } = renderProviderForm("codex");
    fireEvent.click(await screen.findByRole("button", { name: /PatewayAI/ }));
    await screen.findByDisplayValue("https://api.pateway.ai/v1");
    const apiKeyInput = document.getElementById(
      "codexApiKey",
    ) as HTMLInputElement;
    const key = "sk-fastaddcheck0123456789";
    // One change event per character, then Add straight away.
    for (let i = 1; i <= key.length; i++) {
      fireEvent.change(apiKeyInput, { target: { value: key.slice(0, i) } });
    }

    const values = await submitAndGetPayload(onSubmit);
    expect(JSON.parse(values.settingsConfig).auth.OPENAI_API_KEY).toBe(key);
  });

  it("asks for confirmation when the custom template has no endpoint or key", async () => {
    const { onSubmit } = renderProviderForm("codex");

    clickSave();

    expect(await screen.findByText(/请填写供应商名称/)).toBeInTheDocument();
    expect(screen.getByText(/非官方供应商请填写 API 端点/)).toBeInTheDocument();
    expect(screen.getByText(/非官方供应商请填写 API Key/)).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "仍要保存" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const settings = JSON.parse(onSubmit.mock.calls[0][0].settingsConfig);
    expect(settings.auth).toEqual({ OPENAI_API_KEY: "" });
    expect(settings.config).toContain('model_provider = "custom"');
  });
});
